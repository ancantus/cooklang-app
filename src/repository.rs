//! Connected cookbook repositories: cloning/refreshing a GitHub checkout
//! into the app data directory, parsing its `.cook` files into a
//! [`Collection`], and (with the `app` feature) the throttled,
//! backoff-scheduled check for remote updates.
//!
//! A repository is identified by its `owner/name`; the checkout lives at
//! `<app data dir>/collections/<owner>/<name>` and the connected
//! repository's URL is remembered in a small settings file so the last
//! collection can be restored at startup without a network round trip.

use std::{
    fs, io,
    num::NonZeroU32,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
    time::{SystemTime, UNIX_EPOCH},
};

use cooklang::{
    Converter, CooklangParser, Extensions, Recipe,
    metadata::{CooklangValueExt, StdKey},
};

/// A Cooklang file found in a repository checkout.
#[derive(Debug, Clone, PartialEq)]
pub struct RecipeFile {
    /// Path relative to the checkout root.
    pub path: PathBuf,
    /// Metadata title, or the file name when no title is present.
    pub title: String,
    /// Original source, retained for readable fallback when parsing fails.
    pub source: String,
    /// Parsed content, when the file uses syntax supported by the parser.
    pub recipe: Result<Recipe, String>,
}

/// A connected repository and the recipes currently available from its checkout.
#[derive(Debug, Clone, PartialEq)]
pub struct Collection {
    /// Canonical clone URL (`https://github.com/<owner>/<name>.git`).
    pub url: String,
    /// Local checkout directory the recipes were read from.
    pub path: PathBuf,
    /// Parsed `.cook` files, sorted by title then path (see [`read_recipes`]).
    pub recipes: Vec<RecipeFile>,
}

/// Outcome of one throttled remote update check (see [`check_for_updates`]).
#[cfg(feature = "app")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateCheckResult {
    /// The remote head differs from the last fetched head; an update is
    /// available to fetch.
    Updated,
    /// The remote head matches the fetched head — or the check was
    /// throttled and no update was already pending.
    Unchanged,
    /// The check was throttled and no remote head has been observed yet,
    /// so nothing is known either way.
    Deferred,
    /// An update was observed earlier, but its fetch-backoff has not
    /// expired yet, so the fetch is postponed.
    FetchDeferred,
    /// The check failed (network or API error); a backoff was recorded.
    Unavailable,
}

/// Throttle and backoff timings (all in seconds) for update checks;
/// see [`check_for_updates`] and [`defer_update_fetch`].
#[cfg(feature = "app")]
#[derive(Debug, Clone, Copy)]
pub struct UpdatePollPolicy {
    /// Minimum interval between remote checks after a successful check.
    pub check_interval_secs: u64,
    /// Exponential-backoff base after a failed check.
    pub failure_backoff_base_secs: u64,
    /// Cap on the check-failure backoff.
    pub failure_backoff_max_secs: u64,
    /// Exponential-backoff base after a failed fetch of an observed update.
    pub fetch_backoff_base_secs: u64,
    /// Cap on the fetch-failure backoff.
    pub fetch_backoff_max_secs: u64,
}

#[cfg(feature = "app")]
impl Default for UpdatePollPolicy {
    fn default() -> Self {
        Self {
            check_interval_secs: 30 * 60,
            failure_backoff_base_secs: 30 * 60,
            failure_backoff_max_secs: 6 * 60 * 60,
            fetch_backoff_base_secs: 30 * 60,
            fetch_backoff_max_secs: 6 * 60 * 60,
        }
    }
}

/// Persisted per-repository update-check state (one JSON file per repo).
#[cfg(feature = "app")]
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
struct UpdateCheckState {
    /// ETag of the last successful commits response, resent as
    /// `If-None-Match` so an unchanged head costs a `304`, not a download.
    etag: Option<String>,
    /// Latest remote head SHA seen by a check, fetched or not.
    observed_head: Option<String>,
    /// Head SHA whose recipes have actually been fetched and shown.
    /// `observed_head != consumed_head` means an update is pending; the
    /// first observation sets both equal so an existing checkout is not
    /// spuriously reported as updated.
    consumed_head: Option<String>,
    /// Consecutive failed checks (drives the exponential backoff).
    failures: u32,
    /// Earliest unix-seconds time of the next remote check.
    next_check_at: u64,
    /// Consecutive failed fetches of an observed update.
    #[serde(default)]
    fetch_failures: u32,
    /// Earliest unix-seconds time of the next fetch attempt for an
    /// observed-but-unfetched update.
    #[serde(default)]
    next_fetch_at: u64,
}

/// The one field of a GitHub API commit object that update checks need.
#[cfg(feature = "app")]
#[derive(serde::Deserialize)]
struct CommitSummary {
    /// Commit hash (`sha`) of the branch head.
    sha: String,
}

/// Check GitHub's current default-branch head without fetching repository data.
/// Checks are throttled to one per `policy.check_interval_secs`, with
/// exponential backoff after network or API failures (capped at six hours
/// by the default policy).
///
/// Network and API failures are reported as
/// [`UpdateCheckResult::Unavailable`], not `Err`; `Err` is reserved for an
/// invalid repository URL or an unreadable/unwritable state file.
#[cfg(feature = "app")]
pub fn check_for_updates(url: &str, policy: UpdatePollPolicy) -> Result<UpdateCheckResult, String> {
    let repository = normalize_github_url(url)?;
    let mut state = load_update_check_state(&repository)?;
    let now = update_check_now();
    if state.observed_head.is_some() && state.observed_head != state.consumed_head {
        return Ok(if now < state.next_fetch_at {
            UpdateCheckResult::FetchDeferred
        } else {
            UpdateCheckResult::Updated
        });
    }
    if now < state.next_check_at {
        return Ok(if state.observed_head.is_some() {
            UpdateCheckResult::Unchanged
        } else {
            UpdateCheckResult::Deferred
        });
    }

    let endpoint = format!(
        "https://api.github.com/repos/{}/{}/commits?per_page=1",
        repository.owner, repository.name
    );
    let client = configure_reqwest_tls(
        reqwest::blocking::Client::builder().timeout(std::time::Duration::from_secs(12)),
    )
    .build()
    .map_err(|error| error.to_string())?;
    let mut request = client
        .get(endpoint)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "cooklang-client-android");
    if let Some(token) = github_token()? {
        request = request.header("Authorization", format!("Bearer {token}"));
    }
    if let Some(etag) = state.etag.as_ref() {
        request = request.header(reqwest::header::IF_NONE_MATCH, etag);
    }

    let response = match request.send() {
        Ok(response) => response,
        Err(_) => {
            defer_after_failure(&repository, &mut state, now, policy);
            return Ok(UpdateCheckResult::Unavailable);
        }
    };
    let status = response.status();
    if status == reqwest::StatusCode::NOT_MODIFIED {
        state.failures = 0;
        state.next_check_at = now + policy.check_interval_secs;
        let _ = save_update_check_state(&repository, &state);
        return Ok(if state.observed_head != state.consumed_head {
            UpdateCheckResult::Updated
        } else {
            UpdateCheckResult::Unchanged
        });
    }
    if !status.is_success() {
        defer_after_failure(&repository, &mut state, now, policy);
        return Ok(UpdateCheckResult::Unavailable);
    }

    if let Some(etag) = response
        .headers()
        .get(reqwest::header::ETAG)
        .and_then(|value| value.to_str().ok())
    {
        state.etag = Some(etag.to_owned());
    }
    let commits: Vec<CommitSummary> = match response.json() {
        Ok(commits) => commits,
        Err(_) => {
            defer_after_failure(&repository, &mut state, now, policy);
            return Ok(UpdateCheckResult::Unavailable);
        }
    };
    let Some(latest_head) = commits.first().map(|commit| commit.sha.clone()) else {
        defer_after_failure(&repository, &mut state, now, policy);
        return Ok(UpdateCheckResult::Unavailable);
    };
    let is_first_observation = state.observed_head.is_none();
    state.observed_head = Some(latest_head.clone());
    if is_first_observation {
        state.consumed_head = Some(latest_head);
    }
    state.failures = 0;
    state.next_check_at = now + policy.check_interval_secs;
    let changed = state.observed_head != state.consumed_head;
    save_update_check_state(&repository, &state)?;
    Ok(if changed {
        UpdateCheckResult::Updated
    } else {
        UpdateCheckResult::Unchanged
    })
}

/// Mark the latest observed commit as included after a successful manual refresh.
#[cfg(feature = "app")]
pub fn mark_update_seen(url: &str) {
    let Ok(repository) = normalize_github_url(url) else {
        return;
    };
    let Ok(mut state) = load_update_check_state(&repository) else {
        return;
    };
    state.consumed_head = state.observed_head.clone();
    state.fetch_failures = 0;
    state.next_fetch_at = 0;
    let _ = save_update_check_state(&repository, &state);
}

/// Record a failed background fetch and schedule the next attempt with backoff.
#[cfg(feature = "app")]
pub fn defer_update_fetch(url: &str, policy: UpdatePollPolicy) {
    let Ok(repository) = normalize_github_url(url) else {
        return;
    };
    let Ok(mut state) = load_update_check_state(&repository) else {
        return;
    };
    state.fetch_failures = state.fetch_failures.saturating_add(1).min(5);
    let delay = policy
        .fetch_backoff_base_secs
        .saturating_mul(1u64 << state.fetch_failures.saturating_sub(1))
        .min(policy.fetch_backoff_max_secs);
    state.next_fetch_at = update_check_now().saturating_add(delay);
    let _ = save_update_check_state(&repository, &state);
}

/// Record a failed check in `state`: bump the consecutive-failure count
/// (capped at 5) and schedule the next check after an exponentially
/// backed-off delay. Persisting is best-effort (errors are ignored, as
/// in the other state updates).
#[cfg(feature = "app")]
fn defer_after_failure(
    repository: &GithubRepository,
    state: &mut UpdateCheckState,
    now: u64,
    policy: UpdatePollPolicy,
) {
    state.failures = state.failures.saturating_add(1).min(5);
    let delay = policy
        .failure_backoff_base_secs
        .saturating_mul(1u64 << (state.failures - 1))
        .min(policy.failure_backoff_max_secs);
    state.next_check_at = now + delay;
    let _ = save_update_check_state(repository, state);
}

/// Current time in unix seconds, for update-check scheduling; `0` if the
/// system clock is before the epoch.
#[cfg(feature = "app")]
fn update_check_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

/// State file for one repository:
/// `<app data dir>/update-checks/<owner>/<name>.json`.
#[cfg(feature = "app")]
fn update_check_path(repository: &GithubRepository) -> Result<PathBuf, String> {
    Ok(app_data_dir()?
        .join("update-checks")
        .join(&repository.owner)
        .join(format!("{}.json", repository.name)))
}

/// Load persisted state; a repository with no state file yet starts
/// from the default (empty) state.
#[cfg(feature = "app")]
fn load_update_check_state(repository: &GithubRepository) -> Result<UpdateCheckState, String> {
    let path = update_check_path(repository)?;
    if !path.is_file() {
        return Ok(UpdateCheckState::default());
    }
    let contents = fs::read_to_string(path).map_err(|error| error.to_string())?;
    serde_json::from_str(&contents).map_err(|error| error.to_string())
}

/// Persist state as JSON, atomically (sibling temp file + rename,
/// creating parent directories), like the timers file.
#[cfg(feature = "app")]
fn save_update_check_state(
    repository: &GithubRepository,
    state: &UpdateCheckState,
) -> Result<(), String> {
    let path = update_check_path(repository)?;
    fs::create_dir_all(path.parent().expect("update-check path has parent"))
        .map_err(|error| error.to_string())?;
    let temporary = path.with_extension("tmp");
    let contents = serde_json::to_vec(state).map_err(|error| error.to_string())?;
    fs::write(&temporary, contents).map_err(|error| error.to_string())?;
    fs::rename(temporary, path).map_err(|error| error.to_string())
}

/// A GitHub repository identity, normalized from user input
/// (see [`normalize_github_url`]).
#[derive(Debug, Clone, PartialEq, Eq)]
struct GithubRepository {
    /// Canonical clone URL: `https://github.com/<owner>/<name>.git`.
    url: String,
    /// Repository owner (user or organization login).
    owner: String,
    /// Repository name, without the `.git` suffix.
    name: String,
}

/// Read the last connected checkout, if one was saved on this device.
pub fn load_saved_collection() -> Result<Option<Collection>, String> {
    let saved_url = settings_path();
    if !saved_url.is_file() {
        return Ok(None);
    }
    let url = fs::read_to_string(saved_url).map_err(|error| error.to_string())?;
    let repository = normalize_github_url(&url)?;
    let path = collection_path(&repository.owner, &repository.name)?;
    if !path.is_dir() {
        return Ok(None);
    }
    let recipes = read_recipes(&path).map_err(|error| error.to_string())?;
    Ok(Some(Collection {
        url: repository.url,
        path,
        recipes,
    }))
}

/// Connect to a GitHub repository or refresh its existing checkout.
pub fn connect_or_refresh(input: &str) -> Result<Collection, String> {
    let repository = normalize_github_url(input)?;
    let token = github_token()?;
    let destination = collection_path(&repository.owner, &repository.name)?;
    if destination.exists() {
        refresh_checkout(&repository.url, &destination, token.as_deref())?;
    } else {
        fs::create_dir_all(destination.parent().expect("collection path has a parent"))
            .map_err(|error| error.to_string())?;
        clone_github_repository(&repository.url, &destination, token.as_deref())
            .map_err(|error| format_error_chain(error.as_ref()))?;
    }

    let recipes = read_recipes(&destination).map_err(|error| error.to_string())?;
    save_url(&repository.url)?;
    Ok(Collection {
        url: repository.url,
        path: destination,
        recipes,
    })
}

/// Format an error together with its full `source()` chain so transport, TLS,
/// and authentication failures retain their root cause in user-facing messages.
fn format_error_chain(error: &(dyn std::error::Error + 'static)) -> String {
    let mut message = error.to_string();
    let mut current = error.source();
    while let Some(source) = current {
        let detail = source.to_string();
        if !detail.is_empty() && !message.contains(&detail) {
            message.push_str(": ");
            message.push_str(&detail);
        }
        current = source.source();
    }
    message
}

#[cfg(feature = "app")]
fn github_token() -> Result<Option<String>, String> {
    crate::auth::access_token()
}

#[cfg(not(feature = "app"))]
fn github_token() -> Result<Option<String>, String> {
    Ok(None)
}

pub fn github_authenticated() -> bool {
    #[cfg(feature = "app")]
    {
        return crate::auth::has_token();
    }
    #[cfg(not(feature = "app"))]
    false
}

/// Remove a connected checkout and its saved repository selection.
pub fn disconnect(url: &str) -> Result<(), String> {
    let repository = normalize_github_url(url)?;
    let path = collection_path(&repository.owner, &repository.name)?;
    if path.exists() {
        fs::remove_dir_all(path).map_err(|error| error.to_string())?;
    }
    let saved_url = settings_path();
    if saved_url.exists() {
        fs::remove_file(saved_url).map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// Normalize user-entered repository text to a [`GithubRepository`].
///
/// Accepts `owner/repository` shorthand and `github.com` /
/// `www.github.com` URLs over http or https, with an optional `.git`
/// suffix, trailing slash, and surrounding whitespace. Anything else —
/// empty input, a single segment, extra path segments (e.g. a file path
/// inside the repo), or owner/name segments containing characters other
/// than alphanumeric, `-`, `_`, `.` (including `.`/`..`) — is rejected
/// with a user-facing error message.
fn normalize_github_url(input: &str) -> Result<GithubRepository, String> {
    // Every accepted URL prefix for github.com, with and without `www.`
    // and over http or https; anything else must be the bare shorthand.
    const HOST_PREFIXES: [&str; 6] = [
        "https://github.com/",
        "https://www.github.com/",
        "http://github.com/",
        "http://www.github.com/",
        "github.com/",
        "www.github.com/",
    ];
    let input = input.trim();
    let strip_host_prefix = || {
        HOST_PREFIXES
            .iter()
            .find_map(|prefix| input.strip_prefix(*prefix))
            .unwrap_or(input)
    };
    let path = {
        let path = strip_host_prefix().trim_end_matches('/');
        path.strip_suffix(".git").unwrap_or(path)
    };
    let mut parts = path.split('/');
    let owner = parts.next().unwrap_or_default();
    let name = parts.next().unwrap_or_default();
    let valid_segment = |part: &str| {
        !part.is_empty()
            && part != "."
            && part != ".."
            && part
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || "-_.".contains(character))
    };
    if parts.next().is_some() || !valid_segment(owner) || !valid_segment(name) {
        return Err(
            "Enter a GitHub repository as owner/repository or a github.com URL.".to_owned(),
        );
    }
    Ok(GithubRepository {
        url: format!("https://github.com/{owner}/{name}.git"),
        owner: owner.to_owned(),
        name: name.to_owned(),
    })
}

#[cfg(any(test, docsrs))]
#[path = "repository_tests.rs"]
mod tests;

/// App-private data directory (`ProjectDirs` for
/// `org.cooklang` / "Cooklang Client"); everything the app persists —
/// checkouts, settings, timers, update-check state — lives under here.
/// Errors when the platform provides no data directory.
pub(crate) fn app_data_dir() -> Result<PathBuf, String> {
    let project = robius_directories::ProjectDirs::from("org", "cooklang", "Cooklang Client")
        .ok_or_else(|| "The app data directory is unavailable on this device.".to_owned())?;
    Ok(project.data_local_dir().to_owned())
}

/// Checkout directory for one repository:
/// `<app data dir>/collections/<owner>/<name>`.
fn collection_path(owner: &str, name: &str) -> Result<PathBuf, String> {
    Ok(app_data_dir()?.join("collections").join(owner).join(name))
}

/// File remembering the connected repository's URL
/// (`<app data dir>/connected-repository`), falling back to a temp
/// directory when the app data directory is unavailable.
fn settings_path() -> PathBuf {
    app_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join("cooklang-client"))
        .join("connected-repository")
}

/// Remember the connected repository's URL, atomically (sibling temp
/// file + rename, creating parent directories).
fn save_url(url: &str) -> Result<(), String> {
    let path = settings_path();
    fs::create_dir_all(path.parent().expect("settings file has a parent"))
        .map_err(|error| error.to_string())?;
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, url).map_err(|error| error.to_string())?;
    fs::rename(temporary, path).map_err(|error| error.to_string())
}

/// Refresh a checkout in place without ever leaving a half-cloned tree
/// at `destination`: clone into a uniquely named sibling, rename the old
/// checkout aside as a backup, rename the new one in (restoring the
/// backup if that rename fails), then delete the backup.
fn refresh_checkout(url: &str, destination: &Path, token: Option<&str>) -> Result<(), String> {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_nanos();
    let temporary = destination.with_file_name(format!("refresh-{nonce}"));
    let backup = destination.with_file_name(format!("previous-{nonce}"));
    clone_github_repository(url, &temporary, token).map_err(|error| error.to_string())?;
    fs::rename(destination, &backup).map_err(|error| error.to_string())?;
    if let Err(error) = fs::rename(&temporary, destination) {
        let _ = fs::rename(&backup, destination);
        return Err(error.to_string());
    }
    fs::remove_dir_all(backup).map_err(|error| error.to_string())
}

/// Configure a `reqwest` blocking client builder to verify TLS certificates
/// against the bundled Mozilla root store (`webpki-root-certs`) instead of
/// Android's `CertPathValidator` via `rustls-platform-verifier`, which fails
/// with `invalid peer certificate: Revoked` on CRL-only / OCSP-less Let's
/// Encrypt certificates.
#[cfg(feature = "app")]
fn configure_reqwest_tls(
    builder: reqwest::blocking::ClientBuilder,
) -> reqwest::blocking::ClientBuilder {
    let certs = webpki_root_certs::TLS_SERVER_ROOT_CERTS
        .iter()
        .filter_map(|cert| reqwest::Certificate::from_der(cert.as_ref()).ok());
    builder.tls_certs_only(certs)
}

/// Shallow-clone a GitHub repository into `destination`.
///
/// The optional user access token is held only by the credential callback and
/// is never written to the remote URL or repository configuration.
pub fn clone_github_repository(
    url: &str,
    destination: impl AsRef<Path>,
    user_access_token: Option<&str>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    use gix::credentials::{helper::Action, protocol::Outcome as CredentialOutcome};

    let token = user_access_token.map(str::to_owned);
    let mut clone = gix::prepare_clone(url, destination)?
        .with_shallow(gix::remote::fetch::Shallow::DepthAtRemote(
            NonZeroU32::new(1).expect("one is non-zero"),
        ))
        .configure_connection(move |connection| {
            #[cfg(feature = "app")]
            {
                let options = gix::protocol::transport::client::blocking_io::http::Options {
                    backend: Some(std::sync::Arc::new(std::sync::Mutex::new(
                        gix::protocol::transport::client::blocking_io::http::reqwest::Options {
                            configure_client: Some(Box::new(|builder| {
                                Ok(configure_reqwest_tls(builder))
                            })),
                            configure_request: None,
                        },
                    ))),
                    ..Default::default()
                };
                connection.set_transport_options(Box::new(options));
            }
            let token = token.clone();
            connection.set_credentials(move |action| match action {
                Action::Get(context)
                    if context.host.as_deref() == Some("github.com") && token.is_some() =>
                {
                    let token = token.as_ref().expect("checked above");
                    let next = context.into();
                    Ok(Some(CredentialOutcome {
                        identity: gix::sec::identity::Account {
                            username: "x-access-token".to_owned(),
                            password: token.clone(),
                            oauth_refresh_token: None,
                        },
                        next,
                    }))
                }
                Action::Get(_) | Action::Store(_) | Action::Erase(_) => Ok(None),
            });
            Ok(())
        });

    let interrupted = AtomicBool::new(false);
    let (mut checkout, _) = clone.fetch_then_checkout(gix::progress::Discard, &interrupted)?;
    checkout.main_worktree(gix::progress::Discard, &interrupted)?;
    Ok(())
}

/// Recursively find and parse lowercase `.cook` files under `root`.
///
/// Paths are sorted to provide stable ordering. Files that fail to parse remain
/// in the result with their error so callers can display their source later.
pub fn read_recipes(root: impl AsRef<Path>) -> io::Result<Vec<RecipeFile>> {
    let root = root.as_ref();
    let mut paths = Vec::new();
    collect_recipe_paths(root, root, &mut paths)?;
    paths.sort();

    // Timer ranges need structured values so the UI can start at the upper
    // bound and schedule the lower-bound chime. Keep other parser extensions
    // disabled until the app supports them deliberately.
    let parser = CooklangParser::new(Extensions::RANGE_VALUES, Converter::default());
    let mut recipes = paths
        .into_iter()
        .map(|path| {
            let source = fs::read_to_string(root.join(&path))?;
            let parsed = parser.parse(&source);
            let title = parsed
                .output()
                .and_then(|recipe| recipe.metadata.get(StdKey::Title))
                .and_then(CooklangValueExt::as_str_like)
                .map(|title| title.into_owned())
                .unwrap_or_else(|| {
                    path.file_stem()
                        .and_then(|name| name.to_str())
                        .unwrap_or("Untitled recipe")
                        .to_owned()
                });
            let recipe = parsed
                .into_result()
                .map(|(recipe, _warnings)| recipe)
                .map_err(|error| error.to_string());

            Ok(RecipeFile {
                path,
                title,
                source,
                recipe,
            })
        })
        .collect::<io::Result<Vec<_>>>()?;
    recipes.sort_by(|left, right| {
        left.title
            .to_lowercase()
            .cmp(&right.title.to_lowercase())
            .then_with(|| left.path.cmp(&right.path))
    });
    Ok(recipes)
}

/// Recursively append, to `paths`, the paths of regular files with an
/// exact `.cook` extension under `directory`, relative to `root`.
/// Directory-read errors are propagated to the caller.
fn collect_recipe_paths(root: &Path, directory: &Path, paths: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let path = entry.path();
        if file_type.is_dir() {
            collect_recipe_paths(root, &path, paths)?;
        } else if file_type.is_file()
            && path
                .extension()
                .is_some_and(|extension| extension == "cook")
            && let Ok(relative_path) = path.strip_prefix(root)
        {
            paths.push(relative_path.to_owned());
        }
    }
    Ok(())
}
