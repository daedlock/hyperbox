use std::sync::Arc;
use std::time::Duration;

use hyperbox_auth::MemorySecrets;
use hyperbox_sync::AccountState;

use super::*;
use crate::service::tests::real_service;

fn mail(n: u32, status: &str) -> Vec<u8> {
    format!(
        "From: Lina <lina@example.com>\r\nTo: sam@example.org\r\nSubject: Note {n}\r\n{status}\
         Message-ID: <note-{n}@example.com>\r\nDate: Tue, 1 Dec 2026 10:00:00 +0000\r\n\r\nNote {n}\r\n"
    )
    .into_bytes()
}

fn item(folder: &[&str], role: Option<FolderRole>, raw: Vec<u8>, seen: bool) -> ImportItem {
    ImportItem {
        folder: folder.iter().map(|s| (*s).to_owned()).collect(),
        role,
        raw,
        flags: Flags {
            seen,
            ..Flags::default()
        },
    }
}

/// The calls the import and export flows use, on a real-mode service, and a restart.
#[test]
fn the_account_on_this_computer_imports_exports_and_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let secrets = Arc::new(MemorySecrets::new());
    let service = real_service(dir.path(), secrets.clone());
    let id = service.runtime.block_on(async {
        assert_eq!(service.local_account(false).await.unwrap(), None);
        let id = service.local_account(true).await.unwrap().unwrap();
        assert_eq!(service.local_account(true).await.unwrap(), Some(id));
        assert_eq!(service.local_account(false).await.unwrap(), Some(id));
        assert_eq!(
            service.accounts().iter().filter(|a| a.is_local()).count(),
            1
        );

        let items = vec![
            item(
                &["Local Folders", "Inbox"],
                Some(FolderRole::Inbox),
                mail(1, "Status: RO\r\n"),
                true,
            ),
            item(
                &["Local Folders", "Invoices", "2024"],
                None,
                mail(2, ""),
                false,
            ),
            item(
                &["Local Folders", "Inbox"],
                Some(FolderRole::Inbox),
                mail(3, ""),
                false,
            ),
        ];
        let first = service.import_batch(id, items.clone()).await.unwrap();
        assert_eq!((first.added, first.existing), (3, 0));
        // The same mail again, its read state written by the other app in another header.
        let again: Vec<ImportItem> = items
            .into_iter()
            .map(|mut i| {
                let n = if i.raw == mail(1, "Status: RO\r\n") {
                    1
                } else {
                    0
                };
                if n == 1 {
                    i.raw = mail(1, "X-Mozilla-Status: 0001\r\n");
                }
                i
            })
            .collect();
        let second = service.import_batch(id, again).await.unwrap();
        assert_eq!((second.added, second.existing), (0, 3));

        // The export: folder by folder, in import order, a page at a time.
        let mut seen = Vec::new();
        let mut from = None;
        loop {
            let page = service.local_messages(id, from, 2).await.unwrap();
            seen.extend(
                page.messages
                    .iter()
                    .map(|m| (m.folder.join("/"), m.role, m.raw.clone(), m.flags.seen)),
            );
            if page.messages.is_empty() {
                break;
            }
            from = page.next;
        }
        assert_eq!(
            seen,
            vec![
                (
                    "Local Folders/Inbox".to_owned(),
                    Some(FolderRole::Inbox),
                    mail(1, ""),
                    true
                ),
                (
                    "Local Folders/Inbox".to_owned(),
                    Some(FolderRole::Inbox),
                    mail(3, ""),
                    false
                ),
                (
                    "Local Folders/Invoices/2024".to_owned(),
                    None,
                    mail(2, ""),
                    false
                ),
            ]
        );

        // The loop of the account never syncs, signs in or fails.
        for _ in 0..50 {
            if service.engine.account_state(id).is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(service.engine.account_state(id), Some(AccountState::Idle));

        let gone = hyperbox_backends::local::message_id(&mail(3, ""));
        assert_eq!(
            service
                .remove_local_messages(id, vec![gone.clone()])
                .await
                .unwrap(),
            1
        );
        let mailbox = hyperbox_backends::local::LocalMailbox::new(dir.path());
        assert!(matches!(mailbox.read(&gone), Err(Error::NotFound(_))));

        // A file a cut import left, with no row: its journal names it.
        let _cut = mailbox
            .journal(&[hyperbox_backends::local::message_id(&mail(9, ""))])
            .unwrap();
        mailbox.put(&mail(9, "")).unwrap();
        service.engine.shutdown().await;
        id
    });
    drop(service);

    let after = real_service(dir.path(), secrets);
    after.runtime.block_on(async {
        let mailbox = hyperbox_backends::local::LocalMailbox::new(dir.path());
        let orphan = hyperbox_backends::local::message_id(&mail(9, ""));
        assert!(
            matches!(mailbox.read(&orphan), Err(Error::NotFound(_))),
            "the start sweep removed it"
        );
        for n in [1, 2] {
            assert!(
                mailbox
                    .read(&hyperbox_backends::local::message_id(&mail(n, "")))
                    .is_ok()
            );
        }
        assert_eq!(after.local_account(false).await.unwrap(), Some(id));
        let page = after.local_messages(id, None, 10).await.unwrap();
        assert_eq!(page.messages.len(), 2);
        // The other calls refuse an account with a server, and the demo has none.
        assert!(matches!(
            after.import_batch(AccountId(id.0 + 100), Vec::new()).await,
            Err(Error::Invalid(_))
        ));
        after.engine.shutdown().await;
    });
}

fn all_pages(service: &Service, id: AccountId) -> LocalPage {
    service.runtime.block_on(async {
        let mut all = LocalPage::default();
        let mut from = None;
        loop {
            let page = service.local_messages(id, from, 2).await.unwrap();
            if page.messages.is_empty() && page.missing.is_empty() {
                return all;
            }
            all.messages.extend(page.messages);
            all.missing.extend(page.missing);
            from = page.next;
        }
    })
}

/// The files are the only copy of this mail. A store that is deleted (the usual fix for a
/// broken cache of server mail) loses no file, and the mail comes back with the account; a file
/// that is gone does not stop an export; the removal of the account deletes its files, and says
/// how many messages go first.
#[test]
fn the_mail_on_this_computer_outlives_its_store_and_goes_only_with_its_account() {
    let dir = tempfile::tempdir().unwrap();
    let secrets = Arc::new(MemorySecrets::new());
    let service = real_service(dir.path(), secrets.clone());
    let mailbox = hyperbox_backends::local::LocalMailbox::new(dir.path());
    let ids: Vec<String> = (1..=3)
        .map(|n| hyperbox_backends::local::message_id(&mail(n, "")))
        .collect();
    service.runtime.block_on(async {
        let id = service.local_account(true).await.unwrap().unwrap();
        let items = (1..=3)
            .map(|n| item(&["Local Folders", "Notes"], None, mail(n, ""), false))
            .collect();
        assert_eq!(service.import_batch(id, items).await.unwrap().added, 3);
        service.engine.shutdown().await;
    });
    drop(service);

    for name in ["mail.sqlite", "mail.sqlite-wal", "mail.sqlite-shm"] {
        let _ = std::fs::remove_file(dir.path().join(name));
    }
    let service = real_service(dir.path(), secrets.clone());
    let id = service.runtime.block_on(async {
        assert_eq!(service.local_account(false).await.unwrap(), None);
        for id in &ids {
            assert!(mailbox.read(id).is_ok(), "the start kept every file");
        }
        service.local_account(true).await.unwrap().unwrap()
    });
    let page = all_pages(&service, id);
    let mut back: Vec<String> = page
        .messages
        .iter()
        .map(|m| {
            assert_eq!(m.folder, ["Recovered"]);
            assert!(m.flags.seen);
            hyperbox_backends::local::message_id(&m.raw)
        })
        .collect();
    back.sort();
    let mut want = ids.clone();
    want.sort();
    assert_eq!(back, want, "the account took its files back");

    // A file that is gone: the export names it and goes on.
    std::fs::remove_file(
        dir.path()
            .join("local-mail")
            .join(&ids[1][..2])
            .join(format!("{}.eml", ids[1])),
    )
    .unwrap();
    let page = all_pages(&service, id);
    assert_eq!(page.messages.len(), 2);
    assert_eq!(
        page.missing,
        vec![MissingMessage {
            folder: vec!["Recovered".into()],
            subject: "Note 2".into()
        }]
    );

    service.runtime.block_on(async {
        assert_eq!(service.local_message_count(id).await, 3);
        service.remove_account(id).await.unwrap();
        for id in &ids {
            assert!(matches!(mailbox.read(id), Err(Error::NotFound(_))));
        }
        assert_eq!(service.local_account(false).await.unwrap(), None);
        service.engine.shutdown().await;
    });
}
