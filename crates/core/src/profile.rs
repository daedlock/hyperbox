//! Which app this build is, set at build time (`build.rs`): the release app, or a dev profile
//! that runs beside an installed Hyperbox with its own app ID, folders, settings and keyring
//! items. A debug build is the `Devel` profile, unless `HYPERBOX_PROFILE` (in the environment or
//! the project's `.env`) names another one; `HYPERBOX_PROFILE=release` makes it the release app.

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
}
