//! Schema 21 (P-18a): a CalDAV change that a build before the contract v16b fix queued with no copy of
//! the event before it is refused, and its object is read again from the server. Every other
//! queued change stays as it was.
use super::*;
use rusqlite::Connection;
use std::path::Path;

/// A store of schema 20 at `path` with a CalDAV calendar (objects with text) and a Google one.
/// Queued: an edit and a later delete of "dav" in the old form (the row took the uid as its
/// `instance`, the state `created` and the kind `single`; no copy before), an edit of "fine" in
/// the fixed form, a create on CalDAV, and an edit on Google whose row has its `instance`.
fn schema_20(path: &Path) {
    let mut conn = Connection::open(path).unwrap();
    crate::schema::migrate_to(&mut conn, 15).unwrap();
    conn.execute(
        "INSERT INTO accounts(id, provider, address, name, tone, settings)
            VALUES(1, 'gmail', 'me@example.com', 'Personal', 1, '{}')",
        [],
    )
    .unwrap();
    crate::schema::migrate_to(&mut conn, 20).unwrap();
    conn.execute_batch(
        r#"
        INSERT INTO calendars(id, account, remote_id, name, shade, writable, is_primary) VALUES
            (7, 1, '/dav/personal/', 'Personal', 1, 1, 0),
            (8, 1, 'primary', 'Google', 1, 1, 1);
        INSERT INTO calendar_cursors(calendar, cursor) VALUES (7, 'caldav1:{}'), (8, 'g');
        INSERT INTO calendar_objects(calendar, uid, revision, handle, raw) VALUES
            (7, 'dav', '"d1"', '/dav/personal/dav.ics', 'BEGIN:VCALENDAR'),
            (7, 'fine', '"f1"', '/dav/personal/fine.ics', 'BEGIN:VCALENDAR'),
            (7, 'new1', NULL, 'new1', NULL),
            (8, 'g1', '"g1"', 'g1', NULL);
        INSERT INTO calendar_items(calendar, uid, recurrence_id, kind, instance, event,
            starts_ms, ends_ms, state) VALUES
            (7, 'dav', '', 'single', 'dav', '{"title":"Mine"}', 100, 200, 'created'),
            (7, 'dav', '20261124T090000Z', 'exception', NULL, '{}', 100, 200, 'synced'),
            (7, 'fine', '', 'single', NULL, '{"title":"Fine"}', 100, 200, 'modified'),
            (7, 'new1', '', 'single', 'new1', '{}', 100, 200, 'created'),
            (8, 'g1', '', 'single', 'g1', '{}', 100, 200, 'modified');
        INSERT INTO calendar_occurrences(calendar, uid, recurrence_id, starts_ms, ends_ms)
            VALUES (7, 'dav', '20261201T090000Z', 100, 200);
        INSERT INTO calendar_actions(id, request, calendar, uid, recurrence_id, etag, action)
            VALUES
            (1, 'e1', 7, 'dav', '', '"d1"', '{"change":{"edit":{}}}'),
            (2, 'd2', 7, 'dav', '', '"d1"', '{"change":"delete"}'),
            (3, 'e3', 7, 'fine', '', '"f1"', '{"change":{"edit":{}}}'),
            (4, 'c4', 7, 'new1', '', '', '{"change":{"create":{}}}'),
            (5, 'e5', 8, 'g1', '', '"g1"', '{"change":{"edit":{}}}');
        INSERT INTO calendar_action_rows(action, calendar, uid, before) VALUES
            (1, 7, 'dav', NULL), (2, 7, 'dav', '{"title":"Mine"}'),
            (3, 7, 'fine', '{"title":"Before"}'), (4, 7, 'new1', NULL), (5, 8, 'g1', NULL);
        "#,
    )
    .unwrap();
}

fn strings(conn: &Connection, sql: &str) -> Vec<String> {
    conn.prepare(sql)
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

#[test]
fn an_old_caldav_change_without_a_copy_before_is_refused_and_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.sqlite");
    schema_20(&path);
    let store = SqliteStore::open(&path).unwrap();
    let conn = &store.conn;
    assert_eq!(
        crate::schema::version(conn).unwrap(),
        crate::schema::VERSION
    );
    assert_eq!(
        strings(conn, "SELECT request FROM calendar_actions ORDER BY id"),
        ["e3", "c4", "e5"]
    );
    assert_eq!(
        strings(conn, "SELECT uid FROM calendar_action_rows ORDER BY action"),
        ["fine", "new1", "g1"]
    );
    assert_eq!(
        strings(
            conn,
            "SELECT uid FROM calendar_objects ORDER BY calendar, uid"
        ),
        ["fine", "new1", "g1"]
    );
    assert_eq!(
        strings(
            conn,
            "SELECT uid FROM calendar_items ORDER BY calendar, uid"
        ),
        ["fine", "new1", "g1"]
    );
    assert!(strings(conn, "SELECT uid FROM calendar_occurrences").is_empty());
    // The CalDAV calendar reads every object again; the Google one keeps its cursor.
    assert_eq!(strings(conn, "SELECT cursor FROM calendar_cursors"), ["g"]);
}
