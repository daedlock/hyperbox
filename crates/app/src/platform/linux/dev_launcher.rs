//! The launcher files of a dev profile (a debug build): the desktop entry, the D-Bus service file
//! and the dev icon (the app icon with a "DEV" pill), under the profile's app ID. The desktop then
//! shows the dev icon and the name "Hyperbox (Devel)" in the launcher and the taskbar, and never
//! the release app's. Each start writes what changed, so the entry runs the build that started
//! last. The release app writes nothing here: its package or the AppImage installs its files.

use std::path::{Path, PathBuf};

use hyperbox_core::profile;
use hyperbox_desktop::notifications::APP_ID;

use super::appimage::{Integration, install};

/// The dev icon in each size, from `crates/desktop/data/icons/build.py`.
const ICONS: [(&str, &[u8]); 8] = [
    (
        "scalable",
        include_bytes!("../../../../desktop/data/icons/dev/scalable.svg"),
    ),
    (
        "16x16",
        include_bytes!("../../../../desktop/data/icons/dev/16.png"),
    ),
    (
        "24x24",
        include_bytes!("../../../../desktop/data/icons/dev/24.png"),
    ),
    (
        "32x32",
        include_bytes!("../../../../desktop/data/icons/dev/32.png"),
    ),
    (
        "48x48",
        include_bytes!("../../../../desktop/data/icons/dev/48.png"),
    ),
    (
        "64x64",
        include_bytes!("../../../../desktop/data/icons/dev/64.png"),
    ),
    (
        "128x128",
        include_bytes!("../../../../desktop/data/icons/dev/128.png"),
    ),
    (
        "256x256",
        include_bytes!("../../../../desktop/data/icons/dev/256.png"),
    ),
];

/// Installs this dev build's launcher files in `data_home`; does nothing in the release app.
pub fn integrate(data_home: &Path) -> Option<Integration> {
    if profile::RELEASE {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    Some(install(&exe, icons(), data_home))
}

/// The icon files, as paths relative to `icons/hicolor`.
fn icons() -> impl Iterator<Item = (PathBuf, Vec<u8>)> {
    ICONS
        .into_iter()
        .map(|(size, bytes)| (icon_file(size), bytes.to_vec()))
}

fn icon_file(size: &str) -> PathBuf {
    let ext = if size == "scalable" { "svg" } else { "png" };
    PathBuf::from(format!("{size}/apps/{APP_ID}.{ext}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_dev_build_installs_its_own_entry_and_the_dev_icon() {
        if profile::RELEASE {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(integrate(dir.path()), Some(Integration::Done));
        let entry =
            fs::read_to_string(dir.path().join(format!("applications/{APP_ID}.desktop"))).unwrap();
        assert!(
            entry.contains(&format!("\nName=Hyperbox ({})\n", profile::NAME)),
            "{entry}"
        );
        assert!(entry.contains(&format!("\nIcon={APP_ID}\n")), "{entry}");
        let exe = std::env::current_exe().unwrap();
        assert!(entry.contains(&format!("\nTryExec={}\n", exe.display())));
        for (size, bytes) in ICONS {
            let icon = dir.path().join("icons/hicolor").join(icon_file(size));
            assert_eq!(fs::read(&icon).unwrap(), bytes, "{}", icon.display());
        }
    }
}
