//! Emoji are text. Replace only their visible ink, in the text's own layer.
//! Layout and editing use the original scalar offsets, even with color disabled.
use crate::desktop::Desktop;
use eframe::egui::{
    self,
    epaint::{
        text::{Fonts, LayoutJob},
        textures::TextureManager,
        TextShape,
    },
    mutex::{Mutex, RwLock},
    Color32, ColorImage, FontId, Pos2, Rect, Shape, TextureHandle, TextureOptions, Vec2,
};
use std::{
    collections::HashMap,
    sync::{mpsc, Arc},
    time::Duration,
};

fn scale(d: &Desktop) -> u16 {
    d.emoji_size.clamp(80, 150)
}

fn color_id() -> egui::Id {
    egui::Id::new("emoji.color")
}

pub fn sync(ctx: &egui::Context, d: &Desktop) {
    let percent = scale(d);
    if ctx.fonts(Fonts::emoji_scale) != percent
        || ctx.data(|data| data.get_temp::<bool>(color_id())) != Some(d.color_emoji)
    {
        ctx.data_mut(|data| data.insert_temp(color_id(), d.color_emoji));
        ctx.set_emoji_scale(percent);
        for id in ctx.input(|i| i.raw.viewports.keys().copied().collect::<Vec<_>>()) {
            ctx.request_repaint_of(id);
        }
    }
}

pub fn install(ctx: &egui::Context, d: &Desktop) {
    ctx.set_emoji_scale(scale(d));
    ctx.data_mut(|data| data.insert_temp(color_id(), d.color_emoji));
    let cache = Mutex::new(Cache::default());
    ctx.on_end_pass(
        "OhMemoJang color emoji",
        Arc::new(move |ctx| {
            let fonts = ctx.fonts(Clone::clone);
            if fonts.emoji_scale() == 0 {
                return;
            }
            let textures = ctx.tex_manager();
            let mut cache = cache.lock();
            cache.color = ctx
                .data(|data| data.get_temp::<bool>(color_id()))
                .unwrap_or(true);
            cache.tick += 1;
            cache.pending = false;
            // Do not re-enter the Context while the graphics lock is held.
            ctx.graphics_mut(|layers| {
                layers.for_each_shape_mut(|clipped| {
                    cache.paint(&mut clipped.shape, clipped.clip_rect, &textures, &fonts);
                })
            });
            if cache.pending {
                ctx.request_repaint_after(Duration::from_millis(25));
            }
        }),
    );
}

type Textures = Arc<RwLock<TextureManager>>;
type Key = (String, u32);
type Pixels = Option<Vec<u8>>;
struct Request(Key, mpsc::Sender<Pixels>);

enum Tile {
    Waiting(mpsc::Receiver<Pixels>),
    Ready {
        handle: TextureHandle,
        source: Arc<ColorImage>,
        color: bool,
    },
    Missing,
}
struct Entry {
    tile: Tile,
    used: u64,
}
const CAPACITY: usize = 768;
const BYTES: usize = 12 * 1024 * 1024;

#[derive(Default)]
struct Cache {
    color: bool,
    tiles: HashMap<Key, Entry>,
    bytes: usize,
    tick: u64,
    pending: bool,
    worker: Option<mpsc::SyncSender<Request>>,
}

// Keep the same shaped cluster and coverage when color is off. Going back
// to scalar fallback fonts would split ZWJ sequences and skin tones.
fn display_image(source: &Arc<ColorImage>, color: bool) -> Arc<ColorImage> {
    if color {
        return source.clone();
    }
    let mut gray = (**source).clone();
    for p in &mut gray.pixels {
        let y = ((54 * u16::from(p.r()) + 183 * u16::from(p.g()) + 19 * u16::from(p.b()) + 128)
            >> 8) as u8;
        *p = Color32::from_rgba_premultiplied(y, y, y, p.a());
    }
    Arc::new(gray)
}

fn footprint(side: u32) -> usize {
    // Original RGBA plus one resident texture.
    (side * side * 8) as usize
}

impl Cache {
    // A private worker per GUI context. It owns no egui handles, database or
    // viewport. Dropping the context closes the bounded queue.
    fn request(&mut self, key: &Key) -> Option<Tile> {
        if self.worker.is_none() {
            let (send, receive) = mpsc::sync_channel(32);
            std::thread::Builder::new()
                .name("emoji".into())
                .spawn(move || {
                    while let Ok(Request((text, side), reply)) = receive.recv() {
                        let _ = reply.send(crate::emoji_raster::rasterize(&text, side));
                    }
                })
                .ok()?;
            self.worker = Some(send);
        }
        let (tx, rx) = mpsc::channel();
        match self.worker.as_ref()?.try_send(Request(key.clone(), tx)) {
            Ok(()) => Some(Tile::Waiting(rx)),
            Err(mpsc::TrySendError::Full(_)) => {
                self.pending = true;
                None
            }
            Err(mpsc::TrySendError::Disconnected(_)) => Some(Tile::Missing),
        }
    }

    fn texture(&mut self, key: &Key, textures: &Textures) -> Option<egui::TextureId> {
        if !self.tiles.contains_key(key) {
            let bytes = footprint(key.1);
            while self.tiles.len() >= CAPACITY || self.bytes + bytes > BYTES {
                // Never evict a texture still needed by the current pass.
                let oldest = self
                    .tiles
                    .iter()
                    .filter(|(_, v)| v.used != self.tick)
                    .min_by_key(|(_, v)| v.used)?
                    .0
                    .clone();
                self.tiles.remove(&oldest);
                self.bytes -= footprint(oldest.1);
            }
            let tile = self.request(key)?;
            self.bytes += bytes;
            self.tiles.insert(
                key.clone(),
                Entry {
                    tile,
                    used: self.tick,
                },
            );
        }
        let entry = self.tiles.get_mut(key)?;
        entry.used = self.tick;
        if let Tile::Waiting(rx) = &entry.tile {
            entry.tile = match rx.try_recv() {
                Ok(Some(buf)) => {
                    let source = Arc::new(ColorImage::from_rgba_premultiplied(
                        [key.1 as usize; 2],
                        &buf,
                    ));
                    let id = textures.write().alloc(
                        "emoji".into(),
                        display_image(&source, self.color).into(),
                        TextureOptions::LINEAR,
                    );
                    Tile::Ready {
                        handle: TextureHandle::new(textures.clone(), id),
                        source,
                        color: self.color,
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {
                    self.pending = true;
                    return None;
                }
                _ => Tile::Missing,
            };
        }
        match &mut entry.tile {
            Tile::Ready {
                handle,
                source,
                color,
            } => {
                if *color != self.color {
                    handle.set(display_image(source, self.color), TextureOptions::LINEAR);
                    *color = self.color;
                }
                Some(handle.id())
            }
            _ => None,
        }
    }

    fn paint(&mut self, shape: &mut Shape, clip: Rect, textures: &Textures, fonts: &Fonts) {
        if let Shape::Vec(group) = shape {
            for item in group {
                self.paint(item, clip, textures, fonts);
            }
            return;
        }
        let Shape::Text(text) = shape else { return };
        let mut images = vec![];
        for row in &text.galley.rows {
            if text.angle == 0. && !clip.intersects(row.rect.translate(text.pos.to_vec2())) {
                continue;
            }
            for (i, glyph) in row.glyphs.iter().enumerate() {
                if !(1..u8::MAX).contains(&glyph.emoji_len) {
                    continue;
                }
                let Some(group) = row.glyphs.get(i..i + glyph.emoji_len as usize) else {
                    continue;
                };
                let side = glyph.advance_width;
                let rot = egui::emath::Rot2::from_angle(text.angle);
                let center = text.pos + rot * glyph.logical_rect().center().to_vec2();
                let rect = Rect::from_center_size(center, Vec2::splat(side));
                if !clip.intersects(rect) {
                    continue;
                }
                let pixels = (side * text.galley.pixels_per_point)
                    .ceil()
                    .clamp(32., 256.) as u32;
                let key = (
                    group.iter().map(|g| g.chr).collect(),
                    pixels.next_power_of_two(),
                );
                let ink = if let Some(id) = self.texture(&key, textures) {
                    let mut mesh = egui::Mesh::with_texture(id);
                    let tint = Color32::WHITE.gamma_multiply(text.opacity_factor);
                    mesh.add_rect_with_uv(
                        rect,
                        Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 1.)),
                        tint,
                    );
                    if text.angle != 0. {
                        for v in &mut mesh.vertices {
                            v.pos = center + rot * (v.pos - center);
                        }
                    }
                    Shape::mesh(mesh)
                } else {
                    fallback(&key.0, rect, text, fonts)
                };
                images.push(ink);
            }
        }
        if !images.is_empty() {
            images.insert(0, std::mem::replace(shape, Shape::Noop));
            *shape = Shape::Vec(images);
        }
    }
}

// Do not show a blank square while Windows is drawing or if this OS doesn't
// know a sequence. Unsupported regional pairs get their two-letter country code.
fn fallback(cluster: &str, rect: Rect, text: &TextShape, fonts: &Fonts) -> Shape {
    let flag = cluster
        .chars()
        .all(|c| ('\u{1f1e6}'..='\u{1f1ff}').contains(&c));
    let (label, factor) = if flag {
        (
            cluster
                .chars()
                .map(|c| (b'A' + (c as u32 - 0x1f1e6) as u8) as char)
                .collect(),
            0.62,
        )
    } else {
        (cluster.chars().take(1).collect(), 0.85)
    };
    let color = text.override_text_color.unwrap_or(text.fallback_color);
    let color = if color == Color32::PLACEHOLDER {
        Color32::GRAY
    } else {
        color
    };
    let job =
        LayoutJob::simple_singleline(label, FontId::proportional(rect.width() * factor), color);
    let galley = egui::epaint::text::monochrome(&mut fonts.lock().fonts, job.into());
    let offset = egui::emath::Rot2::from_angle(text.angle) * (galley.size() * 0.5);
    let mut result = TextShape::new(rect.center() - offset, Arc::new(galley), color);
    result.opacity_factor = text.opacity_factor;
    result.angle = text.angle;
    Shape::Text(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::SettingsRec;

    #[test]
    fn old_settings_and_toggle_preserve_size_and_text() {
        let mut d = Desktop::default();
        let old: SettingsRec = serde_json::from_str("{}").unwrap();
        old.write_desktop(&mut d);
        assert_eq!(scale(&d), 100);
        d.color_emoji = false;
        d.emoji_size = 135;
        let mut saved = SettingsRec::default();
        saved.read_desktop(&d);
        let json = serde_json::to_string(&saved).unwrap();
        let mut next = Desktop::default();
        serde_json::from_str::<SettingsRec>(&json)
            .unwrap()
            .write_desktop(&mut next);
        assert!(!next.color_emoji);
        assert_eq!(scale(&next), 135);
        next.color_emoji = true;
        assert_eq!(scale(&next), 135);
        let text = "앞👩🏽‍💻뒤";
        assert_eq!(crate::whole_prefix(text, 4), "앞");
        assert_eq!(crate::whole_prefix(text, 5), "앞👩🏽‍💻");
    }

    #[test]
    fn truncation_keeps_clusters_and_text_symbols_intact() {
        let fonts = Fonts::new(1.25, 4096, crate::program_fonts());
        fonts.set_emoji_scale(100);
        let label = "앞👨‍👩‍👧‍👦뒤";
        for width in 1..100 {
            let mut job =
                LayoutJob::simple_singleline(label.into(), FontId::proportional(15.), Color32::RED);
            job.wrap = egui::text::TextWrapping::truncate_at_width(width as f32);
            let g = fonts.layout_job(job);
            assert_eq!(g.text(), label);
            let line = g.rows[0].text();
            assert!(
                matches!(&*line, "…" | "앞…" | "앞👨‍👩‍👧‍👦…" | "앞👨‍👩‍👧‍👦뒤"),
                "{width} {line}"
            );
        }
        for s in ["1", "*", "#", "→", "✓", "❤︎", "한", "©"] {
            assert!(!egui::epaint::text::is_emoji(s));
        }
    }

    #[test]
    fn only_visible_emoji_get_shared_untinted_textures() {
        if !std::path::Path::new("C:/Windows/Fonts/seguiemj.ttf").exists() {
            return;
        }
        let ctx = egui::Context::default();
        let mut d = Desktop::default();
        install(&ctx, &d);
        let draw = |d: &Desktop| {
            ctx.run(Default::default(), |ctx| {
                sync(ctx, d);
                let painter = ctx
                    .layer_painter(egui::LayerId::background())
                    .with_clip_rect(Rect::from_min_size(Pos2::ZERO, Vec2::splat(300.)));
                for (at, label) in [(10., "❤️❤️"), (1000., "📅")] {
                    painter.text(
                        egui::pos2(5., at),
                        egui::Align2::LEFT_TOP,
                        label,
                        FontId::proportional(18.),
                        Color32::BLUE,
                    );
                }
            })
        };
        let count = || {
            ctx.tex_manager()
                .read()
                .allocated()
                .filter(|(_, a)| a.name == "emoji")
                .count()
        };
        for _ in 0..150 {
            let _ = draw(&d);
            if count() > 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let meshes = |out: egui::FullOutput| {
            ctx.tessellate(out.shapes, out.pixels_per_point)
                .into_iter()
                .filter_map(|p| match p.primitive {
                    egui::epaint::Primitive::Mesh(m)
                        if m.texture_id != egui::TextureId::default() =>
                    {
                        Some(m)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(count(), 1);
        let colored = meshes(draw(&d));
        assert_eq!(colored.iter().map(|m| m.vertices.len()).sum::<usize>(), 8);
        assert!(colored
            .iter()
            .flat_map(|m| &m.vertices)
            .all(|v| v.color == Color32::WHITE));
        d.color_emoji = false;
        let gray = draw(&d);
        let image = gray
            .textures_delta
            .set
            .iter()
            .find(|(id, _)| *id == colored[0].texture_id)
            .unwrap();
        let egui::ImageData::Color(image) = &image.1.image else {
            panic!("emoji texture")
        };
        assert!(image.pixels.iter().any(|c| c.a() > 0));
        assert!(image
            .pixels
            .iter()
            .all(|c| c.r() == c.g() && c.g() == c.b()));
        assert_eq!(
            meshes(gray),
            colored,
            "same size, position and texture handle"
        );
        d.color_emoji = true;
        assert_eq!(meshes(draw(&d)), colored);
    }
}
