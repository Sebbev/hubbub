//! What `/name` does in the composer: the built-in commands, and the user's own.

use std::collections::BTreeMap;

pub struct BuiltIn {
    pub name: &'static str,
    /// What to write after it, and what it does.
    pub usage: &'static str,
    pub hint: &'static str,
    pub who: Who,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    Anyone,
    /// Only where the user moderates.
    Moderator,
    /// Only in the user's own chat.
    Streamer,
}

const fn all(name: &'static str, usage: &'static str, hint: &'static str) -> BuiltIn {
    BuiltIn { name, usage, hint, who: Who::Anyone }
}

/// Only works in the user's own chat, with streamer tools.
const fn own(name: &'static str, usage: &'static str, hint: &'static str) -> BuiltIn {
    BuiltIn { name, usage, hint, who: Who::Streamer }
}

const fn mods(name: &'static str, usage: &'static str, hint: &'static str) -> BuiltIn {
    BuiltIn { name, usage, hint, who: Who::Moderator }
}

pub const BUILT_IN: &[BuiltIn] = &[
    all("clip", "", "Clip the last half minute"),
    own("commercial", "30s", "Run an ad"),
    all("hide", "name", "Hide someone's messages"),
    all("me", "text", "Write about yourself"),
    own("raid", "name", "Raid someone"),
    own("shoutout", "name", "Give a shoutout"),
    own("unraid", "", "Cancel the raid"),
    all("r", "text", "Answer the last whisper"),
    all("unhide", "name", "Show their messages again"),
    all("uptime", "", "How long the stream has been live"),
    all("user", "name", "Show who someone is"),
    all("w", "name text", "Whisper to someone"),
    mods("ban", "name reason", "Ban"),
    mods("emoteonly", "", "Only emotes"),
    mods("emoteonlyoff", "", "Anything goes again"),
    mods("followers", "10m", "Only followers, for at least this long"),
    mods("followersoff", "", "Everyone may write again"),
    mods("slow", "30s", "Wait between messages"),
    mods("slowoff", "", "No more waiting"),
    mods("subscribers", "", "Only subscribers"),
    mods("subscribersoff", "", "Everyone may write again"),
    mods("timeout", "name 10m reason", "Time out"),
    mods("unban", "name", "End a ban"),
    mods("uniquechat", "", "No repeated messages"),
    mods("uniquechatoff", "", "Repeats are fine again"),
    mods("untimeout", "name", "End a timeout"),
];

/// How a name is stored, or why it can't be used.
pub fn valid_name(name: &str) -> Result<String, String> {
    let name = name.trim().trim_start_matches('/').to_lowercase();
    if name.is_empty() || name.contains(char::is_whitespace) {
        return Err("Give it a name of one word, such as hello".into());
    }
    if BUILT_IN.iter().any(|b| b.name == name) {
        return Err(format!("/{name} already does something"));
    }
    Ok(name)
}

/// What to do instead of `text` when it starts with one of the user's own
/// commands. In them, {1} is the first word written after the name, {1+} that
/// and everything after it, {channel} the chat, and {me} the user.
pub fn expand(
    text: &str,
    own: &BTreeMap<String, String>,
    channel: &str,
    me: &str,
) -> Result<String, String> {
    let Some(rest) = text.strip_prefix('/') else { return Ok(text.into()) };
    let mut words = rest.split_whitespace();
    let name = words.next().unwrap_or_default().to_lowercase();
    let Some(template) = own.get(&name).filter(|_| valid_name(&name).is_ok()) else {
        return Ok(text.into());
    };
    let words: Vec<_> = words.collect();
    let (mut out, mut left, mut used) = (String::new(), template.as_str(), false);
    while let Some(open) = left.find('{') {
        out.push_str(&left[..open]);
        left = &left[open..];
        let Some(close) = left.find('}') else { break };
        let key = &left[1..close];
        let number = |text: &str| text.parse::<usize>().ok().filter(|n| *n > 0);
        let (nth, on) = match key.strip_suffix('+') {
            Some(key) => (number(key), true),
            None => (number(key), false),
        };
        match (key, nth) {
            ("channel", _) => out.push_str(channel),
            ("me", _) => out.push_str(me),
            (_, Some(n)) => {
                used = true;
                let word = words.get(n - 1).ok_or_else(|| {
                    format!("/{name} needs {n} word{} after it", if n == 1 { "" } else { "s" })
                })?;
                out.push_str(&if on { words[n - 1..].join(" ") } else { (*word).to_owned() });
            }
            // Something else in braces is just text.
            _ => out.push_str(&left[..=close]),
        }
        left = &left[close + 1..];
    }
    out.push_str(left);
    // Never lose what was written after a command that has no place for it.
    if !used && !words.is_empty() {
        out = format!("{out} {}", words.join(" "));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_commands_fill_in_what_was_written() {
        let own: BTreeMap<_, _> = [
            ("hello", "Welcome to {channel}!"),
            ("so", "Go follow {1}, {2+} {smile}"),
            ("nap", "/timeout {1} 10m sleepy"),
            ("ban", "never used"),
        ]
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .into();
        let run = |text: &str| expand(text, &own, "ann", "me");
        for (text, expected) in [
            ("hi /hello", "hi /hello"),
            ("/hello", "Welcome to ann!"),
            ("/HELLO bob", "Welcome to ann! bob"),
            ("/so bob a great guy", "Go follow bob, a great guy {smile}"),
            ("/nap eve", "/timeout eve 10m sleepy"),
            ("/ban eve", "/ban eve"),
            ("/other", "/other"),
        ] {
            assert_eq!(run(text).unwrap(), expected);
        }
        assert_eq!(run("/so bob").unwrap_err(), "/so needs 2 words after it");
        assert_eq!(valid_name(" /Hello ").unwrap(), "hello");
        assert!(valid_name("a b").is_err() && valid_name("/ban").is_err());
    }
}
