//! Inline GIFs. Keep the compressed source and decode at most one new frame
//! per paint. image's iterator handles partial frames and GIF disposal.
use super::{egui, Picture};
use base64::{engine::general_purpose::STANDARD, Engine};
use image::{codecs::gif::GifDecoder, AnimationDecoder, ImageDecoder};
use std::{
    cell::RefCell,
    collections::HashMap,
    io::{Cursor, Read},
    path::Path,
    sync::Arc,
    time::Duration,
};

const MAX_BYTES: usize = 16 << 20;
const MAX_PIXELS: u64 = 4_000_000;

pub(super) fn read(path: &Path) -> Option<Vec<u8>> {
    let file = std::fs::File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_BYTES as u64 {
        return None;
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= MAX_BYTES).then_some(bytes)
}

fn decoder(bytes: Arc<[u8]>) -> Option<GifDecoder<Cursor<Arc<[u8]>>>> {
    if bytes.len() > MAX_BYTES {
        return None;
    }
    let mut decoder = GifDecoder::new(Cursor::new(bytes)).ok()?;
    let (w, h) = decoder.dimensions();
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > MAX_PIXELS {
        return None;
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(64 << 20);
    decoder.set_limits(limits).ok()?;
    Some(decoder)
}

pub(super) fn picture(bytes: Vec<u8>, scale: f32, fit: bool) -> Option<Picture> {
    let bytes: Arc<[u8]> = bytes.into();
    let first = decoder(bytes.clone())?
        .into_frames()
        .next()?
        .ok()?
        .into_buffer();
    let size = [first.width() as usize, first.height() as usize];
    let mut p = Picture::from_rgba(
        0,
        "붙여 넣은 GIF".into(),
        first.into_raw(),
        size,
        scale,
        fit,
    );
    p.gif = Some(bytes);
    Some(p)
}

/// Only accept a standalone embedded image. Never fetch an HTML URL or
/// discard surrounding text, even when a fragment contains several images.
pub(super) fn embedded(html: &str, text: &str) -> Option<Vec<u8>> {
    if html.len() > 24 << 20
        || !html
            .as_bytes()
            .windows(15)
            .any(|s| s.eq_ignore_ascii_case(b"data:image/gif;"))
    {
        return None;
    }
    let doc = scraper::Html::parse_document(html);
    let body = doc.select(&scraper::Selector::parse("body").ok()?).next()?;
    if body.text().any(|t| !t.trim().is_empty()) {
        return None;
    }
    let selector = scraper::Selector::parse("img").ok()?;
    let mut imgs = body.select(&selector);
    let img = imgs.next()?;
    if imgs.next().is_some()
        || (!text.trim().is_empty() && text.trim() != img.attr("alt").unwrap_or("").trim())
    {
        return None;
    }
    let (prefix, data) = img.attr("src")?.split_once(',')?;
    if !prefix.eq_ignore_ascii_case("data:image/gif;base64") {
        return None;
    }
    let bytes = STANDARD.decode(data.trim()).ok()?;
    (bytes.len() <= MAX_BYTES).then_some(bytes)
}

pub(super) fn clipboard(
    c: &mut crate::clipboard_copy::Clipboard,
    scale: f32,
    fit: bool,
) -> Option<Picture> {
    #[cfg(all(windows, not(test)))]
    for name in ["GIF", "image/gif", "GIF89a", "FileContents"] {
        if let Some(p) =
            crate::clipboard_html::imp::read(name, MAX_BYTES).and_then(|b| picture(b, scale, fit))
        {
            return Some(p);
        }
    }
    // arboard's Windows file_list reads CF_HDROP.
    if let Ok(paths) = c.get().file_list() {
        if let [path] = paths.as_slice() {
            if path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("gif"))
            {
                if let Some(p) = read(path).and_then(|b| picture(b, scale, fit)) {
                    return Some(p);
                }
            }
        }
    }
    let html = super::clipboard_html_source()?;
    picture(embedded(&html, "")?, scale, fit)
}

// Frames is not Send. Keep it on the painting thread, out of clones made
// for undo or persistence. A stopped or corrupt stream schedules no repaints.
thread_local! {
    static PLAYERS: RefCell<HashMap<u64, Player>> = RefCell::new(HashMap::new());
}

struct Player {
    bytes: Arc<[u8]>,
    frames: image::Frames<'static>,
    count: usize,
    due: f64,
    used: f64,
}

impl Player {
    fn open(p: &Picture) -> Option<Self> {
        let bytes = match &p.gif {
            Some(b) => b.clone(),
            None => read(&crate::storage::find_image(&p.file)?)?.into(),
        };
        let stream = decoder(bytes.clone())?;
        if stream.dimensions() != (p.width as u32, p.height as u32) {
            return None;
        }
        Some(Self {
            bytes,
            frames: stream.into_frames(),
            count: 0,
            due: 0.,
            used: 0.,
        })
    }

    fn next(&mut self) -> Option<image::Frame> {
        match self.frames.next() {
            Some(f) => {
                self.count += 1;
                f.ok()
            }
            None if self.count > 1 => {
                self.frames = decoder(self.bytes.clone())?.into_frames();
                self.count = 1;
                self.frames.next()?.ok()
            }
            None => None,
        }
    }

    fn paint(&mut self, texture: &mut egui::TextureHandle, now: f64) -> Option<Duration> {
        self.used = now;
        if self.due <= now {
            let Some(frame) = self.next() else {
                self.due = f64::INFINITY;
                return None;
            };
            let delay: Duration = frame.delay().into();
            self.due = now + delay.as_secs_f64().max(0.03);
            let image = egui::ColorImage::from_rgba_unmultiplied(texture.size(), frame.buffer());
            texture.set(image, egui::TextureOptions::LINEAR);
        }
        self.due
            .is_finite()
            .then(|| Duration::from_secs_f64(self.due - now))
    }
}

pub(super) fn animate(ctx: &egui::Context, p: &mut Picture) {
    let (focused, now) = ctx.input(|i| (i.focused && i.viewport().focused != Some(false), i.time));
    if !focused {
        return;
    }
    PLAYERS.with_borrow_mut(|players| {
        let player = match players.entry(p.instance) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => {
                let Some(player) = Player::open(p) else {
                    return;
                };
                e.insert(player)
            }
        };
        if let Some(delay) = player.paint(p.texture.as_mut().unwrap(), now) {
            ctx.request_repaint_after(delay);
        }
    });
}

pub(super) fn release(now: f64) {
    PLAYERS.with_borrow_mut(|players| players.retain(|_, p| now - p.used < 10.));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn two_frames() -> Vec<u8> {
        let mut bytes = vec![];
        let mut encoder = image::codecs::gif::GifEncoder::new(&mut bytes);
        for red in [0, 255] {
            encoder
                .encode_frame(image::Frame::from_parts(
                    image::RgbaImage::from_pixel(1, 1, image::Rgba([red, 0, 0, 255])),
                    0,
                    0,
                    image::Delay::from_numer_denom_ms(100, 1),
                ))
                .unwrap();
        }
        drop(encoder);
        bytes
    }

    #[test]
    fn gif_requires_a_standalone_image_and_bounded_dimensions() {
        let mut bytes = two_frames();
        let tag = format!(
            "<img src='data:image/gif;base64,{}' alt='점'>",
            STANDARD.encode(&bytes)
        );
        assert_eq!(embedded(&tag, "점").unwrap(), bytes);
        assert!(embedded(&tag, "other").is_none());
        assert!(embedded(&format!("before{tag}"), "").is_none());
        assert!(embedded(&format!("{tag}{tag}"), "").is_none());
        bytes[6..10].fill(255);
        assert!(picture(bytes, 1., true).is_none());
    }

    #[test]
    fn gif_advances_only_in_a_focused_window() {
        let mut p = picture(two_frames(), 1., true).unwrap();
        let ctx = egui::Context::default();
        p.texture = Some(ctx.load_texture("gif", p.color_image().unwrap(), Default::default()));
        let id = p.texture.as_ref().unwrap().id();
        let mut tick = |time, focused| {
            let input = egui::RawInput {
                time: Some(time),
                focused,
                ..Default::default()
            };
            let out = ctx.run(input, |ctx| animate(ctx, &mut p));
            out.textures_delta
                .set
                .into_iter()
                .find_map(|(key, delta)| match delta.image {
                    egui::ImageData::Color(image) if key == id => Some(image.pixels[0].r()),
                    _ => None,
                })
        };
        assert_eq!(tick(1., true), Some(0));
        assert_eq!(tick(1.04, true), None);
        assert_eq!(tick(1.2, false), None);
        assert_eq!(tick(1.3, true), Some(255));
        assert_eq!(tick(1.5, true), Some(0));
        release(20.);
        assert!(PLAYERS.with_borrow(|players| players.is_empty()));
    }

    #[test]
    fn gif_survives_saving_and_reloading() {
        use crate::composer::Block;
        let dir = std::env::temp_dir().join(format!("ohmemojang-gif-{}", std::process::id()));
        let mut app = crate::App::sample(chrono::NaiveDate::from_ymd_opt(2026, 11, 11).unwrap());
        let bytes = two_frames();
        let p = picture(bytes.clone(), 1., true).unwrap();
        let n = &mut app.data.notes[0];
        n.document.tabs[0]
            .blocks
            .push(Block::Picture(p.duplicate()));
        n.body.push(crate::composer::placeholder(0));
        let snapshot = app.snapshot(&dir);
        crate::storage::use_image_dir(&dir);
        app.restore(&snapshot);
        let Block::Picture(p) = app.data.notes[0].document.tabs[0].blocks.last().unwrap() else {
            panic!()
        };
        assert!(p.gif.is_none() && p.pixels.is_empty() && p.file.ends_with(".gif"));
        assert_eq!(&*p.rgba(), &[0, 0, 0, 255]);
        let mut player = Player::open(p).unwrap();
        assert_eq!(&*player.bytes, bytes);
        assert_eq!(player.next().unwrap().buffer()[(0, 0)][0], 0);
        assert_eq!(player.next().unwrap().buffer()[(0, 0)][0], 255);
        let _ = std::fs::remove_file(dir.join("images").join(&p.file));
    }
}
