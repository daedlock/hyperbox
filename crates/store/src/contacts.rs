//! The people in the mail: whom the user wrote to and who wrote to them, for the composer's
//! recipient suggestions. An app read on the store file, not part of the `Store` contract.

use std::collections::{HashMap, HashSet};

use hyperbox_core::contract::model::{Address, MessageMeta, Timestamp};
use hyperbox_core::contract::{Error, Result};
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

    /// The people who know the user only by an alias ([`KnownBy`]), over all the mail. `real`
    /// gives the real address for one that the alias service made. One scan of the Messages;
    /// nothing is read when there are no `aliases`.
    pub fn known_by(
        &self,
        own: &[String],
        aliases: &[String],
        real: impl Fn(&Address) -> Option<String>,
    ) -> Result<HashMap<String, Vec<String>>> {
        if aliases.is_empty() {
            return Ok(HashMap::new());
        }
        let mut known = KnownBy::new(own, aliases, real);
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT sender, to_list, cc_list, bcc_list, date FROM messages WHERE draft = 0",
            )
            .db()?;
        let mut rows = stmt.query([]).db()?;
        while let Some(r) = rows.next().db()? {
            let text = |n| {
                r.get_ref(n)
                    .db()?
                    .as_str()
                    .map_err(|e| Error::Storage(e.to_string()))
            };
            let Ok(sender) = serde_json::from_str::<Address>(text(0)?) else {
                continue;
            };
            let mut people = [Vec::new(), Vec::new(), Vec::new()];
            for (n, list) in people.iter_mut().enumerate() {
                *list = serde_json::from_str(text(n + 1)?).unwrap_or_default();
            }
            let [to, cc, bcc] = &people;
            known.message(&sender, [to, cc, bcc], r.get(4).db()?);
        }
        Ok(known.only_by_alias())
    }
}

/// [`SqliteStore::known_by`] of these Messages, as [`correspondents_in`].
pub fn known_by_in<'a>(
    messages: impl IntoIterator<Item = &'a MessageMeta>,
    own: &[String],
    aliases: &[String],
    real: impl Fn(&Address) -> Option<String>,
) -> HashMap<String, Vec<String>> {
    let mut known = KnownBy::new(own, aliases, real);
    for m in messages.into_iter().filter(|m| !m.flags.draft) {
        known.message(&m.from, [&m.to, &m.cc, &m.bcc], m.date);
    }
    known.only_by_alias()
}

/// By which of the user's addresses each person knows the user: the ones the user wrote to them
/// from, and the ones they wrote to.
struct KnownBy<F> {
    own: HashSet<String>,
    aliases: HashSet<String>,
    /// The domains of the aliases. The service's own addresses for people are there too.
    domains: HashSet<String>,
    real: F,
    people: HashMap<String, Met>,
}

#[derive(Default)]
struct Met {
    /// Alias → the newest Message with it.
    aliases: HashMap<String, Timestamp>,
    /// There is mail that does not go through an alias.
    direct: bool,
}

impl<F: Fn(&Address) -> Option<String>> KnownBy<F> {
    fn new(own: &[String], aliases: &[String], real: F) -> Self {
        let lower = |list: &[String]| list.iter().map(|a| key(a)).collect::<HashSet<_>>();
        let aliases = lower(aliases);
        Self {
            own: lower(own),
            domains: aliases.iter().map(|a| domain(a).to_owned()).collect(),
            aliases,
            real,
            people: HashMap::new(),
        }
    }

    fn message(&mut self, from: &Address, people: [&Vec<Address>; 3], date: Timestamp) {
        let sender = key(&from.email);
        let sent = self.aliases.contains(&sender) || self.own.contains(&sender);
        if sent {
            let alias = self.aliases.contains(&sender).then_some(&sender);
            for person in people.into_iter().flatten() {
                self.met(person, alias, date);
            }
            return;
        }
        let to: Vec<String> = people
            .into_iter()
            .flatten()
            .map(|a| key(&a.email))
            .collect();
        let (aliases, others): (Vec<_>, Vec<_>) =
            to.iter().partition(|a| self.aliases.contains(*a));
        if aliases.is_empty() || others.iter().any(|a| self.own.contains(*a)) {
            self.met(from, None, date);
        }
        for alias in aliases {
            self.met(from, Some(alias), date);
        }
    }

    fn met(&mut self, person: &Address, alias: Option<&String>, date: Timestamp) {
        let shown = key(&person.email);
        if shown.is_empty() || self.own.contains(&shown) || self.aliases.contains(&shown) {
            return;
        }
        // Mail with one of the service's addresses went through some alias.
        let through = self.domains.contains(domain(&shown));
        if through && alias.is_none() {
            return;
        }
        let person = if through {
            (self.real)(person).map(|a| key(&a))
        } else {
            Some(shown)
        };
        let Some(person) = person else { return };
        let met = self.people.entry(person).or_default();
        match alias {
            Some(alias) => {
                let last = met.aliases.entry(alias.clone()).or_insert(date);
                *last = date.max(*last);
            }
            None => met.direct = true,
        }
    }

    /// Person → the aliases they know, the newest first; both in lower case.
    fn only_by_alias(self) -> HashMap<String, Vec<String>> {
        self.people
            .into_iter()
            .filter(|(_, met)| !met.direct)
            .map(|(person, met)| {
                let mut aliases: Vec<_> = met.aliases.into_iter().collect();
                aliases.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                (person, aliases.into_iter().map(|(a, _)| a).collect())
            })
            .collect()
    }
}

fn key(address: &str) -> String {
    address.trim().to_lowercase()
}

fn domain(address: &str) -> &str {
    address.rsplit_once('@').map_or("", |(_, d)| d)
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
    let mut once = HashSet::new();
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
