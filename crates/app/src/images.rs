//! Decoded emotes, capped in memory. Only what is painted is ever requested.

use crate::effects::{Look, bake};
use chat_core::{Command, Emote, badges::BadgeArt, cache::CappedCache, images::Decoded};
use gpui::RenderImage;
use image::{Delay, Frame};
use std::{collections::HashMap, rc::Rc, sync::Arc, time::Instant};

/// Anything painted this recently counts as visible and is never dropped.
const VISIBLE_MS: u64 = 2_000;
const RETRY_MS: u64 = 60_000;

pub struct Picture {
    pub image: Arc<RenderImage>,
    /// When each frame ends, in ms from the start of the loop.
    ends: Vec<u64>,
}

impl Picture {
    /// Every copy of an emote shows the same frame at the same time.
    pub fn frame_at(&self, now: u64) -> usize {
        let Some(&total) = self.ends.last().filter(|_| self.ends.len() > 1) else { return 0 };
        let at = now % total.max(1);
        self.ends.partition_point(|end| *end <= at).min(self.ends.len() - 1)
    }

    pub fn animated(&self) -> bool {
        self.ends.len() > 1
    }
}

enum Slot {
    Loading,
    Ready(Rc<Picture>),
    Failed { at: u64 },
}

/// The emote, which frame of it, what was done to it, and its shape in percent.
type Change = (String, usize, Look, u32);

pub struct ImageStore {
    cache: CappedCache<String, Slot>,
    /// Frames that an effect changed, and how much larger that made them.
    changed: CappedCache<Change, (Arc<RenderImage>, [f32; 2])>,
    /// Width divided by height, once known. Kept after the picture is dropped.
    aspects: HashMap<String, f32>,
    /// Goes up when an aspect turned out different from what rows assumed.
    pub aspect_revision: u64,
    /// The height, in physical pixels, that pictures are decoded at.
    height: u32,
    started: Instant,
    send: Rc<dyn Fn(Command)>,
}

impl ImageStore {
    pub fn new(cap_mb: usize, send: Rc<dyn Fn(Command)>) -> Self {
        Self {
            cache: CappedCache::new(cap_mb << 20),
            changed: CappedCache::new(16 << 20),
            aspects: HashMap::new(),
            aspect_revision: 0,
            height: 0,
            started: Instant::now(),
            send,
        }
    }

    pub fn set_cap_mb(&mut self, cap: usize) {
        self.cache.set_cap(cap << 20);
    }

    pub fn now(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    pub fn megabytes(&self) -> f64 {
        (self.cache.bytes() + self.changed.bytes()) as f64 / (1 << 20) as f64
    }

    pub fn count(&self) -> usize {
        self.cache.len()
    }

    /// `None` until the emote's size is known.
    pub fn aspect(&self, emote: &Emote) -> Option<f32> {
        let given = emote.size.map(|(w, h)| w as f32 / h as f32);
        given.or_else(|| self.aspects.get(&emote.url_2x).copied()).map(|a| a.clamp(0.2, 8.))
    }

    /// Like [`Self::get`], for a badge.
    pub fn badge(&mut self, art: &BadgeArt, height: u32) -> Option<Rc<Picture>> {
        // The small one is 36 px tall.
        let url = if height > 40 { &art.url_4x } else { &art.url_2x };
        self.fetch(url, url, height)
    }

    /// The picture if it is loaded; otherwise asks for it. `height` is in
    /// physical pixels.
    pub fn get(&mut self, emote: &Emote, height: u32) -> Option<Rc<Picture>> {
        let large = height.max(self.height) > 72;
        let url = if large { &emote.url_4x } else { &emote.url_2x };
        self.fetch(&emote.url_2x, url, height)
    }

    fn fetch(&mut self, key: &str, url: &str, height: u32) -> Option<Rc<Picture>> {
        if height > self.height {
            // Sharper pictures are needed (larger text or a denser display).
            self.height = height;
            self.cache.clear();
            self.changed.clear();
        }
        let now = self.now();
        match self.cache.get(&key.to_owned(), now) {
            Some(Slot::Ready(picture)) => return Some(picture.clone()),
            Some(Slot::Loading) => return None,
            Some(Slot::Failed { at }) if now - at < RETRY_MS => return None,
            _ => {}
        }
        self.cache.insert(key.to_owned(), Slot::Loading, 0, now);
        (self.send)(Command::LoadImage { key: key.into(), url: url.into(), height: self.height });
        None
    }

    /// One frame of an emote with an effect that needs other pixels. `shape` is
    /// its width divided by its height as it is drawn.
    pub fn changed(
        &mut self,
        emote: &Emote,
        picture: &Picture,
        frame: usize,
        look: Look,
        shape: f32,
    ) -> (Arc<RenderImage>, [f32; 2]) {
        let percent = (shape * 100.).round() as u32;
        let (key, now) = ((emote.url_2x.clone(), frame, look, percent), self.now());
        if let Some(done) = self.changed.get(&key, now) {
            return done.clone();
        }
        let size = picture.image.size(frame);
        let size = (size.width.0 as u32, size.height.0 as u32);
        let pixels = picture.image.as_bytes(frame).unwrap_or_default();
        let stretch = shape * size.1 as f32 / size.0 as f32;
        let (image, larger) = bake(pixels, size, look, stretch);
        let bytes = image.as_raw().len();
        let image = Arc::new(RenderImage::new(vec![Frame::new(image)]));
        self.changed.insert(key, (image.clone(), larger), bytes, now);
        self.changed.trim(now.saturating_sub(VISIBLE_MS));
        (image, larger)
    }

    pub fn loaded(&mut self, key: String, height: u32, result: anyhow::Result<Decoded>) {
        if height != self.height {
            return;
        }
        let now = self.now();
        let Ok(decoded) = result else {
            self.cache.insert(key, Slot::Failed { at: now }, 0, now);
            return;
        };
        let aspect = decoded.width as f32 / decoded.height.max(1) as f32;
        if self.aspects.insert(key.clone(), aspect) != Some(aspect) && aspect != 1. {
            self.aspect_revision += 1;
        }
        let bytes = decoded.bytes();
        let mut end = 0;
        let mut ends = Vec::with_capacity(decoded.frames.len());
        let frames: Vec<_> = decoded
            .frames
            .into_iter()
            .map(|f| {
                end += u64::from(f.delay_ms);
                ends.push(end);
                Frame::from_parts(f.bgra, 0, 0, Delay::from_numer_denom_ms(f.delay_ms, 1))
            })
            .collect();
        let picture = Picture { image: Arc::new(RenderImage::new(frames)), ends };
        self.cache.insert(key, Slot::Ready(Rc::new(picture)), bytes, now);
        self.cache.trim(now.saturating_sub(VISIBLE_MS));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chat_core::{Provider, images::DecodedFrame};
    use image::RgbaImage;
    use std::cell::RefCell;

    fn decoded(width: u32, delays: &[u32]) -> Decoded {
        let frame = |&delay_ms| DecodedFrame { bgra: RgbaImage::new(width, 10), delay_ms };
        Decoded { width, height: 10, frames: delays.iter().map(frame).collect() }
    }

    #[test]
    fn asks_once_and_remembers_the_shape() {
        let asked = Rc::new(RefCell::new(0));
        let count = asked.clone();
        let mut store = ImageStore::new(1, Rc::new(move |_| *count.borrow_mut() += 1));
        let emote = Emote::new(Provider::Bttv, "1", "wide", "u", "u4");
        assert!(store.get(&emote, 56).is_none() && store.get(&emote, 56).is_none());
        assert_eq!((*asked.borrow(), store.aspect(&emote)), (1, None));

        store.loaded("u".into(), 56, Ok(decoded(30, &[50, 100])));
        let picture = store.get(&emote, 56).unwrap();
        assert_eq!((store.aspect(&emote), store.aspect_revision), (Some(3.), 1));
        let frames: Vec<_> = [0, 49, 50, 149, 150].map(|t| picture.frame_at(t)).into();
        assert_eq!(frames, [0, 0, 1, 1, 0]);

        // A larger size reloads; an answer for the old size is ignored.
        assert!(store.get(&emote, 112).is_none());
        store.loaded("u".into(), 56, Ok(decoded(30, &[50])));
        assert!(store.get(&emote, 112).is_none());
        store.loaded("u".into(), 112, Err(anyhow::anyhow!("offline")));
        assert!(store.get(&emote, 112).is_none());
        assert_eq!(*asked.borrow(), 2, "a failure is not retried at once");
    }
}
