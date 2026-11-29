//! Whether the connection is metered, from the desktop's network portal
//! (org.freedesktop.portal.NetworkMonitor, which asks NetworkManager). The background attachment
//! download stops on a metered connection (HB-144).

use ashpd::desktop::network_monitor::NetworkMonitor;
use futures_util::StreamExt;

/// Reports metering and transitions from unavailable to available.
pub async fn watch_network(changed: impl Fn(bool, bool) + Send) {
    let Ok(monitor) = NetworkMonitor::new().await else {
        return;
    };
    let Ok(mut updates) = monitor.receive_changed().await else {
        return;
    };
    let mut available = None;
    loop {
        if let Ok(status) = monitor.status().await {
            changed(
                status.is_metered(),
                available == Some(false) && status.is_available(),
            );
            available = Some(status.is_available());
        }
        if updates.next().await.is_none() {
            break;
        }
    }
}
