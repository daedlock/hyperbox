//! org.freedesktop.Notifications on the session bus, as Geary uses it: app name, the
//! desktop-entry hint, the `email.arrived` category, a default action, and `replaces_id`
//! for one notification per account that changes in place.

use std::collections::HashMap;
use std::time::Duration;

use futures_util::StreamExt;
use zbus::message::Type;
use zbus::proxy::SignalStream;
use zbus::zvariant::Value;
use zbus::{Connection, MatchRule, MessageStream, Proxy};

use super::{
    APP_ID, Capabilities, ICON, ICON_NAME, Notice, NoticeEvent, NoticeId, Notifier, Result,
};

pub(super) const SERVICE: &str = "org.freedesktop.Notifications";
pub(super) const PATH: &str = "/org/freedesktop/Notifications";

pub struct Freedesktop {
    bus: Connection,
    signals: SignalStream<'static>,
    owners: MessageStream,
    // Only keep activation tokens for this process's own notices.
    active: HashMap<NoticeId, Option<String>>,
}

impl Freedesktop {
    pub async fn connect() -> Result<Self> {
        let bus = zbus::connection::Builder::session()?
            .method_timeout(Duration::from_secs(2))
            .build()
            .await?;
        Self::on_bus(bus).await
    }

    pub(super) async fn on_bus(bus: Connection) -> Result<Self> {
        let owner_rule = MatchRule::builder()
            .msg_type(Type::Signal)
            .sender("org.freedesktop.DBus")?
            .interface("org.freedesktop.DBus")?
            .path("/org/freedesktop/DBus")?
            .member("NameOwnerChanged")?
            .add_arg(SERVICE)?
            .build();
        let owners = MessageStream::for_match_rule(owner_rule, &bus, None).await?;
        let proxy = Proxy::new(&bus, SERVICE, PATH, SERVICE).await?;
        let signals = proxy.receive_all_signals().await?;
        Ok(Self {
            bus,
            signals,
            owners,
            active: HashMap::new(),
        })
    }

    /// The capabilities and the unique name of the daemon that answered.
    async fn query(&self) -> Result<(String, Vec<String>)> {
        let reply = self
            .bus
            .call_method(Some(SERVICE), PATH, Some(SERVICE), "GetCapabilities", &())
            .await?;
        let daemon = reply
            .header()
            .sender()
            .ok_or(zbus::Error::InvalidReply)?
            .to_string();
        Ok((daemon, reply.body().deserialize()?))
    }
}

fn capabilities(caps: &[String]) -> Capabilities {
    let has = |cap: &str| caps.iter().any(|c| c == cap);
    Capabilities {
        actions: has("actions"),
        body_markup: has("body-markup"),
        persistence: has("persistence"),
    }
}

impl Notifier for Freedesktop {
    fn kind(&self) -> &'static str {
        "freedesktop"
    }

    async fn capabilities(&mut self) -> Result<Capabilities> {
        Ok(capabilities(&self.query().await?.1))
    }

    async fn show(&mut self, replaces: Option<&NoticeId>, notice: &Notice<'_>) -> Result<NoticeId> {
        let (daemon, caps) = self.query().await?;
        let caps = capabilities(&caps);
        let replaces_id = replaces
            .filter(|id| id.service == daemon && self.active.contains_key(id))
            .map_or(0, |id| id.number);
        let actions: Vec<&str> = if caps.actions {
            let buttons = notice
                .buttons
                .iter()
                .flat_map(|(action, label)| [*action, *label]);
            ["default", "Open Hyperbox"]
                .into_iter()
                .chain(buttons)
                .collect()
        } else {
            vec![]
        };
        let body = notice.body.replace('\0', "");
        let body = if caps.body_markup {
            body.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
        } else {
            body
        };
        let width = ICON.width() as i32;
        let pixels = (
            width,
            ICON.height() as i32,
            width * 4,
            true,
            8i32,
            4i32,
            ICON.as_raw().as_slice(),
        );
        // The pixels too, not only the icon name: the name needs an installed icon theme
        // entry. `icon-static` is about animation frames, so swaync and mako, which draw
        // images, do not list it.
        let hints = HashMap::from([
            ("urgency", Value::from(1u8)),
            ("desktop-entry", Value::from(APP_ID)),
            ("category", Value::from(notice.category.freedesktop())),
            ("image-data", Value::from(pixels)),
        ]);
        // Address this exact daemon: if it restarts mid-call, the new server must never
        // replace some other application's notice that happens to have the same number.
        let reply = self
            .bus
            .call_method(
                Some(daemon.as_str()),
                PATH,
                Some(SERVICE),
                "Notify",
                &(
                    "Hyperbox",
                    replaces_id,
                    ICON_NAME,
                    notice.summary.replace(['\0', '\n', '\r'], " "),
                    body,
                    actions,
                    hints,
                    -1i32,
                ),
            )
            .await?;
        let id = NoticeId {
            service: daemon,
            number: reply.body().deserialize()?,
        };
        if id.number == 0 {
            return Err(zbus::Error::InvalidReply.into());
        }
        self.active.insert(id.clone(), None);
        Ok(id)
    }

    async fn close(&mut self, id: &NoticeId) -> Result<()> {
        if self.active.contains_key(id) {
            self.bus
                .call_method(
                    Some(id.service()),
                    PATH,
                    Some(SERVICE),
                    "CloseNotification",
                    &(id.number,),
                )
                .await?;
        }
        Ok(())
    }

    async fn close_all(&mut self) {
        for (id, _) in self.active.drain() {
            if let Ok(proxy) = Proxy::new(&self.bus, id.service(), PATH, SERVICE).await {
                let _ = proxy.call_noreply("CloseNotification", &(id.number,)).await;
            }
        }
    }

    /// Signals for a click and its activation token are processed on the same ordered
    /// stream; waking the caller for an engine event loses neither.
    async fn next_event(&mut self) -> Option<NoticeEvent> {
        loop {
            tokio::select! {
                owner = self.owners.next() => {
                    let msg = owner?.ok()?;
                    let Ok((_, old, _)) = msg.body().deserialize::<(String, String, String)>() else { continue };
                    if !old.is_empty() {
                        self.active.retain(|id, _| id.service != old);
                        return Some(NoticeEvent::ServiceLost(old));
                    }
                }
                message = self.signals.next() => {
                    let message = message?;
                    let header = message.header();
                    let Some(owner) = header.sender() else { continue };
                    let member = header.member().map(|name| name.as_str());
                    let body = message.body();
                    let id = |number| NoticeId { service: owner.to_string(), number };
                    match member {
                        Some("ActivationToken" | "ActionInvoked") => {
                            let Ok((number, text)) = body.deserialize::<(u32, String)>() else { continue };
                            let id = id(number);
                            let Some(token) = self.active.get_mut(&id) else { continue };
                            if member == Some("ActivationToken") {
                                *token = Some(text);
                            } else {
                                let action = (text != "default").then_some(text);
                                return Some(NoticeEvent::Activated { id, token: token.take(), action });
                            }
                        }
                        Some("NotificationClosed") => {
                            let Ok((number, _reason)) = body.deserialize::<(u32, u32)>() else { continue };
                            let id = id(number);
                            if self.active.remove(&id).is_some() {
                                return Some(NoticeEvent::Closed(id));
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
