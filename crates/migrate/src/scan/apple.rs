//! Apple Mail on macOS: the "On My Mac" mailboxes and the mailboxes of POP accounts, as
//! `.emlx` files under `~/Library/Mail/V<N>`. IMAP, iCloud and Exchange mailboxes are server
//! copies and are never offered. macOS keeps `~/Library/Mail` from Hyperbox until the person
//! gives it Full Disk Access: Hyperbox then says so, and never works around it.

use crate::found::{App, FoundApp, Install, LocalStore, ScanProblem, StoreFormat};
use crate::roots::Roots;
use crate::tree;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

pub(super) fn scan(roots: &Roots, out: &mut Vec<FoundApp>) {
    let mail = roots.home.join("Library/Mail");
    let mut found = FoundApp {
        app: App::AppleMail,
        install: Install::Native,
        profile: mail.clone(),
        profile_name: String::new(),
        running: false,
        accounts: Vec::new(),
        local: Vec::new(),
        signatures: Vec::new(),
        problems: Vec::new(),
    };
    let version = match newest_version(&mail) {
        Ok(Some(version)) => version,
        Ok(None) => return,
        Err(e) if e.kind() == ErrorKind::PermissionDenied => {
            found.problems.push(ScanProblem::NeedsAccess { path: mail });
            out.push(found);
            return;
        }
        Err(_) => return,
    };
    found.profile = version.clone();
    let mailboxes = version.join("Mailboxes");
    push_store(&mut found, "On My Mac", &mailboxes);
    let mut pops: Vec<(String, PathBuf)> = std::fs::read_dir(&version)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let label = name.strip_prefix("POP-")?.to_owned();
            e.file_type().ok()?.is_dir().then(|| (label, e.path()))
        })
        .collect();
    pops.sort();
    for (label, dir) in pops {
        push_store(&mut found, &label, &dir);
    }
    if !found.local.is_empty() {
        out.push(found);
    }
}

/// The highest `V<N>` folder: Mail moves its store to a new one on some macOS updates.
fn newest_version(mail: &Path) -> std::io::Result<Option<PathBuf>> {
    let entries = match std::fs::read_dir(mail) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    Ok(entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let n: u32 = name.strip_prefix('V')?.parse().ok()?;
            e.file_type().ok()?.is_dir().then(|| (n, e.path()))
        })
        .max_by_key(|(n, _)| *n)
        .map(|(_, path)| path))
}

fn push_store(found: &mut FoundApp, label: &str, dir: &Path) {
    match std::fs::read_dir(dir) {
        Err(e) if e.kind() == ErrorKind::PermissionDenied => {
            found.problems.push(ScanProblem::NeedsAccess {
                path: dir.to_path_buf(),
            });
            return;
        }
        Err(_) => return,
        Ok(_) => {}
    }
    let folders = tree::emlx_tree(dir);
    if !folders.is_empty() {
        found.local.push(LocalStore {
            label: label.to_owned(),
            format: StoreFormat::Emlx,
            root: dir.to_path_buf(),
            folders,
        });
    }
}
