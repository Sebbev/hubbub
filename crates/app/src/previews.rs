//! Pictures of what live channels show now. Unlike emotes these change, so they
//! are asked for again after a while and never kept on disk.

use chat_core::{Command, helix::Stream, images::Decoded};
use gpui::RenderImage;
use image::Frame;
use std::{
    collections::HashMap,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

/// Twitch makes a new one about this often.
const FRESH: Duration = Duration::from_secs(300);
const RETRY: Duration = Duration::from_secs(60);

struct Preview {
    image: Option<Arc<RenderImage>>,
    asked: Instant,
}

pub struct Previews {
    /// By channel.
    all: HashMap<String, Preview>,
    send: Rc<dyn Fn(Command)>,
}

impl Previews {
    pub fn new(send: Rc<dyn Fn(Command)>) -> Self {
        Self { all: HashMap::new(), send }
    }

    /// The latest one there is; asks for a newer one when it is time. `height`
    /// is in physical pixels.
    pub fn get(&mut self, stream: &Stream, height: u32, now: Instant) -> Option<Arc<RenderImage>> {
        let known = self.all.get(&stream.login);
        let wait = if known.is_some_and(|p| p.image.is_some()) { FRESH } else { RETRY };
        let image = known.and_then(|p| p.image.clone());
        let due = known.is_none_or(|p| now.duration_since(p.asked) >= wait);
        if due && !stream.preview.is_empty() {
            let url = stream.preview.replace("{width}", "320").replace("{height}", "180");
            let login = stream.login.clone();
            self.all.insert(login.clone(), Preview { image: image.clone(), asked: now });
            (self.send)(Command::LoadPreview { login, url, height });
        }
        image
    }

    /// Returns the one it replaces, which still has to be taken off the GPU.
    pub fn loaded(
        &mut self,
        login: &str,
        result: anyhow::Result<Decoded>,
    ) -> Option<Arc<RenderImage>> {
        let preview = self.all.get_mut(login)?;
        // After a failure the old one is better than nothing.
        let frame = result.ok()?.frames.into_iter().next()?;
        let image = RenderImage::new(vec![Frame::new(frame.bgra)]);
        preview.image.replace(Arc::new(image))
    }

    /// Forgets the other channels, and returns their pictures like [`Self::loaded`].
    pub fn keep(&mut self, wanted: impl Fn(&str) -> bool) -> Vec<Arc<RenderImage>> {
        let gone = self.all.extract_if(|login, _| !wanted(login));
        gone.filter_map(|(_, preview)| preview.image).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chat_core::images::DecodedFrame;
    use image::RgbaImage;
    use std::cell::RefCell;

    #[test]
    fn asks_again_when_it_is_time_and_keeps_the_old_one_until_then() {
        let asked = Rc::new(RefCell::new(Vec::new()));
        let log = asked.clone();
        let mut previews = Previews::new(Rc::new(move |command| {
            if let Command::LoadPreview { url, .. } = command {
                log.borrow_mut().push(url);
            }
        }));
        let stream = Stream {
            login: "ann".into(),
            name: "Ann".into(),
            title: String::new(),
            game: String::new(),
            viewers: 1,
            since: String::new(),
            preview: "https://x/ann-{width}x{height}.jpg".into(),
        };
        let picture = || {
            let frames = vec![DecodedFrame { bgra: RgbaImage::new(16, 9), delay_ms: 0 }];
            Ok(Decoded { width: 16, height: 9, frames })
        };
        let start = Instant::now();
        assert!(previews.get(&stream, 63, start).is_none());
        assert!(previews.get(&stream, 63, start).is_none());
        assert_eq!(*asked.borrow(), ["https://x/ann-320x180.jpg"]);
        assert!(previews.loaded("ann", picture()).is_none(), "there was none before");

        assert!(previews.get(&stream, 63, start + RETRY).is_some());
        assert_eq!(asked.borrow().len(), 1);
        assert!(previews.get(&stream, 63, start + FRESH).is_some(), "the old one meanwhile");
        assert_eq!(asked.borrow().len(), 2);
        assert!(previews.loaded("ann", Err(anyhow::anyhow!("offline"))).is_none());
        assert!(previews.get(&stream, 63, start + FRESH).is_some(), "also when that fails");
        assert!(previews.loaded("ann", picture()).is_some(), "the old one, to clean up");

        assert_eq!(previews.keep(|login| login != "ann").len(), 1);
        assert!(previews.loaded("ann", picture()).is_none(), "too late");
        assert!(previews.all.is_empty());
    }
}
