//! Reads chat over Twitch IRC. The connection is anonymous, so chats work
//! before the user has signed in.

use crate::badges::Badge;
use crate::message::{EmoteRange, Kind, Message, Reply, User};
use futures_util::{SinkExt, StreamExt};
use std::{collections::BTreeSet, sync::Arc, time::Duration};
use tokio::{
    sync::{Notify, mpsc, watch},
    time::{Instant, interval, sleep, sleep_until, timeout},
};
use tokio_tungstenite::tungstenite::Message as Ws;

/// One raw IRC line, split into its parts.
#[derive(Debug, Default, PartialEq)]
pub struct Line {
    tags: Vec<(String, String)>,
    nick: String,
    pub command: String,
    params: Vec<String>,
}

impl Line {
    pub fn parse(raw: &str) -> Option<Self> {
        let mut rest = raw.trim_end_matches(['\r', '\n']);
        let mut line = Self::default();
        if let Some(tagged) = rest.strip_prefix('@') {
            let (tags, after) = tagged.split_once(' ')?;
            line.tags = tags
                .split(';')
                .map(|tag| tag.split_once('=').unwrap_or((tag, "")))
                .map(|(k, v)| (k.to_owned(), unescape(v)))
                .collect();
            rest = after;
        }
        if let Some(prefixed) = rest.strip_prefix(':') {
            let (prefix, after) = prefixed.split_once(' ')?;
            line.nick = prefix.split('!').next().unwrap_or_default().to_owned();
            rest = after;
        }
        let (head, trailing) = match rest.split_once(" :") {
            Some((head, trailing)) => (head, Some(trailing)),
            None => (rest, None),
        };
        let mut words = head.split_whitespace().map(str::to_owned);
        line.command = words.next()?;
        line.params = words.chain(trailing.map(str::to_owned)).collect();
        Some(line)
    }

    pub fn tag(&self, name: &str) -> Option<&str> {
        self.tags.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str()).filter(|v| !v.is_empty())
    }

    pub fn channel(&self) -> Option<&str> {
        self.params.first()?.strip_prefix('#')
    }

    pub fn text(&self) -> &str {
        self.params.get(1).map_or("", String::as_str)
    }

    fn millis(&self) -> i64 {
        self.tag("tmi-sent-ts").and_then(|t| t.parse().ok()).unwrap_or_else(crate::now_ms)
    }

    /// First-party emotes, as character ranges into the text.
    pub fn emote_ranges(&self) -> Vec<EmoteRange> {
        let mut ranges = Vec::new();
        for group in self.tag("emotes").unwrap_or_default().split('/') {
            let Some((id, spans)) = group.split_once(':') else { continue };
            for span in spans.split(',') {
                if let Some((a, b)) = span.split_once('-')
                    && let (Ok(start), Ok(end)) = (a.parse(), b.parse())
                {
                    ranges.push(EmoteRange { id: id.to_owned(), start, end });
                }
            }
        }
        ranges
    }

    /// Builds the message for PRIVMSG and USERNOTICE; tokens are filled in later.
    pub fn to_message(&self) -> Message {
        let login = self.tag("login").unwrap_or(&self.nick).to_owned();
        let mut text = self.text();
        let mut kind = Kind::Chat;
        if self.command == "USERNOTICE" {
            kind = Kind::Notice;
        } else if let Some(action) =
            text.strip_prefix("\u{1}ACTION ").and_then(|t| t.strip_suffix('\u{1}'))
        {
            text = action;
            kind = Kind::Action;
        }
        let badges = self.tag("badges").unwrap_or_default();
        let badges =
            badges.split(',').filter(|b| !b.is_empty()).map(|b| Badge(b.to_owned())).collect();
        Message {
            id: self.tag("id").unwrap_or_default().to_owned(),
            user: User {
                id: self.tag("user-id").unwrap_or_default().to_owned(),
                name: self.tag("display-name").unwrap_or(&login).to_owned(),
                login,
            },
            color: self
                .tag("color")
                .and_then(|c| u32::from_str_radix(c.trim_start_matches('#'), 16).ok())
                .unwrap_or_else(|| default_color(self.tag("user-id").unwrap_or(&self.nick))),
            badges,
            text: text.to_owned(),
            at_ms: self.millis(),
            kind,
            system: self.tag("system-msg").map(str::to_owned),
            reply: self.tag("reply-parent-msg-id").map(|id| Reply {
                message_id: id.to_owned(),
                user: self.tag("reply-parent-display-name").unwrap_or_default().to_owned(),
                text: self.tag("reply-parent-msg-body").unwrap_or_default().to_owned(),
            }),
            first_message: self.tag("first-msg") == Some("1"),
            ..Default::default()
        }
    }
}

fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some(':') => out.push(';'),
                Some('s') => out.push(' '),
                Some('r') => out.push('\r'),
                Some('n') => out.push('\n'),
                Some(other) => out.push(other),
                None => {}
            },
            c => out.push(c),
        }
    }
    out
}

/// People who never picked a color get a stable one.
pub(crate) fn default_color(seed: &str) -> u32 {
    const COLORS: [u32; 10] = [
        0xff5c5c, 0x5c8dff, 0x3fbf6f, 0xd46a3a, 0x9acd32, 0xff7f50, 0x2e9e8f, 0xdaa520, 0xda70d6,
        0x5f9ea0,
    ];
    let sum = seed.bytes().fold(0usize, |a, b| a.wrapping_mul(31).wrapping_add(b as usize));
    COLORS[sum % COLORS.len()]
}

#[derive(Debug)]
pub enum IrcEvent {
    Connected { again: bool },
    Disconnected,
    Line(Box<Line>),
}

/// Twitch allows 20 joins per 10 seconds; stay just below it.
const JOINS_PER_WINDOW: usize = 18;
const JOIN_WINDOW: Duration = Duration::from_millis(10_500);

/// Comes back in the answer to our question.
const CHECK: &str = "check";
/// How long the other end has to answer when asked whether it is still there.
const ANSWER_TIME: Duration = Duration::from_secs(2);

/// The connection was dead, or not worth waiting for, when `check` asked.
#[derive(Debug)]
struct NoAnswer;

impl std::fmt::Display for NoAnswer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("no answer")
    }
}

impl std::error::Error for NoAnswer {}

/// Keeps one connection alive and joined to whatever `wanted` holds. `check` makes
/// it find out right away whether the connection still works.
pub async fn run(
    url: String,
    mut wanted: watch::Receiver<BTreeSet<String>>,
    check: Arc<Notify>,
    events: mpsc::UnboundedSender<IrcEvent>,
) {
    let mut again = false;
    let mut backoff = Duration::from_secs(1);
    let mut join_budget = JoinBudget::default();
    loop {
        if wanted.borrow().is_empty() && wanted.changed().await.is_err() {
            return;
        }
        let started = Instant::now();
        let ended = session(&url, &mut wanted, &check, &events, &mut again, &mut join_budget).await;
        if events.is_closed() || wanted.has_changed().is_err() {
            return;
        }
        let _ = events.send(IrcEvent::Disconnected);
        if ended.is_err_and(|e| e.is::<NoAnswer>()) {
            backoff = Duration::from_secs(1);
            continue;
        }
        if started.elapsed() > Duration::from_secs(60) {
            backoff = Duration::from_secs(1);
        }
        tokio::select! {
            _ = sleep(backoff) => backoff = (backoff * 2).min(Duration::from_secs(60)),
            _ = check.notified() => backoff = Duration::from_secs(1),
        }
    }
}

/// Survives reconnects, because Twitch counts joins per user, not per connection.
#[derive(Default)]
struct JoinBudget(std::collections::VecDeque<Instant>);

impl JoinBudget {
    fn take(&mut self, max: usize) -> usize {
        let now = Instant::now();
        while self.0.front().is_some_and(|t| now - *t > JOIN_WINDOW) {
            self.0.pop_front();
        }
        let n = max.min(JOINS_PER_WINDOW - self.0.len());
        self.0.extend(std::iter::repeat_n(now, n));
        n
    }
}

async fn session(
    url: &str,
    wanted: &mut watch::Receiver<BTreeSet<String>>,
    check: &Notify,
    events: &mpsc::UnboundedSender<IrcEvent>,
    again: &mut bool,
    budget: &mut JoinBudget,
) -> anyhow::Result<()> {
    let connect = tokio_tungstenite::connect_async(url);
    let (socket, _) = tokio::select! {
        done = timeout(Duration::from_secs(15), connect) => done??,
        // It may have started on a network that is gone.
        _ = check.notified() => return Err(NoAnswer.into()),
    };
    let (mut write, mut read) = socket.split();
    write.send(Ws::text("CAP REQ :twitch.tv/tags twitch.tv/commands")).await?;
    write.send(Ws::text(format!("NICK justinfan{}", rand::random_range(10_000..99_999)))).await?;

    let mut joined = BTreeSet::new();
    let mut ready = false;
    let mut last_read = Instant::now();
    let mut answer_by = None;
    let mut tick = interval(Duration::from_millis(500));
    let mut ping = interval(Duration::from_secs(60));
    loop {
        tokio::select! {
            frame = read.next() => {
                last_read = Instant::now();
                let Ws::Text(text) = frame.ok_or_else(|| anyhow::anyhow!("closed"))?? else { continue };
                for raw in text.lines() {
                    let Some(line) = Line::parse(raw) else { continue };
                    match line.command.as_str() {
                        "PING" => write.send(Ws::text("PONG :tmi.twitch.tv")).await?,
                        // Anything else could have come before the connection died.
                        "PONG" if line.text() == CHECK => answer_by = None,
                        "RECONNECT" => return Ok(()),
                        "001" => {
                            ready = true;
                            events.send(IrcEvent::Connected { again: *again })?;
                            *again = true;
                        }
                        _ => events.send(IrcEvent::Line(Box::new(line)))?,
                    }
                }
            }
            _ = tick.tick(), if ready => {
                let want = wanted.borrow_and_update().clone();
                let parts: Vec<_> = joined.difference(&want).cloned().collect();
                for channel in parts {
                    write.send(Ws::text(format!("PART #{channel}"))).await?;
                    joined.remove(&channel);
                }
                let missing: Vec<_> = want.difference(&joined).cloned().collect();
                let n = budget.take(missing.len());
                if n > 0 {
                    let list: Vec<_> = missing[..n].iter().map(|c| format!("#{c}")).collect();
                    write.send(Ws::text(format!("JOIN {}", list.join(",")))).await?;
                    joined.extend(missing.into_iter().take(n));
                }
            }
            _ = check.notified() => {
                write.send(Ws::text(format!("PING :{CHECK}"))).await?;
                answer_by = answer_by.or(Some(Instant::now() + ANSWER_TIME));
            }
            _ = sleep_until(answer_by.unwrap_or(last_read)), if answer_by.is_some() => {
                return Err(NoAnswer.into());
            }
            _ = ping.tick() => {
                if last_read.elapsed() > Duration::from_secs(130) {
                    anyhow::bail!("connection went quiet");
                }
                write.send(Ws::text("PING :keepalive")).await?;
            }
        }
        if wanted.has_changed().is_err() {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_chat_message() {
        let raw = "@badges=moderator/1,subscriber/12;color=#1E90FF;display-name=Bob;emotes=25:0-4,6-10/1902:12-16;first-msg=0;id=abc;reply-parent-msg-id=p1;reply-parent-display-name=Ann;reply-parent-msg-body=hi\\sthere\\:;room-id=1;tmi-sent-ts=1700000000123;user-id=42 :bob!bob@bob.tmi.twitch.tv PRIVMSG #ann :Kappa Kappa Keepo : ok\r\n";
        let line = Line::parse(raw).unwrap();
        assert_eq!((line.command.as_str(), line.channel()), ("PRIVMSG", Some("ann")));
        assert_eq!(line.text(), "Kappa Kappa Keepo : ok");
        assert_eq!(line.emote_ranges().len(), 3);
        let m = line.to_message();
        assert_eq!(
            (m.user.login.as_str(), m.user.name.as_str(), m.color),
            ("bob", "Bob", 0x1e90ff)
        );
        assert_eq!(m.badges, [Badge("moderator/1".into()), Badge("subscriber/12".into())]);
        assert_eq!(m.reply.unwrap().text, "hi there;");
        assert_eq!(m.at_ms, 1700000000123);
    }

    #[test]
    fn parses_actions_notices_and_bare_lines() {
        let action = Line::parse(":a!a@a PRIVMSG #b :\u{1}ACTION waves\u{1}").unwrap().to_message();
        assert_eq!((action.kind, action.text.as_str()), (Kind::Action, "waves"));
        let sub =
            Line::parse("@login=eve;system-msg=eve\\ssubscribed. :tmi.twitch.tv USERNOTICE #b")
                .unwrap()
                .to_message();
        assert_eq!((sub.kind, sub.system.as_deref()), (Kind::Notice, Some("eve subscribed.")));
        assert_eq!(sub.user.login, "eve");
        assert_eq!(Line::parse("PING :tmi.twitch.tv").unwrap().command, "PING");
        assert!(Line::parse("").is_none());
    }

    #[test]
    fn join_budget_respects_the_window() {
        let mut budget = JoinBudget::default();
        assert_eq!(budget.take(5), 5);
        assert_eq!(budget.take(50), JOINS_PER_WINDOW - 5);
        assert_eq!(budget.take(50), 0);
    }
}
