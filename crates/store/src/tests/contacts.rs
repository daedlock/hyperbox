//! The people in the mail, for the composer's recipient suggestions.

use super::*;
use crate::Correspondent;

const DAY: i64 = 86_400;
const NOW: i64 = 400 * DAY;

fn me() -> Vec<String> {
    vec!["ME1@example.com".into(), "alias@example.com".into()]
}

/// The rows by (lower-case address, name).
fn rows(store: &SqliteStore) -> Vec<Correspondent> {
    let mut rows = store.correspondents(&me(), NOW).unwrap();
    rows.sort_by(|a, b| (a.email.to_lowercase(), &a.name).cmp(&(b.email.to_lowercase(), &b.name)));
    rows
}

fn row<'a>(rows: &'a [Correspondent], email: &str, name: &str) -> &'a Correspondent {
    rows.iter()
        .find(|r| r.email.eq_ignore_ascii_case(email) && r.name == name)
        .unwrap_or_else(|| panic!("no row for {email} {name:?} in {rows:#?}"))
}

/// Mail from and to the user, and mail that is not personal; with a spam Message when `spam_message`.
fn filled(spam_message: bool) -> Fixture {
    let mut f = fixture();
    let spam = f
        .store
        .set_folders(
            f.account,
            &[
                folder("INBOX", "Inbox", Some(FolderRole::Inbox)),
                folder("Archive", "Archive", Some(FolderRole::Archive)),
                folder("Travel", "Travel", None),
                folder("Spam", "Spam", Some(FolderRole::Spam)),
            ],
        )
        .unwrap()[3]
        .id;
    let account = f.account;
    let mine = |id: &str, date: i64| MessageMeta {
        from: person("Me", "me1@example.com"),
        to: vec![person("Lina Haddad", "lina@example.com")],
        date,
        ..message(account, id)
    };
    // To, Cc and Bcc; a copy of my own address is not a correspondent.
    f.add(&MessageMeta {
        cc: vec![
            person("Omar", "omar@example.org"),
            person("Me", "ME1@example.com"),
        ],
        bcc: vec![Address {
            name: None,
            email: "olga@example.net".into(),
        }],
        ..mine("s1", NOW)
    });
    f.add(&mine("s2", NOW - 30 * DAY));
    // The same Message in a second Account counts once.
    let second = f.store.add_account(&imap_account(2)).unwrap();
    f.add(&MessageMeta {
        account: second,
        ..mine("s2", NOW - 30 * DAY)
    });
    // Another name for Lina, from an alias of mine.
    f.add(&MessageMeta {
        from: person("Me", "Alias@Example.com"),
        to: vec![person("Lina", "LINA@example.com")],
        ..mine("s3", NOW - 10 * DAY)
    });
    // A draft is not sent.
    f.add(&MessageMeta {
        flags: Flags {
            draft: true,
            ..Flags::default()
        },
        to: vec![person("Dana", "dana@example.com")],
        ..mine("d1", NOW)
    });
    // Received: Sam twice, a newsletter, and spam.
    f.add(&MessageMeta {
        date: NOW - 2 * DAY,
        ..message(f.account, "r1")
    });
    f.add(&MessageMeta {
        date: NOW - 5 * DAY,
        ..message(f.account, "r2")
    });
    f.add(&MessageMeta {
        from: person("News", "news@example.com"),
        automated: true,
        ..message(f.account, "r3")
    });
    if spam_message {
        f.add(&MessageMeta {
            from: person("Prize", "prize@example.com"),
            folders: vec![spam],
            ..message(f.account, "r4")
        });
    }
    f
}

#[test]
fn sent_recipients_and_personal_senders_are_counted_once_each() {
    let f = filled(true);
    let rows = rows(&f.store);
    let lina = row(&rows, "lina@example.com", "Lina Haddad");
    assert_eq!((lina.sent, lina.last_sent, lina.received), (2, NOW, 0));
    assert!(
        (lina.sent_weight - 1.5).abs() < 1e-9,
        "1 now + 1/2 at 30 days: {}",
        lina.sent_weight
    );
    let lina_short = row(&rows, "lina@example.com", "Lina");
    assert_eq!((lina_short.sent, lina_short.last_sent), (1, NOW - 10 * DAY));
    assert_eq!(row(&rows, "omar@example.org", "Omar").sent, 1);
    assert_eq!(row(&rows, "olga@example.net", "").sent, 1);
    let sam = row(&rows, "sam@example.org", "Sam Lee");
    assert_eq!(
        (sam.sent, sam.received, sam.last_received),
        (0, 2, NOW - 2 * DAY)
    );
    assert!((sam.received_weight - (30.0 / 32.0 + 30.0 / 35.0)).abs() < 1e-9);
    let left_out = [
        "me1@example.com",
        "alias@example.com",
        "dana@example.com",
        "news@example.com",
        "prize@example.com",
    ];
    assert!(
        rows.iter()
            .all(|r| !left_out.contains(&r.email.to_lowercase().as_str())),
        "own addresses, drafts, automated mail and spam are left out: {rows:#?}"
    );
    assert_eq!(rows.len(), 5, "{rows:#?}");
}

#[test]
fn an_empty_store_has_no_correspondents() {
    let f = fixture();
    assert!(f.store.correspondents(&me(), NOW).unwrap().is_empty());
    assert!(f.store.correspondents(&[], NOW).unwrap().is_empty());
}

/// The demo's reading from Messages gives what the SQL gives.
#[test]
fn the_reading_from_messages_matches_the_store_query() {
    let f = filled(false);
    let mut messages = Vec::new();
    for row in f.store.threads(&Query::default(), ALL).unwrap() {
        messages.extend(
            f.store
                .thread(row.id)
                .unwrap()
                .into_iter()
                .map(|(meta, _)| meta),
        );
    }
    let mut from_messages = crate::correspondents_in(&messages, &me(), NOW);
    from_messages
        .sort_by(|a, b| (a.email.to_lowercase(), &a.name).cmp(&(b.email.to_lowercase(), &b.name)));
    let from_sql = rows(&f.store);
    assert_eq!(
        from_messages.len(),
        from_sql.len(),
        "{from_messages:#?} {from_sql:#?}"
    );
    for (a, b) in from_messages.iter().zip(&from_sql) {
        assert!(
            a.email.eq_ignore_ascii_case(&b.email) && a.name == b.name,
            "{a:?} {b:?}"
        );
        assert_eq!(
            (a.sent, a.last_sent, a.received, a.last_received),
            (b.sent, b.last_sent, b.received, b.last_received)
        );
        assert!((a.sent_weight - b.sent_weight).abs() < 1e-9);
        assert!((a.received_weight - b.received_weight).abs() < 1e-9);
    }
}
