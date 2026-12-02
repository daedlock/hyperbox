//! The people in the mail: whom the user wrote to and who wrote to them, for the composer's
//! recipient suggestions. An app read on the store file, not part of the `Store` contract.

use std::collections::HashMap;

use hyperbox_core::contract::Result;
use hyperbox_core::contract::model::{Address, MessageMeta, Timestamp};
use rusqlite::params;

use crate::{Db, SqliteStore, codec};

/// The age in seconds at which a Message weighs half: 30 days.
const HALF_WEIGHT_AGE: f64 = 30.0 * 86_400.0;

/// One address with one name it carried, and the Messages it was on. An address with two
/// names is two rows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Correspondent {
    /// As one of its Messages wrote it; compare it without case.
    pub email: String,
    /// The display name; empty when the header had none.
    pub name: String,
    /// The user's Messages to this address (To, Cc or Bcc), the newest one's date, and their
    /// weight: each Message counts 1 when it is new, 1/2 at 30 days, 1/3 at 60 days and so on.
    pub sent: u32,
    pub last_sent: Timestamp,
    pub sent_weight: f64,
    /// Messages from this address that are not automated and not in a spam folder, the newest
    /// one's date and their weight.
    pub received: u32,
    pub last_received: Timestamp,
    pub received_weight: f64,
}

impl SqliteStore {
    /// Everyone the Messages in the store connect to the user: the recipients of the Messages
    /// from one of the `own` addresses (not drafts), and the senders of the personal Messages to
    /// the user. A Message that is in the store twice (one Message-ID in two Accounts) counts
    /// once. The `own` addresses are left out. `now` gives the weights their age.
    ///
    /// Two scans of the Messages, each grouped by the raw address JSON, so SQLite parses JSON
    /// only for the sent Messages' recipient lists; about 0.1 s for 100,000 Messages.
    pub fn correspondents(&self, own: &[String], now: Timestamp) -> Result<Vec<Correspondent>> {
        let is_own = |a: &Address| {
            own.iter()
                .any(|o| o.trim().eq_ignore_ascii_case(a.email.trim()))
        };
        let mut found: HashMap<(String, String), Correspondent> = HashMap::new();

        // Every sender, with the personal Messages it sent.
        let mut own_senders = Vec::new();
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT sender, sum(personal), max(CASE WHEN personal THEN date END),
                        sum(CASE WHEN personal THEN weight END)
                 FROM (
                     SELECT m.sender, m.date,
                            m.automated = 0 AND m.id NOT IN (
                                SELECT mf.message FROM folders f
                                JOIN message_folders mf ON mf.folder = f.id
                                WHERE f.role = 'spam') AS personal,
                            1.0 / (1.0 + max(?1 - m.date, 0) / ?2) AS weight
                     FROM messages m
                     WHERE m.draft = 0
                     GROUP BY coalesce(m.message_id, m.id))
                 GROUP BY sender",
            )
            .db()?;
        let mut rows = stmt.query(params![now, HALF_WEIGHT_AGE]).db()?;
        while let Some(r) = rows.next().db()? {
            let raw: String = r.get(0).db()?;
            let Ok(sender) = serde_json::from_str::<Address>(&raw) else {
                continue;
            };
            if is_own(&sender) {
                own_senders.push(raw);
                continue;
            }
            let count: u32 = r.get(1).db()?;
            if count == 0 || sender.email.trim().is_empty() {
                continue;
            }
            let c = entry(&mut found, &sender);
            c.received += count;
            c.last_received = c
                .last_received
                .max(r.get::<_, Option<i64>>(2).db()?.unwrap_or(0));
            c.received_weight += r.get::<_, Option<f64>>(3).db()?.unwrap_or(0.0);
        }

        // The recipients of the Messages from those senders.
        let mut stmt = self
            .conn
            .prepare_cached(
                "WITH mine AS (
                     SELECT to_list, cc_list, bcc_list, date,
                            1.0 / (1.0 + max(?2 - date, 0) / ?3) AS weight
                     FROM messages
                     WHERE draft = 0 AND sender IN (SELECT value FROM json_each(?1))
                     GROUP BY coalesce(message_id, id)),
                 recipients(address, date, weight) AS (
                     SELECT r.value, date, weight FROM mine, json_each(mine.to_list) r
                     UNION ALL
                     SELECT r.value, date, weight FROM mine, json_each(mine.cc_list) r
                     UNION ALL
                     SELECT r.value, date, weight FROM mine, json_each(mine.bcc_list) r)
                 SELECT address, count(*), max(date), sum(weight)
                 FROM recipients GROUP BY address",
            )
            .db()?;
        let mut rows = stmt
            .query(params![codec::json(&own_senders)?, now, HALF_WEIGHT_AGE])
            .db()?;
        while let Some(r) = rows.next().db()? {
            let Ok(recipient) = serde_json::from_str::<Address>(&r.get::<_, String>(0).db()?)
            else {
                continue;
            };
            if is_own(&recipient) || recipient.email.trim().is_empty() {
                continue;
            }
            let c = entry(&mut found, &recipient);
            c.sent += r.get::<_, u32>(1).db()?;
            c.last_sent = c.last_sent.max(r.get(2).db()?);
            c.sent_weight += r.get::<_, f64>(3).db()?;
        }
        Ok(found.into_values().collect())
    }
}

/// [`SqliteStore::correspondents`] of these Messages, for a store that is not a file (the demo's
/// is in the engine). It reads no folders, so it does not leave out spam.
pub fn correspondents_in<'a>(
    messages: impl IntoIterator<Item = &'a MessageMeta>,
    own: &[String],
    now: Timestamp,
) -> Vec<Correspondent> {
    let is_own = |a: &Address| {
        own.iter()
            .any(|o| o.trim().eq_ignore_ascii_case(a.email.trim()))
    };
    let weight = |date: Timestamp| 1.0 / (1.0 + (now - date).max(0) as f64 / HALF_WEIGHT_AGE);
    let mut once = std::collections::HashSet::new();
    let mut found = HashMap::new();
    for m in messages {
        if m.flags.draft
            || !once.insert(
                m.message_id
                    .clone()
                    .unwrap_or_else(|| format!("{:?}", m.id)),
            )
        {
            continue;
        }
        if is_own(&m.from) {
            for r in m.to.iter().chain(&m.cc).chain(&m.bcc) {
                if is_own(r) || r.email.trim().is_empty() {
                    continue;
                }
                let c = entry(&mut found, r);
                c.sent += 1;
                c.last_sent = c.last_sent.max(m.date);
                c.sent_weight += weight(m.date);
            }
        } else if !m.automated && !m.from.email.trim().is_empty() {
            let c = entry(&mut found, &m.from);
            c.received += 1;
            c.last_received = c.last_received.max(m.date);
            c.received_weight += weight(m.date);
        }
    }
    found.into_values().collect()
}

/// The row of `a` (its address without case, its trimmed name), made on first use.
fn entry<'a>(
    found: &'a mut HashMap<(String, String), Correspondent>,
    a: &Address,
) -> &'a mut Correspondent {
    let email = a.email.trim();
    let name = a.name.as_deref().map_or("", str::trim);
    found
        .entry((email.to_lowercase(), name.to_string()))
        .or_insert_with(|| Correspondent {
            email: email.to_string(),
            name: name.to_string(),
            ..Correspondent::default()
        })
}
