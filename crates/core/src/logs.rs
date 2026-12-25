//! Local chat history in SQLite. Nothing here ever leaves the machine.

use crate::Message;
use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};
use std::{fs, path::Path, sync::mpsc, thread, time::Duration};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogEntry {
    pub channel: String,
    pub user_id: String,
    pub login: String,
    pub name: String,
    pub text: String,
    pub at_ms: i64,
    /// Removed by a moderator after it was logged.
    pub deleted: bool,
}

enum Write {
    Message { channel: String, message: Box<Message> },
    Deleted { message_id: String },
    UserCleared { channel: String, user_id: String, login: String, seconds: Option<u32> },
    KeepDays(u32),
    Flush(mpsc::Sender<()>),
}

/// Writes in batches on its own thread, so a busy chat never waits for the disk.
#[derive(Clone)]
pub struct LogWriter(mpsc::Sender<Write>);

impl LogWriter {
    pub fn open(path: &Path, keep_days: u32) -> Result<Self> {
        let mut db = connect(path)?;
        prune(&db, keep_days)?;
        let (tx, rx) = mpsc::channel::<Write>();
        thread::Builder::new().name("chat-logs".into()).spawn(move || {
            while let Ok(first) = rx.recv() {
                let mut batch = vec![first];
                thread::sleep(Duration::from_millis(250));
                batch.extend(rx.try_iter());
                if let Err(error) = write(&mut db, batch) {
                    eprintln!("chat log write failed: {error}");
                }
            }
        })?;
        Ok(Self(tx))
    }

    pub fn message(&self, channel: &str, message: &Message) {
        if !message.id.is_empty() && !message.text.is_empty() {
            let message = Box::new(message.clone());
            self.0.send(Write::Message { channel: channel.into(), message }).ok();
        }
    }

    pub fn deleted(&self, message_id: &str) {
        self.0.send(Write::Deleted { message_id: message_id.into() }).ok();
    }

    /// A timeout, or a ban when `seconds` is `None`.
    pub fn user_cleared(&self, channel: &str, user_id: &str, login: &str, seconds: Option<u32>) {
        let (channel, user_id, login) = (channel.into(), user_id.into(), login.into());
        self.0.send(Write::UserCleared { channel, user_id, login, seconds }).ok();
    }

    pub fn keep_days(&self, days: u32) {
        self.0.send(Write::KeepDays(days)).ok();
    }

    /// Waits until everything sent so far is on disk.
    pub fn flush(&self) {
        let (tx, rx) = mpsc::channel();
        if self.0.send(Write::Flush(tx)).is_ok() {
            rx.recv_timeout(Duration::from_secs(5)).ok();
        }
    }
}

fn connect(path: &Path) -> Result<Connection> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let db = Connection::open(path)?;
    db.busy_timeout(Duration::from_secs(5))?;
    db.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         CREATE TABLE IF NOT EXISTS messages (
             id INTEGER PRIMARY KEY,
             message_id TEXT NOT NULL UNIQUE,
             channel TEXT NOT NULL,
             user_id TEXT NOT NULL,
             login TEXT NOT NULL,
             name TEXT NOT NULL,
             text TEXT NOT NULL,
             at_ms INTEGER NOT NULL,
             deleted INTEGER NOT NULL DEFAULT 0
         );
         CREATE INDEX IF NOT EXISTS by_user ON messages (channel, user_id, at_ms);
         CREATE INDEX IF NOT EXISTS by_login ON messages (login, at_ms);
         CREATE INDEX IF NOT EXISTS by_time ON messages (at_ms);
         CREATE TABLE IF NOT EXISTS punishments (
             channel TEXT NOT NULL,
             login TEXT NOT NULL,
             seconds INTEGER,
             at_ms INTEGER NOT NULL
         );
         CREATE INDEX IF NOT EXISTS punished ON punishments (channel, login);
         CREATE VIRTUAL TABLE IF NOT EXISTS messages_text
             USING fts5(text, content = 'messages', content_rowid = 'id');
         CREATE TRIGGER IF NOT EXISTS messages_added AFTER INSERT ON messages BEGIN
             INSERT INTO messages_text (rowid, text) VALUES (new.id, new.text);
         END;
         CREATE TRIGGER IF NOT EXISTS messages_removed AFTER DELETE ON messages BEGIN
             INSERT INTO messages_text (messages_text, rowid, text)
                 VALUES ('delete', old.id, old.text);
         END;",
    )?;
    Ok(db)
}

fn prune(db: &Connection, keep_days: u32) -> Result<()> {
    if keep_days > 0 {
        let oldest = crate::now_ms() - i64::from(keep_days) * 86_400_000;
        db.execute("DELETE FROM messages WHERE at_ms < ?1", [oldest])?;
        db.execute("DELETE FROM punishments WHERE at_ms < ?1", [oldest])?;
    }
    Ok(())
}

fn write(db: &mut Connection, batch: Vec<Write>) -> Result<()> {
    let mut waiting = Vec::new();
    let tx = db.transaction()?;
    for item in batch {
        match item {
            Write::Message { channel, message: m } => {
                tx.prepare_cached(
                    "INSERT OR IGNORE INTO messages
                     (message_id, channel, user_id, login, name, text, at_ms)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                )?
                .execute(params![
                    m.id,
                    channel,
                    m.user.id,
                    m.user.login,
                    m.user.name,
                    m.text,
                    m.at_ms
                ])?;
            }
            Write::Deleted { message_id } => {
                tx.prepare_cached("UPDATE messages SET deleted = 1 WHERE message_id = ?1")?
                    .execute([message_id])?;
            }
            Write::UserCleared { channel, user_id, login, seconds } => {
                tx.prepare_cached("INSERT INTO punishments VALUES (?1, ?2, ?3, ?4)")?
                    .execute(params![channel, login, seconds, crate::now_ms()])?;
                // Twitch hides a user's recent messages; older ones stay as they were.
                let since = crate::now_ms() - 3_600_000;
                tx.prepare_cached(
                    "UPDATE messages SET deleted = 1
                     WHERE channel = ?1 AND user_id = ?2 AND at_ms > ?3",
                )?
                .execute(params![channel, user_id, since])?;
            }
            Write::KeepDays(days) => prune(&tx, days)?,
            Write::Flush(done) => waiting.push(done),
        }
    }
    tx.commit()?;
    for done in waiting {
        let _ = done.send(());
    }
    Ok(())
}

#[derive(Clone, Debug, Default)]
pub struct Query {
    pub channel: Option<String>,
    /// Login name, exact.
    pub user: Option<String>,
    pub text: String,
    pub limit: usize,
}

/// Newest first.
pub fn search(path: &Path, query: &Query) -> Result<Vec<LogEntry>> {
    let db = connect(path)?;
    // Quoting each word keeps FTS operators in user input harmless.
    let words: Vec<_> =
        query.text.split_whitespace().map(|w| format!("\"{}\"*", w.replace('"', "\"\""))).collect();
    let sql = format!(
        "SELECT channel, user_id, login, name, text, at_ms, deleted FROM messages
         WHERE (?1 IS NULL OR channel = ?1) AND (?2 IS NULL OR login = ?2) {}
         ORDER BY at_ms DESC, id DESC LIMIT ?3",
        if words.is_empty() {
            "AND ?4 = ''"
        } else {
            "AND id IN (SELECT rowid FROM messages_text WHERE messages_text MATCH ?4)"
        }
    );
    let user = query.user.as_ref().map(|u| u.trim_start_matches('@').to_lowercase());
    let mut statement = db.prepare(&sql)?;
    let rows = statement.query_map(
        params![query.channel, user, query.limit as i64, words.join(" ")],
        |row| {
            Ok(LogEntry {
                channel: row.get(0)?,
                user_id: row.get(1)?,
                login: row.get(2)?,
                name: row.get(3)?,
                text: row.get(4)?,
                at_ms: row.get(5)?,
                deleted: row.get(6)?,
            })
        },
    )?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UserStats {
    pub messages: u64,
    pub deleted: u64,
    pub first_seen_ms: Option<i64>,
    pub timeouts: u64,
    pub bans: u64,
}

pub fn user_stats(path: &Path, channel: &str, login: &str) -> Result<UserStats> {
    let db = connect(path)?;
    let stats = db
        .query_row(
            "SELECT COUNT(*), COALESCE(SUM(deleted), 0), MIN(at_ms)
             FROM messages WHERE channel = ?1 AND login = ?2",
            [channel, login],
            |row| {
                Ok(UserStats {
                    messages: row.get::<_, i64>(0)? as u64,
                    deleted: row.get::<_, i64>(1)? as u64,
                    first_seen_ms: row.get(2)?,
                    ..Default::default()
                })
            },
        )
        .optional()?;
    let mut stats = stats.unwrap_or_default();
    (stats.timeouts, stats.bans) = db.query_row(
        "SELECT COUNT(seconds), COUNT(*) - COUNT(seconds)
         FROM punishments WHERE channel = ?1 AND login = ?2",
        [channel, login],
        |row| Ok((row.get::<_, i64>(0)? as u64, row.get::<_, i64>(1)? as u64)),
    )?;
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::User;

    fn message(id: &str, login: &str, text: &str, at_ms: i64) -> Message {
        let user = User { id: format!("id-{login}"), login: login.into(), name: login.into() };
        Message { id: id.into(), user, text: text.into(), at_ms, ..Default::default() }
    }

    #[test]
    fn stores_searches_marks_and_prunes() {
        let dir = std::env::temp_dir().join(format!("chat-logs-{}", std::process::id()));
        let path = dir.join("logs.sqlite");
        let now = crate::now_ms();
        let writer = LogWriter::open(&path, 0).unwrap();
        writer.message("ann", &message("1", "bob", "hello there world", now - 3));
        writer.message("ann", &message("1", "bob", "duplicate id", now - 3));
        writer.message("ann", &message("2", "eve", "hello \"quoted\" OR stuff", now - 2));
        writer.message("zed", &message("3", "bob", "elsewhere", now - 1));
        writer.message("ann", &message("4", "bob", "ancient", now - 10 * 86_400_000));
        writer.deleted("2");
        writer.user_cleared("ann", "id-bob", "bob", Some(60));
        writer.user_cleared("ann", "id-bob", "bob", None);
        writer.flush();

        let find = |channel: Option<&str>, user: Option<&str>, text: &str| {
            let query = Query {
                channel: channel.map(Into::into),
                user: user.map(Into::into),
                text: text.into(),
                limit: 50,
            };
            search(&path, &query).unwrap()
        };
        assert_eq!(find(None, None, "").len(), 4);
        assert_eq!(find(None, Some("@Bob"), "").len(), 3);
        assert_eq!(find(Some("ann"), None, "hel").len(), 2, "prefix search");
        let quoted = find(None, None, "\"quoted\" OR");
        assert_eq!(quoted.len(), 1);
        assert!(quoted[0].deleted);
        assert!(!find(Some("zed"), None, "")[0].deleted, "other channels are untouched");

        let stats = user_stats(&path, "ann", "bob").unwrap();
        assert_eq!((stats.messages, stats.deleted), (2, 1));
        assert_eq!((stats.timeouts, stats.bans), (1, 1));

        writer.keep_days(5);
        writer.flush();
        assert!(find(None, None, "ancient").is_empty());
        fs::remove_dir_all(dir).ok();
    }
}
