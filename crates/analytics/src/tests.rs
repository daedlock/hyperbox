use std::cell::Cell;
use std::collections::VecDeque;
use std::path::Path;
use std::sync::Mutex;

use serde_json::{Map, Value};
use tokio::task::LocalSet;

use super::*;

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
    Command::Count(Count::Feature {
        feature,
        via,
        page: None,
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
        advance(TICK).await;
        let batches = fake.batches();
        assert_eq!(batches.len(), 1);
        assert_eq!(fake.events(), ["account_added", "update", "app_active"]);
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
async fn counts_add_up_and_go_each_minute() {
    let (dir, fake) = (dir(), Fake::default());
    with_service(&dir, &fake, |tx, fake, _dir| async move {
        for _ in 0..3 {
            tx.send(feature(Feature::Reply, Via::Key)).unwrap();
        }
        tx.send(feature(Feature::Reply, Via::Click)).unwrap();
        tx.send(Command::Count(Count::SyncError {
            provider: Provider::Imap,
            kind: ErrorKind::Offline,
        }))
        .unwrap();
        settle().await;
        assert!(fake.batches().is_empty(), "counts wait for the tick");
        set_clock(START + 60_000);
        advance(TICK).await;
        let sent: Vec<Value> = fake
            .batches()
            .iter()
            .flat_map(|b| b["events"].as_array().unwrap().clone())
            .collect();
        let reply: Vec<_> = sent
            .iter()
            .filter(|e| e["props"]["feature"] == "reply")
            .map(|e| (e["props"]["via"].clone(), e["props"]["count"].clone()))
            .collect();
        assert!(reply.contains(&(Value::from("key"), Value::from(3))));
        assert!(reply.contains(&(Value::from("click"), Value::from(1))));
        assert!(
            sent.iter()
                .any(|e| e["event"] == "sync_error" && e["props"]["count"] == 1)
        );
        assert!(
            sent.iter()
                .filter(|e| e["event"] == "feature_used")
                .all(|e| e["at"] == START + 60_000),
            "counts are stamped when they go"
        );
        // The next minute sends only what was counted since.
        tx.send(feature(Feature::Search, Via::Palette)).unwrap();
        tx.send(feature(Feature::Search, Via::Palette)).unwrap();
        advance(TICK).await;
        let batches = fake.batches();
        assert_eq!(batches.len(), 2);
        let last = batches[1]["events"].as_array().unwrap();
        assert_eq!(last.len(), 1);
        assert_eq!(last[0]["props"]["feature"], "search");
        assert_eq!(last[0]["props"]["count"], 2);
        // A minute with nothing to send sends nothing.
        advance(TICK).await;
        assert_eq!(fake.batches().len(), 2);
        set_clock(START);
        quit(&tx).await;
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
        advance(TICK).await;
        assert!(fake.batches().is_empty());
        advance(Duration::from_secs(FIRST_WAIT)).await;
        assert!(fake.batches().is_empty(), "the second try fails too");
        advance(Duration::from_secs(FIRST_WAIT)).await;
        assert!(fake.batches().is_empty(), "the wait doubled");
        advance(Duration::from_secs(FIRST_WAIT)).await;
        assert_eq!(fake.events(), ["account_added", "app_active"]);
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
        advance(TICK).await;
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
            tx.send(feature(Feature::Reply, Via::Key)).unwrap();
            settle().await;
            *got.lock().unwrap() = State::load(&d).id.unwrap_or_default();
            tx.send(Command::Switch(false, Where::Settings)).unwrap();
            settle().await;
            assert_eq!(
                f.events(),
                ["account_added", "feature_used", "analytics_disabled"],
                "the counts so far go with the last batch"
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
            advance(TICK + TICK).await;
            assert_eq!(f.events().len(), 3);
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
        advance(TICK).await;
        assert_eq!(fake.events().len(), 3);
        tx.send(Command::Switch(true, Where::Settings)).unwrap();
        settle().await;
        let events = fake.events();
        assert_eq!(events.last().unwrap(), "analytics_enabled");
        let last = fake.batches().last().unwrap().clone();
        assert_ne!(last["id"], first_id.as_str());
        quit(&tx).await;
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn the_queue_lasts_across_runs_and_old_events_expire() {
    let (dir, fake) = (dir(), Fake::default());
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
        advance(TICK).await;
        assert!(fake.events().contains(&"account_added".to_owned()));
        quit(&tx).await;
    })
    .await;
    // Eight days later an unsent event is gone.
    let mut state = State::load(&dir);
    state.push(Queued {
        event: "account_added".into(),
        at: START + DAY,
        props: Map::new(),
    });
    state.save(&dir).unwrap();
    set_clock(START + 9 * DAY);
    let fake = Fake::default();
    with_service(&dir, &fake, |tx, fake, _dir| async move {
        advance(TICK).await;
        assert_eq!(fake.events(), ["app_active"]);
        quit(&tx).await;
    })
    .await;
    set_clock(START);
}

#[tokio::test(start_paused = true)]
async fn quit_only_saves_and_the_queue_goes_at_the_next_start() {
    let (dir, fake) = (dir(), Fake::default());
    with_service(&dir, &fake, |tx, _fake, _dir| async move {
        tx.send(Command::Record(Event::Hang {
            seconds: 7,
            screen: Some(Screen::Mail),
        }))
        .unwrap();
        tx.send(feature(Feature::Reply, Via::Key)).unwrap();
        quit(&tx).await;
    })
    .await;
    assert!(fake.batches().is_empty(), "a quit sends nothing");
    let state = State::load(&dir);
    assert_eq!(
        state.queue.len(),
        2,
        "the event and the count wait in the file"
    );
    assert!(state.counts.is_empty());
    with_service(&dir, &fake, |tx, fake, _dir| async move {
        advance(TICK).await;
        assert_eq!(fake.events(), ["hang", "feature_used", "app_active"]);
        quit(&tx).await;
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
        Count::Feature {
            feature: Feature::SettingsPage,
            via: Via::Click,
            page: Some(Page::General),
        },
        Count::Feature {
            feature: Feature::Reply,
            via: Via::Key,
            page: None,
        },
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
    assert_eq!(Count::parse("feature|nope|key|"), None);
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
            theme: Some(Theme::System),
            layout: Some(Layout::Classic),
            memory_mb: Some(412),
        }),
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
        },
        Event::Hang {
            seconds: 6,
            screen: Some(Screen::Calendar),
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
                page: Some(Page::About),
                count: 1,
            });
        }
    }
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
            via: Via::Click,
            page: Some(p),
            count: 1,
        });
    }
    all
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
            other => panic!("schema.json names a kind this test does not know: {other}"),
        },
        _ => false,
    }
}

#[test]
fn every_event_and_property_is_in_the_workers_schema() {
    let schema: Value = serde_json::from_str(SCHEMA).unwrap();
    let events = schema["events"].as_object().unwrap();
    let mut seen = std::collections::BTreeSet::new();
    let mut seen_props = std::collections::BTreeSet::new();
    for event in every_event() {
        let rules = events
            .get(event.name())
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
    for (name, rules) in events {
        for key in rules.as_object().unwrap().keys() {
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
    assert_eq!(
        list("feature_used", "feature"),
        names(&Feature::ALL.iter().map(|f| f.as_str()).collect::<Vec<_>>())
    );
    assert_eq!(
        list("sync_done", "kind"),
        names(&SyncKind::ALL.iter().map(|f| f.as_str()).collect::<Vec<_>>())
    );
    assert_eq!(
        list("sync_error", "kind"),
        names(
            &ErrorKind::ALL
                .iter()
                .map(|f| f.as_str())
                .collect::<Vec<_>>()
        )
    );
}
