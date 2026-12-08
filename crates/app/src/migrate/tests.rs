//! The import runner and the exports on a real-mode service in a scratch folder, with the
//! fixtures of `hyperbox-migrate` (example.com only).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use hyperbox_auth::MemorySecrets;
use hyperbox_backends::local;
use hyperbox_core::contract::model::{Account, Flags, ProfileId};
use hyperbox_imap::{ImapSettings, Security, Server};
use hyperbox_migrate::{Item, LocalStore, Os, Position, Roots, RunState};
use serde_json::Value;

use super::export::{Exporter, Format, What};
use super::run::{Importer, Limits, MARGIN, Plan, RunView, SignatureSpec, in_store};
use crate::service::Service;
use crate::service::tests::real_service;

/// The kill point a child test process dies at: `HYPERBOX_TEST_IMPORT_CUT=<point>-<n>`.
const CUT: &str = "HYPERBOX_TEST_IMPORT_CUT";
/// The data folder and the source of a child test process.
const CHILD_DATA: &str = "HYPERBOX_TEST_IMPORT_DATA";
const CHILD_SOURCE: &str = "HYPERBOX_TEST_IMPORT_SOURCE";

pub(super) fn cut_point(point: &str) {
    static PASSED: AtomicUsize = AtomicUsize::new(0);
    let Ok(cut) = std::env::var(CUT) else {
        return;
    };
    let Some((at, n)) = cut.rsplit_once('-') else {
        return;
    };
    if at != point {
        return;
    }
    let passed = PASSED.fetch_add(1, Ordering::SeqCst) + 1;
    if n.parse() == Ok(passed) {
        kill_self();
    }
}

fn kill_self() -> ! {
    let pid = std::process::id().to_string();
    std::process::Command::new("kill")
        .args(["-KILL", &pid])
        .status()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_secs(10));
    unreachable!("SIGKILL ends the process")
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../migrate/tests/fixtures")
        .join(name)
}

/// A real-mode service on `dir` for the rest of the test process (an importer needs a
/// `'static` one, as the app's is).
fn open(dir: &Path) -> &'static Service {
    Box::leak(Box::new(real_service(dir, Arc::new(MemorySecrets::new()))))
}

/// Free space that a test sets; plenty at first.
fn space() -> (Arc<AtomicU64>, super::run::FreeSpace) {
    let free = Arc::new(AtomicU64::new(u64::MAX / 4));
    let read = Arc::clone(&free);
    (
        free,
        Arc::new(move |_: &Path| Ok(read.load(Ordering::SeqCst))),
    )
}

fn importer(service: &'static Service, dir: &Path, batch: usize) -> Importer {
    let (_, free) = space();
    Importer::new(
        service,
        dir,
        free,
        Limits {
            messages: batch,
            ..Limits::default()
        },
    )
}

fn view(importer: &Importer) -> RunView {
    importer.view().borrow().clone()
}

/// The Thunderbird fixture's scan.
fn thunderbird() -> hyperbox_migrate::FoundApp {
    hyperbox_migrate::scan(&Roots::under(&fixture("thunderbird"), Os::Linux))
        .into_iter()
        .next()
        .expect("the Thunderbird profile")
}

/// Each message of the account on this computer in each of its folders (by id), and its flags.
type Snapshot = (
    BTreeSet<(Vec<String>, String)>,
    BTreeMap<String, (bool, bool, bool, bool)>,
);

fn flags(f: Flags) -> (bool, bool, bool, bool) {
    (f.seen, f.starred, f.answered, f.draft)
}

/// What the account on this computer holds: each message in each folder, and its flags.
fn snapshot(s: &Service) -> Snapshot {
    let account = s.block_on(s.local_account(false)).unwrap().unwrap();
    let (mut set, mut all) = (BTreeSet::new(), BTreeMap::new());
    let mut from = None;
    loop {
        let page = s.block_on(s.local_messages(account, from, 7)).unwrap();
        assert!(page.missing.is_empty(), "{:?}", page.missing);
        for m in page.messages {
            let id = local::message_id(&m.raw);
            set.insert((m.folder, id.clone()));
            all.insert(id, flags(m.flags));
        }
        match page.next {
            Some(next) => from = Some(next),
            None => break,
        }
    }
    (set, all)
}

/// What an import of `stores` must give: each message in its folder under the store's name,
/// with the flags of its first copy.
fn expected(stores: &[LocalStore]) -> Snapshot {
    let (mut set, mut all) = (BTreeSet::new(), BTreeMap::new());
    for store in stores {
        for item in hyperbox_migrate::read(store, Position::START) {
            if let Item::Message(m) = item {
                let id = local::message_id(&m.raw);
                set.insert((in_store(store, m.folder), id.clone()));
                all.entry(id).or_insert(flags(m.flags));
            }
        }
    }
    (set, all)
}

/// The message files of the account on this computer, and any other file left there.
fn files(data: &Path) -> (BTreeSet<String>, Vec<String>) {
    let (mut ids, mut other) = (BTreeSet::new(), Vec::new());
    let Ok(dirs) = std::fs::read_dir(data.join("local-mail")) else {
        return (ids, other);
    };
    for dir in dirs.map(Result::unwrap) {
        if !dir.path().is_dir() {
            other.push(dir.file_name().to_string_lossy().into_owned());
            continue;
        }
        for file in std::fs::read_dir(dir.path()).unwrap().map(Result::unwrap) {
            let name = file.file_name().to_string_lossy().into_owned();
            match name.strip_suffix(".eml") {
                Some(id) if !id.starts_with('.') => {
                    ids.insert(id.to_owned());
                }
                _ => other.push(name),
            }
        }
    }
    (ids, other)
}

fn plan_of(app: &str, stores: &[LocalStore]) -> Plan {
    let mut plan = Plan::new(&app.to_lowercase());
    for store in stores {
        plan.mail(app, store.clone(), None).unwrap();
    }
    plan
}

/// An mbox tree of 17 messages in two folders: some read, one message in both folders.
fn mbox_source(dir: &Path) -> LocalStore {
    let message = |n: u32| {
        let status = if n.is_multiple_of(2) {
            "Status: RO\n"
        } else {
            ""
        };
        format!(
            "From lina@example.com Tue Dec  1 10:00:00 2026\nFrom: Lina <lina@example.com>\n\
             To: sam@example.org\nSubject: Note {n}\nMessage-ID: <note-{n}@example.com>\n\
             Date: Tue, 1 Dec 2026 10:00:00 +0000\n{status}\nNote {n}\n\n"
        )
    };
    let inbox: String = (1..=9).map(message).collect();
    let work: String = (10..=16).chain([3]).map(message).collect();
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("Inbox"), inbox).unwrap();
    std::fs::write(dir.join("Work"), work).unwrap();
    let store = LocalStore::from_path(dir).unwrap();
    assert_eq!(store.folders.len(), 2);
    store
}

#[test]
fn the_scan_of_thunderbird_gives_each_account_its_setup_request() {
    let found = thunderbird();
    let mut added = local::account(1);
    added.mail.backend = hyperbox_core::contract::model::MailBackend::GmailRest;
    added.address = "ANA@Example.com".into();
    let apps = super::apps::apps_json(std::slice::from_ref(&found), &[added], &Default::default());
    let app = &apps[0];
    assert_eq!(app["app"], "thunderbird");
    assert_eq!(app["name"], "Thunderbird");
    assert_eq!(app["install"], "native");
    assert_eq!(app["profile"], "default-release");
    assert_eq!(app["id"], super::apps::app_id(&found));
    assert_eq!(app["needsAccess"], false);
    let account = |address: &str| {
        app["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["address"] == address)
            .unwrap_or_else(|| panic!("no {address}: {app}"))
            .clone()
    };

    let ana = account("ana@example.com");
    assert_eq!(ana["kind"], "imap");
    assert_eq!(ana["signIn"], "password");
    assert_eq!(ana["alreadyAdded"], true, "the address in any case");
    assert_eq!(ana["needsCheck"], false);
    let request = &ana["request"];
    assert_eq!(request["address"], "ana@example.com");
    assert_eq!(request["name"], "Ana Lima");
    assert_eq!(request["profile"], "generic");
    let settings: ImapSettings = serde_json::from_value(request["settings"].clone()).unwrap();
    assert_eq!(
        settings,
        ImapSettings {
            imap: Server {
                host: "imap.example.com".into(),
                port: 993,
                security: Security::Tls,
            },
            smtp: Server {
                host: "smtp.example.com".into(),
                port: 587,
                security: Security::StartTls,
            },
            user: "ana@example.com".into(),
            sent_copy: true,
        }
    );

    let pop = account("bruno@example.org");
    assert_eq!(
        (pop["kind"].as_str(), pop["alreadyAdded"].as_bool()),
        (Some("pop"), Some(false))
    );
    assert!(
        pop["request"].is_null(),
        "Hyperbox does not add POP accounts"
    );

    let gmail = account("carla@example.net");
    assert_eq!(gmail["kind"], "google");
    assert_eq!(gmail["signIn"], "oauth");
    assert_eq!(gmail["request"]["profile"], "google");
    assert_eq!(
        gmail["request"]["settings"]["imap"]["host"],
        "imap.gmail.com"
    );
    assert_eq!(gmail["request"]["settings"]["sent_copy"], false);

    let plain = account("dev@example.net");
    assert_eq!(plain["needsCheck"], true);
    assert_eq!(plain["request"]["settings"]["imap"]["security"], "tls");
    assert_eq!(plain["request"]["settings"]["imap"]["port"], 993);

    let local = app["local"].as_array().unwrap();
    assert_eq!(local.len(), 2);
    assert_eq!(local[0]["key"], super::apps::local_key(&found.local[0]));
    assert_ne!(local[0]["key"], local[1]["key"]);
    assert_eq!(local[0]["format"], "maildir");
    assert_eq!(local[1]["label"], "Local Folders");
    assert_eq!(local[1]["format"], "mbox");
    assert_eq!(local[1]["folders"], 7);
    assert_eq!(local[1]["messages"], -1, "not counted yet");
    assert!(local[1]["bytes"].as_u64().unwrap() > 0);
    let counted = [(
        (
            super::apps::app_id(&found),
            super::apps::local_key(&found.local[1]),
        ),
        12,
    )]
    .into_iter()
    .collect();
    let again = super::apps::apps_json(std::slice::from_ref(&found), &[], &counted);
    assert_eq!(again[0]["local"][1]["messages"], 12);
    assert_eq!(again[0]["accounts"][0]["alreadyAdded"], false);

    let signatures = app["signatures"].as_array().unwrap();
    let ana_signature = signatures
        .iter()
        .find(|s| s["address"] == "ana@example.com")
        .unwrap();
    assert_eq!(ana_signature["isHtml"], true);
    assert!(
        ana_signature["key"]
            .as_str()
            .unwrap()
            .starts_with("signature-")
    );
}

#[test]
fn a_run_imports_the_thunderbird_mail_and_a_second_run_adds_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let service = open(dir.path());
    let importer = importer(service, dir.path(), 4);
    let stores = thunderbird().local;
    let want = expected(&stores);
    assert!(want.0.len() >= 8, "{want:?}");

    // The total while it runs: every message the sources hold, deleted ones too.
    let totals = Arc::new(std::sync::Mutex::new(Vec::new()));
    let (seen, watched) = (Arc::clone(&totals), importer.view());
    importer.set_hook(Box::new(move |point| {
        if point == "recorded" {
            seen.lock().unwrap().push(watched.borrow().total);
        }
    }));
    importer.start(plan_of("Thunderbird", &stores)).unwrap();
    importer.wait();
    let first = view(&importer);
    let totals = totals.lock().unwrap().clone();
    assert!(
        !totals.is_empty() && totals.iter().all(|t| *t == first.done),
        "{totals:?} {first:?}"
    );
    assert_eq!(first.state, "done", "{first:?}");
    assert_eq!(first.total, first.done, "{first:?}");
    assert_eq!(first.added as usize, want.1.len());
    assert_eq!(snapshot(service), want);
    assert_eq!(
        files(dir.path()),
        (want.1.keys().cloned().collect(), Vec::new())
    );
    let account = service
        .block_on(service.local_account(false))
        .unwrap()
        .unwrap();
    let folders = service
        .block_on(service.read(move |store| store.folders(account)))
        .unwrap();
    let names: BTreeSet<Vec<String>> = folders
        .iter()
        .filter_map(|f| local::folder_path(&f.remote_id))
        .collect();
    for path in [
        vec!["Local Folders"],
        vec!["Local Folders", "Archives"],
        vec!["Local Folders", "Archives", "2019"],
        vec!["Local Folders", "Inbox"],
    ] {
        let path: Vec<String> = path.into_iter().map(String::from).collect();
        assert!(names.contains(&path), "{path:?} in {names:?}");
    }
    let last = importer.last().borrow().clone();
    assert_eq!(last["app"], "Thunderbird");
    assert_eq!(last["appId"], "thunderbird");
    assert_eq!(last["state"], "done");
    assert_eq!(last["added"], first.added);
    let sources = last["sources"].as_array().unwrap();
    assert_eq!(sources.len(), stores.len());
    for (source, store) in sources.iter().zip(&stores) {
        assert_eq!(source["label"], store.label.as_str());
        assert_eq!(source["state"], "done");
        assert_eq!(source["done"], source["total"], "{source}");
        assert_eq!(source["folders"], store.folders.len());
    }

    importer.start(plan_of("Thunderbird", &stores)).unwrap();
    importer.wait();
    let second = view(&importer);
    assert_eq!(second.state, "done");
    assert_eq!(second.added, 0, "{second:?}");
    assert_eq!(
        second.existing + second.copies,
        first.added + first.existing + first.copies
    );
    assert_eq!(snapshot(service), want);
    assert_ne!(second.id, first.id);
}

/// Each kill point of each batch: the child process runs the import and dies there; a new
/// process starts as the app does (the store's sweep, then `at_start`), the run goes on by
/// itself, and the account ends as after a run that was not cut, with no file left over.
#[test]
fn an_import_killed_at_any_point_goes_on_at_the_next_start_and_ends_as_one_that_was_not() {
    const NAME: &str = "migrate::tests::an_import_killed_at_any_point_goes_on_at_the_next_start_and_ends_as_one_that_was_not";
    const BATCH: usize = 3;
    if let (Some(data), Some(source)) =
        (std::env::var_os(CHILD_DATA), std::env::var_os(CHILD_SOURCE))
    {
        let (data, source) = (PathBuf::from(data), PathBuf::from(source));
        let service = open(&data);
        let importer = importer(service, &data, BATCH);
        let store = LocalStore::from_path(&source).unwrap();
        importer.start(plan_of("Files", &[store])).unwrap();
        importer.wait();
        return;
    }

    let source = tempfile::tempdir().unwrap();
    let store = mbox_source(&source.path().join("Mailbox"));
    let want = expected(std::slice::from_ref(&store));
    assert_eq!(want.1.len(), 16);

    // The run that is not cut, counting its batches.
    let reference = tempfile::tempdir().unwrap();
    let service = open(reference.path());
    let whole = importer(service, reference.path(), BATCH);
    let batches = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&batches);
    whole.set_hook(Box::new(move |point| {
        if point == "read" {
            counted.fetch_add(1, Ordering::SeqCst);
        }
    }));
    whole
        .start(plan_of("Files", std::slice::from_ref(&store)))
        .unwrap();
    whole.wait();
    let reference = view(&whole);
    assert_eq!(reference.state, "done");
    assert_eq!(snapshot(service), want);
    let batches = batches.load(Ordering::SeqCst);
    assert_eq!(batches, 6, "17 messages in batches of 3");

    let cuts =
        (1..=batches).flat_map(|b| ["read", "saved", "recorded"].map(|p| format!("{p}-{b}")));
    for cut in cuts {
        let data = tempfile::tempdir().unwrap();
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", NAME, "--nocapture", "--test-threads=1"])
            .env(CHILD_DATA, data.path())
            .env(CHILD_SOURCE, source.path().join("Mailbox"))
            .env(CUT, &cut)
            .output()
            .unwrap();
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(
            out.status.signal(),
            Some(9),
            "{cut}: {}",
            String::from_utf8_lossy(&out.stderr)
        );

        let service = open(data.path());
        let again = importer(service, data.path(), BATCH);
        again.at_start();
        again.wait();
        let ended = view(&again);
        assert_eq!(ended.state, "done", "{cut}: {ended:?}");
        assert_eq!(
            (ended.added, ended.existing, ended.copies, ended.done),
            (
                reference.added,
                reference.existing,
                reference.copies,
                reference.done
            ),
            "{cut}: the counts"
        );
        assert_eq!(snapshot(service), want, "{cut}");
        assert_eq!(
            files(data.path()),
            (want.1.keys().cloned().collect(), Vec::new()),
            "{cut}: the files"
        );
        service.block_on(service.engine.shutdown());
    }
}

#[test]
fn a_paused_run_waits_and_goes_on_from_its_position() {
    let source = tempfile::tempdir().unwrap();
    let store = mbox_source(&source.path().join("Mailbox"));
    let dir = tempfile::tempdir().unwrap();
    let service = open(dir.path());
    let importer = importer(service, dir.path(), 2);
    let pausing = importer.clone();
    importer.set_hook(Box::new(move |point| {
        if point == "recorded" {
            pausing.pause();
        }
    }));
    importer
        .start(plan_of("Files", std::slice::from_ref(&store)))
        .unwrap();
    importer.wait();
    let paused = view(&importer);
    assert_eq!((paused.state, paused.reason), ("paused", ""), "{paused:?}");
    assert_eq!(paused.done, 2, "it stops after its first batch");
    assert_eq!(paused.total, 17);
    assert_eq!(snapshot(service).1.len(), 2);
    // A new start waits for the paused run.
    assert!(
        importer
            .start(plan_of("Files", std::slice::from_ref(&store)))
            .is_err()
    );

    // A restart shows the paused run and does not go on by itself.
    let later = super::run::Importer::new(service, dir.path(), space().1, Limits::default());
    later.at_start();
    later.wait();
    assert_eq!(view(&later).state, "paused");
    assert_eq!(snapshot(service).1.len(), 2);

    importer.set_hook(Box::new(|_| {}));
    importer.resume();
    importer.wait();
    let done = view(&importer);
    assert_eq!(done.state, "done", "{done:?}");
    assert_eq!((done.done, done.added), (17, 16));
    assert_eq!(snapshot(service), expected(&[store]));
}

#[test]
fn a_cancelled_run_keeps_what_it_imported() {
    let source = tempfile::tempdir().unwrap();
    let store = mbox_source(&source.path().join("Mailbox"));
    let dir = tempfile::tempdir().unwrap();
    let service = open(dir.path());
    let importer = importer(service, dir.path(), 5);
    let cancelling = importer.clone();
    importer.set_hook(Box::new(move |point| {
        if point == "recorded" {
            cancelling.cancel();
        }
    }));
    importer
        .start(plan_of("Files", std::slice::from_ref(&store)))
        .unwrap();
    importer.wait();
    let cancelled = view(&importer);
    assert_eq!(cancelled.state, "cancelled", "{cancelled:?}");
    assert_eq!(snapshot(service).1.len(), 5);
    assert!(cancelled.finished_at > 0);
    let state = RunState::open(&dir.path().join("import.sqlite")).unwrap();
    assert_eq!(state.unfinished().unwrap(), None);
    assert_eq!(importer.last().borrow()["added"], 5);
}

#[test]
fn a_full_disk_stops_a_run_before_it_starts_or_pauses_it_with_nothing_lost() {
    let source = tempfile::tempdir().unwrap();
    let store = mbox_source(&source.path().join("Mailbox"));
    let dir = tempfile::tempdir().unwrap();
    let service = open(dir.path());
    let (free, space) = space();
    let importer = Importer::new(
        service,
        dir.path(),
        space,
        Limits {
            messages: 3,
            ..Limits::default()
        },
    );

    // Too little space: the run does not start.
    free.store(MARGIN, Ordering::SeqCst);
    assert!(
        importer
            .start(plan_of("Files", std::slice::from_ref(&store)))
            .is_err()
    );
    let refused = view(&importer);
    assert_eq!((refused.state, refused.reason), ("idle", "disk"));
    assert!(refused.bytes_needed > MARGIN, "{refused:?}");
    let state = RunState::open(&dir.path().join("import.sqlite")).unwrap();
    assert_eq!(state.unfinished().unwrap(), None);

    // The disk fills after the second batch: the run pauses there.
    free.store(u64::MAX / 4, Ordering::SeqCst);
    let filling = Arc::clone(&free);
    let batches = AtomicUsize::new(0);
    importer.set_hook(Box::new(move |point| {
        if point == "recorded" && batches.fetch_add(1, Ordering::SeqCst) == 1 {
            filling.store(MARGIN - 1, Ordering::SeqCst);
        }
    }));
    importer
        .start(plan_of("Files", std::slice::from_ref(&store)))
        .unwrap();
    importer.wait();
    let paused = view(&importer);
    assert_eq!(
        (paused.state, paused.reason),
        ("paused", "disk"),
        "{paused:?}"
    );
    assert!(!paused.message.is_empty());
    assert_eq!(paused.done, 6);
    let kept = snapshot(service);
    assert_eq!(kept.1.len(), 6);
    assert_eq!(
        files(dir.path()),
        (kept.1.keys().cloned().collect(), Vec::new())
    );

    // Still full: Continue pauses again at once, with nothing more.
    importer.resume();
    importer.wait();
    assert_eq!(view(&importer).reason, "disk");
    assert_eq!(snapshot(service), kept);

    free.store(u64::MAX / 4, Ordering::SeqCst);
    importer.resume();
    importer.wait();
    assert_eq!(view(&importer).state, "done");
    assert_eq!(snapshot(service), expected(&[store]));
}

#[test]
fn the_bytes_of_messages_that_do_not_import_are_kept() {
    let source = tempfile::tempdir().unwrap();
    let folder = source.path().join("Saved");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("1.eml"),
        "From: Lina <lina@example.com>\r\nSubject: Kept\r\nMessage-ID: <kept@example.com>\r\n\
         Date: Tue, 1 Dec 2026 10:00:00 +0000\r\n\r\nKept\r\n",
    )
    .unwrap();
    let garbage = b"\x00\x01 this is no mail at all \xff\xfe".to_vec();
    std::fs::write(folder.join("2.eml"), &garbage).unwrap();
    let store = LocalStore::from_path(&folder).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let service = open(dir.path());
    let importer = importer(service, dir.path(), 500);
    importer.start(plan_of("Files", &[store])).unwrap();
    importer.wait();
    let done = view(&importer);
    assert_eq!(
        (done.state, done.added, done.problems),
        ("done", 1, 1),
        "{done:?}"
    );

    let state = RunState::open(&dir.path().join("import.sqlite")).unwrap();
    let run = state.last_finished().unwrap().unwrap();
    let problems = state.problems(run.id).unwrap();
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].reason, "It is not a mail message.");
    let kept = PathBuf::from(problems[0].file.as_ref().unwrap());
    assert!(kept.starts_with(super::run::problems_folder(dir.path(), Some(run.id.0))));
    assert_eq!(std::fs::read(&kept).unwrap(), garbage);
    let last = importer.last().borrow().clone();
    assert_eq!(last["problems"], 1);
    assert_eq!(
        last["problemsPath"],
        super::run::file_url(&super::run::problems_folder(dir.path(), Some(run.id.0)))
    );
}

#[test]
fn signatures_go_to_the_accounts_with_their_address() {
    let dir = tempfile::tempdir().unwrap();
    let service = open(dir.path());
    let refused = Server {
        host: "127.0.0.1".into(),
        port: 1,
        security: Security::Tls,
    };
    let settings = ImapSettings {
        imap: refused.clone(),
        smtp: refused,
        user: "ana@example.com".into(),
        sent_copy: true,
    };
    let ana = service
        .block_on(service.add_imap_account(
            "ana@example.com",
            "Ana",
            ProfileId::Generic,
            settings,
            "app-password".into(),
            None,
            None,
        ))
        .unwrap();
    let signatures: Vec<SignatureSpec> = thunderbird().signatures.iter().map(Into::into).collect();
    assert!(signatures.len() >= 2);
    let plan = || {
        let mut plan = Plan::new("thunderbird");
        plan.signatures("Thunderbird", signatures.clone()).unwrap();
        plan
    };
    let importer = importer(service, dir.path(), 500);
    importer.start(plan()).unwrap();
    importer.wait();
    let done = view(&importer);
    assert_eq!(done.state, "done", "{done:?}");
    assert_eq!(done.signatures.added, 1);
    assert_eq!(
        done.signatures.skipped,
        signatures.len() as u64 - 1,
        "no account has them"
    );
    assert_eq!(done.added, 0, "no mail");
    assert_eq!(
        service.block_on(service.local_account(false)).unwrap(),
        None,
        "a run with no mail makes no account on this computer"
    );

    let account: Account = service.account(ana.id).unwrap();
    let stored = crate::compose::sender::stored_signature(&account, "ana@example.com")
        .unwrap()
        .clone();
    let sig = hyperbox_signature::Signature::from_stored(&stored).unwrap();
    assert_eq!(sig.design, hyperbox_signature::Design::Custom);
    assert!(sig.html.contains("Ana Lima"), "{}", sig.html);
    let sending = crate::compose::sender::sending(&stored).unwrap();
    assert!(sending.text.contains("Example \"Co\""), "{}", sending.text);

    importer.start(plan()).unwrap();
    importer.wait();
    let again = view(&importer);
    assert_eq!((again.signatures.added, again.signatures.existing), (0, 1));
}

#[test]
fn a_text_signature_becomes_html_lines_without_its_dash_line() {
    let stored = super::run::stored_signature(&SignatureSpec {
        address: "bruno@example.org".into(),
        body: "-- \nBruno <Costa>\nsent from home".into(),
        is_html: false,
    })
    .unwrap();
    let html = stored[crate::compose::sender::MAIL_HTML].as_str().unwrap();
    assert!(
        html.contains("Bruno &lt;Costa&gt;<br>sent from home"),
        "{html}"
    );
    assert!(!html.contains("-- "));
    assert!(
        super::run::stored_signature(&SignatureSpec {
            address: "bruno@example.org".into(),
            body: "   ".into(),
            is_html: false,
        })
        .is_none()
    );
}

/// Imports the Thunderbird fixture's Local Folders into a new service.
fn imported() -> (tempfile::TempDir, &'static Service, LocalStore) {
    let dir = tempfile::tempdir().unwrap();
    let service = open(dir.path());
    let store = thunderbird()
        .local
        .into_iter()
        .find(|s| s.label == "Local Folders")
        .unwrap();
    let importer = importer(service, dir.path(), 500);
    importer
        .start(plan_of("Thunderbird", std::slice::from_ref(&store)))
        .unwrap();
    importer.wait();
    assert_eq!(view(&importer).state, "done");
    (dir, service, store)
}

fn exporter(service: &'static Service) -> Exporter {
    Exporter {
        service,
        free: space().1,
        today: "2026-12-08".into(),
    }
}

/// Each message of an export, read back with `hyperbox-migrate`: its folder, its bytes (with a
/// line break at the end, which mbox adds) and its flags.
/// Each message as `read_back` and `held` give it: its folder, its id, its flags.
type Exported = BTreeSet<(String, String, (bool, bool, bool, bool))>;

fn read_back(path: &Path) -> Exported {
    let store = LocalStore::from_path(path).unwrap();
    hyperbox_migrate::read(&store, Position::START)
        .map(|item| match item {
            Item::Message(m) => (m.folder.join("/"), with_end(&m.raw), flags(m.flags)),
            other => panic!("{other:?}"),
        })
        .collect()
}

fn with_end(raw: &[u8]) -> String {
    let mut bytes = local::normalize(raw).into_owned();
    if !bytes.ends_with(b"\n") {
        bytes.extend_from_slice(b"\r\n");
    }
    local::message_id(&bytes)
}

/// What the account on this computer holds, as `read_back` gives it; `rename` maps a folder
/// name as the format writes it.
fn held(service: &Service, rename: &dyn Fn(String) -> String) -> Exported {
    let account = service
        .block_on(service.local_account(false))
        .unwrap()
        .unwrap();
    let page = service
        .block_on(service.local_messages(account, None, 1000))
        .unwrap();
    page.messages
        .iter()
        .map(|m| (rename(m.folder.join("/")), with_end(&m.raw), flags(m.flags)))
        .collect()
}

#[test]
fn an_export_reads_back_as_the_same_messages_folders_and_flags() {
    let (_dir, service, _) = imported();
    let into = tempfile::tempdir().unwrap();
    let exporter = exporter(service);

    let mbox = exporter
        .export(What::Mail(Format::Mbox), into.path())
        .unwrap();
    assert_eq!(mbox.path, into.path().join("Hyperbox mail 2026-12-08"));
    assert!(mbox.missing.is_empty());
    let all = held(service, &|f| f);
    assert_eq!(mbox.count, all.len());
    assert!(mbox.path.join("Local Folders.sbd/Inbox").is_file());
    assert_eq!(read_back(&mbox.path), all);

    // Maildir and .eml keep every byte; their folder names have no "/".
    let flat = |f: String| f.replace("Ki/ds", "Ki_ds");
    let maildir = exporter
        .export(What::Mail(Format::Maildir), into.path())
        .unwrap();
    assert_eq!(maildir.path, into.path().join("Hyperbox mail 2026-12-08 2"));
    assert_eq!(read_back(&maildir.path), held(service, &flat));
    let eml = exporter
        .export(What::Mail(Format::Eml), into.path())
        .unwrap();
    assert_eq!(eml.path, into.path().join("Hyperbox mail 2026-12-08 3"));
    assert_eq!(read_back(&eml.path), held(service, &flat));
}

#[test]
fn an_export_of_people_and_accounts_holds_cards_and_no_secret() {
    let (_dir, service, _) = imported();
    let into = tempfile::tempdir().unwrap();
    let exporter = exporter(service);
    let people = exporter.export(What::People, into.path()).unwrap();
    assert_eq!(people.path, into.path().join("People you mail.vcf"));
    let text = std::fs::read_to_string(&people.path).unwrap();
    assert!(people.count > 0, "{text}");
    assert_eq!(text.matches("BEGIN:VCARD\r\n").count(), people.count);
    assert_eq!(text.matches("END:VCARD\r\n").count(), people.count);
    assert_eq!(
        text.matches("\r\nEMAIL;TYPE=INTERNET:").count(),
        people.count
    );
    assert!(text.contains("example."), "{text}");
    let again = exporter.export(What::People, into.path()).unwrap();
    assert_eq!(again.path, into.path().join("People you mail 2.vcf"));

    let accounts = exporter.export(What::Accounts, into.path()).unwrap();
    let text = std::fs::read_to_string(&accounts.path).unwrap();
    assert_eq!(accounts.count, 1, "the account on this computer");
    assert!(text.contains("on this computer"), "{text}");
    assert!(!text.to_lowercase().contains("password:"), "{text}");
}

#[test]
fn an_export_of_the_calendars_writes_one_ics_file_each_that_parses() {
    let demo = crate::service::service();
    assert!(demo.is_demo());
    let into = tempfile::tempdir().unwrap();
    let exported = exporter(demo).export(What::Calendars, into.path()).unwrap();
    assert_eq!(
        exported.path,
        into.path().join("Hyperbox calendars 2026-12-08")
    );
    let files: Vec<PathBuf> = std::fs::read_dir(&exported.path)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert!(!files.is_empty());
    let mut events = 0;
    for file in &files {
        assert_eq!(file.extension().unwrap(), "ics");
        let text = std::fs::read_to_string(file).unwrap();
        hyperbox_ical::parse(text.as_bytes(), "UTC")
            .unwrap_or_else(|e| panic!("{}: {e:?}\n{text}", file.display()));
        events += text.matches("BEGIN:VEVENT").count();
    }
    assert!(events > 0);
    assert!(exported.count > 0);
}

#[test]
fn export_everything_writes_the_readme_layout_in_a_new_folder() {
    let (_dir, service, _) = imported();
    let into = tempfile::tempdir().unwrap();
    let exporter = exporter(service);
    let all = exporter.export(What::Everything, into.path()).unwrap();
    assert_eq!(all.path, into.path().join("Hyperbox export 2026-12-08"));
    use hyperbox_migrate::layout;
    assert!(
        all.path
            .join(layout::MAIL)
            .join("Local Folders.sbd/Inbox")
            .is_file()
    );
    assert!(all.path.join(layout::CALENDARS).is_dir());
    for file in [layout::PEOPLE, layout::ACCOUNTS, layout::README] {
        assert!(all.path.join(file).is_file(), "{file}");
    }
    let readme = std::fs::read_to_string(all.path.join(layout::README)).unwrap();
    assert!(readme.contains(layout::MAIL), "{readme}");
    let names: BTreeSet<String> = std::fs::read_dir(&all.path)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        names.iter().all(|n| !n.starts_with('.')),
        "no temporary file: {names:?}"
    );
    let second = exporter.export(What::Everything, into.path()).unwrap();
    assert_eq!(
        second.path,
        into.path().join("Hyperbox export 2026-12-08 2")
    );
}

#[test]
fn an_export_into_a_folder_it_cannot_write_fails_with_nothing_left() {
    use std::os::unix::fs::PermissionsExt;
    let (_dir, service, _) = imported();
    let into = tempfile::tempdir().unwrap();
    std::fs::set_permissions(into.path(), std::fs::Permissions::from_mode(0o500)).unwrap();
    let exporter = exporter(service);
    for what in [What::Mail(Format::Mbox), What::People, What::Everything] {
        let error = exporter.export(what, into.path()).unwrap_err();
        assert!(error.contains("cannot write"), "{error}");
    }
    assert_eq!(std::fs::read_dir(into.path()).unwrap().count(), 0);
    std::fs::set_permissions(into.path(), std::fs::Permissions::from_mode(0o700)).unwrap();

    let file = into.path().join("a file");
    std::fs::write(&file, "x").unwrap();
    assert!(
        exporter
            .export(What::People, &file)
            .unwrap_err()
            .contains("not a folder")
    );
    let (state, answer) = super::exported_json("people", &Err("Pick a folder.".into()));
    assert_eq!(
        (state["state"].as_str(), answer["ok"].as_bool()),
        (Some("failed"), Some(false))
    );
}

#[test]
fn a_mail_export_with_no_mail_on_this_computer_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let service = open(dir.path());
    let into = tempfile::tempdir().unwrap();
    let error = exporter(service)
        .export(What::Mail(Format::Mbox), into.path())
        .unwrap_err();
    assert!(error.contains("no mail on this computer"), "{error}");
    assert_eq!(std::fs::read_dir(into.path()).unwrap().count(), 0);
}

#[test]
fn a_mail_export_that_does_not_fit_the_disk_does_not_start() {
    let (_dir, service, _) = imported();
    let into = tempfile::tempdir().unwrap();
    let full = Exporter {
        service,
        free: Arc::new(|_: &Path| Ok(10)),
        today: "2026-12-08".into(),
    };
    let error = full
        .export(What::Mail(Format::Mbox), into.path())
        .unwrap_err();
    assert!(error.contains("needs"), "{error}");
    assert_eq!(std::fs::read_dir(into.path()).unwrap().count(), 0);
}

#[test]
fn inspect_names_the_format_or_says_what_to_do() {
    let dir = tempfile::tempdir().unwrap();
    let pst = dir.path().join("archive.pst");
    std::fs::write(&pst, b"!BDN\x00\x00 not read").unwrap();
    let url = super::run::file_url(&pst);
    let (answer, store) = super::inspect_json(&url);
    assert!(store.is_none());
    assert_eq!(answer["ok"], false);
    assert_eq!(answer["unsupported"], "pst");
    assert_eq!(answer["url"], url.as_str());
    assert!(
        answer["hint"].as_str().unwrap().contains("readpst"),
        "{answer}"
    );

    let mbox =
        fixture("thunderbird/.thunderbird/abcd1234.default-release/Mail/Local Folders/Inbox");
    let (answer, store) = super::inspect_json(&super::run::file_url(&mbox));
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(
        (answer["format"].as_str(), answer["folders"].as_u64()),
        (Some("mbox"), Some(1))
    );
    assert!(store.is_some());

    let (answer, _) = super::inspect_json("https://example.com/mail.mbox");
    assert_eq!(answer["ok"], false);
    let (answer, _) = super::inspect_json(&super::run::file_url(&dir.path().join("gone")));
    assert_eq!(
        (answer["ok"].as_bool(), answer["unsupported"].as_str()),
        (Some(false), Some(""))
    );
}

#[test]
fn a_path_comes_from_a_file_url_or_an_absolute_path_only() {
    assert_eq!(
        super::local_path("file:///home/a%20b/Mail"),
        Some(PathBuf::from("/home/a b/Mail"))
    );
    assert_eq!(super::local_path("/home/x"), Some(PathBuf::from("/home/x")));
    assert_eq!(super::local_path("relative/x"), None);
    assert_eq!(super::local_path("smb://host/share"), None);
}

#[test]
fn enough_space_keeps_ten_percent_and_the_margin() {
    assert!(super::run::enough(1000, 1100 + MARGIN));
    assert!(!super::run::enough(1000, 1099 + MARGIN));
    assert!(!super::run::enough(u64::MAX, u64::MAX));
}

#[test]
fn a_view_serializes_with_the_names_qml_reads() {
    let view = RunView {
        state: "running",
        bytes_needed: 5,
        ..RunView::default()
    };
    let json: Value = serde_json::to_value(&view).unwrap();
    for key in [
        "state",
        "reason",
        "message",
        "label",
        "done",
        "total",
        "added",
        "existing",
        "copies",
        "problems",
        "bytesNeeded",
        "startedAt",
        "finishedAt",
        "resumedAt",
        "resumedDone",
        "stopping",
        "appId",
        "id",
        "signatures",
        "sources",
    ] {
        assert!(json.get(key).is_some(), "{key}: {json}");
    }
}

/// Counts the hook's calls at `point`, and does `act` at the `n`-th one.
fn at(
    point: &'static str,
    n: usize,
    act: impl Fn() + Send + 'static,
) -> (Arc<AtomicUsize>, super::run::Hook) {
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&calls);
    let hook = Box::new(move |p: &str| {
        if p == point && seen.fetch_add(1, Ordering::SeqCst) + 1 == n {
            act();
        }
    });
    (calls, hook)
}

#[test]
fn a_store_whose_names_are_not_utf8_imports_whole() {
    use std::os::unix::ffi::OsStringExt;
    let source = tempfile::tempdir().unwrap();
    let root = source
        .path()
        .join(std::ffi::OsString::from_vec(b"Archiv f\xfcr 2019".to_vec()));
    let store = mbox_source(&root);
    let dir = tempfile::tempdir().unwrap();
    let service = open(dir.path());
    let importer = importer(service, dir.path(), 4);
    importer
        .start(plan_of("Files", std::slice::from_ref(&store)))
        .unwrap();
    importer.wait();
    let done = view(&importer);
    assert_eq!((done.state, done.reason), ("done", ""), "{done:?}");
    assert_eq!(snapshot(service), expected(&[store]));
}

#[test]
fn each_source_is_counted_once_and_a_continue_counts_nothing_again() {
    let source = tempfile::tempdir().unwrap();
    let first = mbox_source(&source.path().join("One"));
    let second = mbox_source(&source.path().join("Two"));
    let dir = tempfile::tempdir().unwrap();
    let service = open(dir.path());
    let importer = importer(service, dir.path(), 3);
    let counts = Arc::new(AtomicUsize::new(0));
    let resumed = Arc::new(std::sync::Mutex::new(Vec::new()));
    let (seen, pausing, watched) = (Arc::clone(&counts), importer.clone(), importer.view());
    let shown = Arc::clone(&resumed);
    let recorded = AtomicUsize::new(0);
    importer.set_hook(Box::new(move |point| match point {
        "counted" => {
            seen.fetch_add(1, Ordering::SeqCst);
        }
        "recorded" => {
            let view = watched.borrow();
            shown.lock().unwrap().push((view.resumed_done, view.resumed_at > 0));
            if recorded.fetch_add(1, Ordering::SeqCst) == 0 {
                pausing.pause();
            }
        }
        _ => {}
    }));
    importer
        .start(plan_of("Files", &[first.clone(), second.clone()]))
        .unwrap();
    importer.wait();
    let paused = view(&importer);
    assert_eq!(paused.state, "paused", "{paused:?}");
    assert_eq!(counts.load(Ordering::SeqCst), 2, "each source once");
    assert_eq!(paused.total, 34);
    assert_eq!(
        paused
            .sources
            .iter()
            .map(|s| (s.state, s.total, s.folder, s.folders))
            .collect::<Vec<_>>(),
        [("current", 17, 1, 2), ("waiting", 17, 1, 2)]
    );

    importer.resume();
    importer.wait();
    let done = view(&importer);
    assert_eq!((done.state, done.done, done.total), ("done", 34, 34), "{done:?}");
    assert_eq!(counts.load(Ordering::SeqCst), 2, "a Continue counts nothing again");
    // The time left comes from what the run did since it went on.
    assert_eq!(resumed.lock().unwrap()[..2], [(0, true), (3, true)]);

    // A source that the scan counted is not counted again.
    let mut plan = Plan::new("files");
    plan.mail("Files", first, Some(17)).unwrap();
    importer.start(plan).unwrap();
    importer.wait();
    assert_eq!(view(&importer).state, "done");
    assert_eq!(counts.load(Ordering::SeqCst), 2);
}

#[test]
fn a_store_that_goes_during_a_run_pauses_it_with_nothing_lost_and_the_reason_kept() {
    let source = tempfile::tempdir().unwrap();
    let store = mbox_source(&source.path().join("Mailbox"));
    let (here, away) = (
        source.path().join("Mailbox"),
        source.path().join("Mailbox.away"),
    );
    let dir = tempfile::tempdir().unwrap();
    let service = open(dir.path());
    let importer = importer(service, dir.path(), 3);
    let (from, to) = (here.clone(), away.clone());
    let (_, hook) = at("recorded", 1, move || std::fs::rename(&from, &to).unwrap());
    importer.set_hook(hook);
    importer
        .start(plan_of("Files", std::slice::from_ref(&store)))
        .unwrap();
    importer.wait();
    let paused = view(&importer);
    assert_eq!((paused.state, paused.reason), ("paused", "error"), "{paused:?}");
    assert!(paused.message.contains("Connect the disk"), "{paused:?}");
    // The open Inbox reads to its end; the Work folder is gone with the store.
    assert_eq!((paused.problems, paused.done), (0, 9), "{paused:?}");

    // After a restart the pause shows why, and a run whose store is still gone does not go on.
    let later = Importer::new(service, dir.path(), space().1, Limits::default());
    later.at_start();
    later.wait();
    let shown = view(&later);
    assert_eq!(
        (shown.state, shown.reason, shown.message.as_str(), shown.total),
        ("paused", "error", paused.message.as_str(), 17)
    );
    later.resume();
    later.wait();
    assert_eq!(view(&later).reason, "error");
    assert_eq!(snapshot(service).1.len(), 9);

    std::fs::rename(&away, &here).unwrap();
    importer.set_hook(Box::new(|_| {}));
    importer.resume();
    importer.wait();
    let done = view(&importer);
    assert_eq!((done.state, done.problems), ("done", 0), "{done:?}");
    assert_eq!(snapshot(service), expected(&[store]));
}

#[test]
fn a_panic_in_a_run_pauses_it_and_pause_cancel_and_start_work_again() {
    let source = tempfile::tempdir().unwrap();
    let store = mbox_source(&source.path().join("Mailbox"));
    let dir = tempfile::tempdir().unwrap();
    let service = open(dir.path());
    let importer = importer(service, dir.path(), 3);
    let (_, hook) = at("read", 2, || panic!("a reader bug"));
    importer.set_hook(hook);
    importer
        .start(plan_of("Files", std::slice::from_ref(&store)))
        .unwrap();
    importer.wait();
    let paused = view(&importer);
    assert_eq!((paused.state, paused.reason), ("paused", "error"), "{paused:?}");
    assert!(!importer.driving());
    let refused = importer
        .start(plan_of("Files", std::slice::from_ref(&store)))
        .unwrap_err();
    assert!(refused.contains("paused"), "{refused}");

    importer.set_hook(Box::new(|_| {}));
    importer.resume();
    importer.wait();
    assert_eq!(view(&importer).state, "done");
    assert_eq!(snapshot(service), expected(&[store]));
}

#[test]
fn a_run_that_ended_the_app_after_it_went_on_by_itself_waits_for_continue() {
    let source = tempfile::tempdir().unwrap();
    let store = mbox_source(&source.path().join("Mailbox"));
    let dir = tempfile::tempdir().unwrap();
    let service = open(dir.path());
    {
        let mut state = RunState::open(&dir.path().join("import.sqlite")).unwrap();
        let spec = super::run::MailSpec {
            app: "Files".into(),
            store: store.clone(),
        };
        let run = state
            .start(
                "files",
                &[hyperbox_migrate::NewSource {
                    kind: "mail".into(),
                    label: store.label.clone(),
                    spec: serde_json::to_string(&spec).unwrap(),
                    total: None,
                }],
            )
            .unwrap();
        // A start went on with it, and the app ended before its first batch.
        assert_eq!(state.resumed_by_itself(run).unwrap(), 1);
    }
    let importer = importer(service, dir.path(), 3);
    importer.at_start();
    importer.wait();
    let waiting = view(&importer);
    assert_eq!(
        (waiting.state, waiting.reason, waiting.app_id.as_str()),
        ("paused", "error", "files"),
        "{waiting:?}"
    );
    assert!(waiting.message.contains("Continue"), "{waiting:?}");
    assert_eq!(service.block_on(service.local_account(false)).unwrap(), None);

    importer.resume();
    importer.wait();
    assert_eq!(view(&importer).state, "done");
    assert_eq!(snapshot(service), expected(&[store]));
}

#[test]
fn the_account_on_this_computer_stays_while_an_import_into_it_is_not_finished() {
    let source = tempfile::tempdir().unwrap();
    let store = mbox_source(&source.path().join("Mailbox"));
    let dir = tempfile::tempdir().unwrap();
    let service = open(dir.path());
    let importer = importer(service, dir.path(), 3);
    let refused = Arc::new(std::sync::Mutex::new(None));
    let (answer, pausing) = (Arc::clone(&refused), importer.clone());
    let (_, hook) = at("recorded", 1, move || {
        let local = service
            .block_on(service.local_account(false))
            .unwrap()
            .unwrap();
        *answer.lock().unwrap() = Some(service.block_on(service.remove_account(local)));
        pausing.pause();
    });
    importer.set_hook(hook);
    importer
        .start(plan_of("Files", std::slice::from_ref(&store)))
        .unwrap();
    importer.wait();
    let while_running = refused.lock().unwrap().take().unwrap();
    assert!(
        matches!(&while_running, Err(hyperbox_core::contract::Error::Rejected(m)) if m.contains("Cancel the import")),
        "{while_running:?}"
    );
    assert_eq!(view(&importer).state, "paused");
    let local = service
        .block_on(service.local_account(false))
        .unwrap()
        .unwrap();
    assert!(service.block_on(service.remove_account(local)).is_err());

    importer.cancel();
    assert_eq!(view(&importer).state, "cancelled");
    service.block_on(service.remove_account(local)).unwrap();
    assert_eq!(service.block_on(service.local_account(false)).unwrap(), None);
}

#[test]
fn an_account_removed_during_a_run_ends_it_and_makes_no_new_one() {
    let source = tempfile::tempdir().unwrap();
    let store = mbox_source(&source.path().join("Mailbox"));
    let dir = tempfile::tempdir().unwrap();
    let service = open(dir.path());
    let importer = importer(service, dir.path(), 3);
    let (_, hook) = at("read", 2, move || {
        let local = service
            .block_on(service.local_account(false))
            .unwrap()
            .unwrap();
        crate::service::tests::remove_after_import_check(service, local);
    });
    importer.set_hook(hook);
    importer
        .start(plan_of("Files", std::slice::from_ref(&store)))
        .unwrap();
    importer.wait();
    let ended = view(&importer);
    assert_eq!(
        (ended.state, ended.reason),
        ("cancelled", "error"),
        "{ended:?}"
    );
    assert!(ended.message.contains("removed"), "{ended:?}");
    importer.resume();
    importer.wait();
    assert_eq!(view(&importer).state, "cancelled");
    assert_eq!(service.block_on(service.local_account(false)).unwrap(), None);
}

#[test]
fn a_continue_or_cancel_while_a_run_stops_is_never_lost() {
    let source = tempfile::tempdir().unwrap();
    let store = mbox_source(&source.path().join("Mailbox"));

    // Pause, then Continue while the batch still runs: the run goes on.
    let dir = tempfile::tempdir().unwrap();
    let service = open(dir.path());
    let importer = self::importer(service, dir.path(), 3);
    let (clicks, watched) = (importer.clone(), importer.view());
    let stopping = Arc::new(std::sync::Mutex::new(Vec::new()));
    let shown = Arc::clone(&stopping);
    let (_, hook) = at("read", 1, move || {
        clicks.pause();
        shown.lock().unwrap().push(watched.borrow().stopping);
        clicks.resume();
        shown.lock().unwrap().push(watched.borrow().stopping);
    });
    importer.set_hook(hook);
    importer
        .start(plan_of("Files", std::slice::from_ref(&store)))
        .unwrap();
    importer.wait();
    assert_eq!(view(&importer).state, "done", "{:?}", view(&importer));
    assert_eq!(*stopping.lock().unwrap(), ["pause", ""]);

    // Continue after the run paused, before its thread ended: the run goes on.
    let dir = tempfile::tempdir().unwrap();
    let service = open(dir.path());
    let importer = self::importer(service, dir.path(), 3);
    let clicks = importer.clone();
    let pausing = importer.clone();
    let recorded = AtomicUsize::new(0);
    let stopped = AtomicUsize::new(0);
    importer.set_hook(Box::new(move |point| match point {
        "recorded" if recorded.fetch_add(1, Ordering::SeqCst) == 0 => pausing.pause(),
        "stopped" if stopped.fetch_add(1, Ordering::SeqCst) == 0 => clicks.resume(),
        _ => {}
    }));
    importer
        .start(plan_of("Files", std::slice::from_ref(&store)))
        .unwrap();
    importer.wait();
    assert_eq!(view(&importer).state, "done", "{:?}", view(&importer));
    assert_eq!(snapshot(service), expected(std::slice::from_ref(&store)));

    // Cancel after the run paused, before its thread ended: the run ends.
    let dir = tempfile::tempdir().unwrap();
    let service = open(dir.path());
    let importer = self::importer(service, dir.path(), 3);
    let clicks = importer.clone();
    let pausing = importer.clone();
    let recorded = AtomicUsize::new(0);
    importer.set_hook(Box::new(move |point| match point {
        "recorded" if recorded.fetch_add(1, Ordering::SeqCst) == 0 => pausing.pause(),
        "stopped" => clicks.cancel(),
        _ => {}
    }));
    importer
        .start(plan_of("Files", std::slice::from_ref(&store)))
        .unwrap();
    importer.wait();
    assert_eq!(view(&importer).state, "cancelled", "{:?}", view(&importer));
    let state = RunState::open(&dir.path().join("import.sqlite")).unwrap();
    assert_eq!(state.unfinished().unwrap(), None);
}

#[test]
fn a_batch_that_fails_on_a_full_disk_pauses_with_its_files_rolled_back() {
    use std::os::unix::fs::PermissionsExt;
    let source = tempfile::tempdir().unwrap();
    let store = mbox_source(&source.path().join("Mailbox"));
    let dir = tempfile::tempdir().unwrap();
    let service = open(dir.path());
    let (free, space) = space();
    let importer = Importer::new(
        service,
        dir.path(),
        space,
        Limits {
            messages: 3,
            ..Limits::default()
        },
    );
    let mail = dir.path().join("local-mail");
    let locked = mail.clone();
    let filling = Arc::clone(&free);
    // The disk fills inside the second batch: enough before it, its writes fail.
    let (_, hook) = at("read", 2, move || {
        filling.store(MARGIN + 1, Ordering::SeqCst);
        for dir in std::fs::read_dir(&locked).unwrap().map(Result::unwrap) {
            std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o500)).unwrap();
        }
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).unwrap();
    });
    importer.set_hook(hook);
    importer
        .start(plan_of("Files", std::slice::from_ref(&store)))
        .unwrap();
    importer.wait();
    let paused = view(&importer);
    assert_eq!((paused.state, paused.reason), ("paused", "disk"), "{paused:?}");
    assert_eq!(paused.done, 3);

    std::fs::set_permissions(&mail, std::fs::Permissions::from_mode(0o700)).unwrap();
    for dir in std::fs::read_dir(&mail).unwrap().map(Result::unwrap) {
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let kept = snapshot(service);
    assert_eq!(kept.1.len(), 3);
    assert_eq!(
        files(dir.path()),
        (kept.1.keys().cloned().collect(), Vec::new())
    );
    free.store(u64::MAX / 4, Ordering::SeqCst);
    importer.set_hook(Box::new(|_| {}));
    importer.resume();
    importer.wait();
    assert_eq!(view(&importer).state, "done");
    assert_eq!(snapshot(service), expected(&[store]));
}

#[test]
fn a_choice_names_the_same_store_after_a_new_scan() {
    let found = thunderbird();
    let key = super::apps::local_key(&found.local[1]);
    let selection = super::Selection {
        app: Some(super::apps::app_id(&found)),
        local: vec![key],
        ..super::Selection::default()
    };
    let mut migrate = super::MigrateRust::default();
    migrate.found = vec![found.clone()];
    let (plan, _) = migrate.plan(&selection).unwrap();
    assert_eq!(plan.bytes, super::apps::store_bytes(&found.local[1]));
    assert_ne!(plan.bytes, super::apps::store_bytes(&found.local[0]));

    // A new scan finds the stores in another order: the key still names the same store.
    let mut again = found.clone();
    again.local.reverse();
    migrate.found = vec![again];
    let (plan, _) = migrate.plan(&selection).unwrap();
    assert_eq!(plan.bytes, super::apps::store_bytes(&found.local[1]));
}

#[test]
fn an_export_that_fails_part_way_leaves_a_folder_named_not_complete() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, service, _) = imported();
    let into = tempfile::tempdir().unwrap();
    let shard = std::fs::read_dir(dir.path().join("local-mail"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.is_dir())
        .unwrap();
    std::fs::set_permissions(&shard, std::fs::Permissions::from_mode(0o000)).unwrap();
    let error = exporter(service)
        .export(What::Everything, into.path())
        .unwrap_err();
    std::fs::set_permissions(&shard, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(error.contains("Try the export again"), "{error}");
    let names = || -> BTreeSet<String> {
        std::fs::read_dir(into.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect()
    };
    assert_eq!(
        names(),
        BTreeSet::from(["Hyperbox export 2026-12-08 (not complete)".to_owned()])
    );

    let done = exporter(service)
        .export(What::Everything, into.path())
        .unwrap();
    assert_eq!(done.path, into.path().join("Hyperbox export 2026-12-08"));
    assert_eq!(names().len(), 2, "{:?}", names());
}
