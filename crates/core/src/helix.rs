//! The parts of the Twitch API the app uses.

use crate::{auth::Session, badges::BadgeIndex, rules::Rules};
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModAction {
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
            if status == StatusCode::TOO_MANY_REQUESTS {
                bail!("Twitch is asking us to slow down. Try again in a moment");
            }
            match json["message"].as_str() {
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
            .map(|s| Stream {
                login: string(s, "user_login"),
                name: string(s, "user_name"),
                title: string(s, "title"),
                game: string(s, "game_name"),
                viewers: s["viewer_count"].as_u64().unwrap_or_default(),
                preview: string(s, "thumbnail_url"),
            })
            // One can turn up on two pages when the order changes in between.
            .filter(|s| seen.insert(s.login.clone()))
            .collect())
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

    /// First-party emotes the user may send, for autocomplete.
    pub async fn user_emotes(&self) -> Result<Vec<crate::Emote>> {
        let me = self.session.account.id.clone();
        let list = self.pages("chat/emotes/user", &[("user_id", &me)]).await?;
        Ok(list
            .iter()
            .map(|e| crate::Emote::twitch(&string(e, "id"), &string(e, "name")))
            .collect())
    }

    pub async fn subscribe(
        &self,
        session_id: &str,
        kind: &str,
        version: &str,
        channel_id: &str,
    ) -> Result<()> {
        let body = json!({
            "type": kind,
            "version": version,
            "condition": {
                "broadcaster_user_id": channel_id,
                "moderator_user_id": self.session.account.id,
            },
            "transport": {"method": "websocket", "session_id": session_id},
        });
        self.call(Method::POST, "eventsub/subscriptions", &[], Some(body)).await?;
        Ok(())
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
