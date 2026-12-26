//! Downloads, disk-caches and decodes emote images at the size they are shown.

use anyhow::{Context, Result, bail};
use image::{
    AnimationDecoder, ImageDecoder, ImageFormat, RgbaImage,
    codecs::{gif::GifDecoder, webp::WebPDecoder},
    imageops::{self, FilterType},
};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Cursor,
    path::{Path, PathBuf},
    time::SystemTime,
};

pub struct DecodedFrame {
    /// Tightly packed BGRA, which is what GPUs on every platform want.
    pub bgra: RgbaImage,
    pub delay_ms: u32,
}

pub struct Decoded {
    pub width: u32,
    pub height: u32,
    pub frames: Vec<DecodedFrame>,
}

impl Decoded {
    pub fn bytes(&self) -> usize {
        self.frames.iter().map(|f| f.bgra.as_raw().len()).sum()
    }
}

const MAX_DOWNLOAD: usize = 8 * 1024 * 1024;
const MAX_SIDE: u32 = 4096;
const MAX_FRAMES: usize = 1000;

pub async fn load(
    http: &reqwest::Client,
    dir: &Path,
    url: &str,
    target_height: u32,
) -> Result<Decoded> {
    let path = cache_path(dir, url);
    let data = match fs::read(&path) {
        Ok(data) => data,
        Err(_) => {
            let data = download(http, url).await?;
            write_atomic(&path, &data).ok();
            data
        }
    };
    let decoded = tokio::task::spawn_blocking(move || decode(&data, target_height)).await?;
    if decoded.is_err() {
        // Don't keep a broken download around.
        fs::remove_file(&path).ok();
    }
    decoded
}

/// For pictures that change while their address stays the same.
pub async fn load_fresh(http: &reqwest::Client, url: &str, target_height: u32) -> Result<Decoded> {
    let data = download(http, url).await?;
    tokio::task::spawn_blocking(move || decode(&data, target_height)).await?
}

async fn download(http: &reqwest::Client, url: &str) -> Result<Vec<u8>> {
    let mut response = http.get(url).send().await?.error_for_status()?;
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        data.extend_from_slice(&chunk);
        if data.len() > MAX_DOWNLOAD {
            bail!("image is too large");
        }
    }
    Ok(data)
}

fn cache_path(dir: &Path, url: &str) -> PathBuf {
    let hash = Sha256::digest(url.as_bytes());
    dir.join(hash.iter().take(16).map(|b| format!("{b:02x}")).collect::<String>())
}

fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let temp = path.with_extension("tmp");
    fs::write(&temp, data)?;
    fs::rename(temp, path)?;
    Ok(())
}

pub fn decode(data: &[u8], target_height: u32) -> Result<Decoded> {
    let format = image::guess_format(data).context("unknown image format")?;
    let frames = match format {
        ImageFormat::Gif => {
            let decoder = GifDecoder::new(Cursor::new(data))?;
            check_size(decoder.dimensions())?;
            animation(decoder, target_height)?
        }
        ImageFormat::WebP => {
            let decoder = WebPDecoder::new(Cursor::new(data))?;
            check_size(decoder.dimensions())?;
            if decoder.has_animation() { animation(decoder, target_height)? } else { vec![] }
        }
        _ => vec![],
    };
    let frames = if frames.is_empty() {
        let reader = image::ImageReader::with_format(Cursor::new(data), format);
        check_size(reader.into_dimensions()?)?;
        let still = image::load_from_memory_with_format(data, format)?.into_rgba8();
        vec![DecodedFrame { bgra: finish(still, target_height), delay_ms: 0 }]
    } else {
        frames
    };
    let (width, height) = frames[0].bgra.dimensions();
    Ok(Decoded { width, height, frames })
}

fn check_size((width, height): (u32, u32)) -> Result<()> {
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        bail!("unreasonable image size {width}x{height}");
    }
    Ok(())
}

/// Frames are shrunk one by one, so the full-size animation never sits in memory.
fn animation<'a>(decoder: impl AnimationDecoder<'a>, height: u32) -> Result<Vec<DecodedFrame>> {
    decoder
        .into_frames()
        .take(MAX_FRAMES)
        .map(|frame| {
            let frame = frame?;
            let (num, den) = frame.delay().numer_denom_ms();
            // Browsers treat very short delays as 100 ms, and emotes rely on that.
            let delay = num.checked_div(den).unwrap_or(0);
            let delay_ms = if delay <= 10 { 100 } else { delay };
            Ok(DecodedFrame { bgra: finish(frame.into_buffer(), height), delay_ms })
        })
        .collect()
}

fn finish(image: RgbaImage, target_height: u32) -> RgbaImage {
    let (width, height) = image.dimensions();
    let mut image = if height > target_height {
        let width = (width as f32 * target_height as f32 / height as f32).round().max(1.) as u32;
        imageops::resize(&image, width, target_height, FilterType::Triangle)
    } else {
        image
    };
    image.pixels_mut().for_each(|p| p.0.swap(0, 2));
    image
}

/// Deletes the oldest files until the folder is under `cap` bytes.
pub fn prune_disk(dir: &Path, cap: u64) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    let mut files: Vec<_> = entries
        .flatten()
        .filter_map(|e| {
            let meta = e.metadata().ok().filter(|m| m.is_file())?;
            Some((meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), meta.len(), e.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort_unstable();
    for (_, len, path) in files {
        if total <= cap {
            break;
        }
        if fs::remove_file(path).is_ok() {
            total -= len;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Delay, Frame, codecs::gif::GifEncoder};

    #[test]
    fn decodes_and_shrinks_animations() {
        let mut gif = Vec::new();
        {
            let mut encoder = GifEncoder::new(&mut gif);
            for (color, ms) in [([255, 0, 0, 255], 50), ([0, 255, 0, 255], 0)] {
                let image = RgbaImage::from_pixel(200, 100, image::Rgba(color));
                let delay = Delay::from_numer_denom_ms(ms, 1);
                encoder.encode_frame(Frame::from_parts(image, 0, 0, delay)).unwrap();
            }
        }
        let decoded = decode(&gif, 50).unwrap();
        assert_eq!((decoded.width, decoded.height, decoded.frames.len()), (100, 50, 2));
        assert_eq!(decoded.frames[0].bgra.get_pixel(5, 5).0, [0, 0, 255, 255], "red as BGRA");
        assert_eq!((decoded.frames[0].delay_ms, decoded.frames[1].delay_ms), (50, 100));
        assert_eq!(decoded.bytes(), 100 * 50 * 4 * 2);
        assert!(decode(b"not an image", 50).is_err());
    }
}
