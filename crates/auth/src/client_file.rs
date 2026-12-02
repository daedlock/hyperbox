//! A person's own Google OAuth client: the JSON file that Google Cloud gives for a client
//! (`client_secret_….json`), read and kept as the profile's `google.env`.
//!
//! Google writes a Desktop app client under `installed` and a Web application client under
//! `web`. Only a Desktop app client can use the loopback redirect. The kept file has the lines
//! that [`OAuthClient::from_config_for`](crate::OAuthClient::from_config_for) reads, and the
//! project ID, so the setup can name the project. It is private (mode 600), as the loader asks.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;

use serde::Deserialize;
use zeroize::Zeroizing;

use crate::config::{CLIENT_ID_VAR, CLIENT_SECRET_VAR, parse_env};
use crate::issuers::GOOGLE;

/// The line in `google.env` with the Google Cloud project of an imported client.
pub const PROJECT_ID_VAR: &str = "HYPERBOX_GOOGLE_PROJECT_ID";

/// A client file from Google Cloud is a few hundred bytes; a larger file is not one.
const MAX_FILE: usize = 64 * 1024;

/// A Desktop app client from a client file.
pub struct ImportedClient {
    pub client_id: String,
    pub project_id: String,
    secret: Zeroizing<String>,
}

/// Why a file is not a client Hyperbox can use. The texts never quote the file: it holds a
/// secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportError {
    /// Not a Google client file.
    NotClient,
    /// A Web application client: its redirect is a web address, not this computer.
    WebClient,
}

#[derive(Deserialize)]
struct ClientFile {
    installed: Option<Client>,
    web: Option<Client>,
}

#[derive(Deserialize)]
struct Client {
    #[serde(default)]
    client_id: String,
    #[serde(default)]
    client_secret: String,
    #[serde(default)]
    project_id: String,
}

/// Reads a client file that Google Cloud gives.
pub fn read_google_client(bytes: &[u8]) -> Result<ImportedClient, ImportError> {
    if bytes.len() > MAX_FILE {
        return Err(ImportError::NotClient);
    }
    let file: ClientFile = serde_json::from_slice(bytes).map_err(|_| ImportError::NotClient)?;
    let client = match (file.installed, file.web) {
        (Some(client), _) => client,
        (None, Some(web)) if usable(&web.client_id) => return Err(ImportError::WebClient),
        _ => return Err(ImportError::NotClient),
    };
    let fields = [&client.client_id, &client.client_secret, &client.project_id];
    if !fields.into_iter().all(|f| usable(f)) {
        return Err(ImportError::NotClient);
    }
    Ok(ImportedClient {
        client_id: client.client_id,
        project_id: client.project_id,
        secret: Zeroizing::new(client.client_secret),
    })
}

/// A value that fits on one `KEY=VALUE` line and reads back the same.
fn usable(value: &str) -> bool {
    let trimmed = value.trim();
    !trimmed.is_empty()
        && trimmed == value
        && value.len() <= 1024
        && !value
            .chars()
            .any(|c| c.is_control() || c == '"' || c == '\'')
}

/// Keeps `client` as `google.env` in `home`: written to a private temporary file, then renamed,
/// so a cut leaves the old file or the new one. Sign-ins and token refreshes use it from then on.
pub fn save_google_client(client: &ImportedClient, home: &Path) -> io::Result<()> {
    fs::create_dir_all(home)?;
    let file = home.join(GOOGLE.client_file);
    let tmp = home.join(format!("{}.hyperbox-tmp", GOOGLE.client_file));
    let text = Zeroizing::new(format!(
        "# Your own Google app, from its client file.\n\
         {CLIENT_ID_VAR}={}\n{CLIENT_SECRET_VAR}={}\n{PROJECT_ID_VAR}={}\n",
        client.client_id,
        client.secret.as_str(),
        client.project_id
    ));
    let mut out = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)?;
    // A temporary file left by an earlier cut keeps its mode: make it private again.
    out.set_permissions(fs::Permissions::from_mode(0o600))?;
    out.write_all(text.as_bytes())?;
    out.sync_all()?;
    drop(out);
    fs::rename(&tmp, &file)
}

/// The project of the imported client in `home`'s `google.env`, when it holds one. A client
/// file written by hand has no project line: it is not the person's imported app.
pub fn own_google_project(home: &Path) -> Option<String> {
    let text = fs::read_to_string(home.join(GOOGLE.client_file)).ok()?;
    parse_env(&text)
        .into_iter()
        .find(|(k, _)| k == PROJECT_ID_VAR)
        .map(|(_, v)| v)
        .filter(|v| !v.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OAuthClient;

    const DESKTOP: &str = r#"{"installed":{"client_id":"802113947286-fake.apps.googleusercontent.com","project_id":"hyperbox-me-48213","auth_uri":"https://accounts.google.com/o/oauth2/auth","token_uri":"https://oauth2.googleapis.com/token","client_secret":"GOCSPX-fake-secret","redirect_uris":["http://localhost"]}}"#;
    const WEB: &str = r#"{"web":{"client_id":"802113947286-web.apps.googleusercontent.com","project_id":"hyperbox-me-48213","client_secret":"GOCSPX-fake-secret","redirect_uris":["https://example.com/callback"]}}"#;

    #[test]
    fn reads_a_desktop_app_client() {
        let client = read_google_client(DESKTOP.as_bytes()).unwrap();
        assert_eq!(
            client.client_id,
            "802113947286-fake.apps.googleusercontent.com"
        );
        assert_eq!(client.project_id, "hyperbox-me-48213");
        assert_eq!(client.secret.as_str(), "GOCSPX-fake-secret");
    }

    #[test]
    fn a_web_client_is_named_as_one() {
        assert_eq!(
            read_google_client(WEB.as_bytes()).err(),
            Some(ImportError::WebClient)
        );
    }

    #[test]
    fn other_files_are_not_clients() {
        let huge = format!(
            "{{\"installed\":{{\"client_id\":\"{}\"}}}}",
            "a".repeat(70_000)
        );
        for bad in [
            "",
            "not json",
            "{}",
            "[1, 2]",
            r#"{"notes": "hello"}"#,
            r#"{"installed": {}}"#,
            r#"{"installed": {"client_id": "id", "project_id": "p"}}"#,
            r#"{"installed": {"client_id": "id\nX=1", "client_secret": "s", "project_id": "p"}}"#,
            r#"{"installed": {"client_id": " id", "client_secret": "s", "project_id": "p"}}"#,
            r#"{"installed": "x"}"#,
            r#"{"web": {}}"#,
            &huge,
        ] {
            assert_eq!(
                read_google_client(bad.as_bytes()).err(),
                Some(ImportError::NotClient),
                "{bad:.40}"
            );
        }
    }

    #[test]
    fn the_saved_client_is_private_and_the_loader_reads_it() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        // A client file written by hand, readable by others, is replaced.
        fs::create_dir_all(&home).unwrap();
        fs::write(home.join("google.env"), "HYPERBOX_GOOGLE_CLIENT_ID=old\n").unwrap();
        fs::set_permissions(home.join("google.env"), fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(own_google_project(&home), None);

        let client = read_google_client(DESKTOP.as_bytes()).unwrap();
        save_google_client(&client, &home).unwrap();
        let file = home.join("google.env");
        let mode = fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        assert!(!home.join("google.env.hyperbox-tmp").exists());

        let loaded = OAuthClient::load(&GOOGLE, |_| None, &file).unwrap();
        assert_eq!(loaded.id, client.client_id);
        assert_eq!(loaded.secret.as_deref(), Some("GOCSPX-fake-secret"));
        assert_eq!(
            own_google_project(&home).as_deref(),
            Some("hyperbox-me-48213")
        );
    }

    #[test]
    fn no_file_is_no_own_project() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(own_google_project(dir.path()), None);
    }
}
