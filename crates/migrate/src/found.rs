//! What a scan finds: the apps and their accounts.

use hyperbox_core::contract::model::Security;
use std::path::PathBuf;

/// A mail app that Hyperbox can find accounts in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum App {
    Thunderbird,
    Betterbird,
    SeaMonkey,
    Geary,
    KMail,
    Evolution,
    ClawsMail,
}

impl App {
    /// The app's own name, for the UI.
    pub fn name(self) -> &'static str {
        match self {
            App::Thunderbird => "Thunderbird",
            App::Betterbird => "Betterbird",
            App::SeaMonkey => "SeaMonkey",
            App::Geary => "Geary",
            App::KMail => "KMail",
            App::Evolution => "Evolution",
            App::ClawsMail => "Claws Mail",
        }
    }
}

/// How the app is installed: its files are in other folders for each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Install {
    Native,
    Flatpak,
    Snap,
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanProblem {
    /// A config file that exists but did not read (no permission, too large).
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
    /// The person must check the server settings before Hyperbox adds the account: a server
    /// has no encryption (Hyperbox has no plain-text option) or a missing value.
    pub fn needs_check(&self) -> bool {
        match &self.kind {
            AccountKind::Imap { imap, smtp } => {
                imap.needs_check() || smtp.as_ref().is_none_or(Server::needs_check)
            }
            _ => false,
        }
    }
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
    fn needs_check(&self) -> bool {
        self.security.is_none() || self.host.is_empty() || self.port == 0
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
