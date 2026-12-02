//! Scheduled mail coming due. An Outbox list shows a scheduled Message under Scheduled until its
//! time ([`OutboxItem::scheduled`]). When the time comes, the Account's loop sends it and its
//! events refresh the lists; while the Account is offline nothing is sent, so this task tells
//! the lists itself: the Message moves from Scheduled to the Outbox at its time.

use std::sync::Weak;

use tokio::sync::broadcast::error::RecvError;

use crate::{Clock, Event, Inner, OutboxId, OutboxItem, OutboxState};

/// Sends [`Event::Outbox`] with [`OutboxState::Queued`] for each scheduled Message whose time
/// came while it still waits in the Outbox. It reads the Outbox again after each Outbox event
/// (a new time, a send, an undo) and ends with the engine.
pub(crate) async fn announce_due(inner: Weak<Inner>) {
    let Some(mut events) = inner.upgrade().map(|i| i.events.subscribe()) else {
        return;
    };
    loop {
        let Some((clock, waiting)) = scheduled(&inner).await else {
            return;
        };
        // `send_at` is in whole seconds: the next second is surely past the time in ms.
        let next = waiting.iter().map(|i| i.send_at).min();
        let wake = async {
            match next {
                Some(at) => tokio::time::sleep_until(clock.instant((at + 1) * 1000)).await,
                None => std::future::pending().await,
            }
        };
        tokio::pin!(wake);
        let due = loop {
            tokio::select! {
                () = &mut wake => break true,
                event = events.recv() => match event {
                    Ok(Event::Outbox { .. }) | Err(RecvError::Lagged(_)) => break false,
                    Ok(_) => continue,
                    Err(RecvError::Closed) => return,
                },
            }
        };
        if !due {
            continue;
        }
        let Some(inner) = inner.upgrade() else { return };
        let now = inner.clock.now_ms();
        let Ok(items) = inner.db.call(move |s| s.queue.outbox(now)).await else {
            continue;
        };
        let was: Vec<OutboxId> = waiting.iter().map(|i| i.id).collect();
        for item in items {
            if was.contains(&item.id) && !item.scheduled && item.state == OutboxState::Queued {
                let _ = inner.events.send(Event::Outbox {
                    id: item.id,
                    account: item.account,
                    state: OutboxState::Queued,
                });
            }
        }
    }
}

/// The engine's clock and the Outbox Messages that wait for a time to come. A failed read is
/// an empty list: the next Outbox event reads again.
async fn scheduled(inner: &Weak<Inner>) -> Option<(Clock, Vec<OutboxItem>)> {
    let inner = inner.upgrade()?;
    let now = inner.clock.now_ms();
    let items = inner.db.call(move |s| s.queue.outbox(now)).await;
    let waiting = items
        .unwrap_or_default()
        .into_iter()
        .filter(|i| i.scheduled)
        .collect();
    Some((inner.clock.clone(), waiting))
}
