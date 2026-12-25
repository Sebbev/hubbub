//! Twitch's badge pictures. Twitch only lists them for signed-in apps, so a
//! public copy of the list is used otherwise. The pictures are the same.

use serde_json::Value;
use std::{collections::HashMap, sync::Arc};

/// A badge as chat names it, e.g. `subscriber/12`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Badge(pub String);

impl Badge {
    /// The kind of badge, e.g. `subscriber`.
    pub fn set(&self) -> &str {
        self.0.split('/').next().unwrap_or_default()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadgeArt {
    pub title: String,
    /// 36 px tall.
    pub url_2x: String,
    /// 72 px tall.
    pub url_4x: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BadgeIndex(HashMap<String, Arc<BadgeArt>>);

impl BadgeIndex {
    /// Reads Twitch's answer, or the public copy, which is the bare list.
    pub fn parse(answer: &Value) -> Self {
        let mut index = HashMap::new();
        for set in answer.get("data").unwrap_or(answer).as_array().into_iter().flatten() {
            for version in set["versions"].as_array().into_iter().flatten() {
                let text = |key: &str| version[key].as_str().map(str::to_owned);
                if let (Some(set), Some(id), Some(url_2x), Some(url_4x)) = (
                    set["set_id"].as_str(),
                    version["id"].as_str(),
                    text("image_url_2x"),
                    text("image_url_4x"),
                ) {
                    let title = text("title").unwrap_or_default();
                    let art = BadgeArt { title, url_2x, url_4x };
                    index.insert(format!("{set}/{id}"), Arc::new(art));
                }
            }
        }
        Self(index)
    }

    pub fn get(&self, badge: &Badge) -> Option<&Arc<BadgeArt>> {
        self.0.get(&badge.0)
    }

    /// This set, with a channel's own badges taking priority.
    pub fn with(&self, channel: &Self) -> Self {
        let mut all = self.0.clone();
        all.extend(channel.0.iter().map(|(k, v)| (k.clone(), v.clone())));
        Self(all)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// The public list for one channel, or the badges every channel has.
pub async fn load_public(
    http: &reqwest::Client,
    base: &str,
    channel_id: Option<&str>,
) -> anyhow::Result<BadgeIndex> {
    let request = match channel_id {
        Some(id) => http.get(format!("{base}/channel")).query(&[("id", id)]),
        None => http.get(format!("{base}/global")),
    };
    let response = request.send().await?;
    // How it says that a channel has none of its own.
    if response.status() == reqwest::StatusCode::NOT_FOUND && channel_id.is_some() {
        return Ok(BadgeIndex::default());
    }
    Ok(BadgeIndex::parse(&response.error_for_status()?.json().await?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn answer(set: &str, id: &str, title: &str) -> Value {
        json!({"data": [{"set_id": set, "versions": [
            {"id": id, "title": title, "image_url_2x": "two", "image_url_4x": "four"},
            {"id": "broken"},
        ]}]})
    }

    #[test]
    fn a_channels_own_badges_win() {
        let global = BadgeIndex::parse(&answer("subscriber", "12", "Subscriber"));
        let own = BadgeIndex::parse(&answer("subscriber", "12", "1-Year Frog"));
        let badge = Badge("subscriber/12".into());
        assert_eq!(global.len(), 1, "incomplete ones are skipped");
        assert_eq!(global.with(&own).get(&badge).unwrap().title, "1-Year Frog");
        assert_eq!(global.with(&BadgeIndex::default()), global);
        assert_eq!((badge.set(), global.get(&Badge("vip/1".into()))), ("subscriber", None));
    }
}
