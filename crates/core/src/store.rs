//! SQLite store: the single source of truth. Rows keep the model as camelCase JSON in `data`
//! (forward-compatible through serde defaults) plus the columns we query on.

use std::path::Path;
use std::sync::Mutex;

use dm_engine::Resume;
use rusqlite::{Connection, OptionalExtension, params};

use crate::{CoreError, Download, Id, Queue, Result, Settings, Status};

/// Forward-only; index + 1 = `PRAGMA user_version` after it ran.
const MIGRATIONS: &[&str] = &[r#"
CREATE TABLE settings (id INTEGER PRIMARY KEY CHECK (id = 1), data TEXT NOT NULL);
CREATE TABLE queues (id INTEGER PRIMARY KEY, data TEXT NOT NULL);
CREATE TABLE downloads (
    id INTEGER PRIMARY KEY,
    status TEXT NOT NULL,
    queue_id INTEGER NOT NULL,
    data TEXT NOT NULL,
    resume TEXT
);
CREATE INDEX downloads_status ON downloads(status);
INSERT INTO queues (id, data) VALUES
 (1, '{"id":1,"name":"Main queue","maxConcurrent":3,"schedule":null,"running":true,"afterDone":"nothing"}'),
 (2, '{"id":2,"name":"Tonight","maxConcurrent":3,"schedule":{"start":"01:00","stop":null,"days":[]},"running":false,"afterDone":"nothing"}');
"#];

impl From<rusqlite::Error> for CoreError {
    fn from(e: rusqlite::Error) -> Self {
        CoreError::Db(e.to_string())
    }
}

impl From<serde_json::Error> for CoreError {
    fn from(e: serde_json::Error) -> Self {
        CoreError::Db(e.to_string())
    }
}

pub(crate) fn status_str(s: Status) -> String {
    serde_json::to_value(s)
        .unwrap()
        .as_str()
        .unwrap()
        .to_string()
}

pub(crate) struct Store(Mutex<Connection>);

impl Store {
    pub fn open(path: &Path) -> Result<Store> {
        let mut c = Connection::open(path)?;
        c.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))?;
        c.pragma_update(None, "synchronous", "NORMAL")?;
        c.busy_timeout(std::time::Duration::from_secs(5))?;
        migrate(&mut c)?;
        Ok(Store(Mutex::new(c)))
    }

    fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn settings(&self) -> Result<Option<Settings>> {
        let s: Option<String> = self
            .conn()
            .query_row("SELECT data FROM settings WHERE id = 1", [], |r| r.get(0))
            .optional()?;
        Ok(s.map(|s| serde_json::from_str(&s)).transpose()?)
    }

    pub fn put_settings(&self, s: &Settings) -> Result<()> {
        self.conn().execute(
            "INSERT INTO settings (id, data) VALUES (1, ?1) ON CONFLICT(id) DO UPDATE SET data = ?1",
            [serde_json::to_string(s)?],
        )?;
        Ok(())
    }

    pub fn queues(&self) -> Result<Vec<Queue>> {
        let c = self.conn();
        let mut st = c.prepare("SELECT id, data FROM queues ORDER BY id")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, Id>(0)?, r.get::<_, String>(1)?)))?;
        rows.map(|r| {
            let (id, data) = r?;
            let mut q: Queue = serde_json::from_str(&data)?;
            q.id = id;
            Ok(q)
        })
        .collect()
    }

    /// Inserts when `q.id` is not an existing queue.
    pub fn put_queue(&self, mut q: Queue) -> Result<Queue> {
        let c = self.conn();
        let exists = q.id > 0
            && c.query_row("SELECT 1 FROM queues WHERE id = ?1", [q.id], |_| Ok(()))
                .optional()?
                .is_some();
        if exists {
            c.execute(
                "UPDATE queues SET data = ?2 WHERE id = ?1",
                params![q.id, serde_json::to_string(&q)?],
            )?;
        } else {
            c.execute("INSERT INTO queues (data) VALUES ('{}')", [])?;
            q.id = c.last_insert_rowid();
            c.execute(
                "UPDATE queues SET data = ?2 WHERE id = ?1",
                params![q.id, serde_json::to_string(&q)?],
            )?;
        }
        Ok(q)
    }

    /// All downloads (oldest first), or only those with `status`.
    pub fn downloads(&self, status: Option<Status>) -> Result<Vec<Download>> {
        let c = self.conn();
        let mut st = c.prepare(
            "SELECT id, data, resume FROM downloads WHERE ?1 IS NULL OR status = ?1 ORDER BY id",
        )?;
        let rows = st.query_map([status.map(status_str)], |r| {
            Ok((
                r.get::<_, Id>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })?;
        rows.map(|r| {
            let (id, data, resume) = r?;
            load(id, &data, resume)
        })
        .collect()
    }

    pub fn get(&self, id: Id) -> Result<Download> {
        let row: Option<(Id, String, Option<String>)> = self
            .conn()
            .query_row(
                "SELECT id, data, resume FROM downloads WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let (id, data, resume) = row.ok_or(CoreError::NotFound)?;
        load(id, &data, resume)
    }

    pub fn insert(&self, d: &Download) -> Result<Download> {
        let c = self.conn();
        c.execute(
            "INSERT INTO downloads (status, queue_id, data) VALUES (?1, ?2, ?3)",
            params![
                status_str(d.status),
                d.queue_id,
                serde_json::to_string(&persisted(d))?
            ],
        )?;
        Ok(Download {
            id: c.last_insert_rowid(),
            ..d.clone()
        })
    }

    /// Read-modify-write of one row (and its resume state) under the lock, so concurrent
    /// checkpoint and status writes never lose each other's changes.
    pub fn update(
        &self,
        id: Id,
        f: impl FnOnce(&mut Download, &mut Option<Resume>),
    ) -> Result<Download> {
        let c = self.conn();
        let row: Option<(String, Option<String>)> = c
            .query_row(
                "SELECT data, resume FROM downloads WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (data, resume) = row.ok_or(CoreError::NotFound)?;
        let mut d: Download = serde_json::from_str(&data)?;
        d.id = id;
        let mut r: Option<Resume> = resume.map(|s| serde_json::from_str(&s)).transpose()?;
        f(&mut d, &mut r);
        c.execute(
            "UPDATE downloads SET status = ?2, queue_id = ?3, data = ?4, resume = ?5 WHERE id = ?1",
            params![
                id,
                status_str(d.status),
                d.queue_id,
                serde_json::to_string(&persisted(&d))?,
                r.as_ref().map(serde_json::to_string).transpose()?
            ],
        )?;
        d.segments = r.map(|r| r.segments).unwrap_or_default();
        Ok(d)
    }

    pub fn delete(&self, id: Id) -> Result<()> {
        self.conn()
            .execute("DELETE FROM downloads WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn resume(&self, id: Id) -> Result<Option<Resume>> {
        let s: Option<Option<String>> = self
            .conn()
            .query_row("SELECT resume FROM downloads WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?;
        Ok(s.flatten().map(|s| serde_json::from_str(&s)).transpose()?)
    }
}

fn migrate(c: &mut Connection) -> Result<()> {
    let v = c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
    if v > MIGRATIONS.len() {
        return Err(CoreError::Db(format!(
            "database is from a newer version ({v})"
        )));
    }
    for (i, m) in MIGRATIONS.iter().enumerate().skip(v) {
        let tx = c.transaction()?;
        tx.execute_batch(m)?;
        tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        tx.commit()?;
    }
    Ok(())
}

fn load(id: Id, data: &str, resume: Option<String>) -> Result<Download> {
    let mut d: Download = serde_json::from_str(data)?;
    d.id = id;
    if let Some(r) = resume {
        d.segments = serde_json::from_str::<Resume>(&r)?.segments;
    }
    Ok(d)
}

/// Live-only fields are not stored.
fn persisted(d: &Download) -> Download {
    Download {
        speed: 0,
        eta_secs: None,
        active_connections: 0,
        segments: vec![],
        ..d.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Kind;

    fn sample() -> Download {
        Download {
            id: 0,
            url: "https://x.test/a.zip".into(),
            kind: Kind::File,
            file_name: "a.zip".into(),
            dir: "/tmp".into(),
            path: None,
            category: "Compressed".into(),
            queue_id: 1,
            status: Status::Queued,
            size: Some(10),
            downloaded: 0,
            speed: 5,
            eta_secs: None,
            active_connections: 2,
            max_connections: 8,
            speed_limit: None,
            resumable: Some(true),
            error: None,
            description: None,
            referrer: None,
            added_at: 1,
            finished_at: None,
            segments: vec![],
        }
    }

    #[test]
    fn round_trip_and_migrations() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dm.sqlite");
        let s = Store::open(&path).unwrap();
        let v: i64 = s
            .conn()
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v as usize, MIGRATIONS.len());
        let qs = s.queues().unwrap();
        assert_eq!(
            (qs[0].id, qs[0].name.as_str(), qs[0].max_concurrent),
            (1, "Main queue", 3)
        );
        assert_eq!(qs[1].name, "Tonight");
        assert_eq!(qs[1].schedule.as_ref().unwrap().start, "01:00");

        let d = s.insert(&sample()).unwrap();
        assert!(d.id > 0);
        let resume = Resume {
            url: d.url.clone(),
            size: Some(10),
            etag: Some("e".into()),
            last_modified: None,
            segments: vec![dm_engine::Segment {
                start: 0,
                end: 10,
                done: 4,
            }],
        };
        let r2 = resume.clone();
        s.update(d.id, move |d, r| {
            d.status = Status::Paused;
            *r = Some(r2);
        })
        .unwrap();
        assert_eq!(s.downloads(Some(Status::Paused)).unwrap().len(), 1);
        assert!(s.downloads(Some(Status::Queued)).unwrap().is_empty());
        drop(s);

        // Reopen: no migration re-runs, data intact, live fields not persisted.
        let s = Store::open(&path).unwrap();
        assert_eq!(s.queues().unwrap().len(), 2);
        let got = s.get(d.id).unwrap();
        assert_eq!(got.status, Status::Paused);
        assert_eq!((got.speed, got.active_connections), (0, 0));
        assert_eq!(got.segments, resume.segments);
        assert_eq!(s.resume(d.id).unwrap(), Some(resume));
        assert!(s.settings().unwrap().is_none());
        let mut set = crate::rules::default_settings(Path::new("/dl"));
        s.put_settings(&set).unwrap();
        set.connections = 4;
        s.put_settings(&set).unwrap();
        assert_eq!(s.settings().unwrap(), Some(set));
        s.delete(d.id).unwrap();
        assert!(matches!(s.get(d.id), Err(CoreError::NotFound)));
    }

    #[test]
    fn newer_db_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dm.sqlite");
        Connection::open(&path)
            .unwrap()
            .pragma_update(None, "user_version", 99)
            .unwrap();
        assert!(Store::open(&path).is_err());
    }
}
