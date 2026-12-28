use crate::badges::Badge;
use crate::emotes::{Emote, Provider};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub enum Token {
    /// One or more words separated by single spaces.
    Text(String),
    Link(String),
    /// `@name`, without the `@`.
    Mention(String),
    Emote(Arc<Emote>),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct User {
    pub id: String,
    pub login: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    Chat,
    /// `/me` messages.
    Action,
    /// Subs, raids and other announcements from Twitch.
    Notice,
    /// Written by this app, e.g. "Reconnected".
    Local,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    pub message_id: String,
    pub user: String,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct Message {
    pub id: String,
    pub user: User,
    /// 0xRRGGBB
    pub color: u32,
    pub badges: Vec<Badge>,
    pub text: String,
    pub tokens: Vec<Token>,
    pub at_ms: i64,
    pub kind: Kind,
    /// Announcement text, for [`Kind::Notice`] and [`Kind::Local`].
    pub system: Option<String>,
    pub reply: Option<Reply>,
    pub first_message: bool,
    /// Matches the user's name or one of their keywords.
    pub highlight: bool,
}

impl Message {
    pub fn local(text: impl Into<String>) -> Self {
        Self {
            system: Some(text.into()),
            at_ms: crate::now_ms(),
            kind: Kind::Local,
            ..Default::default()
        }
    }
}

/// A first-party emote as IRC reports it: an id and an inclusive character range.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmoteRange {
    pub id: String,
    pub start: usize,
    pub end: usize,
}

/// Splits raw chat text into text runs, links, mentions and emotes.
pub fn tokenize(
    raw: &str,
    ranges: &[EmoteRange],
    lookup: impl Fn(&str) -> Option<Arc<Emote>>,
) -> Vec<Token> {
    let mut tokens = Vec::new();
    add_tokens(&mut tokens, raw, ranges, lookup);
    tokens
}

fn add_tokens(
    tokens: &mut Vec<Token>,
    raw: &str,
    ranges: &[EmoteRange],
    lookup: impl Fn(&str) -> Option<Arc<Emote>>,
) {
    let mut char_ix = 0;
    for word in raw.split(' ') {
        let start = char_ix;
        char_ix += word.chars().count() + 1;
        if word.is_empty() {
            continue;
        }
        // An effect is just a word without an emote to change.
        let after_emote = matches!(tokens.last(), Some(Token::Emote(_)));
        let token = if let Some(range) = ranges.iter().find(|r| r.start == start) {
            Token::Emote(Arc::new(Emote::twitch(&range.id, word)))
        } else if let Some(emote) = lookup(word).filter(|e| e.effects == 0 || after_emote) {
            Token::Emote(emote)
        } else if word.starts_with("https://") || word.starts_with("http://") {
            Token::Link(word.to_owned())
        } else if let Some(name) = mention(word) {
            Token::Mention(name.to_owned())
        } else {
            if let Some(Token::Text(text)) = tokens.last_mut() {
                text.push(' ');
                text.push_str(word);
                continue;
            }
            Token::Text(word.to_owned())
        };
        tokens.push(token);
    }
}

/// Turns words that are now known emotes into emotes, for messages that
/// arrived before the emote lists. Emotes from providers that are off become
/// words again. Returns whether anything changed.
pub fn apply_emotes(tokens: &mut Vec<Token>, login: &str, index: &crate::EmoteIndex) -> bool {
    let known =
        |t: &Token| matches!(t, Token::Text(s) if s.split(' ').any(|w| index.get(w).is_some()));
    let gone = |t: &Token| matches!(t, Token::Emote(e) if !index.sources.from(e.provider));
    if !tokens.iter().any(|t| known(t) || gone(t)) {
        return false;
    }
    let old = std::mem::take(tokens);
    let find = |word: &str| index.get_for(word, login);
    for token in &old {
        match token {
            Token::Text(text) => add_tokens(tokens, text, &[], find),
            // An effect also goes when the emote before it does.
            Token::Emote(e) if gone(token) || e.effects != 0 => {
                add_tokens(tokens, &e.name, &[], find);
            }
            other => tokens.push(other.clone()),
        }
    }
    *tokens != old
}

fn mention(word: &str) -> Option<&str> {
    let name = word.strip_prefix('@')?;
    let ok = !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_');
    ok.then_some(name)
}

/// Emotes that must be drawn over the one before them.
pub fn is_overlay(token: &Token) -> bool {
    matches!(token, Token::Emote(e) if e.zero_width && e.provider == Provider::SevenTv)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EmoteIndex, settings::Emotes};

    fn index() -> EmoteIndex {
        let mut index = EmoteIndex::default();
        index.insert(Emote::new(Provider::Bttv, "1", "catJAM", "u", "u"));
        index
    }

    #[test]
    fn splits_every_kind_of_token() {
        let index = index();
        let ranges = [EmoteRange { id: "25".into(), start: 11, end: 15 }];
        let tokens = tokenize("å  so good Kappa catJAM catjam @bob https://a.se", &ranges, |w| {
            index.get(w)
        });
        assert_eq!(tokens[0], Token::Text("å so good".into()));
        assert!(matches!(&tokens[1], Token::Emote(e) if e.name == "Kappa" && e.id == "25"));
        assert!(matches!(&tokens[2], Token::Emote(e) if e.provider == Provider::Bttv));
        assert_eq!(tokens[3], Token::Text("catjam".into()), "names are case-sensitive");
        assert_eq!(tokens[4], Token::Mention("bob".into()));
        assert_eq!(tokens[5], Token::Link("https://a.se".into()));
        assert_eq!(tokens.len(), 6);

        // The same text, tokenized before the emote list arrived.
        let mut late = tokenize("hi catJAM there", &[], |_| None);
        assert_eq!(late.len(), 1);
        assert!(apply_emotes(&mut late, "ann", &index) && !apply_emotes(&mut late, "ann", &index));
        assert!(matches!(&late[1], Token::Emote(_)) && late.len() == 3);
    }

    #[test]
    fn emotes_go_and_come_back_with_their_provider() {
        let mut all = index();
        let mut wide = Emote::new(Provider::Ffz, "2", "ffzW", "u", "u");
        wide.effects = 8;
        all.insert(wide);
        let kappa = [EmoteRange { id: "25".into(), start: 0, end: 4 }];
        let before = tokenize("Kappa ffzW hi catJAM ffzW there", &kappa, |w| all.get(w));
        assert_eq!(before.len(), 6);

        let some = |bttv, ffz| all.clone().only_from(Emotes { bttv, ffz, seven_tv: true });
        let mut tokens = before.clone();
        assert!(apply_emotes(&mut tokens, "ann", &some(false, true)));
        assert_eq!(tokens[1..], [before[1].clone(), Token::Text("hi catJAM ffzW there".into())]);
        assert!(apply_emotes(&mut tokens, "ann", &some(false, false)));
        assert_eq!(tokens[1..], [Token::Text("ffzW hi catJAM ffzW there".into())]);
        assert!(!apply_emotes(&mut tokens, "ann", &some(false, false)));
        assert!(apply_emotes(&mut tokens, "ann", &all));
        assert_eq!(tokens, before);
    }

    #[test]
    fn effects_need_an_emote_before_them() {
        let mut index = index();
        let mut wide = Emote::new(Provider::Ffz, "2", "ffzW", "u", "u");
        wide.effects = 8;
        let mut spin = Emote { name: "ffzSpin".into(), effects: 128, ..wide.clone() };
        spin.only_for = Some(Arc::new(["ann".to_owned()].into()));
        index.insert(wide);
        index.insert(spin);
        let text = "ffzW hi ffzW catJAM ffzW ffzSpin ffzW";
        let count = |tokens: &[Token]| {
            tokens.iter().filter(|t| matches!(t, Token::Emote(e) if e.effects != 0)).count()
        };
        let tokens = tokenize(text, &[], |w| index.get_for(w, "ann"));
        assert_eq!(tokens[0], Token::Text("ffzW hi ffzW".into()));
        assert_eq!((tokens.len(), count(&tokens)), (5, 3));
        // It doesn't work for everyone, and stops the ones after it.
        let tokens = tokenize(text, &[], |w| index.get_for(w, "bob"));
        assert_eq!(count(&tokens), 1);
        assert_eq!(tokens[3], Token::Text("ffzSpin ffzW".into()));

        // The emote was there before the effects were known.
        let emote = Token::Emote(Arc::new(Emote::twitch("25", "Kappa")));
        let mut late = vec![emote, Token::Text("ffzW hi ffzW".into())];
        assert!(apply_emotes(&mut late, "ann", &index));
        assert_eq!((late.len(), count(&late)), (3, 1));
        assert!(!apply_emotes(&mut late, "ann", &index), "nothing is left to change");
    }
}
