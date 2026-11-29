//! What differs between operating systems. Each system has one [`Platform`]; [`current`] gives
//! it. The tray and the start at login come here too (HB-136).

/// Choices that depend on the operating system.
pub trait Platform: Sync {
    /// The Qt platform theme plugin to load, or `None` for Qt's own choice.
    fn qt_platform_theme(&self) -> Option<&'static str>;
    /// Whether Hyperbox can show a tray icon here (HB-136).
    fn has_tray(&self) -> bool;
}

/// Linux desktops (KDE Plasma, GNOME, Hyprland, …).
struct Linux;

impl Platform for Linux {
    /// The portal theme: file dialogs come from xdg-desktop-portal, so they match the desktop.
    /// The `kde` theme loads about 30 KDE Frameworks libraries before the first frame (about
    /// 75 ms on the dev machine, 2026-11-12), and the app uses none of its styling: Theme and
    /// DesktopTheme (docs/adr/0005) give every color.
    fn qt_platform_theme(&self) -> Option<&'static str> {
        Some("xdgdesktopportal")
    }
    /// A StatusNotifierItem (`hyperbox_desktop::tray`): KDE Plasma, most bars, and GNOME with
    /// the AppIndicator extension.
    fn has_tray(&self) -> bool {
        true
    }
}

/// Systems that do not have their own choices yet (macOS and Windows: Qt's defaults).
#[cfg_attr(target_os = "linux", allow(dead_code))]
struct QtDefaults;

impl Platform for QtDefaults {
    fn qt_platform_theme(&self) -> Option<&'static str> {
        None
    }
    fn has_tray(&self) -> bool {
        false
    }
}

/// The platform this build runs on.
pub fn current() -> &'static dyn Platform {
    #[cfg(target_os = "linux")]
    return &Linux;
    #[cfg(not(target_os = "linux"))]
    return &QtDefaults;
}

/// Applies the platform's Qt choices. `HYPERBOX_PLATFORM_THEME=<plugin>` loads that theme plugin
/// in place of the platform's choice (for example `kde`). It wins over `QT_QPA_PLATFORMTHEME`,
/// which desktop setups often set for every Qt app.
///
/// # Safety
/// Sets environment variables: call it before any other thread starts.
pub unsafe fn configure_qt(platform: &dyn Platform) {
    let theme = hyperbox_core::env::var_os("HYPERBOX_PLATFORM_THEME")
        .or_else(|| platform.qt_platform_theme().map(Into::into));
    if let Some(theme) = theme {
        // SAFETY: the caller promises that no other thread runs yet.
        unsafe { std::env::set_var("QT_QPA_PLATFORMTHEME", theme) };
    }
}
