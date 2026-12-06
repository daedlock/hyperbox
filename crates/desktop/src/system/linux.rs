//! The Linux readings: the `mailto:` handler from the desktop's MIME defaults (`xdg-mime`), the
//! login item from the autostart entry the Background portal writes, notifications from the
//! presence of a notification service on the session bus. No badge: Linux app icons have none.
//! The settings page for notifications opens on KDE Plasma and GNOME, which have one.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::notifications::APP_ID;
use crate::system::{Login, MailHandler, Notifications, Page, State};

const MAILTO: &str = "x-scheme-handler/mailto";
const NOTIFICATIONS: &str = "org.freedesktop.Notifications";

pub fn read() -> State {
    State {
        mail: mail_handler(),
        login: Some(login()),
        notifications: Some(notifications()),
        badge: None,
    }
}

/// `xdg-mime query default x-scheme-handler/mailto`, or `None` without xdg-utils.
fn mail_handler() -> Option<MailHandler> {
    let out = Command::new("xdg-mime")
        .args(["query", "default", MAILTO])
        .output()
        .ok()
        .filter(|out| out.status.success())?;
    Some(mail_handler_from(
        &String::from_utf8_lossy(&out.stdout),
        &crate::data_dirs(),
    ))
}

/// The handler from the query's answer (the desktop entry's file name, or nothing), named by
/// its desktop entry in `data_dirs`.
fn mail_handler_from(answer: &str, data_dirs: &[PathBuf]) -> MailHandler {
    let entry = answer.trim();
    if entry == desktop_entry() {
        return MailHandler::Hyperbox;
    }
    if entry.is_empty() {
        return MailHandler::Other(String::new());
    }
    let name = data_dirs
        .iter()
        .map(|d| d.join("applications").join(entry))
        .find_map(|path| entry_name(&path))
        .unwrap_or_else(|| entry.trim_end_matches(".desktop").to_owned());
    MailHandler::Other(name)
}

fn desktop_entry() -> String {
    format!("{APP_ID}.desktop")
}

/// The `Name` of a desktop entry file.
fn entry_name(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    text.lines()
        .skip_while(|l| l.trim() != "[Desktop Entry]")
        .skip(1)
        .take_while(|l| !l.starts_with('['))
        .find_map(|l| l.strip_prefix("Name="))
        .map(|n| n.trim().to_owned())
}

/// The Background portal writes `autostart/<app id>.desktop` in the config home when the
/// person lets Hyperbox start at login, and removes it when they stop that.
fn login() -> Login {
    login_from(&autostart_dir())
}

fn autostart_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_default()
        .join("autostart")
}

fn login_from(autostart: &Path) -> Login {
    if autostart.join(desktop_entry()).is_file() {
        Login::On
    } else {
        Login::Off
    }
}

/// On when a notification service owns `org.freedesktop.Notifications` on the session bus or
/// the bus can start one; off when neither (no notification daemon runs). Inside a Flatpak
/// sandbox the portal shows them and does not tell the permission: unknown.
fn notifications() -> Notifications {
    if crate::notifications::in_flatpak() {
        return Notifications::Unknown;
    }
    let served = crate::portal::block_on(async {
        let bus = zbus::Connection::session().await?;
        let dbus = zbus::fdo::DBusProxy::new(&bus).await?;
        let name = zbus::names::BusName::try_from(NOTIFICATIONS)?;
        if dbus.name_has_owner(name.clone()).await? {
            return Ok(true);
        }
        let activatable = dbus.list_activatable_names().await?;
        Ok(activatable.iter().any(|n| *n == name))
    });
    match served {
        Ok(true) => Notifications::On,
        Ok(false) => Notifications::Off,
        Err(_) => Notifications::Unknown,
    }
}

/// Linux has no permission prompt for notifications: nothing to ask.
pub fn ask_notifications() {}

/// `xdg-mime default <app id>.desktop x-scheme-handler/mailto`: the desktop's MIME defaults.
pub fn make_mail_handler() -> Result<(), String> {
    let out = Command::new("xdg-mime")
        .args(["default", &desktop_entry(), MAILTO])
        .output()
        .map_err(|e| format!("xdg-mime did not run: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "xdg-mime failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// The notification settings of KDE Plasma and GNOME; other desktops have no such page that
/// an app can open. The login item and the menu bar have no page here.
pub fn has_settings_page(page: Page) -> bool {
    settings_command(page, &current_desktop()).is_some()
}

fn current_desktop() -> String {
    std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default()
}

pub fn open_settings(page: Page) {
    let Some(command) = settings_command(page, &current_desktop()) else {
        return;
    };
    if let Err(e) = Command::new(command[0]).args(&command[1..]).spawn() {
        log::warn!("cannot open the system's settings ({}): {e}", command[0]);
    }
}

fn settings_command(page: Page, desktop: &str) -> Option<&'static [&'static str]> {
    if page != Page::Notifications {
        return None;
    }
    let desktops: Vec<&str> = desktop.split(':').collect();
    if desktops.iter().any(|d| d.eq_ignore_ascii_case("KDE")) {
        Some(&["systemsettings", "kcm_notifications"])
    } else if desktops.iter().any(|d| d.eq_ignore_ascii_case("GNOME")) {
        Some(&["gnome-control-center", "notifications"])
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_handler_is_hyperbox_only_for_its_own_entry() {
        assert_eq!(
            mail_handler_from(&format!("{APP_ID}.desktop\n"), &[]),
            MailHandler::Hyperbox
        );
        assert_eq!(
            mail_handler_from("\n", &[]),
            MailHandler::Other(String::new())
        );
    }

    #[test]
    fn another_handler_is_named_by_its_desktop_entry() {
        let dir = tempfile::tempdir().unwrap();
        let apps = dir.path().join("applications");
        std::fs::create_dir_all(&apps).unwrap();
        std::fs::write(
            apps.join("org.gnome.Evolution.desktop"),
            "[Desktop Entry]\nType=Application\nName=Evolution\nName[de]=Evolution DE\n[Desktop Action new]\nName=New\n",
        )
        .unwrap();
        let dirs = [dir.path().to_path_buf()];
        assert_eq!(
            mail_handler_from("org.gnome.Evolution.desktop\n", &dirs),
            MailHandler::Other("Evolution".into())
        );
        // No entry file: the file's stem stands in.
        assert_eq!(
            mail_handler_from("thunderbird.desktop", &dirs),
            MailHandler::Other("thunderbird".into())
        );
    }

    #[test]
    fn the_login_item_is_the_autostart_entry() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(login_from(dir.path()), Login::Off);
        std::fs::write(dir.path().join(desktop_entry()), "[Desktop Entry]\n").unwrap();
        assert_eq!(login_from(dir.path()), Login::On);
    }

    #[test]
    fn the_settings_page_opens_on_plasma_and_gnome_only() {
        assert_eq!(
            settings_command(Page::Notifications, "KDE"),
            Some(&["systemsettings", "kcm_notifications"][..])
        );
        assert_eq!(
            settings_command(Page::Notifications, "ubuntu:GNOME"),
            Some(&["gnome-control-center", "notifications"][..])
        );
        assert_eq!(settings_command(Page::Notifications, "Hyprland"), None);
        assert_eq!(settings_command(Page::LoginItems, "KDE"), None);
    }
}
