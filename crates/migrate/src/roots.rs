//! The folders that every path of another app starts from. Tests give a fake home.

use std::path::{Path, PathBuf};

/// The system the other apps run on: each [`Location`](crate::Location) is for one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Platform {
    Linux,
    MacOs,
}

/// Where to look for other apps: the person's own folders, outside any sandbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Roots {
    pub home: PathBuf,
    /// `$XDG_CONFIG_HOME`, else `~/.config`.
    pub config_home: PathBuf,
    pub platform: Platform,
}

impl Roots {
    /// The roots of this user: `$HOME` and `$XDG_CONFIG_HOME`. `None` when `$HOME` is not set
    /// or not absolute.
    pub fn from_env(platform: Platform) -> Option<Roots> {
        let home = absolute(std::env::var_os("HOME").map(PathBuf::from))?;
        Some(Roots {
            config_home: absolute(std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from))
                .unwrap_or_else(|| home.join(".config")),
            home,
            platform,
        })
    }

    /// Roots under one home with the XDG default, as a test sees them.
    pub fn under(home: &Path, platform: Platform) -> Roots {
        Roots {
            home: home.to_path_buf(),
            config_home: home.join(".config"),
            platform,
        }
    }
}

/// The XDG spec says a relative value is invalid and must be ignored.
fn absolute(path: Option<PathBuf>) -> Option<PathBuf> {
    path.filter(|p| p.is_absolute())
}
