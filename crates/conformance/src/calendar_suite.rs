//! The calendar conformance suite v1 (docs/adr/0016 D5): the engine's saving rules
//! on a backend's real [`CalendarSource`] over its fake server. A backend runs it with
//! `calendar_suite!(|| async { Fixture::start().await })`; each case runs the engine on a new
//! profile with real time (no paused clock, so a fake HTTP server works), and restarts it to
//! cut a sync. Every case checks what the store keeps: the rows and the published cursor.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use hyperbox_core::contract::Error;
use hyperbox_core::contract::calendar::{
    CalendarCursor, CalendarEvent, CalendarInfo, CalendarSource, CalendarUpdate, Change, Coverage,
    EventAction, EventEdit, LocalChange, NewEvent, NextAction, Role, Scope, When,
};
use hyperbox_core::contract::model::{Account, AccountId};
use hyperbox_core::contract::store::Store;
use hyperbox_store::SqliteStore;
use hyperbox_sync::{
    AccountState, DEFAULT_POLL, DEFAULT_UNDO_WINDOW, Engine, Event, calendar_window,
};
use tempfile::TempDir;
use tokio::sync::{Notify, broadcast};

use crate::mail::{Fake, gmail_folders};
use crate::store::file_store;

const DAY_MS: i64 = 86_400_000;
/// The client id of the event a case makes in Hyperbox: a UUID, as the app makes them.
const MADE: &str = "6f1c2b9a-5d1e-4c3b-9a7f-2e8d4c1b0a9e";
/// The longest a case waits for the engine.
const PATIENCE: Duration = Duration::from_secs(60);

#[macro_export]
macro_rules! calendar_suite {
    ($fixture:expr) => {
        #[tokio::test]
        async fn cold_window_fill() {
            $crate::calendar_suite::cold_window_fill(&($fixture)().await).await;
        }
        #[tokio::test]
        async fn delta_page_cut_mid_way_resumes_from_saved_cursor() {
            $crate::calendar_suite::delta_page_cut_mid_way_resumes_from_saved_cursor(
                &($fixture)().await,
            )
            .await;
        }
        #[tokio::test]
        async fn snapshot_cut_between_pages_still_removes_the_deleted_event() {
            $crate::calendar_suite::snapshot_cut_between_pages_still_removes_the_deleted_event(
                &($fixture)().await,
            )
            .await;
        }
        #[tokio::test]
        async fn window_moved_fetches_the_new_months() {
            $crate::calendar_suite::window_moved_fetches_the_new_months(&($fixture)().await).await;
        }
        #[tokio::test]
        async fn window_snapshot_keeps_a_created_row() {
            $crate::calendar_suite::window_snapshot_keeps_a_created_row(&($fixture)().await).await;
        }
        #[tokio::test]
        async fn removed_of_unknown_key_is_a_no_op() {
            $crate::calendar_suite::removed_of_unknown_key_is_a_no_op(&($fixture)().await).await;
        }
        #[tokio::test]
        async fn replayed_cursor_is_idempotent() {
            $crate::calendar_suite::replayed_cursor_is_idempotent(&($fixture)().await).await;
        }
        #[tokio::test]
        async fn page_fault_mid_set_resumes_at_the_saved_page() {
            $crate::calendar_suite::page_fault_mid_set_resumes_at_the_saved_page(
                &($fixture)().await,
            )
            .await;
        }
        #[tokio::test]
        async fn cursor_expired_does_one_snapshot_and_keeps_pending_rows() {
            $crate::calendar_suite::cursor_expired_does_one_snapshot_and_keeps_pending_rows(
                &($fixture)().await,
            )
            .await;
        }
    };
}

/// One read of a calendar's changes, as the fake saw it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Read {
    /// The first page of a snapshot.
    Snapshot,
    /// The first page of a delta from a cursor.
    Delta,
    /// A later page of a page set.
    Next,
}

/// A backend's fake server, as the suite uses it. The account has the calendar
/// [`CalendarFixture::calendar`] and may have others.
pub trait CalendarFixture {
    /// The Account the source belongs to.
    fn account(&self) -> Account;
    /// A new source on the fake, as the app builds one; each engine start gets its own. The fake
    /// answers its writes with a retry (`Offline`, `Server`), so a write never changes an event.
    /// A backend may read the event before it writes, so a queued change can still meet a newer
    /// server copy (a conflict): a case that must keep a change holds it (see `Run::hold`).
    fn source(&self) -> Arc<dyn CalendarSource>;
    /// The remote id of the calendar the cases use.
    fn calendar(&self) -> String;
    /// True for a backend that reads the engine's window only (`Coverage::Window`: Google,
    /// Graph); false for one that reads the whole calendar (`Coverage::Collection`).
    fn windowed(&self) -> bool;
    /// Saves the timed event `uid` (new, or a change) from `start_ms` for an hour.
    fn put(&self, uid: &str, title: &str, start_ms: i64);
    fn delete(&self, uid: &str);
    /// The fake gives at most `n` events a page from now on.
    fn page_size(&self, n: usize);
    /// After `reads` more reads of [`CalendarFixture::calendar`], its next `times` reads get a
    /// temporary server error (a 5xx without `Retry-After`).
    fn fail_after(&self, reads: usize, times: usize);
    /// After `reads` more reads of [`CalendarFixture::calendar`], its next read gets no answer
    /// until the client goes away; the notify fires when it comes. A read is the first request
    /// of a page.
    fn cut_after(&self, reads: usize) -> Arc<Notify>;
    /// Every cursor the fake gave so far is refused as expired.
    fn expire_cursors(&self);
    /// Every read of [`CalendarFixture::calendar`], in order.
    fn reads(&self) -> Vec<Read>;
}

/// The first window fill reads every event of the window in pages, and (for a windowed
/// backend) nothing outside it; the next refresh continues from the cursor it published.
pub async fn cold_window_fill(f: &impl CalendarFixture) {
    let now = now_ms();
    let window = calendar_window(now).unwrap();
    f.page_size(2);
    f.put("a", "A", now + DAY_MS);
    f.put("b", "B", now - 30 * DAY_MS);
    f.put("c", "C", now + 300 * DAY_MS);
    f.put("before", "Before", window.start_ms - 10 * DAY_MS);
    f.put("after", "After", window.end_ms + 10 * DAY_MS);
    let mut run = Run::start(f).await;
    run.refreshed().await;
    let mut expected = titles(&[("a", "A"), ("b", "B"), ("c", "C")]);
    if !f.windowed() {
        expected.extend(titles(&[("before", "Before"), ("after", "After")]));
    }
    assert_eq!(run.titles(), expected);
    assert!(run.cursor().is_some(), "the fill publishes a cursor");
    assert_eq!(f.reads().first(), Some(&Read::Snapshot));
    assert!(f.reads().contains(&Read::Next), "{:?}", f.reads());

    let reads = f.reads().len();
    run.refresh().await;
    // Nothing changed: one delta read, and no snapshot after it.
    assert_eq!(&f.reads()[reads..], [Read::Delta]);
    assert_eq!(run.titles(), expected);
    assert!(run.cursor().is_some());
    run.stop().await;
}

/// A delta of two pages is cut after page 1. The restart asks for page 2 from the saved
/// position, not the delta again, and every change of both pages lands.
pub async fn delta_page_cut_mid_way_resumes_from_saved_cursor(f: &impl CalendarFixture) {
    let now = now_ms();
    f.page_size(2);
    for uid in ["a", "b", "c", "d"] {
        f.put(uid, &uid.to_uppercase(), now + DAY_MS);
    }
    let mut run = Run::start(f).await;
    run.refreshed().await;
    let before = run.cursor();
    f.put("a", "A2", now + 2 * DAY_MS);
    f.delete("b");
    f.put("d", "D2", now + 3 * DAY_MS);
    f.put("e", "E", now + 4 * DAY_MS);
    let cut = f.cut_after(1);
    run.engine().sync_calendar(run.account);
    arrives(cut.notified()).await;
    run.stop().await;

    let reads = f.reads().len();
    run.open().await;
    run.refreshed().await;
    assert_eq!(f.reads()[reads], Read::Next, "{:?}", &f.reads()[reads..]);
    assert_eq!(
        run.titles(),
        titles(&[("a", "A2"), ("c", "C"), ("d", "D2"), ("e", "E")])
    );
    assert!(run.cursor().is_some() && run.cursor() != before);
    run.stop().await;
}

/// The cursor expires and an event is deleted; the snapshot that follows is cut after its
/// first page. Until it ends, the old rows and the old cursor stay. The restart ends the
/// snapshot: the deleted event is gone and every other event stays.
pub async fn snapshot_cut_between_pages_still_removes_the_deleted_event(f: &impl CalendarFixture) {
    let now = now_ms();
    f.page_size(2);
    for uid in ["a", "b", "c", "d", "e"] {
        f.put(uid, &uid.to_uppercase(), now + DAY_MS);
    }
    let mut run = Run::start(f).await;
    run.refreshed().await;
    let before = run.cursor();
    f.delete("c");
    f.expire_cursors();
    let reads = f.reads().len();
    let cut = f.cut_after(2);
    run.engine().sync_calendar(run.account);
    arrives(cut.notified()).await;
    run.stop().await;
    assert_eq!(
        &f.reads()[reads..],
        [Read::Delta, Read::Snapshot, Read::Next]
    );
    // Nothing of the cut snapshot is published: no sweep, no cursor.
    assert!(run.titles().contains_key("c"));
    assert_eq!(run.cursor(), before);

    run.open().await;
    run.refreshed().await;
    assert_eq!(
        run.titles(),
        titles(&[("a", "A"), ("b", "B"), ("d", "D"), ("e", "E")])
    );
    assert!(run.cursor().is_some() && run.cursor() != before);
    run.stop().await;
}

/// The window follows the clock: an event beyond the window comes in when the year rolls.
pub async fn window_moved_fetches_the_new_months(f: &impl CalendarFixture) {
    let now = now_ms();
    let window = calendar_window(now).unwrap();
    f.put("soon", "Soon", now + DAY_MS);
    f.put("later", "Later", window.end_ms + 200 * DAY_MS);
    let mut run = Run::start(f).await;
    run.refreshed().await;
    if f.windowed() {
        assert_eq!(run.titles(), titles(&[("soon", "Soon")]));
    }

    run.engine()
        .advance_clock(Duration::from_millis(366 * DAY_MS as u64));
    run.refresh().await;
    assert_eq!(
        run.titles(),
        titles(&[("later", "Later"), ("soon", "Soon")])
    );
    run.stop().await;
}

/// An event made in Hyperbox and not sent yet stays through a snapshot without it: a window
/// snapshot of a new month, and for every backend the snapshot after an expired cursor.
pub async fn window_snapshot_keeps_a_created_row(f: &impl CalendarFixture) {
    let now = now_ms();
    f.put("a", "A", now + DAY_MS);
    let mut run = Run::start(f).await;
    run.refreshed().await;
    run.create(MADE, "Made here", now + 2 * DAY_MS);
    run.engine()
        .advance_clock(Duration::from_millis(62 * DAY_MS as u64));
    f.expire_cursors();
    let reads = f.reads().len();
    run.refresh().await;
    assert!(f.reads()[reads..].contains(&Read::Snapshot));
    assert_eq!(run.titles(), titles(&[("a", "A"), (MADE, "Made here")]));
    assert!(run.queued());
    run.stop().await;
}

/// A delta removes an event this store never saw (made and deleted between two refreshes):
/// nothing changes and the refresh ends well.
pub async fn removed_of_unknown_key_is_a_no_op(f: &impl CalendarFixture) {
    let now = now_ms();
    f.put("a", "A", now + DAY_MS);
    let mut run = Run::start(f).await;
    run.refreshed().await;
    let before = run.cursor();
    f.put("ghost", "Ghost", now + 2 * DAY_MS);
    f.delete("ghost");
    run.refresh().await;
    assert_eq!(run.titles(), titles(&[("a", "A")]));
    assert!(run.cursor().is_some() && run.cursor() != before);
    run.stop().await;
}

/// The same changes read twice (the cursor of an earlier refresh comes back, as after a crash
/// before the cursor was kept) leave the same rows: no copy, no lost row, no error.
pub async fn replayed_cursor_is_idempotent(f: &impl CalendarFixture) {
    let now = now_ms();
    for uid in ["a", "b", "c"] {
        f.put(uid, &uid.to_uppercase(), now + DAY_MS);
    }
    let mut run = Run::start(f).await;
    run.refreshed().await;
    let old = run.cursor().unwrap();
    f.put("a", "A2", now + 2 * DAY_MS);
    f.delete("b");
    f.put("d", "D", now + 3 * DAY_MS);
    run.refresh().await;
    let expected = titles(&[("a", "A2"), ("c", "C"), ("d", "D")]);
    assert_eq!(run.titles(), expected);

    run.publish_cursor(&old);
    let reads = f.reads().len();
    run.refresh().await;
    assert_eq!(f.reads()[reads], Read::Delta);
    assert_eq!(run.titles(), expected);
    assert_eq!(run.rows().len(), expected.len());
    assert!(run.cursor().is_some_and(|c| c != old));
    run.stop().await;
}

/// The cursor expires while changes wait to be sent. The engine reads one snapshot: it brings
/// the server's changes and removes the deleted event, and the rows with waiting changes keep
/// them.
pub async fn cursor_expired_does_one_snapshot_and_keeps_pending_rows(f: &impl CalendarFixture) {
    let now = now_ms();
    for uid in ["a", "b", "c"] {
        f.put(uid, &uid.to_uppercase(), now + DAY_MS);
    }
    let mut run = Run::start(f).await;
    run.refreshed().await;
    let before = run.cursor();
    // Queued while the app is closed, and held: the drain cannot send them before the read
    // (an edit sent after the server change would end as a conflict, by design).
    run.stop().await;
    run.edit("a", "A (mine)");
    run.create(MADE, "Made here", now + 2 * DAY_MS);
    run.hold();
    f.put("a", "A (theirs)", now + DAY_MS);
    f.put("b", "B2", now + DAY_MS);
    f.delete("c");
    f.expire_cursors();
    let reads = f.reads().len();
    run.open().await;
    run.refreshed().await;
    let read: Vec<Read> = f.reads()[reads..]
        .iter()
        .copied()
        .filter(|r| *r != Read::Next)
        .collect();
    assert_eq!(read, [Read::Delta, Read::Snapshot]);
    assert_eq!(
        run.titles(),
        titles(&[("a", "A (mine)"), ("b", "B2"), (MADE, "Made here")])
    );
    assert!(run.queued());
    assert!(run.cursor().is_some() && run.cursor() != before);
    run.stop().await;
}

/// A 5xx in the middle of a delta of three pages, two times: each refresh stops with the fault
/// and publishes nothing, and the next one resumes at the saved page. Page 1 is never read
/// again, and no event is lost.
pub async fn page_fault_mid_set_resumes_at_the_saved_page(f: &impl CalendarFixture) {
    let now = now_ms();
    f.page_size(3);
    f.put("old", "Old", now + DAY_MS);
    let mut run = Run::start(f).await;
    run.refreshed().await;
    let before = run.cursor();
    for uid in ["a", "b", "c", "d", "e", "f", "g"] {
        f.put(uid, &uid.to_uppercase(), now + DAY_MS);
    }
    f.delete("old");
    f.fail_after(1, 2);
    let reads = f.reads().len();
    for _ in 0..2 {
        let state = run.refresh_to_end().await;
        assert!(
            matches!(state, AccountState::Offline(Error::Server { .. })),
            "{state:?}"
        );
        assert_eq!(run.titles(), titles(&[("old", "Old")]));
        assert_eq!(run.cursor(), before);
    }
    run.refresh().await;
    assert_eq!(
        &f.reads()[reads..],
        [Read::Delta, Read::Next, Read::Next, Read::Next, Read::Next]
    );
    assert_eq!(
        run.titles(),
        titles(&[
            ("a", "A"),
            ("b", "B"),
            ("c", "C"),
            ("d", "D"),
            ("e", "E"),
            ("f", "F"),
            ("g", "G")
        ])
    );
    assert!(run.cursor().is_some() && run.cursor() != before);
    run.stop().await;
}

/// An engine on one profile that runs the account with the fixture's source. Backend tests
/// beyond the suite use it too.
pub struct Run<'f, F: CalendarFixture> {
    f: &'f F,
    dir: TempDir,
    pub account: AccountId,
    engine: Option<Engine>,
    events: Option<broadcast::Receiver<Event>>,
    /// The account's mail source, the same across [`Run::open`]: it keeps what it sent.
    mail: Arc<Fake>,
}

impl<'f, F: CalendarFixture> Run<'f, F> {
    /// A new profile with one account; the engine starts it at once.
    pub async fn start(f: &'f F) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let engine = open(&dir).await;
        let account = engine.add_account(f.account()).await.unwrap();
        engine.shutdown().await;
        let mut run = Self {
            f,
            dir,
            account,
            engine: None,
            events: None,
            mail: Fake::new(gmail_folders()),
        };
        run.open().await;
        run
    }

    /// Opens the engine again on the profile and starts the account.
    pub async fn open(&mut self) {
        let engine = open(&self.dir).await;
        self.events = Some(engine.events());
        engine
            .start(
                self.account,
                crate::engine::with_calendar(self.mail.clone(), Some(self.f.source())),
                DEFAULT_POLL,
            )
            .unwrap();
        self.engine = Some(engine);
    }

    /// Stops the engine: the network call in flight is dropped, as when the app is killed.
    pub async fn stop(&mut self) {
        if let Some(engine) = self.engine.take() {
            engine.shutdown().await;
        }
        self.events = None;
    }

    /// The mails the account sent, as built.
    pub fn sent_mail(&self) -> Vec<Vec<u8>> {
        (self.mail.script().sent.iter())
            .map(|(raw, _)| raw.clone())
            .collect()
    }

    /// A mail `raw` arrives in the account's inbox as `remote_id`, and the mail loop syncs it
    /// at once (the calendar is not read for it).
    pub fn deliver(&self, remote_id: &str, raw: Vec<u8>) {
        self.deliver_all(vec![(remote_id.to_owned(), raw)]);
    }

    /// The mails `mails` (remote id, raw) arrive in one sync page, in order.
    pub fn deliver_all(&self, mails: Vec<(String, Vec<u8>)>) {
        let Some(cursor) = mails.last().map(|(id, _)| id.clone()) else {
            return;
        };
        let changes = (mails.into_iter())
            .map(|(remote_id, raw)| {
                hyperbox_core::contract::source::Change::New(
                    hyperbox_core::contract::source::RemoteMessage {
                        remote_id,
                        provider_thread: None,
                        folders: vec!["INBOX".into()],
                        flags: Default::default(),
                        received: None,
                        raw,
                    },
                )
            })
            .collect();
        self.mail_page(changes, &cursor);
    }

    /// The mail `raw` arrives as its headers, as from a JMAP server: the engine downloads it.
    pub fn deliver_headers(&self, remote_id: &str, raw: Vec<u8>) {
        let end = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
        let summary = hyperbox_core::contract::source::RemoteSummary {
            arrived: true,
            remote_id: remote_id.to_owned(),
            provider_thread: None,
            folders: vec!["INBOX".into()],
            flags: Default::default(),
            received: None,
            headers: raw[..end].to_vec(),
            snippet: String::new(),
            size: raw.len() as u64,
        };
        self.mail.script().bodies.insert(remote_id.to_owned(), raw);
        let change = hyperbox_core::contract::source::Change::Summary(summary);
        self.mail_page(vec![change], remote_id);
    }

    fn mail_page(&self, changes: Vec<hyperbox_core::contract::source::Change>, cursor: &str) {
        self.mail.page(changes, cursor, false);
        self.engine()
            .retry_service(self.account, hyperbox_sync::Service::Mail);
    }

    /// The engine's events since it started.
    pub fn events(&mut self) -> &mut broadcast::Receiver<Event> {
        self.events.as_mut().expect("the engine runs")
    }

    pub fn engine(&self) -> &Engine {
        self.engine.as_ref().expect("the engine runs")
    }

    /// Waits until the window refresh in progress (or the next one) ends well.
    pub async fn refreshed(&mut self) {
        assert_eq!(self.refresh_state().await, AccountState::Idle);
    }

    /// Waits until the window refresh in progress (or the next one) ends, and gives its end.
    pub async fn refresh_state(&mut self) -> AccountState {
        let events = self.events.as_mut().expect("the engine runs");
        tokio::time::timeout(PATIENCE, async {
            loop {
                match events.recv().await.unwrap() {
                    Event::CalendarState {
                        state: AccountState::Syncing,
                        ..
                    } => {}
                    Event::CalendarState { state, .. } => return state,
                    _ => {}
                }
            }
        })
        .await
        .expect("the window refresh did not end")
    }

    /// A refresh that the person asks for, to its end.
    pub async fn refresh(&mut self) {
        assert_eq!(self.refresh_to_end().await, AccountState::Idle);
    }

    /// A refresh that the person asks for, and how it ends.
    pub async fn refresh_to_end(&mut self) -> AccountState {
        self.engine().sync_calendar(self.account);
        self.refresh_state().await
    }

    pub fn store(&self) -> SqliteStore {
        SqliteStore::open(self.store_path()).unwrap()
    }

    /// The engine's store file.
    pub fn store_path(&self) -> PathBuf {
        self.dir.path().join("mail.sqlite3")
    }

    pub fn rows(&self) -> Vec<CalendarEvent> {
        self.store()
            .calendar_events(i64::MIN / 2, i64::MAX / 2, "0000-01-01", "9999-12-31")
            .unwrap()
            .into_iter()
            .map(|(_, e)| e)
            .collect()
    }

    /// Every row of the account, by uid.
    pub fn titles(&self) -> BTreeMap<String, String> {
        self.rows().into_iter().map(|e| (e.uid, e.title)).collect()
    }

    /// The local calendar of [`CalendarFixture::calendar`].
    fn calendar(&self) -> i64 {
        let remote = self.f.calendar();
        self.store()
            .calendars()
            .unwrap()
            .into_iter()
            .find(|c| c.account == self.account && c.remote_id == remote)
            .expect("the calendar is synced")
            .id
    }

    /// The published cursor of [`CalendarFixture::calendar`].
    pub fn cursor(&self) -> Option<CalendarCursor> {
        self.cursors().remove(&self.f.calendar())
    }

    /// The published cursor of each calendar, by remote id.
    pub fn cursors(&self) -> HashMap<String, CalendarCursor> {
        self.store().calendar_cursors(self.account).unwrap()
    }

    /// Publishes `cursor` for [`CalendarFixture::calendar`] and changes no row, as a sync that
    /// saved its rows and lost its new cursor would leave the store.
    pub fn publish_cursor(&self, cursor: &CalendarCursor) {
        let mut store = self.store();
        let window = calendar_window(now_ms()).unwrap();
        let sync = store.begin_calendar_sync(self.account, window).unwrap();
        let updates: Vec<CalendarUpdate> = store
            .calendars()
            .unwrap()
            .into_iter()
            .filter(|c| c.account == self.account)
            .map(|c| {
                let published = if c.remote_id == self.f.calendar() {
                    cursor.clone()
                } else {
                    sync.cursor(&c.remote_id).unwrap().clone()
                };
                let info = CalendarInfo {
                    remote_id: c.remote_id,
                    name: c.name,
                    primary: c.primary,
                    writable: c.writable,
                    color: c.color,
                    timezone: None,
                };
                CalendarUpdate {
                    coverage: Some(Coverage::Delta),
                    cursor: Some(published),
                    ..CalendarUpdate::new(info, c.shade)
                }
            })
            .collect();
        assert!(store.apply_calendar_refresh(&sync, &updates, &[]).unwrap());
    }

    /// Queues the create of `uid` as the app does; the fake never takes it. `uid` is a UUID as
    /// the app makes it: a provider refuses another id, and the engine rolls the row back.
    pub fn create(&self, uid: &str, title: &str, start_ms: i64) {
        let calendar = self.calendar();
        let when = When::Timed {
            start: start_ms,
            end: start_ms + 3_600_000,
            timezone: "UTC".into(),
        };
        let row = CalendarEvent {
            calendar,
            uid: uid.into(),
            title: title.into(),
            when,
            details: hyperbox_core::contract::calendar::Details {
                role: Role::Organizer,
                ..Default::default()
            },
        };
        let change = Change::Create(NewEvent {
            id: uid.into(),
            title: title.into(),
            when: When::Timed {
                start: start_ms,
                end: start_ms + 3_600_000,
                timezone: "UTC".into(),
            },
            guests: vec![],
            add_meet: false,
            repeat: None,
        });
        self.queue(calendar, &request_id(uid), String::new(), change, row);
    }

    /// Queues a new title for the stored event `uid` as the app does; the fake never takes it.
    pub fn edit(&self, uid: &str, title: &str) {
        self.edit_as(uid, title, &request_id(uid));
    }

    /// [`Run::edit`] with its own `request` (a UUID): one event can have several edits queued.
    pub fn edit_as(&self, uid: &str, title: &str, request: &str) {
        self.edit_with_guests(uid, title, request, &[]);
    }

    /// [`Run::edit_as`] that sends `guests`, the visible guest list, as the editor does.
    pub fn edit_with_guests(&self, uid: &str, title: &str, request: &str, guests: &[&str]) {
        let calendar = self.calendar();
        let mut row = self
            .rows()
            .into_iter()
            .find(|e| e.uid == uid)
            .expect("the event is stored");
        row.title = title.into();
        let change = Change::Edit(EventEdit {
            title: Some(title.into()),
            when: None,
            guests: guests.iter().map(|g| (*g).to_owned()).collect(),
            removed_guests: vec![],
            add_meet: false,
        });
        let etag = row.details.etag.clone();
        self.queue(calendar, request, etag, change, row);
    }

    fn queue(
        &self,
        calendar: i64,
        request: &str,
        etag: String,
        change: Change,
        row: CalendarEvent,
    ) {
        let uid = row.uid.clone();
        let action = EventAction {
            request: request.into(),
            calendar: self.f.calendar(),
            uid,
            etag,
            series: None,
            scope: Scope::This,
            change,
        };
        self.store()
            .queue_calendar_action(calendar, &action, LocalChange::Save(&[row]))
            .unwrap();
    }

    /// Queues a delete of the stored event `uid` with `scope` as the app does (an occurrence
    /// names its series, and `Following` its original start).
    pub fn delete_as(&self, uid: &str, scope: Scope, request: &str) {
        let calendar = self.calendar();
        let row = (self.rows().into_iter())
            .find(|e| e.uid == uid)
            .expect("the event is stored");
        let series = Some(row.details.series_id.clone()).filter(|s| !s.is_empty());
        let following = match scope {
            Scope::Following => Some(row.details.original_start_ms.expect("an occurrence")),
            _ => None,
        };
        let action = EventAction {
            request: request.into(),
            calendar: self.f.calendar(),
            uid: uid.into(),
            etag: row.details.etag.clone(),
            series: series.clone(),
            scope,
            change: Change::Delete,
        };
        let local = LocalChange::Series {
            uid,
            series: series.as_deref().filter(|_| scope != Scope::This),
            following,
            answer: None,
        };
        (self.store())
            .queue_calendar_action(calendar, &action, local)
            .unwrap();
    }

    /// Holds every queued change for a day: the drain does not send it during the case.
    pub fn hold(&self) {
        let mut store = self.store();
        let later = now_ms() + DAY_MS;
        while let NextAction::Due(queued) =
            store.next_calendar_action(self.account, now_ms()).unwrap()
        {
            store.retry_calendar_action(queued.id, later).unwrap();
        }
    }

    /// Whether changes wait to be sent.
    pub fn queued(&self) -> bool {
        !matches!(
            self.store()
                .next_calendar_action(self.account, i64::MAX)
                .unwrap(),
            NextAction::Idle
        )
    }
}

async fn open(dir: &TempDir) -> Engine {
    Engine::open(
        file_store(dir),
        dir.path().join("queue.db"),
        DEFAULT_UNDO_WINDOW,
    )
    .await
    .unwrap()
}

async fn arrives(wait: impl Future<Output = ()>) {
    tokio::time::timeout(PATIENCE, wait)
        .await
        .expect("the cut read did not come");
}

/// A request id as the app makes it (a UUID), one for each `uid`.
fn request_id(uid: &str) -> String {
    let hash = uid.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("00000000-0000-4000-8000-{:012x}", hash & 0xffff_ffff_ffff)
}

fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

fn titles(rows: &[(&str, &str)]) -> BTreeMap<String, String> {
    rows.iter()
        .map(|(uid, title)| (uid.to_string(), title.to_string()))
        .collect()
}
