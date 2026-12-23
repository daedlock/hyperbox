//! Thunderbird: `profiles.ini` and each profile's prefs (`mozilla.rs`).

use super::mozilla;
use crate::client::{Base, Files, Location, MailClient, Profile};
use crate::found::{App, FoundAccount, Install};
use crate::roots::Platform::{Linux, MacOs, Windows};
use std::path::Path;

pub(super) struct Thunderbird;

impl MailClient for Thunderbird {
    fn app(&self) -> App {
        App {
            id: "thunderbird",
            name: "Thunderbird",
        }
    }

    fn locations(&self) -> &'static [Location] {
        &[
            Location {
                platform: Linux,
                install: Install::Native,
                base: Base::Home,
                path: ".thunderbird",
            },
            // The XDG folder: Thunderbird 154 and later when there is no `~/.thunderbird`
            // (Mozilla bug 2007074).
            Location {
                platform: Linux,
                install: Install::Native,
                base: Base::XdgConfig,
                path: "thunderbird",
            },
            Location {
                platform: Linux,
                install: Install::Flatpak("org.mozilla.thunderbird"),
                base: Base::App,
                path: ".thunderbird",
            },
            Location {
                platform: Linux,
                install: Install::Flatpak("org.mozilla.thunderbird_esr"),
                base: Base::App,
                path: ".thunderbird",
            },
            // The ID before 2026; Flathub moves it to `org.mozilla.thunderbird_esr`.
            Location {
                platform: Linux,
                install: Install::Flatpak("org.mozilla.Thunderbird"),
                base: Base::App,
                path: ".thunderbird",
            },
            // The Snap's `$HOME` is `common`: the ESR track, and a profile that the Snap's
            // launcher linked from `~/.thunderbird`.
            Location {
                platform: Linux,
                install: Install::Snap("thunderbird"),
                base: Base::App,
                path: "common/.thunderbird",
            },
            // Its `$XDG_CONFIG_HOME` is in the revision's folder: a new profile of Thunderbird 154
            // and later.
            Location {
                platform: Linux,
                install: Install::Snap("thunderbird"),
                base: Base::XdgConfig,
                path: "thunderbird",
            },
            Location {
                platform: MacOs,
                install: Install::Native,
                base: Base::Home,
                path: "Library/Thunderbird",
            },
            Location {
                platform: Windows,
                install: Install::Native,
                base: Base::AppData,
                path: "Thunderbird",
            },
            // The Microsoft Store app: Windows puts its `%APPDATA%` writes in its package's
            // folder (Mozilla bug 1878276).
            Location {
                platform: Windows,
                install: Install::Store("MozillaThunderbird.MZLA_h5892qc0xkpca"),
                base: Base::AppData,
                path: "Thunderbird",
            },
        ]
    }

    /// Betterbird uses Thunderbird's folders too: a profile that Betterbird opened last is
    /// Betterbird's.
    fn profiles(&self, dir: &Path, files: &mut Files) -> Vec<Profile> {
        let mut profiles = mozilla::profiles(dir, files);
        profiles.retain(|p| {
            !mozilla::last_app_dir(p, files).is_some_and(|app| app.contains("betterbird"))
        });
        profiles
    }

    fn accounts(&self, profile: &Profile, files: &mut Files) -> Vec<FoundAccount> {
        mozilla::accounts(profile, files)
    }
}
