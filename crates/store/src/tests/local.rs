//! The Account on this computer (contract v19).
use super::*;

fn local_account() -> Account {
    let none = CredentialRef::NoSecret;
    Account {
        address: String::new(),
        name: "On this computer".into(),
        profile: ProfileId::Local,
        mail: ServiceConfig::new(MailBackend::Local, none.clone()),
        submit: ServiceConfig::new(SubmitBackend::NoSending, none),
        ..imap_account(5)
    }
}

#[test]
fn there_is_one_local_account_and_it_survives_a_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.sqlite");
    let mut store = SqliteStore::open(&path).unwrap();
    store.add_account(&imap_account(1)).unwrap();
    let id = store.add_account(&local_account()).unwrap();
    assert!(matches!(
        store.add_account(&local_account()),
        Err(hyperbox_core::contract::Error::Invalid(_))
    ));
    // Other accounts are not limited.
    store.add_account(&imap_account(2)).unwrap();
    drop(store);

    let store = SqliteStore::open(&path).unwrap();
    let saved = store.accounts().unwrap();
    assert_eq!(saved.len(), 3);
    let local = saved.iter().find(|a| a.id == id).unwrap();
    assert_eq!(
        *local,
        Account {
            id,
            ..local_account()
        }
    );
    assert!(local.is_local());
    assert_eq!(saved.iter().filter(|a| a.is_local()).count(), 1);
}

#[test]
fn folder_messages_page_through_each_folder_in_order() {
    let mut store = SqliteStore::in_memory().unwrap();
    let account = store.add_account(&local_account()).unwrap();
    let other = store.add_account(&imap_account(1)).unwrap();
    let folders = store
        .set_folders(
            account,
            &[
                folder("[\"Inbox\"]", "Inbox", Some(FolderRole::Inbox)),
                folder("[\"Invoices\"]", "Invoices", None),
            ],
        )
        .unwrap();
    let theirs = store
        .set_folders(other, &[folder("INBOX", "Inbox", Some(FolderRole::Inbox))])
        .unwrap();
    let (inbox, invoices) = (folders[0].id, folders[1].id);
    let mut add = |account, id: &str, folders: Vec<FolderId>, flags| {
        let meta = MessageMeta {
            folders,
            flags,
            ..message(account, id)
        };
        store.upsert_message(&meta, &text("")).unwrap()
    };
    let read = Flags {
        seen: true,
        ..Flags::default()
    };
    let a = add(account, "a", vec![invoices], read);
    let b = add(account, "b", vec![inbox], Flags::default());
    let c = add(account, "c", vec![inbox, invoices], read);
    add(other, "x", vec![theirs[0].id], read);

    let mut seen = Vec::new();
    let mut after = None;
    loop {
        let page = store.folder_messages(account, after, 2).unwrap();
        let Some(last) = page.last() else { break };
        after = Some((last.folder, last.message));
        seen.extend(
            page.into_iter()
                .map(|m| (m.folder, m.message, m.remote_id, m.flags)),
        );
    }
    assert_eq!(
        seen,
        vec![
            (inbox, b, "b".to_owned(), Flags::default()),
            (inbox, c, "c".to_owned(), read),
            (invoices, a, "a".to_owned(), read),
            (invoices, c, "c".to_owned(), read),
        ]
    );
}

/// The account on this computer has no address: mail with no sender address in another account
/// is not taken for the person's own, and still notifies.
#[test]
fn the_empty_address_of_the_local_account_is_no_own_address() {
    let mut f = fixture();
    f.store.add_account(&local_account()).unwrap();
    let meta = MessageMeta {
        from: Address {
            name: None,
            email: String::new(),
        },
        folders: vec![f.inbox],
        ..message(f.account, "nobody")
    };
    let id = f.add(&meta);
    let notices = f.store.notification_mail(f.account, &[id]).unwrap();
    assert_eq!(notices.len(), 1);
}
