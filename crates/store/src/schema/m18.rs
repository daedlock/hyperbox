//! Migration 18 as it ships (P-05c), frozen: never edit it. Contract v13 (docs/adr/0016 D2,
//! D10): the typed columns of step 16 become the only record of where and how an account
//! connects. `provider` goes, and `settings` loses the keys that step 16 copied into the typed
//! columns; what is left are preferences (`sync_days`) and `sent_copy` (until P-08a).
use hyperbox_core::contract::{Error, Result};
use rusqlite::Connection;

use crate::Db;

pub(super) fn upgrade(db: &Connection) -> Result<()> {
    // Step 16 filled every row, and each later writer saves the typed record with its row. A
    // row without a whole one would lose where it connects with `provider` and its settings, so
    // the upgrade stops and the store keeps the schema it had, with every row. Whole: each
    // service is an object with its backend and credential (the calendar may be `null`), and
    // the profile is one this step knows.
    let incomplete: i64 = db
        .query_row(
            "SELECT count(*) FROM accounts
             WHERE profile IS NULL OR identities IS NULL OR semantics IS NULL
                OR mail IS NULL OR submit IS NULL OR calendar IS NULL
                OR NOT json_valid(identities) OR NOT json_valid(mail) OR NOT json_valid(submit)
                OR NOT json_valid(calendar) OR NOT json_valid(semantics)
                OR profile NOT IN ('google', 'microsoft', 'fastmail', 'icloud', 'yahoo', 'generic')
                OR json_type(identities) IS NOT 'array'
                OR json_type(semantics) IS NOT 'object'
                OR json_type(mail) IS NOT 'object' OR json_type(mail, '$.backend') IS NULL
                OR json_type(mail, '$.credential') IS NULL
                OR json_type(submit) IS NOT 'object' OR json_type(submit, '$.backend') IS NULL
                OR json_type(submit, '$.credential') IS NULL
                OR (json_type(calendar) IS NOT 'null' AND (json_type(calendar) IS NOT 'object'
                    OR json_type(calendar, '$.backend') IS NULL
                    OR json_type(calendar, '$.credential') IS NULL))",
            [],
            |r| r.get(0),
        )
        .db()?;
    if incomplete > 0 {
        return Err(Error::Storage(format!(
            "{incomplete} accounts have no typed record; the store is not upgraded"
        )));
    }
    db.execute_batch(
        r#"
        UPDATE accounts
            SET settings = json_remove(settings, '$.imap', '$.smtp', '$.user', '$.auth',
                '$.google_calendar')
            WHERE json_valid(settings) AND json_type(settings) = 'object';
        ALTER TABLE accounts DROP COLUMN provider;
        "#,
    )
    .db()
}
