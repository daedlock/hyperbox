//! Finding the other mail apps: their config files and folder listings only, read-only. No
//! message is read, so a scan takes well under a second.

mod apple;
mod claws;
mod evolution;
mod geary;
mod kmail;
mod mozilla;

use crate::found::{AccountKind, FoundApp, Server, SignIn};
use crate::roots::{Os, Roots};
use hyperbox_core::contract::model::Security;
use std::path::{Path, PathBuf};

/// Every app with something to import, in a fixed order.
pub fn scan(roots: &Roots) -> Vec<FoundApp> {
    let mut found = Vec::new();
    mozilla::scan(roots, &mut found);
    if roots.os == Os::Linux {
        geary::scan(roots, &mut found);
        kmail::scan(roots, &mut found);
        evolution::scan(roots, &mut found);
    }
    claws::scan(roots, &mut found);
    if roots.os == Os::MacOs {
        apple::scan(roots, &mut found);
    }
    found
}

/// A Flatpak app's folder: `~/.var/app/<id>`.
fn flatpak(roots: &Roots, id: &str) -> PathBuf {
    roots.home.join(".var/app").join(id)
}

/// A process whose name starts with one of `names` runs. `false` when Hyperbox cannot see
/// processes.
fn process_runs(roots: &Roots, names: &[&str]) -> bool {
    let Some(dir) = &roots.proc_dir else {
        return false;
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    entries.filter_map(Result::ok).any(|entry| {
        let is_pid = entry
            .file_name()
            .to_str()
            .is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()));
        is_pid
            && std::fs::read(entry.path().join("comm")).is_ok_and(|comm| {
                let comm = String::from_utf8_lossy(&comm);
                let comm = comm.trim();
                names.iter().any(|n| comm.starts_with(n))
            })
    })
}

/// A process with this id runs. `None` when Hyperbox cannot see processes.
fn pid_runs(roots: &Roots, pid: u32) -> Option<bool> {
    Some(roots.proc_dir.as_ref()?.join(pid.to_string()).exists())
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

/// Reads a signature file of another app, at most 1 MiB, as text.
fn signature_file(path: &Path) -> Option<String> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let bytes = crate::config::read_capped(path, 1024 * 1024).ok()?;
    let text = String::from_utf8_lossy(&bytes).trim_end().to_owned();
    (!text.trim().is_empty()).then_some(text)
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
