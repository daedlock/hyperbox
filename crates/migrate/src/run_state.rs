//! The state of import runs: a small SQLite file (`<home>/import.sqlite`, docs/adr/0027) with
//! each run, its sources, each source's position and counts, and the problems. Every write is
//! one transaction, so a run that is killed goes on from the last batch it recorded.

use crate::mail::Position;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use std::path::Path;

/// The schema this code writes. A file of a newer version is refused, never changed.
const VERSION: i64 = 1;

#[derive(Debug)]
pub enum StateError {
    /// A newer Hyperbox made the file.
    Newer {
        found: i64,
    },
    Sqlite(rusqlite::Error),
}

impl std::fmt::Display for StateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StateError::Newer { found } => write!(
                f,
                "a newer Hyperbox wrote the import state (version {found}, this one reads {VERSION})"
            ),
            StateError::Sqlite(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for StateError {}

impl From<rusqlite::Error> for StateError {
    fn from(e: rusqlite::Error) -> Self {
        StateError::Sqlite(e)
    }
}

type Result<T> = std::result::Result<T, StateError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RunId(pub i64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SourceId(pub i64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunStatus {
    Running,
    /// Stopped by the person, or by a full disk: Continue goes on from the positions.
    Paused,
    Done,
    Cancelled,
}

impl RunStatus {
    fn as_str(self) -> &'static str {
        match self {
            RunStatus::Running => "running",
            RunStatus::Paused => "paused",
            RunStatus::Done => "done",
            RunStatus::Cancelled => "cancelled",
        }
    }

    fn parse(text: &str) -> RunStatus {
        match text {
            "running" => RunStatus::Running,
            "paused" => RunStatus::Paused,
            "done" => RunStatus::Done,
            _ => RunStatus::Cancelled,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub id: RunId,
    pub status: RunStatus,
    /// Unix milliseconds.
    pub started_ms: i64,
    pub updated_ms: i64,
}

/// A source to add to a new run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewSource {
    /// What the source is, for the caller ("mail", "account", "signatures").
    pub kind: String,
    /// The name the person sees ("Thunderbird: Local Folders").
    pub label: String,
    /// The caller's description of the source (JSON of a `LocalStore`, an account), read back
    /// to go on.
    pub spec: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceState {
    pub id: SourceId,
    pub kind: String,
    pub label: String,
    pub spec: String,
    pub position: Position,
    pub added: u64,
    /// Messages that the store had already.
    pub existing: u64,
    /// Messages that came twice in this source (one message in two folders of the other app).
    pub copies: u64,
    pub skipped: u64,
    pub problems: u64,
    pub done: bool,
}

/// What one batch did. It is recorded with its position in one transaction.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Batch {
    pub added: u64,
    pub existing: u64,
    pub copies: u64,
    pub skipped: u64,
    pub problems: Vec<NewProblem>,
    /// The position after the batch.
    pub next: Position,
    /// The source has nothing more.
    pub done: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewProblem {
    pub folder: Vec<String>,
    pub reason: String,
    /// Where the bytes were kept (`<home>/import-problems/<run>/…`), when they were.
    pub file: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProblemRow {
    pub source: SourceId,
    pub folder: Vec<String>,
    pub reason: String,
    pub file: Option<String>,
}

pub struct RunState {
    conn: Connection,
}

impl RunState {
    /// Opens the file at `path`, and makes it when it is not there.
    pub fn open(path: &Path) -> Result<RunState> {
        let conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        let found: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if found > VERSION {
            return Err(StateError::Newer { found });
        }
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", true)?;
        if found < VERSION {
            conn.execute_batch(
                "BEGIN;
                 CREATE TABLE runs (
                     id INTEGER PRIMARY KEY,
                     status TEXT NOT NULL,
                     started_ms INTEGER NOT NULL,
                     updated_ms INTEGER NOT NULL
                 );
                 CREATE TABLE sources (
                     id INTEGER PRIMARY KEY,
                     run INTEGER NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
                     ordinal INTEGER NOT NULL,
                     kind TEXT NOT NULL,
                     label TEXT NOT NULL,
                     spec TEXT NOT NULL,
                     folder INTEGER NOT NULL DEFAULT 0,
                     offset INTEGER NOT NULL DEFAULT 0,
                     guard BLOB NOT NULL DEFAULT x'',
                     added INTEGER NOT NULL DEFAULT 0,
                     existing INTEGER NOT NULL DEFAULT 0,
                     copies INTEGER NOT NULL DEFAULT 0,
                     skipped INTEGER NOT NULL DEFAULT 0,
                     problems INTEGER NOT NULL DEFAULT 0,
                     done INTEGER NOT NULL DEFAULT 0
                 );
                 CREATE TABLE problems (
                     id INTEGER PRIMARY KEY,
                     source INTEGER NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
                     folder TEXT NOT NULL,
                     reason TEXT NOT NULL,
                     file TEXT
                 );
                 CREATE INDEX sources_by_run ON sources(run, ordinal);
                 CREATE INDEX problems_by_source ON problems(source);
                 PRAGMA user_version = 1;
                 COMMIT;",
            )?;
        }
        Ok(RunState { conn })
    }

    /// Starts a run with these sources, in this order.
    pub fn start(&mut self, sources: &[NewSource]) -> Result<RunId> {
        let now = now_ms();
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO runs (status, started_ms, updated_ms) VALUES (?1, ?2, ?2)",
            params![RunStatus::Running.as_str(), now],
        )?;
        let run = tx.last_insert_rowid();
        for (ordinal, source) in sources.iter().enumerate() {
            tx.execute(
                "INSERT INTO sources (run, ordinal, kind, label, spec) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![run, ordinal as i64, source.kind, source.label, source.spec],
            )?;
        }
        tx.commit()?;
        Ok(RunId(run))
    }

    /// The newest run that is running or paused: a run to go on with after a start.
    pub fn unfinished(&self) -> Result<Option<Run>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, status, started_ms, updated_ms FROM runs
                 WHERE status IN ('running', 'paused') ORDER BY id DESC LIMIT 1",
                [],
                run_row,
            )
            .optional()?)
    }

    /// The newest run that ended (done or cancelled): what Settings shows of the last import.
    pub fn last_finished(&self) -> Result<Option<Run>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, status, started_ms, updated_ms FROM runs
                 WHERE status IN ('done', 'cancelled') ORDER BY id DESC LIMIT 1",
                [],
                run_row,
            )
            .optional()?)
    }

    pub fn run(&self, id: RunId) -> Result<Option<Run>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, status, started_ms, updated_ms FROM runs WHERE id = ?1",
                [id.0],
                run_row,
            )
            .optional()?)
    }

    pub fn sources(&self, run: RunId) -> Result<Vec<SourceState>> {
        let mut statement = self.conn.prepare(
            "SELECT id, kind, label, spec, folder, offset, guard, added, existing, copies, skipped,
             problems, done FROM sources WHERE run = ?1 ORDER BY ordinal",
        )?;
        let rows = statement.query_map([run.0], |r| {
            Ok(SourceState {
                id: SourceId(r.get(0)?),
                kind: r.get(1)?,
                label: r.get(2)?,
                spec: r.get(3)?,
                position: Position {
                    folder: u32::try_from(r.get::<_, i64>(4)?).unwrap_or(u32::MAX),
                    offset: u64::try_from(r.get::<_, i64>(5)?).unwrap_or(0),
                    guard: r.get(6)?,
                },
                added: count(r.get(7)?),
                existing: count(r.get(8)?),
                copies: count(r.get(9)?),
                skipped: count(r.get(10)?),
                problems: count(r.get(11)?),
                done: r.get(12)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Records a batch: its counts, its problems and the position after it, at once.
    pub fn record(&mut self, source: SourceId, batch: &Batch) -> Result<()> {
        let now = now_ms();
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = tx.execute(
            "UPDATE sources SET folder = ?2, offset = ?3, guard = ?4, added = added + ?5,
                 existing = existing + ?6, copies = copies + ?7, skipped = skipped + ?8,
                 problems = problems + ?9, done = ?10
             WHERE id = ?1",
            params![
                source.0,
                i64::from(batch.next.folder),
                i64::try_from(batch.next.offset).unwrap_or(i64::MAX),
                batch.next.guard,
                saturating(batch.added),
                saturating(batch.existing),
                saturating(batch.copies),
                saturating(batch.skipped),
                saturating(batch.problems.len() as u64),
                batch.done,
            ],
        )?;
        if changed != 1 {
            return Err(StateError::Sqlite(rusqlite::Error::QueryReturnedNoRows));
        }
        for problem in &batch.problems {
            let folder = serde_json::to_string(&problem.folder).unwrap_or_else(|_| "[]".into());
            tx.execute(
                "INSERT INTO problems (source, folder, reason, file) VALUES (?1, ?2, ?3, ?4)",
                params![source.0, folder, problem.reason, problem.file],
            )?;
        }
        tx.execute(
            "UPDATE runs SET updated_ms = ?2 WHERE id = (SELECT run FROM sources WHERE id = ?1)",
            params![source.0, now],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn set_status(&mut self, run: RunId, status: RunStatus) -> Result<()> {
        self.conn.execute(
            "UPDATE runs SET status = ?2, updated_ms = ?3 WHERE id = ?1",
            params![run.0, status.as_str(), now_ms()],
        )?;
        Ok(())
    }

    pub fn problems(&self, run: RunId) -> Result<Vec<ProblemRow>> {
        let mut statement = self.conn.prepare(
            "SELECT p.source, p.folder, p.reason, p.file FROM problems p
             JOIN sources s ON s.id = p.source WHERE s.run = ?1 ORDER BY p.id",
        )?;
        let rows = statement.query_map([run.0], |r| {
            let folder: String = r.get(1)?;
            Ok(ProblemRow {
                source: SourceId(r.get(0)?),
                folder: serde_json::from_str(&folder).unwrap_or_default(),
                reason: r.get(2)?,
                file: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

fn run_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Run> {
    let status: String = r.get(1)?;
    Ok(Run {
        id: RunId(r.get(0)?),
        status: RunStatus::parse(&status),
        started_ms: r.get(2)?,
        updated_ms: r.get(3)?,
    })
}

fn count(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

fn saturating(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(label: &str) -> NewSource {
        NewSource {
            kind: "mail".into(),
            label: label.into(),
            spec: "{}".into(),
        }
    }

    #[test]
    fn runs_sources_batches_and_problems() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("import.sqlite");
        let mut state = RunState::open(&path).unwrap();
        let run = state
            .start(&[source("Local Folders"), source("Archive")])
            .unwrap();
        let sources = state.sources(run).unwrap();
        assert_eq!(sources.len(), 2);
        assert_eq!(sources[0].label, "Local Folders");
        assert_eq!(sources[0].position, Position::START);

        let batch = Batch {
            added: 3,
            existing: 1,
            copies: 1,
            skipped: 1,
            problems: vec![NewProblem {
                folder: vec!["Inbox".into(), "it's \"quoted\"".into()],
                reason: "the count line is wrong".into(),
                file: Some("1/0001.eml".into()),
            }],
            next: Position {
                folder: 2,
                offset: 4096,
                guard: vec![0, 0xff, 7],
            },
            done: false,
        };
        state.record(sources[0].id, &batch).unwrap();
        state.record(sources[0].id, &batch).unwrap();
        state.set_status(run, RunStatus::Paused).unwrap();
        drop(state);

        let mut state = RunState::open(&path).unwrap();
        let again = state.sources(run).unwrap();
        assert_eq!(again[0].position, batch.next);
        assert_eq!(
            (
                again[0].added,
                again[0].existing,
                again[0].copies,
                again[0].skipped,
                again[0].problems
            ),
            (6, 2, 2, 2, 2)
        );
        assert_eq!(
            state.unfinished().unwrap().unwrap().status,
            RunStatus::Paused
        );
        assert_eq!(state.last_finished().unwrap(), None);
        state.set_status(run, RunStatus::Done).unwrap();
        let later = state.start(&[source("Later")]).unwrap();
        assert_eq!(state.last_finished().unwrap().unwrap().id, run);
        state.set_status(later, RunStatus::Cancelled).unwrap();
        assert_eq!(state.last_finished().unwrap().unwrap().id, later);
        assert_eq!(state.unfinished().unwrap(), None);
        state.set_status(run, RunStatus::Paused).unwrap();
        let problems = state.problems(run).unwrap();
        assert_eq!(problems.len(), 2);
        assert_eq!(problems[0].folder, batch.problems[0].folder);
        assert!(state.record(SourceId(999), &Batch::default()).is_err());
        assert_eq!(
            state.problems(run).unwrap().len(),
            2,
            "a failed record writes nothing"
        );
    }

    #[test]
    fn a_newer_file_is_refused_and_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("import.sqlite");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch("CREATE TABLE future (x); PRAGMA user_version = 7;")
                .unwrap();
        }
        assert!(matches!(
            RunState::open(&path),
            Err(StateError::Newer { found: 7 })
        ));
        let conn = Connection::open(&path).unwrap();
        let version: i64 = conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(version, 7);
        conn.query_row("SELECT count(*) FROM future", [], |r| r.get::<_, i64>(0))
            .unwrap();
    }
}
