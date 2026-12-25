//! Deterministic fake chat for load testing.

use crate::{Emote, EmoteIndex, Message, Provider, message::User, tokenize};

const WORDS: &[&str] = &[
    "that",
    "was",
    "actually",
    "insane",
    "chat",
    "no",
    "way",
    "he",
    "did",
    "it",
    "again",
    "lol",
    "what",
    "a",
    "play",
    "the",
    "timing",
    "on",
    "this",
    "is",
    "clip",
    "please",
    "someone",
    "first",
    "time",
    "here",
    "hello",
    "from",
    "Sweden",
    "gg",
    "unlucky",
    "streamer",
    "???",
    "@moderator",
    "why",
    "though",
    "absolutely",
    "ridiculous",
    "comeback",
    "å",
    "ñ",
    "日本",
];
const COLORS: &[u32] =
    &[0xff7f50, 0x1e90ff, 0x00d084, 0xda70d6, 0xffd166, 0xff5c7a, 0x7aa2ff, 0x5fd7d7];

/// xorshift64*, so runs are repeatable without a dependency.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    pub fn below(&mut self, n: usize) -> usize {
        ((self.next() >> 33) as usize) % n
    }
}

pub struct FakeChat {
    rng: Rng,
    index: EmoteIndex,
    names: Vec<String>,
    next_id: u64,
}

impl FakeChat {
    pub fn new(seed: u64, emote_count: usize) -> Self {
        let names: Vec<_> = (0..emote_count).map(|i| format!("emote{i}")).collect();
        let mut index = EmoteIndex::default();
        for (i, name) in names.iter().enumerate() {
            index.insert(Emote::new(Provider::SevenTv, &i.to_string(), name, "", ""));
        }
        Self { rng: Rng::new(seed), index, names, next_id: 0 }
    }

    /// Goes through raw text and the real tokenizer, so parsing cost is included.
    pub fn next_message(&mut self) -> Message {
        let rng = &mut self.rng;
        // One in ten messages is emote spam; the rest mix words with emotes.
        let (len, emote_pct) =
            if rng.below(10) == 0 { (6 + rng.below(14), 100) } else { (1 + rng.below(16), 25) };
        let mut raw = String::new();
        for i in 0..len {
            if i > 0 {
                raw.push(' ');
            }
            if !self.names.is_empty() && rng.below(100) < emote_pct {
                raw.push_str(&self.names[rng.below(self.names.len())]);
            } else {
                raw.push_str(WORDS[rng.below(WORDS.len())]);
            }
        }
        let user = rng.below(5000);
        self.next_id += 1;
        let name = format!("viewer_{user}");
        Message {
            id: self.next_id.to_string(),
            user: User { id: user.to_string(), login: name.clone(), name },
            color: COLORS[user % COLORS.len()],
            tokens: tokenize(&raw, &[], |word| self.index.get(word)),
            text: raw,
            at_ms: crate::now_ms(),
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Token;

    #[test]
    fn is_repeatable_and_contains_emotes() {
        let run = || {
            let mut chat = FakeChat::new(42, 50);
            (0..200).map(|_| chat.next_message().tokens).collect::<Vec<_>>()
        };
        let messages = run();
        assert_eq!(messages, run());
        assert!(messages.iter().flatten().any(|t| matches!(t, Token::Emote(_))));
        assert!(messages.iter().all(|m| !m.is_empty()));
    }
}
