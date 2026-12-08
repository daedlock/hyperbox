//! The account on this computer (contract v19, docs/adr/0027) as the app runs it: imports that a
//! SIGKILL cuts at any point, the start sweep, the delete flow, and the engine's loop for it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use hyperbox_backends::Backends;
use hyperbox_backends::local::{self, ImportItem, LocalMailbox};
use hyperbox_core::contract::Error;
use hyperbox_core::contract::model::{
    Account, AccountId, Draft, FlagChanges, Flags, FolderRole, MessageId,
};
use hyperbox_core::contract::store::Store;
use hyperbox_store::SqliteStore;
use hyperbox_sync::{AccountState, DEFAULT_POLL, DEFAULT_UNDO_WINDOW, Engine, Event};

const MESSAGES: u32 = 120;
/// Not a multiple of 5: the copy of message 23 (item 24) is in the next batch.
const BATCH: usize = 24;

/// A message with an attached file. Every fifth item is the message before it again, with
/// another read state and in another folder, as two mbox files of one app can hold it.
fn raw(n: u32, status: &str) -> Vec<u8> {
    let filler = "Line of the invoice text.\r\n".repeat(60);
    format!(
        "From: Lina <lina@example.com>\r\n\
         To: Sam <sam@example.org>\r\n\
         Subject: Invoice {n}\r\n\
         {status}\
         Message-ID: <invoice-{n}@example.com>\r\n\
         Date: Tue, 1 Dec 2026 10:{:02}:00 +0000\r\n\
         MIME-Version: 1.0\r\n\
         Content-Type: multipart/mixed; boundary=\"b\"\r\n\
         \r\n\
         --b\r\n\
         Content-Type: text/plain\r\n\
         \r\n\
         {filler}\
         --b\r\n\
         Content-Type: text/plain\r\n\
         Content-Disposition: attachment; filename=\"invoice-{n}.txt\"\r\n\
         \r\n\
         invoice {n}\r\n\
         --b--\r\n",
        n % 60
    )
    .into_bytes()
}

fn items() -> Vec<ImportItem> {
    (0..MESSAGES)
        .map(|n| {
            let (folder, role) = match n % 3 {
                0 => (vec!["Local Folders", "Inbox"], Some(FolderRole::Inbox)),
                1 => (vec!["Local Folders", "Invoices", "2024"], None),
                _ => (vec!["Archives", "2023"], Some(FolderRole::Archive)),
            };
            let copy = n % 5 == 4;
            ImportItem {
                folder: folder.into_iter().map(String::from).collect(),
                role,
                raw: raw(
                    if copy { n - 1 } else { n },
                    if copy {
                        "X-Mozilla-Status: 0001\r\n"
                    } else {
                        "Status: O\r\n"
                    },
                ),
                flags: Flags {
                    seen: n % 2 == 0,
                    starred: n % 7 == 0,
                    answered: n % 11 == 0,
                    draft: false,
                },
            }
        })
        .collect()
}

/// The import as the app runs it: each batch's files, then its rows. Returns how many messages
/// were added and how many were there.
fn import(store: &mut dyn Store, mailbox: &LocalMailbox, account: AccountId) -> (usize, usize) {
    let (mut added, mut existing) = (0, 0);
    for batch in items().chunks(BATCH) {
        let result = local::prepare(mailbox, account, batch)
            .unwrap()
            .save(store)
            .unwrap();
        assert!(result.unreadable.is_empty());
        assert_eq!(
            result.added + result.existing + result.copies,
            batch.len(),
            "every item is counted once"
        );
        added += result.added;
        existing += result.existing;
    }
    (added, existing)
}

/// What a person sees of the account: its folders and each message's folders and flags.
type Seen = (
    BTreeSet<(String, Option<String>)>,
    BTreeMap<String, (BTreeSet<String>, Flags)>,
);

fn seen(store: &dyn Store, account: AccountId) -> Seen {
    let folders = store.folders(account).unwrap();
    let names: BTreeMap<_, _> = folders.iter().map(|f| (f.id, f.name.clone())).collect();
    let list = folders
        .iter()
        .map(|f| (f.name.clone(), f.role.map(|r| format!("{r:?}"))))
        .collect();
    let messages = store
        .remote_ids(account)
        .unwrap()
        .into_iter()
        .map(|id| {
            let (flags, held) = store.message_state(account, &id).unwrap().unwrap();
            let held = held.iter().map(|f| names[f].clone()).collect();
            (id, (held, flags))
        })
        .collect();
    (list, messages)
}

/// The ids of the files in the mailbox, and every other name in it (temporary files, journals).
fn files(home: &Path) -> (BTreeSet<String>, Vec<String>) {
    let mut ids = BTreeSet::new();
    let mut other = Vec::new();
    let Ok(folders) = std::fs::read_dir(home.join("local-mail")) else {
        return (ids, other);
    };
    for folder in folders {
        let folder = folder.unwrap();
        if !folder.path().is_dir() {
            // A journal or the removal mark.
            other.push(folder.file_name().to_string_lossy().into_owned());
            continue;
        }
        for file in std::fs::read_dir(folder.path()).unwrap() {
            let name = file.unwrap().file_name().to_string_lossy().into_owned();
            match name.strip_suffix(".eml") {
                Some(id) if id.len() == 64 => {
                    ids.insert(id.to_owned());
                }
                _ => other.push(name),
            }
        }
    }
    (ids, other)
}

/// A home with the store and the account on this computer.
fn new_home() -> (tempfile::TempDir, AccountId) {
    let home = tempfile::tempdir().unwrap();
    let mut store = SqliteStore::open(home.path().join("mail.sqlite")).unwrap();
    let id = store.add_account(&local::account(1)).unwrap();
    store.set_folders(id, &local::first_folders()).unwrap();
    (home, id)
}

fn kill_self() -> ! {
    let pid = std::process::id().to_string();
    std::process::Command::new("kill")
        .args(["-KILL", &pid])
        .status()
        .unwrap();
    std::thread::sleep(Duration::from_secs(10));
    unreachable!("SIGKILL ends the process")
}

const KILL_HOME: &str = "HYPERBOX_TEST_LOCAL_HOME";
const KILL_CUT: &str = "HYPERBOX_TEST_LOCAL_CUT";

/// Runs this test binary again as a child that does `cut` in `home` and dies by SIGKILL.
fn child(test: &str, home: &Path, cut: &str) {
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test, "--nocapture", "--test-threads=1"])
        .env(KILL_HOME, home)
        .env(KILL_CUT, cut)
        .output()
        .unwrap();
    use std::os::unix::process::ExitStatusExt;
    assert_eq!(
        out.status.signal(),
        Some(9),
        "{cut}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// The child side: `Some` when this process is a child.
fn cut() -> Option<(PathBuf, String)> {
    Some((
        PathBuf::from(std::env::var_os(KILL_HOME)?),
        std::env::var(KILL_CUT).ok()?,
    ))
}

/// An import killed (SIGKILL) at any write: before or after each batch's files, inside a file,
/// before and after each batch's rows, and at a spread of times through the whole import. Each
/// time no row is without its file, and after a restart (the sweep) and the import again, the
/// store is the store of an import that was not cut, with no message twice and no file left over.
#[test]
fn an_import_killed_at_any_write_ends_as_one_that_was_not() {
    const NAME: &str = "an_import_killed_at_any_write_ends_as_one_that_was_not";
    if let Some((home, cut)) = cut() {
        let mut store = SqliteStore::open(home.join("mail.sqlite")).unwrap();
        let account = store.accounts().unwrap()[0].id;
        let mailbox = LocalMailbox::new(&home);
        let all = items();
        let batches: Vec<&[ImportItem]> = all.chunks(BATCH).collect();
        if let Some(micros) = cut.strip_prefix("after-us-") {
            let micros = micros.parse().unwrap();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_micros(micros));
                kill_self();
            });
            import(&mut store, &mailbox, account);
            std::thread::sleep(Duration::from_secs(10));
        }
        let (step, batch) = cut.split_once('-').unwrap();
        let batch: usize = batch.parse().unwrap();
        for done in &batches[..batch] {
            local::prepare(&mailbox, account, done)
                .unwrap()
                .save(&mut store)
                .unwrap();
        }
        let next = batches[batch];
        match step {
            "files" => {}
            "half" => {
                // Inside the batch's files: some are whole, one is cut in its temporary file.
                let ids: Vec<String> = next.iter().map(|i| local::message_id(&i.raw)).collect();
                mailbox.journal(&ids).unwrap();
                for item in &next[..next.len() / 2] {
                    mailbox.put(&item.raw).unwrap();
                }
                let id = local::message_id(&next[next.len() / 2].raw);
                let dir = home.join("local-mail").join(&id[..2]);
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(dir.join(format!(".{id}.1-1.tmp")), &next[0].raw[..100]).unwrap();
            }
            "rows" => {
                local::prepare(&mailbox, account, next).unwrap();
            }
            "saved" => {
                local::prepare(&mailbox, account, next)
                    .unwrap()
                    .save(&mut store)
                    .unwrap();
            }
            _ => panic!("no cut {cut}"),
        }
        kill_self();
    }

    // The import that was not cut.
    let (reference_home, account) = new_home();
    let started = Instant::now();
    let reference = {
        let mut store = SqliteStore::open(reference_home.path().join("mail.sqlite")).unwrap();
        let mailbox = LocalMailbox::new(reference_home.path());
        let (added, existing) = import(&mut store, &mailbox, account);
        // Every fifth item is a copy; one copy is in the batch after its first item.
        assert_eq!((added, existing), (96, 1));
        seen(&store, account)
    };
    let took = started.elapsed().as_micros() as u64;
    assert_eq!(files(reference_home.path()).0.len(), 96);
    assert_eq!(files(reference_home.path()).1, Vec::<String>::new());

    let batches = (MESSAGES as usize).div_ceil(BATCH);
    let mut cuts: Vec<String> = (0..batches)
        .flat_map(|b| ["files", "half", "rows", "saved"].map(|step| format!("{step}-{b}")))
        .collect();
    cuts.extend((0..24).map(|i| format!("after-us-{}", took * i / 20)));
    for cut in cuts {
        let (home, account) = new_home();
        child(NAME, home.path(), &cut);

        // No row without its file, at the cut.
        let store = SqliteStore::open(home.path().join("mail.sqlite")).unwrap();
        let rows: BTreeSet<String> = store.remote_ids(account).unwrap().into_iter().collect();
        let (on_disk, _) = files(home.path());
        assert!(rows.is_subset(&on_disk), "{cut}: a row has no file");
        drop(store);

        // The restart: the sweep, then the whole import again.
        let mut store = SqliteStore::open(home.path().join("mail.sqlite")).unwrap();
        let mailbox = LocalMailbox::new(home.path());
        let swept = local::sweep(&mailbox, &store).unwrap();
        assert_eq!(
            swept.found,
            Vec::<String>::new(),
            "{cut}: every orphan was journaled"
        );
        assert_eq!(
            files(home.path()),
            (rows.clone(), Vec::new()),
            "{cut}: after the sweep"
        );
        let (added, existing) = import(&mut store, &mailbox, account);
        assert_eq!(added, 96 - rows.len(), "{cut}");
        assert_eq!(existing, rows.len() + 1, "{cut}");
        assert_eq!(seen(&store, account), reference, "{cut}");
        let ids: BTreeSet<String> = reference.1.keys().cloned().collect();
        assert_eq!(files(home.path()), (ids, Vec::new()), "{cut}: the files");
    }
}

/// A second import of the same mail adds nothing, also when the other app changed the read
/// state; the person's own changes since the first import stay, and a message in the trash does
/// not come back to its folders.
#[test]
fn a_second_import_adds_nothing_and_keeps_the_persons_changes() {
    let (home, account) = new_home();
    let mut store = SqliteStore::open(home.path().join("mail.sqlite")).unwrap();
    let mailbox = LocalMailbox::new(home.path());
    assert_eq!(import(&mut store, &mailbox, account), (96, 1));
    let first = local::message_id(&raw(0, ""));
    store.set_flags(account, &first, Flags::default()).unwrap();
    // A message in two folders that the person threw away stays only in the trash.
    let thrown = local::message_id(&raw(23, ""));
    let trash = store
        .folders(account)
        .unwrap()
        .into_iter()
        .find(|f| f.role == Some(FolderRole::Trash))
        .unwrap();
    store
        .set_message_folders(account, &thrown, &[trash.id])
        .unwrap();
    let changed = seen(&store, account);
    let again: Vec<ImportItem> = items()
        .into_iter()
        .map(|mut item| {
            item.raw = raw_with_status(&item.raw, "X-Mozilla-Status: 0005\r\nX-Status: F\r\n");
            item.flags.seen = !item.flags.seen;
            item
        })
        .collect();
    let mut total = (0, 0);
    for batch in again.chunks(BATCH) {
        let r = local::prepare(&mailbox, account, batch)
            .unwrap()
            .save(&mut store)
            .unwrap();
        total = (total.0 + r.added, total.1 + r.existing);
    }
    // 96 messages, and the copy of message 23 in the batch after it.
    assert_eq!(total, (0, 97));
    assert_eq!(seen(&store, account), changed);
}

/// The message with other status headers before its own.
fn raw_with_status(raw: &[u8], status: &str) -> Vec<u8> {
    let mut out = status.as_bytes().to_vec();
    out.extend_from_slice(raw);
    out
}

/// The sweep removes only files with no row; a file whose row exists always stays. The delete
/// flow removes the row, then the file; a kill between the two leaves a file with no row, and
/// the next start removes it.
#[test]
fn the_sweep_keeps_every_file_with_a_row_and_a_cut_delete_leaves_only_an_orphan() {
    const NAME: &str =
        "the_sweep_keeps_every_file_with_a_row_and_a_cut_delete_leaves_only_an_orphan";
    if let Some((home, _)) = cut() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            let engine = engine(&home).await;
            let account = engine.read(|s| s.accounts()).await.unwrap()[0].id;
            let gone = vec![
                local::message_id(&raw(0, "")),
                local::message_id(&raw(1, "")),
            ];
            // As the app deletes: the journal, the rows, then the files.
            LocalMailbox::new(&home).journal(&gone).unwrap();
            assert_eq!(
                engine.remove_local(account, gone.clone()).await.unwrap(),
                gone
            );
            // Killed before the files go.
            kill_self();
        });
    }

    let (home, account) = new_home();
    {
        let mut store = SqliteStore::open(home.path().join("mail.sqlite")).unwrap();
        import(&mut store, &LocalMailbox::new(home.path()), account);
    }
    let before = files(home.path()).0;
    child(NAME, home.path(), "delete");

    let store = SqliteStore::open(home.path().join("mail.sqlite")).unwrap();
    let rows: BTreeSet<String> = store.remote_ids(account).unwrap().into_iter().collect();
    assert_eq!(rows.len(), 94);
    assert_eq!(
        files(home.path()).0,
        before,
        "the files stay until the rows are gone"
    );
    let mailbox = LocalMailbox::new(home.path());
    assert_eq!(local::sweep(&mailbox, &store).unwrap().removed, 2);
    assert_eq!(files(home.path()).0, rows);
    for id in &rows {
        assert!(mailbox.read(id).is_ok());
    }
    assert_eq!(
        local::sweep(&mailbox, &store).unwrap(),
        local::Swept::default()
    );
}

async fn engine(home: &Path) -> Engine {
    let store = SqliteStore::open(home.join("mail.sqlite")).unwrap();
    Engine::open(
        Box::new(store),
        home.join("queue.sqlite"),
        DEFAULT_UNDO_WINDOW,
    )
    .await
    .unwrap()
}

/// Starts the account's loop as the app does: from its record, with no keyring.
fn start(engine: &Engine, home: &Path, account: &Account) {
    let backends = Backends::new(None, None).with_local_mail(home);
    let session = backends.build(account).unwrap();
    assert!(session.calendar.is_none());
    engine.start(account.id, session, DEFAULT_POLL).unwrap();
}

async fn message(engine: &Engine, account: AccountId, remote_id: &str) -> MessageId {
    let remote_id = remote_id.to_owned();
    engine
        .read(move |s| {
            let thread = s.threads_for_remote(account, std::slice::from_ref(&remote_id))?[0];
            let found = s
                .thread(thread)?
                .into_iter()
                .find(|(m, _)| m.remote_id == remote_id);
            Ok(found.unwrap().0.id)
        })
        .await
        .unwrap()
}

/// The engine with the account on this computer: a flag change, a move to another local folder,
/// archive and its undo, and a move to the trash change the store and stay after a restart; the bodies and the files
/// read back from the files; the account is always idle, never syncs or fails; a send is
/// refused before the Outbox; a folder open and a server search find nothing more.
#[tokio::test(flavor = "multi_thread")]
async fn the_engine_changes_the_account_on_this_computer_only_in_the_store() {
    let (home, id) = new_home();
    let engine = engine(home.path()).await;
    let mut events = engine.events();
    let record = engine.read(|s| s.accounts()).await.unwrap().remove(0);
    let mailbox = LocalMailbox::new(home.path());
    let batch = local::prepare(&mailbox, id, &items()[..6]).unwrap();
    let saved = engine
        .write_local(id, move |s| batch.save(s))
        .await
        .unwrap();
    assert_eq!(saved.added, 5, "the fifth item is a copy of the fourth");
    start(&engine, home.path(), &record);

    let first = local::message_id(&raw(0, ""));
    let second = local::message_id(&raw(1, ""));
    let third = local::message_id(&raw(2, ""));
    let one = message(&engine, id, &first).await;
    let folders = engine.read(move |s| s.folders(id)).await.unwrap();
    let find = |name: &str| folders.iter().find(|f| f.name == name).unwrap().id;
    let (inbox, invoices, trash) = (
        find("Local Folders/Inbox"),
        find("Local Folders/Invoices/2024"),
        find("Trash"),
    );

    engine
        .set_flags(
            one,
            FlagChanges {
                starred: Some(true),
                seen: Some(false),
                ..FlagChanges::default()
            },
        )
        .await
        .unwrap();
    let thread = |remote: String| {
        let engine = &engine;
        async move {
            engine
                .read(move |s| Ok(s.threads_for_remote(id, &[remote])?[0]))
                .await
                .unwrap()
        }
    };
    engine
        .move_to(thread(first.clone()).await, vec![invoices], vec![inbox])
        .await
        .unwrap();
    engine.trash(thread(second.clone()).await).await.unwrap();
    // Archive and its undo: the account has its own Archive folder.
    let fourth = local::message_id(&raw(3, ""));
    let archive = find("Archive");
    let held = |remote: String| {
        let engine = &engine;
        async move {
            let (_, held) = engine
                .read(move |s| s.message_state(id, &remote))
                .await
                .unwrap()
                .unwrap();
            held.into_iter().collect::<BTreeSet<_>>()
        }
    };
    engine.archive(thread(fourth.clone()).await).await.unwrap();
    assert_eq!(
        held(fourth.clone()).await,
        BTreeSet::from([invoices, archive])
    );
    engine
        .unarchive(thread(fourth.clone()).await)
        .await
        .unwrap();
    assert_eq!(
        held(fourth.clone()).await,
        BTreeSet::from([inbox, invoices])
    );
    // The loop applies the actions at once; a failed one would be reported.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(engine.failed_actions(id).await.unwrap().is_empty());
    let (_, held) = engine
        .read({
            let second = second.clone();
            move |s| s.message_state(id, &second)
        })
        .await
        .unwrap()
        .unwrap();
    assert_eq!(held, vec![trash]);

    // The body and the attached file come from the file.
    let (_, meta, body) = engine.read(move |s| s.message(one)).await.unwrap();
    assert!(body.text.unwrap().contains("Line of the invoice text."));
    let part = meta
        .attachments
        .iter()
        .find(|a| !a.inline)
        .unwrap()
        .part
        .clone();
    assert_eq!(engine.attachment(one, &part).await.unwrap(), b"invoice 0");

    // A send is refused at once; nothing waits in the Outbox.
    let draft = Draft {
        to: vec![hyperbox_core::contract::model::Address {
            name: None,
            email: "sam@example.org".into(),
        }],
        subject: "Hi".into(),
        text: "Hi".into(),
        ..Draft::default()
    };
    assert!(matches!(
        engine.send(id, draft, None, None).await,
        Err(Error::Rejected(_))
    ));
    assert!(engine.outbox().await.unwrap().is_empty());
    assert_eq!(
        engine
            .search_remote(
                id,
                &hyperbox_core::contract::query::parse("invoice").unwrap(),
                25
            )
            .await
            .unwrap(),
        (Vec::new(), false)
    );
    engine.select_folder(id, Some(folders[1].remote_id.clone()));
    assert_eq!(
        engine
            .folder_page(id, folders[1].remote_id.clone(), None)
            .await
            .unwrap(),
        None
    );
    engine.wake(id);
    engine.load_older(id);
    tokio::time::sleep(Duration::from_millis(300)).await;

    // The removal of the trashed message finds no action left on it: the trash was applied.
    assert_eq!(
        engine.remove_local(id, vec![second.clone()]).await.unwrap(),
        vec![second.clone()]
    );
    mailbox.remove(&second).unwrap();
    assert_eq!(engine.account_state(id), Some(AccountState::Idle));
    let mut older = false;
    while let Ok(event) = events.try_recv() {
        match event {
            Event::Account { account, state } if account == id => {
                assert_eq!(
                    state,
                    AccountState::Idle,
                    "the account never syncs or fails"
                )
            }
            Event::Older { account, outcome } if account == id => {
                assert_eq!(outcome, Ok(false));
                older = true;
            }
            Event::ActionFailed { account, error } if account == id => panic!("{error}"),
            _ => {}
        }
    }
    assert!(older, "a request for older mail gets an answer");
    engine.shutdown().await;
    drop(engine);

    // After a restart the store holds every change.
    let store = SqliteStore::open(home.path().join("mail.sqlite")).unwrap();
    let (flags, held) = store.message_state(id, &first).unwrap().unwrap();
    assert!(flags.starred && !flags.seen);
    assert_eq!(held, vec![invoices]);
    assert!(store.message_state(id, &second).unwrap().is_none());
    assert!(store.message_state(id, &third).unwrap().is_some());
    assert_eq!(
        local::sweep(&mailbox, &store).unwrap(),
        local::Swept::default()
    );
}

/// Each file is synced, but each folder only once per batch, and a few files at a time: 2,000
/// messages write in about a second on a Linux disk. With a folder sync after each file they
/// took 12 s, and much longer on a Mac, where a sync is a full flush. The disk sets the speed,
/// so the test compares a batch with files written one at a time (`put`) on the same disk.
#[test]
fn an_import_writes_its_files_with_one_folder_sync_per_batch() {
    let note = |n: u32| {
        format!(
            "From: lina@example.com\r\nSubject: Note {n}\r\nMessage-ID: <note-{n}@example.com>\r\n\r\nNote {n}\r\n"
        )
        .into_bytes()
    };
    let (home, account) = new_home();
    let mut store = SqliteStore::open(home.path().join("mail.sqlite")).unwrap();
    let mailbox = LocalMailbox::new(home.path());
    let one_by_one = Instant::now();
    for n in 0..200 {
        mailbox.put(&note(100_000 + n)).unwrap();
    }
    let single = one_by_one.elapsed() / 200;

    let items: Vec<ImportItem> = (0..2000)
        .map(|n| ImportItem {
            folder: vec!["Inbox".into()],
            role: Some(FolderRole::Inbox),
            raw: note(n),
            flags: Flags::default(),
        })
        .collect();
    let mut files = Duration::ZERO;
    for batch in items.chunks(500) {
        let written = Instant::now();
        let batch = local::prepare(&mailbox, account, batch).unwrap();
        files += written.elapsed();
        assert_eq!(batch.save(&mut store).unwrap().added, 500);
    }
    let batched = files / 2000;
    eprintln!("a file alone: {single:?}, in a batch: {batched:?}, 2,000 files: {files:?}");
    assert!(
        files < Duration::from_secs(1) || batched * 2 < single,
        "2,000 files took {files:?}: {batched:?} each, {single:?} alone"
    );
}
