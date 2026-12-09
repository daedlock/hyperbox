//! The scan: every client's locations for this platform, its profiles and their accounts. The
//! limits, the order and what a scan gives are here, the same for every client; a client only
//! says where it keeps its accounts and how to read them.

use crate::client::Files;
use crate::clients::CLIENTS;
use crate::found::{FoundAccount, FoundApp};
use crate::roots::Roots;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// The most profiles the scan reads in one location, and the most accounts it keeps of one
/// profile. A person has a few; a list of thousands helps no one choose.
const MAX_PROFILES: usize = 32;
const MAX_ACCOUNTS: usize = 64;

/// Every app profile with an account, or with a config file that did not read: the clients in
/// the order of [`CLIENTS`], each in the order of its locations and profiles. Reads the config
/// files only, read-only: no message, password or token, so a scan takes milliseconds.
pub fn scan(roots: &Roots) -> Vec<FoundApp> {
    let mut found = Vec::new();
    // A profile folder is read once, by the first client that lists it: the same folder can be
    // reached by a link, by two locations (a Flatpak that uses the home folder) or by two apps
    // that share a folder (Thunderbird and Betterbird).
    let mut read = HashSet::new();
    // A file that does not read is told once, by the first client that reads it.
    let mut told = HashSet::new();
    for client in CLIENTS {
        let mut listed = HashSet::new();
        for location in client.locations() {
            if location.platform != roots.platform {
                continue;
            }
            let dir = location.dir(roots);
            if !listed.insert(real_path(&dir)) {
                continue;
            }
            let first = found.len();
            let mut files = Files::new(roots);
            let profiles = client.profiles(&dir, &mut files);
            files.problems.retain(|p| told.insert(p.clone()));
            if !files.problems.is_empty() {
                found.push(FoundApp {
                    app: client.app(),
                    install: location.install,
                    profile: dir.clone(),
                    profile_name: String::new(),
                    accounts: Vec::new(),
                    problems: files.problems,
                });
            }
            for profile in profiles.into_iter().take(MAX_PROFILES) {
                if !read.insert(real_path(&profile.dir)) {
                    continue;
                }
                let mut files = Files::new(roots);
                let mut accounts = client.accounts(&profile, &mut files);
                accounts.iter_mut().for_each(tidy);
                accounts.retain(|a| is_address(&a.address));
                accounts.truncate(MAX_ACCOUNTS);
                files.problems.retain(|p| told.insert(p.clone()));
                if accounts.is_empty() && files.problems.is_empty() {
                    continue;
                }
                found.push(FoundApp {
                    app: client.app(),
                    install: location.install,
                    profile: profile.dir,
                    profile_name: profile.name,
                    accounts,
                    problems: files.problems,
                });
            }
            // A name shows only when it tells the found profiles of a folder apart. Thunderbird
            // makes an empty profile at its first start, so most homes list two profiles but
            // show one.
            let named = &mut found[first..];
            if named.iter().filter(|f| !f.profile_name.is_empty()).count() < 2 {
                named.iter_mut().for_each(|f| f.profile_name.clear());
            }
        }
    }
    found
}

/// The folder a path leads to, through links; the path itself when it does not resolve.
fn real_path(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// What every client's account gets: a name that is empty, or only the address (Evolution and
/// others write the address there), is no name, so Hyperbox never sends with the address as
/// the sender name.
fn tidy(account: &mut FoundAccount) {
    account.address = account.address.trim().to_owned();
    let address = &account.address;
    account.display_name = account
        .display_name
        .take()
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty() && !name.eq_ignore_ascii_case(address));
}

/// An address the account can be added with: one `@` between a local part and a domain with a
/// dot, no space, no control character, no `<>` or `,`. Some apps save any text there (Claws
/// Mail checks only that it is not empty), and such an account is not offered.
fn is_address(address: &str) -> bool {
    let bad = |c: char| c.is_whitespace() || c.is_control() || "<>,;\"".contains(c);
    match address.split_once('@') {
        Some((local, domain)) => {
            !local.is_empty()
                && !domain.starts_with('.')
                && !domain.ends_with('.')
                && domain.contains('.')
                && !domain.contains('@')
                && !address.contains(bad)
        }
        None => false,
    }
}
