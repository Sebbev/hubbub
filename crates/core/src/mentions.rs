//! Decides which messages are about the user.

use crate::settings::Notify;

/// Whole-word, case-insensitive match for the user's names and keywords.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Matcher {
    needles: Vec<String>,
}

impl Matcher {
    pub fn new(signed_in_as: Option<&str>, notify: &Notify) -> Self {
        let needles = signed_in_as
            .into_iter()
            .chain(notify.keywords.iter().map(String::as_str))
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
    fn quiet_hours_cross_midnight() {
        let (from, to) = (22 * 60, 7 * 60);
        assert!(in_quiet_hours(23 * 60, from, to) && in_quiet_hours(0, from, to));
        assert!(!in_quiet_hours(12 * 60, from, to));
        assert!(!in_quiet_hours(5, 5, 5), "an empty range is never quiet");
    }
}
