//! Migration 19 as it ships (P-08a), frozen: never edit it. Contract v14a (docs/adr/0016 D3):
//! whether the SMTP server keeps its own Sent copy moves from the `sent_copy` setting into the
//! typed submit service, as `saves_sent` with the opposite value. The sync engine read the
//! setting as "the server keeps the copy" only when it was the JSON `false`; every other value,
//! a missing key and unreadable settings meant "append a copy". This step keeps that meaning.
use hyperbox_core::contract::{Error, Result};
use rusqlite::Connection;

use crate::Db;

pub(super) fn upgrade(db: &Connection) -> Result<()> {
    // Step 18 checked every typed record, and later writers save whole ones. A submit service
    // that is not a whole object would get no value here, so the upgrade stops and the store
    // keeps schema 18 with `sent_copy` in the settings.
    let incomplete: i64 = db
        .query_row(
            "SELECT count(*) FROM accounts
             WHERE CASE WHEN json_valid(submit) THEN json_type(submit) IS NOT 'object'
                OR json_type(submit, '$.backend') IS NULL ELSE 1 END",
            [],
            |r| r.get(0),
        )
        .db()?;
    if incomplete > 0 {
        return Err(Error::Storage(format!(
            "{incomplete} accounts have no submit service; the store is not upgraded"
        )));
    }
    // CASE, not AND: SQLite may evaluate both sides of an AND, and a JSON function on text
    // that is not JSON is an error.
    db.execute_batch(
        r#"
        UPDATE accounts
            SET submit = json_set(submit, '$.backend.smtp.saves_sent', json(
                CASE WHEN NOT json_valid(settings) THEN 'false'
                     WHEN json_type(settings, '$.sent_copy') = 'false' THEN 'true'
                     ELSE 'false' END))
            WHERE json_type(submit, '$.backend.smtp') = 'object';
        UPDATE accounts
            SET settings = json_remove(settings, '$.sent_copy')
            WHERE CASE WHEN json_valid(settings) THEN json_type(settings) = 'object' END;
        "#,
    )
    .db()
}
