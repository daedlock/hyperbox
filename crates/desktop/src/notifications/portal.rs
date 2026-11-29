//! org.freedesktop.portal.Notification, for a Flatpak sandbox. The app picks each id, so
//! adding again with the same id updates that notification in place. The portal reports
//! clicks but not closes.

use std::pin::Pin;

use ashpd::desktop::Icon;
use ashpd::desktop::notification::{Action, Button, Notification, NotificationProxy, Priority};
use futures_util::{Stream, StreamExt};

use super::{Capabilities, ICON_NAME, Notice, NoticeEvent, NoticeId, Notifier, Result};

const SERVICE: &str = "portal";

pub struct Portal {
    proxy: NotificationProxy<'static>,
    actions: Pin<Box<dyn Stream<Item = Action> + Send>>,
    next: u32,
    shown: std::collections::BTreeSet<u32>,
}

fn key(number: u32) -> String {
    format!("hyperbox-{number}")
}

impl Portal {
    pub async fn connect() -> Result<Self> {
        let proxy = NotificationProxy::new().await?;
        let actions = Box::pin(proxy.receive_action_invoked().await?);
        Ok(Self {
            proxy,
            actions,
            next: 1,
            shown: Default::default(),
        })
    }
}

impl Notifier for Portal {
    fn kind(&self) -> &'static str {
        "portal"
    }

    async fn capabilities(&mut self) -> Result<Capabilities> {
        Ok(Capabilities {
            actions: true,
            body_markup: false,
            persistence: true,
        })
    }

    async fn show(&mut self, replaces: Option<&NoticeId>, notice: &Notice<'_>) -> Result<NoticeId> {
        let number = match replaces {
            Some(id) if id.service() == SERVICE && self.shown.contains(&id.number()) => id.number(),
            _ => {
                self.next += 1;
                self.next - 1
            }
        };
        let notification = notice.buttons.iter().fold(
            Notification::new(&notice.summary.replace(['\0', '\n', '\r'], " "))
                .body(notice.body.replace('\0', "").as_str())
                .icon(Icon::with_names([ICON_NAME]))
                .priority(Priority::Normal)
                .default_action("default"),
            |n, (action, label)| n.button(Button::new(label, action)),
        );
        self.proxy
            .add_notification(&key(number), notification)
            .await?;
        self.shown.insert(number);
        Ok(NoticeId::new(SERVICE, number))
    }

    async fn close(&mut self, id: &NoticeId) -> Result<()> {
        if id.service() == SERVICE && self.shown.remove(&id.number()) {
            self.proxy.remove_notification(&key(id.number())).await?;
        }
        Ok(())
    }

    async fn close_all(&mut self) {
        for number in std::mem::take(&mut self.shown) {
            let _ = self.proxy.remove_notification(&key(number)).await;
        }
    }

    async fn next_event(&mut self) -> Option<NoticeEvent> {
        loop {
            let action = self.actions.next().await?;
            let Some(number) = action
                .id()
                .strip_prefix("hyperbox-")
                .and_then(|n| n.parse().ok())
            else {
                continue;
            };
            if self.shown.remove(&number) {
                let name = action.name();
                return Some(NoticeEvent::Activated {
                    id: NoticeId::new(SERVICE, number),
                    token: None,
                    action: (name != "default").then(|| name.to_owned()),
                });
            }
        }
    }
}
