//! The folders that every path of another app starts from. Tests give a fake home.

use std::path::{Path, PathBuf};

/// The system the other apps run on. It picks the paths to look in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Linux,
    MacOs,
}

/// Where to look for other apps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Roots {
    pub home: PathBuf,
    /// `$XDG_CONFIG_HOME`, else `~/.config`.
    pub config_home: PathBuf,
    /// `$XDG_DATA_HOME`, else `~/.local/share`.
    pub data_home: PathBuf,
    pub os: Os,
}

impl Roots {
    /// The roots of this user: `$HOME` and the XDG variables. `None` when `$HOME` is not set or
    /// not absolute.
    pub fn from_env(os: Os) -> Option<Roots> {
        let home = absolute(std::env::var_os("HOME").map(PathBuf::from))?;
        let xdg = |name: &str, fallback: &str| {
            absolute(std::env::var_os(name).map(PathBuf::from))
                .unwrap_or_else(|| home.join(fallback))
        };
        Some(Roots {
            config_home: xdg("XDG_CONFIG_HOME", ".config"),
            data_home: xdg("XDG_DATA_HOME", ".local/share"),
            home,
            os,
        })
    }

    /// Roots under one home with the XDG defaults, as a test or a Flatpak sandbox sees them.
    pub fn under(home: &Path, os: Os) -> Roots {
        Roots {
            home: home.to_path_buf(),
            config_home: home.join(".config"),
            data_home: home.join(".local/share"),
            os,
        }
    }
}

/// The XDG spec says a relative value is invalid and must be ignored.
fn absolute(path: Option<PathBuf>) -> Option<PathBuf> {
    path.filter(|p| p.is_absolute())
}
