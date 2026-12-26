//! View options (Hyperbox UI ViewOptions README): what the list shows
//! ("Show only" filters, part of the store query) and how it groups the rows (group keys and
//! the row order, made here from the loaded rows). The order is always newest first, in the list
//! and inside each group.
//!
//! The rows of Threads with your sends on their way (`with_sending`): from its launch, a send's
//! Thread shows as the store will list it once the send's copy is in, so the row moves at once
//! and stays as it is when the sync brings the copy.

use std::collections::HashMap;

use hyperbox_core::contract::model::{
    AccountId, Address, MessageId, MessageMeta, ThreadId, ThreadRow, Timestamp,
};
use hyperbox_core::contract::query::{Clause, Query, State, Term};
use hyperbox_core::contract::source::DraftMirror;
use serde::Deserialize;

use super::Row;

/// "Show only": a row must match each filter that is on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Filters {
    pub unread: bool,
    pub starred: bool,
    pub files: bool,
    pub people: bool,
}

impl Filters {
    /// From QML's names: "unread", "starred", "files", "people", separated by commas.
    pub fn parse(text: &str) -> Self {
        let mut filters = Self::default();
        for name in text.split(',').map(str::trim) {
            match name {
                "unread" => filters.unread = true,
                "starred" => filters.starred = true,
                "files" => filters.files = true,
                "people" => filters.people = true,
                _ => {}
            }
        }
        filters
    }

    pub fn any(self) -> bool {
        self.unread || self.starred || self.files || self.people
    }

    pub fn apply(self, mut query: Query) -> Query {
        if self.unread {
            query = query.and(Term::Is(State::Unread));
        }
        if self.starred {
            query = query.and(Term::Is(State::Starred));
        }
        if self.files {
            query = query.and(Term::HasAttachment);
        }
        if self.people {
            query.clauses.push(Clause {
                negated: true,
                term: Term::Is(State::Automated),
            });
        }
        query
    }
}

/// Group by. `Date` uses the starts of today, yesterday, this week and last week (Unix seconds,
/// the local calendar, from QML).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Grouping {
    #[default]
    None,
    Date([i64; 4]),
    Sender,
    Account,
}

impl Grouping {
    pub fn parse(mode: &str, bounds: [i64; 4]) -> Self {
        match mode {
            "date" => Self::Date(bounds),
            "sender" => Self::Sender,
            "account" => Self::Account,
            _ => Self::None,
        }
    }

    fn key(self, row: &Row) -> String {
        match self {
            Self::None => String::new(),
            Self::Date([today, yesterday, week, last_week]) => {
                let date = row.thread.date;
                if date >= today {
                    "today"
                } else if date >= yesterday {
                    "yesterday"
                } else if date >= week {
                    "week"
                } else if date >= last_week {
                    "lastweek"
                } else {
                    "earlier"
                }
                .into()
            }
            Self::Sender => {
                let who = if row.sender_email.is_empty() {
                    &row.from
                } else {
                    &row.sender_email
                };
                format!("s:{}", who.to_lowercase())
            }
            Self::Account => format!("a:{}", row.thread.account.0),
        }
    }
}

/// Sets each row's group key and puts the rows of a group together. Date groups follow the
/// date order; sender groups are in the order of each sender's newest thread (its first row);
/// account groups in `accounts` order (the sidebar's). Inside a group the order stays.
/// Server search matches stay after the other rows, in the order they came: they are the
/// "On the server" group, where new matches join only at the end (search.md, step 6).
pub(super) fn arrange(rows: Vec<Row>, grouping: Grouping, accounts: &[AccountId]) -> Vec<Row> {
    let (rows, mut server): (Vec<Row>, Vec<Row>) = rows.into_iter().partition(|r| !r.server);
    for row in &mut server {
        row.group.clear();
    }
    let mut all = group(rows, grouping, accounts);
    all.extend(server);
    all
}

fn group(rows: Vec<Row>, grouping: Grouping, accounts: &[AccountId]) -> Vec<Row> {
    let mut groups: Vec<(String, Vec<Row>)> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for mut row in rows {
        row.group = grouping.key(&row);
        let i = *at.entry(row.group.clone()).or_insert_with(|| {
            groups.push((row.group.clone(), Vec::new()));
            groups.len() - 1
        });
        groups[i].1.push(row);
    }
    if grouping == Grouping::Account {
        let place = |key: &str| {
            accounts
                .iter()
                .position(|a| format!("a:{}", a.0) == key)
                .unwrap_or(usize::MAX)
        };
        groups.sort_by_key(|(key, _)| place(key));
    }
    if !matches!(grouping, Grouping::Sender | Grouping::Account) {
        // Date order already keeps each group together: no move, also with mixed input.
        let mut all: Vec<Row> = groups.into_iter().flat_map(|(_, rows)| rows).collect();
        all.sort_by(|a, b| newest_first(&a.thread, &b.thread));
        return all;
    }
    groups.into_iter().flat_map(|(_, rows)| rows).collect()
}

/// The store's order: newest first, then the higher id.
pub(super) fn newest_first(a: &ThreadRow, b: &ThreadRow) -> std::cmp::Ordering {
    b.date.cmp(&a.date).then(b.id.cmp(&a.id))
}

/// The groups in list order for the section headers: `key`, `name` (a sender's or an
/// account's name; QML names the date groups) and `count` (the loaded rows).
pub(super) fn groups_json(rows: &[Row], names: &HashMap<AccountId, String>) -> String {
    let mut out: Vec<serde_json::Value> = Vec::new();
    for row in rows {
        if row.group.is_empty() {
            continue;
        }
        if let Some(last) = out.last_mut()
            && last["key"] == row.group.as_str()
        {
            last["count"] = (last["count"].as_u64().unwrap_or(0) + 1).into();
            continue;
        }
        let name = if row.group.starts_with("a:") {
            names.get(&row.thread.account).cloned().unwrap_or_default()
        } else {
            row.from.clone()
        };
        out.push(serde_json::json!({ "key": row.group, "name": name, "count": 1 }));
    }
    serde_json::Value::Array(out).to_string()
}

/// Puts `kept` (rows that stopped matching a filter by your own action, V6) among `rows` by date,
/// without moving the store's rows.
pub(super) fn merge_kept(rows: &mut Vec<ThreadRow>, kept: Vec<ThreadRow>) {
    for row in kept {
        if rows.iter().any(|r| r.id == row.id) {
            continue;
        }
        let at = rows
            .iter()
            .position(|r| newest_first(&row, r).is_lt())
            .unwrap_or(rows.len());
        rows.insert(at, row);
    }
}

/// Puts the Threads of fired reminders (`pinned`, with the time each fired) among `rows` by
/// date: a Thread is as new as its reminder, so it comes to the top. A Thread the page has
/// already moves. Returns the ones the page did not have.
pub(super) fn merge_pinned(
    rows: &mut Vec<ThreadRow>,
    pinned: Vec<ThreadRow>,
    fired: &HashMap<ThreadId, i64>,
) -> Vec<ThreadId> {
    let mut extra = Vec::new();
    for mut row in pinned {
        row.date = row.date.max(fired.get(&row.id).copied().unwrap_or(0));
        match rows.iter().position(|r| r.id == row.id) {
            Some(i) => {
                rows.remove(i);
            }
            None => extra.push(row.id),
        }
        let at = rows
            .iter()
            .position(|r| newest_first(&row, r).is_lt())
            .unwrap_or(rows.len());
        rows.insert(at, row);
    }
    extra
}

/// A send on its way, from its launch until the store lists its Thread as it shows it
/// (`setSending`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Sending {
    pub thread: ThreadId,
    pub account: AccountId,
    /// Unix seconds: its launch until it left, then the Date it left with. A new try does not
    /// change it.
    pub date: Timestamp,
    /// The preview of the bytes that leave; empty while the app does not know it.
    pub snippet: String,
    /// It has a file that is not inline.
    pub files: bool,
    /// Its Message-ID, without angle brackets; empty while the app does not know it.
    pub message_id: String,
    /// The local draft it was written in: the store can hold that draft's server copy.
    pub draft_key: String,
}

/// A Message of a Thread with sends on their way, as its list row needs it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Listed {
    pub id: MessageId,
    pub message_id: Option<String>,
    /// The local draft that it is the server copy of.
    pub mirror_of: Option<String>,
    pub from: Address,
    pub date: Timestamp,
    pub snippet: String,
    pub automated: bool,
    pub has_attachments: bool,
}

impl Listed {
    pub fn of(meta: &MessageMeta) -> Self {
        Self {
            id: meta.id,
            message_id: meta.message_id.clone(),
            mirror_of: (meta.message_id.as_deref())
                .and_then(DraftMirror::key_in)
                .map(str::to_owned),
            from: meta.from.clone(),
            date: meta.date,
            snippet: meta.snippet.clone(),
            automated: meta.automated,
            has_attachments: meta.attachments.iter().any(|a| !a.inline),
        }
    }

    fn is(&self, send: &Sending) -> bool {
        !send.message_id.is_empty() && self.message_id.as_deref() == Some(send.message_id.as_str())
    }

    fn mirrors(&self, send: &Sending) -> bool {
        !send.draft_key.is_empty() && self.mirror_of.as_deref() == Some(send.draft_key.as_str())
    }
}

/// What the list read of a Thread with sends on their way.
#[derive(Clone, PartialEq)]
pub(super) struct SendingThread {
    /// Its row as the store lists it; `None` when the view does not hold the Thread.
    pub row: Option<Row>,
    /// Its Messages in the store, oldest first.
    pub messages: Vec<Listed>,
}

/// The list row of `row`'s Thread, whose Messages are `messages`, as the store will list it
/// once the copies of `sends` are in: without the server copies of the sends' drafts, and with
/// each send the store does not have yet as a Message from `own`, the Account's address. Its
/// date, preview, count, senders, "automated" and "has files" follow the store's rules (the
/// newest Message, every Message, the senders newest first without repeats); the subject, unread
/// and starred stay the store's. A send keeps its own date, preview and files also once its
/// copy is in: the copy can come with another preview, and with no files before its body.
pub(super) fn virtual_row(
    row: &ThreadRow,
    messages: &[Listed],
    sends: &[&Sending],
    own: &str,
) -> ThreadRow {
    struct Item<'a> {
        order: (Timestamp, bool, i64),
        from: Address,
        snippet: &'a str,
        automated: bool,
        files: bool,
    }
    let mut items: Vec<Item> = Vec::new();
    for m in messages {
        if sends.iter().any(|s| m.mirrors(s)) {
            continue;
        }
        let item = match sends.iter().find(|s| m.is(s)) {
            Some(s) => Item {
                order: (s.date, false, m.id.0),
                from: m.from.clone(),
                snippet: if s.snippet.is_empty() {
                    &m.snippet
                } else {
                    &s.snippet
                },
                automated: m.automated,
                files: s.files || m.has_attachments,
            },
            None => Item {
                order: (m.date, false, m.id.0),
                from: m.from.clone(),
                snippet: &m.snippet,
                automated: m.automated,
                files: m.has_attachments,
            },
        };
        items.push(item);
    }
    // A send the store does not have yet is newer than a stored Message of the same second:
    // its copy gets a higher id.
    for (i, s) in sends.iter().enumerate() {
        if messages.iter().any(|m| m.is(s)) {
            continue;
        }
        items.push(Item {
            order: (s.date, true, i as i64),
            from: Address {
                name: None,
                email: own.to_string(),
            },
            snippet: if s.snippet.is_empty() {
                &row.snippet
            } else {
                &s.snippet
            },
            automated: false,
            files: s.files,
        });
    }
    items.sort_by_key(|item| item.order);
    let Some(newest) = items.last() else {
        return row.clone();
    };
    let mut senders: Vec<Address> = Vec::new();
    for item in items.iter().rev() {
        if !senders
            .iter()
            .any(|s| s.email.eq_ignore_ascii_case(&item.from.email))
        {
            senders.push(item.from.clone());
        }
    }
    ThreadRow {
        date: newest.order.0,
        snippet: newest.snippet.to_string(),
        count: u32::try_from(items.len()).unwrap_or(u32::MAX),
        senders,
        automated: items.iter().all(|i| i.automated),
        smime: None,
        has_attachments: items.iter().any(|i| i.files),
        ..row.clone()
    }
}

/// `rows` with the row of each Thread in `threads` as its sends show it (`virtual_row`), at its
/// date place; a Thread of the view that `rows` does not hold comes in, and the row of a Thread
/// whose sends are over is the store's again. `shown` leaves out a Thread an action took out of
/// the list; `own` gives an Account's address, and `remake` the row of a changed Thread.
///
/// Returns the rows, the Threads that came in, and each send whose Thread the store already
/// lists as it shows it, with its copy in and its draft's server copy gone.
pub(super) fn with_sending(
    mut rows: Vec<Row>,
    sends: &[Sending],
    threads: &HashMap<ThreadId, SendingThread>,
    shown: impl Fn(ThreadId) -> bool,
    own: impl Fn(AccountId) -> String,
    remake: impl Fn(ThreadRow, &Row) -> Row,
) -> (Vec<Row>, Vec<ThreadId>, Vec<(ThreadId, String)>) {
    let mut ids: Vec<ThreadId> = threads.keys().copied().filter(|id| shown(*id)).collect();
    ids.sort();
    let (mut came, mut converged, mut moved) = (Vec::new(), Vec::new(), false);
    for id in ids {
        let thread = &threads[&id];
        let Some(store) = &thread.row else {
            continue;
        };
        // A send from another Account threads in its own Account, never here.
        let mine: Vec<&Sending> = (sends.iter())
            .filter(|s| s.thread == id && s.account == store.thread.account)
            .collect();
        let row = if mine.is_empty() {
            store.clone()
        } else {
            let own = own(store.thread.account);
            let mut listed = virtual_row(&store.thread, &thread.messages, &mine, &own);
            // A fired reminder keeps the Thread as new as the reminder.
            if store.no_reply {
                listed.date = listed.date.max(store.thread.date);
            }
            if listed == store.thread {
                for s in &mine {
                    let copied = thread.messages.iter().any(|m| m.is(s));
                    let mirrored = thread.messages.iter().any(|m| m.mirrors(s));
                    if copied && !mirrored {
                        converged.push((id, s.message_id.clone()));
                    }
                }
            }
            remake(listed, store)
        };
        match rows.iter().position(|r| r.thread.id == id) {
            Some(at) if rows[at] != row => {
                rows[at] = row;
                moved = true;
            }
            Some(_) => {}
            None if !mine.is_empty() => {
                rows.push(row);
                came.push(id);
                moved = true;
            }
            None => {}
        }
    }
    if moved {
        rows.sort_by(|a, b| newest_first(&a.thread, &b.thread));
    }
    (rows, came, converged)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyperbox_core::contract::model::ThreadId;

    fn row(id: i64, account: i64, date: i64, sender: &str) -> Row {
        Row {
            server: false,
            thread: ThreadRow {
                id: ThreadId(id),
                account: AccountId(account),
                subject: String::new(),
                senders: Vec::new(),
                snippet: String::new(),
                date,
                count: 1,
                unread: false,
                starred: false,
                automated: false,
                smime: None,
                has_attachments: false,
            },
            from: sender.into(),
            sender_email: format!("{}@example.com", sender.to_lowercase()),
            tone: 1,
            group: String::new(),
            no_reply: false,
        }
    }

    fn ids(rows: &[Row]) -> Vec<i64> {
        rows.iter().map(|r| r.thread.id.0).collect()
    }

    #[test]
    fn date_groups_follow_the_day_starts_and_skip_empty_groups() {
        // Today starts at 1000, yesterday at 900, this week at 700, last week at 0.
        let grouping = Grouping::Date([1000, 900, 700, 0]);
        let rows = vec![
            row(1, 1, 1500, "Lina"),
            row(2, 1, 950, "Omar"),
            row(3, 1, 650, "Sara"),
            row(4, 1, -5, "Dalia"),
        ];
        let out = arrange(rows, grouping, &[]);
        let keys: Vec<_> = out.iter().map(|r| r.group.as_str()).collect();
        assert_eq!(keys, ["today", "yesterday", "lastweek", "earlier"]);
        let json: serde_json::Value =
            serde_json::from_str(&groups_json(&out, &HashMap::new())).unwrap();
        assert_eq!(json.as_array().unwrap().len(), 4);
        assert!(!json.to_string().contains("\"week\""));
    }

    #[test]
    fn sender_groups_are_in_order_of_each_senders_newest_thread() {
        let rows = vec![
            row(1, 1, 50, "Lina"),
            row(2, 1, 40, "Omar"),
            row(3, 1, 30, "Lina"),
            row(4, 1, 20, "Omar"),
            row(5, 1, 10, "Sara"),
        ];
        let out = arrange(rows, Grouping::Sender, &[]);
        assert_eq!(ids(&out), [1, 3, 2, 4, 5]);
        let json: serde_json::Value =
            serde_json::from_str(&groups_json(&out, &HashMap::new())).unwrap();
        assert_eq!(json[0]["name"], "Lina");
        assert_eq!(json[0]["count"], 2);
        assert_eq!(json[2]["count"], 1);
        // Arranging the grouped order again changes nothing (a later page appends).
        assert_eq!(ids(&arrange(out, Grouping::Sender, &[])), [1, 3, 2, 4, 5]);
    }

    #[test]
    fn account_groups_follow_the_sidebar_order_and_none_returns_to_date_order() {
        let rows = vec![
            row(1, 2, 50, "Lina"),
            row(2, 1, 40, "Omar"),
            row(3, 2, 30, "Sara"),
        ];
        let out = arrange(rows, Grouping::Account, &[AccountId(1), AccountId(2)]);
        assert_eq!(ids(&out), [2, 1, 3]);
        let back = arrange(out, Grouping::None, &[]);
        assert_eq!(ids(&back), [1, 2, 3]);
        assert!(back.iter().all(|r| r.group.is_empty()));
    }

    #[test]
    fn server_matches_stay_after_local_matches_in_the_order_they_came() {
        let server = |id, date| Row {
            server: true,
            ..row(id, 1, date, "Omar")
        };
        // A remote-only match newer than the local ones, then an older one.
        let rows = vec![
            row(1, 1, 30, "Lina"),
            row(2, 1, 10, "Lina"),
            server(3, 50),
            server(4, 5),
        ];
        for grouping in [
            Grouping::None,
            Grouping::Date([40, 20, 0, -10]),
            Grouping::Sender,
        ] {
            let out = arrange(rows.clone(), grouping, &[]);
            assert_eq!(ids(&out), [1, 2, 3, 4], "{grouping:?}");
            assert!(out[2..].iter().all(|r| r.group.is_empty()), "{grouping:?}");
        }
    }

    #[test]
    fn a_kept_row_goes_back_in_its_date_place() {
        let mut rows: Vec<ThreadRow> = [row(1, 1, 50, "a"), row(3, 1, 10, "c")]
            .into_iter()
            .map(|r| r.thread)
            .collect();
        merge_kept(
            &mut rows,
            vec![row(2, 1, 30, "b").thread, row(1, 1, 50, "a").thread],
        );
        assert_eq!(rows.iter().map(|r| r.id.0).collect::<Vec<_>>(), [1, 2, 3]);
    }

    #[test]
    fn a_fired_reminder_brings_its_thread_to_the_top() {
        let mut rows: Vec<ThreadRow> = [row(1, 1, 50, "a"), row(2, 1, 30, "b")]
            .into_iter()
            .map(|r| r.thread)
            .collect();
        // Thread 2 is in the page and moves up; thread 9 (only in Sent) comes in. The
        // reminders fired at 60 and 70.
        let fired = HashMap::from([(ThreadId(2), 60), (ThreadId(9), 70)]);
        let extra = merge_pinned(
            &mut rows,
            vec![row(2, 1, 30, "b").thread, row(9, 1, 5, "z").thread],
            &fired,
        );
        assert_eq!(extra, [ThreadId(9)]);
        let order: Vec<_> = rows.iter().map(|r| (r.id.0, r.date)).collect();
        assert_eq!(order, [(9, 70), (2, 60), (1, 50)]);
    }

    /// One Account's store with a Thread, for the rows of sends on their way.
    struct Mail {
        store: hyperbox_store::SqliteStore,
        account: AccountId,
        inbox: hyperbox_core::contract::model::FolderId,
    }

    const OWN: &str = "omar@example.org";
    const KEY: &str = "22222222-1234-4123-8123-222222222222";

    impl Mail {
        fn new() -> Self {
            use hyperbox_core::contract::model::FolderRole;
            use hyperbox_core::contract::source::RemoteFolder;
            use hyperbox_core::contract::store::Store;
            let mut store = hyperbox_store::SqliteStore::in_memory().unwrap();
            let mut account = crate::service::gmail_api_account(OWN, "Work", 1);
            account.id = store.add_account(&account).unwrap();
            let inbox = store
                .set_folders(
                    account.id,
                    &[RemoteFolder {
                        remote_id: "INBOX".into(),
                        name: "Inbox".into(),
                        role: Some(FolderRole::Inbox),
                    }],
                )
                .unwrap()[0]
                .id;
            Self {
                store,
                account: account.id,
                inbox,
            }
        }

        /// A Message of the Thread: from `from`, at 10:`minute`, with `text`.
        fn add(&mut self, remote: &str, from: &str, minute: u32, message_id: &str, text: &str) {
            self.add_with(remote, &mail(from, minute, message_id, text), false);
        }

        fn add_with(&mut self, remote: &str, raw: &str, draft: bool) {
            use hyperbox_core::contract::store::Store;
            let (mut meta, body) =
                hyperbox_mime::parse(raw.as_bytes(), self.account, remote, None).unwrap();
            meta.folders = vec![self.inbox];
            meta.provider_thread = Some("t-1".into());
            meta.flags.draft = draft;
            self.store.upsert_message(&meta, &body).unwrap();
        }

        /// The server copy of the local draft `KEY`, from you.
        fn mirror(&mut self, minute: u32, text: &str) {
            let id = DraftMirror::message_id_of(KEY);
            self.add_with("mirror", &mail(OWN, minute, &id, text), true);
        }

        fn delete(&mut self, remote: &str) {
            use hyperbox_core::contract::store::Store;
            self.store.delete_message(self.account, remote).unwrap();
        }

        /// The Thread's row as the store lists it, and its Messages.
        fn thread(&self) -> (ThreadRow, Vec<Listed>) {
            use hyperbox_core::contract::store::{Page, Store};
            let rows = (self.store)
                .threads(
                    &Query::default(),
                    Page {
                        before: None,
                        limit: 10,
                    },
                )
                .unwrap();
            let messages = self.store.thread(rows[0].id).unwrap();
            let listed = messages.iter().map(|(meta, _)| Listed::of(meta)).collect();
            (rows[0].clone(), listed)
        }
    }

    fn mail(from: &str, minute: u32, message_id: &str, text: &str) -> String {
        format!(
            "From: {from}\r\nTo: Lina Haddad <lina@example.com>\r\nSubject: Q4 offsite\r\n\
             Date: Mon, 09 Nov 2026 10:{minute:02}:00 +0000\r\nMessage-ID: <{message_id}>\r\n\
             Content-Type: text/plain; charset=utf-8\r\n\r\n{text}\r\n"
        )
    }

    /// The Unix time of 10:`minute` on the Thread's day.
    fn at(minute: u32) -> Timestamp {
        let raw = mail(OWN, minute, "probe@example.org", "probe");
        hyperbox_mime::parse(raw.as_bytes(), AccountId(1), "probe", None)
            .unwrap()
            .0
            .date
    }

    fn send(thread: ThreadId, minute: u32, message_id: &str, text: &str) -> Sending {
        Sending {
            thread,
            account: AccountId(1),
            date: at(minute),
            snippet: text.into(),
            files: false,
            message_id: message_id.into(),
            draft_key: KEY.into(),
        }
    }

    /// What the list shows of a row: everything but the names of your own addresses, which
    /// the row never shows.
    fn shown(row: &ThreadRow) -> (Timestamp, String, u32, Vec<String>, bool, bool, String) {
        let senders = row.senders.iter().map(|a| a.email.to_lowercase()).collect();
        (
            row.date,
            row.snippet.clone(),
            row.count,
            senders,
            row.automated,
            row.has_attachments,
            row.subject.clone(),
        )
    }

    /// From its launch, a reply's Thread shows as the store lists it once the copy is in, and
    /// the draft's server copy is gone: nothing changes when the sync brings the copy, and the
    /// row then equals the store's.
    #[test]
    fn a_send_shows_its_thread_as_the_store_will_list_it() {
        let mut mail = Mail::new();
        mail.add(
            "m1",
            "Lina Haddad <lina@example.com>",
            1,
            "lina-1@example.com",
            "Thursday?",
        );
        mail.add(
            "m2",
            "Sara Nabil <sara@example.com>",
            5,
            "sara-1@example.com",
            "Friday.",
        );
        mail.mirror(8, "Thursday is best for me.");
        let (store_row, messages) = mail.thread();
        assert_eq!(
            store_row.count, 3,
            "the store counts the draft's server copy"
        );
        let thread = store_row.id;
        let sent = send(thread, 9, "c1@example.org", "Thursday is best for me.");

        let listed = virtual_row(&store_row, &messages, &[&sent], OWN);
        assert_eq!(listed.count, 3, "the draft's copy left out, the send in");
        assert_eq!(listed.date, at(9));
        assert_eq!(listed.snippet, "Thursday is best for me.");
        let senders: Vec<&str> = listed.senders.iter().map(|a| a.email.as_str()).collect();
        assert_eq!(senders, [OWN, "sara@example.com", "lina@example.com"]);
        assert!(!listed.automated && !listed.has_attachments);
        assert_eq!(listed.subject, store_row.subject);

        // The sync: the copy comes, then the draft's server copy goes.
        mail.add(
            "copy",
            "Omar Nasser <omar@example.org>",
            9,
            "c1@example.org",
            "Thursday is best for me.",
        );
        let (with_copy, messages) = mail.thread();
        let still = virtual_row(&with_copy, &messages, &[&sent], OWN);
        assert_eq!(shown(&still), shown(&listed), "the copy changes nothing");
        assert_ne!(still, with_copy, "the store still counts the draft's copy");
        mail.delete("mirror");
        let (synced, messages) = mail.thread();
        assert_eq!(
            shown(&synced),
            shown(&listed),
            "the store lists what showed"
        );
        assert_eq!(virtual_row(&synced, &messages, &[&sent], OWN), synced);
    }

    /// Two replies count two (the prototype's "twice"), and each copy that comes changes
    /// nothing. A send that the store has with another preview or no files yet keeps its own:
    /// a copy with Gmail's preview and no attachment list before its body.
    #[test]
    fn two_sends_count_two_and_keep_what_left() {
        let mut mail = Mail::new();
        mail.add(
            "m1",
            "Lina Haddad <lina@example.com>",
            1,
            "lina-1@example.com",
            "Thursday?",
        );
        let (base, messages) = mail.thread();
        let first = Sending {
            files: true,
            ..send(base.id, 3, "c1@example.org", "With the agenda.")
        };
        let second = Sending {
            draft_key: String::new(),
            ..send(base.id, 4, "c2@example.org", "Also: can we start at 10?")
        };
        let listed = virtual_row(&base, &messages, &[&first, &second], OWN);
        assert_eq!(listed.count, base.count + 2);
        assert_eq!(listed.date, at(4));
        assert_eq!(listed.snippet, "Also: can we start at 10?");
        assert!(listed.has_attachments, "the first one has files");

        mail.add(
            "copy-1",
            "Omar <omar@example.org>",
            3,
            "c1@example.org",
            "Gmail's own preview",
        );
        let (row, messages) = mail.thread();
        let one = virtual_row(&row, &messages, &[&first, &second], OWN);
        assert_eq!(shown(&one), shown(&listed));
        mail.add(
            "copy-2",
            "Omar <omar@example.org>",
            4,
            "c2@example.org",
            "Also: can we start at 10?",
        );
        let (row, messages) = mail.thread();
        let both = virtual_row(&row, &messages, &[&first, &second], OWN);
        assert_eq!(shown(&both), shown(&listed));
        assert!(
            !row.has_attachments,
            "the store lists no files before the body"
        );
        assert_ne!(both, row, "so the row waits for the store");
    }

    /// A Message newer than the send keeps the row's date and preview: the row does not move.
    /// The send is still counted. A send with no preview yet shows the row's own.
    #[test]
    fn a_newer_message_keeps_the_row_where_it_is() {
        let mut mail = Mail::new();
        mail.add(
            "m1",
            "Lina Haddad <lina@example.com>",
            1,
            "lina-1@example.com",
            "Thursday?",
        );
        mail.add(
            "m2",
            "Sara Nabil <sara@example.com>",
            30,
            "sara-1@example.com",
            "Later news.",
        );
        let (row, messages) = mail.thread();
        let sent = send(row.id, 10, "c1@example.org", "My answer.");
        let listed = virtual_row(&row, &messages, &[&sent], OWN);
        assert_eq!(
            (listed.date, listed.snippet.as_str()),
            (row.date, "Later news.")
        );
        assert_eq!(listed.count, row.count + 1);

        let unknown = Sending {
            snippet: String::new(),
            ..send(row.id, 40, "c1@example.org", "")
        };
        let listed = virtual_row(&row, &messages, &[&unknown], OWN);
        assert_eq!(
            (listed.date, listed.snippet.as_str()),
            (at(40), "Later news.")
        );
    }

    fn row_with(id: i64, date: i64, from: &str) -> Row {
        row(id, 1, date, from)
    }

    /// A Thread with a send, as `with_sending` reads it: its store row and no Messages, so the
    /// send alone makes the row (as new as the send, with its preview).
    fn reading(store: Row) -> SendingThread {
        SendingThread {
            row: Some(store),
            messages: Vec::new(),
        }
    }

    fn sent_at(thread: i64, date: i64) -> Sending {
        Sending {
            thread: ThreadId(thread),
            account: AccountId(1),
            date,
            snippet: "My answer.".into(),
            files: false,
            message_id: format!("c{thread}@example.org"),
            draft_key: String::new(),
        }
    }

    fn apply(
        rows: Vec<Row>,
        sends: &[Sending],
        threads: &HashMap<ThreadId, SendingThread>,
    ) -> (Vec<Row>, Vec<ThreadId>, Vec<(ThreadId, String)>) {
        with_sending(
            rows,
            sends,
            threads,
            |_| true,
            |_| OWN.to_string(),
            |thread, store| Row {
                thread,
                ..store.clone()
            },
        )
    }

    /// The row moves to its date place, under a fired reminder that is newer; a Thread outside
    /// the loaded rows comes in. Applying again changes nothing, and with no send the store's
    /// rows are back.
    #[test]
    fn a_sending_row_moves_to_its_date_place_and_back() {
        let pinned = Row {
            no_reply: true,
            ..row_with(9, 500, "Rania")
        };
        let rows = vec![
            pinned,
            row_with(1, 300, "Lina"),
            row_with(2, 200, "Sara"),
            row_with(3, 100, "Omar"),
        ];
        let threads = HashMap::from([
            (ThreadId(3), reading(row_with(3, 100, "Omar"))),
            (ThreadId(7), reading(row_with(7, 50, "Dalia"))),
        ]);
        let sends = [sent_at(3, 400), sent_at(7, 450)];
        let (moved, came, converged) = apply(rows.clone(), &sends, &threads);
        assert_eq!(ids(&moved), [9, 7, 3, 1, 2]);
        assert_eq!(came, [ThreadId(7)], "the far Thread came in");
        assert!(converged.is_empty());
        assert_eq!((moved[2].thread.date, moved[2].thread.count), (400, 1));
        assert_eq!(moved[2].thread.snippet, "My answer.");

        let (again, came, _) = apply(moved.clone(), &sends, &threads);
        assert!(again == moved, "the same rows again");
        assert!(came.is_empty(), "the far Thread is in");

        let (back, came, _) = apply(rows.clone(), &[], &threads);
        assert!(back == rows, "no sends: the store's rows");
        assert!(came.is_empty());
        // The list gives the rows without the ones a send brought in.
        let page: Vec<Row> = moved
            .into_iter()
            .filter(|r| r.thread.id != ThreadId(7))
            .collect();
        let (back, _, _) = apply(page, &[], &threads);
        assert!(back == rows, "the store's row of 3 is back in its place");
    }

    /// A Thread the store lists as its sends show it, with every copy in, has converged; one an
    /// action took out of the list stays out; a Thread the view does not hold does not come in.
    #[test]
    fn a_thread_converges_once_the_store_lists_it_as_shown() {
        let store_row = Row {
            thread: ThreadRow {
                snippet: "My answer.".into(),
                senders: vec![Address {
                    name: None,
                    email: OWN.into(),
                }],
                ..row_with(3, 400, "Omar").thread
            },
            ..row_with(3, 400, "Omar")
        };
        let copy = Listed {
            id: MessageId(30),
            message_id: Some("c3@example.org".into()),
            mirror_of: None,
            from: Address {
                name: None,
                email: OWN.into(),
            },
            date: 400,
            snippet: "My answer.".into(),
            automated: false,
            has_attachments: false,
        };
        let threads = HashMap::from([(
            ThreadId(3),
            SendingThread {
                row: Some(store_row.clone()),
                messages: vec![copy],
            },
        )]);
        let (rows, _, converged) = apply(vec![store_row.clone()], &[sent_at(3, 400)], &threads);
        assert!(rows == [store_row.clone()]);
        assert_eq!(converged, [(ThreadId(3), "c3@example.org".to_string())]);

        let gone = HashMap::from([(
            ThreadId(4),
            SendingThread {
                row: None,
                messages: Vec::new(),
            },
        )]);
        let (rows, came, _) = apply(vec![store_row.clone()], &[sent_at(4, 900)], &gone);
        assert_eq!((ids(&rows), came), (vec![3], vec![]), "not in the view");

        let other = Sending {
            account: AccountId(2),
            ..sent_at(3, 900)
        };
        let (rows, _, converged) = apply(vec![store_row.clone()], &[other], &threads);
        assert!(
            rows == [store_row.clone()] && converged.is_empty(),
            "another Account's send"
        );

        let far = HashMap::from([(ThreadId(7), reading(row_with(7, 50, "Dalia")))]);
        let (rows, came, _) = with_sending(
            vec![store_row],
            &[sent_at(7, 900)],
            &far,
            |id| id != ThreadId(7),
            |_| OWN.to_string(),
            |thread, store| Row {
                thread,
                ..store.clone()
            },
        );
        assert_eq!(
            (ids(&rows), came),
            (vec![3], vec![]),
            "taken out by an action"
        );
    }

    /// Grouped by sender, the moved row joins its sender's group at its date place.
    #[test]
    fn a_sending_row_keeps_its_group() {
        let rows = arrange(
            vec![
                row_with(1, 50, "Lina"),
                row_with(2, 40, "Omar"),
                row_with(3, 30, "Lina"),
                row_with(4, 20, "Omar"),
            ],
            Grouping::Sender,
            &[],
        );
        assert_eq!(ids(&rows), [1, 3, 2, 4]);
        let threads = HashMap::from([(ThreadId(4), reading(row_with(4, 20, "Omar")))]);
        let (moved, _, _) = apply(rows, &[sent_at(4, 60)], &threads);
        let grouped = arrange(moved, Grouping::Sender, &[]);
        assert_eq!(ids(&grouped), [4, 2, 1, 3]);
    }

    #[test]
    fn filters_parse_and_add_their_terms() {
        let f = Filters::parse("unread,files,people");
        assert!(f.unread && f.files && !f.starred && f.people && f.any());
        let query = f.apply(Query::default());
        assert_eq!(query.clauses.len(), 3);
        assert_eq!(
            query.clauses[2],
            Clause {
                negated: true,
                term: Term::Is(State::Automated),
            }
        );
        assert!(!Filters::parse("").any());
    }

    #[test]
    fn people_filter_keeps_personal_mail_and_hides_machine_mail() {
        use hyperbox_core::contract::model::FolderRole;
        use hyperbox_core::contract::source::RemoteFolder;
        use hyperbox_core::contract::store::{Page, Store};
        use hyperbox_store::SqliteStore;

        let mut store = SqliteStore::in_memory().unwrap();
        let mut account = crate::service::gmail_api_account("me@example.com", "Work", 1);
        account.id = store.add_account(&account).unwrap();
        let inbox = store
            .set_folders(
                account.id,
                &[RemoteFolder {
                    remote_id: "INBOX".into(),
                    name: "Inbox".into(),
                    role: Some(FolderRole::Inbox),
                }],
            )
            .unwrap()[0]
            .id;

        let mut next_date = 1_760_000_000_i64;
        let mut deliver = |id: &str, thread: Option<&str>, raw: &str| {
            next_date += 60;
            let (mut meta, body) =
                hyperbox_mime::parse(raw.as_bytes(), account.id, id, Some(next_date)).unwrap();
            meta.folders = vec![inbox];
            meta.provider_thread = Some(thread.unwrap_or(id).into());
            store.upsert_message(&meta, &body).unwrap();
        };

        // Personal mail that must stay visible.
        deliver(
            "direct",
            None,
            "From: Lina Haddad <lina@example.com>\r\n\
             To: me@example.com\r\n\
             Subject: Direct personal note\r\n\r\n\
             See you at lunch.",
        );
        deliver(
            "dmarc-groups",
            None,
            "From: \"'Lina Haddad' via Team\" <team@example.com>\r\n\
             To: team@example.com\r\n\
             List-Id: <team.example.com>\r\n\
             List-Post: <mailto:team@example.com>\r\n\
             Precedence: list\r\n\
             Subject: DMARC Google Groups post\r\n\r\n\
             Here are my notes.",
        );
        deliver(
            "dmarc-mailman",
            None,
            "From: Team <team@example.com>\r\n\
             Reply-To: Omar Farouk <omar@example.com>\r\n\
             X-Original-From: Omar Farouk <omar@example.com>\r\n\
             List-Id: <team.example.com>\r\n\
             List-Post: <mailto:team@example.com>\r\n\
             Precedence: list\r\n\
             Subject: DMARC Mailman post\r\n\r\n\
             Count me in.",
        );
        deliver(
            "proton",
            None,
            "From: Sara Nabil <sara@example.com>\r\n\
             To: me@example.com\r\n\
             X-Pm-Message-Id: <abc123@protonmail.example>\r\n\
             X-Pm-Origin: internal\r\n\
             Subject: Proton personal mail\r\n\r\n\
             Sent from Proton.",
        );
        // Mixed thread: automated notice followed by a person's reply stays visible.
        deliver(
            "mixed-machine",
            Some("mixed"),
            "From: Shop <no-reply@shop.example.com>\r\n\
             To: me@example.com\r\n\
             Subject: Mixed thread\r\n\r\n\
             Order created.",
        );
        deliver(
            "mixed-person",
            Some("mixed"),
            "From: Karim Mansour <karim@example.com>\r\n\
             To: me@example.com\r\n\
             Subject: Mixed thread\r\n\r\n\
             I handled this order.",
        );

        // Machine mail that must be hidden.
        deliver(
            "newsletter",
            None,
            "From: Weekly News <editor@news.example.com>\r\n\
             To: me@example.com\r\n\
             List-Id: Weekly <news.example.com>\r\n\
             List-Unsubscribe: <mailto:leave@news.example.com>\r\n\
             Subject: Weekly newsletter\r\n\r\n\
             Top stories.",
        );
        deliver(
            "notification",
            None,
            "From: Example <notifications@example.com>\r\n\
             To: me@example.com\r\n\
             Subject: Issue assigned\r\n\r\n\
             A ticket changed.",
        );
        deliver(
            "receipt",
            None,
            "From: Shop <no-reply@shop.example.com>\r\n\
             To: me@example.com\r\n\
             Feedback-ID: 123:receipt:shop\r\n\
             Subject: Receipt for order 42\r\n\r\n\
             Paid.",
        );
        deliver(
            "auto-reply",
            None,
            "From: Sam Lee <sam@example.com>\r\n\
             To: me@example.com\r\n\
             Auto-Submitted: auto-replied\r\n\
             Subject: Out of office\r\n\r\n\
             Back Monday.",
        );
        deliver(
            "bounce",
            None,
            "From: Mail System <postmaster@example.com>\r\n\
             To: me@example.com\r\n\
             Content-Type: multipart/report; report-type=delivery-status; boundary=\"b\"\r\n\
             Subject: Delivery failed\r\n\r\n\
             --b\r\n\
             Could not deliver.\r\n\
             --b--",
        );
        deliver(
            "list-itself",
            None,
            "From: Team <team@example.com>\r\n\
             Reply-To: <team@example.com>\r\n\
             List-Id: <team.example.com>\r\n\
             List-Post: <mailto:team@example.com>\r\n\
             Subject: List reminder\r\n\r\n\
             Monthly list rules.",
        );

        let all = store
            .threads(
                &Query::unified_inbox(),
                Page {
                    before: None,
                    limit: 50,
                },
            )
            .unwrap();
        assert_eq!(all.len(), 11);

        let query = Filters::parse("people").apply(Query::unified_inbox());
        let rows = store
            .threads(
                &query,
                Page {
                    before: None,
                    limit: 50,
                },
            )
            .unwrap();
        let mut subjects: Vec<&str> = rows.iter().map(|r| r.subject.as_str()).collect();
        subjects.sort_unstable();
        assert_eq!(
            subjects,
            [
                "DMARC Google Groups post",
                "DMARC Mailman post",
                "Direct personal note",
                "Mixed thread",
                "Proton personal mail",
            ]
        );
        assert!(rows.iter().all(|r| !r.automated));
    }
}
