//! View options (HB-132, Hyperbox UI ViewOptions README): what the list shows
//! ("Show only" filters, part of the store query) and how it groups the rows (group keys and
//! the row order, made here from the loaded rows). The order is always newest first, in the list
//! and inside each group.

use std::collections::HashMap;

use hyperbox_core::contract::model::{AccountId, ThreadRow};
use hyperbox_core::contract::query::{Query, State, Term};

use super::Row;

/// "Show only": a row must match each filter that is on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Filters {
    pub unread: bool,
    pub starred: bool,
    pub files: bool,
}

impl Filters {
    /// From QML's names: "unread", "starred", "files", separated by commas.
    pub fn parse(text: &str) -> Self {
        let mut filters = Self::default();
        for name in text.split(',').map(str::trim) {
            match name {
                "unread" => filters.unread = true,
                "starred" => filters.starred = true,
                "files" => filters.files = true,
                _ => {}
            }
        }
        filters
    }

    pub fn any(self) -> bool {
        self.unread || self.starred || self.files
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
                has_attachments: false,
            },
            from: sender.into(),
            sender_email: format!("{}@example.com", sender.to_lowercase()),
            tone: 1,
            group: String::new(),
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
    fn filters_parse_and_add_their_terms() {
        let f = Filters::parse("unread,files");
        assert!(f.unread && f.files && !f.starred && f.any());
        assert_eq!(f.apply(Query::default()).clauses.len(), 2);
        assert!(!Filters::parse("").any());
    }
}
