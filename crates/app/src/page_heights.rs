//! `PageHeights`: a QML singleton that remembers the height of each message page the reader has
//! shown, also after a restart, so a card opens at once to its final height and the page fills in
//! with no jump. The heights live in `page-heights.sqlite3` in the profile's home folder. The file
//! is read on a worker at the first use, into memory: a lookup at a click never waits for the disk.
//! Writes go to the same worker.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        // Changes when the saved heights come in, so bindings that read `height` read again.
        #[qproperty(i32, revision, READ, NOTIFY)]
        type PageHeights = super::PageHeightsRust;

        /// The saved height of the page with this key, 0 when not known.
        #[qinvokable]
        fn height(self: &PageHeights, key: &QString) -> f64;

        /// Saves the height of the page with this key.
        #[qinvokable]
        fn remember(self: Pin<&mut PageHeights>, key: &QString, height: f64);
    }

    impl cxx_qt::Initialize for PageHeights {}
    impl cxx_qt::Threading for PageHeights {}
}

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::mpsc::{Sender, channel};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use rusqlite::{Connection, params};

/// The newest heights kept; older ones go when the file opens.
const KEPT: i64 = 20_000;

#[derive(Default)]
pub struct PageHeightsRust {
    revision: i32,
    heights: HashMap<String, i64>,
    writes: Option<Sender<(String, i64)>>,
}

fn file() -> PathBuf {
    hyperbox_core::profile::home().join("page-heights.sqlite3")
}

/// The saved heights in one SQLite file.
pub struct Store(Connection);

impl Store {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let db = Connection::open(path)?;
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS heights (
                 key TEXT PRIMARY KEY, height INTEGER NOT NULL, used INTEGER NOT NULL);",
        )?;
        Ok(Self(db))
    }

    /// Every height kept, after the oldest beyond [`KEPT`] go.
    pub fn load(&self) -> rusqlite::Result<HashMap<String, i64>> {
        self.0.execute(
            "DELETE FROM heights WHERE key NOT IN
                 (SELECT key FROM heights ORDER BY used DESC LIMIT ?1)",
            params![KEPT],
        )?;
        let mut rows = self.0.prepare("SELECT key, height FROM heights")?;
        rows.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect()
    }

    pub fn save(&self, key: &str, height: i64) -> rusqlite::Result<()> {
        let used = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        self.0.execute(
            "INSERT INTO heights (key, height, used) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET height = excluded.height, used = excluded.used",
            params![key, height, used],
        )?;
        Ok(())
    }
}

impl cxx_qt::Initialize for qobject::PageHeights {
    fn initialize(mut self: Pin<&mut Self>) {
        let (writes, queue) = channel::<(String, i64)>();
        self.as_mut().rust_mut().writes = Some(writes);
        let qt = self.qt_thread();
        std::thread::spawn(move || {
            let store = match Store::open(&file()) {
                Ok(store) => store,
                Err(e) => return log::warn!("page heights: no file: {e}"),
            };
            match store.load() {
                Ok(heights) => {
                    let _ = qt.queue(move |mut this| {
                        {
                            // Heights saved in this run before the file was read win.
                            let mut rust = this.as_mut().rust_mut();
                            for (key, height) in heights {
                                rust.heights.entry(key).or_insert(height);
                            }
                            rust.revision += 1;
                        }
                        this.revision_changed();
                    });
                }
                Err(e) => log::warn!("page heights: not read: {e}"),
            }
            for (key, height) in queue {
                if let Err(e) = store.save(&key, height) {
                    log::warn!("page heights: not saved: {e}");
                }
            }
        });
    }
}

impl qobject::PageHeights {
    fn height(&self, key: &QString) -> f64 {
        self.heights.get(&key.to_string()).copied().unwrap_or(0) as f64
    }

    fn remember(mut self: Pin<&mut Self>, key: &QString, height: f64) {
        let (key, height) = (key.to_string(), height.round() as i64);
        if height <= 0 || self.heights.get(&key) == Some(&height) {
            return;
        }
        let mut rust = self.as_mut().rust_mut();
        rust.heights.insert(key.clone(), height);
        if let Some(writes) = &rust.writes {
            let _ = writes.send((key, height));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heights_come_back_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("heights.sqlite3");
        let store = Store::open(&path).unwrap();
        store.save("7/680/i", 1240).unwrap();
        store.save("7/680/i", 1310).unwrap();
        store.save("9/680/", 88).unwrap();
        drop(store);
        let heights = Store::open(&path).unwrap().load().unwrap();
        assert_eq!(heights.get("7/680/i"), Some(&1310));
        assert_eq!(heights.get("9/680/"), Some(&88));
        assert_eq!(heights.len(), 2);
    }

    #[test]
    fn only_the_newest_heights_stay() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("heights.sqlite3")).unwrap();
        store
            .0
            .execute_batch(&format!(
                "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < {})
                 INSERT INTO heights SELECT 'k' || i, i, i FROM n;",
                KEPT + 5
            ))
            .unwrap();
        let heights = store.load().unwrap();
        assert_eq!(heights.len() as i64, KEPT);
        assert!(!heights.contains_key("k1"), "the oldest went");
        assert!(
            heights.contains_key(&format!("k{}", KEPT + 5)),
            "the newest stayed"
        );
    }
}
