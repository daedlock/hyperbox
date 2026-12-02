//! `org.freedesktop.Application` on the session bus, for the `DBusActivatable` desktop entry.
//! A launcher, a dock or a desktop action sends `Activate` or `ActivateAction` to
//! `email.hyperbox.Hyperbox`. When Hyperbox runs, the bus delivers it to the running process: no new
//! process starts. When it does not run, the bus starts it from `email.hyperbox.Hyperbox.service`
//! (`hyperbox --background`) and then delivers it. No Qt.

use std::collections::HashMap;

use zbus::fdo::{RequestNameFlags, RequestNameReply};
use zbus::zvariant::OwnedValue;

use crate::notifications::APP_ID;

/// The object path for [`APP_ID`], as the Desktop Entry specification derives it.
const PATH: &str = hyperbox_core::profile::APP_PATH;

/// What a launch asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Launch {
    /// Show the window.
    Open,
    /// Show the window and start a new message (the desktop entry's `compose` action).
    Compose,
}

/// One launch: what it asks for and the compositor's activation token (empty without one).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub launch: Launch,
    pub token: String,
}

/// The desktop entry's action names (`Actions=` in `email.hyperbox.Hyperbox.desktop`).
pub const COMPOSE_ACTION: &str = "compose";

struct Application {
    on_request: Box<dyn Fn(Request) + Send + Sync>,
}

#[zbus::interface(name = "org.freedesktop.Application")]
impl Application {
    fn activate(&self, platform_data: HashMap<String, OwnedValue>) {
        (self.on_request)(request(Launch::Open, &platform_data));
    }

    /// Opening files and links (`mailto:`) is not supported yet: the window opens. A link to
    /// the app's own scheme (`hyperbox://return`, the "Open Hyperbox" button of a sign-in's
    /// browser page) comes here with the click's activation token, so the window comes to the
    /// front on Wayland.
    fn open(&self, uris: Vec<String>, platform_data: HashMap<String, OwnedValue>) {
        (self.on_request)(opened(&uris, &platform_data));
    }

    fn activate_action(
        &self,
        action_name: String,
        _parameter: Vec<OwnedValue>,
        platform_data: HashMap<String, OwnedValue>,
    ) -> zbus::fdo::Result<()> {
        let launch = match action_name.as_str() {
            COMPOSE_ACTION => Launch::Compose,
            _ => return Err(zbus::fdo::Error::NotSupported(action_name)),
        };
        (self.on_request)(request(launch, &platform_data));
        Ok(())
    }
}

/// What `Open` asks for: the window, whatever the URIs are (the app reads nothing from its own
/// `hyperbox://return`), with the activation token of the click that opened the link.
fn opened(_uris: &[String], platform_data: &HashMap<String, OwnedValue>) -> Request {
    request(Launch::Open, platform_data)
}

/// The activation token: Wayland's `activation-token`, else X11's `desktop-startup-id`.
fn request(launch: Launch, platform_data: &HashMap<String, OwnedValue>) -> Request {
    let token = ["activation-token", "desktop-startup-id"]
        .iter()
        .find_map(|key| String::try_from(platform_data.get(*key)?.try_clone().ok()?).ok())
        .unwrap_or_default();
    Request { launch, token }
}

/// Serves launches on the session bus. Returns the connection, which must stay alive, or `None`
/// when another process already owns the name (another Hyperbox profile); that process then gets
/// the launches.
pub async fn serve(
    on_request: impl Fn(Request) + Send + Sync + 'static,
) -> zbus::Result<Option<zbus::Connection>> {
    let connection = zbus::connection::Builder::session()?
        .serve_at(
            PATH,
            Application {
                on_request: Box::new(on_request),
            },
        )?
        .build()
        .await?;
    let reply = connection
        .request_name_with_flags(APP_ID, RequestNameFlags::DoNotQueue.into())
        .await;
    match reply {
        Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner) => Ok(Some(connection)),
        Ok(_) | Err(zbus::Error::NameTaken) => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::Value;

    fn data(key: &str, value: &str) -> HashMap<String, OwnedValue> {
        HashMap::from([(key.to_owned(), Value::from(value).try_into().unwrap())])
    }

    #[test]
    fn the_wayland_token_comes_first() {
        let mut both = data("activation-token", "wayland-1");
        both.extend(data("desktop-startup-id", "x11-1"));
        assert_eq!(request(Launch::Open, &both).token, "wayland-1");
        assert_eq!(
            request(Launch::Compose, &data("desktop-startup-id", "x11-1")).token,
            "x11-1"
        );
        assert_eq!(request(Launch::Open, &HashMap::new()).token, "");
    }

    /// The browser page's "Open Hyperbox" link: the desktop entry handles the app's scheme, and
    /// the link's `Open` brings the window with the click's token, so Wayland lets it come to
    /// the front.
    #[test]
    fn a_link_to_the_app_opens_the_window_with_its_token() {
        let link = vec!["hyperbox://return".to_owned()];
        assert_eq!(
            opened(&link, &data("activation-token", "wayland-1")),
            Request {
                launch: Launch::Open,
                token: "wayland-1".into()
            }
        );
        assert_eq!(opened(&link, &HashMap::new()).token, "");
        let entry = include_str!("../data/email.hyperbox.Hyperbox.desktop");
        assert!(
            entry
                .lines()
                .any(|l| l == "MimeType=x-scheme-handler/hyperbox;"),
            "{entry}"
        );
        assert!(entry.lines().any(|l| l == "DBusActivatable=true"));
    }

    #[test]
    fn the_object_path_follows_the_app_id() {
        assert_eq!(PATH, format!("/{}", APP_ID.replace('.', "/")));
    }
}
