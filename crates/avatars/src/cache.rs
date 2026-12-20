use rusqlite::{Connection, OptionalExtension, params};
use std::{
    fs::DirBuilder,
    io,
    path::Path,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

pub(super) const ENTRY_LIMIT: i64 = 1024;

pub(super) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

pub(super) struct Entry {
    pub image: Option<Vec<u8>>,
    pub expires: i64,
}

pub(super) struct Cache(Arc<Mutex<Connection>>);

impl Cache {
    pub fn open(dir: &Path) -> io::Result<Self> {
        let mut builder = DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.recursive(true).create(dir)?;
        let conn = Connection::open(dir.join("avatars.sqlite3")).map_err(io::Error::other)?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS avatar (
                source_key BLOB NOT NULL UNIQUE,
                expires INTEGER NOT NULL,
                png BLOB
            );",
        )
        .map_err(io::Error::other)?;
        Ok(Self(Arc::new(Mutex::new(conn))))
    }

    /// This install's salt, made at first use.
    pub fn salt(&self) -> io::Result<[u8; 32]> {
        let db = self
            .0
            .lock()
            .map_err(|_| io::Error::other("avatar cache unavailable"))?;
        db.execute_batch("CREATE TABLE IF NOT EXISTS salt (value BLOB NOT NULL);")
            .map_err(io::Error::other)?;
        let stored: Option<Vec<u8>> = db
            .query_row("SELECT value FROM salt", [], |row| row.get(0))
            .optional()
            .map_err(io::Error::other)?;
        if let Some(salt) = stored.and_then(|v| <[u8; 32]>::try_from(v).ok()) {
            return Ok(salt);
        }
        let mut salt = [0; 32];
        getrandom::fill(&mut salt).map_err(|_| io::Error::other("no random source"))?;
        db.execute_batch("DELETE FROM salt;")
            .map_err(io::Error::other)?;
        db.execute("INSERT INTO salt (value) VALUES (?1)", [salt])
            .map_err(io::Error::other)?;
        Ok(salt)
    }

    async fn run<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Connection) -> rusqlite::Result<T> + Send + 'static,
    ) -> io::Result<T> {
        let conn = self.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut db = conn
                .lock()
                .map_err(|_| io::Error::other("avatar cache unavailable"))?;
            f(&mut db).map_err(io::Error::other)
        })
        .await?
    }

    pub async fn get(&self, key: [u8; 32]) -> io::Result<Option<Entry>> {
        self.run(move |db| {
            db.query_row(
                "SELECT expires, png FROM avatar WHERE source_key = ?1",
                [key],
                |row| {
                    Ok(Entry {
                        expires: row.get(0)?,
                        image: row.get(1)?,
                    })
                },
            )
            .optional()
        })
        .await
    }

    pub async fn put(&self, key: [u8; 32], image: Option<Vec<u8>>, ttl: i64) -> io::Result<()> {
        self.run(move |db| {
            let tx = db.transaction()?;
            tx.execute(
                "INSERT OR REPLACE INTO avatar (source_key, expires, png) VALUES (?1,?2,?3)",
                params![key, now() + ttl, image],
            )?;
            // rowid reflects write order, even when several inserts occur in one second.
            tx.execute(
                "DELETE FROM avatar WHERE rowid <= (
                SELECT rowid FROM avatar ORDER BY rowid DESC LIMIT 1 OFFSET ?1
            )",
                [ENTRY_LIMIT],
            )?;
            tx.commit()
        })
        .await
    }
}
