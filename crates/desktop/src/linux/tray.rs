//! The tray icon: a StatusNotifierItem with a menu, over D-Bus. The desktop draws it (a panel, a
//! bar, the system tray). Hyperbox gets the user's choices as [`TrayAction`]s. No Qt.

use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use ksni::TrayMethods;
use ksni::menu::{MenuItem, StandardItem};

use crate::notifications::{APP_ID, ICON_NAME};
use crate::tray_glyphs::{CLEAR, WAITS};

/// What the user chose in the tray.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAction {
    /// A click on the icon: show the window, or hide it when it shows.
    Toggle,
    Open,
    Compose,
    Quit,
}

/// The words in the tray, in the user's language (the app translates them).
#[derive(Clone, Debug)]
pub struct TrayText {
    pub title: String,
    pub open: String,
    pub compose: String,
    pub quit: String,
}

/// What the icon shows. The glyph is the status: paper inside the box while mail waits, an empty
/// opening when the inbox is clear (Hyperbox Brand hand-off, "Glyphs for top bars, trays
/// and panels").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrayIcon {
    pub mail_waits: bool,
    /// The desktop prefers dark. A bar that takes pixmaps only gets the white glyph then, and the
    /// black one on a light desktop; a bar that finds the icon name recolors it itself.
    pub dark: bool,
}

/// A tray icon on the session bus. Dropping it leaves the icon until the process ends.
#[derive(Clone)]
pub struct Tray {
    handle: ksni::Handle<Item>,
    /// The last icon asked for: every update shows it, so updates that run out of order end on it.
    wanted: Arc<Mutex<TrayIcon>>,
}

impl Tray {
    /// Shows a new status, or the other glyph color. The icon counts from the call, not from when
    /// the returned future runs.
    pub fn show(&self, icon: TrayIcon) -> impl Future<Output = ()> + Send + 'static {
        *self.wanted.lock().expect("tray icon lock") = icon;
        let (handle, wanted) = (self.handle.clone(), self.wanted.clone());
        async move {
            handle
                .update(move |item| item.icon = *wanted.lock().expect("tray icon lock"))
                .await;
        }
    }
}

/// Shows the tray icon. Fails when the session has no tray host (a StatusNotifierWatcher) or no
/// session bus; the app then keeps its window behavior without a tray.
pub async fn start(
    text: TrayText,
    icon: TrayIcon,
    on_action: impl Fn(TrayAction) + Send + Sync + 'static,
) -> Result<Tray, ksni::Error> {
    let item = Item {
        text,
        icon,
        icon_theme_path: installed_icon_dir(&crate::data_dirs()).unwrap_or_default(),
        on_action: Box::new(on_action),
    };
    let handle = item.spawn().await?;
    Ok(Tray {
        handle,
        wanted: Arc::new(Mutex::new(icon)),
    })
}

/// The installed one-color glyphs (`hicolor/symbolic/apps`, README), by name: the bar finds them
/// in the icon theme and gives them its own text color.
fn icon_name(icon: TrayIcon) -> String {
    let clear = if icon.mail_waits { "" } else { "clear-" };
    format!("{ICON_NAME}-{clear}symbolic")
}

/// Find one directory with both glyphs so the host can resolve either state by name.
/// Without it, publish only pixmaps: some hosts do not fall back from an unresolved name.
fn installed_icon_dir(data_dirs: &[PathBuf]) -> Option<String> {
    let files = [true, false].map(|mail_waits| {
        format!(
            "{}.svg",
            icon_name(TrayIcon {
                mail_waits,
                dark: true
            })
        )
    });
    data_dirs.iter().find_map(|dir| {
        let apps = dir.join("icons/hicolor/symbolic/apps");
        if apps.is_absolute() && files.iter().all(|file| apps.join(file).is_file()) {
            apps.into_os_string().into_string().ok()
        } else {
            None
        }
    })
}

fn pixmaps(icon: TrayIcon) -> Vec<ksni::Icon> {
    let pngs = if icon.mail_waits { &WAITS } else { &CLEAR };
    pngs.iter()
        .map(|png| {
            let mut glyph = decode(png);
            if !icon.dark {
                // One color: keep the coverage (alpha), make it black.
                glyph.pixels_mut().for_each(|p| p.0[..3].fill(0));
            }
            argb(&glyph)
        })
        .collect()
}

fn decode(png: &[u8]) -> image::RgbaImage {
    image::load_from_memory(png)
        .expect("bundled tray icon is a PNG")
        .to_rgba8()
}

pub struct Item {
    text: TrayText,
    icon: TrayIcon,
    /// The directory containing both named glyphs, or empty for a pixmap-only item.
    icon_theme_path: String,
    on_action: Box<dyn Fn(TrayAction) + Send + Sync>,
}

impl ksni::Tray for Item {
    fn id(&self) -> String {
        APP_ID.into()
    }
    fn title(&self) -> String {
        self.text.title.clone()
    }
    fn category(&self) -> ksni::Category {
        ksni::Category::Communications
    }
    fn icon_name(&self) -> String {
        if self.icon_theme_path.is_empty() {
            String::new()
        } else {
            icon_name(self.icon)
        }
    }
    fn icon_theme_path(&self) -> String {
        self.icon_theme_path.clone()
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        pixmaps(self.icon)
    }
    fn activate(&mut self, _x: i32, _y: i32) {
        (self.on_action)(TrayAction::Toggle);
    }
    fn menu(&self) -> Vec<MenuItem<Self>> {
        let item = |label: &str, action: TrayAction| {
            StandardItem {
                label: label.into(),
                activate: Box::new(move |tray: &mut Self| (tray.on_action)(action)),
                ..Default::default()
            }
            .into()
        };
        vec![
            item(&self.text.open, TrayAction::Open),
            item(&self.text.compose, TrayAction::Compose),
            MenuItem::Separator,
            item(&self.text.quit, TrayAction::Quit),
        ]
    }
}

/// StatusNotifierItem pixmaps are ARGB32 in network byte order.
fn argb(image: &image::RgbaImage) -> ksni::Icon {
    let data = image
        .pixels()
        .flat_map(|p| [p[3], p[0], p[1], p[2]])
        .collect();
    ksni::Icon {
        width: image.width() as i32,
        height: image.height() as i32,
        data,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixmap_is_argb_in_network_order() {
        let image = image::RgbaImage::from_raw(2, 1, vec![10, 20, 30, 40, 1, 2, 3, 255]).unwrap();
        let icon = argb(&image);
        assert_eq!((icon.width, icon.height), (2, 1));
        assert_eq!(icon.data, vec![40, 10, 20, 30, 255, 1, 2, 3]);
    }

    #[test]
    fn tray_pixmaps_are_square_and_one_per_size() {
        for pngs in [&WAITS, &CLEAR] {
            let sizes: Vec<u32> = pngs.iter().map(|png| decode(png).width()).collect();
            assert_eq!(sizes, [16, 20, 22, 24, 32, 40, 44, 48, 64]);
            assert!(
                pngs.iter()
                    .map(|png| decode(png))
                    .all(|i| i.width() == i.height())
            );
        }
    }

    #[test]
    fn the_glyph_names_the_status() {
        let icon = |mail_waits| TrayIcon {
            mail_waits,
            dark: true,
        };
        assert_eq!(icon_name(icon(true)), "email.hyperbox.Hyperbox-symbolic");
        assert_eq!(
            icon_name(icon(false)),
            "email.hyperbox.Hyperbox-clear-symbolic"
        );
        assert_ne!(pixmaps(icon(true))[0].data, pixmaps(icon(false))[0].data);
    }

    #[test]
    fn the_installed_glyphs_use_no_clip_path() {
        // Qt's SVG reader draws the shapes inside a clipPath, so a Qt bar showed a black square.
        let glyphs = [
            include_str!(
                "../../data/icons/hicolor/symbolic/apps/email.hyperbox.Hyperbox-symbolic.svg"
            ),
            include_str!(
                "../../data/icons/hicolor/symbolic/apps/email.hyperbox.Hyperbox-clear-symbolic.svg"
            ),
        ];
        for svg in glyphs {
            assert!(!svg.contains("clipPath"));
        }
    }

    #[test]
    fn the_item_names_the_glyphs_only_when_both_share_an_icon_directory() {
        use ksni::Tray as _;

        let home = tempfile::tempdir().unwrap();
        let system = tempfile::tempdir().unwrap();
        let dirs = [home.path().to_path_buf(), system.path().to_path_buf()];
        assert_eq!(installed_icon_dir(&dirs), None);

        let home_apps = home.path().join("icons/hicolor/symbolic/apps");
        let system_apps = system.path().join("icons/hicolor/symbolic/apps");
        let waits = "email.hyperbox.Hyperbox-symbolic.svg";
        let clear = "email.hyperbox.Hyperbox-clear-symbolic.svg";
        for apps in [&home_apps, &system_apps] {
            std::fs::create_dir_all(apps).unwrap();
        }
        std::fs::write(home_apps.join(waits), "<svg/>").unwrap();
        assert_eq!(installed_icon_dir(&dirs), None);
        std::fs::write(system_apps.join(clear), "<svg/>").unwrap();

        let mut item = Item {
            text: TrayText {
                title: String::new(),
                open: String::new(),
                compose: String::new(),
                quit: String::new(),
            },
            icon: TrayIcon::default(),
            icon_theme_path: installed_icon_dir(&dirs).unwrap_or_default(),
            on_action: Box::new(|_| {}),
        };
        assert!(item.icon_name().is_empty());
        assert!(item.icon_theme_path().is_empty());
        assert!(!item.icon_pixmap().is_empty());

        std::fs::write(system_apps.join(waits), "<svg/>").unwrap();
        item.icon_theme_path = installed_icon_dir(&dirs).unwrap();
        assert_eq!(item.icon_theme_path(), system_apps.to_str().unwrap());
        assert_eq!(item.icon_name(), "email.hyperbox.Hyperbox-clear-symbolic");
        item.icon.mail_waits = true;
        assert_eq!(item.icon_name(), "email.hyperbox.Hyperbox-symbolic");
        assert!(!item.icon_pixmap().is_empty());

        std::fs::write(home_apps.join(clear), "<svg/>").unwrap();
        assert_eq!(installed_icon_dir(&dirs).as_deref(), home_apps.to_str());
    }

    #[test]
    fn pixmaps_are_white_on_a_dark_desktop_and_black_on_a_light_one() {
        let colors = |dark| {
            let icons = pixmaps(TrayIcon {
                mail_waits: true,
                dark,
            });
            let mut seen: Vec<[u8; 3]> = icons
                .iter()
                .flat_map(|i| {
                    i.data
                        .chunks(4)
                        .filter(|p| p[0] > 0)
                        .map(|p| [p[1], p[2], p[3]])
                })
                .collect();
            seen.dedup();
            (seen, icons)
        };
        let (white, dark) = colors(true);
        let (black, light) = colors(false);
        assert_eq!(white, [[255, 255, 255]]);
        assert_eq!(black, [[0, 0, 0]]);
        // The same coverage: only the color changes.
        let alpha = |icons: &[ksni::Icon]| -> Vec<u8> {
            icons
                .iter()
                .flat_map(|i| i.data.iter().step_by(4).copied())
                .collect()
        };
        assert_eq!(alpha(&dark), alpha(&light));
    }
}
