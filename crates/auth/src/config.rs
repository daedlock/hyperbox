//! The OAuth client of an issuer: it comes from configuration, never from source code.
//!
//! [`OAuthClient::from_config_for`] reads the environment first (the profile's
//! [`client_id_var`](crate::OAuthProfile::client_id_var) and, for a client with a secret, its
//! secret variable), else the client file `$XDG_CONFIG_HOME/hyperbox/<file>` (or
//! `~/.config/hyperbox/<file>`; `Hyperbox/` also works): `KEY=VALUE` lines with the same names.
//! Until the release after the rename from Hushbox (2026-11-28), the old names still work when the
//! new ones are not there: `HUSHBOX_…` variables and keys, and the folders `hushbox/` and
//! `Hushbox/` (the app moves them to the new name at start).
//! Google's file is `google.env` ([`CLIENT_ID_VAR`], [`CLIENT_SECRET_VAR`]); Microsoft's is
//! `microsoft.env` ([`MICROSOFT_CLIENT_ID_VAR`](crate::MICROSOFT_CLIENT_ID_VAR)). The file must
//! be private (mode 600): a file that other users can read is refused.
//! Without either, a release build uses the client it was built with ([`BUILT_IN`]): the release
//! pipeline sets the same variables at build time.

use std::fmt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use hyperbox_core::contract::{Error, Result};
use url::Url;

use crate::issuers::{ClientKind, GOOGLE, OAuthProfile, PROFILES};

/// The environment variable with the client id of the Hyperbox "Desktop app" OAuth client.
pub const CLIENT_ID_VAR: &str = "HYPERBOX_GOOGLE_CLIENT_ID";
/// The environment variable with the client secret Google issues to that client. Google says it
/// is not a secret for installed apps, but its token endpoint asks for it.
pub const CLIENT_SECRET_VAR: &str = "HYPERBOX_GOOGLE_CLIENT_SECRET";

/// The clients this build carries: (variable, value) pairs from the build environment (`build.rs`).
/// Empty in a build without them.
const BUILT_IN: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/built_in_clients.rs"));

/// Google requires this scope for IMAP and SMTP XOAUTH2.
pub const GMAIL_SCOPE: &str = "https://mail.google.com/";

/// Read calendar lists and events, including calendars shared with the account.
pub const CALENDAR_READONLY_SCOPE: &str = "https://www.googleapis.com/auth/calendar.readonly";

/// Create events on calendars the account can write, including shared calendars.
pub const CALENDAR_EVENTS_SCOPE: &str = "https://www.googleapis.com/auth/calendar.events";

/// An OAuth client registered at one issuer.
#[derive(Clone)]
pub struct OAuthClient {
    pub(crate) profile: &'static OAuthProfile,
    pub(crate) id: String,
    pub(crate) secret: Option<String>,
}

impl OAuthClient {
    /// An empty `id` is [`Error::Invalid`]; an empty `secret` is no secret. A public client
    /// ([`ClientKind::Public`]) never keeps one.
    pub fn new(
        profile: &'static OAuthProfile,
        id: impl Into<String>,
        secret: Option<String>,
    ) -> Result<Self> {
        let id = id.into().trim().to_owned();
        if id.is_empty() {
            return Err(not_set_up());
        }
        let secret = secret
            .filter(|_| matches!(profile.client, ClientKind::WithSecret { .. }))
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        Ok(Self {
            profile,
            id,
            secret,
        })
    }

    /// From the profile's variables. Without a client id, sign-in cannot start:
    /// [`Error::Invalid`].
    fn from_vars(
        profile: &'static OAuthProfile,
        var: impl Fn(&str) -> Option<String>,
    ) -> Result<Self> {
        let secret = match profile.client {
            ClientKind::WithSecret { var: name } => var(name),
            ClientKind::Public => None,
            // Its client id comes from its registration, not from the configuration.
            ClientKind::DynamicRegistration { .. } => return Err(not_set_up()),
        };
        Self::new(
            profile,
            var(profile.client_id_var).ok_or_else(not_set_up)?,
            secret,
        )
    }

    /// The environment first; without a client id there, the client file (see the module
    /// docs). The file is read at each call, so a file made while Hyperbox runs works at once.
    pub fn from_config_for(
        profile: &'static OAuthProfile,
    ) -> std::result::Result<Self, ClientError> {
        let var = hyperbox_core::env::var;
        let dir = |name: &str| std::env::var_os(name).map(PathBuf::from);
        Self::load(
            profile,
            var,
            &client_files(profile.client_file, dir("XDG_CONFIG_HOME"), dir("HOME")),
        )
        .or_else(|e| match e {
            ClientError::NotSetUp { .. } => Self::built_in(profile, BUILT_IN).ok_or(e),
            e => Err(e),
        })
    }

    /// The client of a release build, when it was built with one for `profile`. A file that is
    /// there but wrong stays an error: the person meant to use it.
    fn built_in(profile: &'static OAuthProfile, pairs: &[(&str, &str)]) -> Option<Self> {
        let value = |name: &str| {
            pairs
                .iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| (*v).to_owned())
        };
        Self::from_vars(profile, value).ok()
    }

    /// From the variables when they name a client id, else from the first of `files` that is
    /// there.
    fn load(
        profile: &'static OAuthProfile,
        var: impl Fn(&str) -> Option<String>,
        files: &[PathBuf],
    ) -> std::result::Result<Self, ClientError> {
        let not_set_up = || ClientError::NotSetUp {
            file: files.first().cloned().unwrap_or_default(),
        };
        if var(profile.client_id_var).is_some_and(|id| !id.trim().is_empty()) {
            return Self::from_vars(profile, var).map_err(|_| not_set_up());
        }
        match files.iter().find(|f| f.symlink_metadata().is_ok()) {
            Some(file) => Self::from_file(profile, file),
            None => Err(not_set_up()),
        }
    }

    /// Reads a client file. Error texts never quote the file's lines: they hold the secret.
    fn from_file(
        profile: &'static OAuthProfile,
        file: &Path,
    ) -> std::result::Result<Self, ClientError> {
        let unreadable = |reason: String| ClientError::Unreadable {
            file: file.to_owned(),
            reason,
        };
        let meta = std::fs::metadata(file).map_err(|e| unreadable(e.kind().to_string()))?;
        if !meta.is_file() {
            return Err(unreadable("it is not a file".into()));
        }
        let mode = meta.permissions().mode() & 0o777;
        if mode & 0o077 != 0 {
            return Err(ClientError::Exposed {
                file: file.to_owned(),
                mode,
            });
        }
        let text = std::fs::read_to_string(file).map_err(|e| unreadable(e.kind().to_string()))?;
        let pairs = parse_env(&text);
        let value = |name: &str| {
            pairs
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.clone())
        };
        let get =
            |name: &str| value(name).or_else(|| value(&hyperbox_core::env::legacy_name(name)?));
        Self::from_vars(profile, get)
            .map_err(|_| unreadable(format!("it has no {} line", profile.client_id_var)))
    }
}

/// Google's client: the constructors of [`OAuthClient`] for the [`GOOGLE`] profile, under the
/// name its callers use.
pub struct GoogleClient;

impl GoogleClient {
    // Named after the callers' `GoogleClient::new`; it returns the client, not `Self`.
    #[allow(clippy::new_ret_no_self)]
    pub fn new(id: impl Into<String>, secret: Option<String>) -> Result<OAuthClient> {
        OAuthClient::new(&GOOGLE, id, secret)
    }

    /// From [`CLIENT_ID_VAR`] and [`CLIENT_SECRET_VAR`].
    pub fn from_env() -> Result<OAuthClient> {
        OAuthClient::from_vars(&GOOGLE, hyperbox_core::env::var)
    }

    pub fn from_config() -> std::result::Result<OAuthClient, ClientError> {
        OAuthClient::from_config_for(&GOOGLE)
    }
}

/// Why there is no client. Each one has its own next step for the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientError {
    /// No client id in the environment and no client file. `file` is where to put one.
    NotSetUp { file: PathBuf },
    /// The client file can be read by other users (`mode` has group or other bits).
    Exposed { file: PathBuf, mode: u32 },
    /// The client file cannot be read, or has no client id.
    Unreadable { file: PathBuf, reason: String },
}

impl fmt::Display for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ClientError::NotSetUp { file } => {
                let profile = PROFILES
                    .iter()
                    .find(|p| file.file_name().is_some_and(|n| n == p.client_file));
                match profile.map(|p| (p.name, p.client_id_var, &p.client)) {
                    Some((name, id, ClientKind::WithSecret { var })) => write!(
                        f,
                        "{name} sign-in is not set up: put {id} and {var} in {} (mode 600), or \
                         set them in the environment",
                        file.display()
                    ),
                    Some((name, id, ClientKind::Public)) => write!(
                        f,
                        "{name} sign-in is not set up: put {id} in {} (mode 600), or set it in \
                         the environment",
                        file.display()
                    ),
                    // A registered client has no file.
                    Some((_, _, ClientKind::DynamicRegistration { .. })) | None => write!(
                        f,
                        "sign-in is not set up: put the client id in {} (mode 600)",
                        file.display()
                    ),
                }
            }
            ClientError::Exposed { file, mode } => write!(
                f,
                "{} can be read by other users (mode {mode:o}): run chmod 600 on it",
                file.display()
            ),
            ClientError::Unreadable { file, reason } => {
                write!(f, "cannot read {}: {reason}", file.display())
            }
        }
    }
}

impl std::error::Error for ClientError {}

impl From<ClientError> for Error {
    fn from(e: ClientError) -> Self {
        Error::Invalid(e.to_string())
    }
}

/// Where a client file `name` can be: `hyperbox/<name>`, then `Hyperbox/<name>`, then the old
/// `hushbox/<name>` and `Hushbox/<name>`, in `$XDG_CONFIG_HOME` (when it is an absolute path) or
/// else in `$HOME/.config`.
fn client_files(name: &str, config_home: Option<PathBuf>, home: Option<PathBuf>) -> Vec<PathBuf> {
    let base = config_home.filter(|d| d.is_absolute()).or_else(|| {
        home.filter(|h| !h.as_os_str().is_empty())
            .map(|h| h.join(".config"))
    });
    base.map(|b| {
        ["hyperbox", "Hyperbox", "hushbox", "Hushbox"]
            .iter()
            .map(|d| b.join(d).join(name))
            .collect()
    })
    .unwrap_or_default()
}

/// `KEY=VALUE` lines: blank lines and `#` comments are skipped, `export ` before a key is
/// allowed, and one pair of matching quotes around a value is removed. Other lines are skipped.
fn parse_env(text: &str) -> Vec<(String, String)> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| {
            let k = k.trim();
            let k = k.strip_prefix("export ").unwrap_or(k).trim();
            let v = v.trim();
            let v = ['"', '\'']
                .iter()
                .find_map(|q| v.strip_prefix(*q).and_then(|v| v.strip_suffix(*q)))
                .unwrap_or(v);
            (k.to_owned(), v.to_owned())
        })
        .collect()
}

/// The secret stays out of logs.
impl fmt::Debug for OAuthClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OAuthClient")
            .field("issuer", &self.profile.issuer)
            .field("id", &self.id)
            .field("secret", &self.secret.as_ref().map(|_| "…"))
            .finish()
    }
}

/// Names every issuer's variable: a bare client id does not say which issuer it is for.
fn not_set_up() -> Error {
    let vars: Vec<&str> = PROFILES.iter().map(|p| p.client_id_var).collect();
    Error::Invalid(format!(
        "Sign-in is not set up: set {} to the Hyperbox OAuth client",
        vars.join(" or ")
    ))
}

/// Where the consent page and the token endpoint are.
#[derive(Debug, Clone)]
pub struct Endpoints {
    /// The consent page that the browser opens.
    pub authorize: Url,
    /// Where the app trades a code or a refresh token for an access token.
    pub token: Url,
    /// The OpenID Connect userinfo endpoint.
    pub userinfo: Url,
}

impl Endpoints {
    /// Google's endpoints for installed apps.
    pub fn google() -> Self {
        GOOGLE.endpoints()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::issuers::{MICROSOFT, MICROSOFT_CLIENT_ID_VAR};

    fn vars<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| {
            pairs
                .iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| v.to_string())
        }
    }

    #[test]
    fn reads_the_client_from_the_variables() {
        let client = OAuthClient::from_vars(
            &GOOGLE,
            vars(&[
                (CLIENT_ID_VAR, " id.apps.example.com "),
                (CLIENT_SECRET_VAR, "s3"),
            ]),
        )
        .unwrap();
        assert_eq!(client.id, "id.apps.example.com");
        assert_eq!(client.secret.as_deref(), Some("s3"));
    }

    #[test]
    fn the_secret_is_optional() {
        let client = OAuthClient::from_vars(
            &GOOGLE,
            vars(&[(CLIENT_ID_VAR, "id"), (CLIENT_SECRET_VAR, "")]),
        )
        .unwrap();
        assert_eq!(client.secret, None);
    }

    #[test]
    fn no_client_id_is_invalid_and_says_what_to_set() {
        for pairs in [&[][..], &[(CLIENT_ID_VAR, "  ")][..]] {
            match OAuthClient::from_vars(&GOOGLE, vars(pairs)) {
                Err(Error::Invalid(m)) => assert!(m.contains(CLIENT_ID_VAR), "{m}"),
                other => panic!("expected Invalid, got {other:?}"),
            }
        }
    }

    /// A temporary folder for one test, removed at the end.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "hyperbox-auth-config-{name}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        /// Writes `<folder>/google.env` with this mode.
        fn client_file(&self, folder: &str, text: &str, mode: u32) -> PathBuf {
            let file = self.0.join(folder).join("google.env");
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, text).unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode)).unwrap();
            file
        }

        fn files(&self) -> Vec<PathBuf> {
            client_files("google.env", Some(self.0.clone()), None)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const FILE: &str = "# The Hyperbox Desktop client\n\
        HYPERBOX_GOOGLE_CLIENT_ID=fake-id.apps.example.com\n\
        export HYPERBOX_GOOGLE_CLIENT_SECRET=\"fake-secret\"\n";

    #[test]
    fn the_client_file_is_in_the_config_folder() {
        let files = client_files("google.env", Some("/cfg".into()), Some("/home/me".into()));
        assert_eq!(
            files,
            [
                PathBuf::from("/cfg/hyperbox/google.env"),
                PathBuf::from("/cfg/Hyperbox/google.env"),
                PathBuf::from("/cfg/hushbox/google.env"),
                PathBuf::from("/cfg/Hushbox/google.env")
            ]
        );
        // An empty or relative XDG_CONFIG_HOME is ignored, as the XDG spec says.
        for config in [None, Some(PathBuf::from("")), Some(PathBuf::from("cfg"))] {
            let files = client_files("google.env", config, Some("/home/me".into()));
            assert_eq!(
                files[0],
                PathBuf::from("/home/me/.config/hyperbox/google.env")
            );
        }
        assert!(client_files("google.env", None, None).is_empty());
    }

    #[test]
    fn reads_the_client_file() {
        let dir = TempDir::new("reads");
        dir.client_file("hyperbox", FILE, 0o600);
        let client = OAuthClient::load(&GOOGLE, vars(&[]), &dir.files()).unwrap();
        assert_eq!(client.id, "fake-id.apps.example.com");
        assert_eq!(client.secret.as_deref(), Some("fake-secret"));
    }

    #[test]
    fn the_capitalized_folder_works_too() {
        let dir = TempDir::new("capital");
        dir.client_file("Hyperbox", FILE, 0o400);
        let client = OAuthClient::load(&GOOGLE, vars(&[]), &dir.files()).unwrap();
        assert_eq!(client.id, "fake-id.apps.example.com");
    }

    /// A client file made before the rename from Hushbox: the old folder and the old keys.
    #[test]
    fn the_old_folder_and_the_old_keys_still_work() {
        let dir = TempDir::new("legacy");
        let old = "HUSHBOX_GOOGLE_CLIENT_ID=old-id.apps.example.com\n\
            HUSHBOX_GOOGLE_CLIENT_SECRET=old-secret\n";
        dir.client_file("hushbox", old, 0o600);
        let client = OAuthClient::load(&GOOGLE, vars(&[]), &dir.files()).unwrap();
        assert_eq!(client.id, "old-id.apps.example.com");
        assert_eq!(client.secret.as_deref(), Some("old-secret"));
        // The new folder comes first, and in a file a new key comes before an old one.
        dir.client_file(
            "hyperbox",
            &format!("HUSHBOX_GOOGLE_CLIENT_ID=old-id\n{FILE}"),
            0o600,
        );
        let client = OAuthClient::load(&GOOGLE, vars(&[]), &dir.files()).unwrap();
        assert_eq!(client.id, "fake-id.apps.example.com");
        assert_eq!(client.secret.as_deref(), Some("fake-secret"));
    }

    #[test]
    fn the_environment_comes_before_the_file() {
        let dir = TempDir::new("env-first");
        dir.client_file("hyperbox", FILE, 0o644);
        let env = [(CLIENT_ID_VAR, "env-id"), (CLIENT_SECRET_VAR, "env-secret")];
        let client = OAuthClient::load(&GOOGLE, vars(&env), &dir.files()).unwrap();
        assert_eq!(client.id, "env-id");
        assert_eq!(client.secret.as_deref(), Some("env-secret"));
        // An empty variable is no client id: the file counts.
        let client = OAuthClient::load(&GOOGLE, vars(&[(CLIENT_ID_VAR, " ")]), &dir.files());
        assert!(
            matches!(client, Err(ClientError::Exposed { .. })),
            "{client:?}"
        );
    }

    #[test]
    fn a_file_others_can_read_is_refused() {
        let dir = TempDir::new("exposed");
        for mode in [0o644, 0o640, 0o604, 0o660, 0o601] {
            let file = dir.client_file("hyperbox", FILE, mode);
            match OAuthClient::load(&GOOGLE, vars(&[]), &dir.files()) {
                Err(e @ ClientError::Exposed { .. }) => {
                    assert_eq!(e, ClientError::Exposed { file, mode });
                    let text = e.to_string();
                    assert!(text.contains("chmod 600"), "{text}");
                    assert!(!text.contains("fake-secret"), "{text}");
                }
                other => panic!("mode {mode:o}: expected Exposed, got {other:?}"),
            }
        }
    }

    #[test]
    fn no_file_and_no_variable_says_where_the_file_goes() {
        let dir = TempDir::new("missing");
        match OAuthClient::load(&GOOGLE, vars(&[]), &dir.files()) {
            Err(e @ ClientError::NotSetUp { .. }) => {
                let text = e.to_string();
                assert!(text.contains("hyperbox/google.env"), "{text}");
                assert!(text.contains(CLIENT_ID_VAR), "{text}");
            }
            other => panic!("expected NotSetUp, got {other:?}"),
        }
    }

    #[test]
    fn a_built_in_client_is_found_by_its_profiles_variables() {
        let pairs = [
            (CLIENT_ID_VAR, "built-in.apps.example.com"),
            (CLIENT_SECRET_VAR, "built-in-secret"),
            (MICROSOFT_CLIENT_ID_VAR, "ms-built-in"),
        ];
        let google = OAuthClient::built_in(&GOOGLE, &pairs).unwrap();
        assert_eq!(google.id, "built-in.apps.example.com");
        assert_eq!(google.secret.as_deref(), Some("built-in-secret"));
        let microsoft = OAuthClient::built_in(&MICROSOFT, &pairs).unwrap();
        assert_eq!(
            (microsoft.id.as_str(), microsoft.secret),
            ("ms-built-in", None)
        );
        assert!(OAuthClient::built_in(&GOOGLE, &pairs[2..]).is_none());
        assert!(OAuthClient::built_in(&GOOGLE, &[]).is_none());
    }

    #[test]
    fn a_file_without_a_client_id_is_unreadable_and_not_quoted() {
        let dir = TempDir::new("no-id");
        dir.client_file(
            "hyperbox",
            "HYPERBOX_GOOGLE_CLIENT_SECRET=fake-secret\nnot a pair\n",
            0o600,
        );
        match OAuthClient::load(&GOOGLE, vars(&[]), &dir.files()) {
            Err(e @ ClientError::Unreadable { .. }) => {
                let text = e.to_string();
                assert!(text.contains(CLIENT_ID_VAR), "{text}");
                assert!(!text.contains("fake-secret"), "{text}");
            }
            other => panic!("expected Unreadable, got {other:?}"),
        }
    }

    #[test]
    fn parses_env_lines() {
        let pairs = parse_env(
            "\n# comment\n A = 1 \nexport B='two words'\nC=\"x=y\"\nD=\"unclosed\nno pair\n",
        );
        let want: Vec<(String, String)> = [
            ("A", "1"),
            ("B", "two words"),
            ("C", "x=y"),
            ("D", "\"unclosed"),
        ]
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        assert_eq!(pairs, want);
    }

    #[test]
    fn debug_hides_the_secret() {
        let client = GoogleClient::new("id", Some("hidden-value".into())).unwrap();
        assert!(!format!("{client:?}").contains("hidden-value"));
    }

    #[test]
    fn a_microsoft_client_is_public_and_has_its_own_file() {
        let dir = TempDir::new("microsoft");
        let file = dir.0.join("hyperbox").join("microsoft.env");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(
            &file,
            "HYPERBOX_MICROSOFT_CLIENT_ID=00000000-0000-0000-0000-000000000001\n\
             HYPERBOX_GOOGLE_CLIENT_SECRET=not-for-microsoft\n",
        )
        .unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
        let files = client_files(MICROSOFT.client_file, Some(dir.0.clone()), None);
        let client = OAuthClient::load(&MICROSOFT, vars(&[]), &files).unwrap();
        assert_eq!(client.id, "00000000-0000-0000-0000-000000000001");
        assert_eq!(client.secret, None);
        // A Google client in the environment is not a Microsoft client.
        let google = [(CLIENT_ID_VAR, "google-id"), (CLIENT_SECRET_VAR, "s")];
        let client = OAuthClient::load(&MICROSOFT, vars(&google), &files).unwrap();
        assert_eq!(client.id, "00000000-0000-0000-0000-000000000001");
        // A public client drops a secret it is given.
        assert_eq!(
            OAuthClient::new(&MICROSOFT, "id", Some("s".into()))
                .unwrap()
                .secret,
            None
        );
    }

    #[test]
    fn no_microsoft_client_names_its_variable_and_file() {
        let dir = TempDir::new("microsoft-missing");
        let files = client_files(MICROSOFT.client_file, Some(dir.0.clone()), None);
        let e = OAuthClient::load(&MICROSOFT, vars(&[]), &files).unwrap_err();
        let text = e.to_string();
        assert!(text.starts_with("Microsoft sign-in"), "{text}");
        assert!(text.contains("HYPERBOX_MICROSOFT_CLIENT_ID"), "{text}");
        assert!(text.contains("hyperbox/microsoft.env"), "{text}");
        assert!(!text.contains(CLIENT_SECRET_VAR), "{text}");
    }
}
