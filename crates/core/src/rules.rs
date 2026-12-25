//! Who may write in a chat right now, and what. Twitch's own answer to a
//! message it turned down doesn't always say.

use crate::irc::Line;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    /// Minutes someone must have followed for; 0 is any follower.
    followers: Option<u32>,
    subscribers: bool,
    emotes: bool,
    unique: bool,
    /// Seconds between messages from the same person.
    slow: u32,
}

impl Rules {
    /// Twitch sends every rule on joining, and later only the one that changed.
    pub fn update(&mut self, line: &Line) {
        let number = |tag| line.tag(tag).and_then(|v| v.parse::<i64>().ok());
        if let Some(minutes) = number("followers-only") {
            self.followers = u32::try_from(minutes).ok();
        }
        if let Some(seconds) = number("slow") {
            self.slow = u32::try_from(seconds).unwrap_or(0);
        }
        for (tag, rule) in [
            ("subs-only", &mut self.subscribers),
            ("emote-only", &mut self.emotes),
            ("r9k", &mut self.unique),
        ] {
            if let Some(on) = number(tag) {
                *rule = on != 0;
            }
        }
    }

    /// What to tell someone whose message Twitch turned down. Twitch's own words
    /// can be vague, but a rule is only named if the code is about that rule:
    /// having rules doesn't mean they were the reason.
    pub fn explain(&self, code: &str, message: &str) -> String {
        let about = |words: &[&str]| words.iter().any(|w| code.contains(w));
        let more = if about(&["rejected"]) {
            Some("It was held back by a filter, or for the moderators to check.".to_owned())
        } else if about(&["follow"]) {
            self.followers.map(|minutes| match minutes {
                0 => "Only followers can write here.".into(),
                m => format!("Only people who have followed for {} can write here.", span(m)),
            })
        } else if about(&["subs"]) {
            self.subscribers.then(|| "Only subscribers can write here.".into())
        } else if about(&["emote"]) {
            self.emotes.then(|| "Only emotes are allowed.".into())
        } else if about(&["r9k", "unique"]) {
            self.unique.then(|| "Messages can't repeat earlier ones.".into())
        } else if about(&["slow"]) {
            (self.slow > 0).then(|| format!("One message every {} seconds.", self.slow))
        } else {
            None
        };
        let code = if code.is_empty() { String::new() } else { format!("({code})") };
        let parts = [message.to_owned(), more.unwrap_or_default(), code];
        parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ")
    }
}

fn span(minutes: u32) -> String {
    let (n, unit) = match minutes {
        m if m % 1440 == 0 => (m / 1440, "day"),
        m if m % 60 == 0 => (m / 60, "hour"),
        m => (m, "minute"),
    };
    format!("{n} {unit}{}", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_changes_one_at_a_time() {
        let mut rules = Rules::default();
        let mut hear = |tags: &str| {
            rules.update(&Line::parse(&format!("@{tags} :tmi.twitch.tv ROOMSTATE #a")).unwrap());
            rules.clone()
        };
        let first = hear("emote-only=0;followers-only=1440;r9k=0;room-id=1;slow=0;subs-only=0");
        assert_eq!(first, Rules { followers: Some(1440), ..Rules::default() });
        assert_eq!(hear("room-id=1;slow=30"), Rules { slow: 30, ..first.clone() });
        assert_eq!(hear("slow=0"), first);
        assert_eq!(hear("followers-only=0").followers, Some(0));
        assert_eq!(hear("followers-only=-1"), Rules::default());
        assert!(hear("subs-only=1").subscribers);
    }

    #[test]
    fn only_names_the_rule_that_was_the_reason() {
        let rules = Rules { followers: Some(1440), slow: 30, ..Rules::default() };
        assert_eq!(
            rules.explain("followers_only_mode", "No."),
            "No. Only people who have followed for 1 day can write here. (followers_only_mode)"
        );
        assert_eq!(
            rules.explain("msg_slowmode", "No."),
            "No. One message every 30 seconds. (msg_slowmode)"
        );
        let rejected = rules.explain("msg_rejected", "Try again later.");
        assert!(rejected.contains("held back") && !rejected.contains("followed"), "{rejected}");
        assert_eq!(rules.explain("msg_duplicate", "Too similar."), "Too similar. (msg_duplicate)");
        assert_eq!(rules.explain("msg_subsonly", "No."), "No. (msg_subsonly)");
        assert_eq!(rules.explain("", "No."), "No.");
    }

    #[test]
    fn spans() {
        for (minutes, text) in
            [(1, "1 minute"), (90, "90 minutes"), (120, "2 hours"), (10_080, "7 days")]
        {
            assert_eq!(span(minutes), text);
        }
    }
}
