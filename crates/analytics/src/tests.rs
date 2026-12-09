use std::cell::Cell;
use std::collections::VecDeque;
use std::path::Path;
use std::sync::Mutex;

use hyperbox_crash::Kind;
use serde_json::{Map, Value, json};
use tokio::task::LocalSet;

use super::*;
use crate::store::MINUTE_MS;

const SCHEMA: &str = include_str!("../../../services/telemetry/src/schema.json");
const DAY: u64 = DAY_MS;
/// 2026-12-08, 10:00 UTC.
const START: u64 = 20_430 * DAY + 10 * 3_600_000;

thread_local! {
    static NOW: Cell<u64> = const { Cell::new(START) };
}

fn clock() -> u64 {
    NOW.with(Cell::get)
}

fn set_clock(ms: u64) {
    NOW.with(|n| n.set(ms));
}

/// Takes every batch; answers from a script, then `Done`.
#[derive(Default, Clone)]
struct Fake {
    sent: Arc<Mutex<Vec<Value>>>,
    answers: Arc<Mutex<VecDeque<Sent>>>,
}

impl Fake {
    fn answer(&self, sent: Sent) {
        self.answers.lock().unwrap().push_back(sent);
    }

    fn batches(&self) -> Vec<Value> {
        self.sent.lock().unwrap().clone()
    }

    fn events(&self) -> Vec<String> {
        self.batches()
            .iter()
            .flat_map(|b| b["events"].as_array().unwrap().clone())
            .map(|e| e["event"].as_str().unwrap().to_owned())
            .collect()
    }
}

impl Transport for Fake {
    fn send(&self, json: Vec<u8>) -> hyperbox_core::contract::BoxFuture<'_, Sent> {
        let answer = self
            .answers
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Sent::Done);
        if answer == Sent::Done {
            self.sent
                .lock()
                .unwrap()
                .push(serde_json::from_slice(&json).unwrap());
        }
        Box::pin(async move { answer })
    }
}

fn dir() -> PathBuf {
    let d = std::env::temp_dir().join(format!("hb-analytics-{}", new_id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn common() -> Common {
    Common {
        version: Version::parse("0.3.1"),
        os: Os::Linux,
        os_version: Some("6.18".into()),
        arch: Arch::X86_64,
        install: Install::AppImage,
        internal: false,
    }
}

fn config(dir: &Path, fake: &Fake) -> Config {
    Config {
        dir: dir.to_owned(),
        setup: {
            let fake = fake.clone();
            Box::new(move || Setup {
                common: common(),
                transport: Some(Box::new(fake)),
                events: Vec::new(),
            })
        },
        active: Box::new(|| {
            Box::pin(async {
                Active {
                    accounts: vec![Provider::Gmail, Provider::Imap],
                    ..Active::default()
                }
            })
        }),
        tick: Box::new(|| {}),
    }
}

/// Runs the service on this thread with a paused clock; `steps` drives it, with its own handles
/// on the fake and the folder.
async fn with_service<F, Fut>(dir: &Path, fake: &Fake, steps: F)
where
    F: FnOnce(UnboundedSender<Command>, Fake, PathBuf) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    let (tx, rx) = unbounded_channel();
    let flag = Arc::new(AtomicBool::new(true));
    let local = LocalSet::new();
    let service = local.spawn_local(run(config(dir, fake), rx, flag, clock));
    // The service starts (and sets its timers) before the first step.
    local
        .run_until(async {
            settle().await;
            steps(tx, fake.clone(), dir.to_owned()).await
        })
        .await;
    local.run_until(service).await.unwrap();
}

async fn settle() {
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
}

async fn advance(by: Duration) {
    tokio::time::advance(by).await;
    settle().await;
}

async fn quit(tx: &UnboundedSender<Command>) {
    let (reply, _done) = mpsc::channel();
    tx.send(Command::Quit(reply)).unwrap();
    settle().await;
}

fn feature(feature: Feature, via: Via) -> Command {
    Command::Record(Event::FeatureUsed {
        feature,
        via,
        detail: None,
    })
}

#[tokio::test(start_paused = true)]
async fn events_wait_for_the_first_tick_then_go_in_one_batch() {
    let (dir, fake) = (dir(), Fake::default());
    with_service(&dir, &fake, |tx, fake, _dir| async move {
        tx.send(Command::Record(Event::AccountAdded(Provider::Gmail)))
            .unwrap();
        tx.send(Command::Record(Event::Update {
            step: UpdateStep::Found,
            to_version: Version::parse("0.4.0"),
        }))
        .unwrap();
        settle().await;
        assert!(
            fake.batches().is_empty(),
            "nothing goes before the first tick"
        );
        advance(FIRST_TICK).await;
        let batches = fake.batches();
        assert_eq!(batches.len(), 1);
        assert_eq!(
            fake.events(),
            [
                "app.accounts.account.added",
                "app.update.found",
                "app.active"
            ]
        );
        let b = &batches[0];
        assert!(b["id"].as_str().unwrap().len() == 36);
        assert_eq!(b["common"]["install"], "appimage");
        assert_eq!(b["events"][2]["props"]["accounts_gmail"], 1);
        assert_eq!(b["events"][2]["props"]["accounts_imap"], 1);
        quit(&tx).await;
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn each_use_is_its_own_event_and_errors_add_up_for_a_minute() {
    let (dir, fake) = (dir(), Fake::default());
    with_service(&dir, &fake, |tx, fake, _dir| async move {
        tx.send(feature(Feature::Reply, Via::Shortcut)).unwrap();
        tx.send(feature(Feature::Reply, Via::ContextMenu)).unwrap();
        for _ in 0..3 {
            tx.send(Command::Count(Count::SyncError {
                provider: Provider::Imap,
                kind: ErrorKind::Offline,
            }))
            .unwrap();
        }
        settle().await;
        set_clock(START + MINUTE_MS);
        advance(FIRST_TICK).await;
        let sent: Vec<Value> = fake
            .batches()
            .iter()
            .flat_map(|b| b["events"].as_array().unwrap().clone())
            .collect();
        let replies: Vec<_> = sent
            .iter()
            .filter(|e| e["event"] == "app.mail.reply.started")
            .map(|e| e["props"].clone())
            .collect();
        assert_eq!(
            replies,
            [
                json!({ "via": "shortcut" }),
                json!({ "via": "context_menu" })
            ]
        );
        let errors: Vec<_> = sent
            .iter()
            .filter(|e| e["event"] == "app.sync.failed")
            .collect();
        assert_eq!(errors.len(), 1, "a minute's errors go as one event");
        assert_eq!(errors[0]["props"]["count"], 3);
        // Stamped inside the minute they happened in.
        assert_eq!(
            errors[0]["at"].as_u64().unwrap() / MINUTE_MS,
            START / MINUTE_MS
        );
        // The next minute's errors wait for that minute's end.
        tx.send(Command::Count(Count::RenderFallback)).unwrap();
        advance(TICK).await;
        assert!(!fake.events().contains(&"app.mail.render.failed".to_owned()));
        set_clock(START + 2 * MINUTE_MS);
        advance(TICK).await;
        assert!(fake.events().contains(&"app.mail.render.failed".to_owned()));
        set_clock(START);
        quit(&tx).await;
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn the_queue_goes_every_minute() {
    let (dir, fake) = (dir(), Fake::default());
    with_service(&dir, &fake, |tx, fake, _dir| async move {
        advance(FIRST_TICK).await;
        let first = fake.batches().len();
        tx.send(feature(Feature::Archive, Via::Toolbar)).unwrap();
        advance(Duration::from_secs(60)).await;
        assert_eq!(fake.batches().len(), first + 1);
        assert_eq!(
            fake.events().last().map(String::as_str),
            Some("app.mail.thread.archived")
        );
        quit(&tx).await;
    })
    .await;
}

fn settings(json: Value) -> Command {
    Command::Settings(Settings::parse(&json.to_string()))
}

#[tokio::test(start_paused = true)]
async fn settings_go_once_a_day_and_each_change_goes_as_it_happens() {
    let (dir, fake) = (dir(), Fake::default());
    with_service(&dir, &fake, |tx, fake, d| async move {
        // A start: the first values are no change, and the day's snapshot takes them.
        tx.send(settings(
            json!({ "density": "compact", "undo_send": 10, "ai": false }),
        ))
        .unwrap();
        // The same again (a start's second reading), then one change, and one value that
        // could not be read this time (left out: no change).
        tx.send(settings(
            json!({ "density": "compact", "undo_send": 10, "ai": false }),
        ))
        .unwrap();
        tx.send(settings(
            json!({ "density": "comfortable", "undo_send": 10 }),
        ))
        .unwrap();
        // Outside the rules: a free text, an unknown setting, a wrong kind.
        tx.send(settings(
            json!({ "my_domains": "example.com", "subject": "x", "undo_send": "ten" }),
        ))
        .unwrap();
        advance(FIRST_TICK).await;
        let sent: Vec<Value> = fake
            .batches()
            .iter()
            .flat_map(|b| b["events"].as_array().unwrap().clone())
            .collect();
        let names: Vec<&str> = sent.iter().map(|e| e["event"].as_str().unwrap()).collect();
        assert_eq!(
            names,
            [
                "app.settings.snapshot",
                "app.settings.changed",
                "app.active"
            ]
        );
        assert_eq!(
            sent[0]["props"],
            json!({ "density": "compact", "undo_send": 10, "ai": false })
        );
        assert_eq!(
            sent[1]["props"],
            json!({ "setting": "density", "density": "comfortable" })
        );
        assert_eq!(
            State::load(&d).settings,
            *json!({ "density": "comfortable", "undo_send": 10, "ai": false })
                .as_object()
                .unwrap()
        );
        // The next day's first reading sends the snapshot again, with the kept values.
        set_clock(START + DAY);
        tx.send(settings(json!({ "undo_send": 5 }))).unwrap();
        quit(&tx).await;
        let batches = fake.batches();
        let last = batches.last().unwrap()["events"].as_array().unwrap();
        let names: Vec<&str> = last.iter().map(|e| e["event"].as_str().unwrap()).collect();
        assert_eq!(names, ["app.settings.changed", "app.settings.snapshot"]);
        assert_eq!(
            last[1]["props"],
            json!({ "density": "comfortable", "undo_send": 5, "ai": false })
        );
        set_clock(START);
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn fifty_events_go_at_once() {
    let (dir, fake) = (dir(), Fake::default());
    with_service(&dir, &fake, |tx, fake, _dir| async move {
        for _ in 0..BATCH_AT {
            tx.send(Command::Record(Event::RenderFallback { count: 1 }))
                .unwrap();
        }
        settle().await;
        assert_eq!(fake.events().len(), BATCH_AT);
        quit(&tx).await;
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_failure_keeps_the_batch_and_waits_longer_each_time() {
    let (dir, fake) = (dir(), Fake::default());
    fake.answer(Sent::Later(None));
    fake.answer(Sent::Later(None));
    with_service(&dir, &fake, |tx, fake, _dir| async move {
        tx.send(Command::Record(Event::AccountAdded(Provider::Microsoft)))
            .unwrap();
        advance(FIRST_TICK).await;
        assert!(fake.batches().is_empty());
        advance(Duration::from_secs(FIRST_WAIT)).await;
        assert!(fake.batches().is_empty(), "the second try fails too");
        advance(Duration::from_secs(FIRST_WAIT)).await;
        assert!(fake.batches().is_empty(), "the wait doubled");
        advance(Duration::from_secs(FIRST_WAIT)).await;
        assert_eq!(fake.events(), ["app.accounts.account.added", "app.active"]);
        quit(&tx).await;
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_refused_batch_is_dropped_not_sent_again() {
    let (dir, fake) = (dir(), Fake::default());
    fake.answer(Sent::Refused);
    with_service(&dir, &fake, |tx, fake, dir| async move {
        tx.send(Command::Record(Event::AccountAdded(Provider::Microsoft)))
            .unwrap();
        advance(FIRST_TICK).await;
        advance(TICK).await;
        assert!(fake.batches().is_empty());
        assert!(State::load(&dir).queue.is_empty());
        quit(&tx).await;
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn off_sends_one_last_event_then_nothing_and_on_starts_a_new_id() {
    let (dir, fake) = (dir(), Fake::default());
    let first_id = {
        let id = Arc::new(Mutex::new(String::new()));
        let got = id.clone();
        with_service(&dir, &fake, |tx, f, d| async move {
            tx.send(Command::Record(Event::AccountAdded(Provider::Gmail)))
                .unwrap();
            tx.send(feature(Feature::Reply, Via::Shortcut)).unwrap();
            // This minute's counts go with the last batch, not lost.
            tx.send(Command::Count(Count::SyncError {
                provider: Provider::Imap,
                kind: ErrorKind::Offline,
            }))
            .unwrap();
            settle().await;
            *got.lock().unwrap() = State::load(&d).id.unwrap_or_default();
            tx.send(Command::Switch(false, Where::Settings)).unwrap();
            settle().await;
            assert_eq!(
                f.events(),
                [
                    "app.accounts.account.added",
                    "app.mail.reply.started",
                    "app.sync.failed",
                    "app.settings.usage_data.disabled"
                ]
            );
            let state = State::load(&d);
            assert!(
                !state.enabled
                    && state.id.is_none()
                    && state.queue.is_empty()
                    && state.counts.is_empty()
            );
            // Off: nothing is kept or sent, also at the next ticks.
            tx.send(Command::Record(Event::AccountAdded(Provider::Gmail)))
                .unwrap();
            advance(FIRST_TICK + TICK).await;
            assert_eq!(f.events().len(), 4);
            assert!(State::load(&d).queue.is_empty());
            quit(&tx).await;
        })
        .await;
        id.lock().unwrap().clone()
    };
    assert_eq!(
        fake.batches()[0]["id"],
        first_id.as_str(),
        "the last event goes with the old ID"
    );
    // The next start stays off.
    with_service(&dir, &fake, |tx, fake, _dir| async move {
        advance(FIRST_TICK).await;
        assert_eq!(fake.events().len(), 4);
        tx.send(Command::Switch(true, Where::Settings)).unwrap();
        settle().await;
        let events = fake.events();
        assert_eq!(events.last().unwrap(), "app.settings.usage_data.enabled");
        let last = fake.batches().last().unwrap().clone();
        assert_ne!(last["id"], first_id.as_str());
        quit(&tx).await;
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn the_queue_lasts_across_runs_and_old_events_expire() {
    let (dir, fake) = (dir(), Fake::default());
    // No network at the quit: the event stays in the file.
    fake.answer(Sent::Later(None));
    with_service(&dir, &fake, |tx, _fake, _dir| async move {
        tx.send(Command::Record(Event::AccountAdded(Provider::Fastmail)))
            .unwrap();
        settle().await;
        quit(&tx).await;
    })
    .await;
    assert_eq!(State::load(&dir).queue.len(), 1);
    // A day later the event is still sent.
    set_clock(START + DAY);
    with_service(&dir, &fake, |tx, fake, _dir| async move {
        advance(FIRST_TICK).await;
        assert!(
            fake.events()
                .contains(&"app.accounts.account.added".to_owned())
        );
        quit(&tx).await;
    })
    .await;
    // Eight days later an unsent event is gone.
    let mut state = State::load(&dir);
    state.push(Queued {
        event: "app.accounts.account.added".into(),
        at: START + DAY,
        props: Map::new(),
        run: String::new(),
    });
    state.save(&dir).unwrap();
    set_clock(START + 9 * DAY);
    let fake = Fake::default();
    with_service(&dir, &fake, |tx, fake, _dir| async move {
        advance(FIRST_TICK).await;
        assert_eq!(fake.events(), ["app.active"]);
        quit(&tx).await;
    })
    .await;
    set_clock(START);
}

#[tokio::test(start_paused = true)]
async fn a_quit_sends_what_waits_with_the_minutes_counts() {
    let (dir, fake) = (dir(), Fake::default());
    with_service(&dir, &fake, |tx, fake, dir| async move {
        tx.send(Command::Record(Event::AppQuit {
            ran_s: 40,
            screen: Some(Screen::Mail),
        }))
        .unwrap();
        tx.send(Command::Count(Count::RenderFallback)).unwrap();
        quit(&tx).await;
        assert_eq!(fake.events(), ["app.quit", "app.mail.render.failed"]);
        let state = State::load(&dir);
        assert!(state.queue.is_empty() && state.counts.is_empty());
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_quit_with_no_network_keeps_the_queue_for_the_next_start() {
    let (dir, fake) = (dir(), Fake::default());
    fake.answer(Sent::Later(None));
    with_service(&dir, &fake, |tx, _fake, _dir| async move {
        tx.send(Command::Record(Event::Hang {
            seconds: 7,
            screen: Some(Screen::Mail),
            stack: None,
        }))
        .unwrap();
        tx.send(Command::Count(Count::RenderFallback)).unwrap();
        quit(&tx).await;
    })
    .await;
    assert!(fake.batches().is_empty(), "nothing went");
    assert_eq!(
        State::load(&dir).queue.len(),
        2,
        "the event and the minute's count wait in the file"
    );
    with_service(&dir, &fake, |tx, fake, _dir| async move {
        advance(FIRST_TICK).await;
        assert_eq!(
            fake.events(),
            ["app.hung", "app.mail.render.failed", "app.active"]
        );
        quit(&tx).await;
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn each_event_carries_its_runs_id_and_the_next_start_has_a_new_one() {
    let (dir, fake) = (dir(), Fake::default());
    fake.answer(Sent::Later(None));
    with_service(&dir, &fake, |tx, _fake, _dir| async move {
        tx.send(Command::Record(Event::ScreenViewed(Screen::Calendar)))
            .unwrap();
        tx.send(Command::Record(Event::WindowShown(false))).unwrap();
        quit(&tx).await;
    })
    .await;
    with_service(&dir, &fake, |tx, fake, _dir| async move {
        tx.send(Command::Record(Event::WindowShown(true))).unwrap();
        settle().await;
        quit(&tx).await;
        let events = fake.batches()[0]["events"].as_array().unwrap().clone();
        let runs: Vec<&str> = events.iter().map(|e| e["run"].as_str().unwrap()).collect();
        assert_eq!(runs.len(), 3);
        for run in &runs {
            let b = run.as_bytes();
            assert_eq!((run.len(), b[14]), (36, b'7'), "a UUID v7: {run}");
            assert!(b"89ab".contains(&b[19]), "{run}");
        }
        assert_eq!(runs[0], runs[1], "one run, one ID");
        assert_ne!(runs[1], runs[2], "a new start, a new ID");
        // The ID starts with the run's start time.
        let ms = u64::from_str_radix(&runs[0].replace('-', "")[..12], 16).unwrap();
        assert_eq!(ms, START);
    })
    .await;
}

#[test]
fn a_cut_or_broken_state_file_starts_again_with_the_switch_on() {
    let dir = dir();
    std::fs::write(State::file(&dir), b"{\"enabled\":fal").unwrap();
    assert!(State::load(&dir).enabled);
    std::fs::write(State::file(&dir), b"{}").unwrap();
    assert!(State::load(&dir).enabled);
}

#[test]
fn the_queue_never_holds_more_than_its_limit() {
    let mut state = State::default();
    for i in 0..(store::MAX_QUEUE as u64 + 10) {
        state.push(Queued {
            event: "x".into(),
            at: i,
            props: Map::new(),
            run: String::new(),
        });
    }
    assert_eq!(state.queue.len(), store::MAX_QUEUE);
    assert_eq!(state.queue[0].at, 10, "the oldest went");
}

#[test]
fn checked_texts_take_only_safe_values() {
    assert!(Version::parse("0.3.1").is_some());
    assert!(Version::parse("0.3.1-beta.2").is_some());
    for bad in [
        "",
        "1.2",
        "1.2.3.4",
        "1.2.3-",
        "v1.2.3",
        "1.2.3-a b",
        "1.2.3\n",
    ] {
        assert!(Version::parse(bad).is_none(), "{bad:?}");
    }
    assert!(SourcePlace::of("crates/app/src/service.rs", 120).is_some());
    for bad in [
        "/home/me/x.rs",
        "src/main.rs",
        "crates/../etc/x.rs",
        "crates/app/src/Thing.rs",
        "crates/a.txt",
    ] {
        assert!(SourcePlace::of(bad, 1).is_none(), "{bad:?}");
    }
    assert_eq!(
        QmlFile::of("qrc:/qt/qml/Hyperbox/qml/ListPane.qml")
            .unwrap()
            .as_str(),
        "ListPane.qml"
    );
    assert_eq!(
        QmlFile::of("file:///home/me/code/hb/crates/app/qml/Main.qml")
            .unwrap()
            .as_str(),
        "Main.qml"
    );
    for bad in ["ListPane.js", "qrc:/x/../a b.qml", "qrc:/x/.qml", ""] {
        assert!(QmlFile::of(bad).is_none(), "{bad:?}");
    }
    let mut c = common();
    c.os_version = Some("6.18; rm -rf".into());
    assert!(c.props().get("os_version").is_none());
}

#[test]
fn ids_are_uuid_v4() {
    for _ in 0..100 {
        let id = new_id();
        let b = id.as_bytes();
        assert_eq!(id.len(), 36);
        assert_eq!(
            (b[8], b[13], b[14], b[18], b[23]),
            (b'-', b'-', b'4', b'-', b'-')
        );
        assert!(matches!(b[19], b'8' | b'9' | b'a' | b'b'));
    }
}

#[test]
fn counts_keep_their_key_across_runs() {
    let counts = [
        Count::SyncError {
            provider: Provider::Gmail,
            kind: ErrorKind::Auth,
        },
        Count::QmlError {
            file: QmlFile::of("Main.qml").unwrap(),
            line: 40,
        },
        Count::RenderFallback,
    ];
    for c in counts {
        assert_eq!(Count::parse(&c.key()), Some(c));
    }
    // A feature count that 0.1.38 kept is not read again.
    assert_eq!(Count::parse("feature|reply|key|"), None);
}

/// Every event, with every optional property set: what the app can send.
fn every_event() -> Vec<Event> {
    let mut all = vec![
        Event::AppStarted(Started {
            first_run: true,
            start_ms: 412,
            desktop: Desktop::Kde,
            session: Session::Wayland,
            scale: 1.6,
            gpu: Gpu::Nvidia,
        }),
        Event::AppActive(Active {
            accounts: Provider::ALL.to_vec(),
            mailbox: Some(Mailbox::of(12_000)),
            memory_mb: Some(412),
        }),
        Event::AppQuit {
            ran_s: 300,
            screen: Some(Screen::Settings),
        },
        Event::WindowShown(true),
        Event::WindowShown(false),
        Event::OnboardingStep {
            step: Step::SignedIn,
            provider: Some(Provider::Gmail),
        },
        Event::AccountAdded(Provider::Imap),
        Event::AccountRemoved(Provider::Fastmail),
        Event::SyncDone {
            provider: Provider::Microsoft,
            kind: SyncKind::Full,
            ms: 90_000,
        },
        Event::SendFailed {
            provider: Provider::Gmail,
            kind: Some(ErrorKind::Rejected),
        },
        Event::Crash {
            ran_s: Some(30),
            screen: Some(Screen::Compose),
            panic_at: SourcePlace::of("crates/app/src/service.rs", 9),
            stack: Some(sample_stack(Kind::Signal)),
        },
        Event::Hang {
            seconds: 6,
            screen: Some(Screen::Calendar),
            stack: Some(sample_stack(Kind::Hang)),
        },
        Event::Panicked(sample_stack(Kind::Panic)),
        Event::ErrorLogged {
            place: SourcePlace::of("crates/sync/src/engine.rs", 40).unwrap(),
            count: 3,
        },
        Event::QmlError {
            file: QmlFile::of("Main.qml").unwrap(),
            line: 1,
            count: 2,
        },
        Event::RenderFallback { count: 1 },
        Event::Update {
            step: UpdateStep::Installed,
            to_version: Version::parse("1.0.0"),
        },
        Event::AnalyticsDisabled {
            place: Where::Onboarding,
            days: 3,
        },
        Event::AnalyticsEnabled {
            place: Where::Settings,
        },
    ];
    for &feature in Feature::ALL {
        for &via in Via::ALL {
            all.push(Event::FeatureUsed {
                feature,
                via,
                detail: None,
            });
        }
    }
    for &update in UpdateStep::ALL {
        all.push(Event::Update {
            step: update,
            to_version: Version::parse("1.0.0"),
        });
    }
    for &step in Step::ALL {
        all.push(Event::OnboardingStep {
            step,
            provider: Some(Provider::Gmail),
        });
    }
    for &screen in Screen::ALL {
        all.push(Event::ScreenViewed(screen));
    }
    for &page in SetupPage::ALL {
        all.push(Event::SetupPageShown {
            page,
            provider: Some(Provider::Gmail),
            place: Where::Onboarding,
        });
    }
    for &reason in SetupReason::ALL {
        for &side in SetupSide::ALL {
            all.push(Event::SetupFailed {
                page: SetupPage::Address,
                reason,
                side: Some(side),
                provider: Some(Provider::Imap),
                place: Where::Settings,
            });
        }
    }
    for &v in View::ALL {
        all.push(Event::FeatureUsed {
            feature: Feature::CalendarView,
            via: Via::Shortcut,
            detail: Some(Detail::View(v)),
        });
    }
    let every_setting = Settings(Setting::ALL.iter().map(|&s| (s, example(s))).collect());
    for &s in Setting::ALL {
        all.push(Event::SettingChanged(s, example(s)));
    }
    all.push(Event::SettingsSnapshot(every_setting));
    for &kind in ErrorKind::ALL {
        all.push(Event::SyncError {
            provider: Provider::Gmail,
            kind,
            count: 1,
        });
    }
    for &p in Page::ALL {
        all.push(Event::FeatureUsed {
            feature: Feature::SettingsPage,
            via: Via::Button,
            detail: Some(Detail::Page(p)),
        });
    }
    all
}

/// A value each setting may take.
fn example(setting: Setting) -> Value {
    match setting.rule() {
        Rule::Bool => json!(true),
        Rule::Choice(list) => json!(list[0]),
        Rule::Count => json!(3),
    }
}

/// An event's rules in schema.json, with `$settings` turned into every setting's rule (as
/// `schema.ts` does).
fn rules_of(schema: &Value, name: &str) -> Option<serde_json::Map<String, Value>> {
    let mut rules = schema["events"].get(name)?.as_object()?.clone();
    if rules.remove("$settings").is_some() {
        rules.extend(schema["settings"].as_object().unwrap().clone());
    }
    Some(rules)
}

/// The Worker's rule for one value (`services/telemetry/src/schema.ts`).
fn allowed(rule: &Value, value: &Value) -> bool {
    match rule {
        Value::Array(values) => values.contains(value),
        Value::String(kind) => match kind.as_str() {
            "bool" => value.is_boolean(),
            "count" => value.as_u64().is_some_and(|n| n <= 1_000_000_000),
            "scale" => value.as_f64().is_some_and(|n| (0.5..=8.0).contains(&n)),
            "version" => value.as_str().and_then(Version::parse).is_some(),
            "short" => value.as_str().is_some_and(|s| (1..=32).contains(&s.len())),
            "source_place" => value
                .as_str()
                .is_some_and(|s| s.starts_with("crates/") && s.contains(".rs:")),
            "qml_file" => value.as_str().and_then(QmlFile::of).is_some(),
            "setting" => value.as_str().and_then(Setting::parse).is_some(),
            "stack" => stack_allowed(value),
            other => panic!("schema.json names a kind this test does not know: {other}"),
        },
        _ => false,
    }
}

/// A stack of this test's thread, as a crash report would hold it.
fn sample_stack(kind: Kind) -> StackReport {
    hyperbox_crash::crumb("app.mail.thread.opened");
    let mut stack = hyperbox_crash::capture(
        kind,
        true,
        Some("called `Option::unwrap()` on a `None` value"),
        0,
    );
    if kind == Kind::Signal {
        stack.signal = Some(11);
    }
    StackReport::new(stack)
}

/// The Worker's `stack` kind (`services/telemetry/src/schema.ts`).
fn stack_allowed(value: &Value) -> bool {
    let hex = |v: &Value| {
        v.as_str().is_some_and(|s| {
            s.starts_with("0x")
                && (3..=18).contains(&s.len())
                && s[2..].bytes().all(|b| b.is_ascii_hexdigit())
        })
    };
    let frames = value["frames"].as_array();
    let images = value["images"].as_array();
    let (Some(frames), Some(images)) = (frames, images) else {
        return false;
    };
    ["panic", "signal", "hang"].contains(&value["kind"].as_str().unwrap_or_default())
        && (1..=64).contains(&frames.len())
        && images.len() <= 32
        && frames.iter().all(|f| {
            hex(&f["addr"])
                && f["image"]
                    .as_u64()
                    .is_none_or(|i| (i as usize) < images.len())
        })
        && images.iter().all(|i| {
            hex(&i["addr"])
                && i["debug_id"].as_str().is_some_and(|d| d.len() == 36)
                && i["file"].as_str().is_some_and(|f| !f.contains('/'))
        })
        && value["recent"].as_array().is_some_and(|r| r.len() <= 10)
}

#[test]
fn a_stack_goes_with_its_modules_and_events_and_no_paths() {
    hyperbox_crash::crumb("app.calendar.opened");
    let report = sample_stack(Kind::Signal);
    let json = report.json();
    assert_eq!(json["kind"], "signal");
    assert_eq!(json["signal"], "SIGSEGV");
    assert_eq!(json["thread"], "gui");
    assert_eq!(
        json["message"],
        "called `Option::unwrap()` on a `None` value"
    );
    let recent = json["recent"].as_array().unwrap();
    assert_eq!(recent.last().unwrap()["event"], "app.mail.thread.opened");
    let images = json["images"].as_array().unwrap();
    assert!(!images.is_empty());
    // Every image holds a frame; the test binary is one of them, by file name only.
    for at in 0..images.len() {
        assert!(
            json["frames"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["image"] == at)
        );
    }
    let exe = std::env::current_exe().unwrap();
    let exe = exe.file_name().unwrap().to_str().unwrap();
    assert!(images.iter().any(|i| i["file"] == exe), "{images:?}");
    assert!(!json.to_string().contains("/home"), "a path went out");
    assert!(stack_allowed(&json));
}

#[test]
fn a_logged_error_counts_by_its_place() {
    let count = Count::LogError {
        place: SourcePlace::of("crates/sync/src/engine.rs", 40).unwrap(),
    };
    assert_eq!(Count::parse(&count.key()), Some(count));
    assert_eq!(Count::parse("log_error|/home/x.rs:1"), None);
}

#[test]
fn every_event_and_property_is_in_the_workers_schema() {
    let schema: Value = serde_json::from_str(SCHEMA).unwrap();
    let events = schema["events"].as_object().unwrap();
    let mut seen = std::collections::BTreeSet::new();
    let mut seen_props = std::collections::BTreeSet::new();
    for event in every_event() {
        let rules = rules_of(&schema, event.name())
            .unwrap_or_else(|| panic!("{} is not in schema.json", event.name()));
        for (key, value) in event.props() {
            let rule = rules
                .get(&key)
                .unwrap_or_else(|| panic!("{}.{key} is not in schema.json", event.name()));
            assert!(
                allowed(rule, &value),
                "{}.{key} = {value} is not allowed",
                event.name()
            );
            seen_props.insert(format!("{}.{key}", event.name()));
        }
        seen.insert(event.name());
    }
    // A property the schema allows but the app never sends is a stale entry.
    for name in events.keys() {
        for key in rules_of(&schema, name).unwrap().keys() {
            assert!(
                seen_props.contains(&format!("{name}.{key}")),
                "schema.json allows {name}.{key}, which the app never sends"
            );
        }
    }
    // And the other way: the schema names no event the app cannot send.
    for name in events.keys() {
        assert!(
            seen.contains(name.as_str()),
            "schema.json lists {name}, which the app never sends"
        );
    }
    let internal = Common {
        internal: true,
        ..common()
    };
    assert_eq!(internal.props()["internal"], true);
    assert!(
        !common().props().contains_key("internal"),
        "a user's install says nothing"
    );
    for (key, value) in internal.props() {
        assert!(
            allowed(&schema["common"][&key], &value),
            "common.{key} = {value}"
        );
    }
    // Each enum's names are exactly the schema's list.
    let list = |event: &str, prop: &str| -> Vec<String> {
        events[event][prop]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect()
    };
    let names = |all: &[&str]| all.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    // Every setting has the Worker's rule for its own.
    let settings = schema["settings"].as_object().unwrap();
    assert_eq!(settings.len(), Setting::ALL.len());
    for &s in Setting::ALL {
        let rule = &settings[s.as_str()];
        match s.rule() {
            Rule::Bool => assert_eq!(rule, "bool", "{}", s.as_str()),
            Rule::Count => assert_eq!(rule, "count", "{}", s.as_str()),
            Rule::Choice(choices) => assert_eq!(rule, &json!(choices), "{}", s.as_str()),
        }
    }
    assert_eq!(
        list("app.sync.completed", "kind"),
        names(&SyncKind::ALL.iter().map(|f| f.as_str()).collect::<Vec<_>>())
    );
    assert_eq!(
        list("app.sync.failed", "kind"),
        names(
            &ErrorKind::ALL
                .iter()
                .map(|f| f.as_str())
                .collect::<Vec<_>>()
        )
    );
}

#[test]
fn setup_names_come_from_the_qml_names() {
    assert_eq!(
        SetupPage::of_step("gmailPassword"),
        Some(SetupPage::GmailPassword)
    );
    assert_eq!(
        SetupPage::of_step("microsoftConfirm"),
        Some(SetupPage::MicrosoftConfirm)
    );
    assert_eq!(SetupPage::of_step("address"), Some(SetupPage::Address));
    assert_eq!(SetupPage::of_step("somewhere"), None);
    assert_eq!(
        SetupReason::of_kind("refusedAdmin"),
        SetupReason::RefusedAdmin
    );
    assert_eq!(SetupReason::of_kind("not_found"), SetupReason::NotFound);
    assert_eq!(SetupReason::of_kind("timedOut"), SetupReason::TimedOut);
    // A kind added to the UI later still counts.
    assert_eq!(SetupReason::of_kind("microsoft"), SetupReason::Other);
}
