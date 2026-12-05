//! `org.freedesktop.Application` on the session bus, for the `DBusActivatable` desktop entry.
//! A launcher, a dock or a desktop action sends `Activate` or `ActivateAction` to
//! `email.hyperbox.Hyperbox`, and a `mailto:` link that the desktop opens with Hyperbox comes in
//! `Open` (`MimeType=x-scheme-handler/mailto`). When Hyperbox runs, the bus delivers it to the running process: no new
//! process starts. When it does not run, the bus starts it from `email.hyperbox.Hyperbox.service`
//! (`hyperbox --background`) and then delivers it. No Qt.

#[cfg(target_os = "linux")]
use std::collections::HashMap;

#[cfg(target_os = "linux")]
use zbus::fdo::{RequestNameFlags, RequestNameReply};
#[cfg(target_os = "linux")]
use zbus::zvariant::OwnedValue;

use crate::mailto::Mailto;
#[cfg(target_os = "linux")]
use crate::notifications::APP_ID;

/// The object path for [`APP_ID`], as the Desktop Entry specification derives it.
#[cfg(target_os = "linux")]
const PATH: &str = hyperbox_core::profile::APP_PATH;

/// What a launch asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Launch {
    /// Show the window.
    Open,
    /// Show the window and start a new message (the desktop entry's `compose` action).
    Compose,
    /// Show the window and start a new message from a `mailto:` link.
    Mailto(Mailto),
}

impl Launch {
    /// The launch for the links or arguments `links`: a new message from the first `mailto:`
    /// link, else the window. Other links (files) are not opened.
    pub fn of_links<'a>(links: impl IntoIterator<Item = &'a str>) -> Self {
        links
            .into_iter()
            .find_map(Mailto::parse)
            .map_or(Self::Open, Self::Mailto)
    }
}

/// One launch: what it asks for and the compositor's activation token (empty without one).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub launch: Launch,
    pub token: String,
}

/// The desktop entry's action names (`Actions=` in `email.hyperbox.Hyperbox.desktop`).
pub const COMPOSE_ACTION: &str = "compose";

#[cfg(target_os = "linux")]
struct Application {
    on_request: Box<dyn Fn(Request) + Send + Sync>,
}

#[cfg(target_os = "linux")]
#[zbus::interface(name = "org.freedesktop.Application")]
impl Application {
    fn activate(&self, platform_data: HashMap<String, OwnedValue>) {
        (self.on_request)(request(Launch::Open, &platform_data));
    }

    /// A `mailto:` link starts a new message; other links only show the window.
    fn open(&self, uris: Vec<String>, platform_data: HashMap<String, OwnedValue>) {
        let launch = Launch::of_links(uris.iter().map(String::as_str));
        (self.on_request)(request(launch, &platform_data));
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

/// The activation token: Wayland's `activation-token`, else X11's `desktop-startup-id`.
#[cfg(target_os = "linux")]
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
#[cfg(target_os = "linux")]
pub async fn serve(
    on_request: impl Fn(Request) + Send + Sync + 'static,
) -> zbus::Result<Option<zbus::Connection>> {
    serve_on(zbus::connection::Builder::session()?, on_request).await
}

/// [`serve`] on the bus of `bus` (a test's private bus).
#[cfg(target_os = "linux")]
async fn serve_on(
    bus: zbus::connection::Builder<'_>,
    on_request: impl Fn(Request) + Send + Sync + 'static,
) -> zbus::Result<Option<zbus::Connection>> {
    let connection = bus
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

#[cfg(all(test, target_os = "linux"))]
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
        let launch = Launch::of_links(["hyperbox://return"]);
        assert_eq!(launch, Launch::Open);
        assert_eq!(
            request(launch, &data("activation-token", "wayland-1")),
            Request {
                launch: Launch::Open,
                token: "wayland-1".into()
            }
        );
        let entry = include_str!("../data/email.hyperbox.Hyperbox.desktop");
        let types = entry
            .lines()
            .filter_map(|l| l.strip_prefix("MimeType="))
            .collect::<Vec<_>>();
        assert_eq!(types.len(), 1, "one MimeType key: {entry}");
        assert!(
            types[0]
                .split(';')
                .any(|t| t == "x-scheme-handler/hyperbox"),
            "{entry}"
        );
        assert!(entry.lines().any(|l| l == "DBusActivatable=true"));
    }

    #[test]
    fn the_object_path_follows_the_app_id() {
        assert_eq!(PATH, format!("/{}", APP_ID.replace('.', "/")));
    }

    #[test]
    fn the_first_mailto_link_starts_a_message() {
        let launch = Launch::of_links([
            "file:///tmp/a.eml",
            "mailto:a@example.com",
            "mailto:b@example.com",
        ]);
        let Launch::Mailto(fields) = launch else {
            panic!("{launch:?}");
        };
        assert_eq!(fields.to, "a@example.com");
        assert_eq!(
            Launch::of_links(["--background", "file:///tmp/a.eml"]),
            Launch::Open
        );
        assert_eq!(Launch::of_links([]), Launch::Open);
    }

    /// A private bus from `tools/dbus/session.conf` (as `hb.py qmltest` uses): the desktop's
    /// own bus and a running Hyperbox are never asked.
    struct Bus {
        daemon: std::process::Child,
        address: String,
    }

    impl Bus {
        fn start() -> Self {
            use std::io::BufRead;
            let config = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/dbus/session.conf");
            let mut daemon = std::process::Command::new("dbus-daemon")
                .arg(format!("--config-file={config}"))
                .args(["--nofork", "--print-address=1"])
                .stdout(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            let mut address = String::new();
            std::io::BufReader::new(daemon.stdout.take().unwrap())
                .read_line(&mut address)
                .unwrap();
            Self {
                daemon,
                address: address.trim().to_owned(),
            }
        }

        fn builder(&self) -> zbus::connection::Builder<'_> {
            zbus::connection::Builder::address(self.address.as_str()).unwrap()
        }
    }

    impl Drop for Bus {
        fn drop(&mut self) {
            let _ = self.daemon.kill();
            let _ = self.daemon.wait();
        }
    }

    /// What a desktop sends: `Open` with a `mailto:` link and a token, `ActivateAction`
    /// compose, and `Open` with a file.
    #[tokio::test]
    async fn a_mailto_link_on_the_bus_reaches_the_running_hyperbox() {
        let bus = Bus::start();
        let (sent, mut got) = tokio::sync::mpsc::unbounded_channel();
        let _served = serve_on(bus.builder(), move |request| {
            let _ = sent.send(request);
        })
        .await
        .unwrap()
        .expect("the name is free on a private bus");
        let desktop = bus.builder().build().await.unwrap();
        let app = zbus::Proxy::new(&desktop, APP_ID, PATH, "org.freedesktop.Application")
            .await
            .unwrap();
        let token = data("activation-token", "wayland-7");
        let link = "mailto:sam@example.com?subject=Plans%0D%0ABcc:%20spy@example.net";

        let () = app
            .call("Open", &(vec![link], token.clone()))
            .await
            .unwrap();
        let request = got.recv().await.unwrap();
        assert_eq!(request.token, "wayland-7");
        assert_eq!(
            request.launch,
            Launch::Mailto(Mailto {
                to: "sam@example.com".into(),
                subject: "Plans  Bcc: spy@example.net".into(),
                ..Mailto::default()
            })
        );

        let no_parameter: Vec<OwnedValue> = Vec::new();
        let () = app
            .call("ActivateAction", &(COMPOSE_ACTION, no_parameter, token))
            .await
            .unwrap();
        assert_eq!(got.recv().await.unwrap().launch, Launch::Compose);

        let () = app
            .call(
                "Open",
                &(
                    vec!["file:///tmp/a.eml"],
                    HashMap::<String, OwnedValue>::new(),
                ),
            )
            .await
            .unwrap();
        assert_eq!(
            got.recv().await.unwrap(),
            Request {
                launch: Launch::Open,
                token: String::new()
            }
        );
    }
}
