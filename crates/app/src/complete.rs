//! Suggestions while typing: `:name` for emotes, `@name` for people, Tab for both.

use chat_core::{Emote, message::User};
use std::{collections::HashSet, ops::Range, sync::Arc};

#[derive(Clone, Debug, PartialEq)]
pub enum Suggestion {
    Emote(Arc<Emote>),
    Person(String),
}

impl Suggestion {
    pub fn insert(&self) -> String {
        match self {
            Self::Emote(emote) => format!("{} ", emote.name),
            Self::Person(name) => format!("@{name} "),
        }
    }
}

const LIMIT: usize = 8;

/// `asked` is true when the user pressed Tab rather than just typing.
pub fn suggest<'a>(
    text: &str,
    cursor: usize,
    asked: bool,
    emotes: impl Iterator<Item = &'a Arc<Emote>>,
    people: impl Iterator<Item = &'a User>,
) -> Option<(Range<usize>, Vec<Suggestion>)> {
    let before = text.get(..cursor)?;
    let start = before
        .rfind(char::is_whitespace)
        .map_or(0, |i| i + before[i..].chars().next().map_or(1, char::len_utf8));
    let word = &before[start..];
    let (want_emotes, want_people, needle) = if let Some(rest) = word.strip_prefix(':') {
        (rest.chars().count() >= 2 || asked, false, rest)
    } else if let Some(rest) = word.strip_prefix('@') {
        (false, !rest.is_empty(), rest)
    } else {
        (asked, asked, word)
    };
    if needle.is_empty() || !(want_emotes || want_people) {
        return None;
    }
    let needle = needle.to_lowercase();
    let mut found = Vec::new();
    if want_emotes {
        let mut seen = HashSet::new();
        for emote in emotes {
            let name = emote.name.to_lowercase();
            let Some(at) = name.find(&needle) else { continue };
            // Exact spelling, then what starts with it, then the shortest.
            let rank = (at != 0, name.len(), emote.name.clone());
            if seen.insert(emote.name.as_str()) {
                found.push((rank, Suggestion::Emote(emote.clone())));
            }
        }
    }
    if want_people {
        for user in people {
            if user.login.starts_with(&needle) || user.name.to_lowercase().starts_with(&needle) {
                let rank = (want_emotes, user.name.len(), user.name.clone());
                found.push((rank, Suggestion::Person(user.name.clone())));
            }
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found.truncate(LIMIT);
    let found: Vec<_> = found.into_iter().map(|(_, s)| s).collect();
    (!found.is_empty()).then_some((start..cursor, found))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chat_core::Provider;

    fn run(text: &str, asked: bool) -> Option<(Range<usize>, Vec<String>)> {
        let emotes: Vec<_> = ["catJAM", "Cat", "bobcat", "KEKW"]
            .map(|n| Arc::new(Emote::new(Provider::Bttv, n, n, "", "")))
            .into();
        let people = ["cathy", "Bob"].map(|n| User {
            id: "1".into(),
            login: n.to_lowercase(),
            name: n.into(),
        });
        suggest(text, text.len(), asked, emotes.iter(), people.iter())
            .map(|(r, s)| (r, s.iter().map(|s| s.insert().trim().to_owned()).collect()))
    }

    #[test]
    fn suggests_the_right_things() {
        assert_eq!(
            run("hey :ca", false).unwrap(),
            (4..7, vec!["Cat".into(), "catJAM".into(), "bobcat".into()])
        );
        assert_eq!(run("åh @bo", false).unwrap(), (4..7, vec!["@Bob".into()]));
        assert_eq!(run("cat", false), None, "plain words wait for Tab");
        assert_eq!(run("cat", true).unwrap().1.len(), 4);
        assert_eq!(run(":c", false), None);
        assert_eq!(run("hello ", true), None);
        assert_eq!(run(":zzz", true), None);
    }
}
