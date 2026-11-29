//! The switch cut after each store step, and the plan's pairs.

use std::cell::Cell;
use std::path::Path;

use hyperbox_core::contract::model::{
    Account, CredentialRef, Endpoint, GrantId, MailSemantics, ProfileId, Security, Smtp,
};
use hyperbox_store::SqliteStore;

use super::*;

thread_local! {
    /// `Some(n)`: [`finish`] fails after its `n`-th store step.
    pub(super) static CUT: Cell<Option<usize>> = const { Cell::new(None) };
}

fn raw(n: u32) -> Vec<u8> {
    format!(
        "From: Lina Haddad <lina@example.com>\r\n\
         To: Omar Nasser <omar@outlook.com>\r\n\
         Subject: Gate change {n}\r\n\
         Date: Mon, 09 Nov 2026 09:{n:02}:00 +0000\r\n\
         Message-ID: <msg-{n}@mail.example.com>\r\n\
         \r\n\
         The gate moved to B{n}.\r\n"
    )
    .into_bytes()
}

fn outlook() -> Account {
    let endpoint = |host: &str, port| Endpoint {
        host: host.into(),
        port,
        security: Security::Tls,
        user: "omar@outlook.com".into(),
    };
    let oauth = CredentialRef::OAuth {
        grant: GrantId::Mail,
    };
    Account {
        id: AccountId(0),
        address: "omar@outlook.com".into(),
        name: "Outlook".into(),
        tone: 1,
        profile: ProfileId::Microsoft,
        identities: Vec::new(),
        mail: ServiceConfig::new(
            MailBackend::Imap(endpoint("outlook.office365.com", 993)),
            oauth.clone(),
        ),
        submit: ServiceConfig::new(
            SubmitBackend::Smtp(Smtp {
                endpoint: endpoint("smtp-mail.outlook.com", 587),
                saves_sent: false,
            }),
            oauth,
        ),
        calendar: None,
        semantics: MailSemantics::folders(),
        settings: serde_json::Value::Null,
    }
}

fn remote(id: &str, name: &str, role: Option<FolderRole>) -> RemoteFolder {
    RemoteFolder {
        remote_id: id.into(),
        name: name.into(),
        role,
    }
}

fn open(dir: &Path) -> State {
    State {
        store: Box::new(SqliteStore::open(&dir.join("mail.sqlite")).unwrap()),
        queue: Queue::open(&dir.join("queue.sqlite")).unwrap(),
    }
}

/// An IMAP Outlook Account with messages 1 (Inbox), 2 (Archive), 3 (Work/2024) and 4 (Inbox,
/// gone from Graph), whose Graph listing is done. Graph has two folders named "2024".
fn listed(dir: &Path) -> (State, AccountId) {
    let mut s = open(dir);
    let account = s.store.add_account(&outlook()).unwrap();
    let folders = s
        .store
        .set_folders(
            account,
            &[
                remote("INBOX", "Inbox", Some(FolderRole::Inbox)),
                remote("Archive", "Archive", Some(FolderRole::Archive)),
                remote("Work/2024", "2024", None),
            ],
        )
        .unwrap();
    for (n, folder) in [(1, 0), (2, 1), (3, 2), (4, 0)] {
        let (mut meta, body) =
            hyperbox_mime::parse(&raw(n), account, &format!("1/7:{n}"), None).unwrap();
        meta.folders = vec![folders[folder].id];
        s.store.upsert_message(&meta, &body).unwrap();
    }
    stage(&mut s.queue, account, true).unwrap();
    let key = |id: &str, n: u32, folder: &str| MessageKey {
        remote_id: id.into(),
        message_id: Some(format!("msg-{n}@mail.example.com")),
        folder: folder.into(),
    };
    save_keys(
        &mut s.queue,
        account,
        &KeyPage {
            keys: vec![
                key("g1", 1, "gInbox"),
                key("g2", 2, "gArchive"),
                key("g3", 3, "g2024"),
            ],
            next: None,
        },
        Some(&[
            remote("gInbox", "Inbox", Some(FolderRole::Inbox)),
            remote("gArchive", "Archive", Some(FolderRole::Archive)),
            remote("g2024", "2024", None),
            remote("gOld2024", "2024", None),
        ]),
    )
    .unwrap();
    (s, account)
}

/// The Account's messages (remote id, local id, Folder remote ids, has a body), its mail
/// backend, and whether a move is still saved.
type Snapshot = (Vec<(String, i64, Vec<String>, bool)>, MailBackend, bool);

fn snapshot(s: &State, account: AccountId) -> Snapshot {
    let folders: HashMap<FolderId, String> = s
        .store
        .folders(account)
        .unwrap()
        .into_iter()
        .map(|f| (f.id, f.remote_id))
        .collect();
    let ids = s.store.remote_ids(account).unwrap();
    let mut messages = Vec::new();
    for thread in s.store.threads_for_remote(account, &ids).unwrap() {
        for (meta, body) in s.store.thread(thread).unwrap() {
            let on = meta.folders.iter().map(|f| folders[f].clone()).collect();
            messages.push((meta.remote_id, meta.id.0, on, body.text.is_some()));
        }
    }
    messages.sort();
    let backend = crate::local::account(s.store.as_ref(), account)
        .unwrap()
        .mail
        .backend;
    let saved = stage_of(&s.queue, account).unwrap().is_some();
    (messages, backend, saved)
}

#[test]
fn the_plan_re_keys_by_message_id_and_maps_folders() {
    let dir = tempfile::tempdir().unwrap();
    let (mut s, account) = listed(dir.path());
    // Local ids of messages 1 to 4.
    let before: Vec<i64> = snapshot(&s, account).0.iter().map(|m| m.1).collect();
    plan(&mut s, account).unwrap();
    finish(&mut s, account).unwrap();
    let (messages, backend, saved) = snapshot(&s, account);
    assert_eq!(
        messages,
        [
            ("1/7:4".into(), before[3], vec!["gInbox".into()], true),
            ("g1".into(), before[0], vec!["gInbox".into()], true),
            ("g2".into(), before[1], vec!["gArchive".into()], true),
            // The vote of message 3 picks the right one of two folders named "2024".
            ("g3".into(), before[2], vec!["g2024".into()], true),
        ]
    );
    assert_eq!(backend, MailBackend::Graph);
    assert!(!saved);
    // The left row waits for the first full Graph sync.
    let left: Vec<String> = s
        .queue
        .conn
        .prepare("SELECT old FROM move_plan WHERE new IS NULL")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(left, ["1/7:4"]);
}

/// The end of a switch that was not cut.
fn uncut() -> Snapshot {
    let dir = tempfile::tempdir().unwrap();
    let (mut s, account) = listed(dir.path());
    plan(&mut s, account).unwrap();
    finish(&mut s, account).unwrap();
    snapshot(&s, account)
}

#[test]
fn a_switch_cut_after_any_store_step_ends_as_one_that_was_not_cut() {
    let reference = uncut();
    // The Folders, 3 renames, 4 Folder sets, the Account record.
    for cut in 1..=9 {
        let dir = tempfile::tempdir().unwrap();
        let (mut s, account) = listed(dir.path());
        plan(&mut s, account).unwrap();
        CUT.set(Some(cut));
        let cut_off = finish(&mut s, account);
        CUT.set(None);
        assert!(cut_off.is_err(), "cut {cut}");
        let (_, backend, saved) = snapshot(&s, account);
        assert!(saved, "cut {cut}: the move waits for the next start");
        assert_eq!(
            matches!(backend, MailBackend::Imap(_)),
            cut < 9,
            "cut {cut}: the record changes in the last step only"
        );
        drop(s);
        let mut s = open(dir.path());
        resume(&mut s).unwrap();
        assert_eq!(snapshot(&s, account), reference, "cut {cut}");
    }
}

#[tokio::test]
async fn an_engine_opened_after_a_cut_switch_ends_it() {
    let reference = uncut();
    let dir = tempfile::tempdir().unwrap();
    let (mut s, account) = listed(dir.path());
    plan(&mut s, account).unwrap();
    CUT.set(Some(5));
    assert!(finish(&mut s, account).is_err());
    CUT.set(None);
    drop(s);
    let engine = crate::Engine::open(
        Box::new(SqliteStore::open(&dir.path().join("mail.sqlite")).unwrap()),
        dir.path().join("queue.sqlite"),
        crate::DEFAULT_UNDO_WINDOW,
    )
    .await
    .unwrap();
    engine.shutdown().await;
    drop(engine);
    assert_eq!(snapshot(&open(dir.path()), account), reference);
}

/// The reviewer's case: one Message-ID on m1 (Inbox) and m1-copy (Archive), both left, and a
/// full Graph sync page with copies in Travel, Archive and Inbox, in that order.
#[test]
fn a_left_row_takes_the_copy_in_its_own_folder_over_the_whole_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = open(dir.path());
    let account = s.store.add_account(&outlook()).unwrap();
    let imap = s
        .store
        .set_folders(
            account,
            &[
                remote("INBOX", "Inbox", Some(FolderRole::Inbox)),
                remote("Archive", "Archive", Some(FolderRole::Archive)),
            ],
        )
        .unwrap();
    for (id, folder) in [("1/7:1", 0), ("2/7:1", 1)] {
        let (mut meta, body) = hyperbox_mime::parse(&raw(1), account, id, None).unwrap();
        meta.folders = vec![imap[folder].id];
        s.store.upsert_message(&meta, &body).unwrap();
    }
    let before: HashMap<String, i64> = snapshot(&s, account)
        .0
        .into_iter()
        .map(|m| (m.0, m.1))
        .collect();
    stage(&mut s.queue, account, true).unwrap();
    save_keys(
        &mut s.queue,
        account,
        &KeyPage {
            keys: Vec::new(),
            next: None,
        },
        Some(&[
            remote("gInbox", "Inbox", Some(FolderRole::Inbox)),
            remote("gArchive", "Archive", Some(FolderRole::Archive)),
            remote("gTravel", "Travel", None),
        ]),
    )
    .unwrap();
    plan(&mut s, account).unwrap();
    finish(&mut s, account).unwrap();
    let graph: HashMap<String, FolderId> = s
        .store
        .folders(account)
        .unwrap()
        .into_iter()
        .map(|f| (f.remote_id, f.id))
        .collect();
    let header = "msg-1@mail.example.com";
    let on = |f: &str| [graph[f]];
    let (travel, archive, inbox) = (on("gTravel"), on("gArchive"), on("gInbox"));
    let page: [(&str, &str, &[FolderId]); 3] = [
        ("gT", header, &travel),
        ("gA", header, &archive),
        ("gI", header, &inbox),
    ];
    assert!(rekey_left(&mut s, account, &page).unwrap());
    // Each row keeps its body and its local id; the Travel copy comes as a new row.
    let (messages, _, _) = snapshot(&s, account);
    assert_eq!(
        messages,
        [
            ("gA".into(), before["2/7:1"], vec!["gArchive".into()], true),
            ("gI".into(), before["1/7:1"], vec!["gInbox".into()], true),
        ]
    );
}

#[test]
fn a_message_without_a_message_id_and_a_surplus_copy_are_left() {
    let local = |id: &str, header: Option<&str>| Local {
        remote_id: id.into(),
        message_id: header.map(str::to_owned),
        folders: vec!["INBOX".into()],
    };
    let imap = [Folder {
        id: FolderId(1),
        account: AccountId(1),
        remote_id: "INBOX".into(),
        name: "Inbox".into(),
        role: Some(FolderRole::Inbox),
    }];
    let graph = [remote("gInbox", "Inbox", Some(FolderRole::Inbox))];
    let keys = [MessageKey {
        remote_id: "g1".into(),
        message_id: Some("a@b".into()),
        folder: "gInbox".into(),
    }];
    let planned = pair(
        &[
            local("1/7:1", Some("a@b")),
            local("1/7:2", Some("a@b")),
            local("1/7:3", None),
        ],
        &imap,
        &graph,
        &keys,
    );
    let new: Vec<Option<&str>> = planned.iter().map(|p| p.new.as_deref()).collect();
    assert_eq!(new, [Some("g1"), None, None]);
    assert!(planned.iter().all(|p| p.folders == ["gInbox"]));
}
