//! `Platform`: a QML singleton with the operating system's choices, read from
//! [`crate::platform::current`], so QML never asks `Qt.platform.os` for them. `Qt.platform.os`
//! stays for the windowing system only (a saved window position on Wayland, the offscreen test
//! platform).

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// The system draws the app's menu bar (macOS): Main makes MacMenuBar.
        #[qproperty(bool, native_menu_bar, READ, CONSTANT, cxx_name = "nativeMenuBar")]
        /// The menu word for a new message: "Compose", or "New Message" where the system's
        /// menus say so.
        #[qproperty(QString, compose_word, READ, CONSTANT, cxx_name = "composeWord")]
        /// The system's name for reports ("Fedora Linux 43", "macOS 26.1").
        #[qproperty(QString, system_name, READ, CONSTANT, cxx_name = "systemName")]
        /// What About calls a release install that updates itself ("AppImage", "macOS app").
        #[qproperty(QString, install_label, READ, CONSTANT, cxx_name = "installLabel")]
        /// The person chooses whether the tray item shows (the macOS menu bar).
        #[qproperty(bool, tray_optional, READ, CONSTANT, cxx_name = "trayOptional")]
        type Platform = super::PlatformRust;
    }
}

use cxx_qt_lib::QString;

pub struct PlatformRust {
    native_menu_bar: bool,
    compose_word: QString,
    system_name: QString,
    install_label: QString,
    tray_optional: bool,
}

impl Default for PlatformRust {
    fn default() -> Self {
        let platform = crate::platform::current();
        Self {
            native_menu_bar: platform.native_menu_bar(),
            compose_word: QString::from(platform.compose_word()),
            system_name: QString::from(hyperbox_desktop::info::os_name().as_str()),
            install_label: QString::from(platform.install_label()),
            tray_optional: platform.tray_optional(),
        }
    }
}
