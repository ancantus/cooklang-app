# GitHub authentication

The app accesses GitHub repositories over HTTPS. Public repositories work
without signing in. Private repositories use GitHub OAuth and the access token
is supplied to `gix` through its credential callback; credentials are never
added to the repository URL or Git config.

## How credentials are handled

There are two different GitHub values involved:

- **OAuth App Client ID** identifies the build's OAuth app. It is compiled into
  the app from `GITHUB_OAUTH_CLIENT_ID`. The ID is public OAuth configuration,
  not an access credential, but each fork should use its own OAuth App and ID
  so the fork has its own GitHub identity and authorization grant.
- **User access token** is issued after a user approves the app's device code.
  It is acquired at runtime, kept in the app's private data directory, and
  passed to HTTPS Git operations. It is not a build input and must not be
  embedded in an APK: a build-time token would be shared with every user of
  that APK and could grant access to the builder's repositories.

The OAuth App requests `repo offline_access` so users can read private
repositories and the app receives refresh tokens. GitHub's `repo` scope is
broader than this read-only client needs. Only use the resulting token in an
app build that the authorized user controls. Users can revoke the app grant
from GitHub Settings → Applications.

## Register an OAuth App on GitHub

Do this for the upstream app and separately for each fork that wants GitHub
sign-in:

1. Sign in to the GitHub account that will own the OAuth App.
2. Open **Settings → Developer settings → OAuth Apps → New OAuth App**.
3. Enter an application name and homepage URL. These are shown during approval.
4. Set **Authorization callback URL** to `https://github.com`. The app uses
   GitHub's device authorization flow, so it does not use this callback URL.
5. Create the app, open its settings, and enable **Device Flow**.
6. Copy the app's **Client ID**. Do not create or ship a client secret; native
   apps cannot keep a client secret confidential.

GitHub's reference: [Authorizing OAuth apps](https://docs.github.com/en/apps/oauth-apps/building-oauth-apps/authorizing-oauth-apps).

## Inject the Client ID at build time

`src/auth.rs` reads `GITHUB_OAUTH_CLIENT_ID` using Rust's `option_env!`, so the
value must be in the environment when Cargo compiles the app. If it is absent,
the app still builds, but sign-in reports that GitHub sign-in is not
configured.

For a local build, put the Client ID on one line in the ignored file
`.github-oauth-client-id` at the repository root, then source the environment
setup as usual:

```sh
printf '%s\n' 'your-oauth-app-client-id' > .github-oauth-client-id
source ./android-env.sh
dx bundle --android --package-types apk
```

`android-env.sh` reads that file and exports `GITHUB_OAUTH_CLIENT_ID` without
printing it. An already-set environment variable takes precedence, so CI can
inject its own fork-specific value from a secret store without creating the
local file.

For CI, read the Client ID from the CI secret store and export it only in the
build job, for example:

```sh
export GITHUB_OAUTH_CLIENT_ID="$CI_GITHUB_OAUTH_CLIENT_ID"
source ./android-env.sh
dx bundle --android --release --package-types apk
```

Configure `CI_GITHUB_OAUTH_CLIENT_ID` as a masked/protected CI secret or
variable. Do not commit the Client ID in source or in `android-env.sh`. Although
the Client ID is public, injecting it this way keeps the build configuration
consistent and lets each fork use its own value. A fork should register its
own OAuth App, enable Device Flow, and configure its own build secret.

The value is compiled into the binary, so changing the build secret requires
rebuilding the APK. Never use the same process to inject a GitHub user access
token, personal access token, or client secret into a distributed APK.

## Sign-in flow in the app

1. The setup screen requests a device code from GitHub using the build's Client
   ID and `repo offline_access` scopes.
2. The app shows GitHub's verification URL and user code.
3. The user opens the URL in a browser and approves the OAuth App.
4. The app polls GitHub until authorization completes, then stores the access
   token, its expiry, and the refresh token in Android Keystore-backed storage.
5. Before clone or refresh, the app checks the access-token expiry. If it is
   close to expiry, it exchanges the refresh token with GitHub, saves the new
   access/refresh token pair, and then uses the new access token only in the
   `gix` credential callback for `github.com` HTTPS requests.
6. **Sign out of GitHub** deletes the locally saved token. It does not revoke
   the authorization grant on GitHub; revoke that from GitHub Settings →
   Applications.

On GitHub.com, expiring access tokens last eight hours. Refresh tokens rotate
when used and remain valid for six months without use; regular app use refreshes
them automatically, so users do not need to sign in for each app launch or Git
operation. If the app is unused until its refresh token expires, or the user
revokes access, sign-in is required again. GitHub requires newly registered
OAuth Apps to use expiring tokens starting January 5, 2027; requesting
`offline_access` opts into expiring tokens already. [GitHub documents token
expiration and refresh](https://docs.github.com/en/apps/oauth-apps/building-oauth-apps/authorizing-oauth-apps#expiring-access-tokens).

On Android, the token pair is stored through Android `SharedPreferences`
encrypted with a key managed by Android Keystore. It is scoped to this app and
is removed when the app data is cleared or the app is uninstalled. The store
does not currently require biometric/device unlock for each access. On
non-Android builds, the development fallback stores the token pair in the app
data directory.

## Troubleshooting

- **“GitHub sign-in is not configured”**: export the Client ID before building;
  then rebuild and reinstall.
- **GitHub says the device flow is unavailable**: enable **Device Flow** in the
  OAuth App settings and build with that app's Client ID.
- **Private repository access fails**: check that the user approved the right
  OAuth App, the repository is accessible to that GitHub account, and any
  organization approval or SSO requirements are satisfied.
- **The code expired**: start sign-in again and approve the new code before it
  expires.
