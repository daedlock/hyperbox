//! Betterbird, a build of Thunderbird: `profiles.ini` and each profile's prefs (`mozilla.rs`).

use super::mozilla;
use crate::client::{Base, Files, Location, MailClient, Profile};
use crate::found::{App, FoundAccount, Install};
use crate::roots::Platform::{Linux, MacOs, Windows};
use std::path::Path;

pub(super) struct Betterbird;

impl MailClient for Betterbird {
    fn app(&self) -> App {
        App {
            id: "betterbird",
            name: "Betterbird",
        }
    }

    fn locations(&self) -> &'static [Location] {
        &[
            // Betterbird keeps its profiles in Thunderbird's folders, on every system
            // (betterbird.eu/support).
            Location {
                platform: Linux,
                install: Install::Native,
                base: Base::Home,
                path: ".thunderbird",
            },
            // Betterbird 153 took Thunderbird 154's XDG folder (Mozilla bug 2007074).
            Location {
                platform: Linux,
                install: Install::Native,
                base: Base::XdgConfig,
                path: "thunderbird",
            },
            Location {
                platform: Linux,
                install: Install::Flatpak("eu.betterbird.Betterbird"),
                base: Base::App,
                path: ".thunderbird",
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
        ]
    }

    /// In a folder that Thunderbird uses too, a profile is Betterbird's when Betterbird opened
    /// it last; one that no app opened is Thunderbird's, which the scan reads first.
    fn profiles(&self, dir: &Path, files: &mut Files) -> Vec<Profile> {
        let mut profiles = mozilla::profiles(dir, files);
        profiles.retain(|p| {
            mozilla::last_app_dir(p, files).is_none_or(|app| app.contains("betterbird"))
        });
        profiles
    }

    fn accounts(&self, profile: &Profile, files: &mut Files) -> Vec<FoundAccount> {
        mozilla::accounts(profile, files)
    }
}
