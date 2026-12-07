//! The demo source on its own: Accounts, Folders, the built mail, paging and the recorded
//! actions.

mod common;

use std::collections::{BTreeMap, HashSet};

use common::{DAY, TODAY, block_on, clock, row_day, sync_all};
use hyperbox_core::contract::Error;
use hyperbox_core::contract::model::{
    AccountId, ArchiveMode, CredentialRef, FlagChanges, Flags, FolderRole, GrantId, MailBackend,
    MessageMeta, ProfileId, SubmitBackend,
};
use hyperbox_core::contract::source::{
    Action, Applied, MailSource, MailSubmission, RemoteMessage, SentCopy, SyncCursor,
};
use hyperbox_core::demo::demo;
use hyperbox_core::mail::ThreadSummary;
use hyperbox_demo::{DEMO_NOW, DemoSource, LONG_THREAD, LONG_THREAD_LIST, demo_accounts};

#[test]
fn demo_now_is_a_tuesday_at_ten_utc() {
    assert_eq!(DEMO_NOW % DAY, 10 * 3600);
    // 1970-01-01 was a Thursday (4, with Sunday 0).
    assert_eq!((DEMO_NOW / DAY + 4) % 7, 2);
    // 2026-11-10: 20,767 days after 1970-01-01.
    assert_eq!(DEMO_NOW / DAY, 20_767);
}

#[test]
fn accounts_are_the_demo_accounts() {
    let accounts = demo_accounts();
    let fixture = demo().accounts;
    assert_eq!(accounts.len(), 3);
    for (account, fixture) in accounts.iter().zip(&fixture) {
        assert_eq!(account.tone, fixture.tone);
        assert_eq!(account.name, fixture.name);
        assert_eq!(account.address, fixture.address);
        assert_eq!(account.mail.backend, MailBackend::GmailRest);
        assert_eq!(account.settings, serde_json::json!({ "demo": true }));
    }
}

/// Contract v13: each demo account is the typed record of a Gmail account (docs/adr/0016 D2).
#[test]
fn demo_accounts_are_typed_gmail_records() {
    let mail = CredentialRef::OAuth {
        grant: GrantId::Mail,
    };
    for account in demo_accounts() {
        assert_eq!(account.profile, ProfileId::Google);
        assert!(account.identities.is_empty());
        assert_eq!(account.mail.backend, MailBackend::GmailRest);
        assert_eq!(account.mail.credential, mail);
        assert_eq!(account.submit.backend, SubmitBackend::GmailRest);
        assert_eq!(account.submit.credential, mail);
        assert_eq!(account.calendar, None);
        assert!(account.semantics.labels);
        assert_eq!(account.semantics.archive, ArchiveMode::RemoveInbox);
    }
}

#[test]
fn folders_are_gmail_like() {
    let folders = block_on(DemoSource::new(1).folders()).unwrap();
    let list: Vec<_> = folders
        .iter()
        .map(|f| (f.remote_id.as_str(), f.name.as_str(), f.role))
        .collect();
    assert_eq!(
        list,
        [
            ("INBOX", "Inbox", Some(FolderRole::Inbox)),
            ("SENT", "Sent", Some(FolderRole::Sent)),
            ("DRAFT", "Drafts", Some(FolderRole::Drafts)),
            ("TRASH", "Trash", Some(FolderRole::Trash)),
            ("SPAM", "Spam", Some(FolderRole::Spam)),
            ("STARRED", "Starred", Some(FolderRole::Starred)),
            ("IMPORTANT", "Important", Some(FolderRole::Important)),
            ("Label_1", "Travel", None),
            ("CATEGORY_PROMOTIONS", "Promotions", None),
            ("CATEGORY_SOCIAL", "Social", None),
            ("CATEGORY_UPDATES", "Updates", None),
            ("CATEGORY_FORUMS", "Forums", None),
            ("Label_2", "Legal", None),
            ("Label_3", "Receipts", None),
            ("Label_4", "Travel/2026", None),
        ]
    );
    // Only the first demo Account has Gmail's categories.
    let work = block_on(DemoSource::new(3).folders()).unwrap();
    assert!(work.iter().all(|f| !f.remote_id.starts_with("CATEGORY_")));
}

/// A demo thread as the source serves it: the row and its Messages, oldest first.
struct Served {
    row: usize,
    summary: ThreadSummary,
    owner: String,
    messages: Vec<(RemoteMessage, MessageMeta, String)>,
}

fn served() -> Vec<Served> {
    let demo = demo();
    let mut threads: BTreeMap<String, Vec<(RemoteMessage, MessageMeta, String)>> = BTreeMap::new();
    let mut owners = BTreeMap::new();
    for account in demo_accounts() {
        let source = DemoSource::new(account.tone);
        for message in sync_all(&source, 100).concat() {
            let (meta, body) =
                hyperbox_mime::parse(&message.raw, AccountId(1), &message.remote_id, None)
                    .expect("demo mail parses");
            let thread = message.provider_thread.clone().expect("Gmail-like thread");
            owners.insert(thread.clone(), account.address.clone());
            threads
                .entry(thread)
                .or_default()
                .push((message, meta, body.text.unwrap_or_default()));
        }
    }
    let mut out: Vec<Served> = threads
        .into_iter()
        // The long thread of the LongThread board has no row: it is only in Travel.
        .filter(|(_, messages)| {
            !messages
                .iter()
                .any(|(_, meta, _)| meta.subject.ends_with(LONG_THREAD))
        })
        .map(|(thread, mut messages)| {
            messages.sort_by_key(|(_, meta, _)| meta.date);
            let subject = &messages[0].1.subject;
            let row = demo
                .threads
                .iter()
                .position(|t| t.subject == *subject)
                .unwrap_or_else(|| panic!("no row for {subject}"));
            Served {
                row,
                summary: demo.threads[row].clone(),
                owner: owners[&thread].clone(),
                messages,
            }
        })
        .collect();
    out.sort_by_key(|t| t.row);
    out
}

#[test]
fn every_row_is_one_thread_in_its_account() {
    let threads = served();
    assert_eq!(threads.len(), 16);
    let demo = demo();
    for (n, thread) in threads.iter().enumerate() {
        assert_eq!(thread.row, n);
        let account = demo.account(thread.summary.account).unwrap();
        assert_eq!(thread.owner, account.address, "{}", thread.summary.subject);
        assert_eq!(thread.messages.len() as u32, thread.summary.count);
    }
}

#[test]
fn dates_follow_the_rows() {
    let threads = served();
    let mut newer = i64::MAX;
    for thread in &threads {
        let summary = &thread.summary;
        let newest = thread.messages.last().unwrap().1.date;
        assert!(newest < newer, "{} is out of order", summary.subject);
        newer = newest;
        assert_eq!(
            newest - newest % DAY,
            row_day(&summary.time),
            "{}",
            summary.time
        );
        if let Some(clock) = clock(&summary.time) {
            assert_eq!(newest, TODAY + clock);
        }
        let dates: Vec<_> = thread
            .messages
            .iter()
            .map(|(m, meta, _)| {
                assert_eq!(m.received, Some(meta.date));
                meta.date
            })
            .collect();
        assert!(dates.windows(2).all(|w| w[0] < w[1]), "{dates:?}");
    }
    assert_eq!(
        threads[0].messages.last().unwrap().1.date,
        TODAY + 9 * 3600 + 41 * 60
    );
}

#[test]
fn no_thread_repeats_a_message() {
    for thread in served() {
        let texts: Vec<_> = thread
            .messages
            .iter()
            .map(|(_, _, text)| text.trim())
            .collect();
        let unique: HashSet<_> = texts.iter().collect();
        assert_eq!(
            unique.len(),
            texts.len(),
            "{}: {texts:?}",
            thread.summary.subject
        );
    }
}

#[test]
fn messages_match_their_rows() {
    for thread in served() {
        let summary = &thread.summary;
        let last = thread.messages.len() - 1;
        let mut ids = Vec::new();
        for (n, (message, meta, text)) in thread.messages.iter().enumerate() {
            let mine = meta.from.email == thread.owner;
            // Replies alternate, and the newest is from the row's sender.
            assert_eq!(mine, (last - n) % 2 == 1, "{}", summary.subject);
            if !mine {
                assert_eq!(meta.from.name.as_deref(), Some(summary.from.as_str()));
                let email = &meta.from.email;
                let domain = email.rsplit_once('@').unwrap().1;
                assert!(
                    ["example.com", "example.org", "example.net"]
                        .iter()
                        .any(|d| domain == *d || domain.ends_with(&format!(".{d}"))),
                    "{email}"
                );
            }
            assert_eq!(
                message.folders.contains(&"SENT".to_string()),
                mine,
                "{}",
                summary.subject
            );
            assert_eq!(message.folders.contains(&"INBOX".to_string()), !mine);
            assert_eq!(message.flags.seen, n < last || !summary.unread);
            assert_eq!(meta.automated, summary.automated, "{}", summary.subject);
            assert_eq!(meta.in_reply_to.as_ref(), ids.last());
            assert_eq!(meta.references, ids);
            ids.push(meta.message_id.clone().expect("a Message-ID"));
            if n < last {
                assert!(meta.attachments.is_empty());
                continue;
            }
            if thread.row > 0 {
                assert!(text.starts_with(&summary.snippet), "{text:?}");
            }
            // The newest Message has the row's file (thread 1: the itinerary). "Contract draft
            // v3" also has one file of each kind the previewer shows, after the row's.
            let previewer: &[&str] = if summary.subject == "Contract draft v3" {
                &[
                    "balcony.jpg",
                    "lease-2027.pdf",
                    "redlines.txt",
                    "rent.rs",
                    "sort-scans.sh",
                    "voice-note.ogg",
                    "landlord-reply.eml",
                ]
            } else {
                &[]
            };
            let files: Vec<_> = meta
                .attachments
                .iter()
                .filter(|a| !a.inline)
                .map(|a| a.name.as_str())
                .collect();
            assert_eq!(
                files.len(),
                usize::from(summary.attachment || thread.row == 0) + previewer.len(),
                "{}",
                summary.subject
            );
            assert!(files.ends_with(previewer), "{files:?}");
        }
    }
}

#[test]
fn people_are_not_automated_and_machines_are() {
    let threads = served();
    let machines: Vec<_> = threads
        .iter()
        .filter(|t| t.summary.automated)
        .map(|t| t.summary.from.as_str())
        .collect();
    assert_eq!(
        machines,
        [
            "Codeyard",
            "Ledgerly",
            "Taskline",
            "Rackhouse",
            "Postmaster",
            "Planboard",
            "Sketchroom"
        ]
    );
    for thread in &threads {
        for (message, meta, _) in &thread.messages {
            let raw = String::from_utf8_lossy(&message.raw);
            assert_eq!(raw.contains("List-Unsubscribe:"), thread.summary.automated);
            assert_eq!(meta.automated, thread.summary.automated, "{raw}");
        }
    }
}

/// The long thread is a team's list: each post that came through it names the list (Reply to
/// list), stays mail from a person, and only the owner's own copies have no list header.
#[test]
fn the_long_thread_came_through_a_list() {
    let source = DemoSource::new(1);
    let mut posts = 0;
    for message in sync_all(&source, 1000).concat() {
        let (meta, _) = hyperbox_mime::parse(&message.raw, AccountId(1), &message.remote_id, None)
            .expect("demo mail parses");
        if !meta.subject.ends_with(LONG_THREAD) {
            assert_eq!(meta.list_post, None, "{}", meta.subject);
            continue;
        }
        assert!(!meta.automated);
        let received = !message.folders.iter().any(|f| f == "SENT");
        let list = received.then(|| LONG_THREAD_LIST.to_owned());
        assert_eq!(meta.list_post, list, "{:?}", message.folders);
        posts += usize::from(received);
    }
    assert_eq!(posts, 23);
}

#[test]
fn sync_pages_newest_first_then_has_no_changes() {
    let source = DemoSource::new(1);
    let pages = sync_all(&source, 3);
    assert!(pages.len() > 2);
    assert!(pages[..pages.len() - 1].iter().all(|p| p.len() == 3));
    let all = pages.concat();
    let unpaged = sync_all(&source, 1000).concat();
    assert_eq!(all, unpaged);
    let ids: HashSet<_> = all.iter().map(|m| &m.remote_id).collect();
    assert_eq!(ids.len(), all.len());
    let dates: Vec<_> = all.iter().map(|m| m.received.unwrap()).collect();
    assert!(dates.windows(2).all(|w| w[0] >= w[1]), "{dates:?}");

    let first = block_on(source.sync(None, 1000)).unwrap();
    assert!(!first.more);
    let next = block_on(source.sync(Some(&first.cursor), 1000)).unwrap();
    assert!(next.changes.is_empty());
    assert!(!next.more);
    assert_eq!(next.cursor, first.cursor);

    // A limit of 0 still moves on.
    let one = block_on(source.sync(None, 0)).unwrap();
    assert_eq!(one.changes.len(), 1);
    assert!(one.more);

    for bad in ["", "demo:", "demo:x", "demo:-1", "demo:9999", "12345"] {
        let result = block_on(source.sync(Some(&SyncCursor(bad.into())), 10));
        assert!(matches!(result, Err(Error::CursorExpired(_))), "{bad}");
    }
}

#[test]
fn attachments_are_the_parts_bytes() {
    let mut seen = 0;
    for account in demo_accounts() {
        let source = DemoSource::new(account.tone);
        for message in sync_all(&source, 100).concat() {
            let (meta, _) =
                hyperbox_mime::parse(&message.raw, AccountId(1), &message.remote_id, None).unwrap();
            for file in &meta.attachments {
                let data = block_on(source.attachment(&message.remote_id, &file.part)).unwrap();
                assert_eq!(data.len() as u64, file.size, "{}", file.name);
                seen += 1;
            }
            let missing = block_on(source.attachment(&message.remote_id, "99"));
            assert!(matches!(missing, Err(Error::NotFound(_))));
        }
        let missing = block_on(source.attachment("nothing", "2"));
        assert!(matches!(missing, Err(Error::NotFound(_))));
    }
    // Thread 1's itinerary, the four rows with an attachment, and the 7 more files of
    // "Contract draft v3".
    assert_eq!(seen, 12);
}

#[test]
fn actions_are_recorded() {
    let source = DemoSource::new(2);
    assert_eq!(source.recorded(), Default::default());
    let action = Action::SetFlags {
        remote_id: "a".into(),
        changes: FlagChanges {
            seen: Some(true),
            ..FlagChanges::default()
        },
    };
    assert_eq!(block_on(source.apply(&action)).unwrap(), Applied::Unchanged);
    let trash = Action::Trash {
        remote_id: "b".into(),
    };
    assert_eq!(block_on(source.apply(&trash)).unwrap(), Applied::Unchanged);
    let flags = Flags {
        seen: true,
        ..Flags::default()
    };
    block_on(source.append("SENT", b"raw", flags)).unwrap();
    let id = block_on(source.send(b"mail", Some("t1"))).unwrap();
    let other = block_on(source.send(b"more", None)).unwrap();
    let (SentCopy::ServerKept(Some(id)), SentCopy::ServerKept(Some(other))) = (id, other) else {
        panic!("the demo keeps the Sent copy and names it");
    };
    assert_ne!(id, other);

    let recorded = source.recorded();
    assert_eq!(recorded.actions, [action, trash]);
    assert_eq!(
        recorded.appended,
        [("SENT".to_string(), b"raw".to_vec(), flags)]
    );
    assert_eq!(
        recorded.sent,
        [
            (b"mail".to_vec(), Some("t1".to_string())),
            (b"more".to_vec(), None)
        ]
    );
    // Another source records its own.
    assert_eq!(DemoSource::new(2).recorded(), Default::default());
}

#[test]
#[should_panic(expected = "no Account with tone 4")]
fn an_unknown_tone_has_no_source() {
    DemoSource::new(4);
}

#[test]
fn opening_a_folder_observes_applied_moves_and_flags() {
    use hyperbox_core::contract::source::Change;
    let source = DemoSource::new(1);
    let first = block_on(source.folder_page("INBOX", None, 1)).unwrap();
    assert!(first.more);
    let Change::New(m) = &first.changes[0] else {
        panic!("expected a row")
    };
    block_on(source.apply(&Action::SetFlags {
        remote_id: m.remote_id.clone(),
        changes: FlagChanges {
            starred: Some(true),
            ..FlagChanges::default()
        },
    }))
    .unwrap();
    block_on(source.apply(&Action::Move {
        remote_id: m.remote_id.clone(),
        add: vec!["Label_2".into()],
        remove: vec!["INBOX".into()],
    }))
    .unwrap();
    let moved = block_on(source.folder_page("Label_2", None, 10)).unwrap();
    assert!(
        matches!(&moved.changes[..], [Change::New(row)] if row.remote_id == m.remote_id && row.flags.starred)
    );
    let reopened = block_on(source.folder_page("INBOX", None, 100)).unwrap();
    assert!(
        reopened
            .changes
            .iter()
            .all(|c| matches!(c, Change::New(row) if row.remote_id != m.remote_id))
    );
    let bad = block_on(source.folder_page("SENT", Some(&first.cursor), 1));
    assert!(matches!(bad, Err(Error::CursorExpired(_))));
}
