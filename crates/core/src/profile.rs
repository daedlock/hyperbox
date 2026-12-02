//! Which app this build is, set at build time (`build.rs`): the release app, or a dev profile
//! that runs beside an installed Hyperbox with its own app ID, folders, settings and keyring
//! items. A debug build is the `Devel` profile, unless `HYPERBOX_PROFILE` (in the environment or
//! the project's `.env`) names another one; `HYPERBOX_PROFILE=release` makes it the release app.

use std::path::PathBuf;

/// The profile's name: empty for the release app.
pub const NAME: &str = env!("HYPERBOX_PROFILE_NAME");

/// This build is the release app.
pub const RELEASE: bool = NAME.is_empty();

/// The app ID: the desktop entry, the D-Bus name and the Wayland app ID.
/// `email.hyperbox.Hyperbox`, or `email.hyperbox.Hyperbox.<profile>`.
pub const APP_ID: &str = env!("HYPERBOX_APP_ID");

/// The D-Bus object path of [`APP_ID`].
pub const APP_PATH: &str = env!("HYPERBOX_APP_PATH");

/// The app's folder name in the data, config and cache homes, and Qt's organization and
/// application name: `Hyperbox`, or `Hyperbox-<profile>`.
pub const FOLDER: &str = env!("HYPERBOX_FOLDER");

/// The lowercase name: the keyring items' `application` and the runtime folders.
/// `hyperbox`, or `hyperbox-<profile>`.
pub const SLUG: &str = env!("HYPERBOX_SLUG");

/// The app's URI scheme (`hyperbox:`, or `hyperbox-<profile>:`), registered by its desktop entry
/// as `x-scheme-handler`. A link to it brings the running app to the front (the browser pages
/// of a sign-in); the app reads nothing from it.
pub const URL_SCHEME: &str = env!("HYPERBOX_URL_SCHEME");

/// The one folder of every file the profile keeps (settings, mail, caches, the OAuth client
/// files), the same on every platform: `.hyperbox` (`.hyperbox-<profile>`) in the user's home
/// folder. `$HYPERBOX_HOME`, an absolute path, names another folder (tests, a copy of a profile).
pub fn home() -> PathBuf {
    home_in(
        std::env::var_os("HYPERBOX_HOME").map(PathBuf::from),
        std::env::home_dir(),
    )
}

fn home_in(chosen: Option<PathBuf>, user_home: Option<PathBuf>) -> PathBuf {
    chosen.filter(|d| d.is_absolute()).unwrap_or_else(|| {
        user_home
            .filter(|h| h.is_absolute())
            .unwrap_or_else(std::env::temp_dir)
            .join(format!(".{SLUG}"))
    })
}

/// The settings file, in [`home`]: an INI file on every platform.
pub fn settings_file() -> PathBuf {
    home().join("settings.conf")
}

/// The log files and crash reports, in [`home`].
pub fn logs() -> PathBuf {
    home().join("logs")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_follows_the_profile() {
        if RELEASE {
            assert_eq!(APP_ID, "email.hyperbox.Hyperbox");
            assert_eq!((FOLDER, SLUG), ("Hyperbox", "hyperbox"));
        } else {
            assert_eq!(APP_ID, format!("email.hyperbox.Hyperbox.{NAME}"));
            assert_eq!(FOLDER, format!("Hyperbox-{NAME}"));
            assert_eq!(SLUG, format!("hyperbox-{}", NAME.to_lowercase()));
        }
        assert_eq!(APP_PATH, format!("/{}", APP_ID.replace('.', "/")));
    }

    #[test]
    fn the_home_folder_is_a_dot_folder_unless_one_is_chosen() {
        let dot = PathBuf::from(format!("/home/me/.{SLUG}"));
        assert_eq!(home_in(None, Some("/home/me".into())), dot);
        // A relative or empty choice is ignored, like a relative XDG folder.
        for chosen in ["", "copy"] {
            assert_eq!(home_in(Some(chosen.into()), Some("/home/me".into())), dot);
        }
        assert_eq!(
            home_in(Some("/tmp/copy".into()), Some("/home/me".into())),
            PathBuf::from("/tmp/copy")
        );
        assert!(home_in(None, None).starts_with(std::env::temp_dir()));
    }
}
