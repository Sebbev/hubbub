//! Local chat history in SQLite. Nothing here ever leaves the machine.

use crate::{
    Emote, Message, Token,
    activity::{self, Activity},
    badges::Badge,
    emotes::Provider,
    irc::default_color,
    message::{Kind, Reply, User},
    tokenize,
};
use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::Path,
    sync::{Arc, mpsc},
    thread,
    time::Duration,
};

/// What it takes to show a logged message the way it first looked.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Details {
    color: u32,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    badges: Vec<String>,
    /// Twitch's own emotes, name to id. Those from others are looked up by name.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    emotes: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "is_default")]
    kind: Kind,
    #[serde(skip_serializing_if = "Option::is_none")]
    system: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reply: Option<Reply>,
    #[serde(skip_serializing_if = "is_default")]
    first: bool,
    #[serde(skip_serializing_if = "is_default")]
    highlight: bool,
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

impl Details {
    fn of(message: &Message) -> Self {
        let emotes = message.tokens.iter().filter_map(|token| match token {
            Token::Emote(e) if e.provider == Provider::Twitch => {
                Some((e.name.clone(), e.id.clone()))
            }
            _ => None,
        });
        Self {
            color: message.color,
            badges: message.badges.iter().map(|b| b.0.clone()).collect(),
            emotes: emotes.collect(),
            kind: message.kind,
            system: message.system.clone(),
            reply: message.reply.clone(),
            first: message.first_message,
            highlight: message.highlight,
        }
    }
}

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
    ChatCleared { channel: String },
    Activity { owner: String, activity: Box<Activity> },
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
                // Nobody waits longer than needed for a flush.
                if !matches!(first, Write::Flush(_)) {
                    thread::sleep(Duration::from_millis(250));
                }
                let mut batch = vec![first];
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

    /// `owner` is the ID of the channel it happened in.
    pub fn activity(&self, owner: &str, activity: &Activity) {
        let activity = Box::new(activity.clone());
        self.0.send(Write::Activity { owner: owner.into(), activity }).ok();
    }

    pub fn deleted(&self, message_id: &str) {
        self.0.send(Write::Deleted { message_id: message_id.into() }).ok();
    }

    /// A timeout, or a ban when `seconds` is `None`.
    pub fn user_cleared(&self, channel: &str, user_id: &str, login: &str, seconds: Option<u32>) {
        let (channel, user_id, login) = (channel.into(), user_id.into(), login.into());
        self.0.send(Write::UserCleared { channel, user_id, login, seconds }).ok();
    }

    /// A moderator emptied the whole chat.
    pub fn chat_cleared(&self, channel: &str) {
        self.0.send(Write::ChatCleared { channel: channel.into() }).ok();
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
             deleted INTEGER NOT NULL DEFAULT 0,
             details TEXT
         );
         CREATE INDEX IF NOT EXISTS by_user ON messages (channel, user_id, at_ms);
         CREATE INDEX IF NOT EXISTS by_login ON messages (login, at_ms);
         CREATE INDEX IF NOT EXISTS by_channel ON messages (channel, at_ms);
         CREATE INDEX IF NOT EXISTS by_time ON messages (at_ms);
         CREATE TABLE IF NOT EXISTS punishments (
             channel TEXT NOT NULL,
             login TEXT NOT NULL,
             seconds INTEGER,
             at_ms INTEGER NOT NULL
         );
         CREATE INDEX IF NOT EXISTS punished ON punishments (channel, login);
         CREATE TABLE IF NOT EXISTS activity (
             activity_id TEXT NOT NULL UNIQUE,
             owner TEXT NOT NULL,
             user_id TEXT NOT NULL,
             login TEXT NOT NULL,
             name TEXT NOT NULL,
             at_ms INTEGER NOT NULL,
             what TEXT NOT NULL
         );
         CREATE INDEX IF NOT EXISTS activity_by_time ON activity (owner, at_ms);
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
    // Older logs lack this column. Another connection may be adding it right now.
    let has_details = |db: &Connection| db.prepare("SELECT details FROM messages LIMIT 0").is_ok();
    if !has_details(&db)
        && let Err(error) = db.execute("ALTER TABLE messages ADD COLUMN details TEXT", [])
        && !has_details(&db)
    {
        return Err(error.into());
    }
    Ok(db)
}

fn prune(db: &Connection, keep_days: u32) -> Result<()> {
    if keep_days > 0 {
        let oldest = crate::now_ms() - i64::from(keep_days) * 86_400_000;
        db.execute("DELETE FROM messages WHERE at_ms < ?1", [oldest])?;
        db.execute("DELETE FROM punishments WHERE at_ms < ?1", [oldest])?;
        db.execute("DELETE FROM activity WHERE at_ms < ?1", [oldest])?;
    }
    Ok(())
}

/// Deletes everything that was logged so far.
pub fn clear(path: &Path) -> Result<()> {
    let db = connect(path)?;
    // Without the trigger, SQLite needn't go through every message.
    db.execute_batch(
        "BEGIN IMMEDIATE;
         DROP TRIGGER messages_removed;
         DELETE FROM messages;
         INSERT INTO messages_text (messages_text) VALUES ('delete-all');
         DELETE FROM punishments;
         DELETE FROM activity;
         COMMIT;",
    )?;
    // Makes the trigger again.
    let db = connect(path)?;
    // The messages are gone even if someone else is using the file right now.
    db.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);").ok();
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
                     (message_id, channel, user_id, login, name, text, at_ms, details)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                )?
                .execute(params![
                    m.id,
                    channel,
                    m.user.id,
                    m.user.login,
                    m.user.name,
                    m.text,
                    m.at_ms,
                    serde_json::to_string(&Details::of(&m))?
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
            Write::ChatCleared { channel } => {
                // 2 sets it apart from messages removed because of their author.
                let since = crate::now_ms() - 3_600_000;
                tx.prepare_cached(
                    "UPDATE messages SET deleted = 2
                     WHERE channel = ?1 AND at_ms > ?2 AND deleted = 0",
                )?
                .execute(params![channel, since])?;
            }
            Write::Activity { owner, activity: a } => {
                tx.prepare_cached(
                    "INSERT OR IGNORE INTO activity VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                )?
                .execute(params![
                    a.id,
                    owner,
                    a.user.id,
                    a.user.login,
                    a.user.name,
                    a.at_ms,
                    serde_json::to_string(&a.what)?
                ])?;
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

/// A channel's last messages, oldest first, and whether each was removed.
pub fn history(
    path: &Path,
    channel: &str,
    limit: usize,
    lookup: impl Fn(&str) -> Option<Arc<Emote>>,
) -> Result<Vec<(Message, bool)>> {
    let db = connect(path)?;
    let mut statement = db.prepare(
        "SELECT message_id, user_id, login, name, text, at_ms, deleted, details
         FROM messages WHERE channel = ?1 ORDER BY at_ms DESC, id DESC LIMIT ?2",
    )?;
    let rows = statement.query_map(params![channel, limit as i64], |row| {
        let user = User { id: row.get(1)?, login: row.get(2)?, name: row.get(3)? };
        let text: String = row.get(4)?;
        let details: Option<String> = row.get(7)?;
        let details = details.and_then(|d| serde_json::from_str::<Details>(&d).ok());
        let d = details.unwrap_or_else(|| {
            let color = default_color(if user.id.is_empty() { &user.login } else { &user.id });
            Details { color, ..Default::default() }
        });
        let tokens = tokenize(&text, &[], |word| match d.emotes.get(word) {
            Some(id) => Some(Arc::new(Emote::twitch(id, word))),
            None => lookup(word).filter(|e| e.works_for(&user.login)),
        });
        let message = Message {
            id: row.get(0)?,
            user,
            color: d.color,
            badges: d.badges.into_iter().map(Badge).collect(),
            text,
            tokens,
            at_ms: row.get(5)?,
            kind: d.kind,
            system: d.system,
            reply: d.reply,
            first_message: d.first,
            highlight: d.highlight,
        };
        Ok((message, row.get(6)?))
    })?;
    let mut messages = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    messages.reverse();
    Ok(messages)
}

/// What happened in the user's own channel, newest first.
pub fn activity(path: &Path, owner: &str) -> Result<Vec<Activity>> {
    let db = connect(path)?;
    let mut statement = db.prepare(
        "SELECT activity_id, user_id, login, name, at_ms, what
         FROM activity WHERE owner = ?1 ORDER BY at_ms DESC, rowid DESC LIMIT ?2",
    )?;
    let rows = statement.query_map(params![owner, activity::KEEP as i64], |row| {
        let user = User { id: row.get(1)?, login: row.get(2)?, name: row.get(3)? };
        let what = serde_json::from_str(&row.get::<_, String>(5)?).ok();
        Ok(what.map(|what| (row.get(0), user, row.get(4), what)))
    })?;
    let mut list = Vec::new();
    // Oldest first, so that those from the same moment keep their order.
    // Those a newer version wrote may not be known here.
    for (id, user, at_ms, what) in
        rows.collect::<rusqlite::Result<Vec<_>>>()?.into_iter().rev().flatten()
    {
        activity::add(&mut list, Activity { id: id?, user, at_ms: at_ms?, what });
    }
    Ok(list)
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
            "SELECT COUNT(*), COALESCE(SUM(deleted = 1), 0), MIN(at_ms)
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

    fn message(id: &str, login: &str, text: &str, at_ms: i64) -> Message {
        let user = User { id: format!("id-{login}"), login: login.into(), name: login.into() };
        Message { id: id.into(), user, text: text.into(), at_ms, ..Default::default() }
    }

    #[test]
    fn clears_everything_and_goes_on() {
        let dir = std::env::temp_dir().join(format!("chat-logs-clear-{}", std::process::id()));
        let path = dir.join("logs.sqlite");
        let writer = LogWriter::open(&path, 0).unwrap();
        let now = crate::now_ms();
        writer.message("ann", &message("1", "bob", "hello", now - 10 * 86_400_000));
        writer.user_cleared("ann", "id-bob", "bob", None);
        writer.flush();
        clear(&path).unwrap();
        let find = |text: &str| {
            search(&path, &Query { text: text.into(), limit: 9, ..Default::default() })
                .unwrap()
                .len()
        };
        assert_eq!((find(""), find("hello")), (0, 0));
        assert_eq!(user_stats(&path, "ann", "bob").unwrap().bans, 0);

        // The same message can come again, and is found and pruned as ever.
        writer.message("ann", &message("1", "bob", "hello", now - 10 * 86_400_000));
        writer.message("ann", &message("2", "bob", "hello again", now));
        writer.flush();
        assert_eq!(find("hello"), 2);
        writer.keep_days(5);
        writer.flush();
        assert_eq!(find("hello"), 1);
        fs::remove_dir_all(dir).ok();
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

    #[test]
    fn history_looks_like_it_did_before() {
        let dir = std::env::temp_dir().join(format!("chat-history-{}", std::process::id()));
        let path = dir.join("logs.sqlite");
        fs::create_dir_all(&dir).unwrap();
        // A log from before messages kept their looks.
        Connection::open(&path)
            .unwrap()
            .execute_batch(
                "CREATE TABLE messages (id INTEGER PRIMARY KEY, message_id TEXT NOT NULL UNIQUE,
                     channel TEXT NOT NULL, user_id TEXT NOT NULL, login TEXT NOT NULL,
                     name TEXT NOT NULL, text TEXT NOT NULL, at_ms INTEGER NOT NULL,
                     deleted INTEGER NOT NULL DEFAULT 0);
                 INSERT INTO messages VALUES (1, 'old', 'ann', '9', 'eve', 'Eve', 'plain', 5, 1);",
            )
            .unwrap();
        let writer = LogWriter::open(&path, 0).unwrap();
        let now = crate::now_ms();
        let full = Message {
            color: 0x12_34_56,
            badges: vec![Badge("vip/1".into())],
            tokens: vec![Token::Emote(Arc::new(Emote::twitch("25", "Kappa")))],
            kind: Kind::Action,
            system: Some("Bob subscribed".into()),
            reply: Some(Reply { message_id: "p".into(), user: "Ann".into(), text: "hi".into() }),
            first_message: true,
            highlight: true,
            ..message("a", "bob", "Kappa catJAM", now - 2)
        };
        writer.message("ann", &full);
        writer.message("ann", &message("b", "bob", "last", now - 1));
        writer.message("zed", &message("c", "bob", "elsewhere", now));
        writer.flush();

        let cat = Arc::new(Emote::new(Provider::Bttv, "1", "catJAM", "u", "u"));
        let load =
            |limit| history(&path, "ann", limit, |w| (w == "catJAM").then(|| cat.clone())).unwrap();
        let all = load(50);
        let texts: Vec<_> = all.iter().map(|(m, _)| m.text.as_str()).collect();
        assert_eq!(texts, ["plain", "Kappa catJAM", "last"], "oldest first, one channel");
        assert!(all[0].1 && all[0].0.color == default_color("9"));
        let (same, removed) = &all[1];
        let tokens = vec![full.tokens[0].clone(), Token::Emote(cat.clone())];
        assert_eq!(format!("{same:?}"), format!("{:?}", Message { tokens, ..full }));
        assert!(!removed);
        assert_eq!(load(1)[0].0.id, "b", "the newest are kept");

        // Emptying the chat hides messages, but is not held against anyone.
        writer.chat_cleared("ann");
        writer.flush();
        assert!(load(50).iter().all(|(_, removed)| *removed));
        assert_eq!(user_stats(&path, "ann", "bob").unwrap().deleted, 0);
        fs::remove_dir_all(dir).ok();
    }
}
