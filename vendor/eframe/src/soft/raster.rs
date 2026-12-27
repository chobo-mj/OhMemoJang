//! Draws egui's triangles on the CPU, into a buffer of 32-bit pixels.
//!
//! The result is what `egui_glow` drew: pixel centers decide what a triangle
//! covers, colors are multiplied and blended in gamma space with
//! premultiplied alpha, and textures are read with linear filtering. The
//! common cases of a user interface (plain rectangles, glyphs that sit on the
//! pixel grid) have paths of their own and cost little more than a copy.
//!
//! Nothing here depends on the operating system or on a graphics driver.

use ahash::HashMap;
use egui::{
    epaint::{ImageDelta, Mesh, Primitive, Vertex},
    ClippedPrimitive, Color32, ImageData, Pos2, Rect, TextureFilter, TextureId, TextureWrapMode,
};

/// A rectangle of whole pixels; the right and bottom edges are left out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PxRect {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

impl PxRect {
    pub const fn new(x0: i32, y0: i32, x1: i32, y1: i32) -> Self {
        Self { x0, y0, x1, y1 }
    }
    pub const fn width(self) -> i32 {
        self.x1 - self.x0
    }
    pub const fn height(self) -> i32 {
        self.y1 - self.y0
    }
    pub const fn is_empty(self) -> bool {
        self.x1 <= self.x0 || self.y1 <= self.y0
    }
    pub fn area(self) -> i64 {
        if self.is_empty() {
            0
        } else {
            i64::from(self.width()) * i64::from(self.height())
        }
    }
    pub fn intersect(self, o: Self) -> Self {
        Self::new(
            self.x0.max(o.x0),
            self.y0.max(o.y0),
            self.x1.min(o.x1),
            self.y1.min(o.y1),
        )
    }
    /// The smallest rectangle around both (an empty one adds nothing).
    pub fn union(self, o: Self) -> Self {
        if self.is_empty() {
            o
        } else if o.is_empty() {
            self
        } else {
            Self::new(
                self.x0.min(o.x0),
                self.y0.min(o.y0),
                self.x1.max(o.x1),
                self.y1.max(o.y1),
            )
        }
    }
    pub fn touches(self, o: Self) -> bool {
        !self.intersect(o).is_empty()
    }

    /// The pixels a clip rectangle in points lets through (as `egui_glow`
    /// rounds its scissor rectangle), within `bounds`.
    pub fn from_clip(clip: Rect, pixels_per_point: f32, bounds: Self) -> Self {
        let px = |v: f32| (v * pixels_per_point).round() as i32;
        Self::new(
            px(clip.min.x),
            px(clip.min.y),
            px(clip.max.x),
            px(clip.max.y),
        )
        .intersect(bounds)
    }
}

/// A pixel as Windows bitmaps keep it: blue in the lowest byte, then green,
/// red and alpha, colors premultiplied.
#[inline(always)]
pub fn pack(c: Color32) -> u32 {
    let [r, g, b, a] = c.to_array();
    (u32::from(a) << 24) | (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)
}

/// The reverse of [`pack`].
#[inline(always)]
pub fn unpack(p: u32) -> Color32 {
    Color32::from_rgba_premultiplied((p >> 16) as u8, (p >> 8) as u8, p as u8, (p >> 24) as u8)
}

const PAIR: u32 = 0x00ff_00ff;

/// Two channels (bits 0–7 and 16–23) times `a` / 255, rounded.
#[inline(always)]
fn scale_pair(v: u32, a: u32) -> u32 {
    let t = v * a + 0x0080_0080;
    ((t + ((t >> 8) & PAIR)) >> 8) & PAIR
}

/// All four channels times `a` / 255.
#[inline(always)]
fn scale(c: u32, a: u32) -> u32 {
    scale_pair(c & PAIR, a) | (scale_pair((c >> 8) & PAIR, a) << 8)
}

/// Channel by channel `a * b / 255`.
#[inline(always)]
fn modulate(a: u32, b: u32) -> u32 {
    #[inline(always)]
    fn one(a: u32, b: u32) -> u32 {
        let t = a * b + 0x80;
        (t + (t >> 8)) >> 8
    }
    one(a & 0xff, b & 0xff)
        | (one((a >> 8) & 0xff, (b >> 8) & 0xff) << 8)
        | (one((a >> 16) & 0xff, (b >> 16) & 0xff) << 16)
        | (one(a >> 24, b >> 24) << 24)
}

/// Channel by channel sum that stops at 255 (egui's additive colors have
/// less alpha than color).
#[inline(always)]
fn add_saturating(a: u32, b: u32) -> u32 {
    #[inline(always)]
    fn pair(a: u32, b: u32) -> u32 {
        let sum = a + b;
        let carry = sum & 0x0100_0100;
        (sum | (carry - (carry >> 8))) & PAIR
    }
    pair(a & PAIR, b & PAIR) | (pair((a >> 8) & PAIR, (b >> 8) & PAIR) << 8)
}

/// `src` over `dst`, both premultiplied.
#[inline(always)]
fn over(dst: u32, src: u32) -> u32 {
    let a = src >> 24;
    if a == 255 {
        src
    } else {
        add_saturating(src, scale(dst, 255 - a))
    }
}

enum Texels {
    /// The font atlas: white with this alpha.
    Coverage(Vec<u8>),
    /// Packed premultiplied pixels.
    Color(Vec<u32>),
}

struct Texture {
    size: [usize; 2],
    texels: Texels,
    nearest: bool,
    wrap: TextureWrapMode,
}

fn wrapped(i: i32, n: i32, wrap: TextureWrapMode) -> usize {
    match wrap {
        TextureWrapMode::ClampToEdge => i.clamp(0, n - 1) as usize,
        TextureWrapMode::Repeat => i.rem_euclid(n) as usize,
        TextureWrapMode::MirroredRepeat => {
            let k = i.rem_euclid(2 * n);
            (if k < n { k } else { 2 * n - 1 - k }) as usize
        }
    }
}

impl Texture {
    fn is_empty(&self) -> bool {
        self.size[0] == 0 || self.size[1] == 0
    }
    #[inline(always)]
    fn texel(&self, x: usize, y: usize) -> u32 {
        let at = y * self.size[0] + x;
        match &self.texels {
            Texels::Coverage(v) => u32::from(v[at]) * 0x0101_0101,
            Texels::Color(v) => v[at],
        }
    }
    /// The color at texture coordinates in texels (texel centers at .5).
    #[inline(always)]
    fn sample(&self, u: f32, v: f32) -> u32 {
        let (w, h) = (self.size[0] as i32, self.size[1] as i32);
        if self.nearest {
            return self.texel(
                wrapped(floor(u), w, self.wrap),
                wrapped(floor(v), h, self.wrap),
            );
        }
        let (u, v) = (u - 0.5, v - 0.5);
        let (x, y) = (floor(u), floor(v));
        let fx = ((u - x as f32) * 256.) as u32;
        let fy = ((v - y as f32) * 256.) as u32;
        let (x0, x1) = (wrapped(x, w, self.wrap), wrapped(x + 1, w, self.wrap));
        let (y0, y1) = (wrapped(y, h, self.wrap), wrapped(y + 1, h, self.wrap));
        mix4(
            [
                self.texel(x0, y0),
                self.texel(x1, y0),
                self.texel(x0, y1),
                self.texel(x1, y1),
            ],
            fx.min(256),
            fy.min(256),
        )
    }
}

/// Four texels mixed by the fractions `fx`, `fy` of 256.
#[inline(always)]
fn mix4([a, b, c, d]: [u32; 4], fx: u32, fy: u32) -> u32 {
    if a == b && b == c && c == d {
        return a;
    }
    let (wa, wb, wc, wd) = (
        (256 - fx) * (256 - fy),
        fx * (256 - fy),
        (256 - fx) * fy,
        fx * fy,
    );
    let channel = |shift: u32| {
        let t = ((a >> shift) & 0xff) * wa
            + ((b >> shift) & 0xff) * wb
            + ((c >> shift) & 0xff) * wc
            + ((d >> shift) & 0xff) * wd;
        ((t + 0x8000) >> 16) << shift
    };
    channel(0) | channel(8) | channel(16) | channel(24)
}

/// `v.floor()` without a library call.
#[inline(always)]
fn floor(v: f32) -> i32 {
    let i = v as i32;
    i - i32::from((i as f32) > v)
}
/// `v.ceil()` without a library call.
#[inline(always)]
fn ceil(v: f32) -> i32 {
    let i = v as i32;
    i + i32::from((i as f32) < v)
}

/// The first pixel whose center is at or right of `v`.
#[inline(always)]
fn first_center(v: f32) -> i32 {
    ceil(v - 0.5)
}

/// A coordinate in points as pixels, on a grid of 1/256 pixel (GPUs snap
/// vertices the same way). Edges meant to lie on a pixel boundary then do,
/// whatever rounding the way there added.
#[inline(always)]
fn snap(v: f32, pixels_per_point: f32) -> f32 {
    const MAGIC: f32 = 12_582_912.; // 1.5 * 2^23
    let v = v * pixels_per_point * 256.;
    if v.abs() < 4_000_000. {
        ((v + MAGIC) - MAGIC) / 256.
    } else {
        v / 256.
    }
}

/// The pixels being drawn into: `stride` pixels from one row to the next.
pub struct Canvas<'a> {
    pub pixels: &'a mut [u32],
    pub stride: usize,
    pub width: i32,
    pub height: i32,
}

impl Canvas<'_> {
    pub fn bounds(&self) -> PxRect {
        PxRect::new(0, 0, self.width, self.height)
    }
    #[inline(always)]
    fn row(&mut self, y: i32, x0: i32, x1: i32) -> &mut [u32] {
        let at = y as usize * self.stride;
        &mut self.pixels[at + x0 as usize..at + x1 as usize]
    }
    /// Sets every pixel of `rect` to `color`, whatever was there.
    pub fn clear(&mut self, rect: PxRect, color: u32) {
        let r = rect.intersect(self.bounds());
        if r.is_empty() {
            return;
        }
        for y in r.y0..r.y1 {
            self.row(y, r.x0, r.x1).fill(color);
        }
    }
    /// `color` over `rect` (already inside the canvas).
    fn fill(&mut self, r: PxRect, color: u32) {
        if r.is_empty() || color == 0 {
            return;
        }
        for y in r.y0..r.y1 {
            fill_span(self.row(y, r.x0, r.x1), color);
        }
    }
}

#[inline(always)]
fn fill_span(span: &mut [u32], color: u32) {
    let a = color >> 24;
    if a == 255 {
        span.fill(color);
        return;
    }
    let keep = 255 - a;
    for p in span {
        *p = add_saturating(color, scale(*p, keep));
    }
}

/// A vertex in pixels.
#[derive(Clone, Copy)]
struct Corner {
    x: f32,
    y: f32,
    uv: Pos2,
    color: Color32,
}

/// Every texture egui has handed out, kept in memory.
#[derive(Default)]
pub struct Painter {
    textures: HashMap<TextureId, Texture>,
    /// The font atlas (egui's default texture) of every scale in use, the
    /// last used one first.
    fonts: Vec<(f32, Texture)>,
}

/// More scales than monitors anyone has.
const MAX_SCALES: usize = 6;

/// How opaque a texel of this coverage is: what
/// `FontImage::srgba_pixels(None)` works out, from a table.
fn alpha_table() -> &'static [u8; 1024] {
    static TABLE: std::sync::OnceLock<[u8; 1024]> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let mut line = egui::FontImage::new([1024, 1]);
        for (k, v) in line.pixels.iter_mut().enumerate() {
            *v = k as f32 / 1023.;
        }
        let mut table = [0; 1024];
        for (t, c) in table.iter_mut().zip(line.srgba_pixels(None)) {
            *t = c.a();
        }
        table
    })
}

impl Painter {
    /// Takes over a new or changed picture. The font atlas is that of the
    /// scale `pixels_per_point`.
    pub fn set_texture(&mut self, id: TextureId, delta: &ImageDelta, pixels_per_point: f32) {
        let [w, h] = delta.image.size();
        let nearest = delta.options.magnification == TextureFilter::Nearest;
        let wrap = delta.options.wrap_mode;
        let new = match &delta.image {
            ImageData::Font(image) => {
                let table = alpha_table();
                let at = |v: &f32| table[((v * 1023. + 0.5) as usize).min(1023)];
                Texels::Coverage(image.pixels.iter().map(at).collect())
            }
            ImageData::Color(image) => {
                Texels::Color(image.pixels.iter().map(|&c| pack(c)).collect())
            }
        };
        let own = self.fonts.iter().position(|f| f.0 == pixels_per_point);
        let Some([x, y]) = delta.pos else {
            let texture = Texture {
                size: [w, h],
                texels: new,
                nearest,
                wrap,
            };
            if id == TextureId::default() {
                if let Some(k) = own {
                    self.fonts.remove(k);
                }
                self.fonts.insert(0, (pixels_per_point, texture));
                self.fonts.truncate(MAX_SCALES);
            } else {
                self.textures.insert(id, texture);
            }
            return;
        };
        let texture = if id == TextureId::default() {
            own.map(|k| &mut self.fonts[k].1)
        } else {
            self.textures.get_mut(&id)
        };
        let Some(texture) = texture else {
            log::warn!("A part of the unknown texture {id:?} was updated");
            return;
        };
        let stride = texture.size[0];
        if x + w > stride || y + h > texture.size[1] {
            log::warn!("A part outside of the texture {id:?} was updated");
            return;
        }
        fn copy<T: Copy>(to: &mut [T], from: &[T], stride: usize, x: usize, y: usize, w: usize) {
            for (k, row) in from.chunks_exact(w.max(1)).enumerate() {
                let at = (y + k) * stride + x;
                to[at..at + w].copy_from_slice(row);
            }
        }
        match (&mut texture.texels, new) {
            (Texels::Coverage(to), Texels::Coverage(from)) => copy(to, &from, stride, x, y, w),
            (Texels::Color(to), Texels::Color(from)) => copy(to, &from, stride, x, y, w),
            // Never happens: an image keeps its kind.
            _ => log::warn!("The texture {id:?} changed its kind"),
        }
    }

    fn texture(&self, id: TextureId, pixels_per_point: f32) -> Option<&Texture> {
        if id == TextureId::default() {
            let own = self.fonts.iter().find(|f| f.0 == pixels_per_point);
            own.map(|f| &f.1)
        } else {
            self.textures.get(&id)
        }
        .filter(|t| !t.is_empty())
    }

    pub fn free_texture(&mut self, id: TextureId) {
        self.textures.remove(&id);
    }

    /// Paints `primitives` over what `canvas` shows, touching only `area`.
    pub fn paint(
        &self,
        canvas: &mut Canvas<'_>,
        area: PxRect,
        pixels_per_point: f32,
        primitives: &[ClippedPrimitive],
    ) {
        let area = area.intersect(canvas.bounds());
        if area.is_empty() {
            return;
        }
        for p in primitives {
            let clip = PxRect::from_clip(p.clip_rect, pixels_per_point, area);
            if clip.is_empty() {
                continue;
            }
            if let Primitive::Mesh(mesh) = &p.primitive {
                self.mesh(canvas, clip, pixels_per_point, mesh);
            }
        }
    }

    fn mesh(&self, canvas: &mut Canvas<'_>, clip: PxRect, ppp: f32, mesh: &Mesh) {
        let Some(texture) = self.texture(mesh.texture_id, ppp) else {
            log::warn!("Failed to find texture {:?}", mesh.texture_id);
            return;
        };
        let corner = |i: u32| {
            let v: &Vertex = &mesh.vertices[i as usize];
            Corner {
                x: snap(v.pos.x, ppp),
                y: snap(v.pos.y, ppp),
                uv: v.uv,
                color: v.color,
            }
        };
        let mut rest = mesh.indices.as_slice();
        while let [a, b, c, tail @ ..] = rest {
            // Rectangles come as the two triangles (a, b, c) and (c, b, d).
            if let [c2, b2, d, after @ ..] = tail {
                if c2 == c && b2 == b {
                    let quad = [corner(*a), corner(*b), corner(*c), corner(*d)];
                    if let Some(quad) = upright(quad) {
                        rectangle(canvas, clip, texture, quad);
                        rest = after;
                        continue;
                    }
                }
            }
            triangle(canvas, clip, texture, [corner(*a), corner(*b), corner(*c)]);
            rest = tail;
        }
    }
}

/// The four corners as left top, right top, left bottom, right bottom when
/// they are those of an upright rectangle of one color whose texture lies
/// upright on it as well.
#[inline(always)]
fn upright([a, b, c, d]: [Corner; 4]) -> Option<[Corner; 4]> {
    if a.color != b.color || a.color != c.color || a.color != d.color {
        return None;
    }
    let straight = a.y == b.y
        && a.x == c.x
        && b.x == d.x
        && c.y == d.y
        && a.uv.y == b.uv.y
        && a.uv.x == c.uv.x
        && b.uv.x == d.uv.x
        && c.uv.y == d.uv.y;
    if !straight {
        return None;
    }
    let (a, b, c, d) = if a.x <= b.x {
        (a, b, c, d)
    } else {
        (b, a, d, c)
    };
    Some(if a.y <= c.y {
        [a, b, c, d]
    } else {
        [c, d, a, b]
    })
}

fn rectangle(canvas: &mut Canvas<'_>, clip: PxRect, texture: &Texture, q: [Corner; 4]) {
    let [lt, _, _, rb] = q;
    let color = pack(lt.color);
    if color == 0 {
        return;
    }
    let r = PxRect::new(
        first_center(lt.x),
        first_center(lt.y),
        first_center(rb.x),
        first_center(rb.y),
    )
    .intersect(clip);
    if r.is_empty() {
        return;
    }
    let (w, h) = (texture.size[0] as f32, texture.size[1] as f32);
    if lt.uv == rb.uv {
        // One texel for all of it: plain color.
        let texel = texture.sample(lt.uv.x * w, lt.uv.y * h);
        canvas.fill(r, modulate(color, texel));
        return;
    }
    let (u0, v0, u1, v1) = (lt.uv.x * w, lt.uv.y * h, rb.uv.x * w, rb.uv.y * h);
    let near = |v: f32| (v - v.round()).abs() < 1. / 32.;
    let one_to_one = (rb.x - lt.x - (u1 - u0)).abs() < 1. / 32.
        && (rb.y - lt.y - (v1 - v0)).abs() < 1. / 32.
        && near(lt.x)
        && near(lt.y)
        && near(u0)
        && near(v0);
    if one_to_one {
        let (dx, dy) = (
            u0.round() as i32 - lt.x.round() as i32,
            v0.round() as i32 - lt.y.round() as i32,
        );
        let inside = r.x0 + dx >= 0
            && r.y0 + dy >= 0
            && r.x1 + dx <= texture.size[0] as i32
            && r.y1 + dy <= texture.size[1] as i32;
        if inside {
            blit(canvas, r, texture, dx, dy, color);
            return;
        }
    }
    stretch(canvas, r, texture, q, color);
}

/// A texture drawn pixel for pixel (glyphs, pictures at their own size).
fn blit(canvas: &mut Canvas<'_>, r: PxRect, texture: &Texture, dx: i32, dy: i32, color: u32) {
    let width = texture.size[0];
    for y in r.y0..r.y1 {
        let at = (y + dy) as usize * width;
        let (from, to) = (at + (r.x0 + dx) as usize, at + (r.x1 + dx) as usize);
        let row = canvas.row(y, r.x0, r.x1);
        match &texture.texels {
            Texels::Coverage(v) => {
                let opaque = color >> 24 == 255;
                for (p, &a) in row.iter_mut().zip(&v[from..to]) {
                    if a == 0 {
                        continue;
                    }
                    *p = if a == 255 && opaque {
                        color
                    } else {
                        over(*p, scale(color, u32::from(a)))
                    };
                }
            }
            Texels::Color(v) if color == u32::MAX => {
                for (p, &t) in row.iter_mut().zip(&v[from..to]) {
                    *p = over(*p, t);
                }
            }
            Texels::Color(v) => {
                for (p, &t) in row.iter_mut().zip(&v[from..to]) {
                    *p = over(*p, modulate(color, t));
                }
            }
        }
    }
}

/// A texture stretched over an upright rectangle.
fn stretch(canvas: &mut Canvas<'_>, r: PxRect, texture: &Texture, q: [Corner; 4], color: u32) {
    let [lt, _, _, rb] = q;
    let (w, h) = (texture.size[0] as f32, texture.size[1] as f32);
    let du = (rb.uv.x - lt.uv.x) * w / (rb.x - lt.x);
    let dv = (rb.uv.y - lt.uv.y) * h / (rb.y - lt.y);
    let u = |x: i32| lt.uv.x * w + (x as f32 + 0.5 - lt.x) * du;
    let v = |y: i32| lt.uv.y * h + (y as f32 + 0.5 - lt.y) * dv;
    // Shrunk to less than half: the average of the texels under each pixel
    // (linear filtering alone would skip most of them).
    let shrink = !texture.nearest
        && texture.wrap == TextureWrapMode::ClampToEdge
        && (du.abs() > 2. || dv.abs() > 2.);
    if shrink {
        average(canvas, r, texture, (u(r.x0), du), (v(r.y0), dv), color);
        return;
    }
    let (tw, th) = (texture.size[0] as i32, texture.size[1] as i32);
    // The columns are the same in every row: worked out once.
    let columns: Vec<(u32, u32, u32)> = (r.x0..r.x1)
        .map(|x| {
            let u = if texture.nearest { u(x) } else { u(x) - 0.5 };
            let i = floor(u);
            let f = if texture.nearest {
                0
            } else {
                ((u - i as f32) * 256.) as u32
            };
            (
                wrapped(i, tw, texture.wrap) as u32,
                wrapped(i + 1, tw, texture.wrap) as u32,
                f.min(256),
            )
        })
        .collect();
    for y in r.y0..r.y1 {
        let v = if texture.nearest { v(y) } else { v(y) - 0.5 };
        let j = floor(v);
        let fy = if texture.nearest {
            0
        } else {
            (((v - j as f32) * 256.) as u32).min(256)
        };
        let (y0, y1) = (
            wrapped(j, th, texture.wrap),
            wrapped(j + 1, th, texture.wrap),
        );
        let row = canvas.row(y, r.x0, r.x1);
        for (p, &(x0, x1, fx)) in row.iter_mut().zip(&columns) {
            let (x0, x1) = (x0 as usize, x1 as usize);
            let t = if fx == 0 && fy == 0 {
                texture.texel(x0, y0)
            } else {
                mix4(
                    [
                        texture.texel(x0, y0),
                        texture.texel(x1, y0),
                        texture.texel(x0, y1),
                        texture.texel(x1, y1),
                    ],
                    fx,
                    fy,
                )
            };
            if t != 0 {
                *p = over(*p, modulate(color, t));
            }
        }
    }
}

/// A texture shrunk a lot: each pixel shows the mean of the texels it covers.
fn average(
    canvas: &mut Canvas<'_>,
    r: PxRect,
    texture: &Texture,
    (u, du): (f32, f32),
    (v, dv): (f32, f32),
    color: u32,
) {
    let (tw, th) = (texture.size[0] as i32, texture.size[1] as i32);
    let range = |at: f32, step: f32, n: i32| {
        let half = (step.abs() * 0.5).max(0.5);
        let a = floor(at - half + 0.5).clamp(0, n - 1);
        let b = floor(at + half + 0.5).clamp(a + 1, n);
        (a as usize, b as usize)
    };
    let columns: Vec<_> = (0..r.width())
        .map(|k| range(u + k as f32 * du, du, tw))
        .collect();
    for y in r.y0..r.y1 {
        let (y0, y1) = range(v + (y - r.y0) as f32 * dv, dv, th);
        let row = canvas.row(y, r.x0, r.x1);
        for (p, &(x0, x1)) in row.iter_mut().zip(&columns) {
            let mut sum = [0u32; 4];
            for ty in y0..y1 {
                for tx in x0..x1 {
                    let t = texture.texel(tx, ty);
                    for (k, s) in sum.iter_mut().enumerate() {
                        *s += (t >> (8 * k)) & 0xff;
                    }
                }
            }
            let n = ((x1 - x0) * (y1 - y0)) as u32;
            let t = sum
                .iter()
                .enumerate()
                .fold(0, |t, (k, s)| t | (((s + n / 2) / n) << (8 * k)));
            if t != 0 {
                *p = over(*p, modulate(color, t));
            }
        }
    }
}

fn channels(c: Color32) -> [f32; 4] {
    let [r, g, b, a] = c.to_array();
    [f32::from(b), f32::from(g), f32::from(r), f32::from(a)]
}

#[inline(always)]
fn pack_channels(c: [f32; 4]) -> u32 {
    // `as u8` stops at 0 and 255: the ends of a gradient may overshoot.
    let k = |v: f32| u32::from((v + 0.5) as u8);
    k(c[0]) | (k(c[1]) << 8) | (k(c[2]) << 16) | (k(c[3]) << 24)
}

/// How a value changes over a triangle: at its first corner, per pixel to
/// the right, per pixel down.
#[derive(Clone, Copy)]
struct Plane<const N: usize> {
    at: [f32; N],
    dx: [f32; N],
    dy: [f32; N],
}

fn triangle(canvas: &mut Canvas<'_>, clip: PxRect, texture: &Texture, t: [Corner; 3]) {
    if t.iter().all(|c| c.color == Color32::TRANSPARENT) {
        return;
    }
    let below = |a: &Corner, b: &Corner| (a.y, a.x) > (b.y, b.x);
    let [mut a, mut b, mut c] = t;
    if below(&a, &b) {
        std::mem::swap(&mut a, &mut b);
    }
    if below(&b, &c) {
        std::mem::swap(&mut b, &mut c);
        if below(&a, &b) {
            std::mem::swap(&mut a, &mut b);
        }
    }
    let y0 = first_center(a.y).max(clip.y0);
    let y1 = first_center(c.y).min(clip.y1);
    if y0 >= y1 {
        return;
    }
    let (left, right) = (a.x.min(b.x).min(c.x), a.x.max(b.x).max(c.x));
    if first_center(left).max(clip.x0) >= first_center(right).min(clip.x1) {
        return;
    }
    let area = (b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y);
    if area == 0. || !area.is_finite() {
        return;
    }
    // Both triangles at an edge work out its crossings from the same two
    // corners in the same order: no gap and no pixel drawn twice.
    let slope = |p: &Corner, q: &Corner| {
        let dy = q.y - p.y;
        if dy > 0. {
            (q.x - p.x) / dy
        } else {
            0.
        }
    };
    let (long, upper, lower) = (slope(&a, &c), slope(&a, &b), slope(&b, &c));
    let middle_left = area < 0.;
    let span = |y: i32| {
        let yc = y as f32 + 0.5;
        let l = a.x + (yc - a.y) * long;
        let s = if yc < b.y {
            a.x + (yc - a.y) * upper
        } else {
            b.x + (yc - b.y) * lower
        };
        let (x0, x1) = if middle_left { (s, l) } else { (l, s) };
        (
            first_center(x0).max(clip.x0),
            first_center(x1).min(clip.x1),
        )
    };
    let flat_color = a.color == b.color && a.color == c.color;
    let flat_texture = a.uv == b.uv && a.uv == c.uv;
    let (w, h) = (texture.size[0] as f32, texture.size[1] as f32);
    let texel = if flat_texture {
        texture.sample(a.uv.x * w, a.uv.y * h)
    } else {
        0
    };
    if flat_color && flat_texture {
        let color = modulate(pack(a.color), texel);
        if color == 0 {
            return;
        }
        for y in y0..y1 {
            let (x0, x1) = span(y);
            if x0 < x1 {
                fill_span(canvas.row(y, x0, x1), color);
            }
        }
        return;
    }
    let inverse = 1. / area;
    let plane = |fa: f32, fb: f32, fc: f32| {
        let (ab, ac) = (fb - fa, fc - fa);
        (
            (ab * (c.y - a.y) - ac * (b.y - a.y)) * inverse,
            (ac * (b.x - a.x) - ab * (c.x - a.x)) * inverse,
        )
    };
    let (ca, cb, cc) = (channels(a.color), channels(b.color), channels(c.color));
    let mut color = Plane {
        at: ca,
        dx: [0.; 4],
        dy: [0.; 4],
    };
    if !flat_color {
        for k in 0..4 {
            (color.dx[k], color.dy[k]) = plane(ca[k], cb[k], cc[k]);
        }
    }
    if flat_texture {
        for y in y0..y1 {
            let (x0, x1) = span(y);
            if x0 >= x1 {
                continue;
            }
            let (fx, fy) = (x0 as f32 + 0.5 - a.x, y as f32 + 0.5 - a.y);
            let mut at = [0.; 4];
            for k in 0..4 {
                at[k] = color.at[k] + color.dx[k] * fx + color.dy[k] * fy;
            }
            for p in canvas.row(y, x0, x1) {
                let mut c = pack_channels(at);
                if texel != u32::MAX {
                    c = modulate(c, texel);
                }
                if c != 0 {
                    *p = over(*p, c);
                }
                for k in 0..4 {
                    at[k] += color.dx[k];
                }
            }
        }
        return;
    }
    let mut uv = Plane {
        at: [a.uv.x * w, a.uv.y * h],
        dx: [0.; 2],
        dy: [0.; 2],
    };
    (uv.dx[0], uv.dy[0]) = plane(a.uv.x * w, b.uv.x * w, c.uv.x * w);
    (uv.dx[1], uv.dy[1]) = plane(a.uv.y * h, b.uv.y * h, c.uv.y * h);
    let solid = pack(a.color);
    for y in y0..y1 {
        let (x0, x1) = span(y);
        if x0 >= x1 {
            continue;
        }
        let fy = y as f32 + 0.5 - a.y;
        for (k, p) in canvas.row(y, x0, x1).iter_mut().enumerate() {
            let fx = (x0 + k as i32) as f32 + 0.5 - a.x;
            let t = texture.sample(
                uv.at[0] + uv.dx[0] * fx + uv.dy[0] * fy,
                uv.at[1] + uv.dx[1] * fx + uv.dy[1] * fy,
            );
            if t == 0 {
                continue;
            }
            let tint = if flat_color {
                solid
            } else {
                let mut at = [0.; 4];
                for k in 0..4 {
                    at[k] = color.at[k] + color.dx[k] * fx + color.dy[k] * fy;
                }
                pack_channels(at)
            };
            let c = modulate(tint, t);
            if c != 0 {
                *p = over(*p, c);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{epaint, pos2, vec2, ColorImage, FontImage, TextureOptions};

    fn painter() -> Painter {
        let mut p = Painter::default();
        // As egui's atlas: white at (0, 0), here a small gradient beside it.
        let mut font = FontImage::new([16, 16]);
        font[(0, 0)] = 1.;
        for y in 4..12 {
            for x in 4..12 {
                font[(x, y)] = (x + y) as f32 / 24.;
            }
        }
        let font = ImageDelta::full(font, TextureOptions::LINEAR);
        for scale in [1., 1.25, 1.5, 2.] {
            p.set_texture(TextureId::default(), &font, scale);
        }
        p
    }

    fn draw(p: &Painter, size: [i32; 2], back: u32, meshes: Vec<Mesh>, ppp: f32) -> Vec<u32> {
        let mut pixels = vec![back; (size[0] * size[1]) as usize];
        let mut canvas = Canvas {
            pixels: &mut pixels,
            stride: size[0] as usize,
            width: size[0],
            height: size[1],
        };
        let primitives: Vec<_> = meshes
            .into_iter()
            .map(|mesh| ClippedPrimitive {
                clip_rect: Rect::EVERYTHING,
                primitive: Primitive::Mesh(mesh),
            })
            .collect();
        let all = canvas.bounds();
        p.paint(&mut canvas, all, ppp, &primitives);
        pixels
    }

    /// The same picture worked out pixel by pixel with plain arithmetic.
    fn reference(p: &Painter, size: [i32; 2], back: u32, mesh: &Mesh, ppp: f32) -> Vec<[f64; 4]> {
        let texture = p.texture(mesh.texture_id, ppp).unwrap();
        let split = |c: u32| [0, 8, 16, 24].map(|s| f64::from((c >> s) & 0xff));
        let mut out = vec![split(back); (size[0] * size[1]) as usize];
        for t in mesh.indices.chunks_exact(3) {
            let v = [t[0], t[1], t[2]].map(|i| mesh.vertices[i as usize]);
            let q = v.map(|v| {
                (
                    f64::from(snap(v.pos.x, ppp)),
                    f64::from(snap(v.pos.y, ppp)),
                )
            });
            let cross = |a: (f64, f64), b: (f64, f64), c: (f64, f64)| {
                (b.0 - a.0) * (c.1 - a.1) - (c.0 - a.0) * (b.1 - a.1)
            };
            let area = cross(q[0], q[1], q[2]);
            if area == 0. {
                continue;
            }
            for y in 0..size[1] {
                for x in 0..size[0] {
                    let c = (f64::from(x) + 0.5, f64::from(y) + 0.5);
                    let w = [
                        cross(q[1], q[2], c) / area,
                        cross(q[2], q[0], c) / area,
                        cross(q[0], q[1], c) / area,
                    ];
                    // A center on an edge belongs to the triangle on its
                    // right or below it.
                    let covers = (0..3).all(|k| {
                        if w[k] != 0. {
                            return w[k] > 0.;
                        }
                        let (a, b) = (q[(k + 1) % 3], q[(k + 2) % 3]);
                        let (a, b) = if area > 0. { (a, b) } else { (b, a) };
                        b.1 < a.1 || (b.1 == a.1 && b.0 > a.0)
                    });
                    if !covers {
                        continue;
                    }
                    let mix = |f: &dyn Fn(usize) -> f64| (0..3).map(|k| w[k] * f(k)).sum::<f64>();
                    let u = mix(&|k| f64::from(v[k].uv.x)) * texture.size[0] as f64;
                    let t = mix(&|k| f64::from(v[k].uv.y)) * texture.size[1] as f64;
                    let texel = split(texture.sample(u as f32, t as f32));
                    let at = (y * size[0] + x) as usize;
                    let color = [2, 1, 0, 3].map(|k: usize| mix(&|c| f64::from(v[c].color[k])));
                    let src: Vec<f64> = (0..4).map(|k| color[k] * texel[k] / 255.).collect();
                    let keep = 1. - src[3] / 255.;
                    for k in 0..4 {
                        out[at][k] = (src[k] + out[at][k] * keep).min(255.);
                    }
                }
            }
        }
        out
    }

    fn compare(name: &str, got: &[u32], want: &[[f64; 4]], width: i32, off: f64) {
        for (i, (g, w)) in got.iter().zip(want).enumerate() {
            for (k, w) in w.iter().enumerate() {
                let g = f64::from((g >> (8 * k)) & 0xff);
                assert!(
                    (g - w).abs() <= off,
                    "{name}: pixel ({}, {}) channel {k}: {g} instead of {w}",
                    i as i32 % width,
                    i as i32 / width
                );
            }
        }
    }

    fn tessellated(shapes: Vec<egui::Shape>, ppp: f32) -> Vec<Mesh> {
        let mut t = epaint::Tessellator::new(ppp, Default::default(), [16, 16], vec![]);
        shapes
            .into_iter()
            .map(|s| {
                let mut mesh = Mesh::default();
                t.tessellate_shape(s, &mut mesh);
                mesh
            })
            .collect()
    }

    #[test]
    fn shapes_look_as_worked_out_by_hand() {
        let p = painter();
        let color = Color32::from_rgba_unmultiplied(200, 90, 30, 140);
        for ppp in [1., 1.25, 1.5, 2.] {
            for (k, mesh) in tessellated(
                vec![
                    egui::Shape::rect_filled(
                        Rect::from_min_max(pos2(3., 4.), pos2(27., 19.)),
                        0.,
                        color,
                    ),
                    egui::Shape::rect_filled(
                        Rect::from_min_max(pos2(3.3, 4.6), pos2(27.1, 19.2)),
                        6.,
                        Color32::from_rgb(20, 120, 220),
                    ),
                    egui::Shape::circle_filled(pos2(15.2, 14.7), 9.3, color),
                    egui::Shape::line_segment(
                        [pos2(2.2, 3.1), pos2(28.4, 24.9)],
                        egui::Stroke::new(2.5_f32, Color32::RED),
                    ),
                    egui::Shape::convex_polygon(
                        vec![pos2(4., 5.), pos2(26., 9.), pos2(11., 25.)],
                        Color32::from_black_alpha(90),
                        egui::Stroke::new(1_f32, Color32::GREEN),
                    ),
                ],
                ppp,
            )
            .into_iter()
            .enumerate()
            {
                let size = [(32. * ppp) as i32, (28. * ppp) as i32];
                let back = pack(Color32::from_rgb(250, 249, 244));
                let want = reference(&p, size, back, &mesh, ppp);
                let got = draw(&p, size, back, vec![mesh], ppp);
                compare(&format!("shape {k} at {ppp}"), &got, &want, size[0], 2.);
            }
        }
    }

    #[test]
    fn neighbouring_triangles_leave_no_gap_and_draw_nothing_twice() {
        let p = painter();
        // A fan around a point off the grid, of one half transparent color:
        // any pixel drawn twice or not at all stands out.
        let mut mesh = Mesh::default();
        let center = pos2(20.37, 19.81);
        mesh.colored_vertex(center, Color32::from_rgba_premultiplied(100, 0, 0, 128));
        let n = 23u32;
        for k in 0..n {
            let a = k as f32 / n as f32 * std::f32::consts::TAU;
            mesh.colored_vertex(
                center + 17.3 * vec2(a.cos(), a.sin()),
                Color32::from_rgba_premultiplied(100, 0, 0, 128),
            );
        }
        for k in 0..n {
            mesh.add_triangle(0, 1 + k, 1 + (k + 1) % n);
        }
        let got = draw(&p, [40, 40], 0, vec![mesh], 1.);
        let inside = pack(Color32::from_rgba_premultiplied(100, 0, 0, 128));
        for y in 0..40 {
            for x in 0..40 {
                let d = (pos2(x as f32 + 0.5, y as f32 + 0.5) - center).length();
                let at = got[y * 40 + x];
                assert!(at == 0 || at == inside, "({x}, {y}) is {at:#x}");
                if d < 16.8 {
                    assert_eq!(at, inside, "a gap at ({x}, {y})");
                }
            }
        }
    }

    #[test]
    fn a_glyph_is_copied_pixel_for_pixel_and_clipped() {
        let p = painter();
        let mut mesh = Mesh::default();
        mesh.add_rect_with_uv(
            Rect::from_min_size(pos2(5., 6.), vec2(4., 4.)),
            Rect::from_min_max(pos2(4. / 16., 4. / 16.), pos2(12. / 16., 12. / 16.)),
            Color32::from_rgb(10, 20, 30),
        );
        let back = pack(Color32::WHITE);
        let want = reference(&p, [24, 24], back, &mesh, 2.);
        let got = draw(&p, [24, 24], back, vec![mesh.clone()], 2.);
        compare("glyph", &got, &want, 24, 1.);
        // Only the asked part of the picture changes.
        let mut pixels = vec![back; 24 * 24];
        let mut canvas = Canvas {
            pixels: &mut pixels,
            stride: 24,
            width: 24,
            height: 24,
        };
        let area = PxRect::new(12, 14, 15, 17);
        p.paint(
            &mut canvas,
            area,
            2.,
            &[ClippedPrimitive {
                clip_rect: Rect::EVERYTHING,
                primitive: Primitive::Mesh(mesh),
            }],
        );
        for y in 0..24 {
            for x in 0..24 {
                let i = (y * 24 + x) as usize;
                let inside = x >= area.x0 && x < area.x1 && y >= area.y0 && y < area.y1;
                assert_eq!(pixels[i], if inside { got[i] } else { back }, "({x}, {y})");
            }
        }
    }

    #[test]
    fn pictures_are_stretched_and_shrunk() {
        let mut p = painter();
        let id = TextureId::Managed(7);
        let image = ColorImage {
            size: [8, 8],
            pixels: (0..64)
                .map(|i| {
                    if (i % 8 + i / 8) % 2 == 0 {
                        Color32::from_rgb(255, 0, 0)
                    } else {
                        Color32::from_rgb(0, 0, 255)
                    }
                })
                .collect(),
        };
        p.set_texture(id, &ImageDelta::full(image, TextureOptions::LINEAR), 1.);
        let quad = |size: f32| {
            let mut mesh = Mesh::with_texture(id);
            mesh.add_rect_with_uv(
                Rect::from_min_size(pos2(1., 1.), vec2(size, size)),
                Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                Color32::WHITE,
            );
            mesh
        };
        let larger = quad(21.);
        let want = reference(&p, [24, 24], 0, &larger, 1.);
        compare(
            "stretched",
            &draw(&p, [24, 24], 0, vec![larger], 1.),
            &want,
            24,
            2.,
        );
        // Shrunk to a quarter, a fine checkerboard is an even purple.
        let got = draw(&p, [4, 4], 0, vec![quad(2.)], 1.);
        for at in [5, 6, 9, 10] {
            let c = unpack(got[at]);
            assert!(
                (120..=135).contains(&c.r()) && (120..=135).contains(&c.b()),
                "{c:?}"
            );
        }
    }

    #[test]
    fn parts_of_a_texture_can_be_replaced() {
        let mut p = painter();
        let mut patch = FontImage::new([2, 2]);
        patch[(0, 0)] = 1.;
        patch[(1, 1)] = 1.;
        p.set_texture(
            TextureId::default(),
            &ImageDelta::partial([13, 1], patch, TextureOptions::LINEAR),
            1.5,
        );
        let other = p.texture(TextureId::default(), 1.).unwrap();
        assert_eq!(other.texel(13, 1), 0, "another scale has its own atlas");
        let t = p.texture(TextureId::default(), 1.5).unwrap();
        assert_eq!(t.texel(13, 1), u32::MAX);
        assert_eq!(t.texel(14, 1), 0);
        assert_eq!(t.texel(14, 2), u32::MAX);
        assert_eq!(t.texel(0, 0), u32::MAX, "the rest stays");
        // Outside of the texture: refused, not a crash.
        p.set_texture(
            TextureId::default(),
            &ImageDelta::partial([15, 15], FontImage::new([4, 4]), TextureOptions::LINEAR),
            1.5,
        );
        // A scale not seen yet has nothing to add to.
        p.set_texture(
            TextureId::default(),
            &ImageDelta::partial([1, 1], FontImage::new([1, 1]), TextureOptions::LINEAR),
            3.,
        );
        assert!(p.texture(TextureId::default(), 3.).is_none());
    }

    #[test]
    fn the_alpha_of_a_glyph_is_that_of_egui() {
        let table = alpha_table();
        assert_eq!((table[0], table[1023]), (0, 255));
        assert!(table.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn blending_is_exact_at_the_ends_and_never_wraps() {
        let white = u32::MAX;
        assert_eq!(over(white, 0), white);
        assert_eq!(over(0x1234_5678, 0xff00_1122), 0xff00_1122);
        for a in 0..=255u32 {
            let c = scale(white, a);
            assert_eq!(c, a * 0x0101_0101);
            assert_eq!(over(white, c), white, "white over white at {a}");
            // Additive: more color than alpha.
            assert_eq!(over(white, c & 0x00ff_ffff), white);
        }
    }
}
