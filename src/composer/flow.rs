//! The text of a memo, cut into rows as wide as its window.
//!
//! egui lays a text out as a whole, anew for every width and every letter
//! typed; a long memo then lags behind its window. Here a paragraph is
//! measured once and only cut again for another width, a row that stays as
//! it is is moved instead of made, and only rows that can be seen get a
//! mesh. The result is the same to the last bit as that of
//! `epaint::text::layout` for a job with a section for every character
//! (see `flow_tests`), except that rows share the sections of equal style.
use super::*;
use eframe::egui::{
    epaint::{
        tessellator::Path,
        text::{Glyph, Row, RowVisuals},
        Mesh, PathStroke, TextureAtlas, Vertex,
    },
    mutex::Mutex,
    pos2,
    text::{Fonts, LayoutSection},
    Galley, Pos2, Rangef, Rect,
};
use eframe::emath::GuiRounding as _;
use std::{
    collections::HashMap,
    sync::{Arc, Weak},
};

/// All that decides how a body looks, besides its text and its width.
#[derive(Clone, PartialEq)]
pub(super) struct Look {
    pub zoom: f32,
    pub spans: Vec<Span>,
    pub font: FontId,
    pub bold_font: FontId,
    pub color: Color32,
    pub pictures: Vec<PictureSize>,
    pub tables: Vec<TableSize>,
    pub spacer: Option<FontFamily>,
    /// The width of the space that stands for a block, for a font of size 1.
    pub space_ratio: f32,
}

impl Look {
    fn is_block(&self, c: char) -> bool {
        self.pictures.iter().any(|p| p.key == c) || self.tables.iter().any(|t| t.key == c)
    }

    /// Measured letters stay right.
    fn same_letters(&self, other: &Self) -> bool {
        self.zoom == other.zoom
            && self.font == other.font
            && self.bold_font == other.bold_font
            && self.color == other.color
            && self.spacer == other.spacer
            && self.space_ratio == other.space_ratio
    }

    fn format(&self, style: u64, width: f32) -> TextFormat {
        let format = Format {
            size_pt: (style >> 24) as u8,
            bold: style & 1 != 0,
            italic: style & 2 != 0,
            underline: style & 4 != 0,
            strike: style & 8 != 0,
            color: (style >> 8) as u8,
            highlight: (style >> 16) as u8,
        };
        let mut out = text_format(&format, &self.font, &self.bold_font, self.color);
        if format.size_pt != 0 {
            out.font_id.size *= self.zoom;
        }
        if style & LINK != 0 {
            link_format(&mut out, self.color);
        }
        let block = char::from_u32((style >> 32) as u32).filter(|&c| c != '\0');
        if let Some(c) = block {
            let picture = self.pictures.iter().find(|p| p.key == c);
            let table = self.tables.iter().find(|t| t.key == c);
            let size = picture
                .map(|p| p.at(width))
                .or(table.map(|t| t.at(width)))
                .unwrap_or_default();
            block_format(&mut out, size, self.space_ratio);
            if let Some(family) = &self.spacer {
                out.font_id.family = family.clone();
            }
        }
        out
    }
}

/// A style as a number: the format's flags and colors, `LINK`, and in the
/// upper half the placeholder of a picture or table.
fn style_of(format: &Format) -> u64 {
    let flags = [format.bold, format.italic, format.underline, format.strike];
    let bits = (flags.iter().enumerate()).fold(0, |all, (k, &on)| all | (u64::from(on) << k));
    bits | u64::from(format.color) << 8
        | u64::from(format.highlight) << 16
        | u64::from(format.size_pt) << 24
}
const LINK: u64 = 1 << 4;

/// More styles than this, most of them no longer in the text: start anew.
const MANY_STYLES: usize = 4096;

/// The text up to a line break, or to the end.
struct Paragraph {
    /// Without the line break.
    chars: usize,
    bytes: usize,
    rows: usize,
    /// Holds a picture or a table, whose size may follow the width.
    block: bool,
    /// Measured since the rows were last cut.
    fresh: bool,
}

/// What egui rounds away from a row, or never tells.
#[derive(Clone, Copy)]
struct Line {
    top: f32,
    height: f32,
    left: f32,
    right: f32,
}

/// How a line may be broken after a character.
#[derive(Clone, Copy, PartialEq)]
enum Break {
    Joined,
    Word,
    Dash,
    Punctuation,
    Any,
}

/// For every character, where it is in a paragraph without line breaks.
#[derive(Default)]
struct Letters {
    left: Vec<f32>,
    right: Vec<f32>,
    after: Vec<Break>,
}

/// The layout of one body, kept while it is shown.
pub(super) struct Flow {
    /// The text it was made of; `None`: the same as the galley's.
    text: Option<String>,
    look: Option<Look>,
    width: f32,
    emoji_scale: u16,
    pixels_per_point: f32,
    /// The picture of all letters. egui starts a new one when it is full or
    /// the fonts change; the old places are wrong then.
    atlas: Weak<Mutex<TextureAtlas>>,
    /// The number of a style is its place here, and in the job's sections.
    styles: Vec<u64>,
    sections: Vec<LayoutSection>,
    /// The style of every character, line breaks too.
    style_at: Vec<u32>,
    letters: Letters,
    paragraphs: Vec<Paragraph>,
    lines: Vec<Line>,
    /// All rows, without meshes.
    galley: Arc<Galley>,
    /// The rows last painted, from this one on.
    painted: Option<(usize, Arc<Galley>)>,
}

impl Default for Flow {
    fn default() -> Self {
        Self {
            text: None,
            look: None,
            width: 0.,
            emoji_scale: 0,
            pixels_per_point: 1.,
            atlas: Weak::new(),
            styles: vec![],
            sections: vec![],
            style_at: vec![],
            letters: Letters::default(),
            paragraphs: vec![],
            lines: vec![],
            galley: Arc::new(empty_galley()),
            painted: None,
        }
    }
}

fn empty_galley() -> Galley {
    Galley {
        job: Default::default(),
        rows: vec![],
        elided: false,
        rect: Rect::ZERO,
        mesh_bounds: Rect::NOTHING,
        num_vertices: 0,
        num_indices: 0,
        pixels_per_point: 1.,
    }
}

impl Flow {
    /// The text laid out: what `epaint` makes of it, but without meshes.
    pub fn galley(&mut self, fonts: &Fonts, text: &str, look: &Look, width: f32) -> Arc<Galley> {
        #[cfg(test)]
        if flow_tests::BY_EGUI.get() {
            self.galley = flow_tests::reference(fonts, text, look, width);
            return self.galley.clone();
        }
        let emoji_scale = fonts.emoji_scale();
        let atlas = fonts.texture_atlas();
        let pixels_per_point = fonts.pixels_per_point();
        let letters_kept = self.look.as_ref().is_some_and(|l| l.same_letters(look))
            && self.emoji_scale == emoji_scale
            && self.pixels_per_point == pixels_per_point
            && std::ptr::eq(self.atlas.as_ptr(), Arc::as_ptr(&atlas));
        let known = self.text.as_deref().unwrap_or(self.galley.text());
        let mut same_look = self.look.as_ref() == Some(look);
        let mut restyle = !same_look || known != text;
        if !letters_kept || restyle && self.styles.len() > MANY_STYLES {
            *self = Self {
                atlas: Arc::downgrade(&atlas),
                emoji_scale,
                pixels_per_point,
                ..Default::default()
            };
            (same_look, restyle) = (false, true);
        }
        // Rows are never wider than whole points; blocks take it as it is.
        let new_width = self.width.to_bits() != width.to_bits();
        if !restyle && !new_width {
            return self.galley.clone();
        }
        self.painted = None;
        self.width = width;
        if !same_look {
            self.look = Some(look.clone());
        }
        // Blocks whose size changed.
        let mut resized = vec![false; self.sections.len()];
        for (k, section) in self.sections.iter_mut().enumerate() {
            if self.styles[k] >> 32 != 0 {
                let format = look.format(self.styles[k], width);
                resized[k] = format != section.format;
                section.format = format;
            }
        }
        // A layout nobody else holds is changed in place.
        let old = std::mem::replace(&mut self.galley, Arc::new(empty_galley()));
        let mut old = Arc::try_unwrap(old).unwrap_or_else(|g| (*g).clone());
        let mut fonts = fonts.lock();
        let mut measure = |job: LayoutJob| egui::epaint::text::layout(&mut fonts.fonts, job.into());
        let job = std::mem::take(&mut old.job);
        let mut job = Arc::try_unwrap(job).unwrap_or_else(|job| (*job).clone());
        if restyle {
            let style_at = self.styles_of(text, look);
            let old_text = self.text.take().unwrap_or(job.text);
            self.replace(&old_text, text, style_at, &resized, &mut old, &mut measure);
            let shown = blocks_as_spaces(text, look);
            self.text = shown.is_some().then(|| text.to_owned());
            job.text = shown.unwrap_or_else(|| text.to_owned());
        } else {
            self.resize_blocks(&resized, &mut old, &mut measure);
        }
        drop(fonts);
        job.sections.clone_from(&self.sections);
        job.wrap.max_width = if width.is_finite() {
            width.round()
        } else {
            width
        };
        self.galley = Arc::new(self.cut(job, old.rows, new_width));
        self.galley.clone()
    }

    /// The room it takes, about.
    #[cfg(test)]
    pub fn bytes(&self) -> usize {
        let rows = self.galley.rows.iter().map(|r| r.glyphs.capacity());
        rows.sum::<usize>() * size_of::<Glyph>()
            + self.galley.rows.capacity() * size_of::<Row>()
            + self.lines.capacity() * size_of::<Line>()
            + self.letters.left.capacity() * (4 + 4 + 1)
            + self.style_at.capacity() * 4
    }

    /// The number of a style, a new one if there is none yet.
    fn style(&mut self, style: u64, look: &Look) -> u32 {
        if let Some(k) = self.styles.iter().position(|&s| s == style) {
            return k as u32;
        }
        self.styles.push(style);
        self.sections.push(LayoutSection {
            leading_space: 0.,
            byte_range: 0..0,
            format: look.format(style, self.width),
        });
        self.styles.len() as u32 - 1
    }

    /// The style of every character of `text`.
    fn styles_of(&mut self, text: &str, look: &Look) -> Vec<u32> {
        let chars = text.chars().count();
        let base = self.style(0, look);
        let mut out = if look.spans.is_empty() {
            vec![base; chars]
        } else {
            let own: Vec<u32> = (look.spans.iter())
                .map(|s| self.style(style_of(&s.format), look))
                .collect();
            let mut winner = winning_spans(&look.spans, chars);
            for w in &mut winner {
                *w = own.get(*w as usize).copied().unwrap_or(base);
            }
            winner
        };
        // Web addresses, each up to the next space, picture or table.
        let (mut byte, mut char) = (0, 0);
        while let Some(at) = text[byte..].find("http") {
            let start = byte + at;
            let rest = &text[start..];
            let first = (text[..start].chars().next_back()).is_none_or(ends_address);
            let link = first && (rest.starts_with("http://") || rest.starts_with("https://"));
            let len = if link {
                rest.find(ends_address).unwrap_or(rest.len())
            } else {
                "http".len()
            };
            let from = char + text[byte..start].chars().count();
            char = from + rest[..len].chars().count();
            byte = start + len;
            if link {
                let mut last = None;
                for k in &mut out[from..char] {
                    let linked = match last {
                        Some((of, linked)) if of == *k => linked,
                        _ => self.style(self.styles[*k as usize] | LINK, look),
                    };
                    last = Some((*k, linked));
                    *k = linked;
                }
            }
        }
        if !look.pictures.is_empty() || !look.tables.is_empty() {
            for (k, _, c) in placeholders(text) {
                if look.is_block(c) {
                    let style = self.styles[out[k] as usize] | u64::from(c) << 32;
                    out[k] = self.style(style, look);
                }
            }
        }
        out
    }

    /// Takes `text` over from `old_text`: paragraphs at the start and at the
    /// end that are as they were stay, those in between are measured.
    fn replace(
        &mut self,
        old_text: &str,
        text: &str,
        style_at: Vec<u32>,
        resized: &[bool],
        old: &mut Galley,
        measure: &mut dyn FnMut(LayoutJob) -> Galley,
    ) {
        let (was, is) = (old_text.as_bytes(), text.as_bytes());
        let same_styles = |p: &Paragraph, a: &[u32], b: &[u32]| {
            a == b && !(p.block && a.iter().any(|&k| resized.get(k as usize) == Some(&true)))
        };
        let (mut head, mut from) = (0, At::default());
        while let Some(p) = self.paragraphs.get(head) {
            let last = head + 1 == self.paragraphs.len();
            // With its line break, which has to be there in both.
            let (bytes, chars) = (p.bytes + 1, p.chars + 1);
            if last
                || is.get(from.byte..from.byte + bytes) != Some(&was[from.byte..][..bytes])
                || !same_styles(
                    p,
                    &style_at[from.char..][..chars],
                    &self.style_at[from.char..][..chars],
                )
            {
                break;
            }
            from.byte += bytes;
            from.char += chars;
            from.row += p.rows;
            head += 1;
        }
        let mut to = At {
            byte: was.len(),
            char: self.style_at.len(),
            row: old.rows.len(),
        };
        let mut new_to = At {
            byte: is.len(),
            char: style_at.len(),
            row: 0,
        };
        let mut tail = self.paragraphs.len();
        while tail > head {
            let p = &self.paragraphs[tail - 1];
            // With the line break before it: an empty last paragraph is as
            // high as that. The first of all has none and is not kept here.
            let (bytes, chars) = (p.bytes + 1, p.chars + 1);
            if tail == 1
                || to.byte - from.byte < bytes
                || new_to.byte < from.byte + bytes
                || is[new_to.byte - bytes..new_to.byte] != was[to.byte - bytes..to.byte]
                || !same_styles(
                    p,
                    &style_at[new_to.char - chars..new_to.char],
                    &self.style_at[to.char - chars..to.char],
                )
            {
                break;
            }
            for at in [&mut to, &mut new_to] {
                at.byte -= bytes;
                at.char -= chars;
            }
            to.row -= p.rows;
            tail -= 1;
        }
        // At least one paragraph is left in between: no line break is both
        // after the last one of the head and before the first of the tail.
        let part = &text[from.byte..new_to.byte];
        let (paragraphs, letters, rows) =
            self.measured(part, &style_at, from.char..new_to.char, measure);
        let lines = vec![UNPLACED; rows.len()];
        self.letters.replace(from.char..to.char, letters);
        old.rows.splice(from.row..to.row, rows);
        self.lines.splice(from.row..to.row, lines);
        self.paragraphs.splice(head..tail, paragraphs);
        self.style_at = style_at;
    }

    /// Pictures and tables got another size, as another width gives them:
    /// what stands after them in their paragraph moves along.
    fn resize_blocks(
        &mut self,
        resized: &[bool],
        old: &mut Galley,
        measure: &mut dyn FnMut(LayoutJob) -> Galley,
    ) {
        if !resized.contains(&true) {
            return;
        }
        let text = "\u{3000}".repeat(resized.len());
        let sections = (self.sections.iter().enumerate()).map(|(k, s)| LayoutSection {
            byte_range: 3 * k..3 * k + 3,
            ..s.clone()
        });
        let made = measure(LayoutJob {
            sections: sections
                .filter(|s| resized[s.byte_range.start / 3])
                .collect(),
            text,
            ..Default::default()
        });
        let mut made = made.rows[0].glyphs.iter();
        let blocks: Vec<Option<Glyph>> = (resized.iter())
            .map(|&on| if on { made.next().copied() } else { None })
            .collect();
        let per_point = self.pixels_per_point;
        let (mut row, mut char) = (0, 0);
        for p in &mut self.paragraphs {
            let own = row..row + p.rows;
            let styles = &self.style_at[char..char + p.chars];
            if p.block && styles.iter().any(|&s| blocks[s as usize].is_some()) {
                p.fresh = true;
                self.lines[own.clone()].fill(UNPLACED);
                let (mut x, mut k) = (0.0_f32, char);
                for row in &mut old.rows[own.clone()] {
                    row.rect = Rect::ZERO;
                    let start = x;
                    for glyph in &mut row.glyphs {
                        let style = glyph.section_index;
                        if let Some(block) = blocks[style as usize] {
                            *glyph = block;
                            glyph.section_index = style;
                        }
                        self.letters.left[k] = x;
                        self.letters.right[k] = x + glyph.advance_width;
                        glyph.pos.x = x - start;
                        x += glyph.advance_width;
                        x = (x * per_point).round() / per_point;
                        k += 1;
                    }
                }
            }
            row = own.end;
            char += p.chars + 1;
        }
    }

    /// Measures `text`, whole paragraphs without the last line break: each
    /// becomes one row, however long. `styles`: of all characters of the
    /// body, `text` being those in `range`.
    fn measured(
        &self,
        text: &str,
        styles: &[u32],
        range: Range<usize>,
        measure: &mut dyn FnMut(LayoutJob) -> Galley,
    ) -> (Vec<Paragraph>, Letters, Vec<Row>) {
        // egui measures each letter of each style once.
        let mut known: HashMap<u64, u32, std::hash::BuildHasherDefault<Mix>> = HashMap::default();
        let mut job = LayoutJob {
            break_on_newline: false,
            ..Default::default()
        };
        // With the line breaks around it, whose height an empty line has.
        let before = range.start.checked_sub(1).map(|k| styles[k]);
        let after = styles.get(range.end).copied();
        let styles = &styles[range];
        let mut append = |c: char, style: u32| {
            let c = match c {
                _ if self.styles[style as usize] >> 32 != 0 => '\u{3000}',
                '\n' => ' ', // Only the height of its font is used.
                c => c,
            };
            let index = job.sections.len() as u32;
            let at = job.text.len();
            job.text.push(c);
            job.sections.push(LayoutSection {
                leading_space: 0.,
                byte_range: at..job.text.len(),
                format: self.sections[style as usize].format.clone(),
            });
            index
        };
        let mut which = Vec::with_capacity(styles.len() + 2);
        if self.emoji_scale != 0 && egui::epaint::text::may_have_emoji(text) {
            // Measure a repeated sequence once per style, even in a long memo.
            // Separators keep unrelated clusters from forming a new flag or
            // ZWJ ligature when we gather them into the measurement job.
            use unicode_segmentation::UnicodeSegmentation;
            let mut clusters = HashMap::new();
            for cluster in text.graphemes(true) {
                let len = cluster.chars().count();
                let span = &styles[which.len()..][..len];
                let first = *clusters.entry((cluster, span)).or_insert_with(|| {
                    let start = append(' ', span[0]) + 1;
                    for (c, &style) in cluster.chars().zip(span) {
                        append(c, style);
                    }
                    start
                });
                which.extend(first..first + len as u32);
            }
        } else {
            for (c, &style) in text.chars().zip(styles) {
                let key = u64::from(style) << 32 | u64::from(c);
                which.push(*known.entry(key).or_insert_with(|| append(c, style)));
            }
        }
        for &style in before.iter().chain(&after) {
            which.push(append(' ', style));
        }
        let made = measure(job);
        let made: &[Glyph] = made.rows.first().map_or(&[], |r| &r.glyphs);
        let height = |k: u32| made[k as usize].line_height;
        let after = after.and_then(|_| which.pop()).map(height);
        let mut newline = before.and_then(|_| which.pop()).map(height);

        let mut letters = Letters::default();
        letters.left.reserve(styles.len());
        letters.right.reserve(styles.len());
        letters.after.reserve(styles.len());
        let (mut paragraphs, mut rows) = (vec![], vec![]);
        let per_point = self.pixels_per_point;
        let mut chars = 0;
        let mut parts = text.split('\n').peekable();
        while let Some(part) = parts.next() {
            let count = part.chars().count();
            let end = chars + count;
            let mut glyphs = Vec::with_capacity(count);
            let (mut x, mut block) = (0.0_f32, false);
            let mut following = which[chars..end].iter().map(|&k| made[k as usize].chr);
            following.next();
            for (&k, &style) in which[chars..end].iter().zip(&styles[chars..end]) {
                let mut glyph = made[k as usize];
                glyph.pos = pos2(x, f32::NAN);
                glyph.section_index = style;
                letters.left.push(x);
                letters.right.push(glyph.max_x());
                let next = following.next();
                if glyph.emoji_len == u8::MAX {
                    if let Some(prev) = letters.after.last_mut() {
                        *prev = Break::Joined;
                    }
                }
                letters.after.push(break_after(glyph.chr, next));
                block |= self.styles[style as usize] >> 32 != 0;
                x += glyph.advance_width;
                x = (x * per_point).round() / per_point;
                glyphs.push(glyph);
            }
            let broken = parts.peek().is_some();
            let own = if broken {
                Some(height(which[end]))
            } else {
                after
            };
            if broken {
                // The line break itself.
                letters.left.push(x);
                letters.right.push(x);
                letters.after.push(Break::Any);
            }
            // An empty paragraph is as high as its line break, the last one
            // as the line break before it.
            let empty = (own.or(newline)).filter(|_| count == 0);
            rows.push(Row {
                // Told when it is cut.
                section_index_at_start: 0,
                rect: Rect::from_min_size(Pos2::ZERO, Vec2::new(0., empty.unwrap_or(0.))),
                glyphs,
                visuals: RowVisuals::default(),
                ends_with_newline: broken,
            });
            paragraphs.push(Paragraph {
                chars: count,
                bytes: part.len(),
                rows: 1,
                block,
                fresh: true,
            });
            newline = own;
            chars = end + 1;
        }
        (paragraphs, letters, rows)
    }

    /// Cuts the paragraphs into rows and puts these below each other.
    fn cut(&mut self, job: LayoutJob, old: Vec<Row>, new_width: bool) -> Galley {
        let wrap = job.effective_wrap_width();
        let per_point = self.pixels_per_point;
        let to_pixel = |x: f32| (x * per_point).round() / per_point;
        let mut rows: Vec<Row> = Vec::with_capacity(old.len());
        let mut lines: Vec<Line> = Vec::with_capacity(old.len());
        let mut old = old.into_iter();
        let mut old_lines = std::mem::take(&mut self.lines).into_iter();
        let mut starts = vec![];
        // Rows that are no longer there leave their place to new ones.
        let mut spare = vec![];
        let mut chars = 0;
        let mut top = 0.0_f32;
        let count = self.paragraphs.len();
        for (k, p) in self.paragraphs.iter_mut().enumerate() {
            let letters = chars..chars + p.chars;
            chars += p.chars + 1;
            let newline = k + 1 < count;
            let first = rows.len();
            let own = &old.as_slice()[..p.rows];
            let own_lines = old_lines.by_ref().take(p.rows);
            let cut = p.fresh || new_width;
            let mut style = None;
            if cut {
                let whole = self.letters.breaks(letters.clone(), wrap, &mut starts);
                style = match letters.start.checked_sub(1) {
                    _ if !whole => None,
                    // Of the line break before.
                    Some(before) => Some(self.style_at[before]),
                    None => Some(self.style_at.first().copied().unwrap_or(0)),
                };
            }
            // Rows that begin where they did are left alone.
            let ends = starts.iter().skip(1).copied().chain([p.chars]);
            let same = own.len() == starts.len()
                && own
                    .iter()
                    .zip(starts.iter().zip(ends))
                    .all(|(row, (start, end))| row.glyphs.len() == end - start);
            if !cut || same {
                rows.extend(old.by_ref().take(p.rows));
                lines.extend(own_lines);
            } else {
                own_lines.for_each(drop);
                let glyphs = old.by_ref().take(p.rows).map(|row| row.glyphs);
                let left = &self.letters.left[letters];
                recut(glyphs, left, &starts, &mut spare, &mut rows);
                lines.resize(rows.len(), UNPLACED);
            }
            if cut {
                let row = &mut rows[first];
                let own = || row.glyphs[0].section_index;
                row.section_index_at_start = style.unwrap_or_else(own);
                p.rows = rows.len() - first;
                p.fresh = false;
            }
            let end = rows.len();
            for (row, line) in rows[first..].iter_mut().zip(&mut lines[first..]) {
                if line.top.to_bits() != top.to_bits() {
                    if line.height.is_nan() {
                        // `rect` still holds the height of an empty row.
                        let height = (row.glyphs.iter())
                            .fold(row.rect.height(), |h, glyph| h.max(glyph.line_height));
                        line.height = to_pixel(height);
                        line.left = row.glyphs.first().map_or(0., |g| g.pos.x);
                        line.right = row.glyphs.last().map_or(0., |g| g.max_x());
                    }
                    line.top = top;
                    set_y(&mut row.glyphs, line, to_pixel);
                    let rect =
                        Rect::from_x_y_ranges(line.left..=line.right, top..=top + line.height);
                    row.rect = rect.round_ui();
                }
                row.ends_with_newline = false;
                top += line.height;
                top = to_pixel(top);
            }
            rows[end - 1].ends_with_newline = newline;
        }
        let (mut left, mut right) = (0.0_f32, 0.0_f32);
        for line in &lines {
            left = left.min(line.left);
            right = right.max(line.right);
        }
        self.lines = lines;
        let mut rect = Rect::from_min_max(pos2(left, 0.), pos2(right, top));
        // As egui does: never said to be wider than the width asked for,
        // unless it is by far.
        let too_wide = rect.width() > job.wrap.max_width + 1.;
        rect = rect.round_ui();
        if !too_wide {
            rect.max.x = (rect.max.x.min(rect.min.x + job.wrap.max_width)).floor_ui();
        }
        Galley {
            job: job.into(),
            rows,
            rect,
            mesh_bounds: rect,
            pixels_per_point: per_point,
            ..empty_galley()
        }
    }

    /// The rows between two heights, ready to be painted in the place of the
    /// whole text, and the number of the first of them.
    pub fn painted(&mut self, y: Rangef) -> (Arc<Galley>, usize) {
        #[cfg(test)]
        if flow_tests::BY_EGUI.get() {
            return (self.galley.clone(), 0);
        }
        let whole = &self.galley;
        // Letters can reach out of their row.
        let from = (whole.rows.partition_point(|r| r.max_y() < y.min)).saturating_sub(2);
        let to = (whole.rows.partition_point(|r| r.min_y() <= y.max) + 2).min(whole.rows.len());
        let to = to.max(from);
        if let Some((first, galley)) = &self.painted {
            if *first == from && galley.rows.len() == to - from {
                return (galley.clone(), from);
            }
        }
        let mut out = Galley {
            job: whole.job.clone(),
            rect: whole.rect,
            pixels_per_point: whole.pixels_per_point,
            ..empty_galley()
        };
        for row in &whole.rows[from..to] {
            let visuals = row_visuals(row, &self.sections, self.pixels_per_point);
            out.mesh_bounds = out.mesh_bounds.union(visuals.mesh_bounds);
            out.num_vertices += visuals.mesh.vertices.len();
            out.num_indices += visuals.mesh.indices.len();
            out.rows.push(Row {
                // Only visible emoji rows need their original scalars for painting.
                glyphs: if row.glyphs.iter().any(|g| g.emoji_len != 0) {
                    row.glyphs.clone()
                } else {
                    vec![]
                },
                visuals,
                ..*row
            });
        }
        let out = Arc::new(out);
        self.painted = Some((from, out.clone()));
        (out, from)
    }
}

/// Seconds a layout is kept after its memo was last drawn.
const KEEP: f64 = 60.;

type Shared = Arc<Mutex<Flow>>;

/// The layouts of all memos on the screen, and when each was last used.
#[derive(Clone, Default)]
struct Flows(Arc<Mutex<HashMap<Id, (f64, Shared)>>>);

/// The layout of the body `id`.
pub(super) fn of(ctx: &egui::Context, id: Id) -> Shared {
    let now = ctx.input(|i| i.time);
    let flows = ctx.data_mut(|d| d.get_temp_mut_or_default::<Flows>(Id::NULL).clone());
    let mut flows = flows.0.lock();
    let (used, flow) = flows.entry(id).or_default();
    *used = now;
    flow.clone()
}

/// Forgets the layouts of memos not drawn for a while. One that is still
/// there, but in which nothing moved, is laid out again when it is drawn.
pub(crate) fn release(ctx: &egui::Context) {
    let now = ctx.input(|i| i.time);
    let flows = ctx.data(|d| d.get_temp::<Flows>(Id::NULL));
    if let Some(flows) = flows {
        flows.0.lock().retain(|_, (used, _)| now - *used < KEEP);
    }
}

/// The characters on the rows between two heights, with their line breaks.
pub(super) fn chars_between(galley: &Galley, y: Rangef) -> Range<usize> {
    let (mut first, mut end) = (0, 0);
    for row in &galley.rows {
        if row.min_y() > y.max {
            break;
        }
        end += row.char_count_including_newline();
        if row.max_y() < y.min {
            first = end;
        }
    }
    first..end
}

/// The check boxes on the rows between two heights: which character each is.
pub(super) fn checks(galley: &Galley, y: Rangef) -> Vec<(usize, char)> {
    let mut out = vec![];
    let mut first = 0;
    for row in &galley.rows {
        if row.min_y() > y.max {
            break;
        }
        if row.max_y() >= y.min {
            let chars = row.glyphs.iter().map(|g| g.chr).zip(first..);
            out.extend((chars.filter(|(c, _)| matches!(c, '☐' | '☑'))).map(|(c, k)| (k, c)));
        }
        first += row.char_count_including_newline();
    }
    out
}

/// A place in the text.
#[derive(Default)]
struct At {
    byte: usize,
    char: usize,
    row: usize,
}

const UNPLACED: Line = Line {
    top: f32::NAN,
    height: f32::NAN,
    left: f32::NAN,
    right: f32::NAN,
};

impl Letters {
    fn replace(&mut self, range: Range<usize>, by: Letters) {
        // A last line break is not counted in either.
        self.left.splice(range.clone(), by.left);
        self.right.splice(range.clone(), by.right);
        self.after.splice(range, by.after);
    }

    /// Where the rows of a paragraph start, counted from its first letter.
    /// True: it fits on one.
    fn breaks(&self, paragraph: Range<usize>, wrap: f32, starts: &mut Vec<usize>) -> bool {
        let right = &self.right[paragraph.clone()];
        let left = &self.left[paragraph.clone()];
        let after = &self.after[paragraph];
        starts.clear();
        starts.push(0);
        if right.last().is_none_or(|&x| x <= wrap) {
            return true;
        }
        let (mut start, mut start_x) = (0, 0.);
        // One past the last place of each kind.
        let (mut word, mut dash, mut punctuation) = (0, 0, 0);
        for i in 0..right.len() {
            if i > 0 && after[i - 1] == Break::Joined {
                continue;
            }
            if wrap < right[i] - start_x {
                let at = [word, dash, punctuation, i]
                    .into_iter()
                    .find(|&k| k > start);
                // No place at all: the row gets too long.
                if let Some(at) = at {
                    start = at;
                    start_x = left[at];
                    starts.push(at);
                }
            }
            match after[i] {
                Break::Word => word = i + 1,
                Break::Dash => dash = i + 1,
                Break::Punctuation => punctuation = i + 1,
                Break::Any | Break::Joined => {}
            }
        }
        false
    }
}

/// Puts the letters of a paragraph into rows that begin at `starts`. `left`:
/// where they are when it is one row. `spare`: rows without letters.
fn recut(
    mut old: impl Iterator<Item = Vec<Glyph>>,
    left: &[f32],
    starts: &[usize],
    spare: &mut Vec<Vec<Glyph>>,
    rows: &mut Vec<Row>,
) {
    let mut from = vec![];
    let mut done = 0;
    for (k, &start) in starts.iter().enumerate() {
        let left = &left[start..starts.get(k + 1).copied().unwrap_or(left.len())];
        // Not one that is far too long: it would keep its size.
        let fits = |own: &Vec<Glyph>| own.capacity() <= 2 * left.len();
        let mut own = spare.pop().filter(fits).unwrap_or_default();
        own.reserve_exact(left.len());
        while own.len() < left.len() {
            if done == from.len() {
                let mut last = std::mem::replace(&mut from, old.next().unwrap_or_default());
                last.clear();
                spare.push(last);
                done = 0;
            }
            let rest = &left[own.len()..];
            let some = &from[done..from.len().min(done + rest.len())];
            done += some.len();
            own.extend(some.iter().zip(rest).map(|(glyph, x)| Glyph {
                pos: pos2(x - left[0], f32::NAN),
                ..*glyph
            }));
        }
        rows.push(Row {
            section_index_at_start: own[0].section_index,
            glyphs: own,
            rect: Rect::ZERO,
            visuals: RowVisuals::default(),
            ends_with_newline: false,
        });
    }
    from.clear();
    spare.push(from);
}

/// Puts letters on the line their row stands on.
fn set_y(glyphs: &mut [Glyph], line: &Line, to_pixel: impl Fn(f32) -> f32) {
    // Neighbours mostly have the same font.
    let metrics = |g: &Glyph| {
        [
            g.font_impl_ascent,
            g.line_height,
            g.font_height,
            g.font_impl_height,
        ]
    };
    let mut last = ([f32::NAN; 4], 0.);
    for glyph in glyphs {
        let of = metrics(glyph);
        if last.0 != of {
            let [ascent, line_height, font_height, own_height] = of;
            // All text and all blocks stand on the bottom of the row.
            let y =
                line.top + ascent + (line.height - line_height) + 0.5 * (font_height - own_height);
            last = (of, to_pixel(y));
        }
        glyph.pos.y = last.1;
    }
}

/// The text with a wide space for each picture and table; `None`: the same.
fn blocks_as_spaces(text: &str, look: &Look) -> Option<String> {
    let mut out = None;
    let mut done = 0;
    let blocks = placeholders(text).into_iter();
    for (_, at, c) in blocks.filter(|&(_, _, c)| look.is_block(c)) {
        let out = out.get_or_insert_with(|| String::with_capacity(text.len()));
        out.push_str(&text[done..at]);
        out.push('\u{3000}');
        done = at + c.len_utf8();
    }
    let mut out = out?;
    out.push_str(&text[done..]);
    Some(out)
}

/// A quick hash for letters.
#[derive(Default)]
struct Mix(u64);
impl std::hash::Hasher for Mix {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u64(b.into());
        }
    }
    fn write_u64(&mut self, x: u64) {
        let x = (self.0 ^ x).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        self.0 = x ^ (x >> 32);
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

// ---- As in `epaint::text::text_layout`, which keeps them to itself.

fn break_after(c: char, next: Option<char>) -> Break {
    let cjk = |c: char| {
        matches!(c, '\u{4E00}'..='\u{9FFF}' | '\u{3400}'..='\u{4DBF}' | '\u{2B740}'..='\u{2B81F}'
            | '\u{3040}'..='\u{309F}' | '\u{30A0}'..='\u{30FF}')
    };
    const NOT_FIRST: &str = ")]｝〕〉》」』】〙〗〟'\"｠»ヽヾーァィゥェォッャュョヮヵヶぁぃぅぇぉっゃゅょゎゕゖㇰㇱㇲㇳㇴㇵㇶㇷㇸㇹㇺㇻㇼㇽㇾㇿ々〻‐゠–〜?!‼⁇⁈⁉・、:;,。.";
    let space = c.is_whitespace() && c != '\u{A0}';
    if space || cjk(c) && next.is_none_or(|n| !NOT_FIRST.contains(n)) {
        Break::Word
    } else if c == '-' {
        Break::Dash
    } else if c.is_ascii_punctuation() {
        Break::Punctuation
    } else if next.is_some_and(cjk) {
        Break::Word
    } else {
        Break::Any
    }
}

fn row_visuals(row: &Row, sections: &[LayoutSection], per_point: f32) -> RowVisuals {
    if row.glyphs.is_empty() {
        return RowVisuals::default();
    }
    let to_pixel = |x: f32| (x * per_point).round() / per_point;
    let format = |glyph: &Glyph| &sections[glyph.section_index as usize].format;
    let mut mesh = Mesh::default();
    mesh.reserve_triangles(row.glyphs.len() * 2);
    mesh.reserve_vertices(row.glyphs.len() * 4);
    backgrounds(row, &format, &mut mesh);
    let glyph_index_start = mesh.indices.len();
    let first = mesh.vertices.len();
    for glyph in &row.glyphs {
        let place = glyph.uv_rect;
        if place.is_nothing() {
            continue;
        }
        let at = glyph.pos + place.offset;
        let at = pos2(to_pixel(at.x), to_pixel(at.y));
        let rect = Rect::from_min_max(at, at + place.size);
        let corner = |[x, y]: [u16; 2]| pos2(x as f32, y as f32);
        let uv = Rect::from_min_max(corner(place.min), corner(place.max));
        let format = format(glyph);
        let color = format.color;
        if !format.italics {
            mesh.add_rect_with_uv(rect, uv, color);
            continue;
        }
        let k = mesh.vertices.len() as u32;
        mesh.add_triangle(k, k + 1, k + 2);
        mesh.add_triangle(k + 2, k + 1, k + 3);
        let lean = rect.height() * 0.25 * Vec2::X;
        for (pos, uv) in [
            (rect.left_top() + lean, uv.left_top()),
            (rect.right_top() + lean, uv.right_top()),
            (rect.left_bottom(), uv.left_bottom()),
            (rect.right_bottom(), uv.right_bottom()),
        ] {
            mesh.vertices.push(Vertex { pos, uv, color });
        }
    }
    let glyph_vertex_range = first..mesh.vertices.len();
    let under = |g: &Glyph| (format(g).underline, g.logical_rect().bottom());
    rules(row, per_point, &mut mesh, under);
    let through = |g: &Glyph| (format(g).strikethrough, g.logical_rect().center().y);
    rules(row, per_point, &mut mesh, through);
    RowVisuals {
        mesh_bounds: row
            .glyphs
            .iter()
            .filter(|g| (1..u8::MAX).contains(&g.emoji_len))
            .fold(mesh.calc_bounds(), |bounds, g| {
                bounds.union(g.logical_rect())
            }),
        mesh,
        glyph_index_start,
        glyph_vertex_range,
    }
}

/// Highlights, as few rectangles as possible.
fn backgrounds<'a>(row: &Row, format: &impl Fn(&Glyph) -> &'a TextFormat, mesh: &mut Mesh) {
    let mut end = |run: Option<(Color32, Rect)>, right: f32| {
        if let Some((color, start)) = run {
            let rect = Rect::from_min_max(start.left_top(), pos2(right, start.bottom()));
            mesh.add_colored_rect(rect.expand(1.), color);
        }
    };
    let mut run: Option<(Color32, Rect)> = None;
    let mut last = Rect::NAN;
    for glyph in &row.glyphs {
        let color = format(glyph).background;
        let rect = glyph.logical_rect();
        let goes_on = run.is_some_and(|(of, start)| {
            of == color && start.top() == rect.top() && start.bottom() == rect.bottom()
        });
        if !goes_on {
            end(run.take(), last.right());
            run = (color != Color32::TRANSPARENT).then_some((color, rect));
        }
        last = rect;
    }
    end(run, last.right());
}

/// Lines under or through the letters.
fn rules(row: &Row, per_point: f32, mesh: &mut Mesh, of: impl Fn(&Glyph) -> (Stroke, f32)) {
    let mut end = |run: Option<(Stroke, Pos2)>, right: f32| {
        if let Some((stroke, start)) = run {
            let mut path = Path::default();
            path.add_line_segment([start, pos2(right, start.y)]);
            path.stroke_open(1. / per_point, &PathStroke::from(stroke), mesh);
        }
    };
    let mut run: Option<(Stroke, Pos2)> = None;
    let mut last = f32::NAN;
    for glyph in &row.glyphs {
        let (stroke, y) = of(glyph);
        if !run.is_some_and(|(with, start)| with == stroke && start.y == y) {
            end(run.take(), last);
            run = (stroke != Stroke::NONE).then_some((stroke, pos2(glyph.pos.x, y)));
        }
        last = glyph.max_x();
    }
    end(run, last);
}
