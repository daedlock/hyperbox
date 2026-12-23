//! The folders that every path of another app starts from. Tests give a fake home.

use std::path::{Path, PathBuf};

/// The system the other apps run on: each [`Location`](crate::Location) is for one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Platform {
    Linux,
    MacOs,
    Windows,
}

/// Where to look for other apps: the person's own folders, outside any sandbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Roots {
    pub home: PathBuf,
    /// `$XDG_CONFIG_HOME`, else `~/.config`.
    pub config_home: PathBuf,
    /// Windows: `%APPDATA%` (`~\AppData\Roaming`).
    pub app_data: PathBuf,
    /// Windows: `%LOCALAPPDATA%` (`~\AppData\Local`).
    pub local_app_data: PathBuf,
    /// Windows: where the scan reads the person's registry (`HKEY_CURRENT_USER`).
    pub registry: Registry,
    pub platform: Platform,
}

/// The registry that the scan reads (Outlook keeps its accounts there).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Registry {
    /// This user's registry, through the Windows API. Elsewhere it has no keys.
    Live,
    /// Exports of keys, as `reg export` writes them: the key `HKCU\<path>` is the file
    /// `key.reg` in the folder `<path>` under this one. Tests give the exports of a real app.
    Exports(PathBuf),
}

impl Roots {
    /// The roots of this user: `$HOME` and `$XDG_CONFIG_HOME`; on Windows `%USERPROFILE%`,
    /// `%APPDATA%`, `%LOCALAPPDATA%` and the live registry. `None` when the home is not set or
    /// not absolute.
    pub fn from_env(platform: Platform) -> Option<Roots> {
        let var = |name| absolute(std::env::var_os(name).map(PathBuf::from));
        if platform == Platform::Windows {
            let home = var("USERPROFILE")?;
            return Some(Roots {
                config_home: home.join(".config"),
                app_data: var("APPDATA").unwrap_or_else(|| home.join("AppData/Roaming")),
                local_app_data: var("LOCALAPPDATA").unwrap_or_else(|| home.join("AppData/Local")),
                registry: Registry::Live,
                home,
                platform,
            });
        }
        let home = var("HOME")?;
        let mut roots = Roots::under(&home, platform);
        if let Some(config) = var("XDG_CONFIG_HOME") {
            roots.config_home = config;
        }
        Some(roots)
    }

    /// Roots under one home with the defaults, as a test sees them: on Windows the registry is
    /// the exports in `<home>/Registry`.
    pub fn under(home: &Path, platform: Platform) -> Roots {
        Roots {
            home: home.to_path_buf(),
            config_home: home.join(".config"),
            app_data: home.join("AppData/Roaming"),
            local_app_data: home.join("AppData/Local"),
            registry: Registry::Exports(home.join("Registry")),
            platform,
        }
    }
}

/// The XDG spec says a relative value is invalid and must be ignored.
fn absolute(path: Option<PathBuf>) -> Option<PathBuf> {
    path.filter(|p| p.is_absolute())
}
