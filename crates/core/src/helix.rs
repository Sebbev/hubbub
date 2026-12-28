//! The parts of the Twitch API the app uses.

use crate::{
    Emote, EmoteSet,
    auth::{FOLLOWERS, Session},
    badges::BadgeIndex,
    rules::Rules,
    vote::{Ending, NewVote, Vote, VoteKind},
};
use anyhow::{Result, bail};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use std::{collections::HashSet, sync::Arc};

#[derive(Clone)]
pub struct Helix {
    http: reqwest::Client,
    base: String,
    pub session: Arc<Session>,
}

/// A rule for who may write in a chat; `None` or `false` turns it off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatMode {
    /// Seconds between messages.
    Slow(Option<u32>),
    /// Minutes someone must have followed.
    Followers(Option<u32>),
    Subscribers(bool),
    Emotes(bool),
    Unique(bool),
}

impl ChatMode {
    fn body(self) -> Value {
        match self {
            Self::Slow(Some(wait)) => json!({"slow_mode": true, "slow_mode_wait_time": wait}),
            Self::Slow(None) => json!({"slow_mode": false}),
            Self::Followers(Some(minutes)) => {
                json!({"follower_mode": true, "follower_mode_duration": minutes})
            }
            Self::Followers(None) => json!({"follower_mode": false}),
            Self::Subscribers(on) => json!({"subscriber_mode": on}),
            Self::Emotes(on) => json!({"emote_mode": on}),
            Self::Unique(on) => json!({"unique_chat_mode": on}),
        }
    }
}

/// The rules in a chat right now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modes {
    pub slow: Option<u32>,
    pub followers: Option<u32>,
    pub subscribers: bool,
    pub emotes: bool,
    pub unique: bool,
}

impl Modes {
    pub fn set(&mut self, mode: ChatMode) {
        match mode {
            ChatMode::Slow(wait) => self.slow = wait,
            ChatMode::Followers(minutes) => self.followers = minutes,
            ChatMode::Subscribers(on) => self.subscribers = on,
            ChatMode::Emotes(on) => self.emotes = on,
            ChatMode::Unique(on) => self.unique = on,
        }
    }

    fn parse(value: &Value) -> Self {
        let on = |key: &str| value[key] == true;
        let number = |key: &str, value: &Value| {
            on(key).then(|| value.as_u64().and_then(|n| n.try_into().ok()).unwrap_or(0))
        };
        Self {
            slow: number("slow_mode", &value["slow_mode_wait_time"]),
            followers: number("follower_mode", &value["follower_mode_duration"]),
            subscribers: on("subscriber_mode"),
            emotes: on("emote_mode"),
            unique: on("unique_chat_mode"),
        }
    }
}

/// A game, or something like "Just Chatting". Both are empty for none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Category {
    pub id: String,
    pub name: String,
}

/// The user's own channel.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MyStream {
    pub title: String,
    pub category: Category,
    pub on_air: Option<OnAir>,
    pub modes: Modes,
    /// Only while live, for channels that can have ads.
    pub ads: Option<Ads>,
    /// The latest poll and prediction, also when they are over. None if the
    /// channel can't have any.
    pub votes: Option<Vec<Vote>>,
}

/// Times are in seconds since 1970, and 0 when there is none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ads {
    pub next_at: i64,
    /// How many seconds the next break takes.
    pub length: u32,
    /// How many times the next one can still be put off.
    pub snoozes: u32,
}

/// What a streamer does during a stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShowAction {
    /// How many seconds.
    Ad(u32),
    /// Puts the next ad off by five minutes.
    SnoozeAd,
    /// These two take a login.
    Raid(String),
    Shoutout(String),
    CancelRaid,
    StartVote(NewVote),
    EndVote {
        id: String,
        how: Ending,
    },
}

/// How a [`ShowAction`] went.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    /// Whom it was about, as they write it.
    pub name: String,
    /// How long the ad break is.
    pub seconds: u32,
    /// How many seconds until another ad can run.
    pub again: u32,
    /// The poll or prediction, as it is now.
    pub vote: Option<Vote>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OnAir {
    /// As Twitch writes it.
    pub since: String,
    pub viewers: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModAction {
    Mode(ChatMode),
    Timeout {
        user_id: String,
        seconds: u32,
        reason: String,
    },
    Ban {
        user_id: String,
        reason: String,
    },
    /// Also ends a timeout.
    Unban {
        user_id: String,
    },
    Delete {
        message_id: String,
    },
    AutoMod {
        message_id: String,
        allow: bool,
    },
    UnbanRequest {
        request_id: String,
        approve: bool,
        note: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Channel {
    pub id: String,
    pub login: String,
}

/// Which channels to list among those that are live.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LiveList {
    Followed,
    Popular,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stream {
    pub login: String,
    pub name: String,
    pub title: String,
    pub game: String,
    pub viewers: u64,
    /// When it started, as Twitch writes it.
    pub since: String,
    /// Address of a picture, with `{width}` and `{height}` to fill in.
    pub preview: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnbanRequest {
    pub id: String,
    pub channel: Channel,
    pub user_id: String,
    pub login: String,
    pub name: String,
    pub text: String,
}

/// What Twitch tells about anyone.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Person {
    pub id: String,
    pub name: String,
    /// Where their picture is.
    pub picture: String,
    pub created_ms: Option<i64>,
    /// Since when they follow the channel, or `Some(None)` if they don't.
    pub follows: Option<Option<i64>>,
}

fn when(value: &Value, key: &str) -> Option<i64> {
    let time = chrono::DateTime::parse_from_rfc3339(value[key].as_str()?).ok()?;
    Some(time.timestamp_millis())
}

fn emote(value: &Value) -> Arc<Emote> {
    Arc::new(Emote::twitch(&string(value, "id"), &string(value, "name")))
}

fn for_followers(emote: &Value) -> bool {
    emote["emote_type"] == "follower"
}

fn emote_sets(list: &[Value]) -> Vec<EmoteSet> {
    let mut sets: Vec<EmoteSet> = Vec::new();
    for value in list.iter().filter(|e| !for_followers(e)) {
        // Twitch's own have an owner too in some answers, which is no channel.
        let owner_id = string(value, "owner_id");
        let everyone = matches!(string(value, "emote_type").as_str(), "globals" | "smilies");
        let owner_id = if everyone || owner_id == "0" { String::new() } else { owner_id };
        let at = sets.iter().position(|s| s.owner_id == owner_id).unwrap_or_else(|| {
            sets.push(EmoteSet { owner_id, ..Default::default() });
            sets.len() - 1
        });
        sets[at].emotes.push(emote(value));
    }
    sets
}

fn string(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().to_owned()
}

impl Helix {
    pub fn new(http: reqwest::Client, base: String, session: Arc<Session>) -> Self {
        Self { http, base, session }
    }

    pub async fn call(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, &str)],
        body: Option<Value>,
    ) -> Result<Value> {
        let mut token = self.session.access_token().await;
        for attempt in 0..2 {
            let mut request = self
                .http
                .request(method.clone(), format!("{}/{path}", self.base))
                .query(query)
                .bearer_auth(&token)
                .header("Client-Id", &self.session.client_id);
            if let Some(body) = &body {
                request = request.json(body);
            }
            let response = request.send().await?;
            let status = response.status();
            if status == StatusCode::UNAUTHORIZED && attempt == 0 {
                token = self.session.renew(&token).await?;
                continue;
            }
            let text = response.text().await?;
            let json: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
            if status.is_success() {
                return Ok(json);
            }
            let told = json["message"].as_str().filter(|m| !m.is_empty());
            // Some calls have limits of their own, and say so.
            let vague = told.is_none_or(|m| m.eq_ignore_ascii_case("too many requests"));
            if status == StatusCode::TOO_MANY_REQUESTS && vague {
                bail!("Twitch is asking us to slow down. Try again in a moment");
            }
            match told {
                Some(message) => bail!("{message}"),
                None => bail!("Twitch answered {status}"),
            }
        }
        bail!("Twitch did not accept the sign-in")
    }

    /// `rules` go with Twitch's answer if it turns the message down.
    pub async fn send_message(
        &self,
        channel_id: &str,
        text: &str,
        reply_to: Option<&str>,
        rules: &Rules,
    ) -> Result<()> {
        let mut body = json!({
            "broadcaster_id": channel_id,
            "sender_id": self.session.account.id,
            "message": text,
        });
        if let Some(id) = reply_to {
            body["reply_parent_message_id"] = id.into();
        }
        let answer = self.call(Method::POST, "chat/messages", &[], Some(body)).await?;
        let result = &answer["data"][0];
        if result["is_sent"] == false {
            let reason = &result["drop_reason"];
            let message = reason["message"].as_str().unwrap_or("Twitch dropped the message");
            bail!("{}", rules.explain(reason["code"].as_str().unwrap_or_default(), message));
        }
        Ok(())
    }

    pub async fn moderate(&self, channel_id: &str, action: &ModAction) -> Result<()> {
        let me = self.session.account.id.as_str();
        let who = [("broadcaster_id", channel_id), ("moderator_id", me)];
        let with = |key, value| [who[0], who[1], (key, value)];
        match action {
            ModAction::Mode(mode) => {
                self.call(Method::PATCH, "chat/settings", &who, Some(mode.body())).await?;
            }
            ModAction::Timeout { user_id, seconds, reason } => {
                let body =
                    json!({"data": {"user_id": user_id, "duration": seconds, "reason": reason}});
                self.call(Method::POST, "moderation/bans", &who, Some(body)).await?;
            }
            ModAction::Ban { user_id, reason } => {
                let body = json!({"data": {"user_id": user_id, "reason": reason}});
                self.call(Method::POST, "moderation/bans", &who, Some(body)).await?;
            }
            ModAction::Unban { user_id } => {
                self.call(Method::DELETE, "moderation/bans", &with("user_id", user_id), None)
                    .await?;
            }
            ModAction::Delete { message_id } => {
                self.call(Method::DELETE, "moderation/chat", &with("message_id", message_id), None)
                    .await?;
            }
            ModAction::AutoMod { message_id, allow } => {
                let action = if *allow { "ALLOW" } else { "DENY" };
                let body = json!({"user_id": me, "msg_id": message_id, "action": action});
                self.call(Method::POST, "moderation/automod/message", &[], Some(body)).await?;
            }
            ModAction::UnbanRequest { request_id, approve, note } => {
                let status = if *approve { "approved" } else { "denied" };
                let mut query =
                    vec![who[0], who[1], ("unban_request_id", request_id), ("status", status)];
                if !note.is_empty() {
                    query.push(("resolution_text", note));
                }
                self.call(Method::PATCH, "moderation/unban_requests", &query, None).await?;
            }
        }
        Ok(())
    }

    /// Every page of a paginated list.
    async fn pages(&self, path: &str, query: &[(&str, &str)]) -> Result<Vec<Value>> {
        let mut items = Vec::new();
        let mut cursor = String::new();
        for _ in 0..20 {
            let mut query = query.to_vec();
            query.push(("first", "100"));
            if !cursor.is_empty() {
                query.push(("after", &cursor));
            }
            let page = self.call(Method::GET, path, &query, None).await?;
            items.extend(page["data"].as_array().cloned().unwrap_or_default());
            cursor = string(&page["pagination"], "cursor");
            if cursor.is_empty() {
                break;
            }
        }
        Ok(items)
    }

    /// The user's own channel, then every channel they moderate.
    pub async fn moderated_channels(&self) -> Result<Vec<Channel>> {
        let me = &self.session.account;
        let list = self.pages("moderation/channels", &[("user_id", &me.id)]).await?;
        let own = Channel { id: me.id.clone(), login: me.login.clone() };
        let others = list.iter().map(|c| Channel {
            id: string(c, "broadcaster_id"),
            login: string(c, "broadcaster_login"),
        });
        Ok(std::iter::once(own).chain(others).collect())
    }

    pub async fn unban_requests(&self, channel: &Channel) -> Result<Vec<UnbanRequest>> {
        let me = self.session.account.id.as_str();
        let query =
            [("broadcaster_id", channel.id.as_str()), ("moderator_id", me), ("status", "pending")];
        let list = self.pages("moderation/unban_requests", &query).await?;
        Ok(list.iter().map(|r| unban_request(r, channel.clone())).collect())
    }

    /// Those with most viewers first.
    pub async fn live(&self, list: LiveList) -> Result<Vec<Stream>> {
        let streams = match list {
            LiveList::Followed => {
                let me = self.session.account.id.as_str();
                self.pages("streams/followed", &[("user_id", me)]).await?
            }
            LiveList::Popular => {
                let page = self.call(Method::GET, "streams", &[("first", "100")], None).await?;
                page["data"].as_array().cloned().unwrap_or_default()
            }
        };
        let mut seen = HashSet::new();
        Ok(streams
            .iter()
            .map(stream)
            // One can turn up on two pages when the order changes in between.
            .filter(|s| seen.insert(s.login.clone()))
            .collect())
    }

    /// Those of `logins` that are live now.
    pub async fn on_air(&self, logins: &[String]) -> Result<Vec<Stream>> {
        // One name Twitch can't make sense of would fail the whole question.
        let fine = |l: &&String| {
            (1..=25).contains(&l.len()) && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        };
        let logins: Vec<_> = logins.iter().filter(fine).collect();
        let mut found = Vec::new();
        for some in logins.chunks(100) {
            let mut query: Vec<_> = some.iter().map(|l| ("user_login", l.as_str())).collect();
            query.push(("first", "100"));
            let page = self.call(Method::GET, "streams", &query, None).await?;
            found.extend(page["data"].as_array().into_iter().flatten().map(stream));
        }
        Ok(found)
    }

    /// When the stream started, as Twitch writes it; `None` if it isn't live.
    pub async fn live_since(&self, login: &str) -> Result<Option<String>> {
        let page = self.call(Method::GET, "streams", &[("user_login", login)], None).await?;
        Ok(page["data"][0]["started_at"].as_str().map(Into::into))
    }

    pub async fn my_stream(&self) -> Result<MyStream> {
        let me = self.session.account.id.as_str();
        let (channel, user) = ([("broadcaster_id", me)], [("user_id", me)]);
        let (info, live, rules) = tokio::try_join!(
            self.call(Method::GET, "channels", &channel, None),
            self.call(Method::GET, "streams", &user, None),
            self.call(Method::GET, "chat/settings", &channel, None),
        )?;
        let (info, live) = (&info["data"][0], &live["data"][0]);
        let on_air = live["started_at"].is_string();
        let (can_show, can_vote) =
            (self.session.account.can_run_show(), self.session.account.can_hold_votes());
        let earns = ((on_air && can_show) || can_vote) && self.earns().await?;
        // Without the schedule, an ad can still be started. The same goes for votes.
        let ads = async {
            if on_air && can_show && earns {
                Some(self.ads().await.unwrap_or_default())
            } else {
                None
            }
        };
        let votes = async { if can_vote && earns { Some(self.votes().await) } else { None } };
        let (ads, votes) = tokio::join!(ads, votes);
        Ok(MyStream {
            title: string(info, "title"),
            category: Category { id: string(info, "game_id"), name: string(info, "game_name") },
            on_air: live["started_at"].as_str().map(|since| OnAir {
                since: since.into(),
                viewers: live["viewer_count"].as_u64().unwrap_or_default(),
            }),
            modes: Modes::parse(&rules["data"][0]),
            ads,
            votes,
        })
    }

    /// The latest poll and prediction.
    async fn votes(&self) -> Vec<Vote> {
        let latest = |kind| async move {
            let query = [("broadcaster_id", self.session.account.id.as_str()), ("first", "1")];
            let answer = self.call(Method::GET, votes_path(kind), &query, None).await.ok()?;
            Vote::from_answer(kind, &answer["data"][0])
        };
        let (poll, prediction) = tokio::join!(latest(VoteKind::Poll), latest(VoteKind::Prediction));
        poll.into_iter().chain(prediction).collect()
    }

    async fn ads(&self) -> Result<Ads> {
        let me = [("broadcaster_id", self.session.account.id.as_str())];
        let answer = self.call(Method::GET, "channels/ads", &me, None).await?;
        let ads = &answer["data"][0];
        Ok(Ads {
            next_at: ads["next_ad_at"].as_i64().unwrap_or_default(),
            length: small(&ads["duration"]),
            snoozes: small(&ads["snooze_count"]),
        })
    }

    pub async fn show(&self, action: &ShowAction) -> Result<Shown> {
        let me = self.session.account.id.as_str();
        let mut shown = Shown::default();
        match action {
            ShowAction::Ad(seconds) => {
                let body = json!({"broadcaster_id": me, "length": seconds});
                let answer =
                    self.call(Method::POST, "channels/commercial", &[], Some(body)).await?;
                let ad = &answer["data"][0];
                shown.seconds = small(&ad["length"]);
                shown.again = small(&ad["retry_after"]);
                if shown.seconds == 0 {
                    let why = ad["message"].as_str().filter(|m| !m.is_empty());
                    bail!("{}", why.unwrap_or("Twitch had no ad to show"));
                }
            }
            ShowAction::SnoozeAd => {
                let query = [("broadcaster_id", me)];
                self.call(Method::POST, "channels/ads/schedule/snooze", &query, None).await?;
            }
            ShowAction::Raid(login) => {
                let (id, name) = self.find_user(login).await?;
                let query = [("from_broadcaster_id", me), ("to_broadcaster_id", id.as_str())];
                self.call(Method::POST, "raids", &query, None).await?;
                shown.name = name;
            }
            ShowAction::CancelRaid => {
                self.call(Method::DELETE, "raids", &[("broadcaster_id", me)], None).await?;
            }
            ShowAction::Shoutout(login) => {
                let (id, name) = self.find_user(login).await?;
                let query = [
                    ("from_broadcaster_id", me),
                    ("to_broadcaster_id", id.as_str()),
                    ("moderator_id", me),
                ];
                self.call(Method::POST, "chat/shoutouts", &query, None).await?;
                shown.name = name;
            }
            ShowAction::StartVote(new) => {
                let titles: Vec<_> = new.choices.iter().map(|c| json!({"title": c})).collect();
                let (choices, length) = match new.kind {
                    VoteKind::Poll => ("choices", "duration"),
                    VoteKind::Prediction => ("outcomes", "prediction_window"),
                };
                let body = json!({"broadcaster_id": me, "title": new.title, choices: titles,
                                  length: new.seconds});
                let answer = self.call(Method::POST, votes_path(new.kind), &[], Some(body)).await?;
                shown.vote = Vote::from_answer(new.kind, &answer["data"][0]);
            }
            ShowAction::EndVote { id, how } => {
                let status = match how {
                    Ending::EndPoll => "TERMINATED",
                    Ending::Lock => "LOCKED",
                    Ending::Won(_) => "RESOLVED",
                    Ending::Cancel => "CANCELED",
                };
                let mut body = json!({"broadcaster_id": me, "id": id, "status": status});
                if let Ending::Won(outcome) = how {
                    body["winning_outcome_id"] = outcome.as_str().into();
                }
                let kind = how.kind();
                let answer = self.call(Method::PATCH, votes_path(kind), &[], Some(body)).await?;
                shown.vote = Vote::from_answer(kind, &answer["data"][0]);
            }
        }
        Ok(shown)
    }

    /// Who someone is, and since when they follow this channel, if the user may
    /// know that.
    pub async fn person(&self, login: &str, channel_id: Option<&str>) -> Result<Person> {
        let found = self.call(Method::GET, "users", &[("login", login)], None).await?;
        let user = &found["data"][0];
        let id = string(user, "id");
        if id.is_empty() {
            bail!("There is nobody called {login}");
        }
        let mut follows = None;
        if let Some(channel) = channel_id.filter(|_| self.session.account.can(FOLLOWERS)) {
            let query = [("broadcaster_id", channel), ("user_id", &id)];
            // Refused in channels the user doesn't moderate.
            if let Ok(answer) = self.call(Method::GET, "channels/followers", &query, None).await {
                follows = Some(when(&answer["data"][0], "followed_at"));
            }
        }
        let (name, picture) = (string(user, "display_name"), string(user, "profile_image_url"));
        Ok(Person { id, name, picture, created_ms: when(user, "created_at"), follows })
    }

    /// Someone's ID, and their name as they write it.
    async fn find_user(&self, login: &str) -> Result<(String, String)> {
        let found = self.call(Method::GET, "users", &[("login", login)], None).await?;
        let user = &found["data"][0];
        match user["id"].as_str() {
            Some(id) => Ok((id.to_owned(), string(user, "display_name"))),
            None => bail!("There is nobody called {login}"),
        }
    }

    /// Changes what is given, and leaves the rest.
    pub async fn edit_stream(
        &self,
        title: Option<&str>,
        category: Option<&Category>,
    ) -> Result<()> {
        let mut body = json!({});
        if let Some(title) = title {
            body["title"] = title.into();
        }
        if let Some(category) = category {
            body["game_id"] = category.id.as_str().into();
        }
        let query = [("broadcaster_id", self.session.account.id.as_str())];
        self.call(Method::PATCH, "channels", &query, Some(body)).await?;
        Ok(())
    }

    pub async fn categories(&self, query: &str) -> Result<Vec<Category>> {
        let query = [("query", query), ("first", "20")];
        let page = self.call(Method::GET, "search/categories", &query, None).await?;
        let found = page["data"].as_array().into_iter().flatten();
        Ok(found.map(|c| Category { id: string(c, "id"), name: string(c, "name") }).collect())
    }

    /// Marks this moment in the recording, and returns how many seconds in it is.
    pub async fn marker(&self) -> Result<u64> {
        let body = json!({"user_id": self.session.account.id});
        let answer = self.call(Method::POST, "streams/markers", &[], Some(body)).await?;
        Ok(answer["data"][0]["position_seconds"].as_u64().unwrap_or_default())
    }

    /// Whether the channel can have subscribers, bits and channel points.
    pub async fn earns(&self) -> Result<bool> {
        let me = [("id", self.session.account.id.as_str())];
        let answer = self.call(Method::GET, "users", &me, None).await?;
        Ok(answer["data"][0]["broadcaster_type"].as_str().is_some_and(|t| !t.is_empty()))
    }

    /// Clips the last half minute, and returns the page to trim it on.
    pub async fn clip(&self, channel_id: &str) -> Result<String> {
        let query = [("broadcaster_id", channel_id)];
        let answer = self.call(Method::POST, "clips", &query, None).await?;
        match answer["data"][0]["edit_url"].as_str() {
            Some(url) if url.starts_with("https://") => Ok(url.to_owned()),
            _ => bail!("Twitch did not make a clip"),
        }
    }

    /// Returns the receiver's name as they write it.
    pub async fn whisper(&self, login: &str, text: &str) -> Result<String> {
        let (id, name) = self.find_user(login).await?;
        let query =
            [("from_user_id", self.session.account.id.as_str()), ("to_user_id", id.as_str())];
        self.call(Method::POST, "whispers", &query, Some(json!({"message": text}))).await?;
        Ok(name)
    }

    /// The badges every channel has, or those one channel made itself.
    pub async fn badges(&self, channel_id: Option<&str>) -> Result<BadgeIndex> {
        let answer = match channel_id {
            Some(id) => {
                self.call(Method::GET, "chat/badges", &[("broadcaster_id", id)], None).await?
            }
            None => self.call(Method::GET, "chat/badges/global", &[], None).await?,
        };
        Ok(BadgeIndex::parse(&answer))
    }

    /// The Twitch emotes the user may send everywhere, by the channel they come
    /// from. Those for followers are not among them.
    pub async fn user_emotes(&self) -> Result<Vec<EmoteSet>> {
        let me = self.session.account.id.clone();
        let list = self.pages("chat/emotes/user", &[("user_id", &me)]).await?;
        let mut sets = emote_sets(&list);
        let owners: Vec<_> =
            sets.iter().map(|s| s.owner_id.clone()).filter(|id| !id.is_empty()).collect();
        for ids in owners.chunks(100) {
            let query: Vec<_> = ids.iter().map(|id| ("id", id.as_str())).collect();
            // Without their names the emotes still work.
            let Ok(found) = self.call(Method::GET, "users", &query, None).await else { break };
            for user in found["data"].as_array().into_iter().flatten() {
                let id = string(user, "id");
                if let Some(set) = sets.iter_mut().find(|s| s.owner_id == id) {
                    set.owner = string(user, "display_name");
                }
            }
        }
        sets.sort_by_cached_key(|s| (s.owner_id.is_empty(), s.owner.to_lowercase()));
        Ok(sets)
    }

    /// What the user may send in this channel only, because they follow it.
    pub async fn follower_emotes(&self, channel_id: &str) -> Result<Vec<Arc<Emote>>> {
        let query = [("user_id", &*self.session.account.id), ("broadcaster_id", channel_id)];
        let answer = self.call(Method::GET, "chat/emotes/user", &query, None).await?;
        let list = answer["data"].as_array().cloned().unwrap_or_default();
        Ok(list.iter().filter(|e| for_followers(e)).map(emote).collect())
    }

    pub async fn subscribe(
        &self,
        session_id: &str,
        kind: &str,
        version: &str,
        condition: Value,
    ) -> Result<()> {
        let body = json!({
            "type": kind,
            "version": version,
            "condition": condition,
            "transport": {"method": "websocket", "session_id": session_id},
        });
        self.call(Method::POST, "eventsub/subscriptions", &[], Some(body)).await?;
        Ok(())
    }
}

fn votes_path(kind: VoteKind) -> &'static str {
    match kind {
        VoteKind::Poll => "polls",
        VoteKind::Prediction => "predictions",
    }
}

fn small(value: &Value) -> u32 {
    value.as_u64().and_then(|n| n.try_into().ok()).unwrap_or_default()
}

fn stream(value: &Value) -> Stream {
    Stream {
        login: string(value, "user_login"),
        name: string(value, "user_name"),
        title: string(value, "title"),
        game: string(value, "game_name"),
        viewers: value["viewer_count"].as_u64().unwrap_or_default(),
        since: string(value, "started_at"),
        preview: string(value, "thumbnail_url"),
    }
}

/// Works for both the API list and the live event, which name the fields alike.
pub fn unban_request(value: &Value, channel: Channel) -> UnbanRequest {
    UnbanRequest {
        id: string(value, "id"),
        channel,
        user_id: string(value, "user_id"),
        login: string(value, "user_login"),
        name: string(value, "user_name"),
        text: string(value, "text"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_emotes_by_where_they_come_from() {
        let one = |name: &str, kind: &str, owner: &str| json!({"id": name, "name": name, "emote_type": kind, "owner_id": owner});
        let sets = emote_sets(&[
            one("Kappa", "globals", "0"),
            one("annHi", "subscriptions", "7"),
            one("annFollow", "follower", "7"),
            one("LUL", "globals", ""),
            one("annBits", "bitstier", "7"),
        ]);
        let sets: Vec<_> = sets
            .iter()
            .map(|s| (&*s.owner_id, s.emotes.iter().map(|e| &*e.name).collect::<Vec<_>>()))
            .collect();
        assert_eq!(sets, [("", vec!["Kappa", "LUL"]), ("7", vec!["annHi", "annBits"])]);
    }
}
