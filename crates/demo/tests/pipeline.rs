//! The demo through the real pipeline: sync → `hyperbox_mime::parse` → `SqliteStore` → the
//! Unified Inbox and the reader, as the app reads them.

mod common;

use std::collections::HashMap;

use common::{TODAY, block_on, clock, paragraphs, row_day, sync_all};
use hyperbox_core::contract::model::{AccountId, Folder, MessageBody, MessageMeta};
use hyperbox_core::contract::query::Query;
use hyperbox_core::contract::source::{MailSource, RemoteMessage};
use hyperbox_core::contract::store::{Page, Store};
use hyperbox_core::demo::demo;
use hyperbox_demo::{DemoSource, demo_accounts};
use hyperbox_store::SqliteStore;

/// What the sync engine does with a new Message: parse it and fill what the source knows.
fn to_store(
    message: &RemoteMessage,
    account: AccountId,
    folders: &[Folder],
) -> (MessageMeta, MessageBody) {
    let (mut meta, body) =
        hyperbox_mime::parse(&message.raw, account, &message.remote_id, message.received)
            .expect("demo mail parses");
    meta.provider_thread = message.provider_thread.clone();
    meta.flags = message.flags;
    meta.folders = message
        .folders
        .iter()
        .map(|remote| {
            folders
                .iter()
                .find(|f| f.remote_id == *remote)
                .expect("a listed Folder")
                .id
        })
        .collect();
    (meta, body)
}

/// A store with the three demo Accounts synced, and the tone of each Account id.
fn synced() -> (SqliteStore, HashMap<AccountId, u8>) {
    let mut store = SqliteStore::in_memory().unwrap();
    let mut tones = HashMap::new();
    for account in demo_accounts() {
        let id = store.add_account(&account).unwrap();
        tones.insert(id, account.tone);
        let source = DemoSource::new(account.tone);
        let folders = store
            .set_folders(id, &block_on(source.folders()).unwrap())
            .unwrap();
        for page in sync_all(&source, 4) {
            let batch: Vec<_> = page.iter().map(|m| to_store(m, id, &folders)).collect();
            store.upsert_messages(&batch).unwrap();
        }
    }
    (store, tones)
}

#[test]
fn unified_inbox_is_the_approved_list() {
    let (store, tones) = synced();
    let page = Page {
        before: None,
        limit: 100,
    };
    let rows = store.threads(&Query::unified_inbox(), page).unwrap();
    let demo = demo();
    assert_eq!(rows.len(), demo.threads.len());
    assert_eq!(rows.len(), 16);
    for (n, (row, summary)) in rows.iter().zip(&demo.threads).enumerate() {
        let what = &summary.subject;
        assert_eq!(row.subject, summary.subject, "row {n}");
        assert_eq!(tones[&row.account], summary.account, "{what}");
        assert_eq!(
            row.senders[0].name.as_deref(),
            Some(summary.from.as_str()),
            "{what}"
        );
        assert_eq!(row.count, summary.count, "{what}");
        assert_eq!(row.unread, summary.unread, "{what}");
        assert_eq!(row.automated, summary.automated, "{what}");
        assert!(!row.starred, "{what}");
        // Thread 1 carries the reader's itinerary (see the task notes); the list row of the
        // approved screen shows no attachment.
        assert_eq!(row.has_attachments, summary.attachment || n == 0, "{what}");
        assert_eq!(row.date - row.date % common::DAY, row_day(&summary.time));
        if let Some(clock) = clock(&summary.time) {
            assert_eq!(row.date, TODAY + clock, "{what}");
        }
        if n > 0 {
            assert_eq!(row.snippet, summary.snippet, "{what}");
        }
    }
}

#[test]
fn thread_one_is_the_approved_reader() {
    let (store, tones) = synced();
    let page = Page {
        before: None,
        limit: 1,
    };
    let row = store.threads(&Query::unified_inbox(), page).unwrap()[0].clone();
    let demo = demo();
    let reader = demo.thread(0).unwrap();
    assert_eq!(row.subject, reader.subject);
    assert_eq!(tones[&row.account], reader.account.tone);
    let owner = reader.account.address.as_str();
    let folder_names: HashMap<_, _> = store
        .folders(row.account)
        .unwrap()
        .into_iter()
        .map(|f| (f.id, f.name))
        .collect();

    let messages = store.thread(row.id).unwrap();
    assert_eq!(messages.len(), 3);
    let tuesday = TODAY - 7 * common::DAY;
    for ((meta, body), approved) in messages.iter().zip(&reader.messages) {
        if approved.body.is_empty() {
            // A collapsed message: its approved one-line snippet is its body and its preview.
            assert_eq!(
                paragraphs(body.text.as_deref().unwrap()),
                std::slice::from_ref(&approved.snippet)
            );
            assert_eq!(meta.snippet, approved.snippet);
        } else {
            assert_eq!(paragraphs(body.text.as_deref().unwrap()), approved.body);
        }
        let folders: Vec<_> = meta.folders.iter().map(|f| &folder_names[f]).collect();
        assert!(folders.contains(&&"Travel".to_string()), "{folders:?}");
    }

    let (lina, _) = &messages[0];
    assert_eq!(lina.from.name.as_deref(), Some("Lina Haddad"));
    assert_eq!(emails(&lina.to), [owner]);
    assert_eq!(lina.date - lina.date % common::DAY, tuesday);

    let (you, _) = &messages[1];
    assert_eq!(you.from.email, owner, "the bridge shows \"You\"");
    assert_eq!(emails(&you.to), [lina.from.email.as_str()]);
    assert_eq!(you.date - you.date % common::DAY, tuesday);
    assert!(you.date > lina.date);

    let (newest, _) = &messages[2];
    assert_eq!(newest.from, lina.from);
    assert_eq!(newest.to.len(), 2);
    assert_eq!(newest.to[0].email, owner);
    assert_eq!(newest.to[1].name.as_deref(), Some("Omar Farouk"));
    assert_eq!(newest.date, TODAY + 9 * 3600 + 41 * 60);
    let folders: Vec<_> = newest
        .folders
        .iter()
        .map(|f| folder_names[f].as_str())
        .collect();
    assert_eq!(folders, ["Inbox", "Travel"]);
    assert_eq!(folders, reader.folders);

    assert_eq!(newest.attachments.len(), 1);
    let file = &newest.attachments[0];
    assert_eq!(file.name, reader.messages[2].attachments[0].name);
    assert_eq!(file.name, "itinerary-updated.pdf");
    assert_eq!(file.mime_type, "application/pdf");
    assert_eq!(file.size, 86_016);
    assert_eq!(
        format!("{}\u{a0}KB", file.size / 1024),
        reader.messages[2].attachments[0].size
    );
    assert!(!file.inline);
}

/// Five rows are HTML mail, as real mail is (a newsletter, a receipt, a personal note, a note
/// with old-style colors, a notice with its own dark scheme for themed mail, HB-046): the newest
/// Message has an HTML part next to its text, and the attachment keeps its part number. The rows
/// stay as approved (`unified_inbox_is_the_approved_list`).
#[test]
fn five_rows_are_html_mail() {
    let (store, _) = synced();
    let rows = store
        .threads(
            &Query::unified_inbox(),
            Page {
                before: None,
                limit: 100,
            },
        )
        .unwrap();
    let mut html = Vec::new();
    for row in &rows {
        let messages = store.thread(row.id).unwrap();
        for (n, (meta, body)) in messages.iter().enumerate() {
            let Some(part) = &body.html else { continue };
            assert_eq!(n, messages.len() - 1, "{}: only the newest", row.subject);
            assert_eq!(body.text.as_deref(), Some(row.snippet.as_str()));
            html.push((row.subject.clone(), part.clone(), meta.attachments.clone()));
        }
    }
    let subjects: Vec<_> = html.iter().map(|(s, _, _)| s.as_str()).collect();
    assert_eq!(
        subjects,
        [
            "Your receipt from Fly.io",
            "Your weekly digest",
            "Lease renewal",
            "Your storage is 80% full",
            "Photos from the weekend"
        ]
    );
    let (_, receipt, files) = &html[0];
    assert!(receipt.contains("<table") && receipt.contains("https://files.stripe.example.com/"));
    assert_eq!(files.len(), 1);
    assert_eq!(
        (files[0].name.as_str(), files[0].part.as_str()),
        ("receipt-2318-4471.pdf", "2")
    );
    let (_, digest, _) = &html[1];
    assert!(digest.contains("<img src=\"https://cdn.linear.example.com/"));
    let (_, lease, files) = &html[2];
    assert!(lease.contains("<font color="));
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].name, "lease-renewal-terms.pdf");
    let (_, storage, _) = &html[3];
    assert!(storage.contains("@media (prefers-color-scheme: dark)"));
    let (_, note, _) = &html[4];
    assert!(note.contains("<a href=\"https://photos.example.net/"));
    assert!(!note.contains("<img"));
}

fn emails(list: &[hyperbox_core::contract::model::Address]) -> Vec<&str> {
    list.iter().map(|a| a.email.as_str()).collect()
}

/// Every copy of `DemoSource::repeated` is its own Thread, so a speed check gets `copies` times
/// the rows.
#[test]
fn repeated_mail_makes_its_own_threads() {
    let threads = |source: &DemoSource| {
        let mut store = SqliteStore::in_memory().unwrap();
        let account = demo_accounts().remove(0);
        let id = store.add_account(&account).unwrap();
        let folders = store
            .set_folders(id, &block_on(source.folders()).unwrap())
            .unwrap();
        for page in sync_all(source, 50) {
            let batch: Vec<_> = page.iter().map(|m| to_store(m, id, &folders)).collect();
            store.upsert_messages(&batch).unwrap();
        }
        let page = Page {
            before: None,
            limit: 10_000,
        };
        store.threads(&Query::unified_inbox(), page).unwrap().len()
    };
    let one = threads(&DemoSource::new(1));
    assert!(one > 0);
    assert_eq!(threads(&DemoSource::repeated(1, 5)), 5 * one);

    // Each copy has its own Message-IDs, as real mail would.
    let ids: Vec<String> = sync_all(&DemoSource::repeated(1, 3), 50)
        .iter()
        .flatten()
        .map(|m| {
            hyperbox_mime::parse(&m.raw, AccountId(1), &m.remote_id, None)
                .unwrap()
                .0
                .message_id
                .expect("demo mail has a Message-ID")
        })
        .collect();
    let unique: std::collections::HashSet<_> = ids.iter().collect();
    assert_eq!(unique.len(), ids.len(), "every copy's Message-IDs are new");
}
