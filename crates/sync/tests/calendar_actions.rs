//! The engine sends queued calendar changes after each window refresh (contract v12b), with the
//! mail error table, and a change survives snapshots, lost responses and restarts.
use hyperbox_conformance::{
    engine::{gmail_account, run_for, with_calendar},
    mail::{Fake, gmail_folders},
    store::file_store,
};
use hyperbox_core::contract::{BoxFuture, Error, Result, calendar::*, model::AccountId};
use hyperbox_store::SqliteStore;
use hyperbox_sync::{
    AccountState, CalendarOutcome, DEFAULT_POLL, DEFAULT_UNDO_WINDOW, Engine, Event,
};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tempfile::TempDir;
use tokio::sync::{Notify, broadcast};

/// What the fake does with the next write.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Writes {
    Up,
    /// The network is down: nothing reaches the server.
    Down,
    /// The server saves the change, and the answer is lost on the way back.
    LoseAnswer,
    /// A send never ends; when it is dropped, it takes a moment to stop.
    Stuck,
}

/// One server, shared by the sources of every engine start in a test.
struct Server {
    events: Mutex<BTreeMap<String, RemoteEvent>>,
    writes: Mutex<Writes>,
    /// Errors for the next writes of a request, before `writes` decides.
    refusals: Mutex<HashMap<String, VecDeque<Error>>>,
    /// Window reads (one page each).
    reads: Mutex<usize>,
    /// Every write request that reached `put`, in order.
    sent: Mutex<Vec<String>>,
    /// Events the server made: a replayed create must not make a second one.
    created: Mutex<usize>,
    /// The request of each event's last edit.
    edits: Mutex<HashMap<String, String>>,
    applied: Notify,
    /// A stuck send has not stopped yet.
    sending: AtomicBool,
    /// A window read came while a stuck send had not stopped.
    overlapped: AtomicBool,
    /// The source cannot write yet (as CalDAV and Graph were before Hyperbox wrote to them).
    read_only: AtomicBool,
    /// Items have no `instance`, as CalDAV reads them.
    caldav: AtomicBool,
    /// Each window read fails.
    unread: AtomicBool,
}

impl Server {
    fn new(writes: Writes) -> Arc<Self> {
        Arc::new(Self {
            events: Mutex::default(),
            writes: Mutex::new(writes),
            refusals: Mutex::default(),
            reads: Mutex::new(0),
            sent: Mutex::default(),
            created: Mutex::new(0),
            edits: Mutex::default(),
            applied: Notify::new(),
            sending: AtomicBool::new(false),
            overlapped: AtomicBool::new(false),
            read_only: AtomicBool::new(false),
            caldav: AtomicBool::new(false),
            unread: AtomicBool::new(false),
        })
    }

    fn refuse(&self, request: &str, error: Error) {
        self.refusals
            .lock()
            .unwrap()
            .entry(request.into())
            .or_default()
            .push_back(error);
    }

    fn sent(&self, request: &str) -> usize {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .filter(|r| *r == request)
            .count()
    }

    /// A whole-object write (contract v16): a create when there is no `previous`, else an
    /// edit of the title at `previous.revision`. A replay of the same request is recognised,
    /// as Google does with its edit id.
    fn put(
        &self,
        object: &CalendarObject,
        previous: Option<&CalendarObject>,
        request: &str,
    ) -> Result<WriteResult> {
        self.sent.lock().unwrap().push(request.to_owned());
        let refusal = self
            .refusals
            .lock()
            .unwrap()
            .get_mut(request)
            .and_then(VecDeque::pop_front);
        if let Some(error) = refusal {
            return Err(error);
        }
        let mode = *self.writes.lock().unwrap();
        if mode == Writes::Down {
            return Err(Error::Offline("down".into()));
        }
        let master = object.master.as_ref().expect("a single event");
        let mut events = self.events.lock().unwrap();
        let mut edits = self.edits.lock().unwrap();
        let written = match previous {
            None => {
                let meet = master.event.details.conference.is_some();
                if !events.contains_key(&object.uid) {
                    *self.created.lock().unwrap() += 1;
                    events.insert(
                        object.uid.clone(),
                        RemoteEvent {
                            uid: object.uid.clone(),
                            recurrence_id: None,
                            title: master.event.title.clone(),
                            when: master.event.when.clone(),
                            details: Details {
                                etag: "v1".into(),
                                role: Role::Organizer,
                                // The room is ready by the next read.
                                conference: meet.then(|| ConferenceState {
                                    kind: ConferenceKind::Meet,
                                    state: RoomState::Ready("https://meet.example.com/abc".into()),
                                }),
                                ..Default::default()
                            },
                        },
                    );
                }
                Written {
                    revision: Some(events[&object.uid].details.etag.clone()),
                    handle: object.uid.clone(),
                    conference: master.event.details.conference.clone(),
                    items: vec![(master.key.clone(), "v1".into())],
                    raw: None,
                }
            }
            Some(previous) => {
                let event = events
                    .get_mut(&object.uid)
                    .ok_or_else(|| Error::NotFound("gone".into()))?;
                let replay = edits.get(&object.uid).is_some_and(|r| r == request);
                if !replay && previous.revision.as_ref() != Some(&event.details.etag) {
                    return Ok(WriteResult::Conflict(Box::new(copy(event))));
                }
                event.title.clone_from(&master.event.title);
                event.details.etag = "v2".into();
                edits.insert(object.uid.clone(), request.to_owned());
                Written {
                    revision: Some("v2".into()),
                    handle: object.uid.clone(),
                    conference: None,
                    items: vec![(master.key.clone(), "v2".into())],
                    raw: None,
                }
            }
        };
        if mode == Writes::LoseAnswer {
            return Err(Error::Offline("the answer was lost".into()));
        }
        Ok(WriteResult::Applied(written))
    }
}

/// The server's copy of `event` as an object.
fn copy(event: &RemoteEvent) -> CalendarObject {
    CalendarObject {
        uid: event.uid.clone(),
        revision: Some(event.details.etag.clone()),
        handle: event.uid.clone(),
        raw: None,
        master: Some(CalendarItem {
            key: ItemKey {
                uid: event.uid.clone(),
                recurrence_id: None,
            },
            kind: ItemKind::Single,
            instance: Some(event.uid.clone()),
            event: hyperbox_core::contract::calendar::Event {
                title: event.title.clone(),
                when: event.when.clone(),
                details: event.details.clone(),
            },
        }),
        overrides: Vec::new(),
    }
}

/// A send in flight that takes 300 ms to stop when its loop is stopped.
struct StuckSend(Arc<Server>);

impl StuckSend {
    fn start(server: &Arc<Server>) -> Self {
        server.sending.store(true, Ordering::SeqCst);
        Self(server.clone())
    }
}

impl Drop for StuckSend {
    fn drop(&mut self) {
        std::thread::sleep(std::time::Duration::from_millis(300));
        self.0.sending.store(false, Ordering::SeqCst);
    }
}

/// The calendar source of one engine start.
struct Google(Arc<Server>);

impl CalendarSource for Google {
    fn capabilities(&self) -> CalendarCapabilities {
        CalendarCapabilities {
            scheduling: Scheduling::Provider,
            conferences: vec![ConferenceKind::Meet],
            poll: std::time::Duration::from_secs(120),
            writes: !self.0.read_only.load(Ordering::SeqCst),
        }
    }

    fn calendars(&self) -> BoxFuture<'_, Result<Vec<CalendarInfo>>> {
        Box::pin(async {
            Ok(vec![CalendarInfo {
                remote_id: "home".into(),
                name: "Home".into(),
                primary: true,
                writable: true,
                ..Default::default()
            }])
        })
    }

    /// Always a whole snapshot of the window: every refresh may sweep.
    fn changes<'a>(
        &'a self,
        _: &'a str,
        _: &'a CalendarRange,
        _: Option<&'a CalendarCursor>,
    ) -> BoxFuture<'a, Result<CalendarPage>> {
        Box::pin(async move {
            *self.0.reads.lock().unwrap() += 1;
            if self.0.unread.load(Ordering::SeqCst) {
                return Err(Error::Storage("the test fails this read".into()));
            }
            if self.0.sending.load(Ordering::SeqCst) {
                self.0.overlapped.store(true, Ordering::SeqCst);
            }
            let items: Vec<_> = self
                .0
                .events
                .lock()
                .unwrap()
                .values()
                .map(|e| CalendarItem {
                    key: ItemKey {
                        uid: e.uid.clone(),
                        recurrence_id: None,
                    },
                    kind: ItemKind::Single,
                    instance: (!self.0.caldav.load(Ordering::SeqCst)).then(|| e.uid.clone()),
                    event: hyperbox_core::contract::calendar::Event {
                        title: e.title.clone(),
                        when: e.when.clone(),
                        details: e.details.clone(),
                    },
                })
                .collect();
            Ok(CalendarPage {
                objects: items
                    .iter()
                    .map(|i| ObjectInfo {
                        uid: i.key.uid.clone(),
                        revision: Some(i.event.details.etag.clone()),
                        handle: i.key.uid.clone(),
                        raw: None,
                    })
                    .collect(),
                items,
                removed: vec![],
                cursor: CalendarCursor("window".into()),
                more: false,
                coverage: Coverage::Window,
                skipped: 0,
            })
        })
    }

    fn put<'a>(
        &'a self,
        _: &'a str,
        object: &'a CalendarObject,
        previous: Option<&'a CalendarObject>,
        request: &'a str,
    ) -> BoxFuture<'a, Result<WriteResult>> {
        Box::pin(async move {
            if *self.0.writes.lock().unwrap() == Writes::Stuck {
                let _send = StuckSend::start(&self.0);
                self.0.applied.notify_one();
                return std::future::pending().await;
            }
            let result = self.0.put(object, previous, request);
            self.0.applied.notify_one();
            result
        })
    }

    /// Deletes the event at `revision`; `sent` notes it as `delete <uid>`.
    fn delete<'a>(
        &'a self,
        _: &'a str,
        uid: &'a str,
        revision: &'a str,
    ) -> BoxFuture<'a, Result<WriteResult>> {
        Box::pin(async move {
            self.0.sent.lock().unwrap().push(format!("delete {uid}"));
            let mut events = self.0.events.lock().unwrap();
            let event = events
                .get(uid)
                .ok_or_else(|| Error::NotFound("gone".into()))?;
            if event.details.etag != revision {
                return Ok(WriteResult::Conflict(Box::new(copy(event))));
            }
            events.remove(uid);
            Ok(WriteResult::Applied(Written {
                revision: None,
                handle: uid.into(),
                conference: None,
                items: Vec::new(),
                raw: None,
            }))
        })
    }
}

struct Profile {
    dir: TempDir,
    account: AccountId,
}

impl Profile {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let engine = Self::open(&dir).await;
        let account = engine.add_account(gmail_account()).await.unwrap();
        engine.shutdown().await;
        Self { dir, account }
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

    /// An engine that runs the account with `server`, and its events.
    async fn start(&self, server: &Arc<Server>) -> (Engine, broadcast::Receiver<Event>) {
        let (engine, events, _) = self.start_with(Some(source(server))).await;
        (engine, events)
    }

    /// An engine that runs the account with this calendar, its events and its mail server.
    async fn start_with(
        &self,
        calendar: Option<Arc<dyn CalendarSource>>,
    ) -> (Engine, broadcast::Receiver<Event>, Arc<Fake>) {
        let engine = Self::open(&self.dir).await;
        let events = engine.events();
        let mail = Fake::new(gmail_folders());
        engine
            .start(
                self.account,
                with_calendar(mail.clone(), calendar),
                DEFAULT_POLL,
            )
            .unwrap();
        (engine, events, mail)
    }

    /// The app's own connection to the same database file.
    fn app(&self) -> SqliteStore {
        SqliteStore::open(self.dir.path().join("mail.sqlite3")).unwrap()
    }

    fn rows(&self) -> Vec<CalendarEvent> {
        self.app()
            .calendar_events(i64::MIN / 2, i64::MAX / 2, "0000-01-01", "9999-12-31")
            .unwrap()
            .into_iter()
            .map(|(_, e)| e)
            .collect()
    }

    /// Queues a create of `uid` tomorrow on the "home" calendar, as the app does.
    fn create(&self, request: &str, uid: &str, title: &str) {
        self.create_with(request, uid, title, false);
    }

    /// [`Profile::create`], with a video room when `meet`.
    fn create_with(&self, request: &str, uid: &str, title: &str, meet: bool) {
        let mut app = self.app();
        let calendar = app.calendars().unwrap()[0].id;
        let start = jiff::Timestamp::now().as_millisecond() + 86_400_000;
        let row = CalendarEvent {
            calendar,
            uid: uid.into(),
            title: title.into(),
            when: When::Timed {
                start,
                end: start + 3_600_000,
                timezone: "UTC".into(),
            },
            details: Details {
                role: Role::Organizer,
                ..Default::default()
            },
        };
        let action = EventAction {
            request: request.into(),
            calendar: "home".into(),
            uid: uid.into(),
            etag: String::new(),
            series: None,
            scope: Scope::This,
            change: Change::Create(NewEvent {
                id: uid.into(),
                title: title.into(),
                when: When::Timed {
                    start,
                    end: start + 3_600_000,
                    timezone: "UTC".into(),
                },
                guests: vec![],
                add_meet: meet,
                repeat: None,
            }),
        };
        app.queue_calendar_action(calendar, &action, LocalChange::Save(&[row]))
            .unwrap();
    }

    fn queued(&self) -> bool {
        !matches!(
            self.app()
                .next_calendar_action(self.account, i64::MAX)
                .unwrap(),
            NextAction::Idle
        )
    }
}

fn source(server: &Arc<Server>) -> Arc<dyn CalendarSource> {
    Arc::new(Google(server.clone()))
}

/// An event a test waits for comes within an hour of engine time, or the test fails.
async fn within_an_hour<T>(wait: impl std::future::Future<Output = T>) -> T {
    tokio::time::timeout(std::time::Duration::from_secs(3600), wait)
        .await
        .expect("the engine did not report in time")
}

async fn refreshed(events: &mut broadcast::Receiver<Event>) {
    within_an_hour(async {
        loop {
            match events.recv().await.unwrap() {
                Event::CalendarState {
                    state: AccountState::Syncing,
                    ..
                } => {}
                Event::CalendarState { state, .. } => {
                    assert_eq!(state, AccountState::Idle);
                    return;
                }
                _ => {}
            }
        }
    })
    .await
}

async fn outcome(events: &mut broadcast::Receiver<Event>) -> CalendarOutcome {
    within_an_hour(async {
        loop {
            if let Event::CalendarAction { outcome, .. } = events.recv().await.unwrap() {
                return outcome;
            }
        }
    })
    .await
}

/// A refresh that fails while a change waits for its next try does not hold the change: it goes at
/// its own time, not after the next refresh.
#[tokio::test(start_paused = true)]
async fn a_failed_refresh_keeps_the_time_of_a_waiting_change() {
    let profile = Profile::new().await;
    let server = Server::new(Writes::Down);
    let (engine, mut events) = profile.start(&server).await;
    refreshed(&mut events).await;
    profile.create("create-1", "planning", "Planning");
    engine.send_calendar_actions(profile.account);
    while server.sent("create-1") == 0 {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    server.unread.store(true, Ordering::SeqCst);
    let reads = *server.reads.lock().unwrap();
    engine.network_available();
    while *server.reads.lock().unwrap() == reads {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(server.sent("create-1"), 1);
    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    assert!(
        server.sent("create-1") > 1,
        "the change waits for a refresh"
    );
    engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn pending_create_survives_window_snapshot_and_sends_once() {
    let profile = Profile::new().await;
    let server = Server::new(Writes::Down);
    let (engine, mut events) = profile.start(&server).await;
    refreshed(&mut events).await;
    profile.create("create-1", "planning", "Planning");
    engine.send_calendar_actions(profile.account);
    server.applied.notified().await;
    // Offline: a whole-window snapshot without the event keeps the queued create.
    engine.wake(profile.account);
    refreshed(&mut events).await;
    assert_eq!(profile.rows().len(), 1);
    // The next try reaches the server, and its answer is lost. Then the app quits.
    *server.writes.lock().unwrap() = Writes::LoseAnswer;
    server.applied.notified().await;
    engine.shutdown().await;
    drop(engine);
    assert_eq!(*server.created.lock().unwrap(), 1);
    assert!(profile.queued());

    // The restart reads a snapshot that has the event, then replays the same request.
    *server.writes.lock().unwrap() = Writes::Up;
    let (engine, mut events) = profile.start(&server).await;
    assert_eq!(
        outcome(&mut events).await,
        CalendarOutcome::Sent {
            request: "create-1".into(),
            meet_failed: false
        }
    );
    engine.shutdown().await;
    assert_eq!(*server.created.lock().unwrap(), 1);
    assert_eq!(server.events.lock().unwrap().len(), 1);
    let rows = profile.rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (rows[0].title.as_str(), rows[0].details.etag.as_str()),
        ("Planning", "v1")
    );
    assert!(!profile.queued());
}

/// A source that cannot write yet keeps every change: nothing is sent and nothing rolls back,
/// the app hears that the change waits, and it goes once when the source can write.
#[tokio::test(start_paused = true)]
async fn a_source_that_cannot_write_keeps_the_changes_queued() {
    let profile = Profile::new().await;
    let server = Server::new(Writes::Up);
    server.read_only.store(true, Ordering::SeqCst);
    let (engine, mut events) = profile.start(&server).await;
    refreshed(&mut events).await;
    profile.create("create-1", "planning", "Planning");
    engine.send_calendar_actions(profile.account);
    assert!(matches!(
        outcome(&mut events).await,
        CalendarOutcome::Waiting { request, .. } if request == "create-1"
    ));
    run_for(3600).await;
    engine.shutdown().await;
    drop(engine);
    assert!(server.sent.lock().unwrap().is_empty());
    assert!(profile.queued());
    let rows = profile.rows();
    assert_eq!(
        rows.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(),
        ["Planning"]
    );

    server.read_only.store(false, Ordering::SeqCst);
    let (engine, mut events) = profile.start(&server).await;
    assert_eq!(
        outcome(&mut events).await,
        CalendarOutcome::Sent {
            request: "create-1".into(),
            meet_failed: false
        }
    );
    engine.shutdown().await;
    assert_eq!(server.sent("create-1"), 1);
    assert!(!profile.queued());
}

/// CalDAV rows have no `instance`. An edit and a delete queued while the source cannot write
/// each tell the app they wait, keep the event as the provider has it, and go once when the
/// source can write.
#[tokio::test(start_paused = true)]
async fn caldav_changes_queued_before_writes_go_once_when_writes_come() {
    let profile = Profile::new().await;
    let server = Server::new(Writes::Up);
    server.read_only.store(true, Ordering::SeqCst);
    server.caldav.store(true, Ordering::SeqCst);
    let start = jiff::Timestamp::now().as_millisecond() + 86_400_000;
    for (uid, title) in [("dav", "Planning"), ("dav2", "Review")] {
        server.events.lock().unwrap().insert(
            uid.into(),
            RemoteEvent {
                uid: uid.into(),
                recurrence_id: None,
                title: title.into(),
                when: When::Timed {
                    start,
                    end: start + 3_600_000,
                    timezone: "UTC".into(),
                },
                details: Details {
                    etag: "v1".into(),
                    role: Role::Organizer,
                    ..Default::default()
                },
            },
        );
    }
    let (engine, mut events) = profile.start(&server).await;
    refreshed(&mut events).await;
    let mut app = profile.app();
    let calendar = app.calendars().unwrap()[0].id;
    let action = |request: &str, uid: &str, change| EventAction {
        request: request.into(),
        calendar: "home".into(),
        uid: uid.into(),
        etag: "v1".into(),
        series: None,
        scope: Scope::This,
        change,
    };
    let mut mine = profile.rows().into_iter().find(|e| e.uid == "dav").unwrap();
    mine.title = "Mine".into();
    let edit = Change::Edit(EventEdit {
        title: Some("Mine".into()),
        when: None,
        guests: Vec::new(),
        removed_guests: Vec::new(),
        add_meet: false,
    });
    app.queue_calendar_action(
        calendar,
        &action("e1", "dav", edit),
        LocalChange::Save(&[mine]),
    )
    .unwrap();
    engine.send_calendar_actions(profile.account);
    assert!(matches!(
        outcome(&mut events).await,
        CalendarOutcome::Waiting { request, .. } if request == "e1"
    ));
    app.queue_calendar_action(
        calendar,
        &action("d1", "dav2", Change::Delete),
        LocalChange::Series {
            uid: "dav2",
            series: None,
            following: None,
            answer: None,
        },
    )
    .unwrap();
    engine.send_calendar_actions(profile.account);
    assert!(matches!(
        outcome(&mut events).await,
        CalendarOutcome::Waiting { request, .. } if request == "d1"
    ));
    // Refreshes and kicks tell nothing new and send nothing.
    engine.wake(profile.account);
    engine.send_calendar_actions(profile.account);
    run_for(3600).await;
    engine.shutdown().await;
    drop(engine);
    while let Ok(event) = events.try_recv() {
        assert!(!matches!(event, Event::CalendarAction { .. }), "{event:?}");
    }
    assert!(server.sent.lock().unwrap().is_empty());
    let titles = |rows: Vec<CalendarEvent>| -> Vec<String> {
        rows.into_iter().map(|e| e.title).collect::<Vec<_>>()
    };
    assert_eq!(titles(profile.rows()), ["Mine"]);

    server.read_only.store(false, Ordering::SeqCst);
    let (engine, mut events) = profile.start(&server).await;
    for request in ["e1", "d1"] {
        assert_eq!(
            outcome(&mut events).await,
            CalendarOutcome::Sent {
                request: request.into(),
                meet_failed: false
            }
        );
    }
    engine.wake(profile.account);
    engine.send_calendar_actions(profile.account);
    run_for(3600).await;
    engine.shutdown().await;
    assert_eq!(*server.sent.lock().unwrap(), ["e1", "delete dav2"]);
    let remote = server.events.lock().unwrap();
    assert_eq!(
        remote
            .values()
            .map(|e| e.title.as_str())
            .collect::<Vec<_>>(),
        ["Mine"]
    );
    assert_eq!(titles(profile.rows()), ["Mine"]);
    assert!(!profile.queued());
}

#[tokio::test(start_paused = true)]
async fn power_saver_holds_the_window_sync_and_the_changes_still_go() {
    let profile = Profile::new().await;
    let server = Server::new(Writes::Up);
    let (engine, mut events) = profile.start(&server).await;
    refreshed(&mut events).await;
    engine.shutdown().await;
    drop(engine);
    profile.create("create-1", "planning", "Planning");
    let reads = *server.reads.lock().unwrap();

    // A restart in power-saver mode: the window sync is due at once and waits; the queued
    // change goes.
    let engine = Profile::open(&profile.dir).await;
    let mut events = engine.events();
    engine.set_power_saver(true);
    engine
        .start(
            profile.account,
            with_calendar(Fake::new(gmail_folders()), Some(source(&server))),
            DEFAULT_POLL,
        )
        .unwrap();
    assert_eq!(
        outcome(&mut events).await,
        CalendarOutcome::Sent {
            request: "create-1".into(),
            meet_failed: false
        }
    );
    run_for(300).await;
    engine.shutdown().await;
    assert_eq!(*server.reads.lock().unwrap(), reads);
    assert!(!profile.queued());
}

#[tokio::test(start_paused = true)]
async fn a_busy_server_retries_and_a_refusal_rolls_back_once() {
    let profile = Profile::new().await;
    let server = Server::new(Writes::Up);
    server.refuse(
        "create-1",
        Error::Server {
            message: "busy".into(),
            retry_after: Some(30),
        },
    );
    server.refuse("create-2", Error::Rejected("Invalid start time.".into()));
    let (engine, mut events) = profile.start(&server).await;
    refreshed(&mut events).await;
    profile.create("create-1", "first", "First");
    profile.create("create-2", "second", "Second");
    engine.send_calendar_actions(profile.account);
    server.applied.notified().await;
    // The batch stops at the busy answer: the second change waits too.
    run_for(29).await;
    assert_eq!(server.sent.lock().unwrap().len(), 1);
    // After Retry-After both go; each event keeps its own order.
    let mut outcomes = vec![outcome(&mut events).await, outcome(&mut events).await];
    outcomes.sort_by_key(|o| matches!(o, CalendarOutcome::Failed { .. }));
    assert_eq!(
        outcomes,
        [
            CalendarOutcome::Sent {
                request: "create-1".into(),
                meet_failed: false
            },
            CalendarOutcome::Failed {
                requests: vec!["create-2".into()],
                message: "Invalid start time.".into()
            }
        ]
    );
    // The refused change is rolled back and never sent again.
    run_for(600).await;
    engine.shutdown().await;
    assert_eq!(server.sent("create-1"), 2);
    assert_eq!(server.sent("create-2"), 1);
    let rows = profile.rows();
    assert_eq!(
        rows.iter().map(|e| e.uid.as_str()).collect::<Vec<_>>(),
        ["first"]
    );
    assert!(!profile.queued());
}

#[tokio::test(start_paused = true)]
async fn auth_on_the_write_grant_holds_changes_and_reads_go_on() {
    let profile = Profile::new().await;
    let server = Server::new(Writes::Up);
    server.refuse("create-1", Error::Auth("write grant".into()));
    let (engine, mut events) = profile.start(&server).await;
    refreshed(&mut events).await;
    profile.create("create-1", "planning", "Planning");
    engine.send_calendar_actions(profile.account);
    assert_eq!(
        outcome(&mut events).await,
        CalendarOutcome::NeedsSignIn {
            request: "create-1".into(),
            message: "write grant".into()
        }
    );
    // Window refreshes go on; the change waits for sign-in, also after a kick.
    refreshed(&mut events).await;
    refreshed(&mut events).await;
    engine.send_calendar_actions(profile.account);
    run_for(1).await;
    assert_eq!(server.sent("create-1"), 1);
    assert!(profile.queued());
    // Sign-in wakes the account: the change goes.
    engine.wake(profile.account);
    assert_eq!(
        outcome(&mut events).await,
        CalendarOutcome::Sent {
            request: "create-1".into(),
            meet_failed: false
        }
    );
    engine.shutdown().await;
    assert_eq!(server.sent("create-1"), 2);
}

/// At start the person dismisses the keyring prompt: the write session does not open. The
/// change waits without timed retries (each would prompt again), the window refreshes go on,
/// and the change goes once when the person asks for a sync.
#[tokio::test(start_paused = true)]
async fn a_dismissed_keyring_prompt_holds_the_changes_until_the_person_syncs() {
    let profile = Profile::new().await;
    let server = Server::new(Writes::Up);
    let (engine, mut events) = profile.start(&server).await;
    refreshed(&mut events).await;
    engine.shutdown().await;
    drop(engine);
    // Queued while the app was closed.
    profile.create("create-1", "planning", "Planning");
    server.refuse(
        "create-1",
        Error::Storage("the keyring failed: the prompt was dismissed".into()),
    );
    let (engine, mut events) = profile.start(&server).await;
    refreshed(&mut events).await;
    let reads = *server.reads.lock().unwrap();
    run_for(3600).await;
    assert_eq!(server.sent("create-1"), 1);
    assert!(*server.reads.lock().unwrap() > reads);
    assert!(profile.queued());
    engine.sync_calendar(profile.account);
    assert_eq!(
        outcome(&mut events).await,
        CalendarOutcome::Sent {
            request: "create-1".into(),
            meet_failed: false
        }
    );
    engine.shutdown().await;
    assert_eq!(server.sent("create-1"), 2);
    assert_eq!(*server.created.lock().unwrap(), 1);
    assert_eq!(profile.rows().len(), 1);
    assert!(!profile.queued());
}

#[tokio::test(start_paused = true)]
async fn a_retry_after_holds_the_whole_account_also_after_a_kick() {
    let profile = Profile::new().await;
    let server = Server::new(Writes::Up);
    server.refuse(
        "create-1",
        Error::Server {
            message: "busy".into(),
            retry_after: Some(30),
        },
    );
    let (engine, mut events) = profile.start(&server).await;
    refreshed(&mut events).await;
    profile.create("create-1", "first", "First");
    engine.send_calendar_actions(profile.account);
    server.applied.notified().await;
    run_for(5).await;
    // A new change on another event, while the provider asked to wait.
    profile.create("create-2", "second", "Second");
    engine.send_calendar_actions(profile.account);
    run_for(24).await;
    assert_eq!(*server.sent.lock().unwrap(), ["create-1"]);
    run_for(2).await;
    engine.shutdown().await;
    assert_eq!(server.sent("create-1"), 2);
    assert_eq!(server.sent("create-2"), 1);
    assert!(!profile.queued());
}

/// The person connects the calendar again during a provider's `Retry-After`: the new calendar
/// loop keeps the wait, also for a change on another event.
#[tokio::test(start_paused = true)]
async fn a_new_calendar_source_keeps_the_retry_after_wait() {
    let profile = Profile::new().await;
    let server = Server::new(Writes::Up);
    server.refuse(
        "create-1",
        Error::Server {
            message: "busy".into(),
            retry_after: Some(30),
        },
    );
    let (engine, mut events) = profile.start(&server).await;
    refreshed(&mut events).await;
    profile.create("create-1", "first", "First");
    engine.send_calendar_actions(profile.account);
    server.applied.notified().await;
    run_for(5).await;
    engine
        .set_calendar_source(profile.account, Some(source(&server)))
        .unwrap();
    profile.create("create-2", "second", "Second");
    refreshed(&mut events).await;
    run_for(20).await;
    assert_eq!(*server.sent.lock().unwrap(), ["create-1"]);
    run_for(10).await;
    engine.shutdown().await;
    assert_eq!(server.sent("create-1"), 2);
    assert_eq!(server.sent("create-2"), 1);
    assert!(!profile.queued());
}

/// A new calendar source starts its loop only when the old loop is gone, also when the old
/// one is in the middle of a send: two loops never work on the queue at once.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_calendar_source_starts_after_the_old_loop_is_gone() {
    let profile = Profile::new().await;
    let server = Server::new(Writes::Stuck);
    let (engine, mut events) = profile.start(&server).await;
    refreshed(&mut events).await;
    profile.create("create-1", "planning", "Planning");
    engine.send_calendar_actions(profile.account);
    server.applied.notified().await;
    let reads = *server.reads.lock().unwrap();
    engine
        .set_calendar_source(profile.account, Some(source(&server)))
        .unwrap();
    refreshed(&mut events).await;
    engine.shutdown().await;
    assert_eq!(*server.reads.lock().unwrap(), reads + 1);
    assert!(!server.overlapped.load(Ordering::SeqCst));
}

/// The same when the calendar is disconnected and connected again at once, and when two new
/// sources follow each other at once: the newest loop waits for every older one.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_quick_reconnect_starts_after_every_old_loop_is_gone() {
    for twice in [false, true] {
        let profile = Profile::new().await;
        let server = Server::new(Writes::Stuck);
        let (engine, mut events) = profile.start(&server).await;
        refreshed(&mut events).await;
        profile.create("create-1", "planning", "Planning");
        engine.send_calendar_actions(profile.account);
        server.applied.notified().await;
        let reads = *server.reads.lock().unwrap();
        let first = if twice { Some(source(&server)) } else { None };
        engine.set_calendar_source(profile.account, first).unwrap();
        engine
            .set_calendar_source(profile.account, Some(source(&server)))
            .unwrap();
        refreshed(&mut events).await;
        engine.shutdown().await;
        assert!(*server.reads.lock().unwrap() > reads);
        assert!(!server.overlapped.load(Ordering::SeqCst), "twice: {twice}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_meet_room_is_read_again_soon_after_the_change() {
    let profile = Profile::new().await;
    let server = Server::new(Writes::Up);
    let (engine, mut events) = profile.start(&server).await;
    refreshed(&mut events).await;
    profile.create_with("create-1", "planning", "Planning", true);
    engine.send_calendar_actions(profile.account);
    outcome(&mut events).await;
    let room = |profile: &Profile| profile.rows()[0].details.conference.clone().unwrap().state;
    assert_eq!(room(&profile), RoomState::Pending);
    run_for(16).await;
    engine.shutdown().await;
    assert_eq!(
        room(&profile),
        RoomState::Ready("https://meet.example.com/abc".into())
    );
}

#[tokio::test(start_paused = true)]
async fn a_calendar_connected_later_starts_and_stops_without_restarting_mail() {
    let profile = Profile::new().await;
    let server = Server::new(Writes::Up);
    let (engine, mut events, mail) = profile.start_with(None).await;
    run_for(5).await;
    assert_eq!(*server.reads.lock().unwrap(), 0);
    let mail_syncs = mail.calls("sync").len();
    engine
        .set_calendar_source(profile.account, Some(source(&server)))
        .unwrap();
    refreshed(&mut events).await;
    assert_eq!(*server.reads.lock().unwrap(), 1);
    assert_eq!(mail.calls("sync").len(), mail_syncs);
    // Disconnected: no more reads, also when the view asks.
    engine.set_calendar_source(profile.account, None).unwrap();
    engine.sync_calendar(profile.account);
    run_for(600).await;
    engine.shutdown().await;
    assert_eq!(*server.reads.lock().unwrap(), 1);
}

#[tokio::test(start_paused = true)]
async fn the_calendar_view_syncs_the_calendar_and_not_mail() {
    let profile = Profile::new().await;
    let server = Server::new(Writes::Up);
    let (engine, mut events, mail) = profile.start_with(Some(source(&server))).await;
    refreshed(&mut events).await;
    run_for(1).await;
    let mail_syncs = mail.calls("sync").len();
    engine.sync_calendar(profile.account);
    refreshed(&mut events).await;
    run_for(1).await;
    engine.shutdown().await;
    assert_eq!(*server.reads.lock().unwrap(), 2);
    assert_eq!(mail.calls("sync").len(), mail_syncs);
}

/// An edit queued offline on a schema 13 build, when its event had a `calendar_events` row and
/// no `calendar_items` row, is sent once after the upgrade, and a later drain sends nothing.
#[tokio::test(start_paused = true)]
async fn action_queued_before_schema_2_is_sent_once_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let start = jiff::Timestamp::now().as_millisecond() + 86_400_000;
    let details = |title: &str| {
        serde_json::json!({
            "title": title,
            "when": When::Timed { start, end: start + 3_600_000, timezone: "UTC".into() },
            "details": Details {
                occurrence: Occurrence::Single,
                etag: "\"3\"".into(),
                role: Role::Organizer,
                ..Details::default()
            },
        })
    };
    let action = serde_json::json!({
        "request": "r1", "calendar": "home", "uid": "review", "etag": "\"3\"", "series": null,
        "scope": "this",
        "change": {"edit": {"title": "Review (mine)", "when": null, "guests": [],
            "removedGuests": [], "addMeet": false}},
    });
    let db = rusqlite::Connection::open(dir.path().join("mail.sqlite3")).unwrap();
    db.execute_batch(include_str!("fixtures/schema_13.sql"))
        .unwrap();
    db.execute_batch(
        "INSERT INTO accounts(id, provider, address, name, tone, settings, calendar_requested,
            calendar_applied) VALUES(1, 'gmail', 'me@example.com', 'Me', 1, '{}', 4, 4);
         INSERT INTO calendars(id, account, remote_id, name, shade, writable, is_primary)
            VALUES(7, 1, 'home', 'Home', 1, 1, 1);
         INSERT INTO calendar_sync_tokens VALUES(7, 100, 200, '2026-11-09', '2026-11-16', 'tok');",
    )
    .unwrap();
    db.execute(
        "INSERT INTO calendar_events(calendar, uid, title, starts_ms, ends_ms, timezone, details)
         VALUES(7, 'review', 'Review (mine)', ?1, ?2, 'UTC', ?3)",
        rusqlite::params![
            start,
            start + 3_600_000,
            details("Review (mine)")["details"].to_string()
        ],
    )
    .unwrap();
    db.execute(
        "INSERT INTO calendar_actions(id, request, calendar, uid, etag, action)
         VALUES(1, 'r1', 7, 'review', '\"3\"', ?1)",
        [action.to_string()],
    )
    .unwrap();
    db.execute(
        "INSERT INTO calendar_action_rows(action, calendar, uid, before)
         VALUES(1, 7, 'review', ?1)",
        [details("Review").to_string()],
    )
    .unwrap();
    drop(db);

    // The server still has the version the edit was based on.
    let server = Server::new(Writes::Up);
    server.events.lock().unwrap().insert(
        "review".into(),
        RemoteEvent {
            uid: "review".into(),
            recurrence_id: None,
            title: "Review".into(),
            when: When::Timed {
                start,
                end: start + 3_600_000,
                timezone: "UTC".into(),
            },
            details: serde_json::from_value(details("Review")["details"].clone()).unwrap(),
        },
    );
    let profile = Profile {
        dir,
        account: AccountId(1),
    };
    let (engine, mut events) = profile.start(&server).await;
    assert_eq!(
        outcome(&mut events).await,
        CalendarOutcome::Sent {
            request: "r1".into(),
            meet_failed: false
        }
    );
    engine.send_calendar_actions(profile.account);
    engine.sync_calendar(profile.account);
    refreshed(&mut events).await;
    run_for(600).await;
    engine.shutdown().await;
    assert_eq!(server.sent("r1"), 1);
    assert!(!profile.queued());
    let rows = profile.rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (rows[0].title.as_str(), rows[0].details.etag.as_str()),
        ("Review (mine)", "v2")
    );
    assert_eq!(
        server.events.lock().unwrap()["review"].title,
        "Review (mine)"
    );
}

/// The items that the engine marked as answered in Hyperbox, from its queue file.
fn own_answers(profile: &Profile) -> Vec<(String, String)> {
    let db = rusqlite::Connection::open(profile.dir.path().join("queue.db")).unwrap();
    let mut rows = db
        .prepare("SELECT uid, recurrence_id FROM own_answers ORDER BY uid, recurrence_id")
        .unwrap();
    rows.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

/// An answer that a conflict drops unsent is marked as the person's: the mark is in
/// the engine's queue file, so it is still there after a restart with "Keep mine" queued, and
/// it goes when "Keep mine" ends. The edit before the answer conflicts with the other
/// device's copy; the answer goes with it.
#[tokio::test(start_paused = true)]
async fn an_answer_a_conflict_dropped_is_marked_until_keep_mine_ends() {
    let profile = Profile::new().await;
    let server = Server::new(Writes::Up);
    let start = jiff::Timestamp::now().as_millisecond() + 86_400_000;
    server.events.lock().unwrap().insert(
        "inv".into(),
        RemoteEvent {
            uid: "inv".into(),
            recurrence_id: None,
            title: "Review".into(),
            when: When::Timed {
                start,
                end: start + 3_600_000,
                timezone: "UTC".into(),
            },
            details: Details {
                etag: "v1".into(),
                role: Role::Organizer,
                ..Default::default()
            },
        },
    );
    let (engine, mut events) = profile.start(&server).await;
    refreshed(&mut events).await;
    engine.shutdown().await;
    drop(engine);

    let mut app = profile.app();
    let calendar = app.calendars().unwrap()[0].id;
    let action = |request: &str, change| EventAction {
        request: request.into(),
        calendar: "home".into(),
        uid: "inv".into(),
        etag: "v1".into(),
        series: None,
        scope: Scope::This,
        change,
    };
    let mut mine = profile.rows().into_iter().next().unwrap();
    mine.title = "Mine".into();
    let edit = Change::Edit(EventEdit {
        title: Some("Mine".into()),
        when: None,
        guests: Vec::new(),
        removed_guests: Vec::new(),
        add_meet: false,
    });
    app.queue_calendar_action(calendar, &action("e1", edit), LocalChange::Save(&[mine]))
        .unwrap();
    app.queue_calendar_action(
        calendar,
        &action("a1", Change::Answer(Rsvp::Yes)),
        LocalChange::Series {
            uid: "inv",
            series: None,
            following: None,
            answer: Some(Rsvp::Yes),
        },
    )
    .unwrap();
    // Another device changed the event.
    server
        .events
        .lock()
        .unwrap()
        .get_mut("inv")
        .unwrap()
        .details
        .etag = "v9".into();

    let (engine, mut events) = profile.start(&server).await;
    assert!(matches!(
        outcome(&mut events).await,
        CalendarOutcome::Conflict { requests, .. } if requests == ["e1", "a1"]
    ));
    engine.shutdown().await;
    drop(engine);
    assert_eq!(own_answers(&profile), [("inv".into(), String::new())]);

    app.keep_calendar_version(calendar, "inv", "k1").unwrap();
    assert!(profile.queued());
    let (engine, mut events) = profile.start(&server).await;
    assert_eq!(
        outcome(&mut events).await,
        CalendarOutcome::Sent {
            request: "k1".into(),
            meet_failed: false
        }
    );
    engine.shutdown().await;
    assert_eq!(server.sent("k1"), 1);
    assert_eq!(own_answers(&profile), []);
}
