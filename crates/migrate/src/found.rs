//! What a scan finds: the apps and their accounts.

use hyperbox_core::contract::model::Security;
use std::path::PathBuf;

/// A mail app that Hyperbox can find accounts in. Each [`MailClient`](crate::MailClient) names
/// its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct App {
    /// A short key that does not change ("claws"): QML and the tests know an app by it.
    pub id: &'static str,
    /// The app's own name, for the UI ("Claws Mail").
    pub name: &'static str,
}

/// How the app is installed: each install keeps its files in other folders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Install {
    /// A package of the system, a tarball, a Homebrew formula, a macOS app or a Windows
    /// installer.
    Native,
    /// A Flatpak, by its app ID ("org.gnome.Geary"): its own folders are in `~/.var/app/<id>`.
    Flatpak(&'static str),
    /// A Snap, by its name ("thunderbird"): its own folders are in `~/snap/<name>`.
    Snap(&'static str),
    /// A Microsoft Store (MSIX) app, by its package family name
    /// ("eMClient.20054CA46072C_veq4nz3ze5v72"): its own folders are in
    /// `%LOCALAPPDATA%\Packages\<family>`.
    Store(&'static str),
}

/// One profile of one app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundApp {
    pub app: App,
    pub install: Install,
    /// The profile folder (Thunderbird), or the app's config folder.
    pub profile: PathBuf,
    /// The profile's name when the app has several ("default-release"), else empty.
    pub profile_name: String,
    pub accounts: Vec<FoundAccount>,
    pub problems: Vec<ScanProblem>,
}

/// Something the scan could not read.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ScanProblem {
    /// A config file that exists but did not read (no permission, too large), or the folder
    /// of config files that does not open (no permission, a link that loops).
    Unreadable { path: PathBuf },
}

/// An account of another app: its settings, never its password or token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundAccount {
    pub address: String,
    pub display_name: Option<String>,
    /// The other app's name for the account ("Work").
    pub label: String,
    pub kind: AccountKind,
    pub sign_in: SignIn,
    /// The account's other identities.
    pub other_addresses: Vec<String>,
}

impl FoundAccount {
    /// Why the person must check the server settings before Hyperbox adds the account, or
    /// `None`. A missing value comes first: with it, no security can be checked.
    pub fn check(&self) -> Option<Check> {
        let AccountKind::Imap { imap, smtp } = &self.kind else {
            return None;
        };
        let servers = || std::iter::once(imap).chain(smtp);
        if smtp.is_none() || servers().any(Server::is_missing_a_value) {
            Some(Check::Missing)
        } else if servers().any(|s| s.security.is_none()) {
            Some(Check::Security)
        } else {
            None
        }
    }

    /// The person must check the server settings first ([`FoundAccount::check`]).
    pub fn needs_check(&self) -> bool {
        self.check().is_some()
    }
}

/// Why the server settings of an account need the person's check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Check {
    /// A server has no host or no port, or there is no SMTP server.
    Missing,
    /// A server has no encryption, and Hyperbox has no plain-text option.
    Security,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccountKind {
    Imap {
        imap: Server,
        smtp: Option<Server>,
    },
    /// Gmail: Hyperbox signs in with Google.
    Google,
    /// Outlook and Microsoft 365: Hyperbox signs in with Microsoft.
    Microsoft,
    /// A POP account. Hyperbox does not read POP, so the account is shown but not added.
    Pop,
}

/// A server and the login name on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    pub host: String,
    pub port: u16,
    /// `None`: the other app connects without encryption, which Hyperbox does not offer.
    pub security: Option<Security>,
    pub user: String,
}

impl Server {
    fn is_missing_a_value(&self) -> bool {
        self.host.trim().is_empty() || self.port == 0
    }
}

/// How the other app signs in. Hyperbox asks again in every case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignIn {
    Password,
    OAuth,
    /// Kerberos, NTLM, a client certificate: the person must pick a sign-in.
    Other,
}
