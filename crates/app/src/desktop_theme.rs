//! `DesktopTheme`: a QML singleton with the desktop's appearance for the System theme: light or
//! dark, both System palettes made from the desktop's colors (docs/adr/0005), and the motion scale.
//! It reads the desktop on a background thread (D-Bus and files), then follows portal changes.
//! `Main.qml` applies it to `Theme`.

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
        // False until the first read is done.
        #[qproperty(bool, ready, READ, NOTIFY)]
        // The desktop prefers dark (or says nothing).
        #[qproperty(bool, dark, READ, NOTIFY)]
        // 1 = full motion, 0 = reduced motion.
        #[qproperty(f64, motion_scale, READ, NOTIFY, cxx_name = "motionScale")]
        // `{ "system-dark": {…}, "system-light": {…} }`, in the shape of `Theme._palettes`.
        // Set last on each read: a change means everything above is current.
        #[qproperty(QString, palettes_json, READ, NOTIFY, cxx_name = "palettesJson")]
        // Where each value came from, one `value: source` per line, for the log.
        #[qproperty(QString, sources, READ, NOTIFY)]
        type DesktopTheme = super::DesktopThemeRust;
    }

    impl cxx_qt::Initialize for DesktopTheme {}
    impl cxx_qt::Threading for DesktopTheme {}
}

use std::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use hyperbox_tokens::system::{Scheme, palettes_json};

pub struct DesktopThemeRust {
    ready: bool,
    dark: bool,
    motion_scale: f64,
    palettes_json: QString,
    sources: QString,
}

impl Default for DesktopThemeRust {
    fn default() -> Self {
        Self {
            ready: false,
            dark: true,
            motion_scale: 1.0,
            palettes_json: QString::default(),
            sources: QString::default(),
        }
    }
}

/// One read of the desktop, made on the background thread.
struct Reading {
    dark: bool,
    motion_scale: f64,
    palettes_json: String,
    sources: String,
}

fn read() -> Reading {
    let appearance = hyperbox_desktop::read();
    let tokens = hyperbox_tokens::bundled();
    let palettes_json = palettes_json(&tokens, &appearance.desktop_colors()).unwrap_or_else(|e| {
        // The built-in palettes stay in use.
        eprintln!("hyperbox: System palette: {e}");
        String::new()
    });
    Reading {
        dark: appearance.scheme.unwrap_or(Scheme::Dark) == Scheme::Dark,
        motion_scale: appearance.motion_scale.unwrap_or(1.0),
        palettes_json,
        sources: appearance.sources.join("\n"),
    }
}

impl cxx_qt::Initialize for qobject::DesktopTheme {
    fn initialize(self: Pin<&mut Self>) {
        let qt_thread = self.qt_thread();
        std::thread::spawn(move || {
            let apply =
                |reading: Reading| qt_thread.queue(move |theme| theme.apply(reading)).is_ok();
            if !apply(read()) {
                return;
            }
            // Follow the desktop: a new accent or light/dark choice applies at once. Ends when the
            // object is gone or there is no portal.
            let _ = hyperbox_desktop::portal::watch(|| apply(read()));
        });
    }
}

impl qobject::DesktopTheme {
    fn apply(mut self: Pin<&mut Self>, reading: Reading) {
        {
            let mut rust = self.as_mut().rust_mut();
            rust.dark = reading.dark;
            rust.motion_scale = reading.motion_scale;
            rust.sources = QString::from(reading.sources.as_str());
            rust.palettes_json = QString::from(reading.palettes_json.as_str());
            rust.ready = true;
        }
        self.as_mut().dark_changed();
        self.as_mut().motion_scale_changed();
        self.as_mut().sources_changed();
        self.as_mut().ready_changed();
        self.palettes_json_changed();
    }
}
