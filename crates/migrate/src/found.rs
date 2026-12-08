//! What a scan finds: the apps, their accounts, their local mail and their signatures.

use hyperbox_core::contract::model::{FolderRole, Security};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// A mail app that Hyperbox can import from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum App {
    Thunderbird,
    Betterbird,
    SeaMonkey,
    Geary,
    KMail,
    Evolution,
    ClawsMail,
    AppleMail,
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
            App::AppleMail => "Apple Mail",
        }
    }
}

/// How the app is installed: its files are in other folders for each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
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
    /// The app runs now (a lock file or a process). Hyperbox only reads, so the person can go
    /// on, but mail that arrives meanwhile may be missing.
    pub running: bool,
    pub accounts: Vec<FoundAccount>,
    /// Mail that is only on this computer. Never a server copy (Thunderbird `ImapMail`).
    pub local: Vec<LocalStore>,
    pub signatures: Vec<FoundSignature>,
    pub problems: Vec<ScanProblem>,
}

/// Something the scan could not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanProblem {
    /// macOS keeps this folder from Hyperbox until the person gives it Full Disk Access.
    NeedsAccess { path: PathBuf },
    /// A file that exists but did not read or parse.
    Unreadable { path: PathBuf, reason: String },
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
    /// A POP account. Hyperbox does not read POP: its mail on the computer comes in as local
    /// mail, and the account is not added.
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

/// Mail of another app that is only on this computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalStore {
    /// The other app's name for it ("Local Folders", "pop.example.com", "On My Mac").
    pub label: String,
    pub format: StoreFormat,
    #[serde(with = "crate::path_text")]
    pub root: PathBuf,
    /// In reading order. A [`crate::Position`] names a folder by its index here.
    pub folders: Vec<LocalFolder>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StoreFormat {
    /// One file per folder, `From ` lines between the messages.
    Mbox,
    Maildir {
        flavor: MaildirFlavor,
    },
    /// One numbered file per message (Claws Mail).
    Mh,
    /// Apple Mail's `.emlx` files.
    Emlx,
    /// A folder of `.eml` files.
    Eml,
}

/// How the folders of a Maildir store nest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MaildirFlavor {
    /// Maildir++: the root is the Inbox, `.A.B` is the folder `A/B` (Evolution, Dovecot).
    Plus,
    /// KMail: `A/` is a folder, its subfolders are in `.A.directory/`.
    Kde,
    /// Thunderbird: `A/` is a folder, its subfolders are in `A.sbd/`, no flags in file names.
    Thunderbird,
    /// Folders as plain folders, each a Maildir (`Mail/Work/cur`).
    Plain,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalFolder {
    /// The folder's names from the top ("Archives", "2019").
    pub path: Vec<String>,
    pub role: Option<FolderRole>,
    /// The size on disk, for the disk space check.
    pub bytes: u64,
    /// The mbox file, the Maildir, MH or `.mbox` folder, or the folder of `.eml` files.
    #[serde(with = "crate::path_text")]
    pub location: PathBuf,
}

/// A signature of one address, to become a `Custom` signature (docs/adr/0025).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundSignature {
    pub address: String,
    pub body: String,
    pub is_html: bool,
}
