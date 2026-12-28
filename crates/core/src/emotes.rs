//! Emotes and the providers they come from.

use crate::settings::Emotes;
use anyhow::{Context, Result};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Provider {
    Twitch,
    Bttv,
    Ffz,
    SevenTv,
}

impl Provider {
    pub fn label(self) -> &'static str {
        match self {
            Self::Twitch => "Twitch",
            Self::Bttv => "BTTV",
            Self::Ffz => "FFZ",
            Self::SevenTv => "7TV",
        }
    }
}

/// What FrankerFaceZ's effects do to the emote before them. They can be combined.
pub mod effect {
    pub const FLIP_X: u32 = 1 << 1;
    pub const FLIP_Y: u32 = 1 << 2;
    pub const GROW_X: u32 = 1 << 3;
    pub const SLIDE: u32 = 1 << 4;
    pub const APPEAR: u32 = 1 << 5;
    pub const LEAVE: u32 = 1 << 6;
    pub const ROTATE: u32 = 1 << 7;
    pub const RAINBOW: u32 = 1 << 11;
    pub const HYPER_RED: u32 = 1 << 12;
    pub const SHAKE: u32 = 1 << 13;
    pub const CURSED: u32 = 1 << 14;
    pub const JAM: u32 = 1 << 15;
    pub const BOUNCE: u32 = 1 << 16;
    /// All of the above.
    pub const KNOWN: u32 = 0x1_f8fe;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Emote {
    pub provider: Provider,
    pub id: String,
    pub name: String,
    /// About 56 px tall; enough for normal sizes on high-density displays.
    pub url_2x: String,
    pub url_4x: String,
    /// Drawn on top of the previous emote (7TV).
    pub zero_width: bool,
    /// If not 0, this is no picture but changes the emote before it, see [`effect`].
    pub effects: u32,
    /// The logins of the only ones it works for.
    pub only_for: Option<Arc<HashSet<String>>>,
    /// Width and height, when the provider says; only the ratio matters.
    pub size: Option<(u32, u32)>,
}

impl Emote {
    pub fn new(provider: Provider, id: &str, name: &str, url_2x: &str, url_4x: &str) -> Self {
        Self {
            provider,
            id: id.into(),
            name: name.into(),
            url_2x: url_2x.into(),
            url_4x: url_4x.into(),
            zero_width: false,
            effects: 0,
            only_for: None,
            size: None,
        }
    }

    pub fn works_for(&self, login: &str) -> bool {
        self.only_for.as_ref().is_none_or(|logins| logins.contains(login))
    }

    pub fn twitch(id: &str, name: &str) -> Self {
        let url =
            |scale| format!("https://static-cdn.jtvnw.net/emoticons/v2/{id}/default/dark/{scale}");
        Self::new(Provider::Twitch, id, name, &url("2.0"), &url("3.0"))
    }
}

/// Twitch emotes the user may send, from one channel or from Twitch itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EmoteSet {
    /// The channel's ID and name. Empty for the ones everybody has.
    pub owner_id: String,
    pub owner: String,
    pub emotes: Vec<Arc<Emote>>,
}

/// Exact, case-sensitive emote name lookup, the way third-party providers match.
#[derive(Clone, Debug, Default)]
pub struct EmoteIndex {
    by_name: HashMap<Box<str>, Arc<Emote>>,
    /// The names of those that one channel added.
    own: HashSet<Box<str>>,
    /// Which providers these are from.
    pub(crate) sources: Emotes,
}

impl EmoteIndex {
    /// Later inserts win, so insert the provider with the lowest priority first.
    pub fn insert(&mut self, emote: Emote) {
        self.by_name.insert(emote.name.as_str().into(), Arc::new(emote));
    }

    /// Adds a channel's own emotes, which win over the shared ones.
    pub fn with_own(mut self, channel: &Self) -> Self {
        self.by_name.extend(channel.by_name.iter().map(|(name, e)| (name.clone(), e.clone())));
        self.own.extend(channel.by_name.keys().cloned());
        self
    }

    /// Leaves out the providers that are off.
    pub fn only_from(mut self, sources: Emotes) -> Self {
        self.by_name.retain(|_, emote| sources.from(emote.provider));
        let left = &self.by_name;
        self.own.retain(|name| left.contains_key(name));
        self.sources = sources;
        self
    }

    pub fn is_own(&self, name: &str) -> bool {
        self.own.contains(name)
    }

    pub fn get(&self, word: &str) -> Option<Arc<Emote>> {
        self.by_name.get(word).cloned()
    }

    /// Like [`Self::get`], for a word that someone wrote.
    pub fn get_for(&self, word: &str, login: &str) -> Option<Arc<Emote>> {
        self.get(word).filter(|emote| emote.works_for(login))
    }

    pub fn iter(&self) -> impl Iterator<Item = &Arc<Emote>> {
        self.by_name.values()
    }

    pub fn len(&self) -> usize {
        self.by_name.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }
}

/// What a provider lookup produced. One provider failing never blocks the others.
#[derive(Default)]
pub struct Loaded {
    pub index: EmoteIndex,
    pub failed: Vec<(Provider, String)>,
}

pub async fn load_global(http: &reqwest::Client, sources: Emotes) -> Loaded {
    load(
        http,
        sources,
        "https://api.frankerfacez.com/v1/set/global",
        "https://api.betterttv.net/3/cached/emotes/global",
        "https://7tv.io/v3/emote-sets/global",
    )
    .await
}

pub async fn load_channel(http: &reqwest::Client, sources: Emotes, twitch_id: &str) -> Loaded {
    load(
        http,
        sources,
        &format!("https://api.frankerfacez.com/v1/room/id/{twitch_id}"),
        &format!("https://api.betterttv.net/3/cached/users/twitch/{twitch_id}"),
        &format!("https://7tv.io/v3/users/twitch/{twitch_id}"),
    )
    .await
}

async fn load(
    http: &reqwest::Client,
    sources: Emotes,
    ffz: &str,
    bttv: &str,
    seven: &str,
) -> Loaded {
    let ask = async |provider, url| {
        if sources.from(provider) { fetch(http, url).await } else { Ok(None) }
    };
    let (ffz, bttv, seven) = tokio::join!(
        ask(Provider::Ffz, ffz),
        ask(Provider::Bttv, bttv),
        ask(Provider::SevenTv, seven)
    );
    let mut loaded = Loaded::default();
    loaded.index.sources = sources;
    for (provider, result, parse) in [
        (Provider::Ffz, ffz, parse_ffz as fn(&Value) -> Vec<Emote>),
        (Provider::Bttv, bttv, parse_bttv),
        (Provider::SevenTv, seven, parse_7tv),
    ] {
        match result {
            Ok(Some(json)) => parse(&json).into_iter().for_each(|e| loaded.index.insert(e)),
            Ok(None) => {}
            Err(error) => loaded.failed.push((provider, format!("{error:#}"))),
        }
    }
    loaded
}

/// `None` means the channel doesn't use this provider.
async fn fetch(http: &reqwest::Client, url: &str) -> Result<Option<Value>> {
    let response = http.get(url).send().await?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let json = response.error_for_status()?.json().await.context("unreadable response")?;
    Ok(Some(json))
}

fn size(value: &Value) -> Option<(u32, u32)> {
    let side = |key: &str| value[key].as_u64().filter(|n| (1..=4096).contains(n));
    Some((side("width")? as u32, side("height")? as u32))
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value[key].as_str()
}

fn parse_bttv(json: &Value) -> Vec<Emote> {
    let lists = [json, &json["channelEmotes"], &json["sharedEmotes"]];
    lists
        .into_iter()
        .filter_map(Value::as_array)
        .flatten()
        .filter_map(|e| {
            let id = text(e, "id")?;
            let url = |scale| format!("https://cdn.betterttv.net/emote/{id}/{scale}.webp");
            let mut emote =
                Emote::new(Provider::Bttv, id, text(e, "code")?, &url("2x"), &url("3x"));
            emote.size = size(e);
            Some(emote)
        })
        .collect()
}

fn parse_ffz(json: &Value) -> Vec<Emote> {
    let defaults: Option<Vec<String>> =
        json["default_sets"].as_array().map(|ids| ids.iter().map(Value::to_string).collect());
    let Some(sets) = json["sets"].as_object() else {
        return Vec::new();
    };
    // Some sets are only for those who support FFZ.
    let supporters = |id: &str| {
        let logins = json["users"][id].as_array()?.iter().filter_map(Value::as_str);
        Some(Arc::new(logins.map(str::to_owned).collect::<HashSet<_>>()))
    };
    sets.iter()
        .filter_map(|(id, set)| {
            let everyone = defaults.as_ref().is_none_or(|d| d.contains(id));
            let only_for = if everyone { None } else { Some(supporters(id)?) };
            Some(set["emoticons"].as_array()?.iter().map(move |e| (e, only_for.clone())))
        })
        .flatten()
        .filter_map(|(e, only_for)| {
            let flags = e["modifier_flags"].as_u64().unwrap_or(0) as u32;
            let effects = if e["modifier"] == true { flags & effect::KNOWN } else { 0 };
            if e["modifier"] == true && effects == 0 {
                return None;
            }
            let animated = e["animated"].is_object();
            let urls = if animated { &e["animated"] } else { &e["urls"] };
            let url = |keys: [&str; 3]| {
                let url = keys.iter().find_map(|k| text(urls, k))?;
                Some(if animated { format!("{url}.webp") } else { url.to_owned() })
            };
            let id = e["id"].to_string();
            let (url_2x, url_4x) = (url(["2", "1", "4"])?, url(["4", "2", "1"])?);
            let mut emote = Emote::new(Provider::Ffz, &id, text(e, "name")?, &url_2x, &url_4x);
            emote.size = size(e);
            emote.effects = effects;
            emote.only_for = only_for;
            Some(emote)
        })
        .collect()
}

fn parse_7tv(json: &Value) -> Vec<Emote> {
    const ZERO_WIDTH: u64 = 1;
    let list = json["emotes"].as_array().or_else(|| json["emote_set"]["emotes"].as_array());
    list.into_iter()
        .flatten()
        .filter_map(|e| {
            let host = text(&e["data"]["host"], "url")?;
            let url = |scale| format!("https:{host}/{scale}.webp");
            let mut emote = Emote::new(
                Provider::SevenTv,
                text(e, "id")?,
                text(e, "name")?,
                &url("2x"),
                &url("4x"),
            );
            let files = e["data"]["host"]["files"].as_array();
            emote.size = files.and_then(|f| size(f.iter().find(|f| f["name"] == "2x.webp")?));
            emote.zero_width = e["flags"].as_u64().unwrap_or(0) & ZERO_WIDTH != 0;
            Some(emote)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_each_provider() {
        let bttv = parse_bttv(&json!({
            "channelEmotes": [{"id": "a", "code": "One"}],
            "sharedEmotes": [{"id": "b", "code": "Two"}]
        }));
        assert_eq!(bttv.len(), 2);
        assert_eq!(bttv[1].url_2x, "https://cdn.betterttv.net/emote/b/2x.webp");
        assert_eq!(parse_bttv(&json!([{"id": "a", "code": ":tf:"}])).len(), 1);

        let ffz = parse_ffz(&json!({"default_sets": [3], "users": {"5": ["ann"]}, "sets": {
            "3": {"emoticons": [
                {"id": 9, "name": "Still", "urls": {"1": "u1"}},
                {"id": 10, "name": "Moves", "urls": {"1": "s"}, "animated": {"1": "a1", "2": "a2"}},
                {"id": 11, "name": "ffzW", "modifier": true, "modifier_flags": 9,
                    "urls": {"1": "u"}},
                {"id": 13, "name": "Unknown", "modifier": true, "urls": {"1": "u"}}
            ]},
            "5": {"emoticons": [{"id": 14, "name": "ffzSpin", "modifier": true,
                "modifier_flags": 129, "urls": {"1": "u"}}]},
            "4": {"emoticons": [{"id": 12, "name": "NotGlobal", "urls": {"1": "u"}}]}
        }}));
        let names: Vec<_> = ffz.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Still", "Moves", "ffzW", "ffzSpin"]);
        let effects: Vec<_> = ffz.iter().map(|e| e.effects).collect();
        assert_eq!(effects, [0, 0, effect::GROW_X, effect::ROTATE]);
        assert!(ffz[2].works_for("bob") && !ffz[3].works_for("bob") && ffz[3].works_for("ann"));
        assert_eq!((ffz[0].url_2x.as_str(), ffz[1].url_2x.as_str()), ("u1", "a2.webp"));

        let seven = parse_7tv(&json!({"emote_set": {"emotes": [
            {"id": "x", "name": "Snow", "flags": 1, "data": {"host": {"url": "//cdn/x",
                "files": [{"name": "2x.webp", "width": 96, "height": 64}]}}}
        ]}}));
        assert!(seven[0].zero_width);
        assert_eq!(seven[0].size, Some((96, 64)));
        assert_eq!(seven[0].url_4x, "https://cdn/x/4x.webp");
        // A channel without 7TV emotes has a null set.
        assert!(parse_7tv(&json!({"emote_set": null})).is_empty());
    }
}
