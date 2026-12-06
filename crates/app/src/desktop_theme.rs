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
        // Where the colors came from, for the Desktop theme card ("From KDE: Nordic"); empty when
        // the desktop gives no colors.
        #[qproperty(QString, origin, READ, NOTIFY)]
        // The Desktop theme as a theme file, so "Duplicate and edit" starts from its seed.
        #[qproperty(QString, theme_text, READ, NOTIFY, cxx_name = "themeText")]
        type DesktopTheme = super::DesktopThemeRust;
    }

    impl cxx_qt::Initialize for DesktopTheme {}
    impl cxx_qt::Threading for DesktopTheme {}
}

use std::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use hyperbox_tokens::system::Scheme;
use hyperbox_tokens::theme;

pub struct DesktopThemeRust {
    ready: bool,
    dark: bool,
    motion_scale: f64,
    palettes_json: QString,
    sources: QString,
    origin: QString,
    theme_text: QString,
}

impl Default for DesktopThemeRust {
    fn default() -> Self {
        Self {
            ready: false,
            dark: true,
            motion_scale: 1.0,
            palettes_json: QString::default(),
            sources: QString::default(),
            origin: QString::default(),
            theme_text: QString::default(),
        }
    }
}

/// One read of the desktop, made on the background thread.
struct Reading {
    dark: bool,
    motion_scale: f64,
    palettes_json: String,
    sources: String,
    origin: String,
    theme_text: String,
}

/// Both Desktop palettes in `Theme.systemPalettes`' shape, made by the theme engine from the
/// desktop's seed: the accent, and the neutral, whose lightness the version it fits keeps as far as
/// the audit allows (docs/adr/0019).
fn desktop_palettes(seed: &theme::Seed) -> Result<String, hyperbox_tokens::Error> {
    let tokens = hyperbox_tokens::bundled();
    let mut out = serde_json::Map::new();
    for scheme in Scheme::ALL {
        let made = theme::make(&tokens, scheme, seed)?;
        out.insert(
            scheme.theme_id().into(),
            theme::version_json(&tokens, &made)?["palette"].clone(),
        );
    }
    Ok(serde_json::Value::Object(out).to_string())
}

fn read() -> Reading {
    let appearance = hyperbox_desktop::read();
    let palettes_json = desktop_palettes(&appearance.seed()).unwrap_or_else(|e| {
        // The built-in palettes stay in use.
        log::warn!("System palette: {e}");
        String::new()
    });
    Reading {
        dark: appearance.scheme.unwrap_or(Scheme::Dark) == Scheme::Dark,
        motion_scale: appearance.motion_scale.unwrap_or(1.0),
        palettes_json,
        sources: appearance.sources.join("\n"),
        origin: appearance.origin.clone().unwrap_or_default(),
        theme_text: theme::Theme {
            name: "Desktop".into(),
            author: None,
            dark: Some(appearance.seed()),
            light: Some(appearance.seed()),
        }
        .to_json(),
    }
}

/// The modification times of the files the sources read: a change in one means a new read.
fn stamps() -> Vec<Option<std::time::SystemTime>> {
    hyperbox_desktop::watched_files()
        .iter()
        .map(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok())
        .collect()
}

impl cxx_qt::Initialize for qobject::DesktopTheme {
    fn initialize(self: Pin<&mut Self>) {
        let qt_thread = self.qt_thread();
        let apply = {
            let qt_thread = qt_thread.clone();
            move |reading: Reading| qt_thread.queue(move |theme| theme.apply(reading)).is_ok()
        };
        // Follow the desktop: a new accent or light/dark choice applies at once. The watch runs
        // on its own thread and ends when the object is gone or there is no portal.
        let follow = apply.clone();
        hyperbox_desktop::watch(move || follow(read()));
        std::thread::spawn(move || {
            let files = qt_thread;
            if !apply(read()) {
                return;
            }
            // Theme tools write kdeglobals, qt6ct schemes, gtk.css and material.json: look at their
            // modification times every 2 s (a few stat calls), and read again 200 ms after a change,
            // when a tool that writes in steps is done.
            std::thread::spawn(move || {
                let mut last = stamps();
                loop {
                    std::thread::sleep(std::time::Duration::from_secs(2));
                    let now = stamps();
                    if now != last {
                        std::thread::sleep(std::time::Duration::from_millis(200));
                        last = stamps();
                        let reading = read();
                        if files.queue(move |theme| theme.apply(reading)).is_err() {
                            return;
                        }
                    }
                }
            });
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
            rust.origin = QString::from(reading.origin.as_str());
            rust.theme_text = QString::from(reading.theme_text.as_str());
            rust.palettes_json = QString::from(reading.palettes_json.as_str());
            rust.ready = true;
        }
        self.as_mut().dark_changed();
        self.as_mut().motion_scale_changed();
        self.as_mut().sources_changed();
        self.as_mut().origin_changed();
        self.as_mut().theme_text_changed();
        self.as_mut().ready_changed();
        self.palettes_json_changed();
    }
}
