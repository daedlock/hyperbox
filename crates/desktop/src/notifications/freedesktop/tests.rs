use super::*;
use crate::notifications::Category;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use zbus::connection::Builder;
use zbus::zvariant::OwnedValue;

struct Bus(Child);

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[derive(Debug, Default)]
struct Recording {
    replacements: Vec<u32>,
    closed: Vec<u32>,
}

struct Fake(Arc<Mutex<Recording>>);

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Fake {
    fn get_capabilities(&self) -> Vec<&str> {
        // As swaync 0.12 answers: it draws `image-data` but lists no `icon-static`.
        vec![
            "actions",
            "body",
            "body-markup",
            "body-images",
            "inline-reply",
        ]
    }

    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        app: &str,
        replaces: u32,
        icon: &str,
        summary: &str,
        body: &str,
        actions: Vec<String>,
        hints: HashMap<String, OwnedValue>,
        timeout: i32,
    ) -> u32 {
        assert_eq!(app, "Hyperbox");
        assert_eq!(icon, ICON_NAME);
        assert_eq!(summary, "Lina · Work");
        assert_eq!(body, "&lt;img&gt; R&amp;D");
        assert_eq!(actions, ["default", "Open Hyperbox", "join", "Join"]);
        assert_eq!(u8::try_from(&hints["urgency"]).unwrap(), 1);
        assert_eq!(
            <&str>::try_from(&hints["category"]).unwrap(),
            "email.arrived"
        );
        assert_eq!(
            hints["image-data"].value_signature().to_string(),
            "(iiibiiay)"
        );
        assert_eq!(timeout, -1);
        self.0.lock().unwrap().replacements.push(replaces);
        42
    }

    fn close_notification(&self, id: u32) {
        self.0.lock().unwrap().closed.push(id);
    }
}

async fn fake(address: &str) -> (Connection, Arc<Mutex<Recording>>) {
    let log = Arc::new(Mutex::new(Recording::default()));
    let bus = Builder::address(address)
        .unwrap()
        .serve_at(PATH, Fake(log.clone()))
        .unwrap()
        .name(SERVICE)
        .unwrap()
        .build()
        .await
        .unwrap();
    (bus, log)
}

async fn deliver(client: &mut Freedesktop, replaces: Option<&NoticeId>) -> Result<NoticeId> {
    let notice = Notice {
        summary: "Lina · Work",
        body: "<img> R&D",
        category: Category::MailArrived,
        buttons: &[("join", "Join")],
    };
    client.show(replaces, &notice).await
}

#[tokio::test]
async fn replace_activate_withdraw_and_restart_on_an_isolated_session_bus() {
    // Use an isolated bus with no desktop service activation.
    let mut config = tempfile::NamedTempFile::new().unwrap();
    config.write_all(br#"<busconfig>
      <type>session</type><listen>unix:tmpdir=/tmp</listen>
      <policy context="default"><allow own="*"/><allow send_destination="*"/><allow receive_sender="*"/></policy>
    </busconfig>"#).unwrap();
    let mut bus = Bus(Command::new("dbus-daemon")
        .arg(format!("--config-file={}", config.path().display()))
        .args(["--nofork", "--print-address=1"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap());
    let mut address = String::new();
    BufReader::new(bus.0.stdout.take().unwrap())
        .read_line(&mut address)
        .unwrap();
    let address = address.trim();
    tokio::time::timeout(Duration::from_secs(8), async {
        let connection = Builder::address(address).unwrap().build().await.unwrap();
        let mut client = Freedesktop::on_bus(connection).await.unwrap();
        assert!(deliver(&mut client, None).await.is_err());
        assert!(client.capabilities().await.is_err());

        let (server, log) = fake(address).await;
        let caps = client.capabilities().await.unwrap();
        assert!(caps.actions && caps.body_markup && !caps.persistence);
        let id = deliver(&mut client, None).await.unwrap();
        assert_eq!(deliver(&mut client, Some(&id)).await.unwrap(), id);
        assert_eq!(log.lock().unwrap().replacements, [0, 42]);
        server
            .emit_signal(
                None::<&str>,
                PATH,
                SERVICE,
                "ActivationToken",
                &(42u32, "virtual-token"),
            )
            .await
            .unwrap();
        server
            .emit_signal(
                None::<&str>,
                PATH,
                SERVICE,
                "ActionInvoked",
                &(42u32, "default"),
            )
            .await
            .unwrap();
        assert_eq!(
            client.next_event().await,
            Some(NoticeEvent::Activated {
                id: id.clone(),
                token: Some("virtual-token".into()),
                action: None,
            })
        );
        server
            .emit_signal(
                None::<&str>,
                PATH,
                SERVICE,
                "ActionInvoked",
                &(42u32, "join"),
            )
            .await
            .unwrap();
        assert_eq!(
            client.next_event().await,
            Some(NoticeEvent::Activated {
                id: id.clone(),
                token: None,
                action: Some("join".into()),
            })
        );
        client.close(&id).await.unwrap();
        assert_eq!(log.lock().unwrap().closed, [42]);
        server
            .emit_signal(
                None::<&str>,
                PATH,
                SERVICE,
                "NotificationClosed",
                &(42u32, 3u32),
            )
            .await
            .unwrap();
        assert_eq!(
            client.next_event().await,
            Some(NoticeEvent::Closed(id.clone()))
        );

        let old = deliver(&mut client, Some(&id)).await.unwrap();
        assert_eq!(log.lock().unwrap().replacements.last(), Some(&0));
        assert!(server.release_name(SERVICE).await.unwrap());
        let (new_server, new_log) = fake(address).await;
        let new = deliver(&mut client, Some(&old)).await.unwrap();
        assert_ne!(new, old);
        assert_eq!(new_log.lock().unwrap().replacements, [0]);
        assert_eq!(
            client.next_event().await,
            Some(NoticeEvent::ServiceLost(old.service().into()))
        );
        client.close(&old).await.unwrap();
        assert!(new_log.lock().unwrap().closed.is_empty());
        new_server
            .emit_signal(
                None::<&str>,
                PATH,
                SERVICE,
                "ActionInvoked",
                &(42u32, "default"),
            )
            .await
            .unwrap();
        assert_eq!(
            client.next_event().await,
            Some(NoticeEvent::Activated {
                id: new,
                token: None,
                action: None,
            })
        );
        client.close_all().await;
        while new_log.lock().unwrap().closed.is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(new_log.lock().unwrap().closed, [42]);
    })
    .await
    .expect("notification D-Bus round trip");
}
