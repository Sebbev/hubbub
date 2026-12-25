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

    /// Whole sentences, or nothing if anyone can write anything.
    pub fn describe(&self) -> String {
        let mut rules = Vec::new();
        match self.followers {
            Some(0) => rules.push("Only followers can write here.".into()),
            Some(m) => {
                rules.push(format!("Only people who have followed for {} can write here.", span(m)))
            }
            None => {}
        }
        if self.subscribers {
            rules.push("Only subscribers can write here.".into());
        }
        if self.emotes {
            rules.push("Only emotes are allowed.".into());
        }
        if self.unique {
            rules.push("Messages can't repeat earlier ones.".into());
        }
        if self.slow > 0 {
            rules.push(format!("Slow mode: one message every {} seconds.", self.slow));
        }
        rules.join(" ")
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
            rules.describe()
        };
        let all = "emote-only=0;followers-only=1440;r9k=0;room-id=1;slow=0;subs-only=0";
        let day = "Only people who have followed for 1 day can write here.";
        assert_eq!(hear(all), day);
        assert_eq!(
            hear("room-id=1;slow=30"),
            format!("{day} Slow mode: one message every 30 seconds.")
        );
        assert_eq!(hear("slow=0"), day);
        assert_eq!(hear("followers-only=0"), "Only followers can write here.");
        assert_eq!(hear("followers-only=-1"), "");
        assert_eq!(hear("subs-only=1"), "Only subscribers can write here.");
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
