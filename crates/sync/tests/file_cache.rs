//! The attachment cache and downloads (contract v11): progress, the cache on disk after
//! a restart, cancel, the interrupted cases (offline mid-download, a quit mid-download, a full
//! cache) and the background prefetch rules.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hyperbox_conformance::engine::*;
use hyperbox_conformance::mail::*;
use hyperbox_conformance::store::*;
use hyperbox_core::contract::Error;
use hyperbox_core::contract::model::{Address, Draft, DraftAttachment, Flags, MessageId};
use hyperbox_core::contract::session::Session;
use hyperbox_core::contract::source::{Change, Priority, RemoteMessage};
use hyperbox_sync::{DEFAULT_POLL, DEFAULT_UNDO_WINDOW, Engine, Event, FileOptions};

/// A Message with one file per `(name, bytes)`; the files are parts 2, 3, ….
fn with_files(remote_id: &str, files: &[(&str, &[u8])]) -> Change {
    let draft = Draft {
        from: Some(Address {
            name: Some("Lina Haddad".into()),
            email: "lina@example.com".into(),
        }),
        to: vec![Address {
            name: None,
            email: "omar@example.org".into(),
        }],
        subject: format!("Files {remote_id}"),
        text: "Here they are.".into(),
        attachments: files
            .iter()
            .map(|(name, data)| DraftAttachment {
                name: (*name).into(),
                mime_type: "application/octet-stream".into(),
                data: data.to_vec(),
                content_id: None,
            })
            .collect(),
        ..Draft::default()
    };
    // Yesterday: inside the sync window.
    let date = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
        - 86_400;
    Change::New(RemoteMessage {
        remote_id: remote_id.into(),
        provider_thread: None,
        folders: vec!["INBOX".into()],
        flags: Flags::default(),
        received: None,
        raw: hyperbox_mime::build(&draft, date, &format!("{remote_id}@mail.example.com")).unwrap(),
    })
}

const PDF: &[u8] = &[b'p'; 4000];

/// What the app tells the cache: input and the metered state.
#[derive(Clone, Default)]
struct Desk {
    /// Seconds since the last input.
    quiet: Arc<AtomicU64>,
}

fn options(dir: &Path, cap: u64, desk: &Desk) -> FileOptions {
    let quiet = Arc::clone(&desk.quiet);
    FileOptions {
        dir: dir.to_path_buf(),
        cap,
        prefetch_max: 5_000_000,
        may_prefetch: Box::new(|a| !a.name.ends_with(".sh")),
        quiet_for: Box::new(move || Duration::from_secs(quiet.load(Ordering::Relaxed))),
    }
}

/// An engine on a file store with the Account synced: `m1` with a PDF (part 2), plus `more`.
struct Synced {
    engine: Engine,
    fake: Arc<Fake>,
    dir: tempfile::TempDir,
    cache: PathBuf,
    desk: Desk,
}

impl Synced {
    async fn new(more: Vec<Change>, cap: u64) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("attachments");
        let fake = Fake::new(gmail_folders());
        let mut changes = vec![with_files("m1", &[("boarding-pass.pdf", PDF)])];
        changes.extend(more);
        fake.page(changes, "c1", false);
        let desk = Desk::default();
        let engine = Engine::open(
            file_store(&dir),
            dir.path().join("q.sqlite3"),
            DEFAULT_UNDO_WINDOW,
        )
        .await
        .unwrap();
        engine
            .open_files(options(&cache, cap, &desk))
            .await
            .unwrap();
        let account = engine.add_account(gmail_account()).await.unwrap();
        engine
            .start(account, Session::single(fake.clone()), DEFAULT_POLL)
            .unwrap();
        run_for(1).await;
        Self {
            engine,
            fake,
            dir,
            cache,
            desk,
        }
    }

    async fn message(&self, remote_id: &str) -> MessageId {
        let remote_id = remote_id.to_owned();
        self.engine
            .read(move |s| {
                let rows = s.threads(
                    &Default::default(),
                    hyperbox_core::contract::store::Page {
                        before: None,
                        limit: 50,
                    },
                )?;
                for row in rows {
                    for (m, _) in s.thread(row.id)? {
                        if m.remote_id == remote_id {
                            return Ok(m.id);
                        }
                    }
                }
                Err(Error::NotFound(remote_id))
            })
            .await
            .unwrap()
    }

    fn serve(&self, remote_id: &str, part: &str, bytes: &[u8]) {
        self.fake
            .script()
            .files
            .insert((remote_id.into(), part.into()), bytes.to_vec());
    }

    /// Every file in the cache folder (not the partial folder), relative.
    fn on_disk(&self) -> Vec<String> {
        let mut out = Vec::new();
        for entry in std::fs::read_dir(&self.cache).unwrap().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == ".partial" {
                continue;
            }
            for file in std::fs::read_dir(entry.path()).unwrap().flatten() {
                out.push(format!("{name}/{}", file.file_name().to_string_lossy()));
            }
        }
        out.sort();
        out
    }

    fn partials(&self) -> usize {
        std::fs::read_dir(self.cache.join(".partial"))
            .unwrap()
            .count()
    }
}

fn mode(path: &Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[tokio::test(start_paused = true)]
async fn a_download_reports_progress_and_is_kept_privately_for_the_next_run() {
    let t = Synced::new(Vec::new(), 1 << 30).await;
    let m1 = t.message("m1").await;
    t.serve("m1", "2", PDF);
    t.fake.script().file_step = Duration::from_millis(100);

    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    let path = t
        .engine
        .attachment_file(m1, "2", Priority::Now, move |got, of| {
            log.lock().unwrap().push((got, of))
        })
        .await
        .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), PDF);
    assert_eq!(path, t.cache.join(format!("{}-2/boarding-pass.pdf", m1.0)));
    assert_eq!(mode(&path), 0o600);
    assert_eq!(mode(path.parent().unwrap()), 0o700);
    assert_eq!(mode(&t.cache), 0o700);
    let seen = seen.lock().unwrap().clone();
    assert!(seen.contains(&(2000, 4000)), "{seen:?}");
    assert_eq!(seen.last(), Some(&(4000, 4000)));
    assert_eq!(t.fake.script().file_priorities, vec![Priority::Now]);

    // Again: from the cache, no download.
    let again = t
        .engine
        .attachment_file(m1, "2", Priority::Now, |_, _| {})
        .await
        .unwrap();
    assert_eq!(again, path);
    assert_eq!(t.fake.calls("fetch_attachment").len(), 1);

    // A thumbnail is kept with it.
    let thumb = t
        .engine
        .add_thumbnail(m1, "2", b"png".to_vec())
        .await
        .unwrap();
    assert_eq!(mode(&thumb), 0o600);

    // After a restart, before any Account syncs: the file and its thumbnail are here.
    t.engine.shutdown().await;
    let engine = Engine::open(
        file_store(&t.dir),
        t.dir.path().join("q.sqlite3"),
        DEFAULT_UNDO_WINDOW,
    )
    .await
    .unwrap();
    engine
        .open_files(options(&t.cache, 1 << 30, &t.desk))
        .await
        .unwrap();
    assert_eq!(
        engine.cached_attachment(m1, "2").await.unwrap(),
        Some(path.clone())
    );
    assert_eq!(engine.thumbnail(m1, "2").await.unwrap(), Some(thumb));
    let offline = engine
        .attachment_file(m1, "2", Priority::Now, |_, _| {})
        .await
        .unwrap();
    assert_eq!(offline, path);
    assert_eq!(t.fake.calls("fetch_attachment").len(), 1);
}

#[tokio::test(start_paused = true)]
async fn offline_mid_download_keeps_no_file_and_a_retry_works() {
    let t = Synced::new(Vec::new(), 1 << 30).await;
    let m1 = t.message("m1").await;
    t.serve("m1", "2", PDF);
    t.fake.script().file_cut = Some(Error::Offline("the network went away".into()));

    let e = t
        .engine
        .attachment_file(m1, "2", Priority::Now, |_, _| {})
        .await
        .unwrap_err();
    assert!(matches!(e, Error::Offline(_)), "{e:?}");
    assert!(t.on_disk().is_empty(), "{:?}", t.on_disk());
    assert_eq!(t.partials(), 0);
    assert_eq!(t.engine.cached_attachment(m1, "2").await.unwrap(), None);

    t.fake.script().file_cut = None;
    let path = t
        .engine
        .attachment_file(m1, "2", Priority::Now, |_, _| {})
        .await
        .unwrap();
    assert_eq!(std::fs::read(path).unwrap(), PDF);
}

#[tokio::test(start_paused = true)]
async fn a_quit_mid_download_leaves_no_file_that_looks_whole() {
    let t = Synced::new(Vec::new(), 1 << 30).await;
    let m1 = t.message("m1").await;
    t.serve("m1", "2", PDF);
    t.fake.script().file_stall = true;
    let engine = t.engine.clone();
    let download = tokio::spawn(async move {
        engine
            .attachment_file(m1, "2", Priority::Now, |_, _| {})
            .await
    });
    run_for(1).await;
    // The app quits: the download stops where it is. A crash can also leave a half-written
    // partial file and a renamed file whose record was never saved.
    t.engine.shutdown().await;
    download.abort();
    std::fs::write(t.cache.join(".partial/7-2-0"), b"half").unwrap();
    std::fs::create_dir(t.cache.join(format!("{}-2", m1.0))).unwrap();
    std::fs::write(
        t.cache.join(format!("{}-2/boarding-pass.pdf", m1.0)),
        b"half",
    )
    .unwrap();

    let engine = Engine::open(
        file_store(&t.dir),
        t.dir.path().join("q.sqlite3"),
        DEFAULT_UNDO_WINDOW,
    )
    .await
    .unwrap();
    engine
        .open_files(options(&t.cache, 1 << 30, &t.desk))
        .await
        .unwrap();
    assert!(t.on_disk().is_empty(), "{:?}", t.on_disk());
    assert_eq!(t.partials(), 0);
    assert_eq!(engine.cached_attachment(m1, "2").await.unwrap(), None);
}

#[tokio::test(start_paused = true)]
async fn closing_the_previewer_cancels_only_a_download_nobody_else_waits_for() {
    let t = Synced::new(Vec::new(), 1 << 30).await;
    let m1 = t.message("m1").await;
    t.serve("m1", "2", PDF);
    t.fake.script().file_step = Duration::from_secs(1);

    // The person closes the previewer after 1.5 s: the download stops, nothing is kept.
    let engine = t.engine.clone();
    let preview = tokio::spawn(async move {
        engine
            .attachment_file(m1, "2", Priority::Now, |_, _| {})
            .await
    });
    tokio::time::sleep(Duration::from_millis(1500)).await;
    preview.abort();
    run_for(10).await;
    assert_eq!(t.engine.cached_attachment(m1, "2").await.unwrap(), None);
    assert!(t.on_disk().is_empty());

    // A Save that waits for the same file keeps it going.
    let (a, b) = (t.engine.clone(), t.engine.clone());
    let preview =
        tokio::spawn(async move { a.attachment_file(m1, "2", Priority::Now, |_, _| {}).await });
    let save =
        tokio::spawn(async move { b.attachment_file(m1, "2", Priority::Now, |_, _| {}).await });
    tokio::time::sleep(Duration::from_millis(1500)).await;
    preview.abort();
    let path = save.await.unwrap().unwrap();
    assert_eq!(std::fs::read(path).unwrap(), PDF);
    // One transfer served both.
    assert_eq!(t.fake.script().file_priorities.len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_full_cache_drops_the_least_recently_used_file() {
    let more = vec![
        with_files("m2", &[("lease.pdf", PDF)]),
        with_files("m3", &[("photo.jpg", PDF)]),
    ];
    // Room for two files.
    let t = Synced::new(more, 9000).await;
    let (m1, m2, m3) = (
        t.message("m1").await,
        t.message("m2").await,
        t.message("m3").await,
    );
    for m in ["m1", "m2", "m3"] {
        t.serve(m, "2", PDF);
    }
    let get = |m| {
        let engine = t.engine.clone();
        async move {
            engine
                .attachment_file(m, "2", Priority::Now, |_, _| {})
                .await
                .unwrap()
        }
    };
    let p1 = get(m1).await;
    run_for(2).await;
    let p2 = get(m2).await;
    run_for(2).await;
    // m1 is used again, so m2 is now the oldest.
    get(m1).await;
    run_for(2).await;
    let p3 = get(m3).await;
    assert!(p1.exists() && p3.exists());
    assert!(!p2.exists());
    assert!(!p2.parent().unwrap().exists(), "its empty folder goes too");
    assert_eq!(t.engine.cached_attachment(m2, "2").await.unwrap(), None);
    // m2 comes back from the server when asked again.
    assert_eq!(std::fs::read(get(m2).await).unwrap(), PDF);
}

#[tokio::test(start_paused = true)]
async fn removing_the_account_removes_its_files() {
    let t = Synced::new(Vec::new(), 1 << 30).await;
    let m1 = t.message("m1").await;
    t.serve("m1", "2", PDF);
    t.engine
        .attachment_file(m1, "2", Priority::Now, |_, _| {})
        .await
        .unwrap();
    assert_eq!(t.on_disk().len(), 1);
    let account = t.engine.read(|s| s.accounts()).await.unwrap()[0].id;
    t.engine.remove_account(account).await.unwrap();
    assert!(t.on_disk().is_empty(), "{:?}", t.on_disk());
}

#[tokio::test(start_paused = true)]
async fn the_background_downloads_small_files_only_when_the_person_is_quiet() {
    let big = vec![b'b'; 6_000_000];
    let more = vec![with_files(
        "m2",
        &[
            ("sort.sh", b"echo hi"),
            ("big.pdf", &big),
            ("note.txt", b"hello"),
        ],
    )];
    let t = Synced::new(more, 1 << 30).await;
    let mut events = t.engine.events();
    let (m1, m2) = (t.message("m1").await, t.message("m2").await);
    t.serve("m1", "2", PDF);
    t.serve("m2", "2", b"echo hi");
    t.serve("m2", "3", &big);
    t.serve("m2", "4", b"hello");

    // The person types: nothing downloads.
    run_for(30).await;
    assert!(t.fake.calls("fetch_attachment").is_empty());

    // Metered: nothing downloads, even when quiet.
    t.engine.set_metered(true);
    t.desk.quiet.store(10, Ordering::Relaxed);
    run_for(120).await;
    assert!(t.fake.calls("fetch_attachment").is_empty());

    t.engine.set_metered(false);
    run_for(120).await;
    assert!(t.engine.cached_attachment(m1, "2").await.unwrap().is_some());
    assert!(t.engine.cached_attachment(m2, "4").await.unwrap().is_some());
    // Never a file that runs code, never a file over 5 MB.
    assert!(t.engine.cached_attachment(m2, "2").await.unwrap().is_none());
    assert!(t.engine.cached_attachment(m2, "3").await.unwrap().is_none());
    let priorities = t.fake.script().file_priorities.clone();
    assert_eq!(priorities, vec![Priority::Background; 2]);
    let mut cached = Vec::new();
    while let Ok(e) = events.try_recv() {
        if let Event::AttachmentCached { message, part } = e {
            cached.push((message, part));
        }
    }
    assert_eq!(cached.len(), 2, "{cached:?}");
}

#[tokio::test(start_paused = true)]
async fn power_saver_holds_the_background_and_a_persons_download_goes() {
    let more = vec![with_files("m2", &[("note.txt", b"hello")])];
    let t = Synced::new(more, 1 << 30).await;
    let (m1, m2) = (t.message("m1").await, t.message("m2").await);
    t.serve("m1", "2", PDF);
    t.serve("m2", "2", b"hello");
    t.engine.set_power_saver(true);
    t.desk.quiet.store(10, Ordering::Relaxed);
    run_for(120).await;
    assert!(t.fake.calls("fetch_attachment").is_empty());

    t.engine
        .attachment_file(m1, "2", Priority::Now, |_, _| {})
        .await
        .unwrap();
    assert_eq!(t.fake.script().file_priorities, [Priority::Now]);
    run_for(120).await;
    assert!(t.engine.cached_attachment(m2, "2").await.unwrap().is_none());

    t.engine.set_power_saver(false);
    run_for(120).await;
    assert!(t.engine.cached_attachment(m2, "2").await.unwrap().is_some());
    assert_eq!(
        t.fake.script().file_priorities,
        [Priority::Now, Priority::Background]
    );
}

#[tokio::test(start_paused = true)]
async fn nothing_downloads_ahead_during_a_first_sync() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new(gmail_folders());
    // The first sync never finishes: its first page says more is coming, then it fails.
    fake.page(vec![with_files("m1", &[("a.pdf", PDF)])], "c1", true);
    fake.script()
        .files
        .insert(("m1".into(), "2".into()), PDF.to_vec());
    let desk = Desk::default();
    desk.quiet.store(60, Ordering::Relaxed);
    let engine = Engine::open(
        file_store(&dir),
        dir.path().join("q.sqlite3"),
        DEFAULT_UNDO_WINDOW,
    )
    .await
    .unwrap();
    engine
        .open_files(options(&dir.path().join("attachments"), 1 << 30, &desk))
        .await
        .unwrap();
    for _ in 0..50 {
        fake.script()
            .pages
            .push_back(Err(Error::Offline("gone".into())));
    }
    let account = engine.add_account(gmail_account()).await.unwrap();
    engine
        .start(account, Session::single(fake.clone()), DEFAULT_POLL)
        .unwrap();
    run_for(120).await;
    assert!(
        fake.calls("sync").len() > 1,
        "the first sync stopped between pages"
    );
    assert!(fake.calls("fetch_attachment").is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_person_takes_over_a_background_download_that_waits_for_the_connection() {
    let t = Synced::new(Vec::new(), 1 << 30).await;
    let m1 = t.message("m1").await;
    t.serve("m1", "2", PDF);
    // IMAP: sync holds the one connection.
    t.fake.script().file_busy = true;
    t.desk.quiet.store(60, Ordering::Relaxed);
    run_for(10).await;
    assert!(
        !t.fake.calls("fetch_attachment").is_empty(),
        "the background asked"
    );
    assert!(
        t.fake.script().file_priorities.is_empty(),
        "and found the connection busy"
    );

    let done = Arc::new(AtomicBool::new(false));
    let path = t
        .engine
        .attachment_file(m1, "2", Priority::Now, |_, _| {})
        .await
        .unwrap();
    done.store(true, Ordering::Relaxed);
    assert_eq!(std::fs::read(path).unwrap(), PDF);
    assert_eq!(t.fake.script().file_priorities, vec![Priority::Now]);
}

/// The first request can go away at any point: also after it entered the download, and before
/// the transfer started. The second one that waits for the same file still gets it.
#[tokio::test(start_paused = true)]
async fn a_second_request_gets_the_file_when_the_first_goes_away_early() {
    use std::future::Future;
    use std::task::{Context, Waker};
    for polls in 1..=4 {
        let t = Synced::new(Vec::new(), 1 << 30).await;
        let m1 = t.message("m1").await;
        t.serve("m1", "2", PDF);
        t.fake.script().file_step = Duration::from_secs(1);
        let first = t.engine.clone();
        let mut first = Box::pin(async move {
            first
                .attachment_file(m1, "2", Priority::Now, |_, _| {})
                .await
        });
        for _ in 0..polls {
            let polled = first.as_mut().poll(&mut Context::from_waker(Waker::noop()));
            assert!(polled.is_pending());
            // The paused clock goes on only when no store call runs.
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        let second = t.engine.clone();
        let second = tokio::spawn(async move {
            second
                .attachment_file(m1, "2", Priority::Now, |_, _| {})
                .await
        });
        tokio::time::sleep(Duration::from_millis(5)).await;
        drop(first);
        let path = tokio::time::timeout(Duration::from_secs(60), second)
            .await
            .unwrap_or_else(|_| panic!("the file loads forever (first gone after {polls} polls)"))
            .unwrap()
            .unwrap();
        assert_eq!(std::fs::read(path).unwrap(), PDF);
    }
}
