//! Finding the other mail apps and their accounts: their config files only, read-only. No
//! message, password or token is read, so a scan takes well under a second.

mod claws;
mod evolution;
mod geary;
mod kmail;
mod mozilla;

use crate::config::{MAX_SMALL, ReadError, read_at_most, read_config};
use crate::found::{AccountKind, FoundApp, ScanProblem, Server, SignIn};
use crate::roots::{Os, Roots};
use hyperbox_core::contract::model::Security;
use std::path::{Path, PathBuf};

/// The most entries a scan reads from one folder, the most profiles it reads of one app, and
/// the most accounts it keeps of one profile. A person has a few; a folder with more is not an
/// app's config, and a list of thousands helps no one choose.
const MAX_ENTRIES: usize = 512;
const MAX_PROFILES: usize = 32;
const MAX_ACCOUNTS: usize = 64;

/// Every app profile with an account, or with a config file that did not read, in a fixed
/// order.
pub fn scan(roots: &Roots) -> Vec<FoundApp> {
    let mut found = Vec::new();
    mozilla::scan(roots, &mut found);
    if roots.os == Os::Linux {
        geary::scan(roots, &mut found);
        kmail::scan(roots, &mut found);
        evolution::scan(roots, &mut found);
    }
    claws::scan(roots, &mut found);
    for app in &mut found {
        app.accounts.truncate(MAX_ACCOUNTS);
    }
    found
}

/// The entries of a folder that `keep` takes, at most [`MAX_ENTRIES`] of them, sorted by name.
/// The limit counts only the kept entries: a shared folder (`~/.config`) holds the files of
/// every app, and they must not push an account out. The limit applies before the sort, so a
/// folder of millions of such files holds no more than the limit in memory. Empty when the
/// folder does not read.
fn entries(dir: &Path, keep: impl Fn(&std::fs::DirEntry) -> bool) -> Vec<std::fs::DirEntry> {
    let Ok(list) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut entries: Vec<_> = list
        .filter_map(Result::ok)
        .filter(|e| keep(e))
        .take(MAX_ENTRIES)
        .collect();
    entries.sort_by_key(std::fs::DirEntry::file_name);
    entries
}

/// A Flatpak app's folder: `~/.var/app/<id>`.
fn flatpak(roots: &Roots, id: &str) -> PathBuf {
    roots.home.join(".var/app").join(id)
}

/// Reads a config file. A file that is there but does not read is a problem of the app.
fn read_noting(path: &Path, problems: &mut Vec<ScanProblem>) -> Option<Vec<u8>> {
    noting(read_config(path), path, problems)
}

/// [`read_noting`] for a file that holds a few hundred bytes ([`MAX_SMALL`]).
fn read_small_noting(path: &Path, problems: &mut Vec<ScanProblem>) -> Option<Vec<u8>> {
    noting(read_at_most(path, MAX_SMALL), path, problems)
}

fn noting(
    read: Result<Vec<u8>, ReadError>,
    path: &Path,
    problems: &mut Vec<ScanProblem>,
) -> Option<Vec<u8>> {
    match read {
        Ok(bytes) => Some(bytes),
        Err(ReadError::Missing) => None,
        Err(ReadError::Unreadable) => {
            problems.push(ScanProblem::Unreadable {
                path: path.to_path_buf(),
            });
            None
        }
    }
}

/// The kind of an account on this host: Gmail and Microsoft hosts get their own sign-in.
fn kind_for(imap: Server, smtp: Option<Server>) -> AccountKind {
    let host = imap.host.to_ascii_lowercase();
    if is_google(&host) {
        AccountKind::Google
    } else if is_microsoft(&host) {
        AccountKind::Microsoft
    } else {
        AccountKind::Imap { imap, smtp }
    }
}

fn is_google(host: &str) -> bool {
    host == "imap.gmail.com" || host == "imap.googlemail.com" || host.ends_with(".gmail.com")
}

fn is_microsoft(host: &str) -> bool {
    [
        "outlook.office365.com",
        "outlook.office.com",
        "imap-mail.outlook.com",
        "outlook.live.com",
        "imap.outlook.com",
    ]
    .contains(&host)
        || host.ends_with(".office365.com")
        || host.ends_with(".outlook.com")
}

/// The default port of a server with this security.
fn port_or(port: Option<i64>, security: Option<Security>, tls: u16, plain: u16) -> u16 {
    port.and_then(|p| u16::try_from(p).ok())
        .filter(|p| *p != 0)
        .unwrap_or(if security == Some(Security::Tls) {
            tls
        } else {
            plain
        })
}

/// A sign-in that is OAuth when `oauth`, a password when `password`, else other.
fn sign_in(oauth: bool, password: bool) -> SignIn {
    if oauth {
        SignIn::OAuth
    } else if password {
        SignIn::Password
    } else {
        SignIn::Other
    }
}

/// The same folder reached by two paths (a link from `~/.config/thunderbird` to
/// `~/.thunderbird`) is scanned once.
fn same_place(seen: &mut Vec<PathBuf>, path: &Path) -> bool {
    let real = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if seen.contains(&real) {
        return true;
    }
    seen.push(real);
    false
}

#[cfg(test)]
pub(crate) fn parse_for_fuzz(bytes: &[u8]) {
    geary::parse_for_fuzz(bytes);
    evolution::parse_for_fuzz(bytes);
    claws::parse_for_fuzz(bytes);
    kmail::parse_for_fuzz(bytes);
    mozilla::parse_for_fuzz(bytes);
}
