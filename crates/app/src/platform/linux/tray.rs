//! The tray icon on Linux: a StatusNotifierItem over D-Bus (`hyperbox_desktop::linux::tray`), on the
//! service runtime. The item registers with the desktop's watcher off the GUI thread, so it
//! shows later than `start`; a glyph asked for while it started shows then.

use std::sync::{Arc, Mutex};

use cxx_qt::CxxQtThread;
use hyperbox_desktop::linux::tray::{self as sni, TrayAction, TrayIcon, TrayText};

use crate::service::service;
use crate::tray::qobject::Tray;
use crate::tray::{Action, Icon, TrayBackend, Words};

const LOCK: &str = "tray item lock";

/// The item once the desktop shows it, and the glyph it shows, or the one asked for while it
/// starts.
#[derive(Default)]
struct Item {
    tray: Option<sni::Tray>,
    icon: TrayIcon,
}

#[derive(Default)]
pub struct StatusNotifier {
    item: Arc<Mutex<Item>>,
}

impl TrayBackend for StatusNotifier {
    fn start(&mut self, tray: CxxQtThread<Tray>, words: Words, icon: Icon) -> bool {
        let text = TrayText {
            title: words.title,
            open: words.open,
            compose: words.compose,
            quit: words.quit,
        };
        let icon_at_start = sni_icon(icon);
        self.item.lock().expect(LOCK).icon = icon_at_start;
        let item = self.item.clone();
        let choices = tray.clone();
        service().spawn(async move {
            let on_action = move |action: TrayAction| {
                let action = match action {
                    TrayAction::Toggle => Action::Toggle,
                    TrayAction::Open => Action::Open,
                    TrayAction::Compose => Action::Compose,
                    TrayAction::Quit => Action::Quit,
                };
                let _ = choices.queue(move |tray| tray.chose(action));
            };
            let shown = match sni::start(text, icon_at_start, on_action).await {
                Ok(shown) => shown,
                Err(e) => {
                    log::warn!("no tray icon: {e}");
                    return;
                }
            };
            let wanted = {
                let mut item = item.lock().expect(LOCK);
                item.tray = Some(shown.clone());
                item.icon
            };
            // A change while the icon was starting.
            if wanted != icon_at_start {
                shown.show(wanted).await;
            }
            let _ = tray.queue(|tray| tray.set_available());
        });
        false
    }

    fn set_icon(&mut self, icon: Icon) {
        let icon = sni_icon(icon);
        let mut item = self.item.lock().expect(LOCK);
        item.icon = icon;
        if let Some(tray) = &item.tray {
            service().spawn(tray.show(icon));
        }
    }
}

fn sni_icon(icon: Icon) -> TrayIcon {
    TrayIcon {
        mail_waits: icon.mail_waits,
        dark: icon.dark,
    }
}
