//! Synthetic animated emotes, all driven by one shared clock.

use chat_core::sim::Rng;
use gpui::RenderImage;
use image::{Delay, Frame, RgbaImage};
use std::{sync::Arc, time::Duration};

const FRAME_MS: u32 = 40;

pub struct Emote {
    pub image: Arc<RenderImage>,
    /// Width divided by height; emotes share a height but not a width.
    pub aspect: f32,
    frames: usize,
}

impl Emote {
    /// Every copy of an emote shows the same frame, so it needs one GPU tile.
    pub fn frame_at(&self, clock: Duration) -> usize {
        (clock.as_millis() / FRAME_MS as u128) as usize % self.frames
    }
}

pub fn generate(count: usize, frames: usize, height: u32, animated_pct: usize) -> Vec<Emote> {
    let mut rng = Rng::new(7);
    (0..count)
        .map(|_| {
            let aspect = [1.0, 1.0, 1.0, 1.5, 3.0][rng.below(5)];
            let frames = if rng.below(100) < animated_pct { frames.max(1) } else { 1 };
            let color =
                [rng.below(200) as u8 + 55, rng.below(200) as u8 + 55, rng.below(256) as u8];
            let width = (height as f32 * aspect) as u32;
            let rendered: Vec<Frame> =
                (0..frames).map(|f| draw(width, height, f as f32 / frames as f32, color)).collect();
            Emote { image: Arc::new(RenderImage::new(rendered)), aspect, frames }
        })
        .collect()
}

/// A spinning two-tone disc with a transparent background.
fn draw(width: u32, height: u32, phase: f32, [b, g, r]: [u8; 3]) -> Frame {
    let (cx, cy) = (width as f32 / 2.0, height as f32 / 2.0);
    let buffer = RgbaImage::from_fn(width, height, |x, y| {
        let (dx, dy) = ((x as f32 - cx) / cx, (y as f32 - cy) / cy);
        if dx * dx + dy * dy > 1.0 {
            return image::Rgba([0, 0, 0, 0]);
        }
        let turn = dy.atan2(dx) / std::f32::consts::TAU + 0.5;
        let lit = ((turn + phase) * 4.0) as u32 % 2 == 0;
        // RenderImage holds BGRA.
        if lit { image::Rgba([b, g, r, 255]) } else { image::Rgba([b / 3, g / 3, r / 3, 255]) }
    });
    Frame::from_parts(buffer, 0, 0, Delay::from_numer_denom_ms(FRAME_MS, 1))
}
