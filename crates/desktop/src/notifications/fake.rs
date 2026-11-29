//! A notifier that shows nothing: it records each call, and a test drives clicks, closes
//! and a lost service through its [`Driver`]. Also the stand-in on an OS that has no
//! implementation yet.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::mpsc;

use super::{Capabilities, Error, Notice, NoticeEvent, NoticeId, Notifier, Result};

const SERVICE: &str = "fake";

/// One `show` call as the service got it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub number: u32,
    /// The notification it updated in place, if any.
    pub replaced: Option<u32>,
    pub summary: String,
    pub body: String,
    pub category: super::Category,
    /// The button actions, in order.
    pub buttons: Vec<String>,
}

#[derive(Debug, Default)]
pub struct Log {
    pub shown: Vec<Shown>,
    pub closed: Vec<u32>,
    /// On screen now.
    pub open: BTreeSet<u32>,
    /// Every call fails while set, as when the daemon does not answer.
    pub failing: bool,
}

pub struct Fake {
    log: Arc<Mutex<Log>>,
    events: mpsc::UnboundedReceiver<NoticeEvent>,
    next: u32,
}

/// The test's side of a [`Fake`].
#[derive(Clone)]
pub struct Driver {
    log: Arc<Mutex<Log>>,
    events: mpsc::UnboundedSender<NoticeEvent>,
}

pub fn fake() -> (Fake, Driver) {
    let log = Arc::new(Mutex::new(Log::default()));
    let (send, events) = mpsc::unbounded_channel();
    (
        Fake {
            log: log.clone(),
            events,
            next: 1,
        },
        Driver { log, events: send },
    )
}

pub fn id(number: u32) -> NoticeId {
    NoticeId::new(SERVICE, number)
}

impl Driver {
    pub fn log(&self) -> std::sync::MutexGuard<'_, Log> {
        self.log.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn click(&self, number: u32) {
        self.activate(number, None);
    }

    /// A press on the button with this action.
    pub fn press(&self, number: u32, action: &str) {
        self.activate(number, Some(action.into()));
    }

    fn activate(&self, number: u32, action: Option<String>) {
        let _ = self.events.send(NoticeEvent::Activated {
            id: id(number),
            token: Some("fake-token".into()),
            action,
        });
    }

    pub fn dismiss(&self, number: u32) {
        self.log().open.remove(&number);
        let _ = self.events.send(NoticeEvent::Closed(id(number)));
    }

    pub fn lose_service(&self) {
        self.log().open.clear();
        let _ = self.events.send(NoticeEvent::ServiceLost(SERVICE.into()));
    }
}

impl Fake {
    fn log(&self) -> std::sync::MutexGuard<'_, Log> {
        self.log.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn check(&self) -> Result<()> {
        if self.log().failing {
            Err(Error("the fake service does not answer".into()))
        } else {
            Ok(())
        }
    }
}

impl Notifier for Fake {
    fn kind(&self) -> &'static str {
        "fake"
    }

    async fn capabilities(&mut self) -> Result<Capabilities> {
        self.check()?;
        Ok(Capabilities {
            actions: true,
            body_markup: false,
            persistence: false,
        })
    }

    async fn show(&mut self, replaces: Option<&NoticeId>, notice: &Notice<'_>) -> Result<NoticeId> {
        self.check()?;
        let mut log = self.log.lock().unwrap_or_else(PoisonError::into_inner);
        let replaced = replaces
            .filter(|id| id.service() == SERVICE && log.open.contains(&id.number()))
            .map(NoticeId::number);
        let number = replaced.unwrap_or_else(|| {
            self.next += 1;
            self.next - 1
        });
        log.open.insert(number);
        log.shown.push(Shown {
            number,
            replaced,
            summary: notice.summary.into(),
            body: notice.body.into(),
            category: notice.category,
            buttons: notice.buttons.iter().map(|(a, _)| a.to_string()).collect(),
        });
        Ok(id(number))
    }

    async fn close(&mut self, id: &NoticeId) -> Result<()> {
        self.check()?;
        let mut log = self.log();
        if log.open.remove(&id.number()) {
            log.closed.push(id.number());
        }
        Ok(())
    }

    async fn close_all(&mut self) {
        let mut log = self.log();
        let open = std::mem::take(&mut log.open);
        log.closed.extend(open);
    }

    async fn next_event(&mut self) -> Option<NoticeEvent> {
        self.events.recv().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notifications::Category;

    fn notice(summary: &str) -> Notice<'_> {
        Notice {
            summary,
            body: "",
            category: Category::MailArrived,
            buttons: &[],
        }
    }

    #[tokio::test]
    async fn updates_in_place_while_open_and_reports_clicks() {
        let (mut fake, driver) = fake();
        let first = fake.show(None, &notice("one")).await.unwrap();
        let again = fake.show(Some(&first), &notice("two")).await.unwrap();
        assert_eq!(first, again);
        driver.dismiss(first.number());
        assert_eq!(
            fake.next_event().await,
            Some(NoticeEvent::Closed(first.clone()))
        );
        // A dismissed notification cannot be updated: the next show is a new one.
        let new = fake.show(Some(&first), &notice("three")).await.unwrap();
        assert_ne!(new, first);
        driver.click(new.number());
        assert!(matches!(
            fake.next_event().await,
            Some(NoticeEvent::Activated { id, .. }) if id == new
        ));
        driver.log().failing = true;
        assert!(fake.show(None, &notice("four")).await.is_err());
        let replaced: Vec<_> = driver.log().shown.iter().map(|s| s.replaced).collect();
        assert_eq!(replaced, [None, Some(1), None]);
    }
}
