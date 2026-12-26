//! What the user wrote down about people. Stays on this computer.

use crate::message::User;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

/// How many characters fit in one.
pub const MAX_NOTE: usize = 500;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Note {
    /// Names can change, IDs can't.
    name: String,
    /// Missing in notes from before 0.4.
    #[serde(default)]
    login: String,
    text: String,
}

#[derive(Debug)]
pub struct Notes {
    path: PathBuf,
    by_id: BTreeMap<String, Note>,
}

impl Notes {
    /// Fails when there are notes that can't be read. Saving over them would lose them.
    pub fn load(path: &Path) -> Result<Self> {
        let by_id = match fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text)
                .with_context(|| format!("Your notes in {} can't be read", path.display()))?,
            Err(e) if e.kind() == ErrorKind::NotFound => BTreeMap::new(),
            Err(e) => return Err(e).context("Your notes can't be opened"),
        };
        Ok(Self { path: path.to_owned(), by_id })
    }

    pub fn get(&self, user_id: &str) -> Option<&str> {
        self.by_id.get(user_id).map(|note| note.text.as_str())
    }

    /// All of them, by the ID of who they are about.
    pub fn all(&self) -> impl Iterator<Item = (&str, &str)> {
        self.by_id.iter().map(|(id, note)| (id.as_str(), note.text.as_str()))
    }

    /// Everyone there is a note about, by name, and the note.
    pub fn people(&self) -> Vec<(User, &str)> {
        let person = |(id, note): (&String, &Note)| {
            // Only names in other scripts differ from the login.
            let login = match note.login.as_str() {
                "" if note.name.is_ascii() => note.name.to_lowercase(),
                login => login.to_owned(),
            };
            User { id: id.clone(), login, name: note.name.clone() }
        };
        let mut people: Vec<_> =
            self.by_id.iter().map(|entry| (person(entry), entry.1.text.as_str())).collect();
        people.sort_by_key(|(user, _)| user.name.to_lowercase());
        people
    }

    /// Saves right away. An empty text removes the note.
    pub fn set(&mut self, user: &User, text: &str) -> Result<()> {
        let text: String = text.trim().chars().take(MAX_NOTE).collect();
        if user.id.is_empty() || self.get(&user.id).unwrap_or_default() == text {
            return Ok(());
        }
        if text.is_empty() {
            self.by_id.remove(&user.id);
        } else {
            self.by_id.insert(
                user.id.clone(),
                Note { name: user.name.clone(), login: user.login.clone(), text },
            );
        }
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let temp = self.path.with_extension("toml.tmp");
        fs::write(&temp, toml::to_string_pretty(&self.by_id)?)?;
        fs::rename(temp, &self.path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_notes_and_never_loses_unreadable_ones() {
        let dir = std::env::temp_dir().join(format!("chat-notes-{}", std::process::id()));
        let path = dir.join("notes.toml");
        let user =
            |id: &str, name: &str| User { id: id.into(), login: name.into(), name: name.into() };
        let mut notes = Notes::load(&path).unwrap();
        notes.set(&user("7", "Bob"), "  regular, plays \"bass\" 🎸 ").unwrap();
        notes.set(&user("8", "Eve"), "asks for VIP").unwrap();
        notes.set(&user("", "Nobody"), "who?").unwrap();

        let mut notes = Notes::load(&path).unwrap();
        assert_eq!(notes.get("7"), Some("regular, plays \"bass\" 🎸"));
        let names = |notes: &Notes| notes.people().into_iter().map(|(u, _)| u).collect::<Vec<_>>();
        assert_eq!(names(&notes), [user("7", "Bob"), user("8", "Eve")]);
        assert_eq!(notes.get(""), None);
        notes.set(&user("7", "Bobby"), " ").unwrap();
        notes.set(&user("8", "Eve"), &"å".repeat(MAX_NOTE + 9)).unwrap();
        let notes = Notes::load(&path).unwrap();
        assert_eq!(notes.get("7"), None);
        assert!(notes.all().map(|(id, _)| id).eq(["8"]));
        assert_eq!(notes.get("8").unwrap().chars().count(), MAX_NOTE);

        let old = "[3]\nname = \"Zed\"\ntext = \"x\"\n[4]\nname = \"ボブ\"\ntext = \"y\"\n";
        fs::write(&path, old).unwrap();
        let logins = names(&Notes::load(&path).unwrap()).into_iter().map(|user| user.login);
        assert!(logins.eq(["zed", ""]), "saved without them");

        fs::write(&path, "[8]\nname =").unwrap();
        assert!(Notes::load(&path).unwrap_err().to_string().contains("notes.toml"));
        fs::remove_dir_all(dir).unwrap();
    }
}
