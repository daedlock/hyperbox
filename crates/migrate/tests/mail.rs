//! The mail readers and writers: what each reader gives for the fixtures, round trips through
//! each writer, resuming at every position, and writers that stay inside their folder.

use hyperbox_core::contract::model::Flags;
use hyperbox_migrate::{
    EmlWriter, Item, LocalStore, MailWriter, MaildirWriter, MboxWriter, Os, Position,
    ProblemReason, Roots, StoreFormat, count, read, scan,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// A message as a test compares it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Got {
    folder: String,
    raw: Vec<u8>,
    flags: (bool, bool, bool, bool),
}

fn got(folder: &[String], raw: &[u8], flags: Flags) -> Got {
    Got {
        folder: folder.join("/"),
        raw: raw.to_vec(),
        flags: (flags.seen, flags.starred, flags.answered, flags.draft),
    }
}

fn messages(store: &LocalStore) -> Vec<Got> {
    read(store, Position::START)
        .filter_map(|item| match item {
            Item::Message(m) => Some(got(&m.folder, &m.raw, m.flags)),
            _ => None,
        })
        .collect()
}

fn by_subject<'a>(all: &'a [Got], subject: &str) -> &'a Got {
    let needle = format!("Subject: {subject}");
    all.iter()
        .find(|g| {
            let text = String::from_utf8_lossy(&g.raw);
            text.lines().any(|l| l.trim_end() == needle)
        })
        .unwrap_or_else(|| panic!("no message {subject}"))
}

fn local_folders() -> LocalStore {
    let apps = scan(&Roots::under(&fixture("thunderbird"), Os::Linux));
    apps[0].local[1].clone()
}

/// Every store of every fixture, and the stores the writers make.
fn fixture_stores() -> Vec<LocalStore> {
    let mut stores = Vec::new();
    for (name, os) in [
        ("thunderbird", Os::Linux),
        ("kmail", Os::Linux),
        ("evolution", Os::Linux),
        ("claws", Os::Linux),
        ("applemail", Os::MacOs),
    ] {
        for app in scan(&Roots::under(&fixture(name), os)) {
            stores.extend(app.local);
        }
    }
    stores
}

#[test]
fn thunderbird_local_folders() {
    let store = local_folders();
    let items: Vec<Item> = read(&store, Position::START).collect();
    let skipped = items
        .iter()
        .filter(|i| matches!(i, Item::Skipped { .. }))
        .count();
    assert_eq!(skipped, 1, "the expunged message");
    assert!(
        !items.iter().any(|i| matches!(i, Item::Problem { .. })),
        "{items:#?}"
    );
    let all = messages(&store);
    let folders: Vec<&str> = all.iter().map(|g| g.folder.as_str()).collect();
    assert_eq!(
        folders,
        [
            "Archives/2019",
            "Archives/Ki/ds",
            "Drafts",
            "Inbox",
            "Inbox",
            "Inbox",
            "Inbox"
        ]
    );

    let plain = by_subject(&all, "Plain read");
    assert_eq!(plain.flags, (true, false, false, false));
    let text = String::from_utf8_lossy(&plain.raw);
    assert!(!text.contains("X-Mozilla"), "{text}");
    assert!(
        text.starts_with("From: Ana Lima"),
        "only the status lines go: {text}"
    );

    let escaped = by_subject(&all, "Escaped from");
    assert_eq!(escaped.flags, (true, true, false, false));
    let text = String::from_utf8_lossy(&escaped.raw);
    assert!(
        text.contains("\n\nFrom the archive, a line.\n>From two levels.\nFrom inside text"),
        "{text}"
    );
    assert!(text.ends_with("no blank before.\n"), "{text:?}");

    let windows = by_subject(&all, "Windows lines");
    assert_eq!(windows.flags, (false, false, true, false));
    assert!(windows.raw.ends_with(b"Line one.\r\nLine two.\r\n"));
    assert!(!String::from_utf8_lossy(&windows.raw).contains("X-Mozilla-Keys"));

    let eight = all
        .iter()
        .find(|g| g.raw.windows(4).any(|w| w == b"Jos\xe9"))
        .unwrap();
    assert_eq!(
        eight.flags,
        (true, false, true, false),
        "Status: RO, X-Status: A"
    );
    assert!(!String::from_utf8_lossy(&eight.raw).contains("Status:"));

    assert_eq!(
        by_subject(&all, "A draft").flags,
        (false, false, false, true)
    );
}

#[test]
fn file_stores_and_their_flags() {
    let stores = fixture_stores();
    let all: Vec<Got> = stores.iter().flat_map(messages).collect();
    let flags = |subject| by_subject(&all, subject).flags;
    // Thunderbird maildir: flags only in the headers.
    assert_eq!(flags("POP in maildir"), (true, false, false, false));
    assert_eq!(flags("POP unread"), (false, false, false, false));
    // KMail: the `:2,` letters, `new/` unread, `T` deleted.
    assert_eq!(flags("KMail read"), (true, false, false, false));
    assert_eq!(flags("KMail new"), (false, false, false, false));
    assert_eq!(flags("KMail list"), (true, true, false, false));
    assert_eq!(flags("KMail sent"), (true, false, true, false));
    // Claws: the mark file, `.mh_sequences` without one.
    assert_eq!(flags("Claws read"), (true, false, false, false));
    assert_eq!(flags("Claws starred unread"), (false, true, true, false));
    assert_eq!(flags("Claws not in marks"), (false, false, false, false));
    assert_eq!(flags("Claws sent"), (true, false, false, false));
    assert_eq!(flags("Claws sent unseen"), (false, false, false, false));
    assert!(flags("Claws draft").3);
    // Apple Mail: the plist's bits.
    assert_eq!(flags("Apple read starred"), (true, true, false, false));
    assert_eq!(flags("Apple nested"), (true, false, true, false));
    assert_eq!(flags("Apple draft"), (false, false, false, true));
    for gone in [
        "KMail deleted",
        "Claws deleted",
        "Apple deleted",
        "queued",
        "MH backup",
        "server copy",
        "evolution cache",
        "imap cache",
        "akonadi cache",
        "Apple IMAP cache",
    ] {
        let needle = format!("Subject: {gone}\n");
        assert!(
            !all.iter()
                .any(|g| g.raw.windows(needle.len()).any(|w| w == needle.as_bytes())),
            "{gone} must not be read"
        );
    }
}

#[test]
fn apple_mail_partial_messages() {
    let apps = scan(&Roots::under(&fixture("applemail"), Os::MacOs));
    let pop = &apps[0].local[1];
    let items: Vec<Item> = read(pop, Position::START).collect();
    let rebuilt = items
        .iter()
        .find_map(|i| match i {
            Item::Message(m)
                if String::from_utf8_lossy(&m.raw).contains("Subject: Apple partial\n") =>
            {
                Some(m.raw.clone())
            }
            _ => None,
        })
        .unwrap();
    let text = String::from_utf8(rebuilt).unwrap();
    assert!(
        text.contains("X-Apple-Content-Length: 12\n\nJVBERi0xLjQgeHl6\n--b1--\n"),
        "{text}"
    );
    let problems: Vec<&ProblemReason> = items
        .iter()
        .filter_map(|i| match i {
            Item::Problem { reason, bytes, .. } => {
                assert!(!bytes.is_empty(), "the bytes are kept");
                Some(reason)
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        problems,
        [
            &ProblemReason::MissingParts(vec!["2".into()]),
            &ProblemReason::BadEmlx
        ]
    );
}

/// Reads `store`, then reads again from each item's `next`: the rest must be the same.
fn check_resume(store: &LocalStore) {
    let full: Vec<Item> = read(store, Position::START).collect();
    for (k, item) in full.iter().enumerate() {
        let rest: Vec<Item> = read(store, item.next()).collect();
        assert_eq!(
            rest,
            full[k + 1..],
            "{} resumed after item {k}",
            store.label
        );
    }
    let counts = count(store, &AtomicBool::new(false)).unwrap();
    assert_eq!(counts.len(), store.folders.len());
    let counted: u64 = counts.iter().map(|c| c.messages).sum();
    assert_eq!(
        counted as usize,
        full.len(),
        "{}: count matches the items",
        store.label
    );
}

#[test]
fn resume_at_every_position() {
    let stores = fixture_stores();
    let formats: Vec<StoreFormat> = stores.iter().map(|s| s.format).collect();
    for format in [StoreFormat::Mbox, StoreFormat::Mh, StoreFormat::Emlx] {
        assert!(formats.contains(&format), "{format:?}");
    }
    for store in &stores {
        check_resume(store);
    }
    let out = tempfile::tempdir().unwrap();
    let source = local_folders();
    let eml = out.path().join("eml");
    copy(&source, &mut EmlWriter::create(&eml).unwrap());
    check_resume(&LocalStore::from_path(&eml).unwrap());
}

#[test]
fn a_cancelled_count_stops() {
    let store = local_folders();
    let cancel = AtomicBool::new(true);
    let error = count(&store, &cancel).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::Interrupted);
}

fn copy(store: &LocalStore, writer: &mut dyn MailWriter) {
    for item in read(store, Position::START) {
        if let Item::Message(m) = item {
            writer.add(&m.folder, &m.raw, m.flags).unwrap();
        }
    }
    writer.finish().unwrap();
}

fn sorted(mut list: Vec<Got>) -> Vec<Got> {
    list.sort();
    list
}

#[test]
fn round_trip_through_mbox() {
    let source = local_folders();
    let original = messages(&source);
    let out = tempfile::tempdir().unwrap();
    copy(&source, &mut MboxWriter::create(out.path()).unwrap());
    // Thunderbird's layout, which Thunderbird opens from Local Folders.
    assert!(out.path().join("Archives").is_file());
    assert!(out.path().join("Archives.sbd/2019").is_file());
    assert!(out.path().join("Archives.sbd/Ki%2Fds").is_file());
    let back = LocalStore::from_path(out.path()).unwrap();
    assert_eq!(back.format, StoreFormat::Mbox);
    assert_eq!(sorted(messages(&back)), sorted(original));
}

#[test]
fn round_trip_through_maildir() {
    let source = local_folders();
    let original = messages(&source);
    let out = tempfile::tempdir().unwrap();
    copy(&source, &mut MaildirWriter::create(out.path()).unwrap());
    assert!(out.path().join("cur").is_dir(), "the Inbox is the root");
    assert!(out.path().join(".Archives.2019/maildirfolder").is_file());
    let back = LocalStore::from_path(out.path()).unwrap();
    assert!(matches!(back.format, StoreFormat::Maildir { .. }));
    let expected: Vec<Got> = original
        .into_iter()
        .map(|g| Got {
            folder: g.folder.replace("Ki/ds", "Ki_ds"),
            ..g
        })
        .collect();
    assert_eq!(sorted(messages(&back)), sorted(expected));
}

#[test]
fn round_trip_through_eml() {
    let source = local_folders();
    let original = messages(&source);
    let out = tempfile::tempdir().unwrap();
    copy(&source, &mut EmlWriter::create(out.path()).unwrap());
    assert!(out.path().join("Inbox/000001.eml").is_file());
    let back = LocalStore::from_path(out.path()).unwrap();
    assert_eq!(back.format, StoreFormat::Eml);
    let expected: Vec<Got> = original
        .into_iter()
        .map(|g| Got {
            folder: g.folder.replace("Ki/ds", "Ki_ds"),
            ..g
        })
        .collect();
    assert_eq!(sorted(messages(&back)), sorted(expected));
}

/// Every file under `dir`.
fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            out.extend(files_under(&path));
        } else {
            out.push(path);
        }
    }
    out
}

#[test]
fn writers_stay_inside_their_folder() {
    let hostile: Vec<Vec<String>> = vec![
        vec!["..".into()],
        vec!["..".into(), "..".into(), "etc".into()],
        vec!["../escape".into()],
        vec!["a/../../b".into()],
        vec!["/abs".into()],
        vec!["nul\0name".into()],
        vec![".hidden".into()],
        vec![String::new()],
        vec!["x.sbd".into()],
        vec!["\\..\\win".into()],
    ];
    let raw = b"Subject: x\n\nbody\n";
    let parent = tempfile::tempdir().unwrap();
    let make = |name: &str, dir: &Path| -> Box<dyn MailWriter> {
        match name {
            "mbox" => Box::new(MboxWriter::create(dir).unwrap()),
            "maildir" => Box::new(MaildirWriter::create(dir).unwrap()),
            _ => Box::new(EmlWriter::create(dir).unwrap()),
        }
    };
    for name in ["mbox", "maildir", "eml"] {
        let dir = parent.path().join(name);
        let mut writer = make(name, &dir);
        for folder in &hostile {
            writer.add(folder, raw, Flags::default()).unwrap();
        }
        writer.finish().unwrap();
        let root = dir.canonicalize().unwrap();
        let files = files_under(&dir);
        assert!(files.len() >= hostile.len(), "{name}: {files:?}");
        for file in files {
            assert!(
                file.canonicalize().unwrap().starts_with(&root),
                "{name}: {file:?}"
            );
        }
    }
    let mut top: Vec<String> = std::fs::read_dir(parent.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    top.sort();
    assert_eq!(
        top,
        ["eml", "maildir", "mbox"],
        "nothing outside the export folders"
    );
}

#[test]
fn a_cut_export_leaves_no_final_file() {
    let raw = b"Subject: x\n\nbody\n";
    let dir = tempfile::tempdir().unwrap();
    {
        let mut writer = MboxWriter::create(dir.path()).unwrap();
        writer
            .add(&["Inbox".into()], raw, Flags::default())
            .unwrap();
        writer
            .add(&["A".into(), "B".into()], raw, Flags::default())
            .unwrap();
        // Dropped without `finish`: the export was cut.
    }
    let left: Vec<PathBuf> = files_under(dir.path());
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn an_export_never_replaces_a_file() {
    let raw = b"Subject: x\n\nbody\n";
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("Inbox"), "mine").unwrap();
    let mut writer = MboxWriter::create(dir.path()).unwrap();
    // The folder that is there stops the export at once, not at its end.
    let error = writer
        .add(&["Inbox".into()], raw, Flags::default())
        .unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
    drop(writer);
    assert_eq!(
        std::fs::read_to_string(dir.path().join("Inbox")).unwrap(),
        "mine"
    );

    // A file that comes while the export runs: no folder gets its final name.
    let late = tempfile::tempdir().unwrap();
    let mut writer = MboxWriter::create(late.path()).unwrap();
    for folder in ["Archive", "Inbox", "Sent"] {
        writer.add(&[folder.into()], raw, Flags::default()).unwrap();
    }
    std::fs::write(late.path().join("Inbox"), "mine").unwrap();
    let error = writer.finish().unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
    drop(writer);
    let left: Vec<String> = std::fs::read_dir(late.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(left, ["Inbox"], "a half export never looks final");
    assert_eq!(
        std::fs::read_to_string(late.path().join("Inbox")).unwrap(),
        "mine"
    );

    let eml = tempfile::tempdir().unwrap();
    std::fs::create_dir(eml.path().join("Inbox")).unwrap();
    std::fs::write(eml.path().join("Inbox/000001.eml"), "mine").unwrap();
    let mut writer = EmlWriter::create(eml.path()).unwrap();
    writer
        .add(&["Inbox".into()], raw, Flags::default())
        .unwrap();
    writer.finish().unwrap();
    assert_eq!(
        std::fs::read_to_string(eml.path().join("Inbox/000001.eml")).unwrap(),
        "mine"
    );
    assert!(eml.path().join("Inbox/000002.eml").is_file());
}

#[test]
fn picked_files_and_folders() {
    use hyperbox_migrate::{FromPathError, UnsupportedFormat};
    let dir = tempfile::tempdir().unwrap();
    let unsupported = |name: &str, bytes: &[u8]| {
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        match LocalStore::from_path(&path) {
            Err(FromPathError::Unsupported { format, hint }) => (format, hint),
            other => panic!("{name}: {other:?}"),
        }
    };
    let (format, hint) = unsupported("archive.pst", b"!BDN....");
    assert_eq!(format, UnsupportedFormat::Pst);
    assert!(hint.contains("readpst"));
    assert_eq!(
        unsupported("mail.olm", b"PK\x03\x04").0,
        UnsupportedFormat::Olm
    );
    assert_eq!(
        unsupported("abook.mab", b"// <!-- <mdb:mork").0,
        UnsupportedFormat::Mab
    );
    assert_eq!(
        unsupported("notes.txt", b"hello").0,
        UnsupportedFormat::Unknown
    );

    let mbox = dir.path().join("Saved.mbox");
    std::fs::write(&mbox, b"From a 00:00\nSubject: one\n\nx\n").unwrap();
    let store = LocalStore::from_path(&mbox).unwrap();
    assert_eq!(
        (store.format, store.folders[0].path.clone()),
        (StoreFormat::Mbox, vec!["Saved".into()])
    );
    assert_eq!(messages(&store).len(), 1);

    let eml = dir.path().join("one.eml");
    std::fs::write(&eml, b"Subject: one\n\nx\n").unwrap();
    let store = LocalStore::from_path(&eml).unwrap();
    assert_eq!(store.format, StoreFormat::Eml);
    assert_eq!(messages(&store)[0].flags, (false, false, false, false));

    // Apple Mail's own export: `Name.mbox/mbox`.
    let export = dir.path().join("Trip.mbox");
    std::fs::create_dir(&export).unwrap();
    std::fs::write(export.join("mbox"), b"From a 00:00\nSubject: trip\n\nx\n").unwrap();
    std::fs::write(export.join("table_of_contents"), b"\0\0").unwrap();
    let store = LocalStore::from_path(&export).unwrap();
    assert_eq!(
        (store.format, store.folders[0].path.clone()),
        (StoreFormat::Mbox, vec!["Trip".into()])
    );

    // A folder of Apple Mail's own `.mbox` folders, and a single one.
    let projects = fixture("applemail/Library/Mail/V10/Mailboxes/Projects.mbox");
    let store = LocalStore::from_path(&projects).unwrap();
    assert_eq!(store.format, StoreFormat::Emlx);
    let paths: Vec<String> = store.folders.iter().map(|f| f.path.join("/")).collect();
    assert_eq!(paths, ["Projects", "Projects/Sub"]);
    assert_eq!(messages(&store).len(), 3);

    // KMail's tree and a Claws MH folder, picked by hand.
    let kmail = LocalStore::from_path(&fixture("kmail/.local/share/local-mail")).unwrap();
    assert!(matches!(
        kmail.format,
        StoreFormat::Maildir {
            flavor: hyperbox_migrate::MaildirFlavor::Kde
        }
    ));
    let mh = LocalStore::from_path(&fixture("claws/Mail/inbox")).unwrap();
    assert_eq!(mh.format, StoreFormat::Mh);
    let paths: Vec<String> = mh.folders.iter().map(|f| f.path.join("/")).collect();
    assert_eq!(paths, ["inbox", "inbox/lists"]);
}

fn subjects(items: &[Item]) -> Vec<String> {
    items
        .iter()
        .map(|item| match item {
            Item::Message(m) => String::from_utf8_lossy(&m.raw)
                .lines()
                .find_map(|l| l.strip_prefix("Subject: ").map(str::to_owned))
                .unwrap_or_default(),
            other => format!("{other:?}"),
        })
        .collect()
}

fn one_folder(format: StoreFormat, location: &Path) -> LocalStore {
    LocalStore {
        label: "test".into(),
        format,
        root: location.to_path_buf(),
        folders: vec![hyperbox_migrate::LocalFolder {
            path: vec!["Inbox".into()],
            role: None,
            bytes: 0,
            location: location.to_path_buf(),
        }],
    }
}

#[test]
fn a_maildir_that_changes_between_runs_loses_nothing() {
    let dir = tempfile::tempdir().unwrap();
    for sub in ["cur", "new", "tmp"] {
        std::fs::create_dir(dir.path().join(sub)).unwrap();
    }
    let put = |name: &str, subject: &str| {
        let body = format!("Subject: {subject}\n\nx\n");
        std::fs::write(dir.path().join(name), body).unwrap();
    };
    put("cur/100.a:2,S", "a");
    put("new/200.b", "b");
    put("cur/300.c:2,S", "c");
    let store = one_folder(
        StoreFormat::Maildir {
            flavor: hyperbox_migrate::MaildirFlavor::Plain,
        },
        dir.path(),
    );
    let first: Vec<Item> = read(&store, Position::START).take(1).collect();
    assert_eq!(subjects(&first), ["a"]);

    // The other app runs on: it reads b (new/ to cur/), expunges a, and gets a new message.
    std::fs::rename(
        dir.path().join("new/200.b"),
        dir.path().join("cur/200.b:2,S"),
    )
    .unwrap();
    std::fs::remove_file(dir.path().join("cur/100.a:2,S")).unwrap();
    put("new/400.d", "d");
    let rest: Vec<Item> = read(&store, first[0].next()).collect();
    assert_eq!(subjects(&rest), ["b", "c", "d"]);
    let Item::Message(b) = &rest[0] else {
        unreachable!()
    };
    assert!(b.flags.seen, "b is read from its new name");
}

#[test]
fn a_file_that_moves_while_its_folder_is_read_is_read() {
    let dir = tempfile::tempdir().unwrap();
    for sub in ["cur", "new", "tmp"] {
        std::fs::create_dir(dir.path().join(sub)).unwrap();
    }
    let fill = || {
        for name in ["a", "b", "c"] {
            let path = dir.path().join(format!("new/{name}"));
            std::fs::write(path, format!("Subject: {name}\n\nx\n")).unwrap();
        }
    };
    let store = one_folder(
        StoreFormat::Maildir {
            flavor: hyperbox_migrate::MaildirFlavor::Plain,
        },
        dir.path(),
    );

    // The other app reads b (new/ to cur/) after the listing, before Hyperbox reads it.
    fill();
    let mut reader = read(&store, Position::START);
    let a = reader.next().unwrap();
    std::fs::rename(dir.path().join("new/b"), dir.path().join("cur/b:2,RS")).unwrap();
    let rest: Vec<Item> = reader.collect();
    assert_eq!(subjects(&[a]), ["a"]);
    assert_eq!(subjects(&rest), ["b", "c"]);
    let Item::Message(b) = &rest[0] else {
        unreachable!()
    };
    assert!(b.flags.answered, "b is read at its new name");

    // The other app removes b: it is skipped, and the rest reads.
    std::fs::remove_file(dir.path().join("cur/b:2,RS")).unwrap();
    fill();
    let mut reader = read(&store, Position::START);
    reader.next().unwrap();
    std::fs::remove_file(dir.path().join("new/b")).unwrap();
    let rest: Vec<Item> = reader.collect();
    assert!(matches!(rest[0], Item::Skipped { .. }), "{rest:?}");
    assert_eq!(subjects(&rest[1..]), ["c"]);
}

#[test]
fn an_mbox_that_changes_between_runs_loses_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Inbox");
    let message = |subject: &str| {
        format!("From - Mon Jan  1 00:00:00 2024\nSubject: {subject}\n\nbody {subject}\n\n")
    };
    let all = |names: &[&str]| names.iter().map(|n| message(n)).collect::<String>();
    std::fs::write(&path, all(&["one", "two", "three"])).unwrap();
    let store = one_folder(StoreFormat::Mbox, &path);
    let first: Vec<Item> = read(&store, Position::START).take(2).collect();
    assert_eq!(subjects(&first), ["one", "two"]);

    // Thunderbird appends a message: the run goes on where it was.
    std::fs::write(&path, all(&["one", "two", "three", "four"])).unwrap();
    let rest: Vec<Item> = read(&store, first[1].next()).collect();
    assert_eq!(subjects(&rest), ["three", "four"]);

    // Thunderbird compacts the file (one is gone): the offset no longer holds, so the folder
    // is read again from its start, and the import finds the messages it has by their hash.
    std::fs::write(&path, all(&["two", "three", "four", "five"])).unwrap();
    let rest: Vec<Item> = read(&store, first[1].next()).collect();
    assert_eq!(subjects(&rest), ["two", "three", "four", "five"]);

    // A file cut shorter than the offset.
    std::fs::write(&path, all(&["one"])).unwrap();
    let rest: Vec<Item> = read(&store, first[1].next()).collect();
    assert_eq!(subjects(&rest), ["one"]);
}

#[test]
fn an_error_that_can_pass_stops_the_run_where_it_is() {
    // Reading this file at offset 0 fails with EIO, as a failing disk does.
    let mem = Path::new("/proc/self/mem");
    if !mem.exists() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let inbox = dir.path().join("Inbox");
    std::fs::write(&inbox, "From a 00:00\nSubject: one\n\nx\n").unwrap();
    let mut store = one_folder(StoreFormat::Mbox, &inbox);
    let mut failing = store.folders[0].clone();
    failing.path = vec!["Failing".into()];
    failing.location = mem.to_path_buf();
    store.folders.insert(0, failing);
    let items: Vec<Item> = read(&store, Position::START).collect();
    let [Item::Stopped { folder, at, .. }] = &items[..] else {
        panic!("{items:?}");
    };
    assert_eq!(folder, &["Failing"]);
    assert_eq!(*at, Position::START, "Continue tries the same place again");

    // A loop of links does not pass: it is a problem, and the run goes on.
    let looped = dir.path().join("loop");
    std::os::unix::fs::symlink(&looped, &looped).unwrap();
    store.folders[0].location = looped;
    let items: Vec<Item> = read(&store, Position::START).collect();
    assert!(matches!(
        &items[0],
        Item::Problem {
            reason: ProblemReason::Io(_),
            ..
        }
    ));
    assert_eq!(subjects(&items[1..]), ["one"]);
}

#[test]
fn names_that_are_not_utf8_are_read() {
    use std::os::unix::ffi::OsStrExt;
    let dir = tempfile::tempdir().unwrap();
    let latin1 = |name: &[u8]| dir.path().join(std::ffi::OsStr::from_bytes(name));
    std::fs::write(dir.path().join("a.eml"), "Subject: a\n\nx\n").unwrap();
    // macOS file systems refuse such names; there is nothing to read then.
    if std::fs::write(latin1(b"R\xe9sum\xe9.eml"), "Subject: resume\n\nx\n").is_err() {
        return;
    }
    std::fs::create_dir(latin1(b"Caf\xe9")).unwrap();
    std::fs::write(latin1(b"Caf\xe9/x.eml"), "Subject: cafe\n\nx\n").unwrap();
    let store = LocalStore::from_path(dir.path()).unwrap();
    let all = messages(&store);
    let mut found: Vec<(String, String)> = all
        .iter()
        .map(|g| {
            let text = String::from_utf8_lossy(&g.raw).into_owned();
            (g.folder.clone(), text.lines().next().unwrap().to_owned())
        })
        .collect();
    found.sort();
    let top = store.folders[0].path.join("/");
    let mut expected = vec![
        (top.clone(), "Subject: a".to_owned()),
        (top.clone(), "Subject: resume".to_owned()),
        (format!("{top}/Caf\u{fffd}"), "Subject: cafe".to_owned()),
    ];
    expected.sort();
    assert_eq!(found, expected);
}

#[test]
fn an_envelope_line_at_the_start_of_a_file_is_not_kept() {
    // Older Thunderbird maildir stores and some delivery agents write it.
    let dir = tempfile::tempdir().unwrap();
    for sub in ["cur", "new", "tmp"] {
        std::fs::create_dir(dir.path().join(sub)).unwrap();
    }
    std::fs::write(
        dir.path().join("cur/1.a:2,S"),
        "From - Mon Jan  1 00:00:00 2024\nSubject: old\n\nx\n",
    )
    .unwrap();
    let store = one_folder(
        StoreFormat::Maildir {
            flavor: hyperbox_migrate::MaildirFlavor::Thunderbird,
        },
        dir.path(),
    );
    assert_eq!(messages(&store)[0].raw, b"Subject: old\n\nx\n");
}

#[test]
fn any_mbox_file_is_a_folder_whatever_its_name() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["Inbox", "Logs.txt", "Receipts 2023.dat", "notes.bak"] {
        std::fs::write(
            dir.path().join(name),
            format!("From - Mon Jan  1 00:00:00 2024\nSubject: {name}\n\nx\n"),
        )
        .unwrap();
    }
    for side in ["Inbox.msf", "msgFilterRules.dat", "popstate.dat"] {
        std::fs::write(dir.path().join(side), "version=9\n").unwrap();
    }
    let store = LocalStore::from_path(dir.path()).unwrap();
    let mut names: Vec<String> = store.folders.iter().map(|f| f.path.join("/")).collect();
    names.sort();
    assert_eq!(
        names,
        ["Inbox", "Logs.txt", "Receipts 2023.dat", "notes.bak"]
    );
}
