use super::*;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use zbus::connection::Builder;

/// A private bus with no service activation: the machine's own daemon is never asked.
struct Bus {
    daemon: Child,
    address: String,
    _config: tempfile::NamedTempFile,
}

impl Bus {
    fn start() -> Self {
        let mut config = tempfile::NamedTempFile::new().unwrap();
        config.write_all(br#"<busconfig>
          <type>session</type><listen>unix:tmpdir=/tmp</listen>
          <policy context="default"><allow own="*"/><allow send_destination="*"/><allow receive_sender="*"/></policy>
        </busconfig>"#).unwrap();
        let mut daemon = Command::new("dbus-daemon")
            .arg(format!("--config-file={}", config.path().display()))
            .args(["--nofork", "--print-address=1"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut address = String::new();
        BufReader::new(daemon.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();
        Self {
            daemon,
            address: address.trim().to_owned(),
            _config: config,
        }
    }

    async fn connect(&self) -> Connection {
        Builder::address(self.address.as_str())
            .unwrap()
            .build()
            .await
            .unwrap()
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

struct New(String);

#[zbus::interface(name = "org.freedesktop.UPower.PowerProfiles")]
impl New {
    #[zbus(property)]
    fn active_profile(&self) -> String {
        self.0.clone()
    }

    #[zbus(property)]
    fn set_active_profile(&mut self, profile: String) {
        self.0 = profile;
    }
}

struct Old(String);

#[zbus::interface(name = "net.hadess.PowerProfiles")]
impl Old {
    #[zbus(property)]
    fn active_profile(&self) -> String {
        self.0.clone()
    }

    #[zbus(property)]
    fn set_active_profile(&mut self, profile: String) {
        self.0 = profile;
    }
}

/// Watches `bus` on a task; the calls of `changed` land in the returned list.
async fn watching(bus: &Bus) -> Arc<Mutex<Vec<bool>>> {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let log = calls.clone();
    let connection = bus.connect().await;
    tokio::spawn(async move { watch(&connection, move |on| log.lock().unwrap().push(on)).await });
    calls
}

async fn until(calls: &Mutex<Vec<bool>>, expected: &[bool]) {
    tokio::time::timeout(Duration::from_secs(8), async {
        while calls.lock().unwrap().as_slice() != expected {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{:?} != {expected:?}", calls.lock().unwrap()));
}

/// Sets the profile as `powerprofilesctl set` does, on the fake daemon.
async fn set(bus: &Bus, name: &str, path: &str, profile: &str) {
    let client = bus.connect().await;
    Proxy::new(&client, name, path, name)
        .await
        .unwrap()
        .set_property("ActiveProfile", profile)
        .await
        .unwrap();
}

#[test]
fn only_power_saver_is_power_saver() {
    assert!(is_power_saver("power-saver"));
    for profile in ["balanced", "performance", "", "Power-Saver", "power-saver "] {
        assert!(!is_power_saver(profile), "{profile:?}");
    }
}

#[tokio::test]
async fn without_the_daemon_it_returns_at_once_and_reports_nothing() {
    let bus = Bus::start();
    let connection = bus.connect().await;
    let calls = Mutex::new(Vec::new());
    tokio::time::timeout(
        Duration::from_secs(8),
        watch(&connection, |on| calls.lock().unwrap().push(on)),
    )
    .await
    .expect("the watch returned");
    assert!(calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn reports_the_profile_now_and_each_change() {
    let bus = Bus::start();
    let (name, path) = DAEMONS[0];
    let _daemon = Builder::address(bus.address.as_str())
        .unwrap()
        .serve_at(path, New("power-saver".into()))
        .unwrap()
        .name(name)
        .unwrap()
        .build()
        .await
        .unwrap();
    let calls = watching(&bus).await;
    until(&calls, &[true]).await;
    set(&bus, name, path, "balanced").await;
    until(&calls, &[true, false]).await;
    // Only a change to or from power-saver is reported.
    set(&bus, name, path, "performance").await;
    set(&bus, name, path, "power-saver").await;
    until(&calls, &[true, false, true]).await;
}

#[tokio::test]
async fn an_older_daemon_answers_on_its_old_name() {
    let bus = Bus::start();
    let (name, path) = DAEMONS[1];
    let _daemon = Builder::address(bus.address.as_str())
        .unwrap()
        .serve_at(path, Old("balanced".into()))
        .unwrap()
        .name(name)
        .unwrap()
        .build()
        .await
        .unwrap();
    let calls = watching(&bus).await;
    until(&calls, &[false]).await;
    set(&bus, name, path, "power-saver").await;
    until(&calls, &[false, true]).await;
}
