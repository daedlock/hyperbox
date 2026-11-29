//! Whether the desktop's power profile is power-saver, from power-profiles-daemon (or tuned-ppd)
//! on the system bus. In power-saver mode the background calendar sync and attachment prefetch
//! wait (HB-206).

use futures_util::StreamExt;
use zbus::{Connection, Proxy};

/// The daemon's names, newest first; each name is also its interface. Daemons before 0.20 have
/// only the old name and path.
const DAEMONS: [(&str, &str); 2] = [
    (
        "org.freedesktop.UPower.PowerProfiles",
        "/org/freedesktop/UPower/PowerProfiles",
    ),
    ("net.hadess.PowerProfiles", "/net/hadess/PowerProfiles"),
];

/// Reports power-saver now and at each change. Without the daemon it returns at once and never
/// calls `changed`.
pub async fn watch_power_saver(changed: impl Fn(bool) + Send) {
    if let Ok(bus) = Connection::system().await {
        watch(&bus, changed).await;
    }
}

async fn watch(bus: &Connection, changed: impl Fn(bool) + Send) {
    for (name, path) in DAEMONS {
        let Ok(proxy) = Proxy::new(bus, name, path, name).await else {
            continue;
        };
        let Ok(profile) = proxy.get_property::<String>("ActiveProfile").await else {
            continue;
        };
        let mut saver = is_power_saver(&profile);
        changed(saver);
        let mut updates = proxy
            .receive_property_changed::<String>("ActiveProfile")
            .await;
        while let Some(update) = updates.next().await {
            let Ok(profile) = update.get().await else {
                continue;
            };
            if is_power_saver(&profile) != saver {
                saver = !saver;
                changed(saver);
            }
        }
        return;
    }
}

/// The daemon's `ActiveProfile` is one of "power-saver", "balanced" and "performance".
fn is_power_saver(profile: &str) -> bool {
    profile == "power-saver"
}

#[cfg(test)]
mod tests;
