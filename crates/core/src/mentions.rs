//! Decides which messages are about the user.

use crate::{
    message::Message,
    settings::{Hide, Notify},
};
use std::collections::HashSet;

/// Whole-word, case-insensitive match for the user's names and keywords.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Matcher {
    needles: Vec<String>,
}

impl Matcher {
    pub fn new(signed_in_as: Option<&str>, notify: &Notify) -> Self {
        Self::words(signed_in_as.into_iter().chain(notify.keywords.iter().map(String::as_str)))
    }

    fn words<'a>(words: impl Iterator<Item = &'a str>) -> Self {
        let needles = words
            .map(|n| n.trim().trim_start_matches('@').to_lowercase())
            .filter(|n| !n.is_empty())
            .collect();
        Self { needles }
    }

    pub fn matches(&self, text: &str) -> bool {
        if self.needles.is_empty() {
            return false;
        }
        let text = text.to_lowercase();
        self.needles.iter().any(|needle| {
            text.match_indices(needle.as_str()).any(|(at, _)| {
                let before = text[..at].chars().next_back();
                let after = text[at + needle.len()..].chars().next();
                !before.is_some_and(is_word) && !after.is_some_and(is_word)
            })
        })
    }
}

/// Which messages the user doesn't want to see.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hidden {
    users: HashSet<String>,
    words: Matcher,
    me: Option<String>,
}

impl Hidden {
    pub fn new(hide: &Hide, signed_in_as: Option<&str>) -> Self {
        Self {
            users: hide.users.iter().cloned().collect(),
            words: Matcher::words(hide.words.iter().map(String::as_str)),
            me: signed_in_as.map(Into::into),
        }
    }

    /// Never the user's own messages, nor what the app itself writes.
    pub fn covers(&self, message: &Message) -> bool {
        self.covers_text(&message.user.login, &message.text)
    }

    pub fn covers_text(&self, login: &str, text: &str) -> bool {
        !login.is_empty()
            && self.me.as_deref() != Some(login)
            && (self.users.contains(login) || self.words.matches(text))
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// `from` and `to` are minutes after midnight; the range may cross midnight.
pub fn in_quiet_hours(now: u32, from: u32, to: u32) -> bool {
    if from <= to { (from..to).contains(&now) } else { now >= from || now < to }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_whole_words_only() {
        let notify = Notify { keywords: vec!["giveaway".into(), " ".into()], ..Default::default() };
        let m = Matcher::new(Some("Bob"), &notify);
        assert!(m.matches("hey @bob!") && m.matches("BOB, hi") && m.matches("a Giveaway?"));
        assert!(!m.matches("bobby") && !m.matches("bob_2") && !m.matches("ebob"));
        assert!(!Matcher::new(None, &Notify::default()).matches("anything"));
    }

    #[test]
    fn hides_users_and_words_but_never_me() {
        let hide =
            Hide { users: vec!["bot".into()], words: vec!["!drop".into(), "free gift".into()] };
        let hidden = Hidden::new(&hide, Some("me"));
        assert!(
            hidden.covers_text("bot", "hi") && hidden.covers_text("ann", "get a FREE gift now")
        );
        assert!(hidden.covers_text("ann", "!drop me") && !hidden.covers_text("ann", "!dropped"));
        assert!(!hidden.covers_text("me", "!drop") && !hidden.covers(&Message::local("!drop")));
        assert!(!Hidden::default().covers_text("bot", "hi"));
    }

    #[test]
    fn quiet_hours_cross_midnight() {
        let (from, to) = (22 * 60, 7 * 60);
        assert!(in_quiet_hours(23 * 60, from, to) && in_quiet_hours(0, from, to));
        assert!(!in_quiet_hours(12 * 60, from, to));
        assert!(!in_quiet_hours(5, 5, 5), "an empty range is never quiet");
    }
}
