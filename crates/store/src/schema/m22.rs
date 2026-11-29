//! Migration 22 as it ships (P-22, HB-233), frozen: never edit it. Contract v16e: Fastmail is
//! an OAuth issuer, so `oauth_grants.issuer` may also be `fastmail`. SQLite cannot change a
//! CHECK in place: the table is made again with the new CHECK and every row (its rowid too),
//! in the one transaction of the version step. Nothing refers to `oauth_grants`, and its only
//! index is its primary key, which the new table makes. A row whose account is gone (written
//! while foreign keys were off) stops the step: the store keeps schema 21 with every row.
use hyperbox_core::contract::{Error, Result};
use rusqlite::Connection;

use crate::Db;

pub(super) fn upgrade(db: &Connection) -> Result<()> {
    db.execute_batch(
        r#"
        CREATE TABLE oauth_grants_v22 (
            account INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
            "grant" TEXT NOT NULL CHECK ("grant" IN ('mail', 'calendar_read', 'calendar_write')),
            issuer TEXT NOT NULL CHECK (issuer IN ('google', 'microsoft', 'fastmail')),
            scopes TEXT,
            PRIMARY KEY (account, "grant")
        );
        INSERT INTO oauth_grants_v22(rowid, account, "grant", issuer, scopes)
            SELECT rowid, account, "grant", issuer, scopes FROM oauth_grants ORDER BY rowid;
        DROP TABLE oauth_grants;
        ALTER TABLE oauth_grants_v22 RENAME TO oauth_grants;
        "#,
    )
    .db()?;
    let orphans: i64 = db
        .query_row(
            "SELECT count(*) FROM pragma_foreign_key_check('oauth_grants')",
            [],
            |r| r.get(0),
        )
        .db()?;
    if orphans > 0 {
        return Err(Error::Storage(format!(
            "{orphans} OAuth grants have no account; the store is not upgraded"
        )));
    }
    Ok(())
}
