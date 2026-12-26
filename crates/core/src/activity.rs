//! What people do for a streamer: follow, subscribe, cheer, raid and redeem.

use crate::message::User;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// How many are kept in view.
pub const KEEP: usize = 300;
/// Twitch can report one subscription twice, this close together.
const SAME_MOMENT: i64 = 120_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    Followed,
    /// Tiers go from 1 to 3.
    Subscribed {
        tier: u64,
    },
    Resubscribed {
        tier: u64,
        months: u64,
        text: String,
    },
    Gifted {
        tier: u64,
        count: u64,
    },
    Cheered {
        bits: u64,
        text: String,
    },
    Raided {
        viewers: u64,
    },
    Redeemed {
        reward: String,
        cost: u64,
        text: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Activity {
    pub id: String,
    /// Without a login, they chose to stay anonymous.
    pub user: User,
    pub at_ms: i64,
    pub what: What,
}

impl Activity {
    /// Goes after the name, as in "eve" + "cheered 100 bits".
    pub fn did(&self) -> String {
        let at_tier = |tier: &u64| match tier {
            0 | 1 => String::new(),
            t => format!(" at tier {t}"),
        };
        let count = |n: &u64, one: &str| format!("{n} {one}{}", if *n == 1 { "" } else { "s" });
        match &self.what {
            What::Followed => "followed".into(),
            What::Subscribed { tier } => format!("subscribed{}", at_tier(tier)),
            What::Resubscribed { tier, months, .. } => {
                format!("subscribed{}, {} in all", at_tier(tier), count(months, "month"))
            }
            What::Gifted { tier, count: n } => {
                format!("gifted {}{}", count(n, "sub"), at_tier(tier))
            }
            What::Cheered { bits, .. } => format!("cheered {}", count(bits, "bit")),
            What::Raided { viewers } => format!("raided with {}", count(viewers, "viewer")),
            What::Redeemed { reward, .. } => format!("redeemed {reward}"),
        }
    }

    /// What they wrote along with it.
    pub fn said(&self) -> &str {
        match &self.what {
            What::Resubscribed { text, .. }
            | What::Cheered { text, .. }
            | What::Redeemed { text, .. } => text.trim(),
            _ => "",
        }
    }
}

/// Reads an event from Twitch. `None` if it isn't one that belongs here.
pub fn parse(kind: &str, id: &str, at_ms: i64, event: &Value) -> Option<Activity> {
    let get = |key: &str| event[key].as_str().unwrap_or_default().to_owned();
    let number = |key: &str| event[key].as_u64().unwrap_or_default();
    let tier = event["tier"].as_str().and_then(|t| t.parse::<u64>().ok()).unwrap_or(1000) / 1000;
    let what = match kind {
        "channel.follow" => What::Followed,
        // The gift itself is reported once, by whoever gave it.
        "channel.subscribe" if event["is_gift"] == true => return None,
        "channel.subscribe" => What::Subscribed { tier },
        "channel.subscription.message" => What::Resubscribed {
            tier,
            months: number("cumulative_months"),
            text: event["message"]["text"].as_str().unwrap_or_default().into(),
        },
        "channel.subscription.gift" => What::Gifted { tier, count: number("total") },
        "channel.cheer" => What::Cheered { bits: number("bits"), text: get("message") },
        "channel.raid" => What::Raided { viewers: number("viewers") },
        "channel.channel_points_custom_reward_redemption.add" => What::Redeemed {
            reward: event["reward"]["title"].as_str().unwrap_or_default().into(),
            cost: event["reward"]["cost"].as_u64().unwrap_or_default(),
            text: get("user_input"),
        },
        _ => return None,
    };
    let from = if kind == "channel.raid" { "from_broadcaster_" } else { "" };
    let part = |key: &str| get(&format!("{from}{key}"));
    let mut user = User { id: part("user_id"), login: part("user_login"), name: part("user_name") };
    if user.login.is_empty() || event["is_anonymous"] == true {
        user = User { name: "Someone".into(), ..Default::default() };
    }
    Some(Activity { id: id.to_owned(), user, at_ms, what })
}

/// Puts it in its place in a list with the newest first. False if the list
/// already tells about it.
pub fn add(list: &mut Vec<Activity>, new: Activity) -> bool {
    let twin = |a: &Activity| {
        !new.user.id.is_empty()
            && a.user.id == new.user.id
            && (a.at_ms - new.at_ms).abs() < SAME_MOMENT
    };
    let renewed = |a: &Activity| matches!(a.what, What::Resubscribed { .. });
    let plain = |a: &Activity| matches!(a.what, What::Subscribed { .. });
    if list.iter().any(|a| a.id == new.id || (plain(&new) && renewed(a) && twin(a))) {
        return false;
    }
    let before = list.len();
    if renewed(&new) {
        // The longer notice says all that the plain one did.
        list.retain(|a| !(plain(a) && twin(a)));
    }
    let replaced = list.len() < before;
    let at = list.partition_point(|a| a.at_ms > new.at_ms);
    list.insert(at, new);
    list.truncate(KEEP);
    !replaced
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn read(kind: &str, id: &str, at_ms: i64, more: Value) -> Option<Activity> {
        let mut event = json!({"user_id": "9", "user_login": "eve", "user_name": "Eve"});
        event.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        parse(kind, id, at_ms, &event)
    }

    #[test]
    fn says_what_happened() {
        let raid = json!({"from_broadcaster_user_id": "3", "from_broadcaster_user_login": "ann",
                          "from_broadcaster_user_name": "Ann", "viewers": 1});
        for (kind, more, line, said) in [
            ("channel.follow", json!({}), "Eve followed", ""),
            ("channel.subscribe", json!({"tier": "1000"}), "Eve subscribed", ""),
            (
                "channel.subscription.message",
                json!({"tier": "2000", "cumulative_months": 15, "message": {"text": "Love it "}}),
                "Eve subscribed at tier 2, 15 months in all",
                "Love it",
            ),
            (
                "channel.subscription.gift",
                json!({"tier": "3000", "total": 1}),
                "Eve gifted 1 sub at tier 3",
                "",
            ),
            (
                "channel.cheer",
                json!({"is_anonymous": true, "bits": 100, "message": "Cheer100"}),
                "Someone cheered 100 bits",
                "Cheer100",
            ),
            ("channel.raid", raid, "Ann raided with 1 viewer", ""),
            (
                "channel.channel_points_custom_reward_redemption.add",
                json!({"user_input": "", "reward": {"title": "Hydrate", "cost": 100}}),
                "Eve redeemed Hydrate",
                "",
            ),
        ] {
            let activity = read(kind, "1", 0, more).unwrap();
            assert_eq!(format!("{} {}", activity.user.name, activity.did()), line);
            assert_eq!(activity.said(), said);
        }
        assert_eq!(read("channel.subscribe", "1", 0, json!({"is_gift": true})), None);
        assert_eq!(read("stream.online", "1", 0, json!({})), None);
    }

    #[test]
    fn nothing_is_told_twice() {
        let sub = |id, at| read("channel.subscribe", id, at, json!({"tier": "1000"})).unwrap();
        let again =
            |id, at| read("channel.subscription.message", id, at, json!({"message": {}})).unwrap();
        let follow = |id, at| read("channel.follow", id, at, json!({})).unwrap();
        let ids = |list: &[Activity]| list.iter().map(|a| a.id.clone()).collect::<Vec<_>>();

        let mut list = Vec::new();
        assert!(add(&mut list, follow("a", 1_000_000)));
        assert!(!add(&mut list, follow("a", 1_000_000)), "sent again by Twitch");
        assert!(add(&mut list, sub("b", 2_000_000)));
        assert!(!add(&mut list, again("c", 2_000_500)), "takes the place of b");
        assert_eq!(ids(&list), ["c", "a"]);
        assert!(!add(&mut list, sub("d", 2_001_000)), "c says it already");
        assert!(add(&mut list, sub("e", 9_000_000)), "another time");
        assert!(add(&mut list, follow("f", 1_500_000)), "older ones find their place");
        assert_eq!(ids(&list), ["e", "c", "f", "a"]);
    }
}
