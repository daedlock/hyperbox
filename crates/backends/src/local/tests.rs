use super::*;
use hyperbox_store::SqliteStore;

/// A message with a text body and one attached file, from example.com.
pub(crate) fn mail(n: u32, status: &str) -> Vec<u8> {
    format!(
        "From: Lina <lina@example.com>\r\n\
         To: Sam <sam@example.org>\r\n\
         Subject: Invoice {n}\r\n\
         {status}\
         Message-ID: <invoice-{n}@example.com>\r\n\
         Date: Tue, 1 Dec 2026 10:00:00 +0000\r\n\
         MIME-Version: 1.0\r\n\
         Content-Type: multipart/mixed; boundary=\"b\"\r\n\
         \r\n\
         --b\r\n\
         Content-Type: text/plain\r\n\
         \r\n\
         Status: this line is in the body\r\n\
         --b\r\n\
         Content-Type: application/octet-stream\r\n\
         Content-Disposition: attachment; filename=\"invoice-{n}.bin\"\r\n\
         Content-Transfer-Encoding: base64\r\n\
         \r\n\
         aGVsbG8=\r\n\
         --b--\r\n"
    )
    .into_bytes()
}

fn item(folder: &[&str], raw: Vec<u8>) -> ImportItem {
    ImportItem {
        folder: folder.iter().map(|s| (*s).to_owned()).collect(),
        role: None,
        raw,
        flags: Flags::default(),
    }
}

fn local_store() -> (SqliteStore, AccountId) {
    let mut store = SqliteStore::in_memory().unwrap();
    let id = store.add_account(&account(1)).unwrap();
    store.set_folders(id, &first_folders()).unwrap();
    (store, id)
}

#[test]
fn normalize_removes_only_the_status_headers_of_the_header_section() {
    let raw = b"Subject: a\nstatus: RO\nX-Mozilla-Status: 0001\nX-Mozilla-Status2: 00000000\n\
        X-Mozilla-Keys:                 \n   folded keys\nX-Status: F\nX-Statusbar: kept\n\
        To: b@example.org\n\nStatus: body\n";
    assert_eq!(
        &*normalize(raw),
        b"Subject: a\nX-Statusbar: kept\nTo: b@example.org\n\nStatus: body\n"
    );
    let clean = b"Subject: a\r\n\r\nX-Status: body\r\n";
    assert!(matches!(normalize(clean), Cow::Borrowed(_)));
    assert_eq!(
        &*normalize(b"Status: R\r\nSubject: a\r\n"),
        b"Subject: a\r\n"
    );
    assert_eq!(&*normalize(b""), b"");
}

#[test]
fn the_same_message_with_another_read_state_has_the_same_id() {
    let unread = mail(1, "X-Mozilla-Status: 0000\r\nStatus: O\r\n");
    let read = mail(1, "X-Mozilla-Status: 0001\r\nStatus: RO\r\nX-Status: A\r\n");
    let plain = mail(1, "");
    assert_eq!(message_id(&unread), message_id(&read));
    assert_eq!(message_id(&read), message_id(&plain));
    assert_ne!(message_id(&plain), message_id(&mail(2, "")));
    assert!(is_id(&message_id(&plain)));
}

#[test]
fn put_writes_once_and_read_and_remove_follow_it() {
    let home = tempfile::tempdir().unwrap();
    let mailbox = LocalMailbox::new(home.path());
    let raw = mail(1, "X-Mozilla-Status: 0001\r\n");
    let id = mailbox.put(&raw).unwrap();
    assert_eq!(id, message_id(&raw));
    let path = home
        .path()
        .join("local-mail")
        .join(&id[..2])
        .join(format!("{id}.eml"));
    assert_eq!(fs::read(&path).unwrap(), mail(1, ""));
    let written = fs::metadata(&path).unwrap().modified().unwrap();
    assert_eq!(mailbox.put(&mail(1, "Status: RO\r\n")).unwrap(), id);
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), written);
    assert_eq!(mailbox.read(&id).unwrap(), mail(1, ""));
    // Only the files of the mailbox and nothing else.
    assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    mailbox.remove(&id).unwrap();
    mailbox.remove(&id).unwrap();
    assert!(matches!(mailbox.read(&id), Err(Error::NotFound(_))));
    assert!(matches!(
        mailbox.read("../../etc/passwd"),
        Err(Error::NotFound(_))
    ));
}

#[test]
fn sweep_removes_files_and_temporary_files_with_no_row_and_nothing_else() {
    let home = tempfile::tempdir().unwrap();
    let mailbox = LocalMailbox::new(home.path());
    let kept = mailbox.put(&mail(1, "")).unwrap();
    let orphan = mailbox.put(&mail(2, "")).unwrap();
    let dir = home.path().join("local-mail");
    let temporary = dir.join(&kept[..2]).join(format!(".{kept}.1-1.tmp"));
    fs::write(&temporary, b"cut").unwrap();
    let foreign = dir.join("notes.txt");
    fs::write(&foreign, b"not ours").unwrap();
    let keep = HashSet::from([kept.clone()]);
    assert_eq!(mailbox.sweep(&keep).unwrap(), 2);
    assert!(mailbox.read(&kept).is_ok());
    assert!(matches!(mailbox.read(&orphan), Err(Error::NotFound(_))));
    assert!(!temporary.exists());
    assert!(foreign.exists());
    assert_eq!(mailbox.sweep(&keep).unwrap(), 0);
    assert_eq!(
        LocalMailbox::new(&home.path().join("none"))
            .sweep(&keep)
            .unwrap(),
        0
    );
}

#[test]
fn an_import_done_twice_adds_nothing_the_second_time() {
    let home = tempfile::tempdir().unwrap();
    let mailbox = LocalMailbox::new(home.path());
    let (mut store, id) = local_store();
    let items = vec![
        ImportItem {
            role: Some(FolderRole::Inbox),
            flags: Flags {
                seen: true,
                starred: true,
                ..Flags::default()
            },
            ..item(
                &["Local Folders", "Inbox"],
                mail(1, "X-Mozilla-Status: 0005\r\n"),
            )
        },
        item(&["Local Folders", "Invoices", "2024"], mail(2, "")),
        // The same message in a second folder of the same batch.
        item(
            &["Local Folders", "Invoices", "2024"],
            mail(1, "Status: RO\r\n"),
        ),
        item(&["Local Folders", "Invoices", "2024"], Vec::new()),
    ];
    let first = prepare(&mailbox, id, &items)
        .unwrap()
        .save(&mut store)
        .unwrap();
    assert_eq!(
        first,
        BatchResult {
            added: 2,
            existing: 0,
            unreadable: vec![3]
        }
    );
    let second = prepare(&mailbox, id, &items)
        .unwrap()
        .save(&mut store)
        .unwrap();
    assert_eq!(
        second,
        BatchResult {
            added: 0,
            existing: 2,
            unreadable: vec![3]
        }
    );

    let folders = store.folders(id).unwrap();
    let names: Vec<(&str, Option<FolderRole>)> =
        folders.iter().map(|f| (f.name.as_str(), f.role)).collect();
    assert_eq!(
        names,
        [
            ("Trash", Some(FolderRole::Trash)),
            ("Local Folders/Inbox", Some(FolderRole::Inbox)),
            ("Local Folders/Invoices/2024", None),
        ]
    );
    assert_eq!(
        folder_path(&folders[2].remote_id).unwrap(),
        ["Local Folders", "Invoices", "2024"]
    );
    let one = message_id(&mail(1, ""));
    let (flags, held) = store.message_state(id, &one).unwrap().unwrap();
    assert!(flags.seen && flags.starred && !flags.answered);
    assert_eq!(held, vec![folders[1].id, folders[2].id]);
    let mut ids = store.remote_ids(id).unwrap();
    ids.sort();
    let mut files = vec![one, message_id(&mail(2, ""))];
    files.sort();
    assert_eq!(ids, files);
    assert_eq!(sweep(&mailbox, &store).unwrap(), 0);
}

#[test]
fn only_the_account_on_this_computer_takes_imported_mail() {
    let home = tempfile::tempdir().unwrap();
    let mailbox = LocalMailbox::new(home.path());
    let mut store = SqliteStore::in_memory().unwrap();
    let mut other = account(2);
    other.mail.backend = MailBackend::GmailRest;
    let other = store.add_account(&other).unwrap();
    let batch = prepare(&mailbox, other, &[item(&["A"], mail(1, ""))]).unwrap();
    assert!(matches!(batch.save(&mut store), Err(Error::Invalid(_))));
    assert!(store.remote_ids(other).unwrap().is_empty());
    assert!(matches!(
        prepare(&mailbox, other, &[item(&[], mail(1, ""))]),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        prepare(&mailbox, other, &[item(&["A", ""], mail(1, ""))]),
        Err(Error::Invalid(_))
    ));
}

#[test]
fn an_account_with_no_local_mail_left_loses_every_file_at_the_sweep() {
    let home = tempfile::tempdir().unwrap();
    let mailbox = LocalMailbox::new(home.path());
    let (mut store, id) = local_store();
    prepare(&mailbox, id, &[item(&["A"], mail(1, ""))])
        .unwrap()
        .save(&mut store)
        .unwrap();
    store.remove_account(id).unwrap();
    assert_eq!(sweep(&mailbox, &store).unwrap(), 1);
}

#[tokio::test]
async fn the_source_reads_the_files_and_changes_nothing_else() {
    let home = tempfile::tempdir().unwrap();
    let mailbox = Arc::new(LocalMailbox::new(home.path()));
    let id = mailbox.put(&mail(1, "")).unwrap();
    let source = LocalSource::new(Arc::clone(&mailbox));
    assert_eq!(source.body(&id).await.unwrap(), mail(1, ""));
    let (meta, _) = hyperbox_mime::parse(&mail(1, ""), AccountId(1), &id, None).unwrap();
    let file = meta.attachments.iter().find(|a| !a.inline).unwrap();
    assert_eq!(source.attachment(&id, &file.part).await.unwrap(), b"hello");
    assert!(matches!(
        source.attachment(&id, "9").await,
        Err(Error::NotFound(_))
    ));
    assert!(matches!(
        source.body(&message_id(b"x")).await,
        Err(Error::NotFound(_))
    ));
    let trash = Action::Trash {
        remote_id: id.clone(),
    };
    assert_eq!(source.apply(&trash).await.unwrap(), Applied::Unchanged);
    assert!(matches!(
        source.sync(None, 50).await,
        Err(Error::Rejected(_))
    ));
    assert!(matches!(source.folders().await, Err(Error::Rejected(_))));
    let caps = source.connect().await.unwrap();
    assert_eq!(caps.push, PushKind::None);
    assert!(!caps.server_search && !caps.draft_mirror);
    let sent = NoSending.send(b"To: a@example.org\r\n\r\nx", None).await;
    assert!(matches!(sent, Err(Error::Rejected(_))));
}

/// xorshift64*: seeded, so a failure repeats.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// Bytes of other apps never panic the import: every cut and random changes of a message, and
/// random header soup, through `normalize`, `prepare` and `save`.
#[test]
fn untrusted_bytes_never_panic_the_import() {
    let home = tempfile::tempdir().unwrap();
    let mailbox = LocalMailbox::new(home.path());
    let (mut store, id) = local_store();
    let base = mail(1, "X-Mozilla-Status: 0001\r\n X-Folded\r\n");
    let mut inputs: Vec<Vec<u8>> = (0..=base.len())
        .step_by(7)
        .map(|end| base[..end].to_vec())
        .collect();
    let mut rng = Rng(0x10ca_1001);
    let pieces: [&[u8]; 9] = [
        b"Status:",
        b"X-Status: ",
        b"\r\n",
        b"\n",
        b" ",
        b"\t",
        b":",
        b"\xff\xfe",
        b"x-mozilla-keys",
    ];
    for _ in 0..400 {
        let mut raw = base.clone();
        for _ in 0..rng.below(6) {
            let at = rng.below(raw.len() + 1);
            raw.splice(at..at, pieces[rng.below(pieces.len())].iter().copied());
        }
        if rng.below(3) == 0 {
            let at = rng.below(raw.len());
            raw[at] = rng.next() as u8;
        }
        inputs.push(raw);
        let soup: Vec<u8> = (0..rng.below(80))
            .flat_map(|_| pieces[rng.below(pieces.len())].iter().copied())
            .collect();
        inputs.push(soup);
    }
    for chunk in inputs.chunks(25) {
        for raw in chunk {
            let normal = normalize(raw);
            assert!(normal.len() <= raw.len());
            assert_eq!(normalize(&normal), normal, "normalize is stable");
        }
        let items: Vec<ImportItem> = chunk
            .iter()
            .map(|raw| item(&["Fuzz"], raw.clone()))
            .collect();
        let result = prepare(&mailbox, id, &items)
            .unwrap()
            .save(&mut store)
            .unwrap();
        assert!(result.added + result.existing + result.unreadable.len() <= items.len());
    }
    let ids: HashSet<String> = store.remote_ids(id).unwrap().into_iter().collect();
    for remote_id in &ids {
        assert_eq!(&message_id(&mailbox.read(remote_id).unwrap()), remote_id);
    }
    assert_eq!(sweep(&mailbox, &store).unwrap(), 0);
}
