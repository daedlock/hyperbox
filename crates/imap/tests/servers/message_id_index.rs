//! The sync Message-ID index. A full sync used to `UID SEARCH HEADER Message-ID` in every
//! known mailbox on every page. The cursor now answers that from a per-mailbox map.
//! PLAIN capabilities: the fake server has no CONDSTORE.

use std::collections::{BTreeMap, HashSet};

use hyperbox_core::contract::Error;
use hyperbox_core::contract::query::parse;
use hyperbox_core::contract::source::{Action, Applied, Change, MailSource, SyncCursor};

use crate::imap::{PLAIN, World, new_messages, subject, sync_all};
use hyperbox_conformance::servers::message;

const DAY1: &str = "01-Nov-2026 10:00:00 +0000";
const DAY2: &str = "02-Nov-2026 10:00:00 +0000";
const DAY3: &str = "03-Nov-2026 10:00:00 +0000";
const DAY4: &str = "04-Nov-2026 10:00:00 +0000";
const DAY5: &str = "05-Nov-2026 10:00:00 +0000";

fn is_message_id_search(line: &str) -> bool {
    line.starts_with("UID SEARCH") && line.contains("HEADER Message-ID")
}

/// The one-time backfill, not a flags fetch or a search probe (those also name the field).
fn is_message_id_backfill(line: &str) -> bool {
    line.starts_with("UID FETCH")
        && line.contains("BODY.PEEK[HEADER.FIELDS (MESSAGE-ID)]")
        && !line.contains("FLAGS")
}

fn message_ids_of(folder: &serde_json::Value) -> Option<Vec<(u32, Option<u64>)>> {
    let ids = &folder["message_ids"];
    if let Some(object) = ids.as_object() {
        let mut out = Vec::new();
        for (uid, value) in object {
            let uid = uid.parse().ok()?;
            out.push((uid, value.as_u64()));
        }
        return Some(out);
    }
    let text = ids.as_str()?;
    decode_compact_ids(text)
}

fn message_id_hash(cursor: &SyncCursor, path: &str, uid: &str) -> Option<u64> {
    let json: serde_json::Value = serde_json::from_str(&cursor.0).unwrap();
    let folder = json["folders"]
        .as_array()
        .unwrap()
        .iter()
        .find(|folder| folder["path"] == path)?;
    let uid: u32 = uid.parse().ok()?;
    message_ids_of(folder)?
        .into_iter()
        .find(|(id, _)| *id == uid)
        .and_then(|(_, hash)| hash)
}

fn indexed_count(cursor: &SyncCursor, path: &str) -> usize {
    let json: serde_json::Value = serde_json::from_str(&cursor.0).unwrap();
    json["folders"]
        .as_array()
        .unwrap()
        .iter()
        .find(|folder| folder["path"] == path)
        .and_then(message_ids_of)
        .map(|ids| ids.len())
        .unwrap_or(0)
}

/// `c1:` plus standard base64, matching the cursor's packed Message-ID index.
fn decode_compact_ids(text: &str) -> Option<Vec<(u32, Option<u64>)>> {
    let encoded = text.strip_prefix("c1:")?;
    let raw = b64_decode(encoded)?;
    let mut out = Vec::new();
    let mut i = 0;
    let mut prev = 0u32;
    while i < raw.len() {
        let (delta, next) = take_varint(&raw, i)?;
        i = next;
        let uid = prev.wrapping_add(delta);
        prev = uid;
        let tag = *raw.get(i)?;
        i += 1;
        let hash = match tag {
            0 => None,
            1 => {
                let bytes: [u8; 8] = raw.get(i..i + 8)?.try_into().ok()?;
                i += 8;
                Some(u64::from_be_bytes(bytes))
            }
            _ => return None,
        };
        out.push((uid, hash));
    }
    Some(out)
}

fn take_varint(raw: &[u8], mut i: usize) -> Option<(u32, usize)> {
    let mut value = 0u32;
    let mut shift = 0;
    loop {
        let byte = *raw.get(i)?;
        i += 1;
        value |= u32::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some((value, i));
        }
        shift += 7;
        if shift > 28 {
            return None;
        }
    }
}

fn b64_decode(text: &str) -> Option<Vec<u8>> {
    fn val(byte: u8) -> Option<u8> {
        match byte {
            b'A'..=b'Z' => Some(byte - b'A'),
            b'a'..=b'z' => Some(byte - b'a' + 26),
            b'0'..=b'9' => Some(byte - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut buf = [0u8; 4];
    let mut n = 0;
    for &byte in bytes {
        if byte == b'=' || byte.is_ascii_whitespace() {
            continue;
        }
        buf[n] = val(byte)?;
        n += 1;
        if n == 4 {
            out.push((buf[0] << 2) | (buf[1] >> 4));
            out.push((buf[1] << 4) | (buf[2] >> 2));
            out.push((buf[2] << 6) | buf[3]);
            n = 0;
        }
    }
    if n == 2 {
        out.push((buf[0] << 2) | (buf[1] >> 4));
    } else if n == 3 {
        out.push((buf[0] << 2) | (buf[1] >> 4));
        out.push((buf[1] << 4) | (buf[2] >> 2));
    } else if n != 0 {
        return None;
    }
    Some(out)
}

fn folder_indexed(cursor: &SyncCursor, path: &str) -> bool {
    let json: serde_json::Value = serde_json::from_str(&cursor.0).unwrap();
    json["folders"]
        .as_array()
        .unwrap()
        .iter()
        .find(|folder| folder["path"] == path)
        .unwrap()["ids_indexed"]
        .as_bool()
        .unwrap_or(false)
}

fn id_defer_of(cursor: &SyncCursor, path: &str) -> String {
    let json: serde_json::Value = serde_json::from_str(&cursor.0).unwrap();
    json["folders"]
        .as_array()
        .unwrap()
        .iter()
        .find(|folder| folder["path"] == path)
        .and_then(|folder| folder["id_defer"].as_str())
        .unwrap_or("")
        .to_owned()
}

/// An older cursor: known UIDs, no Message-ID map and no `ids_indexed`.
fn without_message_id_index(cursor: &SyncCursor) -> SyncCursor {
    let mut json: serde_json::Value = serde_json::from_str(&cursor.0).unwrap();
    for folder in json["folders"].as_array_mut().unwrap() {
        let folder = folder.as_object_mut().unwrap();
        folder.remove("message_ids");
        folder.remove("ids_indexed");
    }
    SyncCursor(json.to_string())
}

fn without_folder_message_ids(cursor: &SyncCursor, path: &str) -> SyncCursor {
    let mut json: serde_json::Value = serde_json::from_str(&cursor.0).unwrap();
    for folder in json["folders"].as_array_mut().unwrap() {
        if folder["path"] == path {
            folder.as_object_mut().unwrap().remove("message_ids");
        }
    }
    SyncCursor(json.to_string())
}

fn without_message_id(subject: &str) -> String {
    format!(
        "From: Omar <omar@example.com>\n\
         To: Lina <lina@example.com>\n\
         Subject: {subject}\n\
         Date: Mon, 9 Nov 2026 10:00:00 +0000\n\
         \n\
         {subject} body\n"
    )
}

#[tokio::test]
async fn sync_pages_do_not_search_message_ids_after_the_index_is_filled() {
    let world = World::new(PLAIN).await;
    {
        let mut s = world.imap.lock();
        let shared = s.append("INBOX", &message("same@example.com", "shared"), DAY1, &[]);
        s.copy("INBOX", shared, "Archive");
        s.copy("INBOX", shared, "Sent");
        s.append("INBOX", &message("other@example.com", "other"), DAY2, &[]);
        s.append("Archive", &message("third@example.com", "third"), DAY3, &[]);
        s.append("Trash", &message("fourth@example.com", "fourth"), DAY4, &[]);
    }
    let source = world.source();
    let mut cursor = None;
    let mut pages = Vec::new();
    loop {
        let start = world.imap.lock().log.len();
        let page = source.sync(cursor.as_ref(), 1).await.unwrap();
        let log = world.imap.lock().log[start..].to_vec();
        assert!(
            log.iter().all(|line| !is_message_id_search(line)),
            "page {} searched by Message-ID: {log:?}",
            pages.len()
        );
        // The index is filled as each copy is stored, so no page opens a mailbox just to
        // backfill, and a later page does not fetch Message-IDs again.
        if !pages.is_empty() {
            assert!(
                log.iter().all(|line| !is_message_id_backfill(line)),
                "page {} backfilled again: {log:?}",
                pages.len()
            );
        }
        let more = page.more;
        pages.push(page.changes);
        cursor = Some(page.cursor);
        if !more {
            break;
        }
        assert!(pages.len() < 20, "sync does not end");
    }
    assert!(
        pages.len() > 3,
        "expected several pages, got {}",
        pages.len()
    );
    let changes = pages.into_iter().flatten().collect::<Vec<_>>();
    let shared: Vec<_> = new_messages(&changes)
        .into_iter()
        .filter(|m| subject(m) == "shared")
        .collect();
    assert_eq!(shared.len(), 1, "{changes:?}");
    assert_eq!(shared[0].remote_id, "INBOX/101:1");
    let joined = changes.iter().any(|change| {
        matches!(change, Change::Folders { remote_id, folders }
            if remote_id == "INBOX/101:1"
                && folders.len() == 3
                && folders.iter().any(|f| f == "INBOX")
                && folders.iter().any(|f| f == "Archive")
                && folders.iter().any(|f| f == "Sent"))
    });
    assert!(joined, "{changes:?}");
}

#[tokio::test]
async fn copies_in_several_folders_stay_one_message() {
    let world = World::new(PLAIN).await;
    {
        let mut s = world.imap.lock();
        let uid = s.append("INBOX", &message("same@example.com", "shared"), DAY1, &[]);
        s.copy("INBOX", uid, "Archive");
        s.copy("INBOX", uid, "Sent");
    }
    // One message per call, so the later copies join through the index, not the same page.
    let (calls, _) = sync_all(&world.source(), None, 1).await;
    let changes = calls.concat();
    let shared = new_messages(&changes);
    assert_eq!(shared.len(), 1, "{changes:?}");
    assert_eq!(shared[0].remote_id, "INBOX/101:1");
    assert!(changes.iter().any(|change| {
        matches!(change, Change::Folders { remote_id, folders }
            if remote_id == "INBOX/101:1" && folders.as_slice() == ["INBOX", "Archive", "Sent"])
    }));
    assert!(
        world
            .imap
            .lock()
            .log
            .iter()
            .all(|line| !is_message_id_search(line))
    );
}

#[tokio::test]
async fn a_gone_copy_leaves_the_index_and_is_not_joined() {
    let world = World::new(PLAIN).await;
    let uid = world
        .imap
        .lock()
        .append("INBOX", &message("same@example.com", "one"), DAY1, &[]);
    let source = world.source();
    let (_, cursor) = sync_all(&source, None, 10).await;
    let hash = message_id_hash(&cursor, "INBOX", "1");
    assert!(hash.is_some(), "{}", cursor.0);
    assert!(!cursor.0.contains("same@example.com"), "{}", cursor.0);
    world.imap.lock().expunge("INBOX", uid);
    let (calls, cursor) = sync_all(&source, Some(cursor), 10).await;
    assert!(calls.concat().contains(&Change::Deleted {
        remote_id: format!("INBOX/101:{uid}"),
    }));
    assert!(message_id_hash(&cursor, "INBOX", "1").is_none());

    // A later copy of the same message must not join the copy that is gone.
    world
        .imap
        .lock()
        .append("Archive", &message("same@example.com", "again"), DAY2, &[]);
    let (calls, cursor) = sync_all(&source, Some(cursor), 10).await;
    let changes = calls.concat();
    let new = new_messages(&changes);
    assert_eq!(new.len(), 1, "{changes:?}");
    assert_eq!(new[0].remote_id, "Archive/102:1");
    assert_eq!(new[0].folders, ["Archive"]);
    assert!(!changes.iter().any(|change| matches!(
        change,
        Change::Folders { remote_id, .. } if remote_id.starts_with("INBOX/")
    )));
    assert_eq!(message_id_hash(&cursor, "Archive", "1"), hash);
    assert!(message_id_hash(&cursor, "INBOX", "1").is_none());
    assert!(!cursor.0.contains("same@example.com"), "{}", cursor.0);
}

#[tokio::test]
async fn a_promoted_alias_stays_findable_after_the_naming_copy_is_gone() {
    let world = World::new(PLAIN).await;
    let inbox_uid = {
        let mut s = world.imap.lock();
        let uid = s.append("INBOX", &message("same@example.com", "shared"), DAY1, &[]);
        s.copy("INBOX", uid, "Archive");
        uid
    };
    let source = world.source();
    let (_, cursor) = sync_all(&source, None, 10).await;
    let hash = message_id_hash(&cursor, "INBOX", "1");
    assert!(hash.is_some(), "{}", cursor.0);
    // The alias has no stored id, and its mailbox is already indexed, so only promotion
    // can keep the Message-ID. A backfill will not run.
    let cursor = without_folder_message_ids(&cursor, "Archive");
    assert!(folder_indexed(&cursor, "Archive"));
    assert!(message_id_hash(&cursor, "Archive", "1").is_none());
    world.imap.lock().expunge("INBOX", inbox_uid);
    let (calls, cursor) = sync_all(&source, Some(cursor), 10).await;
    let changes = calls.concat();
    assert!(changes.contains(&Change::Deleted {
        remote_id: format!("INBOX/101:{inbox_uid}"),
    }));
    let promoted = new_messages(&changes);
    assert_eq!(promoted.len(), 1, "{changes:?}");
    assert_eq!(promoted[0].remote_id, "Archive/102:1");
    assert!(message_id_hash(&cursor, "INBOX", &inbox_uid.to_string()).is_none());
    assert_eq!(message_id_hash(&cursor, "Archive", "1"), hash);

    world
        .imap
        .lock()
        .append("Sent", &message("same@example.com", "shared"), DAY2, &[]);
    let start = world.imap.lock().log.len();
    let (calls, _) = sync_all(&source, Some(cursor), 10).await;
    let log = world.imap.lock().log[start..].to_vec();
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );
    let changes = calls.concat();
    assert!(
        changes.iter().any(
            |change| matches!(change, Change::Folders { remote_id, folders }
            if remote_id == "Archive/102:1" && folders.as_slice() == ["Archive", "Sent"])
        ),
        "{changes:?}"
    );
    assert!(new_messages(&changes).is_empty(), "{changes:?}");
}

#[tokio::test]
async fn an_old_cursor_is_backfilled_once_and_later_pages_stay_local() {
    let world = World::new(PLAIN).await;
    {
        let mut s = world.imap.lock();
        s.append("INBOX", &message("a@example.com", "kept"), DAY1, &[]);
        s.append("INBOX", &without_message_id("no id"), DAY2, &[]);
        s.append("Archive", &message("b@example.com", "filed"), DAY3, &[]);
    }
    let source = world.source();
    let (_, cursor) = sync_all(&source, None, 10).await;
    let cursor = without_message_id_index(&cursor);
    assert!(!folder_indexed(&cursor, "INBOX"));
    assert!(!folder_indexed(&cursor, "Archive"));
    world
        .imap
        .lock()
        .append("INBOX", &message("c@example.com", "new"), DAY4, &[]);
    world.imap.lock().log.clear();
    let page = source.sync(Some(&cursor), 10).await.unwrap();
    let log = world.imap.lock().log.clone();
    let fetches: Vec<_> = log
        .iter()
        .filter(|line| is_message_id_backfill(line))
        .collect();
    assert_eq!(
        fetches.len(),
        2,
        "one header fetch per known folder: {log:?}"
    );
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );
    assert!(log.iter().any(|line| line == "EXAMINE Archive"), "{log:?}");
    assert!(folder_indexed(&page.cursor, "INBOX"));
    assert!(folder_indexed(&page.cursor, "Archive"));
    let inbox = message_id_hash(&page.cursor, "INBOX", "1");
    let archive = message_id_hash(&page.cursor, "Archive", "1");
    assert!(inbox.is_some() && archive.is_some() && inbox != archive);
    assert!(
        !page.cursor.0.contains("a@example.com"),
        "{}",
        page.cursor.0
    );
    assert!(
        !page.cursor.0.contains("b@example.com"),
        "{}",
        page.cursor.0
    );
    // The message with no Message-ID was fetched with the folder and is not stored.
    assert!(message_id_hash(&page.cursor, "INBOX", "2").is_none());

    world
        .imap
        .lock()
        .append("INBOX", &message("d@example.com", "later"), DAY5, &[]);
    world.imap.lock().log.clear();
    let later = source.sync(Some(&page.cursor), 10).await.unwrap();
    let log = world.imap.lock().log.clone();
    assert!(
        log.iter().all(|line| !is_message_id_backfill(line)),
        "the folder with no Message-ID was fetched again: {log:?}"
    );
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );
    // Archive did not change and is indexed, so the copy lookup does not open it.
    assert!(log.iter().all(|line| line != "EXAMINE Archive"), "{log:?}");
    assert_eq!(subject(new_messages(&later.changes)[0]), "later");

    world
        .imap
        .lock()
        .append("INBOX", &message("e@example.com", "last"), DAY5, &[]);
    world.imap.lock().log.clear();
    let _ = source.sync(Some(&later.cursor), 10).await.unwrap();
    let log = world.imap.lock().log.clone();
    assert!(
        log.iter().all(|line| !is_message_id_backfill(line)),
        "{log:?}"
    );
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );
    assert!(log.iter().all(|line| line != "EXAMINE Archive"), "{log:?}");
}

#[tokio::test]
async fn a_uidvalidity_change_still_expires_the_cursor() {
    let world = World::new(PLAIN).await;
    world
        .imap
        .lock()
        .append("INBOX", &message("1@example.com", "one"), DAY1, &[]);
    let source = world.source();
    let (_, cursor) = sync_all(&source, None, 10).await;
    assert!(folder_indexed(&cursor, "INBOX"));
    world.imap.lock().mailbox("INBOX").uidvalidity = 999;
    let result = source.sync(Some(&cursor), 10).await;
    assert!(matches!(result, Err(Error::CursorExpired(_))), "{result:?}");
}

#[tokio::test]
async fn server_search_still_joins_copies() {
    let world = World::new(PLAIN).await;
    let uid = {
        let mut s = world.imap.lock();
        let uid = s.append("INBOX", &message("same@example.com", "one"), DAY1, &[]);
        s.copy("INBOX", uid, "Sent");
        uid
    };
    let source = world.source();
    let (_, cursor) = sync_all(&source, None, 10).await;
    assert!(
        world
            .imap
            .lock()
            .log
            .iter()
            .all(|line| !is_message_id_search(line)),
        "sync joined the copy from the index"
    );
    world.imap.lock().log.clear();
    // Moving the naming copy away still asks the server which other mailboxes hold it.
    let move_away = Action::Move {
        remote_id: format!("INBOX/101:{uid}"),
        add: vec!["Archive".into()],
        remove: vec!["INBOX".into()],
    };
    assert_eq!(source.apply(&move_away).await.unwrap(), Applied::Unknown);
    let searches = world.imap.lock().logged("UID SEARCH");
    assert!(
        searches
            .iter()
            .any(|line| line.contains("HEADER Message-ID")),
        "{searches:?}"
    );
    let (calls, _) = sync_all(&source, Some(cursor), 10).await;
    let named: Vec<_> = calls
        .iter()
        .flat_map(|page| new_messages(page))
        .map(|m| m.remote_id.clone())
        .collect();
    assert_eq!(named, ["Sent/103:1"]);
}

#[tokio::test]
async fn a_message_id_that_is_not_printable_ascii_stays_apart() {
    let world = World::new(PLAIN).await;
    {
        let mut s = world.imap.lock();
        let uid = s.append(
            "INBOX",
            &message("caf\u{e9}@example.com", "left"),
            DAY1,
            &[],
        );
        s.copy("INBOX", uid, "Archive");
    }
    let (calls, _) = sync_all(&world.source(), None, 1).await;
    let changes = calls.concat();
    assert_eq!(new_messages(&changes).len(), 2, "{changes:?}");
    assert!(
        !changes
            .iter()
            .any(|change| matches!(change, Change::Folders { .. }))
    );
}

/// Sync a message, then move it to Archive from another client, before the next sync.
async fn moved_out_of_inbox() -> (World, hyperbox_imap::ImapSource, SyncCursor) {
    let world = World::new(PLAIN).await;
    let uid = world
        .imap
        .lock()
        .append("INBOX", &message("same@example.com", "moved"), DAY1, &[]);
    let source = world.source();
    let (_, cursor) = sync_all(&source, None, 10).await;
    {
        let mut server = world.imap.lock();
        server.copy("INBOX", uid, "Archive");
        server.expunge("INBOX", uid);
        server.log.clear();
    }
    (world, source, cursor)
}

#[tokio::test]
async fn search_finds_a_message_moved_before_the_next_sync() {
    let (world, source, cursor) = moved_out_of_inbox().await;
    let page = source
        .search(&parse("moved").unwrap(), 10, Some(&cursor), &HashSet::new())
        .await
        .unwrap();
    assert_eq!(page.messages.len(), 1, "{:?}", page.messages);
    assert_eq!(page.messages[0].remote_id, "Archive/102:1");
    assert_eq!(page.messages[0].folders, ["Archive"]);
    let log = world.imap.lock().log.clone();
    assert!(
        log.iter().any(|line| line == "EXAMINE INBOX"),
        "the stale index hit was not checked: {log:?}"
    );
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );
}

#[tokio::test]
async fn opening_archive_does_not_join_a_copy_that_is_already_gone() {
    let (world, source, cursor) = moved_out_of_inbox().await;
    let (page, _) = source
        .folder_page_with_state("Archive", None, 10, Some(&cursor))
        .await
        .unwrap();
    let new = new_messages(&page.changes);
    assert_eq!(new.len(), 1, "{:?}", page.changes);
    assert_eq!(new[0].remote_id, "Archive/102:1");
    assert_eq!(new[0].folders, ["Archive"]);
    assert!(
        !page.changes.iter().any(|change| matches!(
            change,
            Change::Folders { remote_id, .. } if remote_id.starts_with("INBOX/")
        )),
        "{:?}",
        page.changes
    );
    let log = world.imap.lock().log.clone();
    assert!(
        log.iter().any(|line| line == "EXAMINE INBOX"),
        "the stale index hit was not checked: {log:?}"
    );
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );
}

#[tokio::test]
async fn lookup_expires_when_an_unscanned_folder_changes_uidvalidity() {
    let world = World::new(PLAIN).await;
    let uid = world
        .imap
        .lock()
        .append("INBOX", &message("same@example.com", "kept"), DAY1, &[]);
    let source = world.source();
    let (_, cursor) = sync_all(&source, None, 10).await;
    {
        let mut server = world.imap.lock();
        server.copy("INBOX", uid, "Archive");
        server.mailbox("INBOX").uidvalidity = 999;
        server.log.clear();
    }
    let result = source
        .folder_page_with_state("Archive", None, 10, Some(&cursor))
        .await;
    assert!(matches!(result, Err(Error::CursorExpired(_))), "{result:?}");
    let log = world.imap.lock().log.clone();
    assert!(
        log.iter().any(|line| line == "EXAMINE INBOX"),
        "the lookup did not open the indexed folder: {log:?}"
    );
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );
}

#[tokio::test]
async fn search_records_the_message_id_of_a_new_alias() {
    let world = World::new(PLAIN).await;
    let uid = world
        .imap
        .lock()
        .append("INBOX", &message("same@example.com", "kept"), DAY1, &[]);
    let source = world.source();
    let (_, cursor) = sync_all(&source, None, 10).await;
    let hash = message_id_hash(&cursor, "INBOX", &uid.to_string());
    assert!(hash.is_some(), "{}", cursor.0);
    let sent = world.imap.lock().copy("INBOX", uid, "Sent");
    world.imap.lock().log.clear();
    let page = source
        .search(
            &parse("in:sent").unwrap(),
            10,
            Some(&cursor),
            &HashSet::new(),
        )
        .await
        .unwrap();
    let saved = page
        .identity_state
        .expect("the new alias is part of the cursor");
    assert_eq!(
        message_id_hash(&saved, "Sent", &sent.to_string()),
        hash,
        "{}",
        saved.0
    );
    assert!(!saved.0.contains("same@example.com"), "{}", saved.0);
    let log = world.imap.lock().log.clone();
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );
}

#[tokio::test]
async fn an_empty_backfill_fetch_is_retried_and_still_joins() {
    let world = World::new(PLAIN).await;
    world
        .imap
        .lock()
        .append("INBOX", &message("a@example.com", "kept"), DAY1, &[]);
    let source = world.source();
    let (_, cursor) = sync_all(&source, None, 10).await;
    let cursor = without_message_id_index(&cursor);
    world.imap.lock().fail_next(
        "UID FETCH 1 (UID BODY.PEEK[HEADER.FIELDS (MESSAGE-ID)])",
        "OK fetched",
    );
    world.imap.lock().log.clear();
    let page = source.sync(Some(&cursor), 10).await.unwrap();
    let log = world.imap.lock().log.clone();
    let fetches: Vec<_> = log
        .iter()
        .filter(|line| is_message_id_backfill(line))
        .collect();
    assert!(
        fetches.len() >= 2,
        "the empty batch was not retried per UID: {log:?}"
    );
    assert!(folder_indexed(&page.cursor, "INBOX"), "{}", page.cursor.0);
    let hash = message_id_hash(&page.cursor, "INBOX", "1");
    assert!(hash.is_some(), "{}", page.cursor.0);
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );

    world
        .imap
        .lock()
        .append("Archive", &message("a@example.com", "again"), DAY2, &[]);
    world.imap.lock().log.clear();
    let (calls, _) = sync_all(&source, Some(page.cursor), 10).await;
    let changes = calls.concat();
    let log = world.imap.lock().log.clone();
    assert!(
        log.iter().all(|line| !is_message_id_backfill(line)),
        "a completed backfill ran again: {log:?}"
    );
    assert!(new_messages(&changes).is_empty(), "{changes:?}");
    assert!(
        changes.iter().any(|change| matches!(
            change,
            Change::Folders { remote_id, folders }
                if remote_id == "INBOX/101:1" && folders.as_slice() == ["INBOX", "Archive"]
        )),
        "{changes:?}"
    );
}

#[tokio::test]
async fn an_unreadable_backfill_line_does_not_finish_the_index() {
    let world = World::new(PLAIN).await;
    world
        .imap
        .lock()
        .append("INBOX", &message("a@example.com", "kept"), DAY1, &[]);
    let source = world.source();
    let (_, cursor) = sync_all(&source, None, 10).await;
    let cursor = without_message_id_index(&cursor);
    world.imap.lock().garbled_fetches = 8;
    world.imap.lock().log.clear();
    let page = source.sync(Some(&cursor), 10).await.unwrap();
    assert!(!page.more, "a step that stored nothing must not spin");
    assert!(!folder_indexed(&page.cursor, "INBOX"), "{}", page.cursor.0);
    assert!(message_id_hash(&page.cursor, "INBOX", "1").is_none());
    let log = world.imap.lock().log.clone();
    assert!(
        log.iter().any(|line| is_message_id_backfill(line)),
        "the garbled batch was not fetched: {log:?}"
    );
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );

    world.imap.lock().garbled_fetches = 0;
    world.imap.lock().log.clear();
    let page = source.sync(Some(&page.cursor), 10).await.unwrap();
    assert!(folder_indexed(&page.cursor, "INBOX"), "{}", page.cursor.0);
    assert!(message_id_hash(&page.cursor, "INBOX", "1").is_some());
    let log = world.imap.lock().log.clone();
    assert!(
        log.iter().any(|line| is_message_id_backfill(line)),
        "{log:?}"
    );
}

/// One past a backfill step, so the last UID waits for the next call.
const PAST_ONE_STEP: u32 = 201;

#[tokio::test]
async fn a_backfill_past_one_step_resumes_from_the_saved_cursor() {
    let (world, source, cursor) = filled_inbox(PAST_ONE_STEP).await;
    assert_eq!(indexed_count(&cursor, "INBOX"), 0, "{}", cursor.0);
    let first = source.sync(Some(&cursor), 100).await.unwrap();
    assert!(first.more, "one UID past the step must leave another page");
    assert!(!folder_indexed(&first.cursor, "INBOX"));
    assert_eq!(
        indexed_count(&first.cursor, "INBOX"),
        200,
        "{}",
        first.cursor.0
    );
    let log = world.imap.lock().log.clone();
    let fetches: Vec<_> = log
        .iter()
        .filter(|line| is_message_id_backfill(line))
        .cloned()
        .collect();
    assert_eq!(fetches.len(), 1, "{log:?}");
    assert!(
        fetches[0].contains("1:200"),
        "first step fetched the wrong UIDs: {fetches:?}"
    );
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );

    world.imap.lock().log.clear();
    let second = source.sync(Some(&first.cursor), 100).await.unwrap();
    assert!(!second.more);
    assert!(folder_indexed(&second.cursor, "INBOX"));
    assert_eq!(
        indexed_count(&second.cursor, "INBOX"),
        201,
        "{}",
        second.cursor.0
    );
    let log = world.imap.lock().log.clone();
    let fetches: Vec<_> = log
        .iter()
        .filter(|line| is_message_id_backfill(line))
        .cloned()
        .collect();
    assert_eq!(fetches.len(), 1, "{log:?}");
    assert!(
        fetches[0].contains("FETCH 201"),
        "the resume repeated or skipped UIDs: {fetches:?}"
    );
    assert!(!fetches[0].contains("1:200"), "{fetches:?}");
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );
}

#[tokio::test]
async fn folder_open_and_search_do_not_backfill_an_old_cursor() {
    let world = World::new(PLAIN).await;
    {
        let mut server = world.imap.lock();
        server.append("INBOX", &message("a@example.com", "kept"), DAY1, &[]);
        server.append("Archive", &message("b@example.com", "filed"), DAY2, &[]);
    }
    let source = world.source();
    let (_, cursor) = sync_all(&source, None, 10).await;
    let cursor = without_message_id_index(&cursor);
    world.imap.lock().log.clear();
    source
        .folder_page_with_state("INBOX", None, 10, Some(&cursor))
        .await
        .unwrap();
    let log = world.imap.lock().log.clone();
    assert!(
        log.iter().all(|line| !is_message_id_backfill(line)),
        "folder open backfilled: {log:?}"
    );
    world.imap.lock().log.clear();
    source
        .search(&parse("kept").unwrap(), 10, Some(&cursor), &HashSet::new())
        .await
        .unwrap();
    let log = world.imap.lock().log.clone();
    assert!(
        log.iter().all(|line| !is_message_id_backfill(line)),
        "search backfilled: {log:?}"
    );
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );
}

/// Known INBOX messages with the index stripped. The last UID is past one backfill step.
async fn filled_inbox(count: u32) -> (World, hyperbox_imap::ImapSource, SyncCursor) {
    let world = World::new(PLAIN).await;
    {
        let mut server = world.imap.lock();
        for n in 1..=count {
            server.append(
                "INBOX",
                &message(&format!("{n}@example.com"), &format!("m{n}")),
                DAY1,
                &[],
            );
        }
    }
    let source = world.source();
    let (_, cursor) = sync_all(&source, None, 100).await;
    assert!(folder_indexed(&cursor, "INBOX"), "{}", cursor.0);
    let cursor = without_message_id_index(&cursor);
    world.imap.lock().log.clear();
    (world, source, cursor)
}

/// The last INBOX UID is copied to Archive before the index can learn that UID.
async fn inbox_waiting_on_the_last_uid() -> (World, hyperbox_imap::ImapSource, SyncCursor) {
    let (world, source, cursor) = filled_inbox(PAST_ONE_STEP).await;
    world.imap.lock().copy("INBOX", PAST_ONE_STEP, "Archive");
    world.imap.lock().log.clear();
    (world, source, cursor)
}

fn assert_copy_saved_now(changes: &[Change]) {
    assert!(
        new_messages(changes)
            .iter()
            .any(|message| message.remote_id == "Archive/102:1"),
        "the copy was not saved on this page: {changes:?}"
    );
}

fn assert_copy_merged_into_the_inbox_message(changes: &[Change]) {
    assert!(
        changes.iter().any(|change| matches!(
            change,
            Change::Deleted { remote_id } if remote_id == "Archive/102:1"
        )),
        "the temporary copy was not deleted: {changes:?}"
    );
    // A later page emits Folders. The page that also saves the surviving message
    // puts both mailboxes on that Summary instead, and omits a second Folders change.
    let merged = changes.iter().any(|change| match change {
        Change::Folders { remote_id, folders }
            if remote_id == "INBOX/101:201" && folders.as_slice() == ["INBOX", "Archive"] =>
        {
            true
        }
        Change::Summary(summary)
            if summary.remote_id == "INBOX/101:201"
                && summary.folders.as_slice() == ["INBOX", "Archive"] =>
        {
            true
        }
        _ => false,
    });
    assert!(merged, "{changes:?}");
}

#[tokio::test]
async fn a_copy_during_a_partial_backfill_joins_when_the_index_finishes() {
    let (world, source, cursor) = inbox_waiting_on_the_last_uid().await;
    // A message with no Message-ID is saved on its own, beside the copy.
    world
        .imap
        .lock()
        .append("Archive", &without_message_id("plain"), DAY2, &[]);
    let first = source.sync(Some(&cursor), 100).await.unwrap();
    assert!(first.more, "the last UID still needs a page");
    assert!(!folder_indexed(&first.cursor, "INBOX"));
    assert_eq!(indexed_count(&first.cursor, "INBOX"), 200);
    assert_copy_saved_now(&first.changes);
    let subjects: Vec<_> = new_messages(&first.changes)
        .into_iter()
        .map(subject)
        .collect();
    assert!(
        subjects.contains(&"m201".to_owned()) && subjects.contains(&"plain".to_owned()),
        "{subjects:?}"
    );
    assert!(
        world
            .imap
            .lock()
            .log
            .iter()
            .all(|line| !is_message_id_search(line)),
        "{:?}",
        world.imap.lock().log
    );

    let (calls, cursor) = sync_all(&source, Some(first.cursor), 100).await;
    let changes = calls.concat();
    assert_copy_merged_into_the_inbox_message(&changes);
    assert_eq!(
        message_id_hash(&cursor, "INBOX", "201"),
        message_id_hash(&cursor, "Archive", "1")
    );
    assert!(message_id_hash(&cursor, "INBOX", "201").is_some());
    assert!(folder_indexed(&cursor, "INBOX"));
    let log = world.imap.lock().log.clone();
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );
}

#[tokio::test]
async fn folder_open_during_a_partial_backfill_does_not_split_the_copy() {
    let (world, source, cursor) = inbox_waiting_on_the_last_uid().await;
    let first = source.sync(Some(&cursor), 100).await.unwrap();
    assert!(first.more);
    assert_eq!(indexed_count(&first.cursor, "INBOX"), 200);
    assert_copy_saved_now(&first.changes);
    world.imap.lock().log.clear();
    // Opening INBOX fetches the header of the last UID, which the step has not indexed yet.
    let (page, state) = source
        .folder_page_with_state("INBOX", None, 10, Some(&first.cursor))
        .await
        .unwrap();
    assert_copy_merged_into_the_inbox_message(&page.changes);
    let state = state.expect("the account cursor");
    assert_eq!(
        message_id_hash(&state, "INBOX", "201"),
        message_id_hash(&state, "Archive", "1")
    );
    let log = world.imap.lock().log.clone();
    assert!(
        log.iter().all(|line| !is_message_id_backfill(line)),
        "folder open backfilled: {log:?}"
    );
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );
}

#[tokio::test]
async fn search_during_a_partial_backfill_does_not_split_the_copy() {
    let (world, source, cursor) = inbox_waiting_on_the_last_uid().await;
    let first = source.sync(Some(&cursor), 100).await.unwrap();
    assert!(first.more);
    assert_eq!(indexed_count(&first.cursor, "INBOX"), 200);
    assert_copy_saved_now(&first.changes);
    world.imap.lock().log.clear();
    let page = source
        .search(
            &parse("m201").unwrap(),
            10,
            Some(&first.cursor),
            &HashSet::new(),
        )
        .await
        .unwrap();
    assert!(
        page.messages
            .iter()
            .any(|message| message.remote_id == "INBOX/101:201"),
        "{:?}",
        page.messages
    );
    assert!(
        page.messages
            .iter()
            .all(|message| message.remote_id != "Archive/102:1"),
        "{:?}",
        page.messages
    );
    let saved = page.identity_state.expect("search stashes the merge");
    let log = world.imap.lock().log.clone();
    assert!(
        log.iter().all(|line| !is_message_id_backfill(line)),
        "search backfilled: {log:?}"
    );
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );
    let (calls, cursor) = sync_all(&source, Some(saved), 100).await;
    assert_copy_merged_into_the_inbox_message(&calls.concat());
    assert_eq!(
        message_id_hash(&cursor, "INBOX", "201"),
        message_id_hash(&cursor, "Archive", "1")
    );
}

fn apply_local(local: &mut BTreeMap<String, Vec<String>>, changes: &[Change]) {
    for change in changes {
        match change {
            Change::Summary(message) => {
                local.insert(message.remote_id.clone(), message.folders.clone());
            }
            Change::New(message) => {
                local.insert(message.remote_id.clone(), message.folders.clone());
            }
            Change::Deleted { remote_id } => {
                local.remove(remote_id);
            }
            Change::Folders { remote_id, folders } => {
                if let Some(stored) = local.get_mut(remote_id) {
                    *stored = folders.clone();
                }
            }
            Change::Flags { .. } => {}
        }
    }
}

fn deletes(changes: &[Change], remote_id: &str) -> bool {
    changes
        .iter()
        .any(|change| matches!(change, Change::Deleted { remote_id: id } if id == remote_id))
}

/// A Summary after Deleted for the same remote id puts a row back that this page removed.
fn reannounces_a_deleted_id(changes: &[Change]) -> bool {
    let mut deleted = HashSet::new();
    for change in changes {
        let announced = match change {
            Change::Deleted { remote_id } => {
                deleted.insert(remote_id.clone());
                None
            }
            Change::Summary(message) => Some(message.remote_id.as_str()),
            Change::New(message) => Some(message.remote_id.as_str()),
            _ => None,
        };
        if announced.is_some_and(|remote_id| deleted.contains(remote_id)) {
            return true;
        }
    }
    false
}

/// Search learns a third copy while the older UID is still unindexed. The temporary
/// duplicate must not take the older Message's remote id with it.
#[tokio::test]
async fn search_with_a_third_copy_during_backfill_keeps_the_message() {
    let (world, source, cursor) = inbox_waiting_on_the_last_uid().await;
    let mut local = BTreeMap::new();
    for uid in 1..=PAST_ONE_STEP {
        local.insert(format!("INBOX/101:{uid}"), vec!["INBOX".to_owned()]);
    }
    let stored: HashSet<String> = local.keys().cloned().collect();
    let first = source.sync(Some(&cursor), 100).await.unwrap();
    assert!(first.more, "the last UID still needs a page");
    apply_local(&mut local, &first.changes);
    assert_copy_saved_now(&first.changes);
    assert!(
        world
            .imap
            .lock()
            .log
            .iter()
            .all(|line| !is_message_id_search(line)),
        "{:?}",
        world.imap.lock().log
    );
    let mut stored = stored;
    stored.insert("Archive/102:1".to_owned());
    world.imap.lock().copy("INBOX", PAST_ONE_STEP, "Sent");
    world.imap.lock().log.clear();
    let found = source
        .search(&parse("m201").unwrap(), 10, Some(&first.cursor), &stored)
        .await
        .unwrap();
    assert!(
        found.messages.iter().any(|message| {
            message.remote_id == "INBOX/101:201"
                && message.folders.as_slice() == ["INBOX", "Archive", "Sent"]
        }),
        "{:?}",
        found.messages
    );
    assert!(
        found
            .messages
            .iter()
            .all(|message| message.remote_id != "Archive/102:1"),
        "{:?}",
        found.messages
    );
    let saved = found.identity_state.expect("search records the third copy");
    for message in found.messages {
        apply_local(&mut local, &[Change::Summary(message)]);
    }
    let log = world.imap.lock().log.clone();
    assert!(
        log.iter().all(|line| !is_message_id_backfill(line)),
        "search backfilled: {log:?}"
    );
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );
    world.imap.lock().log.clear();
    let (calls, cursor) = sync_all(&source, Some(saved), 100).await;
    let changes = calls.concat();
    assert!(!deletes(&changes, "INBOX/101:201"), "{changes:?}");
    assert!(!reannounces_a_deleted_id(&changes), "{changes:?}");
    apply_local(&mut local, &changes);
    source.refresh();
    let (calls, _) = sync_all(&source, Some(cursor), 100).await;
    let changes = calls.concat();
    assert!(!deletes(&changes, "INBOX/101:201"), "{changes:?}");
    apply_local(&mut local, &changes);
    assert_eq!(
        local.get("INBOX/101:201").map(|folders| folders.join(",")),
        Some("INBOX,Archive,Sent".to_owned()),
        "{local:?}"
    );
    assert!(!local.contains_key("Archive/102:1"), "{local:?}");
    assert!(!local.contains_key("Sent/103:1"), "{local:?}");
    assert_eq!(local.len(), PAST_ONE_STEP as usize, "{local:?}");
    assert!(world.imap.lock().uids("INBOX").contains(&PAST_ONE_STEP));
    let log = world.imap.lock().log.clone();
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );
}

/// The naming copy of a temporary duplicate is expunged before the older id is learned.
/// Promotion must not leave a second Message after the backfill merges them.
#[tokio::test]
async fn a_promoted_temporary_duplicate_merges_when_the_older_id_is_learned() {
    let (world, source, cursor) = filled_inbox(PAST_ONE_STEP).await;
    {
        let mut server = world.imap.lock();
        server.copy("INBOX", PAST_ONE_STEP, "Archive");
        server.copy("INBOX", PAST_ONE_STEP, "Sent");
    }
    let mut local = BTreeMap::new();
    for uid in 1..=PAST_ONE_STEP {
        local.insert(format!("INBOX/101:{uid}"), vec!["INBOX".to_owned()]);
    }
    let first = source.sync(Some(&cursor), 100).await.unwrap();
    assert!(first.more, "the last UID still needs a page");
    apply_local(&mut local, &first.changes);
    let temporary: Vec<_> = new_messages(&first.changes)
        .into_iter()
        .filter(|message| subject(message) == "m201")
        .collect();
    assert_eq!(temporary.len(), 1, "{:?}", first.changes);
    assert_eq!(temporary[0].remote_id, "Archive/102:1");
    assert_eq!(temporary[0].folders, ["Archive", "Sent"]);
    world.imap.lock().expunge("Archive", 1);
    world.imap.lock().log.clear();
    let second = source.sync(Some(&first.cursor), 100).await.unwrap();
    assert!(
        !reannounces_a_deleted_id(&second.changes),
        "{:?}",
        second.changes
    );
    assert!(
        !deletes(&second.changes, "INBOX/101:201"),
        "{:?}",
        second.changes
    );
    apply_local(&mut local, &second.changes);
    let (calls, cursor) = sync_all(&source, Some(second.cursor), 100).await;
    let changes = calls.concat();
    assert!(!deletes(&changes, "INBOX/101:201"), "{changes:?}");
    assert!(!reannounces_a_deleted_id(&changes), "{changes:?}");
    apply_local(&mut local, &changes);
    source.refresh();
    let (calls, cursor) = sync_all(&source, Some(cursor), 100).await;
    let changes = calls.concat();
    assert!(!deletes(&changes, "INBOX/101:201"), "{changes:?}");
    apply_local(&mut local, &changes);
    assert_eq!(
        local.get("INBOX/101:201").map(|folders| folders.join(",")),
        Some("INBOX,Sent".to_owned()),
        "{local:?}"
    );
    assert!(!local.contains_key("Archive/102:1"), "{local:?}");
    assert!(!local.contains_key("Sent/103:1"), "{local:?}");
    assert_eq!(local.len(), PAST_ONE_STEP as usize, "{local:?}");
    world.imap.lock().expunge("Sent", 1);
    let (calls, _) = sync_all(&source, Some(cursor), 100).await;
    let changes = calls.concat();
    assert!(!deletes(&changes, "INBOX/101:201"), "{changes:?}");
    assert!(!reannounces_a_deleted_id(&changes), "{changes:?}");
    apply_local(&mut local, &changes);
    assert_eq!(
        local.get("INBOX/101:201").map(|folders| folders.join(",")),
        Some("INBOX".to_owned()),
        "{local:?}"
    );
    assert!(!local.contains_key("Sent/103:1"), "{local:?}");
    assert_eq!(local.len(), PAST_ONE_STEP as usize, "{local:?}");
    let log = world.imap.lock().log.clone();
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );
}

#[tokio::test]
async fn a_window_does_not_join_a_moved_message_to_the_deferred_folder() {
    let world = World::new(PLAIN).await;
    let inbox_uid = {
        let mut server = world.imap.lock();
        for n in 1..=3 {
            server.append(
                "Sent",
                &message(&format!("old{n}@example.com"), &format!("old{n}")),
                "10-Nov-2026 10:00:00 +0000",
                &[],
            );
        }
        server.append(
            "INBOX",
            &message("same@example.com", "moved"),
            "18-Nov-2026 10:00:00 +0000",
            &[],
        )
    };
    let clock = super::connect::FakeClock::new();
    let source = world.source().with_clock(clock).with_window(14);
    let first = source.sync(None, 1).await.unwrap();
    assert!(first.more, "Sent still has mail inside the window");
    assert_eq!(folder_number(&first.cursor, "INBOX", "below"), 1);
    assert!(folder_number(&first.cursor, "Sent", "below") > 1);
    assert!(message_id_hash(&first.cursor, "INBOX", &inbox_uid.to_string()).is_some());

    let sent_uid = {
        let mut server = world.imap.lock();
        let sent_uid = server.copy("INBOX", inbox_uid, "Sent");
        server.expunge("INBOX", inbox_uid);
        server.log.clear();
        sent_uid
    };
    let page = source.sync(Some(&first.cursor), 1).await.unwrap();
    assert!(page.more, "Sent is still draining");
    let new = new_messages(&page.changes);
    assert_eq!(new.len(), 1, "{:?}", page.changes);
    assert_eq!(new[0].remote_id, format!("Sent/103:{sent_uid}"));
    assert_eq!(new[0].folders, ["Sent"]);
    assert!(
        !page.changes.iter().any(|change| matches!(
            change,
            Change::Folders { remote_id, .. } if remote_id == "INBOX/101:1"
        )),
        "{:?}",
        page.changes
    );
    let log = world.imap.lock().log.clone();
    assert!(
        log.windows(2)
            .all(|pair| !(pair[0] == "EXAMINE INBOX" && pair[1].contains("(UID FLAGS)"))),
        "INBOX was scanned, so it was not deferred: {log:?}"
    );
    assert!(
        log.iter().any(|line| line == "EXAMINE INBOX"),
        "the deferred folder was not checked: {log:?}"
    );
    assert!(
        log.iter().any(|line| line == "UID SEARCH UID 1"),
        "the stale UID was not checked: {log:?}"
    );
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );
}

#[tokio::test]
async fn a_no_to_the_backfill_fetch_leaves_the_uid_pending_and_saves_new_mail() {
    let (world, source, cursor) = filled_inbox(1).await;
    world.imap.lock().message_id_fetch_no = true;
    world
        .imap
        .lock()
        .append("INBOX", &message("new@example.com", "fresh"), DAY2, &[]);
    let page = source.sync(Some(&cursor), 10).await.unwrap();
    let subjects: Vec<_> = new_messages(&page.changes)
        .into_iter()
        .map(subject)
        .collect();
    assert_eq!(subjects, ["fresh"], "{:?}", page.changes);
    assert!(!folder_indexed(&page.cursor, "INBOX"), "{}", page.cursor.0);
    assert!(message_id_hash(&page.cursor, "INBOX", "1").is_none());
    let log = world.imap.lock().log.clone();
    let fetches: Vec<_> = log
        .iter()
        .filter(|line| is_message_id_backfill(line))
        .collect();
    assert!(
        fetches.len() >= 2,
        "the refused batch was not retried per UID: {log:?}"
    );
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );
    assert!(
        !page.more,
        "a refused id is not a reason to sync again at once"
    );
}

#[tokio::test]
async fn a_dropped_connection_on_the_backfill_fetch_still_fails_the_sync() {
    let (world, source, cursor) = filled_inbox(1).await;
    world.imap.lock().fail_next(
        "UID FETCH 1 (UID BODY.PEEK[HEADER.FIELDS (MESSAGE-ID)])",
        "* BYE dropped",
    );
    let error = source.sync(Some(&cursor), 10).await.unwrap_err();
    assert!(
        !matches!(error, Error::CursorExpired(_)),
        "a dropped connection expired the cursor: {error:?}"
    );
}

#[tokio::test]
async fn a_refresh_with_a_stuck_uid_ends_when_the_clock_moves() {
    let (world, source, cursor) = filled_inbox(2).await;
    world.imap.lock().message("INBOX", 1).stuck_message_id = true;
    let clock = super::connect::FakeClock::new();
    let source = source.with_clock(clock.clone());
    source.refresh();
    let mut cursor = cursor;
    let mut pages = 0u64;
    loop {
        clock.set(super::connect::FakeClock::START + pages * 2);
        let page = source.sync(Some(&cursor), 10).await.unwrap();
        pages += 1;
        let log = world.imap.lock().log.clone();
        assert!(
            log.iter().all(|line| !is_message_id_search(line)),
            "{log:?}"
        );
        cursor = page.cursor;
        if !page.more {
            break;
        }
        assert!(pages < 5, "a stuck id kept the refresh going");
    }
    assert!(!folder_indexed(&cursor, "INBOX"), "{}", cursor.0);
    assert!(message_id_hash(&cursor, "INBOX", "1").is_none());
    assert!(message_id_hash(&cursor, "INBOX", "2").is_some());
}

#[tokio::test]
async fn new_mail_arrives_on_the_first_page_of_a_backfill() {
    let (world, source, cursor) = filled_inbox(PAST_ONE_STEP).await;
    world
        .imap
        .lock()
        .append("INBOX", &message("new@example.com", "fresh"), DAY2, &[]);
    let first = source.sync(Some(&cursor), 100).await.unwrap();
    assert!(first.more, "the index is not finished");
    let subjects: Vec<_> = new_messages(&first.changes)
        .into_iter()
        .map(subject)
        .collect();
    assert!(
        subjects.contains(&"fresh".to_owned()),
        "new mail waited for the index: {subjects:?}"
    );
    let log = world.imap.lock().log.clone();
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );
}

#[tokio::test]
async fn a_move_during_a_partial_backfill_is_deleted_and_saved_on_one_page() {
    let (world, source, cursor) = filled_inbox(PAST_ONE_STEP + 1).await;
    let moved = PAST_ONE_STEP + 1;
    {
        let mut server = world.imap.lock();
        server.copy("INBOX", moved, "Archive");
        server.expunge("INBOX", moved);
        server.log.clear();
    }
    let first = source.sync(Some(&cursor), 100).await.unwrap();
    assert!(first.more, "the index is not finished");
    let old = format!("INBOX/101:{moved}");
    assert!(
        first.changes.iter().any(|change| matches!(
            change,
            Change::Deleted { remote_id } if remote_id == &old
        )),
        "{:?}",
        first.changes
    );
    assert!(
        new_messages(&first.changes)
            .iter()
            .any(|message| message.remote_id == "Archive/102:1"),
        "the moved copy waited for the index: {:?}",
        first.changes
    );
    let log = world.imap.lock().log.clone();
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );
}

#[tokio::test]
async fn unreadable_uids_do_not_block_a_later_readable_one() {
    let (world, source, cursor) = filled_inbox(PAST_ONE_STEP).await;
    {
        let mut server = world.imap.lock();
        for uid in 1..PAST_ONE_STEP {
            server.message("INBOX", uid).stuck_message_id = true;
        }
    }
    let first = source.sync(Some(&cursor), 100).await.unwrap();
    assert!(!first.more, "a step that stored nothing must not spin");
    assert!(message_id_hash(&first.cursor, "INBOX", "201").is_none());
    assert!(message_id_hash(&first.cursor, "INBOX", "1").is_none());
    let second = source.sync(Some(&first.cursor), 100).await.unwrap();
    assert!(
        message_id_hash(&second.cursor, "INBOX", "201").is_some(),
        "the readable UID stayed behind the unreadable ones: {}",
        second.cursor.0
    );
    assert!(message_id_hash(&second.cursor, "INBOX", "1").is_none());
    let log = world.imap.lock().log.clone();
    assert!(
        log.iter().any(|line| {
            is_message_id_backfill(line) && (line.contains("FETCH 201") || line.contains(",201"))
        }),
        "the later UID was not fetched: {log:?}"
    );
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );
}

#[tokio::test]
async fn a_uid_line_without_a_header_is_not_recorded_as_having_no_id() {
    let (world, source, cursor) = filled_inbox(1).await;
    world.imap.lock().message("INBOX", 1).bare_message_id = true;
    let page = source.sync(Some(&cursor), 10).await.unwrap();
    assert!(!folder_indexed(&page.cursor, "INBOX"), "{}", page.cursor.0);
    assert!(
        message_id_hash(&page.cursor, "INBOX", "1").is_none(),
        "a missing header was stored as no Message-ID: {}",
        page.cursor.0
    );
    world.imap.lock().message("INBOX", 1).bare_message_id = false;
    let page = source.sync(Some(&page.cursor), 10).await.unwrap();
    assert!(message_id_hash(&page.cursor, "INBOX", "1").is_some());
    assert!(folder_indexed(&page.cursor, "INBOX"));
    let log = world.imap.lock().log.clone();
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );
}

#[tokio::test]
async fn a_later_copy_in_the_same_folder_still_matches_when_the_lowest_uid_is_gone() {
    let world = World::new(PLAIN).await;
    let (first, second) = {
        let mut server = world.imap.lock();
        let first = server.append("INBOX", &message("same@example.com", "twice"), DAY1, &[]);
        let second = server.copy("INBOX", first, "INBOX");
        (first, second)
    };
    let source = world.source();
    let (_, cursor) = sync_all(&source, None, 10).await;
    assert_eq!(
        message_id_hash(&cursor, "INBOX", &first.to_string()),
        message_id_hash(&cursor, "INBOX", &second.to_string())
    );
    assert!(message_id_hash(&cursor, "INBOX", &first.to_string()).is_some());
    let archive = {
        let mut server = world.imap.lock();
        let archive = server.copy("INBOX", second, "Archive");
        server.expunge("INBOX", first);
        server.log.clear();
        archive
    };
    let (page, state) = source
        .folder_page_with_state("Archive", None, 10, Some(&cursor))
        .await
        .unwrap();
    let archive_id = format!("Archive/102:{archive}");
    assert!(
        new_messages(&page.changes)
            .iter()
            .all(|message| message.remote_id != archive_id),
        "the remaining UID was missed: {:?}",
        page.changes
    );
    assert!(
        page.changes.iter().any(|change| matches!(
            change,
            Change::Folders { remote_id, folders }
                if remote_id.starts_with("INBOX/") && folders.iter().any(|f| f == "Archive")
        )),
        "{:?}",
        page.changes
    );
    let state = state.expect("the account cursor");
    assert_eq!(
        message_id_hash(&state, "INBOX", &second.to_string()),
        message_id_hash(&state, "Archive", &archive.to_string())
    );
    let log = world.imap.lock().log.clone();
    assert!(
        log.iter()
            .any(|line| line == "UID SEARCH UID 1:2" || line.contains("UID 1:2")),
        "both UIDs were not checked: {log:?}"
    );
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );
}

/// Sent still has mail inside the window, so INBOX is left for a later page.
async fn deferred_inbox() -> (World, hyperbox_imap::ImapSource, SyncCursor, u32) {
    let world = World::new(PLAIN).await;
    let inbox_uid = {
        let mut server = world.imap.lock();
        for n in 1..=3 {
            server.append(
                "Sent",
                &message(&format!("old{n}@example.com"), &format!("old{n}")),
                "10-Nov-2026 10:00:00 +0000",
                &[],
            );
        }
        server.append(
            "INBOX",
            &message("same@example.com", "moved"),
            "18-Nov-2026 10:00:00 +0000",
            &[],
        )
    };
    let clock = super::connect::FakeClock::new();
    let source = world.source().with_clock(clock).with_window(14);
    let first = source.sync(None, 1).await.unwrap();
    assert!(first.more, "Sent still has mail inside the window");
    assert_eq!(folder_number(&first.cursor, "INBOX", "below"), 1);
    assert!(folder_number(&first.cursor, "Sent", "below") > 1);
    let cursor = strip_folder_index(&first.cursor, "INBOX");
    world.imap.lock().log.clear();
    (world, source, cursor, inbox_uid)
}

fn strip_folder_index(cursor: &SyncCursor, path: &str) -> SyncCursor {
    let mut json: serde_json::Value = serde_json::from_str(&cursor.0).unwrap();
    for folder in json["folders"].as_array_mut().unwrap() {
        if folder["path"] == path {
            let folder = folder.as_object_mut().unwrap();
            folder.remove("message_ids");
            folder.insert("ids_indexed".into(), serde_json::Value::Bool(false));
        }
    }
    SyncCursor(json.to_string())
}

#[tokio::test]
async fn a_deferred_folder_that_refuses_examine_is_not_marked_indexed() {
    let (world, source, cursor, inbox_uid) = deferred_inbox().await;
    world
        .imap
        .lock()
        .fail_next("EXAMINE INBOX", "NO [NOPERM] refused");
    let page = source.sync(Some(&cursor), 1).await.unwrap();
    assert!(page.more, "Sent still has mail");
    assert!(
        !folder_indexed(&page.cursor, "INBOX"),
        "a refused mailbox was marked indexed: {}",
        page.cursor.0
    );
    assert!(message_id_hash(&page.cursor, "INBOX", &inbox_uid.to_string()).is_none());
    let log = world.imap.lock().log.clone();
    assert!(
        log.iter().any(|line| line == "EXAMINE Sent"),
        "the active folder was not opened: {log:?}"
    );
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );
}

#[tokio::test]
async fn a_deferred_folder_is_backfilled_without_a_flag_scan() {
    let (world, source, cursor, inbox_uid) = deferred_inbox().await;
    let page = source.sync(Some(&cursor), 1).await.unwrap();
    assert!(page.more, "Sent still has mail");
    assert!(message_id_hash(&page.cursor, "INBOX", &inbox_uid.to_string()).is_some());
    let log = world.imap.lock().log.clone();
    assert!(
        log.iter().any(|line| is_message_id_backfill(line)),
        "the deferred folder was not backfilled: {log:?}"
    );
    assert!(
        log.windows(2)
            .all(|pair| !(pair[0] == "EXAMINE INBOX" && pair[1].contains("(UID FLAGS)"))),
        "INBOX was scanned, so it was not deferred: {log:?}"
    );
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );
}

#[tokio::test]
async fn a_uid_confirmed_gone_is_settled_and_not_fetched_again() {
    let (world, source, cursor, inbox_uid) = deferred_inbox().await;
    world.imap.lock().expunge("INBOX", inbox_uid);
    world.imap.lock().log.clear();
    let page = source.sync(Some(&cursor), 1).await.unwrap();
    assert!(
        folder_indexed(&page.cursor, "INBOX"),
        "a gone UID stayed pending: {}",
        page.cursor.0
    );
    world.imap.lock().log.clear();
    let _again = source.sync(Some(&page.cursor), 1).await.unwrap();
    let log = world.imap.lock().log.clone();
    assert!(
        log.iter().all(|line| !is_message_id_backfill(line)),
        "the gone UID was fetched again: {log:?}"
    );
}

#[tokio::test]
async fn a_uidvalidity_change_during_the_backfill_expires_the_cursor() {
    let (world, source, cursor, _) = deferred_inbox().await;
    world.imap.lock().mailbox("INBOX").uidvalidity = 999;
    let error = source.sync(Some(&cursor), 1).await.unwrap_err();
    assert!(
        matches!(error, Error::CursorExpired(_)),
        "the backfill kept a changed mailbox: {error:?}"
    );
    let log = world.imap.lock().log.clone();
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );
}

/// Search stashed `Deleted Archive/102:1`. The INBOX survivor is expunged before that
/// delete is emitted. Promotion must keep one local message, `Archive/102:1`.
async fn survivor_expunged_while_the_duplicate_delete_is_pending() -> (
    World,
    hyperbox_imap::ImapSource,
    SyncCursor,
    BTreeMap<String, Vec<String>>,
) {
    let (world, source, cursor) = inbox_waiting_on_the_last_uid().await;
    let mut local = BTreeMap::new();
    for uid in 1..=PAST_ONE_STEP {
        local.insert(format!("INBOX/101:{uid}"), vec!["INBOX".to_owned()]);
    }
    let first = source.sync(Some(&cursor), 100).await.unwrap();
    assert!(first.more, "the last UID still needs a page");
    apply_local(&mut local, &first.changes);
    assert_copy_saved_now(&first.changes);
    let stored: HashSet<String> = local.keys().cloned().collect();
    world.imap.lock().copy("INBOX", PAST_ONE_STEP, "Sent");
    world.imap.lock().log.clear();
    let found = source
        .search(&parse("m201").unwrap(), 10, Some(&first.cursor), &stored)
        .await
        .unwrap();
    let saved = found
        .identity_state
        .expect("search stashes the temporary duplicate");
    assert!(
        saved.0.contains("pending_deletes") && saved.0.contains("Archive/102:1"),
        "search did not stash Archive/102:1: {}",
        saved.0
    );
    for message in found.messages {
        apply_local(&mut local, &[Change::Summary(message)]);
    }
    world.imap.lock().expunge("INBOX", PAST_ONE_STEP);
    world.imap.lock().log.clear();
    (world, source, saved, local)
}

fn assert_promoted_archive_page(changes: &[Change]) {
    assert!(
        deletes(changes, "INBOX/101:201"),
        "the expunged survivor was kept: {changes:?}"
    );
    assert!(
        !deletes(changes, "Archive/102:1"),
        "the promoted copy was deleted: {changes:?}"
    );
    assert!(!reannounces_a_deleted_id(changes), "{changes:?}");
    assert!(
        changes.iter().any(|change| matches!(
            change,
            Change::Summary(summary)
                if summary.remote_id == "Archive/102:1"
                    && summary.folders.as_slice() == ["Archive", "Sent"]
        )),
        "{changes:?}"
    );
}

fn assert_promoted_archive_kept(local: &BTreeMap<String, Vec<String>>) {
    assert_eq!(
        local.get("Archive/102:1").map(|folders| folders.join(",")),
        Some("Archive,Sent".to_owned()),
        "{local:?}"
    );
    assert!(!local.contains_key("INBOX/101:201"), "{local:?}");
    assert!(!local.contains_key("Sent/103:1"), "{local:?}");
    assert_eq!(local.len(), PAST_ONE_STEP as usize, "{local:?}");
}

#[tokio::test]
async fn expunging_the_survivor_during_sync_keeps_the_promoted_copy() {
    let (world, source, cursor, mut local) =
        survivor_expunged_while_the_duplicate_delete_is_pending().await;
    let page = source.sync(Some(&cursor), 100).await.unwrap();
    assert_promoted_archive_page(&page.changes);
    apply_local(&mut local, &page.changes);
    let (calls, _) = sync_all(&source, Some(page.cursor), 100).await;
    let changes = calls.concat();
    assert!(!deletes(&changes, "Archive/102:1"), "{changes:?}");
    assert!(!reannounces_a_deleted_id(&changes), "{changes:?}");
    apply_local(&mut local, &changes);
    assert_promoted_archive_kept(&local);
    assert_eq!(world.imap.lock().uids("Archive"), [1]);
    assert_eq!(world.imap.lock().uids("Sent"), [1]);
    assert!(!world.imap.lock().uids("INBOX").contains(&PAST_ONE_STEP));
    let log = world.imap.lock().log.clone();
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );
}

#[tokio::test]
async fn expunging_the_survivor_on_folder_open_keeps_the_promoted_copy() {
    let (world, source, cursor, mut local) =
        survivor_expunged_while_the_duplicate_delete_is_pending().await;
    let (page, account) = source
        .folder_page_with_state("INBOX", None, 50, Some(&cursor))
        .await
        .unwrap();
    assert_promoted_archive_page(&page.changes);
    apply_local(&mut local, &page.changes);
    let account = account.expect("the open keeps the account cursor");
    let (calls, _) = sync_all(&source, Some(account), 100).await;
    let changes = calls.concat();
    assert!(!deletes(&changes, "Archive/102:1"), "{changes:?}");
    assert!(!reannounces_a_deleted_id(&changes), "{changes:?}");
    apply_local(&mut local, &changes);
    assert_promoted_archive_kept(&local);
    assert_eq!(world.imap.lock().uids("Archive"), [1]);
    assert_eq!(world.imap.lock().uids("Sent"), [1]);
    assert!(!world.imap.lock().uids("INBOX").contains(&PAST_ONE_STEP));
    let log = world.imap.lock().log.clone();
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );
}

/// One full backfill step of INBOX UIDs, plus one Archive message copied to Sent
/// after the index is stripped.
const UNREADABLE_INBOX: u32 = 200;

async fn inbox_full_of_unreadable_and_a_later_copy() -> (
    World,
    hyperbox_imap::ImapSource,
    SyncCursor,
    BTreeMap<String, Vec<String>>,
) {
    let world = World::new(PLAIN).await;
    {
        let mut server = world.imap.lock();
        for n in 1..=UNREADABLE_INBOX {
            server.append(
                "INBOX",
                &message(&format!("{n}@example.com"), &format!("m{n}")),
                DAY1,
                &[],
            );
        }
        server.append(
            "Archive",
            &message("shared@example.com", "shared"),
            DAY2,
            &[],
        );
    }
    let source = world.source();
    let (_, cursor) = sync_all(&source, None, 100).await;
    let cursor = without_message_id_index(&cursor);
    world.imap.lock().copy("Archive", 1, "Sent");
    let mut local = BTreeMap::new();
    for uid in 1..=UNREADABLE_INBOX {
        local.insert(format!("INBOX/101:{uid}"), vec!["INBOX".to_owned()]);
    }
    local.insert("Archive/102:1".into(), vec!["Archive".into()]);
    world.imap.lock().log.clear();
    (world, source, cursor, local)
}

fn backfill_storm(line: &str) -> bool {
    is_message_id_backfill(line) && line.contains("1:200")
}

fn message_id_fetch_selected(log: &[String], folder: &str) -> bool {
    let mut selected = "";
    for line in log {
        if let Some(path) = line.strip_prefix("EXAMINE ") {
            selected = path;
        }
        if selected == folder && is_message_id_backfill(line) {
            return true;
        }
    }
    false
}

fn assert_inbox_rows_kept(local: &BTreeMap<String, Vec<String>>) {
    for uid in 1..=UNREADABLE_INBOX {
        assert!(
            local.contains_key(&format!("INBOX/101:{uid}")),
            "INBOX/{uid} was dropped: {local:?}"
        );
    }
}

#[tokio::test]
async fn two_hundred_stuck_uids_do_not_starve_the_next_folder() {
    let (world, source, mut cursor, mut local) = inbox_full_of_unreadable_and_a_later_copy().await;
    {
        let mut server = world.imap.lock();
        for uid in 1..=UNREADABLE_INBOX {
            server.message("INBOX", uid).stuck_message_id = true;
        }
    }
    let mut pages = 0;
    let mut allow_storm = true;
    loop {
        let start = world.imap.lock().log.len();
        let page = source.sync(Some(&cursor), 100).await.unwrap();
        let log = world.imap.lock().log[start..].to_vec();
        assert!(
            log.iter().all(|line| !is_message_id_search(line)),
            "{log:?}"
        );
        if !allow_storm {
            assert!(
                log.iter().all(|line| !backfill_storm(line)),
                "a later poll refetched the stuck range: {log:?}"
            );
        }
        allow_storm = false;
        apply_local(&mut local, &page.changes);
        assert_inbox_rows_kept(&local);
        cursor = page.cursor;
        pages += 1;
        if folder_indexed(&cursor, "Archive") && !page.more {
            break;
        }
        assert!(pages < 6, "the stuck folder kept the sync going");
    }
    assert!(
        message_id_hash(&cursor, "Archive", "1").is_some(),
        "{}",
        cursor.0
    );
    assert!(!folder_indexed(&cursor, "INBOX"), "{}", cursor.0);
    assert_eq!(
        local.get("Archive/102:1").map(|folders| folders.join(",")),
        Some("Archive,Sent".to_owned()),
        "{local:?}"
    );
    assert!(!local.contains_key("Sent/103:1"), "{local:?}");

    world.imap.lock().log.clear();
    let quiet = source.sync(Some(&cursor), 100).await.unwrap();
    assert!(!quiet.more, "a settled failure asked for another page");
    let log = world.imap.lock().log.clone();
    assert!(
        log.iter().all(|line| !backfill_storm(line)),
        "the quiet poll refetched the stuck range: {log:?}"
    );
    apply_local(&mut local, &quiet.changes);
    assert_inbox_rows_kept(&local);
    assert!(local.contains_key("Archive/102:1"), "{local:?}");

    {
        let mut server = world.imap.lock();
        for uid in 1..=UNREADABLE_INBOX {
            server.message("INBOX", uid).stuck_message_id = false;
        }
    }
    world.imap.lock().log.clear();
    let (calls, cursor) = sync_all(&source, Some(quiet.cursor), 100).await;
    apply_local(&mut local, &calls.concat());
    assert!(folder_indexed(&cursor, "INBOX"), "{}", cursor.0);
    assert!(folder_indexed(&cursor, "Archive"), "{}", cursor.0);
    assert!(
        message_id_hash(&cursor, "INBOX", "1").is_some(),
        "{}",
        cursor.0
    );
    assert!(
        message_id_hash(&cursor, "INBOX", "200").is_some(),
        "{}",
        cursor.0
    );
    assert_eq!(
        local.get("Archive/102:1").map(|folders| folders.join(",")),
        Some("Archive,Sent".to_owned()),
        "{local:?}"
    );
    assert!(!local.contains_key("Sent/103:1"), "{local:?}");
    assert_inbox_rows_kept(&local);
    let log = world.imap.lock().log.clone();
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );
}

#[tokio::test]
async fn two_hundred_no_uids_do_not_starve_the_next_folder() {
    let (world, source, mut cursor, mut local) = inbox_full_of_unreadable_and_a_later_copy().await;
    world.imap.lock().message_id_fetch_no = true;
    let mut pages = 0;
    let mut allow_storm = true;
    let mut archive_fetched = false;
    loop {
        let start = world.imap.lock().log.len();
        let page = source.sync(Some(&cursor), 100).await.unwrap();
        let log = world.imap.lock().log[start..].to_vec();
        assert!(
            log.iter().all(|line| !is_message_id_search(line)),
            "{log:?}"
        );
        if message_id_fetch_selected(&log, "Archive") {
            archive_fetched = true;
        }
        if !allow_storm {
            assert!(
                log.iter().all(|line| !backfill_storm(line)),
                "a later poll refetched the refused range: {log:?}"
            );
        }
        allow_storm = false;
        apply_local(&mut local, &page.changes);
        assert_inbox_rows_kept(&local);
        assert!(local.contains_key("Archive/102:1"), "{local:?}");
        cursor = page.cursor;
        pages += 1;
        if !page.more {
            break;
        }
        assert!(pages < 6, "a refused id kept the sync going");
    }
    assert!(archive_fetched, "Archive never got a Message-ID fetch");
    assert!(!folder_indexed(&cursor, "Archive"), "{}", cursor.0);
    assert!(!folder_indexed(&cursor, "INBOX"), "{}", cursor.0);

    world.imap.lock().message_id_fetch_no = false;
    world.imap.lock().log.clear();
    let (calls, cursor) = sync_all(&source, Some(cursor), 100).await;
    apply_local(&mut local, &calls.concat());
    assert!(folder_indexed(&cursor, "INBOX"), "{}", cursor.0);
    assert!(folder_indexed(&cursor, "Archive"), "{}", cursor.0);
    assert!(
        message_id_hash(&cursor, "INBOX", "1").is_some(),
        "{}",
        cursor.0
    );
    assert!(
        message_id_hash(&cursor, "Archive", "1").is_some(),
        "{}",
        cursor.0
    );
    assert_eq!(
        local.get("Archive/102:1").map(|folders| folders.join(",")),
        Some("Archive,Sent".to_owned()),
        "{local:?}"
    );
    assert!(!local.contains_key("Sent/103:1"), "{local:?}");
    assert_inbox_rows_kept(&local);
    let log = world.imap.lock().log.clone();
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );
}

/// Mailboxes in the refusing multi-folder case. The first four exist on every fake server.
const REFUSING_FOLDERS: &[&str] = &[
    "INBOX", "Archive", "Sent", "Trash", "F1", "F2", "F3", "F4", "F5", "F6",
];
const REFUSING_PER_FOLDER: u32 = 200;
/// Unbounded, the first sync of this case sends 2_010 Message-ID fetches.
const FIRST_REFUSAL_FETCH_CAP: usize = 12;
/// Unbounded, each later sync of this case sends 170 Message-ID fetches.
const LATER_REFUSAL_FETCH_CAP: usize = 12;

/// Ten folders of 200 messages, with the server refusing every Message-ID fetch.
/// The first sync and the two after it must stay far below one fetch per UID.
#[tokio::test]
async fn a_refusing_server_does_not_fetch_every_uid_in_every_folder() {
    let world = World::new(PLAIN).await;
    {
        let mut server = world.imap.lock();
        for (n, path) in REFUSING_FOLDERS.iter().enumerate().skip(4) {
            server.add_mailbox(path, &[], 200 + n as u32);
        }
        for (folder_at, path) in REFUSING_FOLDERS.iter().enumerate() {
            for n in 1..=REFUSING_PER_FOLDER {
                server.append(
                    path,
                    &message(
                        &format!("m{folder_at}-{n}@example.com"),
                        &format!("s{folder_at}-{n}"),
                    ),
                    DAY1,
                    &[],
                );
            }
        }
    }
    let source = world.source();
    let (_, cursor) = sync_all(&source, None, 500).await;
    for path in REFUSING_FOLDERS {
        assert!(folder_indexed(&cursor, path), "{path} {}", cursor.0);
    }
    let mut cursor = without_message_id_index(&cursor);
    world.imap.lock().message_id_fetch_no = true;
    world
        .imap
        .lock()
        .append("INBOX", &message("fresh@example.com", "fresh"), DAY2, &[]);
    world.imap.lock().log.clear();

    let mut counts = [0usize; 3];
    let mut saw_fresh = false;
    for (at, count) in counts.iter_mut().enumerate() {
        let start = world.imap.lock().log.len();
        let page = source.sync(Some(&cursor), 100).await.unwrap();
        let log = world.imap.lock().log[start..].to_vec();
        *count = log
            .iter()
            .filter(|line| is_message_id_backfill(line))
            .count();
        if new_messages(&page.changes)
            .into_iter()
            .any(|message| subject(message) == "fresh")
        {
            saw_fresh = true;
        }
        assert!(
            log.iter().all(|line| !is_message_id_search(line)),
            "sync {} searched Message-ID: {log:?}",
            at + 1
        );
        cursor = page.cursor;
    }
    eprintln!(
        "refusing Message-ID backfill fetches: first {}, second {}, third {}",
        counts[0], counts[1], counts[2]
    );
    assert!(
        saw_fresh,
        "new mail was starved by the refusing backfill; fetches {counts:?}"
    );
    assert!(
        (1..FIRST_REFUSAL_FETCH_CAP).contains(&counts[0]),
        "first sync sent {} Message-ID fetches; want 1..{FIRST_REFUSAL_FETCH_CAP}",
        counts[0]
    );
    assert!(
        counts[1] < LATER_REFUSAL_FETCH_CAP,
        "second sync sent {} Message-ID fetches; want < {LATER_REFUSAL_FETCH_CAP}",
        counts[1]
    );
    assert!(
        counts[2] < LATER_REFUSAL_FETCH_CAP,
        "third sync sent {} Message-ID fetches; want < {LATER_REFUSAL_FETCH_CAP}",
        counts[2]
    );
    assert!(
        !folder_indexed(&cursor, "INBOX"),
        "a refused mailbox was marked indexed: {}",
        cursor.0
    );
}

/// Deferred INBOX UIDs that are later expunged or learned must not stay in `id_defer`
/// while one UID in that folder is still stuck. New mail on the same sync still arrives.
#[tokio::test]
async fn expunged_and_learned_deferred_uids_leave_the_set_and_new_mail_arrives() {
    let world = World::new(PLAIN).await;
    {
        let mut server = world.imap.lock();
        for n in 1..=8 {
            server.append(
                "INBOX",
                &message(&format!("{n}@example.com"), &format!("m{n}")),
                DAY1,
                &[],
            );
        }
        server.append(
            "Archive",
            &message("shared@example.com", "shared"),
            DAY2,
            &[],
        );
    }
    let source = world.source();
    let (_, cursor) = sync_all(&source, None, 100).await;
    let mut cursor = without_message_id_index(&cursor);
    {
        let mut server = world.imap.lock();
        for uid in 1..=8 {
            server.message("INBOX", uid).stuck_message_id = true;
        }
    }
    let mut settled = false;
    for _ in 0..4 {
        let page = source.sync(Some(&cursor), 100).await.unwrap();
        cursor = page.cursor;
        if !page.more {
            settled = true;
            break;
        }
    }
    assert!(settled, "the stuck folder did not settle: {}", cursor.0);
    assert_eq!(id_defer_of(&cursor, "INBOX"), "1:8", "{}", cursor.0);

    {
        let mut server = world.imap.lock();
        // UID 2 starts answering. UIDs 3-8 are gone. UID 1 stays stuck.
        server.message("INBOX", 2).stuck_message_id = false;
        for uid in 3..=8 {
            server.expunge("INBOX", uid);
        }
        server.append(
            "INBOX",
            &message("fresh-inbox@example.com", "fresh-inbox"),
            DAY3,
            &[],
        );
        server.append(
            "Archive",
            &message("fresh-archive@example.com", "fresh-archive"),
            DAY3,
            &[],
        );
        server.log.clear();
    }
    let page = source.sync(Some(&cursor), 100).await.unwrap();
    let subjects: Vec<_> = new_messages(&page.changes)
        .into_iter()
        .map(subject)
        .collect();
    assert!(
        subjects.contains(&"fresh-inbox".to_owned()),
        "inbox new mail missing: {subjects:?} changes={:?}",
        page.changes
    );
    assert!(
        subjects.contains(&"fresh-archive".to_owned()),
        "archive new mail missing: {subjects:?}"
    );
    for uid in 3..=8 {
        assert!(
            deletes(&page.changes, &format!("INBOX/101:{uid}")),
            "expunge of {uid} was not delivered: {:?}",
            page.changes
        );
    }
    assert!(
        !deletes(&page.changes, "INBOX/101:1"),
        "the stuck survivor was deleted: {:?}",
        page.changes
    );
    assert!(
        message_id_hash(&page.cursor, "INBOX", "2").is_some(),
        "the readable UID was not learned: {}",
        page.cursor.0
    );
    assert!(
        message_id_hash(&page.cursor, "INBOX", "1").is_none(),
        "the stuck UID was stored: {}",
        page.cursor.0
    );
    let first = id_defer_of(&page.cursor, "INBOX");
    let quiet = source.sync(Some(&page.cursor), 100).await.unwrap();
    let second = id_defer_of(&quiet.cursor, "INBOX");
    assert_eq!(
        (first.as_str(), second.as_str(), quiet.more),
        ("1", "1", false),
        "expunged or learned uids stayed deferred: {}",
        quiet.cursor.0
    );
    assert!(
        !folder_indexed(&quiet.cursor, "INBOX"),
        "the stuck survivor marked the folder indexed: {}",
        quiet.cursor.0
    );
    let log = world.imap.lock().log.clone();
    assert!(
        log.iter().all(|line| !is_message_id_search(line)),
        "{log:?}"
    );
    assert!(
        log.iter()
            .all(|line| !(is_message_id_backfill(line) && line.contains("1:8"))),
        "stale deferred uids were fetched again: {log:?}"
    );
}

fn folder_number(cursor: &SyncCursor, path: &str, field: &str) -> u32 {
    let json: serde_json::Value = serde_json::from_str(&cursor.0).unwrap();
    json["folders"]
        .as_array()
        .unwrap()
        .iter()
        .find(|folder| folder["path"] == path)
        .unwrap()[field]
        .as_u64()
        .unwrap()
        .try_into()
        .unwrap()
}
