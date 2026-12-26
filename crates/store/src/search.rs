//! Runs a [`Query`] as SQL: each clause is a test on one Message `m`, and a Thread matches when
//! one of its Messages passes every test.

use hyperbox_core::contract::Result;
use hyperbox_core::contract::model::{AccountId, ThreadId, ThreadRow};
use hyperbox_core::contract::query::{Clause, FolderRef, Query, State, Term};
use hyperbox_core::contract::store::{Count, Page};
use rusqlite::Connection;
use rusqlite::types::Value;

use crate::codec::{Json, role};
use crate::{Db, text};

const ROW: &str = "SELECT t.id, t.account, t.subject, t.senders, t.snippet, t.date, t.count,
    t.unread, t.starred, t.automated, t.has_attachments, t.smime";
/// `?1, ?2` is the end of the previous page, `?3` the page size. Clause values follow from `?4`.
const AFTER_PAGE: &str = "(t.date, t.id) < (?1, ?2)";
const NEWEST_FIRST: &str = "ORDER BY t.date DESC, t.id DESC";

/// How many Threads the scan plan tests, per page row, before it gives up.
const WINDOW_PER_ROW: i64 = 40;
/// A full-text clause with at most this many matching Messages goes to the collect plan.
const SPARSE: i64 = 2_000;
/// A full-text clause with at least this many matching Messages is looked up per Message in
/// the scan plan; below it, its matches are read once.
const DENSE: i64 = 20_000;

/// The page of Threads that match `query`, from one of two plans that give the same rows:
///
/// 1. Scan: test the newest Threads one by one. Fast when many Threads match (the Unified Inbox,
///    a common word), so it tests at most a window of Threads.
/// 2. Collect: find all matching Messages from the indexes, then sort their Threads. Fast when
///    few Messages match: a rare word, or when the scan window does not fill the page.
pub fn threads(conn: &Connection, query: &Query, page: Page) -> Result<Vec<ThreadRow>> {
    let mut plan = Plan::new(query, page);
    if plan.tests.is_empty() {
        return plan.all(conn);
    }
    let mut sparse = false;
    for test in &mut plan.tests {
        if let Some(fts) = &test.fts {
            let n = fts_matches(conn, fts)?;
            if n == 0 {
                return Ok(Vec::new());
            }
            sparse |= n <= SPARSE;
            test.scan_probes = n >= DENSE;
        }
    }
    if !sparse {
        let rows = plan.scan(conn)?;
        if rows.len() == plan.limit {
            return Ok(rows);
        }
    }
    plan.collect(conn)
}

/// How many Threads match `query`: the collect plan without its rows. The page parameters are
/// still bound (no page bound), so the clause numbers stay those of [`Plan::new`].
pub fn count(conn: &Connection, query: &Query) -> Result<Count> {
    let plan = Plan::new(
        query,
        Page {
            before: None,
            limit: u32::MAX,
        },
    );
    let matching = matching(&plan);
    let sql = format!(
        "SELECT count(*), coalesce(sum(t.unread), 0) FROM threads t
         WHERE {AFTER_PAGE} AND ?3 > 0 {matching}"
    );
    let mut stmt = conn.prepare_cached(&sql).db()?;
    let (threads, unread): (i64, i64) = stmt
        .query_row(rusqlite::params_from_iter(&plan.params), |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .db()?;
    let clamp = |n: i64| u32::try_from(n).unwrap_or(u32::MAX);
    Ok(Count {
        threads: clamp(threads),
        unread: clamp(unread),
    })
}

fn matching(plan: &Plan) -> String {
    if plan.tests.is_empty() {
        String::new()
    } else {
        let filter = join(plan.tests.iter().map(|t| t.set.as_str()));
        format!("AND t.id IN (SELECT m.thread FROM messages m WHERE {filter})")
    }
}

pub fn ids(conn: &Connection, query: &Query) -> Result<Vec<ThreadId>> {
    let plan = Plan::new(
        query,
        Page {
            before: None,
            limit: u32::MAX,
        },
    );
    let sql = format!(
        "SELECT t.id FROM threads t WHERE {AFTER_PAGE} AND ?3 > 0 {} {NEWEST_FIRST}",
        matching(&plan)
    );
    let mut stmt = conn.prepare_cached(&sql).db()?;
    stmt.query_map(rusqlite::params_from_iter(&plan.params), |r| {
        r.get(0).map(ThreadId)
    })
    .db()?
    .collect::<rusqlite::Result<_>>()
    .db()
}

pub fn matching_ids(conn: &Connection, query: &Query, ids: &[ThreadId]) -> Result<Vec<ThreadId>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut plan = Plan::new(
        query,
        Page {
            before: None,
            limit: u32::MAX,
        },
    );
    let subset = plan.params.len() + 1;
    plan.params.push(Value::Text(crate::codec::json(ids)?));
    let predicates = if plan.tests.is_empty() {
        String::new()
    } else {
        let filter = join(plan.tests.iter().map(|t| t.probe.as_str()));
        format!("AND EXISTS (SELECT 1 FROM messages m WHERE m.thread=t.id AND {filter})")
    };
    let sql = format!(
        "SELECT t.id FROM threads t WHERE t.id IN (SELECT value FROM json_each(?{subset})) {predicates} {NEWEST_FIRST}"
    );
    let mut stmt = conn.prepare_cached(&sql).db()?;
    stmt.query_map(rusqlite::params_from_iter(&plan.params), |r| {
        r.get(0).map(ThreadId)
    })
    .db()?
    .collect::<rusqlite::Result<_>>()
    .db()
}

pub fn by_id(conn: &Connection, ids: &[ThreadId]) -> Result<Vec<ThreadRow>> {
    let sql = format!(
        "{ROW} FROM threads t WHERE t.id IN (SELECT value FROM json_each(?)) {NEWEST_FIRST}"
    );
    run(conn, &sql, &[Value::Text(crate::codec::json(ids)?)])
}

pub fn for_remote(conn: &Connection, account: AccountId, ids: &[String]) -> Result<Vec<ThreadId>> {
    let sql = format!("SELECT t.id FROM threads t WHERE t.id IN
        (SELECT m.thread FROM messages m WHERE m.account=?1 AND m.remote_id IN (SELECT value FROM json_each(?2))) {NEWEST_FIRST}");
    let mut stmt = conn.prepare_cached(&sql).db()?;
    stmt.query_map((account.0, crate::codec::json(ids)?), |r| {
        r.get(0).map(ThreadId)
    })
    .db()?
    .collect::<rusqlite::Result<_>>()
    .db()
}

/// A query's tests and SQL parameters for one page.
pub(crate) struct Plan {
    pub(crate) tests: Vec<Test>,
    pub(crate) params: Vec<Value>,
    limit: usize,
    thread_filter: String,
}

impl Plan {
    pub(crate) fn new(query: &Query, page: Page) -> Self {
        let (date, id) = page.before.unwrap_or((i64::MAX, ThreadId(i64::MAX)));
        let mut params = vec![
            Value::Integer(date),
            Value::Integer(id.0),
            Value::Integer(page.limit.into()),
        ];
        // Thread summaries can rule out a Message probe, but a match still
        // needs every clause to hold for the same Message.
        let mut thread_filter = String::new();
        for clause in &query.clauses {
            if !clause.negated {
                match clause.term {
                    Term::HasAttachment => thread_filter.push_str("t.has_attachments AND "),
                    Term::Is(State::Unread) => thread_filter.push_str("t.unread AND "),
                    Term::Is(State::Starred) => thread_filter.push_str("t.starred AND "),
                    _ => {}
                }
            }
        }
        let tests = query
            .clauses
            .iter()
            .map(|c| Test::new(c, &mut params))
            .collect();
        Plan {
            tests,
            params,
            limit: page.limit as usize,
            thread_filter,
        }
    }

    fn all(&self, conn: &Connection) -> Result<Vec<ThreadRow>> {
        let sql = format!("{ROW} FROM threads t WHERE {AFTER_PAGE} {NEWEST_FIRST} LIMIT ?3");
        run(conn, &sql, &self.params)
    }

    pub(crate) fn scan(&self, conn: &Connection) -> Result<Vec<ThreadRow>> {
        run(conn, &self.scan_sql(), &self.params)
    }

    /// The scan plan's SQL: the newest Threads, each probed through its Messages.
    pub(crate) fn scan_sql(&self) -> String {
        let filter = join(self.tests.iter().map(Test::scan_form));
        format!(
            "{ROW} FROM (SELECT * FROM threads t WHERE {AFTER_PAGE} {NEWEST_FIRST}
                         LIMIT ?3 * {WINDOW_PER_ROW}) t
             WHERE {}EXISTS (SELECT 1 FROM messages m WHERE m.thread = t.id AND {filter})
             {NEWEST_FIRST} LIMIT ?3",
            self.thread_filter
        )
    }

    pub(crate) fn collect(&self, conn: &Connection) -> Result<Vec<ThreadRow>> {
        let filter = join(self.tests.iter().map(|t| t.set.as_str()));
        let sql = format!(
            "{ROW} FROM threads t
             WHERE t.id IN (SELECT m.thread FROM messages m WHERE {filter}) AND {AFTER_PAGE}
             {NEWEST_FIRST} LIMIT ?3"
        );
        run(conn, &sql, &self.params)
    }
}

fn join<'a>(tests: impl Iterator<Item = &'a str>) -> String {
    tests.collect::<Vec<_>>().join(" AND ")
}

/// How many Messages match the FTS5 query, counted up to [`DENSE`].
fn fts_matches(conn: &Connection, fts: &str) -> Result<i64> {
    conn.prepare_cached(
        "SELECT count(*) FROM (SELECT 1 FROM message_fts WHERE message_fts MATCH ? LIMIT ?)",
    )
    .db()?
    .query_row((fts, DENSE), |r| r.get(0))
    .db()
}

fn run(conn: &Connection, sql: &str, params: &[Value]) -> Result<Vec<ThreadRow>> {
    let mut stmt = conn.prepare_cached(sql).db()?;
    stmt.query_map(rusqlite::params_from_iter(params), |r| {
        Ok(ThreadRow {
            id: ThreadId(r.get(0)?),
            account: AccountId(r.get(1)?),
            subject: r.get(2)?,
            senders: r.get::<_, Json<_>>(3)?.0,
            snippet: r.get(4)?,
            date: r.get(5)?,
            count: r.get(6)?,
            unread: r.get(7)?,
            starred: r.get(8)?,
            automated: r.get(9)?,
            has_attachments: r.get(10)?,
            smime: r.get::<_, Option<Json<_>>>(11)?.map(|j| j.0),
        })
    })
    .db()?
    .collect::<rusqlite::Result<_>>()
    .db()
}

/// One clause as an SQL test on `m`, in two forms that give the same answer: `probe` looks up
/// one Message, `set` reads all passing Messages once (and lets SQLite start from an index).
pub(crate) struct Test {
    probe: String,
    set: String,
    /// The scan plan uses `probe`, not `set`.
    pub(crate) scan_probes: bool,
    /// The FTS5 query of a full-text clause that is not negated, to count its matches.
    fts: Option<String>,
}

const FTS_PROBE: &str =
    "EXISTS (SELECT 1 FROM message_fts WHERE message_fts MATCH ? AND rowid = m.id)";
const FTS_SET: &str = "m.id IN (SELECT rowid FROM message_fts WHERE message_fts MATCH ?)";
const FOLDER_PROBE: &str = "EXISTS (SELECT 1 FROM message_folders mf JOIN folders f \
    ON f.id = mf.folder WHERE mf.message = m.id AND {folder})";
const FOLDER_SET: &str = "m.id IN (SELECT mf.message FROM message_folders mf JOIN folders f \
    ON f.id = mf.folder WHERE {folder})";

/// The two SQL forms of one clause, before numbering. Rule: each form has at most one `?`, and
/// only when `value` is set; [`Test::new`] gives that `?` the value's parameter number.
struct Forms {
    probe: String,
    set: String,
    value: Option<Value>,
    full_text: bool,
}

impl Forms {
    fn same(test: &str, value: Option<Value>) -> Self {
        Forms {
            probe: test.into(),
            set: test.into(),
            value,
            full_text: false,
        }
    }

    fn folder(test: &str, value: Value) -> Self {
        Forms {
            probe: FOLDER_PROBE.replace("{folder}", test),
            set: FOLDER_SET.replace("{folder}", test),
            value: Some(value),
            full_text: false,
        }
    }

    fn text(column: Option<&str>, value: &str) -> Self {
        match text::phrase(column, value) {
            Some(q) => Forms {
                probe: FTS_PROBE.into(),
                set: FTS_SET.into(),
                value: Some(Value::Text(q)),
                full_text: true,
            },
            // No word to search for: no Message matches.
            None => Forms::same("0", None),
        }
    }
}

impl Test {
    /// The clause's value goes to the end of `params`.
    fn new(clause: &Clause, params: &mut Vec<Value>) -> Self {
        let forms = match &clause.term {
            Term::TextPrefix(v) => {
                let mut form = Forms::text(None, v);
                if let Some(Value::Text(phrase)) = &mut form.value {
                    phrase.push('*');
                }
                form
            }
            Term::Text(v) => Forms::text(None, v),
            Term::From(v) => Forms::text(Some("sender"), v),
            Term::To(v) => Forms::text(Some("recipients"), v),
            Term::Subject(v) => Forms::text(Some("subject"), v),
            Term::In(FolderRef::Role(r)) => {
                Forms::folder("f.role = ?", Value::Text(role(*r).into()))
            }
            Term::In(FolderRef::Name(name)) => {
                Forms::folder("f.name = ? COLLATE NOCASE", Value::Text(name.clone()))
            }
            Term::Is(State::Unread) => Forms::same("m.seen = 0", None),
            Term::Is(State::Starred) => Forms::same("m.starred = 1", None),
            Term::Is(State::Automated) => Forms::same("m.automated = 1", None),
            Term::HasAttachment => Forms::same("m.has_attachments = 1", None),
            Term::After(t) => Forms::same("m.date >= ?", Some(Value::Integer(*t))),
            Term::Before(t) => Forms::same("m.date < ?", Some(Value::Integer(*t))),
            // The `+` keeps the planner off the account indexes in a probe: it looks one
            // Thread's Messages up by `m.thread`, and an account index would read every
            // Message of the account for each probed Thread (seconds on a real store).
            Term::Account(a) => Forms {
                probe: "+m.account = ?".into(),
                set: "m.account = ?".into(),
                value: Some(Value::Integer(a.0)),
                full_text: false,
            },
        };
        let number = |test: String| match forms.value {
            Some(_) => test.replace('?', &format!("?{}", params.len() + 1)),
            None => test,
        };
        let negate = |test: String| match clause.negated {
            true => format!("NOT ({test})"),
            false => test,
        };
        let test = Test {
            probe: negate(number(forms.probe)),
            set: negate(number(forms.set)),
            scan_probes: !forms.full_text,
            fts: match &forms.value {
                Some(Value::Text(q)) if forms.full_text && !clause.negated => Some(q.clone()),
                _ => None,
            },
        };
        params.extend(forms.value);
        test
    }

    fn scan_form(&self) -> &str {
        if self.scan_probes {
            &self.probe
        } else {
            &self.set
        }
    }
}

#[cfg(test)]
mod tests {
    use hyperbox_core::contract::query::parse;

    use super::*;

    const PAGE: Page = Page {
        before: None,
        limit: 10,
    };

    #[test]
    fn only_full_text_clauses_are_counted_and_read_as_sets() {
        let plan = Plan::new(
            &parse(r#"word -other from:lina in:inbox is:unread "!!!""#).unwrap(),
            PAGE,
        );
        let kinds: Vec<(bool, bool)> = plan
            .tests
            .iter()
            .map(|t| (t.fts.is_some(), t.scan_probes))
            .collect();
        assert_eq!(
            kinds,
            [
                (true, false),  // word
                (false, false), // -other: negated, not counted
                (true, false),  // from:lina
                (false, true),  // in:inbox
                (false, true),  // is:unread
                (false, true),  // "!!!": no word, the constant 0
            ]
        );
    }

    #[test]
    fn each_value_gets_its_own_parameter_number() {
        let plan = Plan::new(
            &parse("a in:travel after:2026-01-01 is:starred b").unwrap(),
            PAGE,
        );
        assert_eq!(plan.params.len(), 3 + 4);
        let numbered: Vec<(&str, &str)> = plan
            .tests
            .iter()
            .map(|t| (t.probe.as_str(), t.set.as_str()))
            .collect();
        for (n, (probe, set)) in [(4, numbered[0]), (5, numbered[1]), (6, numbered[2])] {
            for sql in [probe, set] {
                assert_eq!(sql.matches('?').count(), 1, "{sql}");
                assert!(sql.contains(&format!("?{n}")), "{sql}");
            }
        }
        assert!(!numbered[3].0.contains('?'));
        assert!(numbered[4].1.contains("?7"));
    }
}
