//! What a mail client tells the scan: where it keeps its accounts on each platform and install,
//! and how to read them. One struct for each app implements [`MailClient`]
//! (`src/clients/<app>.rs`); [`scan`](crate::scan) does the rest.

use crate::config::{MAX_CONFIG, MAX_SMALL, ReadError, read_at_most};
use crate::found::{App, FoundAccount, Install, ScanProblem};
use crate::roots::{Platform, Roots};
use std::path::{Path, PathBuf};

/// A mail app that Hyperbox can find accounts in.
pub trait MailClient: Sync {
    /// The app, as the person knows it.
    fn app(&self) -> App;

    /// Every folder where the app keeps its accounts, for each platform and install. This list
    /// is the support matrix (docs/adr/0027). The first location of a platform wins when two
    /// lead to the same folder (a Flatpak that uses the home folder, a link).
    fn locations(&self) -> &'static [Location];

    /// The profiles in a location's folder, the one that opens first first. By default the
    /// folder is the one profile, when it is there. A Mozilla app lists `profiles.ini`.
    fn profiles(&self, dir: &Path, files: &mut Files) -> Vec<Profile> {
        let _ = files;
        if dir.is_dir() {
            vec![Profile {
                dir: dir.to_path_buf(),
                name: String::new(),
            }]
        } else {
            Vec::new()
        }
    }

    /// The accounts of a profile, in the app's order: their settings, never a password or a
    /// token. Reads every file through `files`. Takes untrusted bytes and never panics.
    fn accounts(&self, profile: &Profile, files: &mut Files) -> Vec<FoundAccount>;
}

/// One folder where an app keeps its accounts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Location {
    pub platform: Platform,
    pub install: Install,
    pub base: Base,
    /// The folder under `base`.
    pub path: &'static str,
}

/// The folder that a [`Location`]'s path starts from, as the install sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Base {
    /// The person's home folder, `~`: a native app, or a Flatpak that may use the home folder.
    Home,
    /// `$XDG_CONFIG_HOME` as the app sees it: `~/.config` (native), `~/.var/app/<id>/config`
    /// (Flatpak), `~/snap/<name>/current/.config` (Snap).
    XdgConfig,
    /// The install's own folder: `~/.var/app/<id>` (Flatpak: its `persistent` folders are
    /// here), `~/snap/<name>` (Snap: `common` and `current` are here), `~` (native).
    App,
}

impl Location {
    /// The folder under these roots.
    pub fn dir(&self, roots: &Roots) -> PathBuf {
        let app = match self.install {
            Install::Native => roots.home.clone(),
            Install::Flatpak(id) => roots.home.join(".var/app").join(id),
            Install::Snap(name) => roots.home.join("snap").join(name),
        };
        let base = match (self.base, self.install) {
            (Base::Home, _) => roots.home.clone(),
            (Base::App, _) => app,
            (Base::XdgConfig, Install::Native) => roots.config_home.clone(),
            (Base::XdgConfig, Install::Flatpak(_)) => app.join("config"),
            (Base::XdgConfig, Install::Snap(_)) => app.join("current/.config"),
        };
        if self.path.is_empty() {
            base
        } else {
            base.join(self.path)
        }
    }
}

/// One profile of an app: a folder that holds one set of accounts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub dir: PathBuf,
    /// The profile's name when the app has several ("default-release"), else empty.
    pub name: String,
}

/// What did not read: the file, or the folder on its way that does not open (no permission, a
/// link that loops). In such a folder every file fails, the ones that are not there too, so
/// its files are one problem: the folder. A path that fails for its own sake (a name too
/// long) is the problem itself.
fn unreadable_part(path: &Path) -> &Path {
    let mut part = path;
    while std::fs::symlink_metadata(part).is_err()
        && let Some(parent) = part.parent()
    {
        part = parent;
    }
    if part != path && std::fs::read_dir(part).is_err() {
        part
    } else {
        path
    }
}

/// The most entries a scan reads from one folder. A person has a few; a folder with more is not
/// an app's config.
const MAX_ENTRIES: usize = 512;

/// How a client reads files: regular files only, within a size limit, read-only. A file that is
/// there but does not read (no permission, too large, a FIFO, a link that loops) is a
/// [`ScanProblem`] of the profile; a missing file is not.
pub struct Files<'a> {
    roots: &'a Roots,
    pub(crate) problems: Vec<ScanProblem>,
}

impl<'a> Files<'a> {
    pub(crate) fn new(roots: &'a Roots) -> Files<'a> {
        Files {
            roots,
            problems: Vec::new(),
        }
    }

    /// The person's own folders, outside any sandbox: a file that a service of the system
    /// keeps (GNOME Online Accounts) is there for every install.
    pub fn roots(&self) -> &Roots {
        self.roots
    }

    /// A config file of at most 8 MiB (`prefs.js`, `accountrc`).
    pub fn read(&mut self, path: &Path) -> Option<Vec<u8>> {
        self.noting(path, MAX_CONFIG)
    }

    /// A small config file of at most 1 MiB (`profiles.ini`, an Evolution `.source` file): these
    /// hold a few hundred bytes.
    pub fn read_small(&mut self, path: &Path) -> Option<Vec<u8>> {
        self.noting(path, MAX_SMALL)
    }

    fn noting(&mut self, path: &Path, max: u64) -> Option<Vec<u8>> {
        match read_at_most(path, max) {
            Ok(bytes) => Some(bytes),
            Err(ReadError::Missing) => None,
            Err(ReadError::Unreadable) => {
                let path = unreadable_part(path).to_path_buf();
                if !self
                    .problems
                    .iter()
                    .any(|p| matches!(p, ScanProblem::Unreadable { path: told } if *told == path))
                {
                    self.problems.push(ScanProblem::Unreadable { path });
                }
                None
            }
        }
    }

    /// The entries of a folder that `keep` takes, at most 512 of them, sorted by name. The limit
    /// counts only the kept entries: a shared folder (`~/.config`) holds the files of every app,
    /// and they must not push an account out. The limit applies before the sort, so a folder of
    /// millions of such files holds no more than the limit in memory. Empty when the folder does
    /// not read.
    pub fn entries(
        &self,
        dir: &Path,
        keep: impl Fn(&std::fs::DirEntry) -> bool,
    ) -> Vec<std::fs::DirEntry> {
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
}

#[cfg(test)]
mod tests {
    use super::unreadable_part;

    /// A folder that does not open is the problem, not each file in it; a file that fails for
    /// its own sake (a name too long) is the problem itself, not the folder it is in.
    #[test]
    fn the_part_that_does_not_read() {
        let home = tempfile::tempdir().unwrap();
        let looping = home.path().join("loop");
        std::os::unix::fs::symlink(&looping, &looping).unwrap();
        let in_loop = looping.join("prefs.js");
        assert_eq!(unreadable_part(&in_loop), looping);

        let long = home.path().join("x".repeat(300)).join("prefs.js");
        assert_eq!(unreadable_part(&long), long);

        let file = home.path().join("prefs.js");
        std::fs::write(&file, "").unwrap();
        assert_eq!(unreadable_part(&file), file);
    }
}
