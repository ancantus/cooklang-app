//! GitHub OAuth device authorization and local credential storage.
use std::time::Duration;
#[cfg(not(target_os = "android"))]
use std::{fs, path::PathBuf};

use serde::{Deserialize, Serialize};

const CLIENT_ID: Option<&str> = option_env!("GITHUB_OAUTH_CLIENT_ID");
const DEVICE_ENDPOINT: &str = "https://github.com/login/device/code";
const TOKEN_ENDPOINT: &str = "https://github.com/login/oauth/access_token";

#[derive(Clone, Debug)]
pub struct DeviceAuthorization {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub interval: u64,
    pub expires_in: u64,
}

#[derive(Deserialize)]
struct DeviceResponse {
    device_code: String,
    user_code: String,
    verification_uri: String,
    interval: Option<u64>,
    expires_in: u64,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: Option<String>,
    refresh_token: Option<String>,
    expires_in: Option<u64>,
    refresh_token_expires_in: Option<u64>,
    error: Option<String>,
    error_description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TokenSet {
    access_token: String,
    #[serde(default)]
    expires_at: Option<u64>,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    refresh_expires_at: Option<u64>,
}

fn client_id() -> Result<&'static str, String> {
    CLIENT_ID.filter(|id| !id.trim().is_empty()).ok_or_else(|| {
        "GitHub sign-in is not configured. Set GITHUB_OAUTH_CLIENT_ID and rebuild the app."
            .to_owned()
    })
}

pub fn start_device_authorization() -> Result<DeviceAuthorization, String> {
    let response: DeviceResponse = reqwest::blocking::Client::new()
        .post(DEVICE_ENDPOINT)
        .header("Accept", "application/json")
        .form(&[
            ("client_id", client_id()?),
            ("scope", "repo offline_access"),
        ])
        .send()
        .map_err(|error| format!("Could not contact GitHub: {error}"))?
        .error_for_status()
        .map_err(|error| format!("GitHub authorization request failed: {error}"))?
        .json()
        .map_err(|error| format!("GitHub returned an invalid authorization response: {error}"))?;
    Ok(DeviceAuthorization {
        device_code: response.device_code,
        user_code: response.user_code,
        verification_uri: response.verification_uri,
        interval: response.interval.unwrap_or(5),
        expires_in: response.expires_in,
    })
}

/// Poll once. `Ok(None)` means authorization is still pending.
pub fn poll_device_authorization(device_code: &str) -> Result<Option<String>, String> {
    let response: TokenResponse = reqwest::blocking::Client::new()
        .post(TOKEN_ENDPOINT)
        .header("Accept", "application/json")
        .form(&[
            ("client_id", client_id()?),
            ("device_code", device_code),
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
        ])
        .send()
        .map_err(|error| format!("Could not contact GitHub: {error}"))?
        .json()
        .map_err(|error| format!("GitHub returned an invalid token response: {error}"))?;
    if response.access_token.is_some() {
        let tokens = response.into_token_set(None)?;
        let access_token = tokens.access_token.clone();
        save_tokens(&tokens)?;
        return Ok(Some(access_token));
    }
    match response.error.as_deref() {
        Some("authorization_pending") | Some("slow_down") => Ok(None),
        Some("expired_token") => Err("The GitHub sign-in code expired. Please try again.".into()),
        Some("access_denied") => Err("GitHub sign-in was cancelled.".into()),
        Some(error) => Err(response
            .error_description
            .unwrap_or_else(|| format!("GitHub sign-in failed: {error}"))),
        None => Err("GitHub did not return an access token.".into()),
    }
}

pub fn poll_until_authorized(authorization: DeviceAuthorization) -> Result<String, String> {
    let deadline = std::time::Instant::now() + Duration::from_secs(authorization.expires_in);
    while std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_secs(authorization.interval.max(5)));
        if let Some(token) = poll_device_authorization(&authorization.device_code)? {
            return Ok(token);
        }
    }
    Err("The GitHub sign-in code expired. Please try again.".into())
}

pub fn has_token() -> bool {
    load_tokens().is_some()
}

/// Return a usable access token, rotating it through GitHub when it is close
/// to expiry. Refresh tokens rotate on each refresh and are saved atomically.
pub fn access_token() -> Result<Option<String>, String> {
    let Some(mut tokens) = load_tokens() else {
        return Ok(None);
    };
    if tokens
        .expires_at
        .is_some_and(|expires_at| expires_at <= now_secs() + 60)
    {
        if tokens
            .refresh_expires_at
            .is_some_and(|expires_at| expires_at <= now_secs() + 60)
        {
            return Err("The GitHub refresh token expired. Sign in to GitHub again.".into());
        }
        let Some(refresh_token) = tokens.refresh_token.as_deref() else {
            return Err("The GitHub access token expired. Sign in to GitHub again.".into());
        };
        let response: TokenResponse = reqwest::blocking::Client::new()
            .post(TOKEN_ENDPOINT)
            .header("Accept", "application/json")
            .form(&[
                ("client_id", client_id()?),
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh_token),
            ])
            .send()
            .map_err(|error| format!("Could not refresh the GitHub sign-in: {error}"))?
            .json()
            .map_err(|error| format!("GitHub returned an invalid token response: {error}"))?;
        tokens = response.into_token_set(Some(&tokens))?;
        save_tokens(&tokens)?;
    }
    Ok(Some(tokens.access_token))
}

fn load_tokens() -> Option<TokenSet> {
    let saved = {
        #[cfg(target_os = "android")]
        {
            use keyring_core::api::CredentialStoreApi;
            let store = android_native_keyring_store::Store::new().ok()?;
            let entry = store.build("github", "oauth", None).ok()?;
            entry.get_password().ok()?
        }
        #[cfg(not(target_os = "android"))]
        fs::read_to_string(token_path().ok()?).ok()?
    };
    serde_json::from_str(&saved).ok().or_else(|| {
        // Migrate the access-token-only format used by earlier app builds.
        let access_token = saved.trim();
        (!access_token.is_empty()).then(|| TokenSet {
            access_token: access_token.to_owned(),
            expires_at: None,
            refresh_token: None,
            refresh_expires_at: None,
        })
    })
}

pub fn sign_out() -> Result<(), String> {
    #[cfg(target_os = "android")]
    {
        use keyring_core::api::CredentialStoreApi;
        let store =
            android_native_keyring_store::Store::new().map_err(|error| error.to_string())?;
        let entry = store
            .build("github", "oauth", None)
            .map_err(|error| error.to_string())?;
        return match entry.delete_credential() {
            Ok(()) | Err(keyring_core::Error::NoEntry) => Ok(()),
            Err(error) => Err(error.to_string()),
        };
    }
    #[cfg(not(target_os = "android"))]
    {
        let path = token_path()?;
        if path.exists() {
            fs::remove_file(path).map_err(|error| error.to_string())?;
        }
        Ok(())
    }
}

fn save_tokens(tokens: &TokenSet) -> Result<(), String> {
    let serialized = serde_json::to_string(tokens).map_err(|error| error.to_string())?;
    #[cfg(target_os = "android")]
    {
        use keyring_core::api::CredentialStoreApi;
        let store =
            android_native_keyring_store::Store::new().map_err(|error| error.to_string())?;
        let entry = store
            .build("github", "oauth", None)
            .map_err(|error| error.to_string())?;
        return entry
            .set_password(&serialized)
            .map_err(|error| error.to_string());
    }
    #[cfg(not(target_os = "android"))]
    {
        let path = token_path()?;
        fs::create_dir_all(path.parent().expect("token path has parent"))
            .map_err(|error| error.to_string())?;
        let temporary = path.with_extension("tmp");
        fs::write(&temporary, serialized).map_err(|error| error.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&temporary, fs::Permissions::from_mode(0o600))
                .map_err(|error| error.to_string())?;
        }
        fs::rename(temporary, path).map_err(|error| error.to_string())
    }
}

impl TokenResponse {
    fn into_token_set(self, previous: Option<&TokenSet>) -> Result<TokenSet, String> {
        if let Some(access_token) = self.access_token {
            let now = now_secs();
            return Ok(TokenSet {
                access_token,
                expires_at: self.expires_in.map(|seconds| now.saturating_add(seconds)),
                refresh_token: self
                    .refresh_token
                    .or_else(|| previous.and_then(|tokens| tokens.refresh_token.clone())),
                refresh_expires_at: self
                    .refresh_token_expires_in
                    .map(|seconds| now.saturating_add(seconds))
                    .or_else(|| previous.and_then(|tokens| tokens.refresh_expires_at)),
            });
        }
        let error = self.error.unwrap_or_else(|| "unknown_error".to_owned());
        let description = self
            .error_description
            .unwrap_or_else(|| match error.as_str() {
                "bad_refresh_token" => {
                    "The GitHub refresh token expired. Sign in to GitHub again.".to_owned()
                }
                _ => format!("GitHub token refresh failed: {error}"),
            });
        Err(description)
    }
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

#[cfg(not(target_os = "android"))]
fn token_path() -> Result<PathBuf, String> {
    Ok(crate::repository::app_data_dir()?.join("github-token"))
}
