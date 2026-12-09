//! What differs between operating systems. Each system has one [`Platform`]; [`current`] gives
//! it, and the rest of the crate asks it instead of writing a `target_os` cfg: the lint test
//! `tests/platform_cfg.rs` keeps every such cfg inside this module. Each system's code is its own
//! file (`linux.rs`, `macos.rs`, `other.rs`), with that system's modules under it (the AppImage
//! and the dev launcher on Linux; the Dock and the menu bar item on macOS).

use std::path::Path;

use crate::tray::{NoTray, TrayBackend};

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
mod other;

/// Choices that depend on the operating system. A method with a body is what a system does when
/// it has nothing of its own: no command, no launcher files, no priority classes.
pub trait Platform: Sync {
    /// The Qt platform theme plugin to load, or `None` for Qt's own choice.
    fn qt_platform_theme(&self) -> Option<&'static str>;

    /// The scene graph backend that `hyperbox-capture` forces, or `None` for Qt's own choice.
    /// Linux names OpenGL: the offscreen platform there falls back to the software renderer,
    /// which cannot draw shaders. macOS keeps Qt's choice (Metal): its offscreen platform has no
    /// OpenGL, and a forced OpenGL ends the threaded render loop in `-[NSOpenGLContext setView:]`.
    fn capture_rhi_backend(&self) -> Option<&'static str> {
        None
    }

    /// The tray icon's form here (`crate::tray`): a StatusNotifierItem, the menu bar item, or
    /// none.
    fn tray(&self) -> Box<dyn TrayBackend> {
        Box::new(NoTray)
    }

    /// Whether the person can hide the tray item (the macOS menu bar). Elsewhere the desktop's
    /// panel decides.
    fn tray_optional(&self) -> bool {
        false
    }

    /// A command in `args` (the command line without the program) that runs before Qt and then
    /// ends the process: `Some(code)` is its exit code.
    fn before_qt(&self, _args: &[String]) -> Option<i32> {
        None
    }

    /// Installs the launcher files of this install in `data_home` (the desktop entry, the D-Bus
    /// service file, the icons), as a start that is not from a package needs.
    fn integrate(&self, _data_home: &Path) {}

    /// Receives launches from the desktop into this running process. Call once, after the
    /// window loaded.
    fn serve_launches(&self) {}

    /// What About and a report call a release install that updates itself.
    fn install_label(&self) -> &'static str;

    /// The path that starts Hyperbox from outside (the agents' command in Settings › AI). This
    /// binary unless the install has a better entry point; neither is on PATH for sure.
    fn executable(&self) -> String {
        std::env::current_exe()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| "hyperbox".into())
    }

    /// Whether the system draws the app's menu bar (macOS): Main then makes the native menus.
    fn native_menu_bar(&self) -> bool {
        false
    }

    /// The menu word for a new message. macOS menus say "New Message", as Mail's File menu does.
    fn compose_word(&self) -> &'static str {
        "Compose"
    }

    /// Where an editor that needs a terminal (Vim, Nano) opens: a terminal program here.
    fn editor_terminal(&self) -> crate::text_editor::TerminalKind {
        crate::text_editor::TerminalKind::Emulator
    }

    /// Gives the calling thread the lowest priority for CPU and I/O: the mail and the window
    /// come first.
    fn lower_priority(&self) {}

    /// Gives the heap's free memory back to the system (`crate::memory`: at idle moments and
    /// after a burst, on the GUI thread), and says whether it did. glibc keeps it; other
    /// allocators give it back themselves.
    fn trim_heap(&self) -> bool {
        false
    }

    /// Gives back all the heap can when the system is short of memory.
    fn relieve_heap(&self) {
        self.trim_heap();
    }

    /// Calls `relieve` on the GUI thread when the system is short of memory, where it says so
    /// (macOS). Call once, after the QGuiApplication exists.
    fn watch_memory_pressure(&self, _relieve: extern "C" fn()) {}

    /// Makes the process one the system shows notifications for, in a run that has no Qt
    /// application (`--test-notification`). Call on the main thread.
    fn prepare_process(&self) {}

    /// How long the test notification command stays after it sent, where the system takes an
    /// app's notifications with it when it quits.
    fn notification_linger(&self) -> std::time::Duration {
        std::time::Duration::ZERO
    }

    /// Ends the app at the end of the quit flow (Main's `quitApp`, `Platform.quit` in QML):
    /// the windows close, the event loop ends and `main` does its last steps. Qt's own quit,
    /// unless the system brings that back as a new request (macOS).
    fn quit(&self) {
        crate::platform_qml::qobject::hyperbox_app_qt_quit();
    }

    /// The person kept working at the quit flow's question (or a draft could not be saved): a
    /// quit from the system that waits for the flow gets its answer, no.
    fn cancel_quit(&self) {}

    /// The event loop ended and the app's last steps ran; the process ends next. A quit from the
    /// system that waited for the flow gets its answer, yes.
    fn ended(&self) {}

    /// The system whose mail apps Hyperbox looks for accounts in (`hyperbox_migrate::scan`), or
    /// `None` where Hyperbox knows of none.
    fn mail_apps_platform(&self) -> Option<hyperbox_migrate::Platform> {
        None
    }
}

/// The platform this build runs on.
pub fn current() -> &'static dyn Platform {
    #[cfg(target_os = "linux")]
    return &linux::Linux;
    #[cfg(target_os = "macos")]
    return &macos::MacOS;
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    return &other::QtDefaults;
}

/// Applies the platform's Qt choices. `HYPERBOX_PLATFORM_THEME=<plugin>` loads that theme plugin
/// in place of the platform's choice (for example `kde`). It wins over `QT_QPA_PLATFORMTHEME`,
/// which desktop setups often set for every Qt app.
///
/// # Safety
/// Sets environment variables: call it before any other thread starts.
pub unsafe fn configure_qt(platform: &dyn Platform) {
    let theme = std::env::var_os("HYPERBOX_PLATFORM_THEME")
        .or_else(|| platform.qt_platform_theme().map(Into::into));
    if let Some(theme) = theme {
        // SAFETY: the caller promises that no other thread runs yet.
        unsafe { std::env::set_var("QT_QPA_PLATFORMTHEME", theme) };
    }
}
