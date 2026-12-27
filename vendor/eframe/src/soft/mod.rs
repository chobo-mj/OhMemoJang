//! OhMemoJang: drawing without a graphics driver.
//!
//! The program used to draw every window with OpenGL. A dozen translucent
//! sticker windows on three monitors, half of them on the integrated
//! graphics, was more than some drivers took: windows flickered, stayed
//! white, and one driver brought Windows down with it. An interface made of
//! rectangles and text does not need a graphics card. It is drawn here on the
//! CPU, only where something changed, and handed to Windows as a picture
//! (`native::soft_present`), the way every classic Windows program does it.

pub mod damage;
pub mod raster;

pub use raster::{pack, unpack, Canvas, Painter, PxRect};

use egui::{
    epaint::ClippedShape, Color32, ColorImage, Context, Pos2, TextureId, TexturesDelta, Vec2,
};

/// Where a window goes. egui's own positions are in points of the window's
/// scale, which is not known before the window is there; with monitors of
/// different scales they lead to the wrong one.
///
/// Put into egui's temporary data by the id `eframe_place` `.with(viewport)`,
/// it is taken when the window is made or, for one that is there already,
/// after its next frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    /// The left top corner, in pixels of the whole desktop.
    pub at: Pos2,
    /// The size of the content in points, whatever the scale there is.
    /// `None`: as it is.
    pub size: Option<Vec2>,
}

/// The textures of all windows, and when each picture last changed.
#[derive(Default)]
pub struct Textures {
    pub painter: Painter,
    /// Counts texture updates.
    clock: u64,
    changed: ahash::HashMap<TextureId, u64>,
}

impl Textures {
    /// Takes over what egui made or changed in the frame of a window of this
    /// scale. Call before painting; what it frees goes in [`Self::free`]
    /// after it.
    pub fn update(&mut self, delta: &TexturesDelta, pixels_per_point: f32) {
        for (id, image) in &delta.set {
            self.painter.set_texture(*id, image, pixels_per_point);
            // The font atlas of a scale only ever gains glyphs: what is on
            // the screen stays right.
            if *id != TextureId::default() {
                self.clock += 1;
                self.changed.insert(*id, self.clock);
            }
        }
    }
    pub fn free(&mut self, delta: &TexturesDelta) {
        for id in &delta.free {
            self.painter.free_texture(*id);
            self.changed.remove(id);
        }
    }
}

/// What a window's picture shows, kept to find out what the next frame
/// changes.
#[derive(Default)]
pub struct Shown {
    size: [i32; 2],
    pixels_per_point: f32,
    shapes: Vec<ClippedShape>,
    clock: u64,
    base: Color32,
}

impl Shown {
    /// Brings `canvas` from the last frame to the one made of `shapes`.
    /// Returns the parts that were drawn again (none: it looks the same).
    /// `base` is seen where nothing is painted. `fresh`: the canvas lost its
    /// content, everything is drawn.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        ctx: &Context,
        textures: &Textures,
        canvas: &mut Canvas<'_>,
        shapes: Vec<ClippedShape>,
        pixels_per_point: f32,
        base: Color32,
        fresh: bool,
    ) -> Vec<PxRect> {
        let window = canvas.bounds();
        let size = [canvas.width, canvas.height];
        let all = fresh
            || size != self.size
            || pixels_per_point != self.pixels_per_point
            || base != self.base;
        let mut parts = if all {
            vec![window]
        } else {
            let seen = self.clock;
            damage::changes(&self.shapes, &shapes, pixels_per_point, window, |id| {
                textures.changed.get(&id).is_some_and(|&at| at > seen)
            })
            .0
        };
        let area: i64 = parts.iter().map(|r| r.area()).sum();
        if area * 10 > window.area() * 7 {
            // Most of it: one pass over the whole window is cheaper.
            parts = vec![window];
        }
        parts.retain(|r| !r.is_empty());
        if parts == [window] {
            canvas.clear(window, pack(base));
            let primitives = ctx.tessellate(shapes.clone(), pixels_per_point);
            textures
                .painter
                .paint(canvas, window, pixels_per_point, &primitives);
        } else if !parts.is_empty() {
            let bounds: Vec<PxRect> = shapes
                .iter()
                .map(|s| damage::bounds(s, pixels_per_point, window))
                .collect();
            for &part in &parts {
                let inside: Vec<ClippedShape> = shapes
                    .iter()
                    .zip(&bounds)
                    .filter(|(_, b)| b.touches(part))
                    .map(|(s, _)| s.clone())
                    .collect();
                canvas.clear(part, pack(base));
                let primitives = ctx.tessellate(inside, pixels_per_point);
                textures
                    .painter
                    .paint(canvas, part, pixels_per_point, &primitives);
            }
        }
        self.size = size;
        self.pixels_per_point = pixels_per_point;
        self.shapes = shapes;
        self.base = base;
        self.clock = textures.clock;
        parts
    }
}

/// A picture of the canvas, as egui's screenshots are.
pub fn image(canvas: &Canvas<'_>) -> ColorImage {
    let (w, h) = (canvas.width as usize, canvas.height as usize);
    let mut pixels = Vec::with_capacity(w * h);
    for y in 0..h {
        let row = &canvas.pixels[y * canvas.stride..][..w];
        pixels.extend(row.iter().map(|&p| unpack(p)));
    }
    ColorImage {
        size: [w, h],
        pixels,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2, Rect, RawInput};

    /// Selecting text paints into the text's own rows. What was selected and
    /// what no longer is must show, also on lines without letters.
    #[test]
    fn a_selection_is_drawn_and_wiped_like_everything_else() {
        use egui::{Event, Key, Modifiers};
        let ctx = Context::default();
        let mut textures = Textures::default();
        let (w, h) = (360, 260);
        let mut kept = vec![0u32; w * h];
        let mut shown = Shown::default();
        let mut text = String::from("abc\nlonger line\n\nx\n\n\n");
        let id = egui::Id::new("field");
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let key = |key, modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let steps = [
            vec![],
            vec![],
            vec![key(Key::A, ctrl)],
            vec![],
            vec![key(Key::ArrowUp, Modifiers::NONE)],
            vec![key(Key::Home, ctrl)],
            vec![key(Key::ArrowDown, Modifiers::SHIFT)],
            vec![key(Key::ArrowDown, Modifiers::SHIFT)],
            vec![key(Key::ArrowDown, Modifiers::SHIFT)],
            vec![key(Key::ArrowDown, Modifiers::SHIFT)],
            vec![key(Key::ArrowUp, Modifiers::SHIFT)],
            vec![key(Key::End, ctrl | Modifiers::SHIFT)],
            vec![key(Key::A, ctrl)],
            vec![Event::Text("z".into())],
            vec![],
        ];
        let mut selected = 0;
        for (frame, events) in steps.into_iter().enumerate() {
            let out = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        vec2(w as f32, h as f32),
                    )),
                    time: Some(frame as f64 / 20.),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.add(egui::TextEdit::multiline(&mut text).id(id));
                        ui.label("below");
                    });
                    if !ctx.memory(|m| m.has_focus(id)) {
                        ctx.memory_mut(|m| m.request_focus(id));
                    }
                },
            );
            textures.update(&out.textures_delta, out.pixels_per_point);
            let mut fresh = vec![0u32; w * h];
            for (pixels, whole) in [(&mut kept, false), (&mut fresh, true)] {
                let mut canvas = Canvas {
                    pixels,
                    stride: w,
                    width: w as i32,
                    height: h as i32,
                };
                let mut first = Shown::default();
                let on = if whole { &mut first } else { &mut shown };
                on.draw(
                    &ctx,
                    &textures,
                    &mut canvas,
                    out.shapes.clone(),
                    out.pixels_per_point,
                    Color32::TRANSPARENT,
                    whole,
                );
            }
            textures.free(&out.textures_delta);
            let differ = kept.iter().zip(&fresh).position(|(a, b)| a != b);
            assert_eq!(
                differ.map(|i| (i % w, i / w)),
                None,
                "frame {frame} differs"
            );
            let color = ctx.style().visuals.selection.bg_fill;
            let blue = fresh
                .iter()
                .filter(|&&p| unpack(p).to_opaque() == color.to_opaque())
                .count();
            selected += usize::from(blue > 200);
        }
        assert!(selected >= 6, "the test selects text: {selected}");
        assert_eq!(text, "z");
    }

    /// Draws frame after frame of a small interface twice: once only where
    /// it changed, once from scratch. Both must show the same.
    #[test]
    fn drawing_only_what_changed_gives_the_same_picture() {
        let ctx = Context::default();
        let mut textures = Textures::default();
        let (w, h) = (420, 300);
        let mut kept = vec![0u32; w * h];
        let mut shown = Shown::default();
        let mut text = String::from("첫 줄\nsecond line");
        let mut drawn = Vec::new();
        for frame in 0..40 {
            if frame % 5 == 4 {
                text.push('가');
            }
            let pointer = pos2(10. + 9. * frame as f32, 20. + 5. * frame as f32);
            let out = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        vec2(w as f32 / 1.5, h as f32 / 1.5),
                    )),
                    time: Some(f64::from(frame) / 20.),
                    events: vec![egui::Event::PointerMoved(pointer)],
                    viewports: std::iter::once((
                        egui::ViewportId::ROOT,
                        egui::ViewportInfo {
                            native_pixels_per_point: Some(1.5),
                            ..Default::default()
                        },
                    ))
                    .collect(),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.heading("Heading");
                        ui.horizontal(|ui| {
                            for k in 0..5 {
                                let _ = ui.button(format!("button {k}"));
                            }
                        });
                        ui.text_edit_multiline(&mut text);
                        let mut on = frame % 7 < 3;
                        ui.checkbox(&mut on, "check");
                        ui.add(egui::Slider::new(&mut (frame as f32), 0.0..=40.0));
                    });
                },
            );
            textures.update(&out.textures_delta, out.pixels_per_point);
            let mut canvas = Canvas {
                pixels: &mut kept,
                stride: w,
                width: w as i32,
                height: h as i32,
            };
            let parts = shown.draw(
                &ctx,
                &textures,
                &mut canvas,
                out.shapes.clone(),
                out.pixels_per_point,
                Color32::TRANSPARENT,
                false,
            );
            drawn.push(parts.iter().map(|r| r.area()).sum::<i64>());
            let mut fresh = vec![0u32; w * h];
            let mut canvas = Canvas {
                pixels: &mut fresh,
                stride: w,
                width: w as i32,
                height: h as i32,
            };
            Shown::default().draw(
                &ctx,
                &textures,
                &mut canvas,
                out.shapes,
                out.pixels_per_point,
                Color32::TRANSPARENT,
                true,
            );
            textures.free(&out.textures_delta);
            let differ = kept.iter().zip(&fresh).position(|(a, b)| a != b);
            assert_eq!(
                differ.map(|i| (i % w, i / w)),
                None,
                "frame {frame} differs"
            );
        }
        let whole = (w * h) as i64;
        assert_eq!(drawn[0], whole);
        assert!(
            drawn[10..].iter().all(|&a| a < whole / 2),
            "small changes are drawn alone: {drawn:?}"
        );
    }
}
