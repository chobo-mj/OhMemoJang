//! In-memory memo content editor. Tabs share the parent memo's metadata.
use eframe::egui::{
    self,
    text::{CCursor, CCursorRange, LayoutJob},
    Color32, FontFamily, FontId, Id, Key, Modifiers, Rect, RichText, Sense, Stroke, TextFormat,
    Vec2,
};
use std::{hash::Hash, ops::Range, path::Path};

mod cell_look;
mod flow;
mod gif;
mod links;
mod tab_clipboard;
mod table_bar;
mod transfer;
use cell_look::{Look, Looks};
pub(crate) fn release_layouts(ctx: &egui::Context) {
    flow::release(ctx);
    gif::release(ctx.input(|i| i.time));
}

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Format {
    /// Absolute point size, or zero to inherit the memo default.
    pub size_pt: u8,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    /// Text color (`TEXT_COLORS`; 0: the memo's own).
    pub color: u8,
    /// Highlighter (`HIGHLIGHTS`; 0: none).
    pub highlight: u8,
}
/// Text colors offered in the toolbar (the first: the memo's own color).
pub const TEXT_COLORS: [(&str, Color32); 7] = [
    ("기본", Color32::TRANSPARENT),
    ("빨강", Color32::from_rgb(214, 48, 49)),
    ("주황", Color32::from_rgb(225, 112, 0)),
    ("초록", Color32::from_rgb(30, 140, 70)),
    ("파랑", Color32::from_rgb(35, 100, 210)),
    ("보라", Color32::from_rgb(130, 60, 190)),
    ("회색", Color32::from_rgb(128, 128, 128)),
];
/// Highlighter colors (the first: none).
pub const HIGHLIGHTS: [(&str, Color32); 6] = [
    ("없음", Color32::TRANSPARENT),
    ("노랑", Color32::from_rgb(255, 236, 100)),
    ("연두", Color32::from_rgb(178, 240, 150)),
    ("하늘", Color32::from_rgb(160, 215, 255)),
    ("분홍", Color32::from_rgb(255, 185, 215)),
    ("주황", Color32::from_rgb(255, 205, 140)),
];
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub range: Range<usize>,
    pub format: Format,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub text: String,
    pub format: Format,
    /// Columns this cell spans, including itself. 1 for a normal cell.
    pub col_span: usize,
    /// Rows this cell spans, including itself. 1 for a normal cell.
    pub row_span: usize,
    /// True when a span from another cell (above or to the left) covers
    /// this grid position. A covered cell holds no text of its own and is
    /// never drawn or focused — the grid stays rectangular underneath the
    /// merge so row/column indices keep working normally.
    pub covered: bool,
    /// Fill color (RGB); none keeps the theme's background.
    pub fill: Option<[u8; 3]>,
    /// Text color (RGB); none keeps the theme's text color.
    pub text_color: Option<[u8; 3]>,
    pub align: CellAlign,
    /// Font size in the memo's unit; none follows the memo's.
    pub size: Option<f32>,
}
/// Horizontal alignment of a cell's text. `Default` reads as left.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CellAlign {
    #[default]
    Default,
    Left,
    Center,
    Right,
}
impl CellAlign {
    pub fn to_u8(self) -> u8 {
        match self {
            Self::Default => 0,
            Self::Left => 1,
            Self::Center => 2,
            Self::Right => 3,
        }
    }
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Left,
            2 => Self::Center,
            3 => Self::Right,
            _ => Self::Default,
        }
    }
    /// 0 for left, 0.5 for center, 1 for right.
    fn factor(self) -> f32 {
        match self {
            Self::Center => 0.5,
            Self::Right => 1.0,
            _ => 0.0,
        }
    }
    fn egui(self) -> egui::Align {
        match self {
            Self::Center => egui::Align::Center,
            Self::Right => egui::Align::RIGHT,
            _ => egui::Align::LEFT,
        }
    }
}
impl Cell {
    pub(crate) fn plain() -> Self {
        Self {
            text: String::new(),
            format: Format::default(),
            col_span: 1,
            row_span: 1,
            covered: false,
            fill: None,
            text_color: None,
            align: CellAlign::Default,
            size: None,
        }
    }
    /// An empty cell that looks like this one.
    pub(crate) fn blank_like(&self) -> Self {
        Self {
            text: String::new(),
            col_span: 1,
            row_span: 1,
            covered: false,
            ..self.clone()
        }
    }
}
/// Font sizes a memo or a cell can have: 6 to 48 points.
pub const FONT_SIZES: std::ops::RangeInclusive<f32> = 8. ..=64.;
/// The cell's fill and the color its text is drawn in: its own text color,
/// else black or white for contrast against its fill, else the theme's.
pub(crate) fn cell_colors(cell: &Cell, theme_text: Color32) -> (Option<Color32>, Color32) {
    let luma = |c: Color32| {
        (299 * u32::from(c.r()) + 587 * u32::from(c.g()) + 114 * u32::from(c.b())) / 1000
    };
    let fill = cell.fill.map(|c| Color32::from_rgb(c[0], c[1], c[2]));
    let text = match (cell.text_color, fill) {
        (Some(c), _) => {
            let own = Color32::from_rgb(c[0], c[1], c[2]);
            // The dark grays of a web page on a dark page of the program, and
            // the light ones of a dark web page on a memo, cannot be read.
            let lost = if luma(theme_text) > 140 {
                luma(own) < 72
            } else {
                luma(own) > 200
            };
            if lost && fill.is_none() {
                theme_text
            } else {
                own
            }
        }
        (None, Some(f)) => {
            if luma(f) > 140 {
                Color32::BLACK
            } else {
                Color32::WHITE
            }
        }
        (None, None) => theme_text,
    };
    (fill, text)
}
#[derive(Clone)]
pub struct Table {
    /// Unique within the tab's blocks (pictures included). Only meaningful
    /// while `positioned` is true: it is the placeholder character this
    /// table's body text carries.
    pub id: u32,
    pub(crate) instance: u64,
    pub cells: Vec<Vec<Cell>>,
    pub col_widths: Vec<f32>,
    /// The least a row is high, and the height of one with no content.
    pub row_height: f32,
    /// One entry per row: the height the user dragged the row to (at zoom 1),
    /// or 0 for a row that grows with its content.
    pub row_manual: Vec<f32>,
    /// True once the table has been placed in the body text at a specific
    /// character position (via `Tab::insert_table`), the same way a
    /// picture is: it then renders inline there and only while its
    /// placeholder survives in the text. A table built before this (by
    /// `new`/`from_tsv`/`from_html`, or migrated from a save made before
    /// tables could be positioned) is `false` and keeps the original
    /// behavior of always rendering below the tab's text.
    pub positioned: bool,
}
impl Table {
    pub fn new(rows: usize, cols: usize) -> Self {
        Self {
            id: 0,
            instance: new_block_instance(),
            cells: vec![vec![Cell::plain(); cols.clamp(1, 20)]; rows.clamp(1, 100)],
            col_widths: vec![120.; cols.clamp(1, 20)],
            row_height: 32.,
            row_manual: vec![0.; rows.clamp(1, 100)],
            positioned: false,
        }
    }
    /// Every row as long as the longest, with a width for each column: what
    /// the editor counts on. A saved table may be another way (tables of old
    /// versions had rows of any length), and must not end the program.
    pub fn made_whole(mut self) -> Self {
        if self.cells.is_empty() {
            self.cells.push(vec![]);
        }
        let columns = self.cells.iter().map(Vec::len).max().unwrap_or(0).max(1);
        let rows = self.cells.len();
        for (r, row) in self.cells.iter_mut().enumerate() {
            row.resize_with(columns, Cell::plain);
            for (c, cell) in row.iter_mut().enumerate() {
                cell.row_span = cell.row_span.clamp(1, rows - r);
                cell.col_span = cell.col_span.clamp(1, columns - c);
                cell.size = cell.size.filter(|s| FONT_SIZES.contains(s));
            }
        }
        let usual = self.col_widths.first().copied().unwrap_or(120.);
        self.col_widths.resize(columns, usual);
        for w in &mut self.col_widths {
            if !(8. ..=4000.).contains(w) {
                *w = 120.;
            }
        }
        if !(8. ..=4000.).contains(&self.row_height) {
            self.row_height = 32.;
        }
        self.row_manual.resize(rows, 0.);
        for h in &mut self.row_manual {
            if !(0. ..=4000.).contains(h) {
                *h = 0.;
            }
        }
        self
    }
    /// `row_manual` always has one entry per row.
    pub fn fit_rows(&mut self) {
        self.row_manual.resize(self.cells.len(), 0.);
    }
    pub fn tsv(&self) -> String {
        self.cells
            .iter()
            .map(|row| {
                row.iter()
                    .map(|c| c.text.replace(['\t', '\n'], " "))
                    .collect::<Vec<_>>()
                    .join("\t")
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
    pub fn from_tsv(s: &str) -> Self {
        crate::table_edit::table_from_grid(crate::table_edit::parse_tsv(s))
    }
    /// Build a table from clipboard HTML (the real `<table>` markup that
    /// Excel/한글/Word/browsers place next to their plain-text rendering).
    /// See `table_edit::table_from_html` for how the structure is read.
    pub fn from_html(html: &str) -> Option<Self> {
        crate::table_edit::table_from_html(html)
    }
}
/// An image stored in a tab. It is shown inline wherever its placeholder
/// character (`placeholder(id)`) appears in the tab's text, so it moves,
/// wraps, copies and deletes exactly like a character.
#[derive(Clone)]
pub struct Picture {
    pub id: u32,
    instance: u64,
    pub name: String,
    pub pixels: Vec<u8>,
    /// Original animation until storage has written it. Pixels are the poster.
    pub(crate) gif: Option<std::sync::Arc<[u8]>>,
    pub width: usize,
    pub height: usize,
    pub scale: f32,
    pub fit: bool,
    /// File name in the data folder's `images` folder once saved. A saved
    /// picture keeps no pixels in memory: they are read from the file only
    /// while it is shown, copied or exported.
    pub file: String,
    texture: Option<egui::TextureHandle>,
    /// When the texture was last drawn (egui time).
    texture_used: f64,
}
impl Picture {
    pub(crate) fn duplicate(&self) -> Self {
        Self {
            instance: new_block_instance(),
            texture: None,
            texture_used: 0.,
            ..self.clone()
        }
    }
    /// A picture from RGBA pixels (used when loading saved memos).
    pub fn from_rgba(
        id: u32,
        name: String,
        pixels: Vec<u8>,
        size: [usize; 2],
        scale: f32,
        fit: bool,
    ) -> Self {
        Self {
            id,
            instance: new_block_instance(),
            name,
            pixels,
            gif: None,
            width: size[0],
            height: size[1],
            scale,
            fit,
            file: String::new(),
            texture: None,
            texture_used: 0.,
        }
    }
    /// A saved picture whose pixels stay in its file until shown.
    pub fn saved(
        id: u32,
        name: String,
        file: String,
        size: [usize; 2],
        scale: f32,
        fit: bool,
    ) -> Self {
        let mut p = Self::from_rgba(id, name, vec![], size, scale, fit);
        p.file = file;
        p
    }
    /// The RGBA pixels, read from the saved file when not in memory. Empty
    /// when neither is available.
    pub fn rgba(&self) -> std::borrow::Cow<'_, [u8]> {
        if self.width > 0 && self.pixels.len() == self.width * self.height * 4 {
            std::borrow::Cow::Borrowed(&self.pixels)
        } else {
            crate::storage::load_picture(&self.file, [self.width, self.height])
                .map(std::borrow::Cow::Owned)
                .unwrap_or(std::borrow::Cow::Borrowed(&[]))
        }
    }
    /// Free the texture of a saved picture not drawn since `before`; it is
    /// read from its file again when next shown.
    pub fn release_texture(&mut self, before: f64) {
        if self.texture_used < before && !self.file.is_empty() {
            self.texture = None;
        }
    }
    fn color_image(&self) -> Option<egui::ColorImage> {
        let px = self.rgba();
        (self.width > 0 && px.len() == self.width * self.height * 4)
            .then(|| egui::ColorImage::from_rgba_unmultiplied([self.width, self.height], &px))
    }
}
#[derive(Clone)]
pub enum Block {
    Table(Table),
    Picture(Picture),
}
pub(crate) fn new_block_instance() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl Block {
    pub(crate) fn identity(&self) -> (u32, bool, u64) {
        match self {
            Self::Table(table) => (table.id, false, table.instance),
            Self::Picture(picture) => (picture.id, true, picture.instance),
        }
    }

    fn marker(&self) -> Option<char> {
        match self {
            Self::Picture(picture) => Some(placeholder(picture.id)),
            Self::Table(table) if table.positioned => Some(placeholder(table.id)),
            Self::Table(_) => None,
        }
    }
}
#[derive(Clone)]
pub struct Tab {
    pub id: u64,
    pub title: String,
    pub body: String,
    pub hidden: bool,
    pub spans: Vec<Span>,
    pub blocks: Vec<Block>,
}
/// Set (temporarily) by a host that adds its own entries to the text's
/// right-click menu; the entry picked is left under `HOST_ACTION`.
pub const HOST_MENU: &str = "composer_host_menu";
pub const HOST_ACTION: &str = "composer_host_action";
/// Set (temporarily) by a memo window: the text's right-click menu offers
/// "글꼴…" (left under `HOST_ACTION`) and the window's opacity.
pub const HOST_STYLE: &str = "composer_host_style";
/// The host is the project notebook: the memo can be taken out of it, and the
/// window's opacity is not the memo's.
pub const HOST_NOTEBOOK: &str = "composer_host_notebook";
/// Install the same editing tools as a sticker for just this memo.
#[derive(Clone, Copy, PartialEq)]
pub enum MemoHost {
    Sticker,
    Editor,
    Notebook,
    Preview,
}
pub fn memo_tools(
    ui: &mut egui::Ui,
    starred: bool,
    mode: MemoHost,
    draw: impl FnOnce(&mut egui::Ui),
) -> Option<HostAction> {
    let host = Id::new(HOST_MENU);
    let flags = [
        (host, true),
        (host.with("starred"), starred),
        (Id::new(HOST_STYLE), true),
        (Id::new(HOST_NOTEBOOK), mode == MemoHost::Notebook),
        (host.with("embedded"), mode != MemoHost::Sticker),
        (
            host.with("window"),
            matches!(mode, MemoHost::Sticker | MemoHost::Editor),
        ),
    ];
    ui.data_mut(|d| {
        for (key, value) in flags {
            d.insert_temp(key, value);
        }
    });
    draw(ui);
    ui.data_mut(|d| {
        for (key, _) in flags {
            d.remove::<bool>(key);
        }
        let key = Id::new(HOST_ACTION);
        let action = d.get_temp::<HostAction>(key);
        d.remove::<HostAction>(key);
        action
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HostAction {
    Star,
    Schedule,
    Alarm,
    StickerMenu,
    OpenSticker,
    Trash,
    Purge,
    Font,
    TakeOut,
}

pub const PICTURE_BASE: u32 = 0xE000;
pub fn placeholder(id: u32) -> char {
    char::from_u32(PICTURE_BASE + id.min(0x18FF)).unwrap_or('\u{E000}')
}
/// The places of pictures and tables in a text: the number of the character,
/// its first byte, and the character.
fn placeholders(text: &str) -> Vec<(usize, usize, char)> {
    // Hardly any other letter begins with one of these bytes.
    let marked = |bytes: &[u8]| (bytes.iter()).fold(false, |any, b| any | matches!(b, 0xEE | 0xEF));
    let mut out = vec![];
    let (mut chars, mut counted) = (0, 0);
    for (n, part) in text.as_bytes().chunks(256).enumerate() {
        if !marked(part) {
            continue;
        }
        for (k, _) in (part.iter().enumerate()).filter(|(_, b)| marked(&[**b])) {
            let at = n * 256 + k;
            if let Some(c) = text[at..]
                .chars()
                .next()
                .filter(|c| picture_id(*c).is_some())
            {
                chars += text[counted..at].chars().count();
                counted = at;
                out.push((chars, at, c));
            }
        }
    }
    out
}
fn picture_id(c: char) -> Option<u32> {
    let v = c as u32;
    (PICTURE_BASE..=PICTURE_BASE + 0x18FF)
        .contains(&v)
        .then(|| v - PICTURE_BASE)
}
impl Tab {
    /// True when the block's placeholder is still present in the text. A
    /// table built before tables could be positioned (`!positioned`, see
    /// `Table::positioned`) has no placeholder at all and always shows,
    /// the same as before that existed.
    pub fn shows(&self, block: &Block) -> bool {
        match block {
            Block::Picture(p) => self.body.contains(placeholder(p.id)),
            Block::Table(t) => !t.positioned || self.body.contains(placeholder(t.id)),
        }
    }
    /// The next id unused by any picture or table in this tab, so a new
    /// placeholder character never collides with one already in the text.
    fn next_block_id(&self) -> u32 {
        self.blocks
            .iter()
            .map(|b| match b {
                Block::Picture(p) => p.id + 1,
                Block::Table(t) => t.id + 1,
            })
            .max()
            .unwrap_or(0)
    }
    /// Insert a picture at a character range, replacing it. Returns the caret.
    pub fn insert_picture(&mut self, range: Range<usize>, mut picture: Picture) -> usize {
        picture.id = self.next_block_id();
        picture.instance = new_block_instance();
        let c = placeholder(picture.id);
        self.blocks.push(Block::Picture(picture));
        replace_chars(&mut self.body, range.clone(), &c.to_string());
        range.start + 1
    }
    /// Insert a table at a character range, replacing it, the same way
    /// `insert_picture` does for an image: the table gets a fresh id, a
    /// placeholder character takes its place in the text, and it renders
    /// inline there from then on. Returns the caret.
    pub fn insert_table(&mut self, range: Range<usize>, mut table: Table) -> usize {
        table.id = self.next_block_id();
        table.instance = new_block_instance();
        table.positioned = true;
        let c = placeholder(table.id);
        self.blocks.push(Block::Table(table));
        replace_chars(&mut self.body, range.clone(), &c.to_string());
        range.start + 1
    }
    fn new(title: String) -> Self {
        Self {
            id: 0,
            title,
            body: String::new(),
            hidden: false,
            spans: vec![],
            blocks: vec![],
        }
    }

    fn remove_blocks(&mut self, indices: &[usize]) -> Option<Vec<usize>> {
        let indices: std::collections::HashSet<_> = indices.iter().copied().collect();
        let mut markers = std::collections::HashSet::new();
        let mut index = 0;
        self.blocks.retain(|block| {
            let remove = indices.contains(&index);
            index += 1;
            if remove {
                markers.extend(block.marker());
            }
            !remove
        });
        if markers.is_empty() {
            return None;
        }
        let mut cursor_map = vec![0];
        let mut after = 0;
        self.body.retain(|c| {
            let keep = !markers.contains(&c);
            after += usize::from(keep);
            cursor_map.push(after);
            keep
        });
        for span in &mut self.spans {
            span.range = map_removed_chars(&cursor_map, &span.range);
        }
        self.spans.retain(|span| !span.range.is_empty());
        Some(cursor_map)
    }
}

fn map_removed_chars(map: &[usize], range: &Range<usize>) -> Range<usize> {
    let last = map.len() - 1;
    map[range.start.min(last)]..map[range.end.min(last)]
}
/// One reversible step. Body text and every table share one ordered list,
/// so Ctrl+Z walks back through what was done, in the order it was done.
enum UndoKind {
    /// The tab's text and formatting before an edit.
    Body {
        tab: usize,
        text: String,
        spans: Vec<Span>,
    },
    /// Body formatting can change without editing the text.
    Style { tab: usize, spans: Vec<Span> },
    Sizes {
        tab: usize,
        default: f32,
        typing: u8,
        spans: Vec<(u64, Vec<Span>)>,
    },
    /// A table as it was before a cell edit, paste, row/column change, merge ...
    Table { tab: usize, bi: usize, table: Table },
    /// A table was pasted into the text: undo removes it again.
    TableInserted {
        tab: usize,
        id: u32,
        text: String,
        spans: Vec<Span>,
    },
    /// A table was deleted: undo puts it back.
    TableDeleted {
        tab: usize,
        bi: usize,
        table: Table,
        text: String,
        spans: Vec<Span>,
    },
}
impl UndoKind {
    /// The memory it takes, about.
    fn bytes(&self) -> usize {
        let of_text = |text: &str, spans: &[Span]| text.len() + size_of_val(spans);
        let of_table = |t: &Table| {
            let cells = t.cells.iter().flatten();
            cells.map(|c| size_of::<Cell>() + c.text.len()).sum()
        };
        match self {
            Self::Body { text, spans, .. } | Self::TableInserted { text, spans, .. } => {
                of_text(text, spans)
            }
            Self::Sizes { spans, .. } => spans.iter().map(|(_, s)| size_of_val(&s[..])).sum(),
            Self::Style { spans, .. } => size_of_val(&spans[..]),
            Self::Table { table, .. } => of_table(table),
            Self::TableDeleted {
                table, text, spans, ..
            } => of_table(table) + of_text(text, spans),
        }
    }
    fn tab(&self) -> usize {
        match self {
            Self::Body { tab, .. }
            | Self::Sizes { tab, .. }
            | Self::Style { tab, .. }
            | Self::Table { tab, .. }
            | Self::TableInserted { tab, .. }
            | Self::TableDeleted { tab, .. } => *tab,
        }
    }
}
struct UndoEntry {
    seq: u64,
    label: &'static str,
    kind: UndoKind,
    /// When it was last extended (egui time): typing runs are one step.
    at: f64,
}
/// Ordered undo/redo history. A copy of a document starts with no history.
#[derive(Default)]
pub struct UndoStack {
    entries: Vec<UndoEntry>,
    redo: Vec<UndoEntry>,
    next: u64,
}
impl Clone for UndoStack {
    fn clone(&self) -> Self {
        Self::default()
    }
}
impl UndoStack {
    const MAX: usize = 200;
    /// What all steps may take together. One of a long memo holds its whole
    /// text, and they stay when its window is closed.
    const MAX_BYTES: usize = 32 << 20;
    fn push(&mut self, label: &'static str, kind: UndoKind, now: f64) {
        self.redo.clear();
        self.next += 1;
        self.entries.push(UndoEntry {
            seq: self.next,
            label,
            kind,
            at: now,
        });
        let mut bytes = 0;
        let fits = |e: &&UndoEntry| {
            bytes += e.kind.bytes();
            bytes <= Self::MAX_BYTES
        };
        let last = self.entries.iter().rev().take(Self::MAX);
        let kept = last.take_while(fits).count().max(1);
        self.entries.drain(..self.entries.len() - kept);
    }
    /// Typing in the same tab within a second of the last change is one step.
    fn push_body(&mut self, tab: usize, text: String, spans: Vec<Span>, now: f64) {
        if self.redo.is_empty() {
            if let Some(last) = self.entries.last_mut() {
                if matches!(&last.kind, UndoKind::Body { tab: t, .. } if *t == tab)
                    && now - last.at < 1.0
                {
                    last.at = now;
                    return;
                }
            }
        }
        self.push("본문 편집", UndoKind::Body { tab, text, spans }, now);
    }
    /// A change of the look of some cells. One that follows the mouse
    /// (`live`: a color being mixed) is one step until it rests.
    fn push_look(&mut self, look: Look, live: bool, before: UndoKind, now: f64) {
        let label = look.label();
        if let (true, true, Some(last)) = (live, self.redo.is_empty(), self.entries.last_mut()) {
            if let (UndoKind::Table { tab, bi, .. }, UndoKind::Table { tab: t, bi: b, .. }) =
                (&last.kind, &before)
            {
                if (tab, bi, last.label) == (t, b, label) && now - last.at < 1. {
                    last.at = now;
                    return;
                }
            }
        }
        self.push(label, before, now);
    }
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }
}
/// Where text `old` and `new` start to differ, and where the changed part
/// of `new` ends: the caret goes there after an undo.
fn change_end(old: &str, new: &str) -> usize {
    let a: Vec<char> = old.chars().collect();
    let b: Vec<char> = new.chars().collect();
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a[head..]
        .iter()
        .rev()
        .zip(b[head..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    b.len() - tail
}
/// What the find bar of a memo's window found in the tab that is shown.
#[derive(Clone, Default)]
pub struct Found {
    pub ranges: Vec<Range<usize>>,
    /// The one the user is at.
    pub at: usize,
    /// It moved: bring it into view.
    pub follow: bool,
}
#[derive(Clone)]
pub struct Document {
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub trash: Vec<Tab>,
    next_tab_id: u64,
    pub font_size: f32,
    pub font_name: String,
    pub opacity: f32,
    pub toolbar_visible: bool,
    pub zoom: f32,
    pub requested_selection: Option<Range<usize>>,
    pub requested_tab: Option<usize>,
    pub status: String,
    pub image_scale: f32,
    pub image_fit: bool,
    pub format: Format,
    pub editing: bool,
    selection: Range<usize>,
    selected_cell: Option<(usize, usize, usize)>,
    pub(crate) rename: Option<usize>,
    tab_scroll: usize,
    ime: bool,
    zoom_until: f64,
    first_tab_changed: bool,
    tab_generation: u64,
    /// The picture that has its tools, and the tab it is in.
    selected_picture: Option<(usize, u32)>,
    /// Where a right click on the picture asked for its toolbar.
    picture_tool_at: Option<egui::Pos2>,
    /// The caret as of the last frame: a move that the editor did not scroll
    /// to (list helpers, undo, pastes) is followed here.
    last_caret: usize,
    tsel: Option<TSel>,
    /// A tool of the memo was used on the selected cells: the keyboard stays
    /// with them.
    keep_cells: bool,
    /// The keyboard was with the cells of a table in the last frame: also
    /// Escape is for them first.
    pub(crate) keys_in_cells: bool,
    /// The cell the keyboard went to, on the screen: it is brought into view.
    cell_to_show: Option<Rect>,
    /// The first letter of an IME came to the selected cell, in this frame.
    ime_opens: bool,
    /// What the IME composes was begun on the selected cell.
    ime_begun: bool,
    /// The window the memo was used in last. It can be open in two (the list
    /// and its sticker): what is selected in it belongs to one of them.
    used_in: Option<egui::ViewportId>,
    /// See [`leave_title`].
    from_title: Option<FromTitle>,
    undo: UndoStack,
    undo_cursor: Option<usize>,
    /// The text takes the keyboard (back) in the next frame.
    undo_focus: bool,
    pub found: Found,
}
impl Default for Document {
    fn default() -> Self {
        let mut first = Tab::new("본문".into());
        first.id = 1;
        Self {
            tabs: vec![first],
            active: 0,
            trash: vec![],
            next_tab_id: 2,
            font_size: 13.333,
            font_name: "맑은 고딕".into(),
            opacity: 1.,
            toolbar_visible: true,
            zoom: 1.,
            requested_selection: None,
            requested_tab: None,
            status: String::new(),
            image_scale: 1.,
            image_fit: false,
            format: Format::default(),
            editing: false,
            selection: 0..0,
            selected_cell: None,
            rename: None,
            tab_scroll: 0,
            ime: false,
            zoom_until: 0.,
            first_tab_changed: false,
            tab_generation: 0,
            selected_picture: None,
            picture_tool_at: None,
            last_caret: 0,
            tsel: None,
            keep_cells: false,
            keys_in_cells: false,
            cell_to_show: None,
            ime_opens: false,
            ime_begun: false,
            used_in: None,
            from_title: None,
            undo: UndoStack::default(),
            undo_cursor: None,
            undo_focus: false,
            found: Found::default(),
        }
    }
}
impl Document {
    /// The selected characters of the tab that is shown.
    pub fn selection_range(&self) -> Range<usize> {
        self.selection.clone()
    }
    /// The selected text of the tab that is shown, without pictures.
    pub fn selected_text(&self) -> String {
        let Some(tab) = self.tabs.get(self.active) else {
            return String::new();
        };
        let range = self.selection.clone();
        let text: String = tab
            .body
            .chars()
            .skip(range.start)
            .take(range.len())
            .collect();
        strip_pictures(&text)
    }
    /// Puts `with` in place of every range of characters (in order, apart
    /// from each other) of a tab, as one step to undo. Formatting stays with
    /// its text.
    pub fn replace_ranges(&mut self, tab: usize, ranges: &[Range<usize>], with: &str, now: f64) {
        let Some(t) = self.tabs.get_mut(tab) else {
            return;
        };
        let before = UndoKind::Body {
            tab,
            text: t.body.clone(),
            spans: t.spans.clone(),
        };
        let added = with.chars().count();
        // In one go: a long memo can hold thousands of them.
        let mut text = String::with_capacity(t.body.len());
        let (mut rest, mut at) = (t.body.as_str(), 0);
        for r in ranges {
            let (kept, from) = rest.split_at(char_byte(rest, r.start - at));
            text.push_str(kept);
            text.push_str(with);
            rest = &from[char_byte(from, r.len())..];
            at = r.end;
        }
        text.push_str(rest);
        t.body = text;
        for r in ranges.iter().rev() {
            crate::catalog::remap_spans(&mut t.spans, r.start, r.end, added);
        }
        self.first_tab_changed |= tab == 0;
        self.undo.push("바꾸기", before, now);
    }
    pub fn normalize_tab_ids(&mut self) {
        let mut reserved: std::collections::HashSet<_> = self
            .tabs
            .iter()
            .chain(&self.trash)
            .map(|tab| tab.id)
            .filter(|&id| id != 0)
            .collect();
        let mut seen = std::collections::HashSet::new();
        let highest = reserved.iter().copied().max().unwrap_or(0);
        let mut next = highest.wrapping_add(1).max(1);
        for tab in self.tabs.iter_mut().chain(&mut self.trash) {
            if tab.id != 0 && seen.insert(tab.id) {
                continue;
            }
            while reserved.contains(&next) {
                next = next.wrapping_add(1).max(1);
            }
            tab.id = next;
            reserved.insert(next);
            next = next.wrapping_add(1).max(1);
        }
        self.next_tab_id = next;
    }
    fn push_tab(&mut self, title: String) {
        let mut tab = Tab::new(title);
        tab.id = self.allocate_tab_id();
        self.tabs.push(tab);
    }
    fn allocate_tab_id(&mut self) -> u64 {
        while self
            .tabs
            .iter()
            .chain(&self.trash)
            .any(|existing| existing.id == self.next_tab_id)
        {
            self.next_tab_id = self.next_tab_id.wrapping_add(1).max(1);
        }
        let id = self.next_tab_id;
        self.next_tab_id = id.wrapping_add(1).max(1);
        id
    }
    pub fn plain_text(&self, first_body: &str) -> String {
        let mut parts = vec![strip_pictures(first_body)];
        for (i, t) in self.tabs.iter().enumerate() {
            if i > 0 {
                parts.push(strip_pictures(&t.body));
            }
            for b in &t.blocks {
                if let Block::Table(t) = b {
                    parts.push(t.tsv());
                }
            }
        }
        parts.join("\n")
    }
    pub fn has_images(&self) -> bool {
        self.tabs.iter().any(|t| {
            t.blocks
                .iter()
                .any(|b| matches!(b, Block::Picture(_)) && t.shows(b))
        })
    }
    pub fn has_tables(&self) -> bool {
        self.tabs
            .iter()
            .any(|t| (t.blocks.iter()).any(|b| matches!(b, Block::Table(_)) && t.shows(b)))
    }
    /// Nothing but text: no tables, pictures, tabs or formatting.
    pub fn is_plain(&self) -> bool {
        let formatted = |t: &Tab| t.spans.iter().any(|s| s.format != Format::default());
        self.tabs.len() == 1 && self.tabs[0].blocks.is_empty() && !formatted(&self.tabs[0])
    }
    /// Number of steps that can still be undone.
    #[cfg(test)]
    pub fn undo_steps(&self) -> usize {
        self.undo.len()
    }
    /// Undoes the latest step of the body or of any table. Returns the text
    /// for the status line, `None` when there is nothing to undo.
    pub fn undo(&mut self) -> Option<String> {
        self.apply_history(false)
    }
    pub fn redo(&mut self) -> Option<String> {
        self.apply_history(true)
    }
    /// `undo`, asked for outside the text itself (in the find bar).
    pub fn undo_replacement(&mut self) {
        if let Some(what) = self.undo() {
            self.status = what;
            self.first_tab_changed = true;
        }
    }
    fn apply_history(&mut self, redo: bool) -> Option<String> {
        let e = if redo {
            self.undo.redo.pop()?
        } else {
            self.undo.entries.pop()?
        };
        let tab = e.kind.tab();
        let current = self.tabs.get(tab)?;
        let inverse_kind = match &e.kind {
            UndoKind::Body { .. } => UndoKind::Body {
                tab,
                text: current.body.clone(),
                spans: current.spans.clone(),
            },
            UndoKind::Sizes { .. } => self.sizes_now(),
            UndoKind::Style { .. } => UndoKind::Style {
                tab,
                spans: current.spans.clone(),
            },
            UndoKind::Table { bi, .. } => {
                let Block::Table(table) = current.blocks.get(*bi)? else {
                    return None;
                };
                UndoKind::Table {
                    tab,
                    bi: *bi,
                    table: table.clone(),
                }
            }
            UndoKind::TableInserted { id, .. } => {
                let bi = current
                    .blocks
                    .iter()
                    .position(|b| matches!(b, Block::Table(t) if t.id == *id))?;
                let Block::Table(table) = &current.blocks[bi] else {
                    return None;
                };
                UndoKind::TableDeleted {
                    tab,
                    bi,
                    table: table.clone(),
                    text: current.body.clone(),
                    spans: current.spans.clone(),
                }
            }
            UndoKind::TableDeleted { table, .. } => UndoKind::TableInserted {
                tab,
                id: table.id,
                text: current.body.clone(),
                spans: current.spans.clone(),
            },
        };
        let inverse = UndoEntry {
            seq: e.seq,
            label: e.label,
            at: f64::NEG_INFINITY,
            kind: inverse_kind,
        };
        let label = format!(
            "{} #{} · {}",
            if redo {
                "다시 실행"
            } else {
                "실행 취소"
            },
            e.seq,
            e.label
        );
        // A table step keeps the cells selected that have the keyboard (so
        // the next Ctrl+Z still reaches the history). After any other, or
        // one in another tab, the text takes it.
        let table = matches!(e.kind, UndoKind::Table { .. });
        if let Some(s) = self.tsel.as_mut().filter(|s| table && s.tab == tab) {
            s.editing = false;
            s.drag = false;
            s.orig.clear();
        } else {
            self.tsel = None;
            self.selected_cell = None;
            self.undo_focus = true;
        }
        match e.kind {
            UndoKind::Body { tab, text, spans } => {
                let t = self.tabs.get_mut(tab)?;
                self.undo_cursor = Some(change_end(&t.body, &text));
                self.undo_focus = true;
                t.body = text;
                t.spans = spans;
                self.active = tab;
            }
            UndoKind::Sizes {
                default,
                typing,
                spans,
                ..
            } => {
                self.font_size = default;
                self.format.size_pt = typing;
                for (id, old) in spans {
                    if let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) {
                        t.spans = old;
                    }
                }
            }
            UndoKind::Style { tab, spans } => {
                self.tabs.get_mut(tab)?.spans = spans;
                self.active = tab;
            }
            UndoKind::Table { tab, bi, table } => {
                if let Some(Block::Table(t)) =
                    self.tabs.get_mut(tab).and_then(|t| t.blocks.get_mut(bi))
                {
                    *t = table;
                }
                self.active = tab.min(self.tabs.len() - 1);
            }
            UndoKind::TableInserted {
                tab,
                id,
                text,
                spans,
            } => {
                let t = self.tabs.get_mut(tab)?;
                t.blocks
                    .retain(|b| !matches!(b, Block::Table(x) if x.id == id));
                t.body = text;
                t.spans = spans;
                self.active = tab;
            }
            UndoKind::TableDeleted {
                tab,
                bi,
                table,
                text,
                spans,
            } => {
                let t = self.tabs.get_mut(tab)?;
                let at = bi.min(t.blocks.len());
                t.blocks.insert(at, Block::Table(table));
                t.body = text;
                t.spans = spans;
                self.active = tab;
            }
        }
        if redo {
            self.undo.entries.push(inverse);
        } else {
            self.undo.redo.push(inverse);
        }
        Some(label)
    }
    /// Selects the whole text of the tab shown (from its context menu).
    pub fn select_all(&mut self) {
        // The tab is named: a selection asked for alone opens the first tab.
        self.requested_tab = Some(self.active);
        self.requested_selection = Some(0..self.tabs[self.active].body.chars().count());
    }
    pub fn add_tab(&mut self) {
        let n = self.tabs.len() + 1;
        self.push_tab(format!("탭 {n}"));
        self.active = self.tabs.len() - 1;
        self.selection = 0..0;
        self.selected_cell = None;
        self.tsel = None;
    }
    pub fn delete_tab(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        self.trash.push(self.tabs.remove(index));
        // History points at tab numbers that just changed.
        self.undo = UndoStack::default();
        self.tsel = None;
        self.first_tab_changed |= index == 0;
        if self.tabs.is_empty() {
            self.push_tab("본문".into());
        }
        self.active = self.active.min(self.tabs.len() - 1);
        if self.tabs[self.active].hidden {
            self.active = self.tabs.iter().position(|t| !t.hidden).unwrap_or(0);
        }
        self.selection = 0..0;
        self.selected_cell = None;
    }

    pub(crate) fn remove_collection_blocks(&mut self, tab: usize, indices: &[usize]) {
        let cursor_map = self.tabs[tab].remove_blocks(indices);
        self.first_tab_changed |= tab == 0;
        // History in this tab may refer to removed blocks or old character
        // offsets. Other tabs still have valid histories.
        self.undo.entries.retain(|entry| entry.kind.tab() != tab);
        self.undo.redo.retain(|entry| entry.kind.tab() != tab);
        if self.active == tab {
            self.selected_cell = None;
            self.tsel = None;
            self.leave_picture();
            self.undo_cursor = None;
            if let Some(map) = cursor_map {
                self.selection = map_removed_chars(&map, &self.selection);
                self.requested_tab = Some(tab);
                self.requested_selection = Some(self.selection.clone());
            }
        }
    }
    /// Change one thing about each selected character (`edit`), keeping the
    /// rest of its formatting. `what`: the name of the step to undo.
    fn restyle(&mut self, what: &'static str, edit: impl Fn(&mut Format)) {
        let tab = &mut self.tabs[self.active];
        let chars = tab.body.chars().count();
        let range = self.selection.start.min(chars)..self.selection.end.min(chars);
        let winner = winning_spans(&tab.spans, chars);
        let mut runs: Vec<Span> = vec![];
        for i in range {
            let mut f = match winner.get(i) {
                Some(&w) if w != u32::MAX => tab.spans[w as usize].format.clone(),
                _ => Format::default(),
            };
            let old = f.clone();
            edit(&mut f);
            if f == old {
                continue;
            }
            match runs.last_mut() {
                Some(r) if r.range.end == i && r.format == f => r.range.end = i + 1,
                _ => runs.push(Span {
                    range: i..i + 1,
                    format: f,
                }),
            }
        }
        if !runs.is_empty() {
            let (tab, spans) = (self.active, tab.spans.clone());
            self.tabs[tab].spans.extend(runs);
            let before = UndoKind::Style { tab, spans };
            self.undo.push(what, before, f64::NEG_INFINITY);
        }
    }
    /// The text and formats of the tab that is shown, for a step to undo.
    fn body_now(&self) -> UndoKind {
        let t = &self.tabs[self.active];
        UndoKind::Body {
            tab: self.active,
            text: t.body.clone(),
            spans: t.spans.clone(),
        }
    }
    /// Puts a picture in the place of what is selected; the caret goes
    /// behind it.
    fn drop_picture(&mut self, picture: Picture) {
        let (range, before) = (self.selection.clone(), self.body_now());
        let tab = &mut self.tabs[self.active];
        let caret = tab.insert_picture(range.clone(), picture);
        crate::catalog::remap_spans(&mut tab.spans, range.start, range.end, 1);
        self.undo.push("그림 넣기", before, f64::NEG_INFINITY);
        self.selection = caret..caret;
        self.requested_tab = Some(self.active);
        self.requested_selection = Some(caret..caret);
    }
    /// Lets the next frame write `text` behind what is selected, as if it was
    /// typed: with a step to undo, and the formats after it move along.
    fn write_next(&mut self, ctx: &egui::Context, id: Id, text: &str) {
        let at = self.selection.end;
        self.requested_tab = Some(self.active);
        self.requested_selection = Some(at..at);
        let events = vec![egui::Event::Text(text.into())];
        ctx.data_mut(|d| d.insert_temp(id.with("edit_menu_events"), events));
        ctx.request_repaint();
    }
    /// The selected cells of the tab that is shown: which block, and where.
    fn selected_cells(&self) -> Option<(usize, crate::table_edit::Rng)> {
        let table = |bi: usize| match self.tabs.get(self.active)?.blocks.get(bi)? {
            Block::Table(t) => Some(t),
            Block::Picture(_) => None,
        };
        let inside =
            |t: &Table, (r, c): (usize, usize)| r < t.cells.len() && c < crate::table_edit::cols(t);
        if let Some(s) = self.tsel.as_ref().filter(|s| s.tab == self.active) {
            let t = table(s.bi).filter(|t| inside(t, s.anchor) && inside(t, s.head))?;
            return Some((s.bi, s.range(t)));
        }
        let (bi, r, c) = self.selected_cell?;
        let t = table(bi).filter(|t| inside(t, (r, c)))?;
        Some((bi, crate::table_edit::span_rect(t, r, c)))
    }
    /// Lets go of the selected cells.
    fn leave_cells(&mut self, now: f64) {
        self.selected_cell = None;
        if let Some(s) = self.tsel.take() {
            self.end_writing(s, now);
        }
    }
    fn leave_picture(&mut self) {
        self.selected_picture = None;
        self.picture_tool_at = None;
    }
    /// The selected picture, if it is in the text that is shown.
    fn picture_shown(&self) -> Option<u32> {
        let (_, id) = self.selected_picture.filter(|p| p.0 == self.active)?;
        let text = &self.tabs.get(self.active)?.body;
        text.contains(placeholder(id)).then_some(id)
    }
    /// Puts a picture on the clipboard. Said either way: nothing else shows
    /// it.
    fn copy_picture(&mut self, id: u32) -> bool {
        let blocks = &self.tabs[self.active].blocks;
        let Some(p) = blocks.iter().find_map(|b| match b {
            Block::Picture(p) if p.id == id => Some(p),
            _ => None,
        }) else {
            return false;
        };
        let copied = crate::clipboard_copy::Clipboard::new().and_then(|mut c| {
            c.set_image(arboard::ImageData {
                width: p.width,
                height: p.height,
                bytes: p.rgba(),
            })
        });
        let done = copied.is_ok();
        self.status = match copied {
            Ok(()) => "이미지를 복사했어요".into(),
            Err(e) => format!("이미지를 복사하지 못했어요: {e}"),
        };
        done
    }
    /// The window the memo was used in last is this one, or it was in none.
    pub(crate) fn used_here(&self, ctx: &egui::Context) -> bool {
        self.used_in.is_none_or(|v| v == ctx.viewport_id())
    }
    /// The memo has something selected that Escape lets go of first.
    pub(crate) fn takes_escape(&self) -> bool {
        self.keys_in_cells || self.picture_shown().is_some()
    }
    /// What was written in a cell that is no longer selected is a step of
    /// its own to undo.
    fn end_writing(&mut self, mut s: TSel, now: f64) {
        let block = self.tabs.get(s.tab).and_then(|t| t.blocks.get(s.bi));
        if let Some(Block::Table(t)) = block {
            tbl_end(t, &mut s, &mut self.undo, now);
        }
    }
    fn cell_looks(&self) -> Option<Looks> {
        let (bi, rng) = self.selected_cells()?;
        match &self.tabs[self.active].blocks[bi] {
            Block::Table(t) => Some(Looks::of(t, rng)),
            Block::Picture(_) => None,
        }
    }
    /// Changes the look of the selected cells, as one step to undo. False
    /// when no cell is selected.
    fn look_at_cells(&mut self, look: Look, live: bool, now: f64) -> bool {
        let Some((bi, rng)) = self.selected_cells() else {
            return false;
        };
        let tab = self.active;
        if let Block::Table(t) = &mut self.tabs[tab].blocks[bi] {
            let typing = self.tsel.as_ref().filter(|s| s.editing);
            let before = before_look(t, typing, (tab, bi));
            look.apply(t, rng);
            self.undo.push_look(look, live, before, now);
        }
        true
    }
    /// Color (`highlight`: false) or highlight the selected text; of cells,
    /// the text color or the fill. With nothing selected, the color is for
    /// what is typed next.
    pub fn paint_selection(&mut self, highlight: bool, k: u8) {
        let look = if highlight {
            Look::Fill(cell_look::color_at(k, &HIGHLIGHTS))
        } else {
            Look::Ink(cell_look::color_at(k, &TEXT_COLORS))
        };
        if self.look_at_cells(look, false, f64::NEG_INFINITY) {
            return;
        }
        let set = |f: &mut Format| {
            if highlight {
                f.highlight = k;
            } else {
                f.color = k;
            }
        };
        if self.selection.is_empty() {
            set(&mut self.format);
        } else {
            self.restyle(if highlight { "형광펜" } else { "글자색" }, set);
        }
    }

    pub fn toggle_format(&mut self, kind: usize) {
        if let Some(now) = self.cell_looks() {
            self.look_at_cells(Look::toggle(kind, &now), false, f64::NEG_INFINITY);
            return;
        }
        // On a selection: on unless every selected character has it.
        let on = if !self.selection.is_empty() {
            let tab = &self.tabs[self.active];
            let chars = tab.body.chars().count();
            let winner = winning_spans(&tab.spans, chars);
            let range = self.selection.start.min(chars)..self.selection.end.min(chars);
            !range.clone().all(|i| match winner[i] {
                u32::MAX => false,
                w => *flag(&mut tab.spans[w as usize].format.clone(), kind),
            }) || range.is_empty()
        } else {
            !*flag(&mut self.format, kind)
        };
        self.set_format(kind, on);
    }
    /// Turn one style (`kind`: 0 bold, 1 italic, 2 underline, 3 strike) on
    /// or off for the selected cells, or for the selection and what is typed
    /// next.
    fn set_format(&mut self, kind: usize, on: bool) {
        if self.look_at_cells(Look::Flag(kind, on), false, f64::NEG_INFINITY) {
            return;
        }
        *flag(&mut self.format, kind) = on;
        if !self.selection.is_empty() {
            // Only this one style changes; colors and the other styles of
            // each selected character stay.
            let what = ["굵게", "기울임", "밑줄", "취소선"][kind.min(3)];
            self.restyle(what, |f| *flag(f, kind) = on);
        }
    }
    fn sizes_now(&self) -> UndoKind {
        UndoKind::Sizes {
            tab: self.active,
            default: self.font_size,
            typing: self.format.size_pt,
            spans: self.tabs.iter().map(|t| (t.id, t.spans.clone())).collect(),
        }
    }

    fn apply_size(&mut self, pt: u8, all: bool) {
        let pt = pt.clamp(6, 48);
        let size = f32::from(pt) / 0.75;
        if all {
            self.normalize_tab_ids();
            let before = self.sizes_now();
            self.font_size = size;
            self.format.size_pt = 0;
            for tab in &mut self.tabs {
                // A default run can mask an older run: do not remove it.
                for span in &mut tab.spans {
                    span.format.size_pt = 0;
                }
            }
            self.undo
                .push("글자 크기 전체 적용", before, f64::NEG_INFINITY);
        } else if !self.look_at_cells(Look::Size(Some(size)), false, f64::NEG_INFINITY) {
            let value = if (self.font_size - size).abs() < 0.01 {
                0
            } else {
                pt
            };
            if self.selection.is_empty() {
                self.format.size_pt = value;
            } else {
                self.restyle("글자 크기", |f| f.size_pt = value);
            }
        }
    }

    fn point_size_at(&self, at: usize) -> u8 {
        self.tabs
            .get(self.active)
            .and_then(|t| t.spans.iter().rev().find(|s| s.range.contains(&at)))
            .map_or(0, |s| s.format.size_pt)
    }

    fn current_size(&self) -> f32 {
        let pt = if self.selection.is_empty() {
            self.format.size_pt
        } else {
            self.point_size_at(self.selection.start)
        };
        if pt == 0 {
            self.font_size
        } else {
            f32::from(pt) / 0.75
        }
    }

    /// What the font dialog starts from: the memo's font and size, and the
    /// styles of the selection (a style only when every selected character
    /// has it, a color only when they share it), or of what is typed next.
    pub fn font_choice(&self) -> FontChoice {
        let tab = self.active.min(self.tabs.len().saturating_sub(1));
        let cells = self.selected_cells().filter(|_| tab == self.active);
        let mut start = self.format.clone();
        if let Some(looks) = self.cell_looks().filter(|_| cells.is_some()) {
            start = Format {
                color: cell_look::index_of(looks.ink, &TEXT_COLORS),
                highlight: cell_look::index_of(looks.fill, &HIGHLIGHTS),
                ..looks.format
            };
        } else if let Some(t) = self.tabs.get(tab) {
            let chars = t.body.chars().count();
            let range = self.selection.start.min(chars)..self.selection.end.min(chars);
            if !range.is_empty() {
                let winner = winning_spans(&t.spans, chars);
                let at = |i: usize| match winner[i] {
                    u32::MAX => Format::default(),
                    w => t.spans[w as usize].format.clone(),
                };
                let first = at(range.start);
                start = first.clone();
                for i in range {
                    let mut f = at(i);
                    for kind in 0..4 {
                        if !*flag(&mut f, kind) {
                            *flag(&mut start, kind) = false;
                        }
                    }
                    if f.color != first.color {
                        start.color = MIXED;
                    }
                    if f.highlight != first.highlight {
                        start.highlight = MIXED;
                    }
                }
            }
        }
        let size = self
            .cell_looks()
            .and_then(|l| l.size.flatten())
            .unwrap_or_else(|| self.current_size());
        FontChoice {
            font_name: self.font_name.clone(),
            font_size: size,
            initial_size: size,
            all_sizes: false,
            format: start.clone(),
            start,
            tab,
            selection: self.selection.clone(),
            cells,
        }
    }
    /// The font dialog's "확인": font family for the whole memo, and
    /// each style or color the dialog changed for the text selected when it
    /// opened (what was not changed keeps each character's own).
    pub fn apply_font_choice(&mut self, c: &FontChoice) {
        if !c.font_name.is_empty() {
            self.font_name.clone_from(&c.font_name);
        }
        let resize = c.font_size.is_finite()
            && c.font_size > 0.
            && (c.all_sizes || c.font_size != c.initial_size);
        if !resize && c.format == c.start {
            return;
        }
        // The text may have been clicked elsewhere while the dialog was
        // open: the styles go to what was selected when it opened.
        let selection = self.selection.clone();
        let cells = (self.tsel.clone(), self.selected_cell);
        if c.tab == self.active {
            self.selection = c.selection.clone();
            (self.tsel, self.selected_cell) = (None, None);
            if let Some((bi, (r0, c0, r1, c1))) = c.cells {
                let head = (r1, c1);
                self.tsel = Some(TSel {
                    head,
                    ..TSel::at(c.tab, bi, (r0, c0))
                });
            }
        } else {
            let end = self.selection.end;
            self.selection = end..end;
            (self.tsel, self.selected_cell) = (None, None);
        }
        let steps = self.undo.next;
        if resize && (c.all_sizes || c.tab == self.active) {
            self.apply_size((c.font_size * 0.75).round() as u8, c.all_sizes);
        }
        let (mut now, mut was) = (c.format.clone(), c.start.clone());
        for kind in 0..4 {
            let on = *flag(&mut now, kind);
            if on != *flag(&mut was, kind) {
                self.set_format(kind, on);
            }
        }
        for (highlight, new, old) in [
            (false, c.format.color, c.start.color),
            (true, c.format.highlight, c.start.highlight),
        ] {
            if new != old && new != MIXED {
                self.paint_selection(highlight, new);
            }
        }
        // All of it is one step: the first knows how it was before.
        let entries = &mut self.undo.entries;
        if let Some(first) = entries.iter().position(|e| e.seq > steps) {
            entries.truncate(first + 1);
            entries[first].label = "글꼴";
        }
        (self.tsel, self.selected_cell) = cells;
        if c.tab == self.active {
            self.selection = selection;
        }
    }
}
/// A color or highlighter that differs across the selection.
pub const MIXED: u8 = u8::MAX;
fn flag(f: &mut Format, kind: usize) -> &mut bool {
    match kind {
        0 => &mut f.bold,
        1 => &mut f.italic,
        2 => &mut f.underline,
        _ => &mut f.strike,
    }
}
/// What the font dialog edits (see [`Document::font_choice`]).
#[derive(Clone, Debug, PartialEq)]
pub struct FontChoice {
    pub font_name: String,
    /// In the memo's own unit (points are this × 0.75).
    pub font_size: f32,
    initial_size: f32,
    all_sizes: bool,
    pub format: Format,
    /// The styles as they were: only what the dialog changed is applied, so
    /// a selection of mixed styles keeps them unless one is picked.
    start: Format,
    tab: usize,
    selection: Range<usize>,
    cells: Option<(usize, crate::table_edit::Rng)>,
}
impl FontChoice {
    /// The text the preview shows: the selection's first line (up to 24
    /// characters), or a sample.
    pub fn sample(&self, doc: &Document) -> String {
        let picked = doc
            .tabs
            .get(self.tab)
            .filter(|_| self.cells.is_none() && !self.selection.is_empty())
            .map(|t| {
                t.body
                    .chars()
                    .skip(self.selection.start)
                    .take(self.selection.len())
                    .filter(|&c| picture_id(c).is_none())
                    .take_while(|&c| c != '\n')
                    .take(24)
                    .collect::<String>()
            })
            .unwrap_or_default();
        if picked.trim().is_empty() {
            "가나다라 AaBbCc 123".into()
        } else {
            picked
        }
    }
}
/// The font dialog's controls: font, size, styles, colors and a preview of
/// `sample`. Returns whether anything was changed.
pub fn font_panel(ui: &mut egui::Ui, c: &mut FontChoice, sample: &str) -> bool {
    let before = c.clone();
    let list_height = 168.;
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(178.);
            let search = ui.make_persistent_id("font_filter");
            let mut query = ui
                .data(|d| d.get_temp::<String>(search))
                .unwrap_or_default();
            let field = search.with("input");
            let filtered = |query: &str| {
                let filter = query.trim().to_lowercase();
                crate::fonts::choices()
                    .iter()
                    .filter(|name| filter.is_empty() || name.to_lowercase().contains(&filter))
                    .map(String::as_str)
                    .collect::<Vec<_>>()
            };
            let mut matches = filtered(&query);
            let navigate = ui.memory(|m| m.focused().is_none_or(|id| id == field));
            let jumped = if navigate {
                crate::fonts::step(ui, &matches, &mut c.font_name)
            } else {
                None
            };
            let changed = ui
                .horizontal(|ui| {
                    ui.strong("글꼴");
                    ui.add(
                        egui::TextEdit::singleline(&mut query)
                            .id(field)
                            .hint_text("이름 검색")
                            .desired_width(114.),
                    )
                    .changed()
                })
                .inner;
            if changed {
                matches = filtered(&query);
                ui.data_mut(|d| d.insert_temp(search, query.clone()));
            }
            egui::Frame::NONE
                .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
                .corner_radius(4.)
                .inner_margin(egui::Margin::same(3))
                .show(ui, |ui| {
                    let list = egui::ScrollArea::vertical()
                        .id_salt("font_dialog_fonts")
                        .max_height(list_height)
                        .min_scrolled_height(list_height)
                        .auto_shrink([false, false]);
                    let list = if changed {
                        list.vertical_scroll_offset(0.)
                    } else if let Some(k) = jumped {
                        list.vertical_scroll_offset(
                            k.saturating_sub(2) as f32 * (23. + ui.spacing().item_spacing.y),
                        )
                    } else {
                        list
                    };
                    if matches.is_empty() {
                        ui.set_height(list_height);
                        ui.weak("검색 결과 없음");
                    } else {
                        list.show_rows(ui, 23., matches.len(), |ui, rows| {
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                            for &name in &matches[rows] {
                                let face = font_id(ui, 14., name, false);
                                let label = egui::SelectableLabel::new(
                                    c.font_name == name,
                                    RichText::new(name).font(face),
                                );
                                let r = ui.add_sized([ui.available_width(), 23.], label);
                                if r.on_hover_text(name).clicked() {
                                    name.clone_into(&mut c.font_name);
                                    ui.memory_mut(|m| m.request_focus(field));
                                }
                            }
                        });
                    }
                });
        });
        ui.vertical(|ui| {
            ui.strong("크기");
            ui.set_width(84.);
            let mut pt = (c.font_size * 0.75).round();
            if ui
                .add(
                    egui::DragValue::new(&mut pt)
                        .range(6.0..=48.0)
                        .speed(0.2)
                        .fixed_decimals(0)
                        .suffix(" pt"),
                )
                .changed()
            {
                c.font_size = pt.round() / 0.75;
            }
            egui::ScrollArea::vertical()
                .id_salt("font_dialog_sizes")
                .max_height(list_height - 26.)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for v in [
                        8., 9., 10., 11., 12., 14., 16., 18., 20., 24., 28., 32., 36., 48.,
                    ] {
                        if ui
                            .selectable_label((pt - v).abs() < 0.1, format!("{v:.0} pt"))
                            .clicked()
                        {
                            c.font_size = v / 0.75;
                        }
                    }
                });
        });
        ui.vertical(|ui| {
            ui.strong("서식");
            use crate::keys::{combo, Action};
            for (kind, label) in [
                (0, format!("굵게  {}", combo(Action::Bold))),
                (1, format!("기울임  {}", combo(Action::Italic))),
                (2, format!("밑줄  {}", combo(Action::Underline))),
                (3, "취소선".into()),
            ] {
                ui.checkbox(flag(&mut c.format, kind), label);
            }
        });
    });
    ui.add_space(6.);
    for (highlight, title, colors) in [
        (false, "글자 색", &TEXT_COLORS[..]),
        (true, "형광펜", &HIGHLIGHTS[..]),
    ] {
        ui.horizontal(|ui| {
            ui.add_sized([52., 22.], egui::Label::new(title));
            for (k, &(name, col)) in colors.iter().enumerate() {
                let r = color_chip(ui, name, col, highlight);
                let value = if highlight {
                    &mut c.format.highlight
                } else {
                    &mut c.format.color
                };
                if *value == k as u8 {
                    ui.painter().rect_stroke(
                        r.rect,
                        5.,
                        Stroke::new(2.0_f32, ui.visuals().selection.stroke.color),
                        egui::StrokeKind::Inside,
                    );
                }
                if r.clicked() {
                    *value = k as u8;
                }
            }
            let value = if highlight {
                c.format.highlight
            } else {
                c.format.color
            };
            if value == MIXED {
                crate::ui::caption(ui, "여러 색");
            }
        });
    }
    ui.add_space(6.);
    ui.strong("미리보기");
    let size = c.font_size.clamp(6. / 0.75, 48. / 0.75);
    let font = font_id(ui, size, &c.font_name, false);
    let bold_font = font_id(ui, size, &c.font_name, true);
    let mut shown = c.format.clone();
    shown.size_pt = 0;
    if shown.color == MIXED {
        shown.color = 0;
    }
    if shown.highlight == MIXED {
        shown.highlight = 0;
    }
    let ink = ui.visuals().text_color();
    let mut job = layout(sample, &[], &shown, font, bold_font, ink);
    job.wrap.max_width = f32::INFINITY;
    job.wrap.max_rows = 1;
    egui::Frame::NONE
        .fill(ui.visuals().extreme_bg_color)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .corner_radius(4.)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height(72.);
            ui.centered_and_justified(|ui| {
                ui.add(egui::Label::new(job).truncate());
            });
        });
    ui.horizontal_wrapped(|ui| {
        if c.cells.is_none() && ui.selectable_label(c.all_sizes, "크기 전체 적용").clicked() {
            c.all_sizes = !c.all_sizes;
        }
        crate::ui::caption(
            ui,
            if c.all_sizes {
                "모든 본문 탭의 글자 크기를 바꿔요."
            } else if c.cells.is_some() {
                "선택한 셀에 적용해요."
            } else if c.selection.is_empty() {
                "크기와 서식은 다음 입력부터 적용해요."
            } else {
                "크기와 서식은 선택한 글자에만 적용해요."
            },
        );
    });
    *c != before
}

/// Render an inline editor with its footer anchored to the bottom of its available panel.
/// The text widget id is shared with `content`; rendering order does not replace drafts.
pub fn show(
    ui: &mut egui::Ui,
    legacy_body: &mut String,
    doc: &mut Document,
    id: impl Hash,
) -> egui::Response {
    show_with(ui, legacy_body, doc, id, 0.)
}
/// Like [`show`] for panes inside the main window: no window-opacity tool,
/// and `trailing_space` kept free at the right of the lowest row for the
/// caller's own buttons. That is the last row of the tools if it leaves them
/// room, else the tabs, else an empty one.
pub fn show_with(
    ui: &mut egui::Ui,
    legacy_body: &mut String,
    doc: &mut Document,
    id: impl Hash,
    trailing_space: f32,
) -> egui::Response {
    show_sized(ui, legacy_body, doc, id, trailing_space, None)
}

/// The journal scrolls as a whole. Its editors should not grow or shrink
/// as each one approaches the bottom of the viewport.
pub fn journal_draft(ui: &mut egui::Ui, body: &mut String, doc: &mut Document, id: impl Hash) {
    let width = ui.available_width().min(ui.clip_rect().width()).max(32.);
    let tab = doc.tabs.get(doc.active);
    let text = tab.map_or(body.as_str(), |t| &t.body);
    let font = font_id(ui, doc.font_size * doc.zoom, &doc.font_name, false);
    let row = ui.fonts(|f| f.row_height(&font));
    let height = if tab.is_some_and(|t| !t.blocks.is_empty()) {
        10. * row
    } else {
        let mut job = layout(
            text,
            tab.map_or(&[][..], |t| &t.spans),
            &Format::default(),
            font,
            font_id(ui, doc.font_size * doc.zoom, &doc.font_name, true),
            ui.visuals().text_color(),
        );
        job.wrap.max_width = (width - 20.).max(1.);
        job.wrap.max_rows = 10;
        ui.fonts(|f| f.layout_job(job))
            .size()
            .y
            .clamp(3. * row, 10. * row)
    };
    let tools = toolbar_height(width, TOOLS.len() - 1);
    show_sized(ui, body, doc, id, 0., Some(height + tools + 46.));
}

fn show_sized(
    ui: &mut egui::Ui,
    legacy_body: &mut String,
    doc: &mut Document,
    id: impl Hash,
    trailing_space: f32,
    fixed_height: Option<f32>,
) -> egui::Response {
    let id = ui.make_persistent_id(id);
    let top = ui.cursor().min;
    let bottom = ui.clip_rect().bottom().min(ui.ctx().screen_rect().bottom());
    let width = ui.available_width().min(ui.clip_rect().width()).max(32.);
    let height = fixed_height.unwrap_or_else(|| {
        ui.available_height()
            .min((bottom - top.y).max(120.))
            .max(120.)
    });
    let (bounds, _) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
    let mut footer_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt((id, "footer_region"))
            .max_rect(bounds)
            .layout(egui::Layout::bottom_up(egui::Align::Min)),
    );
    let room = width - trailing_space;
    let beside_tools = doc.toolbar_visible && last_tools_width(width, TOOLS.len() - 1) <= room;
    let beside_tabs = tabs_least_width(ui, doc) <= room;
    let tools_first = beside_tools || !beside_tabs || !doc.toolbar_visible;
    if trailing_space > 0. && !beside_tools && !beside_tabs {
        footer_ui.add_space(28.);
    }
    render_footer(
        &mut footer_ui,
        doc,
        id,
        trailing_space,
        tools_first,
        true,
        None,
    );
    let content_bottom =
        (footer_ui.min_rect().top() - ui.spacing().item_spacing.y).max(bounds.top());
    let content_rect =
        egui::Rect::from_min_max(bounds.min, egui::pos2(bounds.right(), content_bottom));
    let mut content_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt((id, "content_region"))
            .max_rect(content_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    content_impl(&mut content_ui, legacy_body, doc, id)
}
/// Render only editable content inside the parent's finite available area.
/// Use `footer` in the parent's bottom panel to keep all controls outside scrolling content.
pub fn content(
    ui: &mut egui::Ui,
    legacy_body: &mut String,
    doc: &mut Document,
    id: impl Hash,
) -> egui::Response {
    let id = ui.make_persistent_id(id);
    content_impl(ui, legacy_body, doc, id)
}
#[derive(Default)]
pub(crate) struct TabStrip {
    pub chips: Vec<(usize, Rect)>,
    pub dragged: Option<u64>,
    pub arrows: [Option<Rect>; 2],
    pub right: f32,
}

/// Render tabs, a divider, then the existing icon tools. `trailing_space` reserves
/// the right end of the icon row for the parent's related-note control.
pub fn footer(
    ui: &mut egui::Ui,
    doc: &mut Document,
    id: impl Hash,
    trailing_space: f32,
    divider: bool,
) -> (egui::Response, TabStrip) {
    let id = ui.make_persistent_id(id);
    let mut strip = TabStrip::default();
    let r = render_footer(ui, doc, id, trailing_space, true, divider, Some(&mut strip));
    (r, strip)
}
/// Maps a char-index cursor position from `old` text to `new` text after an
/// external edit replaced some span of `old` with different content. A
/// position inside the untouched common prefix or suffix is preserved; a
/// position inside the replaced middle region is clamped to just after the
/// common prefix (i.e. where the replacement starts).
fn remap_cursor(old: &str, new: &str, idx: usize) -> usize {
    let old: Vec<char> = old.chars().collect();
    let new: Vec<char> = new.chars().collect();
    let idx = idx.min(old.len());
    let max_common = old.len().min(new.len());
    let prefix = old
        .iter()
        .zip(new.iter())
        .take_while(|(a, b)| a == b)
        .count();
    let mut suffix = 0;
    while suffix < max_common - prefix && old[old.len() - 1 - suffix] == new[new.len() - 1 - suffix]
    {
        suffix += 1;
    }
    if idx <= prefix {
        idx.min(new.len())
    } else if idx >= old.len() - suffix {
        new.len() - (old.len() - idx)
    } else {
        prefix
    }
}
fn content_impl(
    ui: &mut egui::Ui,
    legacy_body: &mut String,
    doc: &mut Document,
    id: Id,
) -> egui::Response {
    if doc.tabs.is_empty() {
        doc.push_tab("본문".into());
    }
    doc.active = doc.active.min(doc.tabs.len() - 1);
    let id = doc.editor_id(id);
    if doc.first_tab_changed {
        *legacy_body = doc.tabs[0].body.clone();
        doc.first_tab_changed = false;
    }
    if doc.tabs[0].body != *legacy_body {
        let old_body = doc.tabs[0].body.clone();
        let tab = &mut doc.tabs[0];
        let plain = Format::default();
        transform_spans(&tab.body, legacy_body, &mut tab.spans, &plain, NOWHERE);
        tab.body = legacy_body.clone();
        // `legacy_body` was changed from outside this widget (e.g. the
        // #project-tag auto-conversion stripping its prefix from the note
        // body). The TextEdit for tab 0 may still have a cursor/IME state
        // persisted against the *old* text; left alone, the next keystroke
        // lands at a stale char index and corrupts composition (notably for
        // Hangul). Remap the persisted cursor onto the new text so typing
        // continues from the right place.
        if doc.active == 0 {
            let text_id = id.with(("text", 0usize));
            if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), text_id) {
                if let Some(range) = state.cursor.char_range() {
                    let new_primary = remap_cursor(&old_body, legacy_body, range.primary.index);
                    let new_secondary = remap_cursor(&old_body, legacy_body, range.secondary.index);
                    state.cursor.set_char_range(Some(CCursorRange {
                        primary: CCursor::new(new_primary),
                        secondary: CCursor::new(new_secondary),
                    }));
                    state.store(ui.ctx(), text_id);
                }
            }
        }
    }
    let now = ui.input(|i| i.time);
    take_held_keys(ui, id);
    let window = ui.ctx().viewport_id();
    let mut from_title = false;
    if let Some(way) = doc.from_title.take_if(|way| way.window == window) {
        let ago = ui.ctx().cumulative_pass_nr().saturating_sub(way.pass);
        from_title = ago == 0;
        if from_title {
            doc.from_title = Some(way);
        } else if ago <= 5 {
            ui.input_mut(|i| i.events.splice(..0, way.keys).for_each(drop));
            doc.requested_tab.get_or_insert(doc.active);
            doc.requested_selection.get_or_insert(0..0);
        }
    }
    let requested = doc.requested_selection.take();
    let requested_tab = doc.requested_tab.take();
    let requested_focus = requested.is_some();
    // Another window may show this memo as well. Only the one being used
    // says what is selected: the other one ended what was written in a cell,
    // and took the selected text from the tools.
    let used = requested_focus
        || ui.input(|i| {
            !i.raw.dropped_files.is_empty() || i.events.iter().any(crate::storage::may_change)
        });
    if doc.used_in != Some(window) && (used || doc.used_in.is_none()) {
        doc.leave_cells(now);
        doc.leave_picture();
        doc.used_in = Some(window);
        // The first key may be a shortcut: it is for what is selected here.
        let state = egui::TextEdit::load_state(ui.ctx(), id.with(("text", doc.active)));
        if let Some(r) = state.and_then(|s| s.cursor.char_range()) {
            let [a, b] = r.sorted();
            doc.selection = a.index..b.index;
        }
    }
    let here = doc.used_in == Some(window);
    if requested.is_some() || requested_tab.is_some() {
        doc.active = requested_tab.filter(|&i| i < doc.tabs.len()).unwrap_or(0);
    }
    let queued = ui.data_mut(|d| d.remove_temp::<Vec<egui::Event>>(id.with("edit_menu_events")));
    if let Some(events) = queued {
        ui.memory_mut(|m| m.request_focus(id.with(("text", doc.active))));
        ui.input_mut(|i| i.events.extend(events));
    }
    // Body text and tables share undo/redo history. Active cell text editors
    // handle their own typing history until the edit is committed.
    let probe = id.with(("text", doc.active));
    if ui.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Num0)) {
        doc.zoom = 1.;
    }
    let (larger, smaller) = ui.input_mut(|i| {
        let mut key = |k| i.consume_key(Modifiers::CTRL, k);
        (key(Key::Plus) | key(Key::Equals), key(Key::Minus))
    });
    if larger != smaller {
        let step = if larger { 0.1 } else { -0.1 };
        doc.zoom = (doc.zoom + step).clamp(0.3, 2.);
    }
    let cells = doc.tsel.as_ref().filter(|_| here);
    let cell_editing = cells.is_some_and(|s| s.editing);
    let table_focus =
        cells.is_some_and(|s| ui.memory(|m| m.has_focus(id.with(("table_grid", s.tab, s.bi)))));
    let writing = cells.filter(|s| s.editing).is_some_and(|s| {
        let field = id.with(("table_cell", s.tab, s.bi, s.head.0, s.head.1));
        ui.memory(|m| m.has_focus(field))
    });
    let selecting = table_focus && !cell_editing;
    // A click left a field in the middle of a syllable. It stays as it was
    // written there, but Windows goes on with it: until the input method is
    // off for a frame, and then it may hand the syllable over once more.
    let left_open = selecting && std::mem::take(&mut doc.ime);
    doc.ime_begun &= selecting;
    if selecting {
        let begun = &mut doc.ime_begun;
        ui.input_mut(|i| {
            i.events.retain(|e| match e {
                egui::Event::Ime(egui::ImeEvent::Enabled) => {
                    *begun = true;
                    true
                }
                egui::Event::Ime(egui::ImeEvent::Preedit(text)) => {
                    *begun |= !text.is_empty();
                    true
                }
                egui::Event::Ime(_) => *begun,
                _ => true,
            })
        });
    }
    let taker = if writing {
        Some(Taker::Field)
    } else if selecting {
        Some(Taker::Cells)
    } else {
        ui.memory(|m| m.has_focus(probe)).then_some(Taker::Text)
    };
    doc.ime_opens = taker.is_some_and(|to| keys_in_order(ui, id, to));
    if here {
        doc.keys_in_cells = cell_editing || table_focus;
    }
    if !cell_editing && (table_focus || ui.memory(|m| m.has_focus(probe))) {
        // True: forward again.
        let pressed = ui.input_mut(|i| {
            let redo = i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::Z)
                || i.consume_key(Modifiers::CTRL, Key::Y);
            (redo || i.consume_key(Modifiers::CTRL, Key::Z)).then_some(redo)
        });
        if let Some(redo) = pressed {
            doc.status = if redo {
                doc.redo()
                    .unwrap_or_else(|| "다시 실행할 내용이 없어요".into())
            } else {
                doc.undo().unwrap_or_else(|| "되돌릴 내용이 없어요".into())
            };
        }
    }
    let text_id = id.with(("text", doc.active));
    if here && std::mem::take(&mut doc.undo_focus) {
        ui.memory_mut(|m| m.request_focus(text_id));
    }
    if here && doc.selected_picture.is_some() {
        keep_picture(ui, doc, text_id);
    }
    let mut before = doc.tabs[doc.active].body.clone();
    let spans_before = doc.tabs[doc.active].spans.clone();
    let mut table_undo_done = false;
    let hover = ui.rect_contains_pointer(ui.available_rect_before_wrap());
    let zoom_delta = ui.input(|i| {
        if hover && i.modifiers.ctrl {
            i.raw_scroll_delta.y
        } else {
            0.
        }
    });
    if zoom_delta != 0. {
        doc.zoom = (doc.zoom + zoom_delta.signum() * 0.05).clamp(0.3, 2.);
        doc.zoom_until = ui.input(|i| i.time) + 0.9;
        ui.input_mut(|i| {
            i.raw_scroll_delta = Vec2::ZERO;
            i.smooth_scroll_delta = Vec2::ZERO;
        });
    }
    ui.input(|i| {
        for e in &i.events {
            if let egui::Event::Ime(ev) = e {
                match ev {
                    // An empty preedit (Backspace or Esc during composition)
                    // ends it as much as a commit does; the last event wins.
                    egui::ImeEvent::Preedit(s) => doc.ime = !s.is_empty(),
                    egui::ImeEvent::Commit(_) | egui::ImeEvent::Disabled => doc.ime = false,
                    _ => {}
                }
            }
        }
    });
    let focused = ui.memory(|m| m.has_focus(text_id));
    let had_preedit = ui.input(|i| {
        i.events
            .iter()
            .any(|e| matches!(e, egui::Event::Ime(egui::ImeEvent::Preedit(_))))
    });
    if focused && ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)))) {
        // A paste means no composition is open (the IME commits before
        // Ctrl+V), so a composing flag left by a lost commit ends here.
        // Left on, it kept every later paste in this memo from turning
        // a copied table into a table.
        doc.ime = false;
    }
    let editing = focused || hover;
    doc.editing = editing;
    if focused && !doc.ime && !had_preedit {
        use crate::keys::Action;
        for (action, kind) in [
            (Action::Bold, 0),
            (Action::Italic, 1),
            (Action::Underline, 2),
        ] {
            if ui.input_mut(|i| crate::keys::consume(i, action)) {
                doc.toggle_format(kind);
            }
        }
    }
    let mut pending_cursor = doc.undo_cursor.take();
    let mut pending_selection: Option<Range<usize>> = None;
    let menu_picture = ui.data_mut(|d| {
        let picture = d.get_temp::<Picture>(id.with("menu_picture"));
        d.remove::<Picture>(id.with("menu_picture"));
        picture
    });
    if let Some(picture) = menu_picture {
        pending_cursor = Some(doc.tabs[doc.active].insert_picture(doc.selection.clone(), picture));
        ui.memory_mut(|m| m.request_focus(text_id));
    }
    if let Some(r) = requested {
        let len = doc.tabs[doc.active].body.chars().count();
        let r = r.start.min(len)..r.end.min(len);
        let mut state = egui::TextEdit::load_state(ui.ctx(), text_id).unwrap_or_default();
        state.cursor.set_char_range(Some(CCursorRange::two(
            CCursor::new(r.start),
            CCursor::new(r.end),
        )));
        state.store(ui.ctx(), text_id);
        ui.memory_mut(|m| m.request_focus(text_id));
    }
    if focused && !doc.ime && !had_preedit {
        let old_range = egui::TextEdit::load_state(ui.ctx(), text_id)
            .and_then(|s| s.cursor.char_range())
            .map(|r| {
                let [a, b] = r.sorted();
                a.index..b.index
            })
            .unwrap_or_else(|| doc.selection.clone());
        if old_range.is_empty() && ui.input(|i| i.key_pressed(Key::Backspace)) {
            let strike = doc.tabs[doc.active]
                .spans
                .iter_mut()
                .rev()
                .find(|s| s.range.contains(&old_range.start.saturating_sub(1)));
            if let Some(s) = strike.filter(|s| s.format.strike) {
                s.format.strike = false;
                ui.input_mut(|i| {
                    i.consume_key(Modifiers::NONE, Key::Backspace);
                });
            }
        }
        let outdent = ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::Tab));
        let indent = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab));
        let stamp = ui.input_mut(|i| crate::keys::consume(i, crate::keys::Action::DateTime));
        let date = !stamp && ui.input_mut(|i| crate::keys::consume(i, crate::keys::Action::Date));
        let lines = (doc.tabs[doc.active].body.chars())
            .skip(old_range.start)
            .take(old_range.len())
            .any(|c| c == '\n');
        if (outdent || indent) && lines {
            // Several lines: all of them move, none is replaced.
            let tab = &mut doc.tabs[doc.active];
            pending_selection = Some(shift_lines(tab, &old_range, outdent));
            if tab.body != before {
                // Their formats went along already.
                let was = std::mem::replace(&mut before, tab.body.clone());
                doc.undo
                    .push_body(doc.active, was, spans_before.clone(), now);
            }
        } else if outdent || indent || date || stamp {
            let text = &mut doc.tabs[doc.active].body;
            let insert = if indent {
                "  ".into()
            } else if stamp {
                chrono::Local::now().format("%y-%m-%d %H:%M:%S").to_string()
            } else if date {
                chrono::Local::now().format("%y-%m-%d").to_string()
            } else {
                String::new()
            };
            if outdent {
                pending_cursor = Some(outdent_line(text, old_range.start));
            } else {
                replace_chars(text, old_range.clone(), &insert);
                pending_cursor = Some(old_range.start + insert.chars().count());
            }
        }
        let paste = ui.input(|i| {
            i.events.iter().find_map(|e| {
                if let egui::Event::Paste(t) = e {
                    Some(t.clone())
                } else {
                    None
                }
            })
        });
        // Placeholders only come from real images; never accept stray ones.
        ui.input_mut(|i| {
            for e in &mut i.events {
                if let egui::Event::Paste(t) | egui::Event::Text(t) = e {
                    if t.chars().any(|c| picture_id(c).is_some()) {
                        *t = strip_pictures(t);
                    }
                    if t.contains(OTHER_BREAKS) {
                        *t = own_breaks(t);
                    }
                }
            }
        });
        let mut table_pasted = false;
        let text_pasted = paste.is_some();
        // '표 붙여넣기: 텍스트' (설정 › 일반) leaves a copied table as tab
        // separated text, the way the TextEdit pastes it.
        let paste = paste
            .filter(|t| t.len() < 1024 * 1024)
            .filter(|_| !paste_tables_as_text());
        // A sheet larger than a memo's table is pasted as its text, whole.
        // Its markup is not even asked for: Excel makes that only then, and
        // for thousands of rows it takes seconds.
        let sheet = paste.clone().unwrap_or_default();
        let part = |t: &Table| crate::table_edit::cut_off(t, &sheet);
        let html = (paste.as_ref())
            .filter(|text| !crate::table_edit::large_sheet(text))
            .and_then(|_| clipboard_html_source());
        // Text around a table (a web page, a document) keeps its order:
        // text, then the table, then text.
        let pieces = html
            .as_deref()
            .and_then(crate::table_edit::pieces_from_html);
        let whole = !pieces
            .iter()
            .flatten()
            .any(|p| matches!(p, crate::table_edit::Piece::Table(t) if part(t)));
        if let Some(pieces) = pieces.filter(|_| whole) {
            pending_cursor = Some(insert_pieces(
                doc,
                old_range.clone(),
                pieces,
                &before,
                &spans_before,
                now,
            ));
            table_undo_done = true;
            ui.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Paste(_))));
            table_pasted = true;
        } else if let Some(paste) = paste {
            // The clipboard's real `<table>` markup is read first: its rows,
            // columns and merged cells are exact. One cell is just text.
            // Without markup, tab separated text is split with Excel's
            // quoting (a quoted cell may hold tabs and line breaks).
            let html_table = html
                .as_deref()
                .and_then(Table::from_html)
                .filter(|t| t.cells.len() > 1 || t.cells[0].len() > 1);
            let table =
                html_table.or_else(|| paste.contains('\t').then(|| Table::from_tsv(&paste)));
            let large = !whole || table.as_ref().is_some_and(part);
            if large {
                doc.status = "표가 커서 글로 붙였어요".into();
            }
            if let Some(table) = table.filter(|_| !large) {
                // Lands right where the pasted text itself would have, not
                // appended after everything else, and moves/deletes with the
                // surrounding text from then on, the same as a pasted image.
                pending_cursor = Some(doc.tabs[doc.active].insert_table(old_range.clone(), table));
                if let Some(Block::Table(t)) = doc.tabs[doc.active].blocks.last() {
                    let entry = UndoKind::TableInserted {
                        tab: doc.active,
                        id: t.id,
                        text: before.clone(),
                        spans: spans_before.clone(),
                    };
                    doc.undo.push("표 붙여넣기", entry, now);
                    table_undo_done = true;
                }
                ui.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Paste(_))));
                table_pasted = true;
            }
        }
        if !table_pasted {
            let picture = if text_pasted {
                // A single embedded GIF may also supply its alt text.
                html.as_deref()
                    .and_then(|s| gif::embedded(s, &sheet))
                    .and_then(|b| gif::picture(b, doc.image_scale, doc.image_fit))
            } else if pasted_without_text(ui) {
                clipboard_picture_for_paste(doc.image_scale, doc.image_fit)
            } else {
                None
            };
            if let Some(picture) = picture {
                pending_cursor =
                    Some(doc.tabs[doc.active].insert_picture(old_range.clone(), picture));
                ui.input_mut(|i| {
                    i.consume_key(i.modifiers, Key::Paste);
                    i.events.retain(|e| !matches!(e, egui::Event::Paste(_)));
                });
            }
        }
        if let Some(id) = doc.picture_shown().filter(|_| here) {
            let copy = |e: &egui::Event| matches!(e, egui::Event::Copy | egui::Event::Cut);
            let (copied, cut) = ui.input_mut(|i| {
                let copied = i.events.iter().any(copy);
                let cut = i.events.contains(&egui::Event::Cut);
                i.events.retain(|e| !copy(e));
                (copied, cut)
            });
            let on_clipboard = !copied || doc.copy_picture(id);
            if cut && on_clipboard
                || ui.input_mut(|i| {
                    i.consume_key(Modifiers::NONE, Key::Delete)
                        || i.consume_key(Modifiers::NONE, Key::Backspace)
                })
            {
                let c = placeholder(id);
                let tab = &mut doc.tabs[doc.active];
                if let Some(at) = tab.body.chars().position(|x| x == c) {
                    replace_chars(&mut tab.body, at..at + 1, "");
                    pending_cursor = Some(at);
                }
                doc.leave_picture();
                doc.status = PICTURE_DELETED.into();
            }
        }
    }
    let enter_event = ui.input(|i| {
        i.events.iter().any(|e| {
            matches!(e, egui::Event::Key { key: Key::Enter, pressed: true, modifiers, .. }
                if !(modifiers.shift || modifiers.ctrl || modifiers.alt || modifiers.command))
        })
    });
    let font = font_id(ui, doc.font_size * doc.zoom, &doc.font_name, false);
    let bold_font = font_id(ui, doc.font_size * doc.zoom, &doc.font_name, true);
    let pictures = picture_sizes(&doc.tabs[doc.active], doc.zoom);
    let tables = {
        let (tab_i, key_id) = (doc.active, id);
        table_sizes_with(&doc.tabs[doc.active], doc.zoom, &|tid| {
            ui.data(|d| d.get_temp::<f32>(key_id.with(("table_h", tab_i, tid))))
        })
    };
    // The invisible space that reserves a picture's or a table's place is
    // set in the glyph-less spacer font when the app registered it (see
    // `spacer_font`); its width is then the font size itself.
    let spacer = spacer_family(ui);
    let space_ratio = ui
        .fonts(|f| {
            let family = spacer.clone().unwrap_or_else(|| font.family.clone());
            f.glyph_width(&FontId::new(100., family), '\u{3000}')
        })
        .max(1.)
        / 100.;
    let mut look = flow::Look {
        zoom: doc.zoom,
        spans: doc.tabs[doc.active].spans.clone(),
        font: font.clone(),
        bold_font: bold_font.clone(),
        color: ui.visuals().text_color(),
        pictures: pictures.clone(),
        tables: tables.clone(),
        spacer,
        space_ratio,
    };
    let flow = flow::of(ui.ctx(), id.with(("body_flow", doc.active)));
    let (spans, typing) = (look.spans.clone(), doc.format.clone());
    // What is written goes in the place of what is selected.
    let mut place = egui::TextEdit::load_state(ui.ctx(), text_id)
        .and_then(|s| s.cursor.char_range())
        .map_or(NOWHERE, |r| {
            let [a, b] = r.sorted();
            a.index..b.index
        });
    let selected = place.clone();
    let mut layouter = |ui: &egui::Ui, text: &str, width: f32| {
        // The formats go along with the text already in the frame in which
        // something is typed, as they do below for the frames after it.
        look.spans.clone_from(&spans);
        if text != before {
            transform_spans(&before, text, &mut look.spans, &typing, selected.clone());
        }
        ui.fonts(|f| flow.lock().galley(f, text, &look, width))
    };
    let mut painted = |y| flow.lock().painted(y);
    let bottom = ui.ctx().screen_rect().bottom().min(ui.clip_rect().bottom());
    let body_height = ui
        .available_height()
        .min((bottom - ui.cursor().top()).max(1.))
        .max(1.);
    let rows = (body_height / (doc.font_size * doc.zoom * 1.4)).clamp(1., 18.) as usize;
    let previous_selection = doc.selection.clone();
    let selection_popup = ui.data(|d| d.get_temp::<bool>(Id::new(HOST_MENU))) == Some(true);
    let body_width = ui.available_width().max(32.);
    let oversized_picture = pictures.iter().any(|p| !p.fit && p.width > body_width);
    let mut table_gone = false;
    let mut output = egui::ScrollArea::new([oversized_picture, true])
        .id_salt(id.with(("text_scroll", doc.active)))
        .max_height(body_height)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Filled in once the text is laid out; it lies below the text.
            let marks = ui.painter().add(egui::Shape::Noop);
            // Selected text shows on a sticker of any color.
            let soft = ui.visuals().selection.bg_fill;
            let accent = ui.visuals().selection.stroke.color;
            ui.visuals_mut().selection.bg_fill = accent.gamma_multiply(0.32);
            let text = &mut doc.tabs[doc.active].body;
            let output = egui::TextEdit::multiline(text)
                .id(text_id)
                .font(font.clone())
                .frame(false)
                .desired_width(body_width)
                .desired_rows(rows)
                .lock_focus(true)
                .hint_text("여기에 메모하세요…")
                .layouter(&mut layouter)
                .painted_rows(&mut painted)
                // `Document::undo` is the history of the text.
                .own_undo(false)
                .show(ui);
            ui.visuals_mut().selection.bg_fill = soft;
            if requested_focus {
                if let Some(range) = output.cursor_range {
                    ui.scroll_to_rect(
                        output
                            .galley
                            .pos_from_cursor(&range.primary)
                            .translate(output.galley_pos.to_vec2()),
                        Some(egui::Align::Center),
                    );
                }
            }
            if output.response.has_focus() {
                if let Some(range) = output.cursor_range {
                    #[cfg(test)]
                    LAST_CARET.with(|c| {
                        let r = output
                            .galley
                            .pos_from_cursor(&range.primary)
                            .translate(output.galley_pos.to_vec2());
                        c.set(Some((ui.clip_rect(), r)))
                    });
                    let caret = range.primary.ccursor.index;
                    if here && caret != doc.last_caret {
                        doc.last_caret = caret;
                        let r = output
                            .galley
                            .pos_from_cursor(&range.primary)
                            .translate(output.galley_pos.to_vec2());
                        // out of the visible body: bring it in
                        if !ui.clip_rect().contains_rect(r) {
                            ui.scroll_to_rect(r.expand2(Vec2::new(0., 8.)), None);
                        }
                    }
                }
            }
            paint_found(ui, doc, &output, marks);
            paint_pictures(ui, doc, id, &output, &pictures);
            table_gone = paint_tables(ui, doc, id, &output, &tables, &font, &bold_font);
            show_blocks(ui, doc, id);
            // Asked for at last: the next scroll area to end takes what is
            // asked for, and every table has one of its own.
            if let Some(cell) = doc.cell_to_show.take() {
                ui.scroll_to_rect(cell.expand(4.), None);
            }
            if let Some(s) = &doc.tsel {
                table_bar::pass_wheel(ui, id.with(("table_grid", s.tab, s.bi)));
            }
            output
        })
        .inner;
    if table_gone {
        // The text and its formats went along already.
        before.clone_from(&doc.tabs[doc.active].body);
    }
    if left_open {
        ui.output_mut(|o| o.ime = None);
        ui.ctx().request_repaint();
    }
    if from_title {
        // The title was drawn before: what comes next is for the text.
        ui.memory_mut(|m| m.request_focus(text_id));
    }
    // The letters that keep the places of pictures and tables are something
    // else in other programs.
    ui.output_mut(|o| {
        o.commands.retain_mut(|command| match command {
            egui::OutputCommand::CopyText(text) => match text_to_copy(text) {
                Some(own) => {
                    *text = own;
                    true
                }
                None => false,
            },
            _ => true,
        });
    });
    // TextEdit moves its caret on a secondary press. Keep the selected text
    // available to the context menu's Cut and Copy commands.
    if !previous_selection.is_empty()
        && ui.input(|i| {
            i.pointer.secondary_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| output.response.rect.contains(p))
        })
    {
        output.state.cursor.set_char_range(Some(CCursorRange::two(
            CCursor::new(previous_selection.start),
            CCursor::new(previous_selection.end),
        )));
    }
    if let Some(cursor) = pending_cursor {
        output
            .state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(cursor))));
    }
    if let Some(r) = pending_selection {
        output.state.cursor.set_char_range(Some(CCursorRange::two(
            CCursor::new(r.start),
            CCursor::new(r.end),
        )));
    }
    if here {
        doc.selection = output
            .state
            .cursor
            .char_range()
            .map(|r| {
                let [a, b] = r.sorted();
                a.index..b.index
            })
            .unwrap_or(0..0);
        if output.response.has_focus() {
            // Moving the caret picks up the surrounding size. Typing and
            // IME composition must keep the explicit size for new text.
            if doc.selection.is_empty()
                && doc.selection != previous_selection
                && !doc.ime
                && !output.response.changed()
                && before == doc.tabs[doc.active].body
            {
                doc.format.size_pt = doc.point_size_at(doc.selection.start.saturating_sub(1));
            }
            doc.leave_cells(now);
        }
    }
    let mut new_strike = None;
    // What was typed is read from the text itself (one new character right
    // before the caret), not from event names: a Hangul syllable that is
    // committed in the same frame as Enter or a space, or an IME that sends
    // empty preedits, must not make the list helpers skip their turn.
    if output.response.has_focus() && !doc.ime {
        let cursor = doc.selection.end;
        let text = &mut doc.tabs[doc.active].body;
        let grown = text.chars().count() as isize - before.chars().count() as isize;
        let prev = cursor.checked_sub(1).and_then(|i| text.chars().nth(i));
        if output.response.changed() && doc.selection.is_empty() && grown > 0 {
            let mut caret = None;
            if enter_event && prev == Some('\n') {
                if let Some((range, with, at)) = enter_edit(text, cursor - 1) {
                    replace_chars(text, range, &with);
                    caret = Some(at);
                }
                doc.format.strike = false;
            } else if grown == 1 && prev == Some(' ') {
                if let Some((range, replace, style_range)) = shortcut_substitution(text, cursor) {
                    replace_chars(text, range.clone(), &replace);
                    caret = Some(range.start + replace.chars().count());
                    new_strike = style_range;
                    doc.format.strike = false;
                } else {
                    caret = normalize_outline_line(text, cursor);
                }
            }
            if let Some(at) = caret {
                output
                    .state
                    .cursor
                    .set_char_range(Some(CCursorRange::one(CCursor::new(at))));
            }
        }
    }
    if before != doc.tabs[doc.active].body {
        if !table_undo_done {
            doc.undo
                .push_body(doc.active, before.clone(), spans_before, now);
        }
        let tab = &mut doc.tabs[doc.active];
        // Backspace takes out what is before the caret, back to where it is
        // now. Not further than there are letters less: the caret may have
        // moved on in the same frame.
        let gone = before.chars().count();
        let gone = gone.saturating_sub(tab.body.chars().count());
        let back = place.start.saturating_sub(gone);
        place.start = place.start.min(doc.selection.start.max(back));
        transform_spans(&before, &tab.body, &mut tab.spans, &doc.format, place);
    }
    if let Some(range) = new_strike {
        let mut format = doc.format.clone();
        format.strike = true;
        doc.tabs[doc.active].spans.push(Span { range, format });
    }
    if selection_popup {
        sticker_selection_popup(ui, doc, id, &mut output, &previous_selection);
    }
    output.state.store(ui.ctx(), text_id);
    let shown = output.text_clip_rect.intersect(ui.clip_rect());
    let shown = shown.translate(-output.galley_pos.to_vec2()).y_range();
    let line = ui.fonts(|f| f.row_height(&font));
    for (idx, ch) in flow::checks(&output.galley, shown) {
        let caret = output
            .galley
            .pos_from_ccursor(CCursor {
                index: idx,
                // At its row's start it is not at the end of the one above.
                prefer_next_row: true,
            })
            .translate(output.galley_pos.to_vec2());
        // It stands on the bottom of its row, which a picture can make high.
        let at = egui::pos2(caret.min.x, caret.max.y - line.min(caret.height()));
        let rect = egui::Rect::from_min_size(at, Vec2::splat((font.size * 1.1).max(13.)));
        if output.text_clip_rect.contains_rect(rect)
            && ui
                .interact(
                    rect,
                    id.with(("check", doc.active, idx)),
                    egui::Sense::click(),
                )
                .on_hover_text("체크 상태 바꾸기")
                .clicked()
        {
            doc.undo.push("체크", doc.body_now(), f64::NEG_INFINITY);
            replace_chars(
                &mut doc.tabs[doc.active].body,
                idx..idx + 1,
                if ch == '☐' { "☑" } else { "☐" },
            );
        }
    }
    links::open_under_mouse(
        ui,
        &output.response,
        &output.galley,
        output.galley_pos,
        true,
    );
    // A right click on a web address in the text: the menu offers the link.
    if output.response.secondary_clicked() {
        let link = output.response.interact_pointer_pos().and_then(|p| {
            let at = output
                .galley
                .cursor_from_pos(p - output.galley_pos)
                .ccursor
                .index;
            url_at(&doc.tabs[doc.active].body, at)
        });
        links::offer(ui, output.response.id, link);
    }
    let response = output.response;
    crate::float::context_menu(&response, 220., |ui| {
        if links::menu(ui, response.id) {
            doc.status = "링크 주소를 복사했어요".into();
        }
        for (label, keys, event) in [
            ("잘라내기", "Ctrl+X", egui::Event::Cut),
            ("복사", "Ctrl+C", egui::Event::Copy),
        ] {
            if ui
                .add_enabled(
                    !doc.selection.is_empty(),
                    egui::Button::new(label).shortcut_text(keys),
                )
                .clicked()
            {
                ui.data_mut(|d| d.insert_temp(id.with("edit_menu_events"), vec![event]));
                ui.ctx().request_repaint();
                ui.close_menu();
            }
        }
        if ui
            .add(egui::Button::new("붙여넣기").shortcut_text("Ctrl+V"))
            .clicked()
        {
            match crate::clipboard_copy::Clipboard::new().and_then(|mut c| c.get_text()) {
                Ok(text) => ui.data_mut(|d| {
                    d.insert_temp(id.with("edit_menu_events"), vec![egui::Event::Paste(text)])
                }),
                Err(_) => match picture_from_clipboard(doc.image_scale, doc.image_fit) {
                    Ok(picture) => ui.data_mut(|d| d.insert_temp(id.with("menu_picture"), picture)),
                    Err(e) => doc.status = format!("클립보드 읽기 실패: {e}"),
                },
            }
            ui.ctx().request_repaint();
            ui.close_menu();
        }
        if ui
            .add(egui::Button::new("모두 선택").shortcut_text("Ctrl+A"))
            .clicked()
        {
            doc.select_all();
            ui.ctx().request_repaint();
            ui.close_menu();
        }
        ui.separator();
        let notebook = ui.data(|d| d.get_temp::<bool>(egui::Id::new(HOST_NOTEBOOK)));
        let notebook = notebook == Some(true);
        let embedded = ui
            .data(|d| d.get_temp::<bool>(Id::new(HOST_MENU).with("embedded")))
            .unwrap_or(false);
        // In a memo window: the font dialog and the window's opacity.
        if ui
            .data(|d| d.get_temp::<bool>(egui::Id::new(HOST_STYLE)))
            .unwrap_or(false)
        {
            if ui.button("글꼴…").clicked() {
                ui.data_mut(|d| d.insert_temp(egui::Id::new(HOST_ACTION), HostAction::Font));
                ui.close_menu();
            }
            if ui
                .data(|d| d.get_temp::<bool>(Id::new(HOST_MENU).with("window")))
                .unwrap_or(false)
                && opacity_row(ui, &mut doc.opacity)
            {
                crate::float::keep_open(ui);
            }
            ui.separator();
        }
        if ui
            .add_enabled(doc.zoom != 1., egui::Button::new("원본 배율 100%"))
            .clicked()
        {
            doc.zoom = 1.;
            ui.close_menu();
        }
        if ui.button("체크박스 삽입").clicked() {
            doc.write_next(ui.ctx(), id, "☐ ");
            ui.close_menu();
        }
        // In a sticker, the memo's own actions too (the host acts on them).
        if ui
            .data(|d| d.get_temp::<bool>(egui::Id::new(HOST_MENU)))
            .unwrap_or(false)
        {
            ui.separator();
            if let Some(starred) =
                ui.data(|d| d.get_temp::<bool>(Id::new(HOST_MENU).with("starred")))
            {
                let label = if starred {
                    "중요 메모 해제"
                } else {
                    "중요 메모 등록"
                };
                if crate::icons::menu_item(ui, crate::icons::Icon::Star, label, Some(starred))
                    .clicked()
                {
                    ui.data_mut(|d| d.insert_temp(Id::new(HOST_ACTION), HostAction::Star));
                    ui.close_menu();
                }
            }
            for (label, action) in [
                ("일정 설정…", HostAction::Schedule),
                ("알람 설정…", HostAction::Alarm),
                if notebook {
                    ("스티커로 꺼내기", HostAction::TakeOut)
                } else if embedded {
                    ("스티커로 열기", HostAction::OpenSticker)
                } else {
                    ("스티커 정렬 · 메뉴…", HostAction::StickerMenu)
                },
            ] {
                if ui.button(label).clicked() {
                    ui.data_mut(|d| d.insert_temp(egui::Id::new(HOST_ACTION), action));
                    ui.close_menu();
                }
            }
            ui.separator();
            for (label, action) in [
                (
                    RichText::new(if embedded {
                        "메모 휴지통으로"
                    } else {
                        "스티커 휴지통으로"
                    }),
                    HostAction::Trash,
                ),
                (
                    RichText::new(if embedded {
                        "메모 영구삭제…"
                    } else {
                        "스티커 영구삭제…"
                    })
                    .color(crate::ui::accent(ui)),
                    HostAction::Purge,
                ),
            ] {
                if ui.button(label).clicked() {
                    ui.data_mut(|d| d.insert_temp(egui::Id::new(HOST_ACTION), action));
                    ui.close_menu();
                }
            }
        }
    });
    if hover {
        let paths = ui.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect::<Vec<_>>()
        });
        for path in paths {
            match picture_from_file(&path, doc.image_scale, doc.image_fit) {
                Ok(p) => doc.drop_picture(p),
                Err(e) => doc.status = e,
            }
        }
    }
    if ui.input(|i| i.time) < doc.zoom_until {
        let rect = response.rect;
        let text = format!("{}%", (doc.zoom * 100.).round() as i32);
        let p = rect.center();
        ui.painter().rect_filled(
            egui::Rect::from_center_size(p, Vec2::new(76., 38.)),
            8.,
            Color32::from_black_alpha(155),
        );
        ui.painter().text(
            p,
            egui::Align2::CENTER_CENTER,
            text,
            FontId::proportional(20.),
            Color32::WHITE,
        );
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
    }
    // Every frame for every open memo: copy only when it differs.
    if *legacy_body != doc.tabs[0].body {
        legacy_body.clone_from(&doc.tabs[0].body);
    }
    response
}

#[derive(Clone)]
struct SelectionPopup {
    // Do not walk long selections again on every hover frame.
    flags: Option<[bool; 4]>,
    text_id: Id,
    range: CCursorRange,
    rect: Option<egui::Rect>,
    lost_focus_at: Option<f64>,
}

fn sticker_selection_popup(
    ui: &egui::Ui,
    doc: &mut Document,
    id: Id,
    output: &mut egui::text_edit::TextEditOutput,
    previous_selection: &Range<usize>,
) {
    let ctx = ui.ctx();
    let key = id.with("selection_popup");
    let text_id = output.response.id;
    let popup_id = egui::ViewportId(key);
    let old = ui.data_mut(|d| d.remove_temp::<Option<SelectionPopup>>(key).flatten());
    let old_native = old
        .as_ref()
        .filter(|p| p.text_id == text_id && p.rect.is_none());
    let (focused, escaped, pressed, clicking, pointer, extend) = ui.input(|i| {
        (
            i.focused,
            i.key_pressed(Key::Escape),
            i.pointer.any_pressed(),
            i.pointer.any_down() || i.pointer.any_released(),
            i.pointer.interact_pos(),
            i.events.iter().any(|e| {
                matches!(e, egui::Event::Key {
                key: Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown,
                pressed: true,
                modifiers,
                ..
            } if modifiers.shift)
            }),
        )
    });
    if (!focused && old_native.is_none())
        || escaped
        || output.response.changed()
        || doc.ime
        || doc.selected_cell.is_some()
    {
        return;
    }
    let using_popup = old.as_ref().is_some_and(|p| {
        clicking
            && p.text_id == text_id
            && p.rect
                .zip(pointer)
                .is_some_and(|(r, point)| r.contains(point))
    });
    if pressed && !using_popup {
        return;
    }
    let selected = output
        .state
        .cursor
        .char_range()
        .filter(|r| r.primary.index != r.secondary.index);
    let opened = output
        .response
        .drag_stopped_by(egui::PointerButton::Primary)
        || (extend && doc.selection != *previous_selection);
    let range = if (using_popup
        || old_native.is_some() && (!focused || !output.response.has_focus()))
        && !opened
    {
        old.as_ref().map(|p| p.range)
    } else if output.response.has_focus()
        && (opened || old.as_ref().is_some_and(|p| p.text_id == text_id))
    {
        selected
    } else {
        None
    };
    let Some(range) = range else { return };

    let [start, end] = range.sorted();
    let caret_rect = |cursor| {
        output
            .galley
            .pos_from_ccursor(cursor)
            .translate(output.galley_pos.to_vec2())
    };
    let caret = caret_rect(range.primary);
    let clip = output.text_clip_rect;
    let (first, last) = (caret_rect(start), caret_rect(end));
    let selected = if first.top() == last.top() {
        first.union(last)
    } else {
        egui::Rect::from_min_max(
            egui::pos2(clip.left(), first.top()),
            egui::pos2(clip.right(), last.bottom()),
        )
    }
    .intersect(clip);
    if selected.height() <= 0. {
        return;
    }
    // In a window of its own, places are pixels of the whole desktop.
    let native_sticker = crate::win_style::window_rect(ctx).filter(|_| !ctx.embed_viewports());
    let embedded = native_sticker.is_none();
    let sticker = native_sticker.unwrap_or_else(|| ctx.screen_rect());
    let (origin, scale) = native_sticker.map_or((Vec2::ZERO, 1.), |r| {
        (r.min.to_vec2(), ctx.pixels_per_point())
    });
    let work = if embedded {
        sticker
    } else {
        crate::native_window::work_screen(ctx).map_or(sticker, |s| s.work)
    };
    let place = |r: egui::Rect| (r * scale).translate(origin);
    let size = Vec2::new(236., 106.);
    let Some(at) = selection_popup_position(
        sticker,
        place(clip),
        place(selected),
        (caret.center().to_vec2() * scale + origin).to_pos2(),
        work.shrink(4. * scale),
        size * scale,
    ) else {
        return;
    };
    let mut controls = Vec::with_capacity(21);
    let mut clipboard = None;
    let mut color = None;
    let mut toggle = None;
    let mut resize = None;
    let pt = (doc.current_size() * 0.75).round() as u8;
    let shown = old
        .as_ref()
        .filter(|p| p.text_id == text_id && p.range == range)
        .and_then(|p| p.flags)
        .unwrap_or_else(|| {
            let f = doc.font_choice().format;
            [f.bold, f.italic, f.underline, f.strike]
        });
    let draw = |ui: &mut egui::Ui| {
        use crate::icons::{self, Icon};
        let tone = crate::ui::t(ui);
        egui::Frame::NONE
            .fill(tone.bg)
            .stroke(Stroke::new(1.0_f32, tone.line))
            .inner_margin(egui::Margin::same(6))
            .corner_radius(8.)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(2.);
                ui.horizontal(|ui| {
                    for (icon, label, event) in [
                        (Icon::Cut, "잘라내기", egui::Event::Cut),
                        (Icon::Copy, "복사", egui::Event::Copy),
                    ] {
                        let button = icons::icon_button_sized(ui, icon, label, 23.);
                        controls.push(button.rect);
                        if button.clicked() {
                            clipboard = Some(event);
                        }
                    }
                    for (label, tip, delta) in [("−", "글자 작게", -1), ("+", "글자 크게", 1)]
                    {
                        if delta > 0 {
                            ui.add_sized(
                                [21., 23.],
                                egui::Label::new(RichText::new(pt.to_string()).size(12.)).extend(),
                            )
                            .on_hover_text("글자 크기 (pt)");
                        }
                        let value = (i16::from(pt) + delta).clamp(6, 48) as u8;
                        let b = ui
                            .add_enabled_ui(value != pt, |ui| {
                                ui.add_sized([21., 23.], egui::Button::new(label))
                            })
                            .inner
                            .on_hover_text(tip);
                        controls.push(b.rect);
                        if b.clicked() {
                            resize = Some(value);
                        }
                    }
                    for (k, (icon, label, on)) in [
                        (Icon::Bold, "굵게", shown[0]),
                        (Icon::Italic, "기울임", shown[1]),
                        (Icon::Underline, "밑줄", shown[2]),
                        (Icon::Strike, "취소선", shown[3]),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let b = icons::toggle_icon_sized(ui, icon, label, on, 23.);
                        controls.push(b.rect);
                        if b.clicked() {
                            toggle = Some(k);
                        }
                    }
                });
                for (highlight, label, colors) in [
                    (false, "글자색", &TEXT_COLORS[..]),
                    (true, "형광펜", &HIGHLIGHTS[..]),
                ] {
                    ui.horizontal(|ui| {
                        ui.add_sized([48., 22.], egui::Label::new(label).extend());
                        for (index, &(_, swatch)) in colors.iter().enumerate() {
                            let button = paint_color_chip(ui, swatch, highlight);
                            controls.push(button.rect);
                            if button.clicked() {
                                color = Some((highlight, index as u8));
                            }
                        }
                    });
                }
            });
    };
    let mut popup_escape = false;
    let mut popup_focused = false;
    let popup_rect = if embedded {
        Some(
            egui::Area::new(key)
                .order(egui::Order::Foreground)
                .fixed_pos(at)
                .default_size(size)
                .fade_in(false)
                .show(ctx, draw)
                .response
                .rect,
        )
    } else {
        let builder = egui::ViewportBuilder::default()
            .with_title("선택한 글 서식")
            .with_active(false)
            .with_decorations(false)
            .with_resizable(false)
            .with_taskbar(false)
            .with_window_level(egui::WindowLevel::AlwaysOnTop);
        crate::native_window::keep_at(ctx, popup_id, at, size);
        let mut draw = Some(draw);
        ctx.show_viewport_immediate(popup_id, builder, |popup_ctx, _| {
            crate::win_style::shape(popup_ctx, 1.);
            popup_escape = popup_ctx.input(|i| i.key_pressed(Key::Escape));
            popup_focused = crate::win_style::is_foreground(popup_ctx)
                .unwrap_or_else(|| popup_ctx.input(|i| i.focused));
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(popup_ctx.style().visuals.panel_fill))
                .show(popup_ctx, |ui| match draw.take() {
                    Some(mut draw) => draw(ui),
                    None => crate::ui::second_layout(ui.ctx()),
                });
        });
        None
    };
    let styling = resize.is_some() || toggle.is_some() || color.is_some();
    if !embedded && (popup_escape || clipboard.is_some() || styling) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        ctx.memory_mut(|m| m.request_focus(text_id));
    }
    if popup_escape {
        return;
    }
    if let Some(event) = clipboard {
        output.state.cursor.set_char_range(Some(range));
        ui.data_mut(|d| d.insert_temp(id.with("edit_menu_events"), vec![event]));
        ctx.request_repaint();
        return;
    }
    if styling {
        let [a, b] = range.sorted();
        doc.selection = a.index..b.index;
        output.state.cursor.set_char_range(Some(range));
        ctx.memory_mut(|m| m.request_focus(text_id));
        if let Some((highlight, index)) = color {
            doc.paint_selection(highlight, index);
        } else if let Some(kind) = toggle {
            doc.toggle_format(kind);
        } else if let Some(size) = resize {
            doc.apply_size(size, false);
        }
        ctx.request_repaint();
    }
    {
        let viewport = if embedded {
            ctx.viewport_id()
        } else {
            egui::ViewportId(key)
        };
        let owner_focused = crate::win_style::is_foreground(ctx).unwrap_or(focused);
        let lost_focus_at = if !embedded && !owner_focused && !popup_focused {
            let now = ui.input(|i| i.time);
            let since = old_native.and_then(|p| p.lost_focus_at).unwrap_or(now);
            if now - since >= 0.05 {
                return;
            }
            // The two native focus notifications can land on different passes.
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(0.05 - (now - since)));
            Some(since)
        } else {
            None
        };
        ui.data_mut(|d| {
            d.insert_temp(
                key,
                Some(SelectionPopup {
                    flags: (!styling).then_some(shown),
                    text_id,
                    range,
                    rect: popup_rect,
                    lost_focus_at,
                }),
            );
            d.insert_temp(
                Id::new("eframe_stable_hover_rects").with(viewport),
                std::sync::Arc::new(controls),
            );
        });
    }
}

fn selection_popup_position(
    sticker: egui::Rect,
    body: egui::Rect,
    selection: egui::Rect,
    caret: egui::Pos2,
    work: egui::Rect,
    size: Vec2,
) -> Option<egui::Pos2> {
    let gap = 5.;
    let x = (caret.x - size.x * 0.5).clamp(work.left(), (work.right() - size.x).max(work.left()));
    let y = (caret.y - size.y * 0.5).clamp(work.top(), (work.bottom() - size.y).max(work.top()));
    let body_work = body.intersect(work);
    let body_x = x.clamp(
        body_work.left(),
        (body_work.right() - size.x).max(body_work.left()),
    );
    [
        egui::pos2(sticker.right() + gap, y),
        egui::pos2(sticker.left() - gap - size.x, y),
        egui::pos2(x, sticker.bottom() + gap),
        egui::pos2(x, sticker.top() - gap - size.y),
        egui::pos2(body_x, selection.bottom() + gap),
        egui::pos2(body_x, selection.top() - gap - size.y),
    ]
    .into_iter()
    .filter(|&pos| {
        let rect = egui::Rect::from_min_size(pos, size);
        work.contains_rect(rect)
            && (!rect.intersects(sticker) || body.contains_rect(rect))
            && !rect.intersects(selection)
    })
    .min_by(|&a, &b| {
        let distance = |pos| egui::Rect::from_min_size(pos, size).distance_sq_to_pos(caret);
        distance(a).total_cmp(&distance(b))
    })
}

/// Read-only rendering for a saved comment. The document and legacy text are
/// never changed. Tab selection and image textures belong to temporary UI state.
pub fn view(ui: &mut egui::Ui, legacy: &str, doc: &Document, id: impl Hash) {
    let id = ui.make_persistent_id(id);
    if doc.tabs.is_empty() {
        ui.label(legacy);
        return;
    }
    let visible: Vec<_> = doc
        .tabs
        .iter()
        .enumerate()
        .filter(|(_, t)| !t.hidden)
        .map(|(i, _)| i)
        .collect();
    let fallback = if visible.contains(&doc.active) {
        doc.active
    } else {
        visible.first().copied().unwrap_or(0)
    };
    let selection_id = id.with("view_tab");
    let mut active = ui
        .ctx()
        .data(|d| d.get_temp::<usize>(selection_id))
        .filter(|&i| i < doc.tabs.len() && !doc.tabs[i].hidden)
        .unwrap_or(fallback);
    if visible.len() > 1 {
        ui.horizontal_wrapped(|ui| {
            for &i in &visible {
                if ui
                    .selectable_label(active == i, &doc.tabs[i].title)
                    .clicked()
                {
                    active = i;
                }
            }
        });
    }
    ui.ctx().data_mut(|d| d.insert_temp(selection_id, active));
    let tab = &doc.tabs[active];
    let body = if active == 0 {
        legacy
    } else {
        tab.body.as_str()
    };
    // Pictures and tables stand below the text.
    let body = &places_as_spaces(body);
    let font = font_id(ui, doc.font_size, &doc.font_name, false);
    let bold = font_id(ui, doc.font_size, &doc.font_name, true);
    let mut job = layout(
        body,
        &tab.spans,
        &Format::default(),
        font.clone(),
        bold.clone(),
        ui.visuals().text_color(),
    );
    job.wrap.max_width = ui.available_width();
    let label = links::label(ui, job);
    crate::float::context_menu(&label, 160., |ui| {
        links::menu(ui, label.id);
        if ui.button("본문 복사").clicked() {
            ui.ctx().copy_text(body.to_owned());
        }
    });
    for (bi, block) in tab.blocks.iter().enumerate() {
        ui.add_space(6.);
        match block {
            Block::Table(table) => {
                if table.cells.is_empty() {
                    continue;
                }
                table_in_place(ui, id.with(("view_table", active, bi)), table, doc);
            }
            Block::Picture(picture) => {
                if picture.width == 0 || picture.height == 0 {
                    continue;
                }
                let available = ui.available_width().max(16.);
                let width = if picture.fit {
                    available
                } else {
                    picture.width as f32 * picture.scale
                };
                let size = Vec2::new(width, width * picture.height as f32 / picture.width as f32);
                let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
                // Pictures are read from disk only once they scroll into view.
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                let texture_id =
                    id.with(("view_picture", active, bi, picture.width, picture.height));
                let texture = picture.texture.clone().or_else(|| {
                    crate::lists::texture(ui.ctx(), texture_id, || picture.color_image())
                });
                if let Some(texture) = texture {
                    ui.painter().image(
                        texture.id(),
                        rect,
                        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                        Color32::WHITE,
                    );
                }
                response.on_hover_text(&picture.name);
            }
        }
    }
}

fn font_id(ui: &egui::Ui, size: f32, name: &str, bold: bool) -> FontId {
    let wanted = if bold {
        format!("{name} Bold")
    } else {
        name.into()
    };
    let family = FontFamily::Name(wanted.clone().into());
    let found = ui.fonts(|f| f.lock().fonts.definitions().families.contains_key(&family));
    FontId::new(
        size,
        if found {
            family
        } else if bold {
            return font_id(ui, size, name, false);
        } else {
            FontFamily::Proportional
        },
    )
}
/// For every character, the index of the last span that covers it (the
/// one that wins), or `u32::MAX`. Each character is written once however
/// many spans there are or however they overlap: spans are taken from the
/// last, and `next[i]` skips the characters already decided.
fn winning_spans(spans: &[Span], chars: usize) -> Vec<u32> {
    let mut winner = vec![u32::MAX; chars];
    // Spans that hardly overlap are simply written over each other.
    if spans.iter().map(|s| s.range.len()).sum::<usize>() <= 2 * chars {
        for (k, span) in spans.iter().enumerate() {
            let end = span.range.end.min(chars);
            winner[span.range.start.min(end)..end].fill(k as u32);
        }
        return winner;
    }
    // `next[i]`: an undecided character at or after `i` (`chars` if none).
    let mut next: Vec<u32> = (0..=chars as u32).collect();
    for (k, span) in spans.iter().enumerate().rev() {
        let end = span.range.end.min(chars);
        let mut i = span.range.start;
        while i < end {
            // Find the first undecided character, shortening the path to it.
            let mut free = i;
            while next[free] as usize != free {
                free = next[free] as usize;
            }
            while next[i] as usize != i {
                let step = next[i] as usize;
                next[i] = free as u32;
                i = step;
            }
            if free >= end {
                break;
            }
            winner[free] = k as u32;
            next[free] = free as u32 + 1;
            i = free + 1;
        }
    }
    winner
}
/// How text of a format looks.
fn text_format(f: &Format, font: &FontId, bold_font: &FontId, color: Color32) -> TextFormat {
    let stroke = Stroke::new(1.0_f32, color);
    let mut format = TextFormat {
        font_id: if f.bold {
            bold_font.clone()
        } else {
            font.clone()
        },
        color,
        italics: f.italic,
        extra_letter_spacing: if f.bold { 0.25 } else { 0. },
        underline: if f.underline { stroke } else { Stroke::NONE },
        strikethrough: if f.strike { stroke } else { Stroke::NONE },
        ..Default::default()
    };
    if f.size_pt != 0 {
        format.font_id.size = f32::from(f.size_pt) / 0.75;
    }
    if f.color > 0 {
        if let Some(&(_, c)) = TEXT_COLORS.get(f.color as usize) {
            format.color = c;
            format.underline.color = c;
            format.strikethrough.color = c;
        }
    }
    if f.highlight > 0 {
        if let Some(&(_, c)) = HIGHLIGHTS.get(f.highlight as usize) {
            format.background = c;
            // Readable on the highlighter, whatever the theme.
            if f.color == 0 {
                format.color = Color32::from_rgb(30, 30, 30);
            }
        }
    }
    format
}
/// A web address in the text.
/// `ink` is the color of the text around it.
fn link_format(format: &mut TextFormat, ink: Color32) {
    // Highlighters are bright, whatever the theme.
    let marked = format.background != Color32::TRANSPARENT;
    let link = link_color(if marked { Color32::BLACK } else { ink });
    format.color = link;
    format.underline = Stroke::new(1.0_f32, link);
}
fn is_light(ink: Color32) -> bool {
    u32::from(ink.r()) + u32::from(ink.g()) + u32::from(ink.b()) > 3 * 128
}
/// Blue that can be read wherever `ink` can: on dark paper, and on the deep
/// ones a project's color can give.
fn link_color(ink: Color32) -> Color32 {
    if is_light(ink) {
        Color32::from_rgb(138, 180, 248)
    } else {
        Color32::from_rgb(27, 72, 140)
    }
}
/// The space in the text that keeps the place of a picture or a table.
fn block_format(format: &mut TextFormat, size: Vec2, ratio: f32) {
    format.font_id = FontId::new(size.x / ratio, format.font_id.family.clone());
    format.line_height = Some(size.y + 4.);
    format.color = Color32::TRANSPARENT;
    format.underline = Stroke::NONE;
    format.strikethrough = Stroke::NONE;
    format.italics = false;
    format.valign = egui::Align::BOTTOM;
}
/// One section per character (so no kerning or letter spacing is applied
/// between characters, and a picture or table placeholder is a section of
/// its own), in the format of the last span covering it.
fn layout(
    text: &str,
    spans: &[Span],
    base: &Format,
    font: FontId,
    bold_font: FontId,
    color: Color32,
) -> LayoutJob {
    let winner = if spans.is_empty() {
        vec![]
    } else {
        winning_spans(spans, text.chars().count())
    };
    let mut job = LayoutJob {
        text: text.to_owned(),
        ..Default::default()
    };
    job.sections.reserve(winner.len().max(text.len() / 3));
    // Whether the word being read starts with a URL scheme; asked once per word.
    let mut token_is_link = text.starts_with("https://") || text.starts_with("http://");
    for (i, (byte, ch)) in text.char_indices().enumerate() {
        let f = match winner.get(i) {
            Some(&k) if k != u32::MAX => &spans[k as usize].format,
            _ => base,
        };
        let mut format = text_format(f, &font, &bold_font, color);
        let end = byte + ch.len_utf8();
        // Automatic link emphasis uses the URL's exact lexical extent.
        if ends_address(ch) {
            let rest = &text[end..];
            token_is_link = rest.starts_with("https://") || rest.starts_with("http://");
        } else if token_is_link {
            link_format(&mut format, color);
        }
        job.sections.push(egui::text::LayoutSection {
            leading_space: 0.,
            byte_range: byte..end,
            format,
        });
    }
    job
}
#[cfg(test)]
fn layout_reference(
    text: &str,
    spans: &[Span],
    base: &Format,
    font: FontId,
    bold_font: FontId,
    color: Color32,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    let mut token_start = 0;
    for (i, (byte, ch)) in text.char_indices().enumerate() {
        let f = spans
            .iter()
            .rev()
            .find(|s| s.range.contains(&i))
            .map(|s| &s.format)
            .unwrap_or(base);
        let stroke = Stroke::new(1.0_f32, color);
        let mut style = TextFormat {
            font_id: if f.bold {
                bold_font.clone()
            } else {
                font.clone()
            },
            color,
            italics: f.italic,
            extra_letter_spacing: if f.bold { 0.25 } else { 0. },
            underline: if f.underline { stroke } else { Stroke::NONE },
            strikethrough: if f.strike { stroke } else { Stroke::NONE },
            ..Default::default()
        };
        // Automatic link emphasis uses the URL's exact lexical extent.
        if ends_address(ch) {
            token_start = byte + ch.len_utf8();
        }
        if !ends_address(ch)
            && (text[token_start..].starts_with("https://")
                || text[token_start..].starts_with("http://"))
        {
            style.color = link_color(color);
            style.underline = Stroke::new(1.0_f32, style.color);
        }
        job.append(&ch.to_string(), 0., style);
    }
    job
}
/// How long a message (undo, copy, an error) stays under the memo.
const STATUS_SECS: f64 = 5.;
/// A message goes away by itself: it used to stay, with the row it takes,
/// until another one replaced it.
fn expire_status(ui: &egui::Ui, doc: &mut Document, id: Id) {
    if doc.status.is_empty() {
        return;
    }
    let key = id.with("status_shown");
    let now = ui.input(|i| i.time);
    let shown = ui.data(|d| d.get_temp::<(String, f64)>(key));
    let since = match shown {
        Some((text, since)) if text == doc.status => since,
        _ => {
            ui.data_mut(|d| d.insert_temp(key, (doc.status.clone(), now)));
            now
        }
    };
    let left = STATUS_SECS - (now - since);
    if left <= 0. {
        doc.status.clear();
        ui.data_mut(|d| d.remove::<(String, f64)>(key));
    } else {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(left));
    }
}
/// `tools_first`: they come before the tabs in the direction of `ui`, which
/// is upwards in a pane.
fn render_footer(
    ui: &mut egui::Ui,
    doc: &mut Document,
    id: Id,
    trailing_space: f32,
    tools_first: bool,
    divider: bool,
    mut strip: Option<&mut TabStrip>,
) -> egui::Response {
    let id = doc.editor_id(id);
    let opacity = strip.is_some();
    if doc.tabs.is_empty() {
        doc.push_tab("본문".into());
    }
    expire_status(ui, doc, id);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 4.;
        let status = |ui: &mut egui::Ui, doc: &Document| {
            if !doc.status.is_empty() {
                ui.add(
                    egui::Label::new(
                        RichText::new(&doc.status)
                            .small()
                            .color(Color32::from_rgb(155, 75, 45)),
                    )
                    .truncate(),
                )
                .on_hover_text(&doc.status);
            }
        };
        let tools = |ui: &mut egui::Ui, doc: &mut Document| {
            toolbar(ui, doc, id, opacity);
        };
        // The corner buttons (project, linked memos) sit on the tab row.
        let mut tab_row = |ui: &mut egui::Ui, doc: &mut Document| {
            ui.scope(|ui| {
                ui.set_max_width((ui.available_width() - trailing_space.max(0.)).max(28.));
                tabs(ui, doc, id, strip.as_deref_mut());
            });
        };
        let line = |ui: &mut egui::Ui| {
            if divider {
                crate::ui::divider(ui);
            } else {
                ui.add_space(1.);
            }
        };
        if tools_first {
            if doc.toolbar_visible {
                tools(ui, doc);
                line(ui);
            }
            tab_row(ui, doc);
        } else {
            tab_row(ui, doc);
            line(ui);
            tools(ui, doc);
        }
        status(ui, doc);
    })
    .response
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Tool {
    Font,
    Size,
    Bold,
    Italic,
    Underline,
    Strike,
    Color,
    Opacity,
}
// Images and tables arrive from the clipboard; zoom stays on Ctrl+wheel.
const TOOLS: [Tool; 8] = [
    Tool::Font,
    Tool::Size,
    Tool::Bold,
    Tool::Italic,
    Tool::Underline,
    Tool::Strike,
    Tool::Color,
    Tool::Opacity,
];
/// Height of a memo footer's format buttons at `width`.
pub fn footer_tools_height(width: f32) -> f32 {
    toolbar_height(width, TOOLS.len())
}
fn tool_columns(width: f32, count: usize) -> usize {
    (((width.max(28.) + 2.) / 30.).floor() as usize).clamp(1, count)
}
fn toolbar_height(width: f32, count: usize) -> f32 {
    let rows = count.div_ceil(tool_columns(width, count));
    rows as f32 * 28. + rows.saturating_sub(1) as f32 * 2.
}
/// How wide the last row of the tools is, with the space after it.
fn last_tools_width(width: f32, count: usize) -> f32 {
    let last = (count - 1) % tool_columns(width, count) + 1;
    last as f32 * 30.
}
fn toolbar(ui: &mut egui::Ui, doc: &mut Document, id: Id, opacity: bool) -> egui::Response {
    // While cells are selected the tools are for them.
    let here = doc.used_in == Some(ui.ctx().viewport_id());
    let looks = doc.cell_looks().filter(|_| here);
    let mut picked = None;
    let response = toolbar_tools(ui, doc, id, opacity, looks.as_ref(), &mut picked);
    if let Some((look, live)) = picked {
        doc.look_at_cells(look, live, ui.input(|i| i.time));
    }
    if looks.is_some() {
        let pointer = ui.input(|i| {
            let used = i.pointer.any_pressed() || i.pointer.any_released();
            i.pointer.interact_pos().filter(|_| used)
        });
        doc.keep_cells |= pointer.is_some_and(|p| response.rect.contains(p));
    }
    response
}
fn toolbar_tools(
    ui: &mut egui::Ui,
    doc: &mut Document,
    id: Id,
    opacity: bool,
    looks: Option<&Looks>,
    picked: &mut cell_look::Picked,
) -> egui::Response {
    let shown = looks.map_or(&doc.format, |l| &l.format).clone();
    // None: the cells differ.
    let size = match looks {
        Some(l) => l.size.map(|s| s.unwrap_or(doc.font_size)),
        None => Some(doc.current_size()),
    };
    // A tool for the text was used: what is typed next is for the text.
    let mut used = false;
    let width = ui.available_width().min(ui.clip_rect().width()).max(28.);
    let tools: Vec<Tool> = TOOLS
        .into_iter()
        .filter(|t| opacity || *t != Tool::Opacity)
        .collect();
    let height = toolbar_height(width, tools.len());
    let tools = ui.allocate_ui_with_layout(
        Vec2::new(width, height),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(2.);
            ui.spacing_mut().button_padding = Vec2::new(6., 4.);
            ui.set_max_width(ui.available_width().min(ui.clip_rect().width()).max(28.));
            ui.horizontal_wrapped(|ui| {
                for tool in tools {
                    let (label, selected) = match tool {
                        Tool::Font => (format!("글꼴 · {}", doc.font_name), false),
                        Tool::Size => match size {
                            Some(size) => (format!("글자 크기 · {:.0} pt", size * 0.75), false),
                            None => ("글자 크기".into(), false),
                        },
                        Tool::Bold => (
                            format!("굵게 · {}", crate::keys::combo(crate::keys::Action::Bold)),
                            shown.bold,
                        ),
                        Tool::Italic => (
                            format!(
                                "기울임 · {}",
                                crate::keys::combo(crate::keys::Action::Italic)
                            ),
                            shown.italic,
                        ),
                        Tool::Underline => (
                            format!(
                                "밑줄 · {}",
                                crate::keys::combo(crate::keys::Action::Underline)
                            ),
                            shown.underline,
                        ),
                        Tool::Strike => ("취소선".into(), shown.strike),
                        Tool::Color if looks.is_some() => ("글자 색 · 채우기".into(), false),
                        Tool::Color => ("글자 색 · 형광펜".into(), false),
                        Tool::Opacity => {
                            (format!("메모 투명도 · {:.0}%", doc.opacity * 100.), false)
                        }
                    };
                    let size_text = (tool == Tool::Size)
                        .then(|| size.map_or("–".into(), |s| format!("{:.0}", s * 0.75)));
                    let response = tool_button(ui, tool, &label, selected, size_text);
                    match tool {
                        Tool::Bold | Tool::Italic | Tool::Underline | Tool::Strike => {
                            if response.clicked() {
                                used = true;
                                doc.toggle_format(match tool {
                                    Tool::Bold => 0,
                                    Tool::Italic => 1,
                                    Tool::Underline => 2,
                                    _ => 3,
                                });
                            }
                        }
                        _ => {
                            let popup_id = id.with(("tool_popup", tool));
                            if response.clicked() {
                                ui.memory_mut(|m| m.toggle_popup(popup_id));
                            }
                            crate::float::popup(
                                ui,
                                popup_id,
                                &response,
                                match tool {
                                    Tool::Color => 250.,
                                    // The slider with its value, and four presets.
                                    Tool::Opacity => 250.,
                                    _ => 190.,
                                },
                                |ui| {
                                    ui.set_min_width(170.);
                                    if let Some(looks) = looks {
                                        if cell_tool(ui, tool, looks, picked) {
                                            return;
                                        }
                                    }
                                    match tool {
                                        Tool::Font => {
                                            ui.strong("글꼴");
                                            // Its window grows to fit what it
                                            // shows: without a minimum the list
                                            // kept the first, small window's
                                            // height (three fonts).
                                            egui::ScrollArea::vertical()
                                                .max_height(220.)
                                                .min_scrolled_height(220.)
                                                .show(ui, |ui| {
                                                    used |= crate::fonts::picker(
                                                        ui,
                                                        &mut doc.font_name,
                                                        false,
                                                    );
                                                });
                                        }
                                        Tool::Size => {
                                            ui.strong("글자 크기");
                                            crate::ui::caption(
                                                ui,
                                                if doc.selection.is_empty() {
                                                    "이어서 입력할 글자"
                                                } else {
                                                    "선택한 글자"
                                                },
                                            );
                                            let mut pt = (doc.current_size() * 0.75).round();
                                            ui.horizontal_wrapped(|ui| {
                                                for pt in [
                                                    8., 10., 11., 12., 14., 16., 18., 20., 24., 32.,
                                                ] {
                                                    if ui
                                                        .selectable_label(
                                                            (doc.current_size() * 0.75 - pt).abs()
                                                                < 0.1,
                                                            format!("{pt:.0} pt"),
                                                        )
                                                        .clicked()
                                                    {
                                                        used = true;
                                                        doc.apply_size(pt as u8, false);
                                                    }
                                                }
                                            });
                                            ui.separator();

                                            if ui
                                                .add(
                                                    egui::DragValue::new(&mut pt)
                                                        .range(6.0..=48.0)
                                                        .speed(1.)
                                                        .fixed_decimals(0)
                                                        .suffix(" pt"),
                                                )
                                                .changed()
                                            {
                                                used = true;
                                                doc.apply_size(pt.round() as u8, false);
                                            }
                                            if ui
                                                .button("전체 적용")
                                                .on_hover_text(
                                                    "이 메모의 모든 본문 탭에 현재 크기 적용",
                                                )
                                                .clicked()
                                            {
                                                used = true;
                                                doc.apply_size(pt.round() as u8, true);
                                                ui.memory_mut(|m| m.close_popup());
                                            }
                                        }
                                        Tool::Color => {
                                            ui.set_min_width(230.);
                                            for (highlight, title, colors) in [
                                                (false, "글자 색", &TEXT_COLORS[..]),
                                                (true, "형광펜", &HIGHLIGHTS[..]),
                                            ] {
                                                ui.strong(title);
                                                ui.horizontal_wrapped(|ui| {
                                                    for (k, &(name, c)) in colors.iter().enumerate()
                                                    {
                                                        if color_chip(ui, name, c, highlight)
                                                            .clicked()
                                                        {
                                                            used = true;
                                                            doc.paint_selection(highlight, k as u8);
                                                            ui.memory_mut(|m| m.close_popup());
                                                        }
                                                    }
                                                });
                                            }
                                            crate::ui::caption(
                                                ui,
                                                "글자를 먼저 선택한 뒤 색을 고르세요",
                                            );
                                        }
                                        Tool::Opacity => {
                                            crate::ui::caption(ui, "메모 투명도");
                                            let mut pct = (doc.opacity * 100.).round();
                                            if ui
                                                .add(
                                                    egui::Slider::new(&mut pct, 20.0..=100.)
                                                        .integer()
                                                        .suffix("%"),
                                                )
                                                .changed()
                                            {
                                                doc.opacity = pct / 100.;
                                            }
                                            ui.horizontal(|ui| {
                                                for v in [40., 60., 80., 100.] {
                                                    if ui
                                                        .selectable_label(
                                                            (pct - v).abs() < 0.5,
                                                            format!("{v:.0}%"),
                                                        )
                                                        .clicked()
                                                    {
                                                        doc.opacity = v / 100.;
                                                    }
                                                }
                                            });
                                        }
                                        _ => {}
                                    }
                                },
                            );
                        }
                    }
                }
            });
        },
    );
    // Selected cells keep it by themselves.
    doc.undo_focus |= used && looks.is_none();
    tools.response
}
/// What a tool offers for the selected cells; false: the same as for text.
fn cell_tool(ui: &mut egui::Ui, tool: Tool, looks: &Looks, picked: &mut cell_look::Picked) -> bool {
    match tool {
        Tool::Size => {
            ui.strong("글자 크기");
            *picked = cell_look::size_panel(ui, looks);
        }
        Tool::Color => {
            ui.strong("글자 색");
            *picked = cell_look::ink_panel(ui, looks);
            ui.add_space(4.);
            ui.strong("채우기");
            *picked = picked.or(cell_look::fill_panel(ui, looks));
        }
        _ => return false,
    }
    if picked.is_some_and(|(_, live)| !live) {
        ui.memory_mut(|m| m.close_popup());
    }
    true
}
/// "투명도" with its slider and four presets, for a memo window's
/// right-click menus. Returns whether the pointer is on it (a menu that
/// closes on a click stays open for it).
pub fn opacity_row(ui: &mut egui::Ui, opacity: &mut f32) -> bool {
    // Its words begin where those of the entries do.
    let left = ui.spacing().button_padding.x;
    let r = ui
        .horizontal(|ui| {
            ui.add_space(left);
            ui.label("투명도");
            let mut pct = (*opacity * 100.).round();
            ui.spacing_mut().slider_width = 90.;
            if ui
                .add(
                    egui::Slider::new(&mut pct, 20.0..=100.)
                        .integer()
                        .suffix("%"),
                )
                .changed()
            {
                *opacity = pct / 100.;
            }
        })
        .response;
    let presets = ui
        .horizontal(|ui| {
            ui.add_space(left - 6.);
            ui.spacing_mut().button_padding = Vec2::new(6., 2.);
            let pct = (*opacity * 100.).round();
            for v in [40., 60., 80., 100.] {
                if ui
                    .selectable_label((pct - v).abs() < 0.5, format!("{v:.0}%"))
                    .clicked()
                {
                    *opacity = v / 100.;
                }
            }
        })
        .response;
    ui.rect_contains_pointer(r.rect.union(presets.rect))
}
/// A swatch in the color popup ("없음"/"기본": a crossed box).
fn color_chip(ui: &mut egui::Ui, name: &str, c: Color32, highlight: bool) -> egui::Response {
    paint_color_chip(ui, c, highlight).on_hover_text(name)
}

fn paint_color_chip(ui: &mut egui::Ui, c: Color32, highlight: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(22.), egui::Sense::click());
    let ink = ui.visuals().text_color();
    let r = rect.shrink(2.);
    let faint = Stroke::new(1.0_f32, ink.gamma_multiply(0.6));
    if c == Color32::TRANSPARENT {
        ui.painter()
            .rect_stroke(r, 4., faint, egui::StrokeKind::Inside);
        ui.painter()
            .line_segment([r.left_bottom(), r.right_top()], faint);
    } else if highlight {
        ui.painter().rect_filled(r, 4., c);
    } else {
        ui.painter().text(
            r.center(),
            egui::Align2::CENTER_CENTER,
            "가",
            FontId::proportional(15.),
            c,
        );
    }
    if response.hovered() {
        ui.painter().rect_stroke(
            rect,
            5.,
            Stroke::new(1.5_f32, ink),
            egui::StrokeKind::Inside,
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
fn tool_button(
    ui: &mut egui::Ui,
    tool: Tool,
    label: &str,
    selected: bool,
    text: Option<String>,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(28.), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    if selected || response.hovered() || response.has_focus() {
        ui.painter().rect_filled(
            rect,
            5.,
            if selected {
                ui.visuals().selection.bg_fill
            } else {
                ui.visuals().widgets.hovered.weak_bg_fill
            },
        );
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.shrink(0.5),
            5.,
            Stroke::new(1.0_f32, ui.visuals().selection.stroke.color),
            egui::StrokeKind::Inside,
        );
    }
    let color = ui
        .visuals()
        .text_color()
        .gamma_multiply(if selected || response.hovered() {
            1.
        } else {
            0.78
        });
    if let Some(text) = text {
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            text,
            FontId::proportional(12.5),
            color,
        );
    } else {
        paint_tool(ui.painter(), rect.shrink(5.), tool, color);
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
}
fn paint_tool(painter: &egui::Painter, rect: egui::Rect, tool: Tool, color: Color32) {
    let unit = rect.width().min(rect.height()) / 24.;
    let origin = rect.center() - Vec2::splat(12. * unit);
    let p = |x: f32, y: f32| origin + Vec2::new(x, y) * unit;
    let stroke = Stroke::new(1.6_f32 * unit, color);
    let line = |a: (f32, f32), b: (f32, f32)| {
        painter.line_segment([p(a.0, a.1), p(b.0, b.1)], stroke);
    };
    let path = |points: &[(f32, f32)]| {
        painter.add(egui::Shape::line(
            points.iter().map(|&(x, y)| p(x, y)).collect(),
            stroke,
        ));
    };
    match tool {
        Tool::Font => {
            path(&[(4., 20.), (11., 4.), (18., 20.)]);
            line((7., 13.), (15., 13.));
            line((17., 5.), (22., 5.));
            line((19.5, 5.), (19.5, 10.));
        }
        Tool::Size => {
            line((3., 5.), (15., 5.));
            line((9., 5.), (9., 20.));
            line((5., 20.), (13., 20.));
            line((17., 10.), (23., 10.));
            line((20., 10.), (20., 20.));
        }
        Tool::Bold => {
            path(&[
                (6., 20.),
                (6., 4.),
                (13., 4.),
                (17., 6.),
                (17., 9.),
                (13., 12.),
                (6., 12.),
            ]);
            path(&[(13., 12.), (18., 14.), (18., 18.), (14., 20.), (6., 20.)]);
        }
        Tool::Italic => {
            line((10., 4.), (20., 4.));
            line((5., 20.), (15., 20.));
            line((15., 4.), (10., 20.));
        }
        Tool::Underline => {
            path(&[
                (6., 4.),
                (6., 13.),
                (8., 17.),
                (12., 18.),
                (16., 17.),
                (18., 13.),
                (18., 4.),
            ]);
            line((4., 22.), (20., 22.));
        }
        Tool::Strike => {
            path(&[
                (18., 6.),
                (15., 3.),
                (9., 3.),
                (6., 6.),
                (7., 9.),
                (16., 15.),
                (18., 18.),
                (15., 21.),
                (9., 21.),
                (6., 19.),
            ]);
            line((3., 12.), (21., 12.));
        }
        Tool::Color => {
            // A pen tip over a color bar.
            path(&[(6., 16.), (14., 4.), (18., 7.), (10., 19.), (6., 16.)]);
            painter.rect_filled(
                egui::Rect::from_min_max(p(3., 20.), p(21., 23.)),
                1.,
                Color32::from_rgb(230, 190, 40),
            );
        }
        Tool::Opacity => {
            painter.circle_stroke(p(12., 12.), 8. * unit, stroke);
            let mut points = vec![p(12., 4.), p(12., 20.)];
            for i in 0..=12 {
                let angle = std::f32::consts::FRAC_PI_2 - i as f32 * std::f32::consts::PI / 12.;
                points.push(p(12. + 8. * angle.cos(), 12. + 8. * angle.sin()));
            }
            painter.add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
        }
    }
}

/// The name of a tab, cut at `most`.
fn tab_name(ui: &egui::Ui, text: &str, ink: Color32, most: f32) -> std::sync::Arc<egui::Galley> {
    let font = FontId::proportional(12.5);
    let mut job = egui::text::LayoutJob::simple_singleline(text.into(), font, ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(most);
    ui.fonts(|f| f.layout_job(job))
}
/// How many tabs of these widths have room; one is there in any case.
fn tabs_in<'a>(widths: impl Iterator<Item = &'a f32>, room: f32) -> usize {
    let mut used = 0.;
    let fit = widths.take_while(|w| {
        used += **w;
        used <= room
    });
    fit.count().max(1)
}
/// The least room the row of tabs takes: one of them, and the icons beside it.
fn tabs_least_width(ui: &egui::Ui, doc: &Document) -> f32 {
    let mut count = 0;
    let mut widest = 0_f32;
    for tab in doc.tabs.iter().filter(|t| !t.hidden) {
        let name = tab_name(ui, &short(&tab.title, 10), Color32::BLACK, f32::INFINITY);
        widest = widest.max(name.size().x + 16.);
        count += 1;
    }
    widest + if count > 1 { 3. } else { 1. } * (22. + 3.)
}
/// A compact tab chip: the selected one is lifted, the rest are plain text.
/// A document tab: plain text, the selected one carries an underline.
fn tab_chip(
    ui: &mut egui::Ui,
    text: &str,
    selected: bool,
    most: f32,
    movable: bool,
) -> egui::Response {
    let ink = ui.visuals().text_color();
    let faint = ink.gamma_multiply(0.55);
    let galley = tab_name(ui, text, if selected { ink } else { faint }, most);
    let cut = galley.elided;
    let (rect, r) = ui.allocate_exact_size(
        Vec2::new(galley.size().x + 16., 24.),
        if movable {
            egui::Sense::click_and_drag()
        } else {
            egui::Sense::click()
        },
    );
    if r.hovered() && !selected {
        ui.painter().rect_filled(rect, 6., ink.gamma_multiply(0.07));
    }
    let text_rect = egui::Rect::from_center_size(rect.center() - Vec2::new(0., 1.), galley.size());
    ui.painter().galley(text_rect.min, galley, ink);
    if selected {
        let y = rect.bottom() - 1.5;
        ui.painter().line_segment(
            [
                egui::pos2(text_rect.left(), y),
                egui::pos2(text_rect.right(), y),
            ],
            Stroke::new(2.0_f32, ink.gamma_multiply(0.8)),
        );
    }
    let r = if cut { r.on_hover_text(text) } else { r };
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}
/// A small round icon button used beside the tabs.
fn tab_icon(ui: &mut egui::Ui, icon: crate::icons::Icon, tip: &str) -> egui::Response {
    let ink = ui.visuals().text_color();
    let (rect, r) = ui.allocate_exact_size(Vec2::new(22., 24.), egui::Sense::click());
    if r.hovered() {
        ui.painter()
            .circle_filled(rect.center(), 10., ink.gamma_multiply(0.08));
    }
    crate::icons::paint_icon(
        ui.painter(),
        egui::Rect::from_center_size(rect.center(), Vec2::splat(12.)),
        icon,
        ink.gamma_multiply(if r.hovered() { 0.85 } else { 0.5 }),
    );
    r.on_hover_text(tip)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}
fn tabs(ui: &mut egui::Ui, doc: &mut Document, id: Id, mut strip: Option<&mut TabStrip>) {
    ui.add_space(2.);
    let mut delete = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.;
        let visible: Vec<_> = doc
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, t)| !t.hidden)
            .map(|(i, _)| i)
            .collect();
        // Each with the gap after it; behind them is the icon for a new one,
        // and at both ends an arrow if there are more than have room.
        let (width, icon) = (ui.available_width() + 3., 22. + 3.);
        let widths = visible.iter().map(|&i| {
            let name = short(&doc.tabs[i].title, 10);
            tab_name(ui, &name, Color32::BLACK, f32::INFINITY).size().x + 16. + 3.
        });
        let mut widths: Vec<f32> = widths.collect();
        let whole = visible.len() < 2 || widths.iter().sum::<f32>() <= width - icon;
        let room = width - if whole { 1. } else { 3. } * icon;
        widths.iter_mut().for_each(|w| *w = w.min(room));
        let max_scroll = visible
            .len()
            .saturating_sub(tabs_in(widths.iter().rev(), room));
        doc.tab_scroll = doc.tab_scroll.min(max_scroll);
        let limit = tabs_in(widths.iter().skip(doc.tab_scroll), room);
        if let Some(s) = &mut strip {
            s.right = ui.max_rect().right();
        }
        if max_scroll > 0 {
            let arrow = tab_icon(ui, crate::icons::Icon::ChevronLeft, "이전 탭");
            if let Some(s) = &mut strip {
                s.arrows[0] = Some(arrow.rect);
            }
            if arrow.clicked() {
                doc.tab_scroll = doc.tab_scroll.saturating_sub(1);
            }
        }
        for &i in visible.iter().skip(doc.tab_scroll).take(limit) {
            let name = short(&doc.tabs[i].title, 10);
            let r = tab_chip(
                ui,
                &name,
                doc.active == i,
                (room - 16. - 3.).max(1.),
                strip.is_some(),
            );
            if let Some(s) = &mut strip {
                s.chips.push((i, r.rect));
                if r.drag_started_by(egui::PointerButton::Primary) {
                    s.dragged = Some(doc.tabs[i].id);
                }
                if r.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                }
                r.clone().on_hover_text(
                    "끌어서 순서 변경 · 다른 메모로 이동\n창 밖으로 끌어서 새 스티커 만들기\nCtrl을 누른 채 놓으면 복사",
                );
            }
            if r.clicked() {
                doc.active = i;
                doc.leave_cells(ui.input(|i| i.time));
                doc.selection = 0..0;
                doc.undo_focus = true;
            }
            if r.double_clicked() {
                doc.rename = Some(i);
            }
            crate::float::context_menu(&r, 200., |ui| {
                tab_clipboard::menu(ui,doc,i);
                if ui.button("이름 바꾸기").clicked() {
                    doc.rename = Some(i);
                    ui.close_menu();
                }
                if visible.len() > 1 && ui.button("이 탭 숨기기").clicked() {
                    doc.tabs[i].hidden = true;
                    if doc.active == i {
                        doc.active = doc.tabs.iter().position(|t| !t.hidden).unwrap_or(0);
                    }
                    ui.close_menu();
                }
                if ui.button("탭 삭제 · 휴지통으로").clicked() {
                    delete = Some(i);
                    ui.close_menu();
                }
                if doc.tabs.iter().any(|t| t.hidden) {
                    ui.separator();
                    ui.label(
                        egui::RichText::new("숨긴 탭 보이기")
                            .small()
                            .color(crate::ui::t(ui).muted),
                    );
                    for t in doc.tabs.iter_mut().filter(|t| t.hidden) {
                        if ui.button(format!("  {}", t.title)).clicked() {
                            t.hidden = false;
                        }
                    }
                }
            });
        }
        if max_scroll > 0 {
            let arrow = tab_icon(ui, crate::icons::Icon::ChevronRight, "다음 탭");
            if let Some(s) = &mut strip {
                s.arrows[1] = Some(arrow.rect);
            }
            if arrow.clicked() {
                doc.tab_scroll = (doc.tab_scroll + 1).min(max_scroll);
            }
        }
        if tab_icon(
            ui,
            crate::icons::Icon::Plus,
            "본문 탭 추가 · 메모 속성은 함께 사용",
        )
        .clicked()
        {
            doc.leave_cells(ui.input(|i| i.time));
            doc.add_tab();
            // To be written in at once.
            doc.undo_focus = true;
            // To the end.
            doc.tab_scroll = visible.len();
        }
    });
    if let Some(i) = delete {
        doc.status = format!(
            "‘{}’ 탭을 휴지통으로 옮겼어요",
            short(&doc.tabs[i].title, 10)
        );
        doc.delete_tab(i);
    }
    // Open in two windows, the memo asks in the one it was used in.
    let asked_here = doc.used_in.is_none_or(|v| v == ui.ctx().viewport_id());
    if let Some(i) = doc.rename.filter(|_| asked_here) {
        if i < doc.tabs.len() {
            let mut open = true;
            let (mut keep, mut cancelled) = (false, false);
            let before = id.with("rename_before");
            crate::ui::dialog(
                ui.ctx(),
                id.with("rename_popup"),
                "탭 이름 바꾸기",
                [300., 150.],
                true,
                &mut open,
                |ui| {
                    let name = &mut doc.tabs[i].title;
                    let field = egui::TextEdit::singleline(name)
                        .id(id.with("rename"))
                        .desired_width(f32::INFINITY)
                        .margin(egui::Margin::symmetric(10, 6))
                        .show(ui);
                    if ui.data(|d| d.get_temp::<String>(before)).is_none() {
                        ui.data_mut(|d| d.insert_temp(before, name.clone()));
                        crate::ui::select_all(ui, field, name);
                    } else {
                        field.response.request_focus();
                    }
                    let enter = ui.input(|i| i.key_pressed(Key::Enter));
                    let (ok, cancel) = crate::ui::dialog_buttons(ui, "확인", "취소");
                    (keep, cancelled) = (ok || enter, cancel);
                },
            );
            if keep || cancelled || !open {
                doc.rename = None;
                let was = ui.data_mut(|d| d.remove_temp::<String>(before));
                if let Some(was) = was.filter(|_| !keep) {
                    doc.tabs[i].title = was;
                }
            }
            // Without a name there would be nothing to click.
            if doc.rename.is_none() && doc.tabs[i].title.trim().is_empty() {
                doc.tabs[i].title = format!("탭 {}", i + 1);
            }
        } else {
            doc.rename = None;
        }
    }
}
/// Marks what the find bar found: every match, and the current one stronger.
fn paint_found(
    ui: &egui::Ui,
    doc: &mut Document,
    output: &egui::text_edit::TextEditOutput,
    below: egui::layers::ShapeIdx,
) {
    let follow = std::mem::take(&mut doc.found.follow);
    let mut shapes = vec![];
    let clip = ui.clip_rect();
    let place = |index, prefer_next_row| {
        let cursor = CCursor {
            index,
            prefer_next_row,
        };
        let r = output.galley.pos_from_ccursor(cursor);
        r.translate(output.galley_pos.to_vec2())
    };
    let near = clip.expand(40.).translate(-output.galley_pos.to_vec2());
    let near = flow::chars_between(&output.galley, near.y_range());
    for (k, range) in doc.found.ranges.iter().enumerate() {
        let here = k == doc.found.at;
        if !near.contains(&range.start) && !(here && follow) {
            continue;
        }
        let first = place(range.start, true);
        if here && follow {
            ui.scroll_to_rect(first, Some(egui::Align::Center));
        }
        if !clip.expand(40.).y_range().contains(first.center().y) {
            continue;
        }
        let color = if here {
            Color32::from_rgb(255, 176, 64)
        } else {
            Color32::from_rgba_unmultiplied(255, 205, 60, 130)
        };
        let mut line = first;
        for at in range.clone() {
            // A match may go on in the next line.
            let (from, to) = (place(at, true), place(at + 1, false));
            if (from.top() - line.top()).abs() > 1. {
                shapes.push(egui::Shape::rect_filled(line, 2., color));
                line = from;
            }
            line = line.union(to);
        }
        shapes.push(egui::Shape::rect_filled(line, 2., color));
    }
    if !shapes.is_empty() {
        ui.painter().set(below, egui::Shape::Vec(shapes));
    }
}
/// The image a Ctrl+V should insert: the clipboard's picture, but only when
/// it holds no text (a table or text clipboard also carries an image
/// representation, and the text must win).
fn clipboard_picture_for_paste(scale: f32, fit: bool) -> Option<Picture> {
    #[cfg(test)]
    let _ = (scale, fit);
    #[cfg(test)]
    return tests::CLIPBOARD_PICTURE.with(|p| p.borrow().clone());
    #[cfg(not(test))]
    {
        // Reading fails also while another program holds the clipboard. Only
        // the clear answer that there is no text lets the picture in.
        let no_text = match crate::clipboard_copy::Clipboard::new().map(|mut c| c.get_text()) {
            Ok(Ok(text)) => text.trim().is_empty(),
            Ok(Err(arboard::Error::ContentNotAvailable)) => true,
            _ => false,
        };
        no_text.then(|| picture_from_clipboard(scale, fit).ok())?
    }
}
/// The user pasted and there is no text on the clipboard. egui has no event
/// for that; the window tells it as a press of the paste key (see
/// `paste_without_text` in the vendored eframe), so it reaches only the
/// window with the keyboard and also works for keys another program sends.
fn pasted_without_text(ui: &egui::Ui) -> bool {
    ui.input(|i| i.key_pressed(Key::Paste))
}
/// Inline size inputs for each picture of a tab, keyed by placeholder.
#[derive(Clone, Copy, PartialEq)]
struct PictureSize {
    key: char,
    width: f32,
    ratio: f32,
    fit: bool,
}
impl PictureSize {
    fn at(&self, wrap: f32) -> Vec2 {
        let room = (wrap - 4.).max(16.);
        let w = if self.fit { room } else { self.width };
        // Quantized so continuous window resizing reuses cached font sizes.
        let w = ((w / 4.).floor() * 4.).max(8.);
        Vec2::new(w, (w * self.ratio).max(4.))
    }
}
fn picture_sizes(tab: &Tab, zoom: f32) -> Vec<PictureSize> {
    tab.blocks
        .iter()
        .filter_map(|b| match b {
            Block::Picture(p) if p.width > 0 && p.height > 0 => Some(PictureSize {
                key: placeholder(p.id),
                width: p.width as f32 * p.scale * zoom,
                ratio: p.height as f32 / p.width as f32,
                fit: p.fit,
            }),
            _ => None,
        })
        .collect()
}
/// Replace each picture placeholder with an invisible full-width space whose
/// advance and row height equal the picture, so text flows around it. What
/// `flow` is compared with.
#[cfg(test)]
fn inline_pictures(job: &mut LayoutJob, pictures: &[PictureSize], wrap: f32, ratio: f32) {
    if pictures.is_empty() {
        return;
    }
    let mut changed = false;
    for section in &mut job.sections {
        let Some(c) = job.text[section.byte_range.clone()].chars().next() else {
            continue;
        };
        let Some(size) = pictures.iter().find(|p| p.key == c) else {
            continue;
        };
        block_format(&mut section.format, size.at(wrap), ratio);
        changed = true;
    }
    if changed {
        // Placeholders and U+3000 are both three UTF-8 bytes, so every
        // section's byte range stays valid after the substitution.
        job.text = job
            .text
            .chars()
            .map(|c| {
                if pictures.iter().any(|p| p.key == c) {
                    '\u{3000}'
                } else {
                    c
                }
            })
            .collect();
    }
}
/// Name of the font family that holds only `spacer_font`.
pub const SPACER_FONT: &str = "ohmemojang-spacer";
/// A font with one glyph: U+3000, one em wide and without an outline.
///
/// A picture or a table reserves its place in the text as an invisible
/// U+3000 whose font size makes it as wide as the block. In a normal font
/// that size (hundreds of pixels, a new one for every width while a window
/// is resized) makes egui rasterize its replacement glyph ('◻' or '?') at
/// that size into the font atlas: the atlas grows to tens of megapixels and
/// is uploaded again as a whole, which is the stutter when a memo with a
/// table is maximized. This font has neither character and no outlines, so
/// nothing is rasterized whatever the size.
pub fn spacer_font() -> Vec<u8> {
    fn be16(v: &mut Vec<u8>, x: u16) {
        v.extend_from_slice(&x.to_be_bytes());
    }
    fn be32(v: &mut Vec<u8>, x: u32) {
        v.extend_from_slice(&x.to_be_bytes());
    }
    let mut cmap = vec![];
    for x in [0, 1, 3, 1] {
        be16(&mut cmap, x); // version, one subtable: Windows, Unicode BMP
    }
    be32(&mut cmap, 12);
    // Format 4, two segments: U+3000 -> glyph 1, and the closing U+FFFF.
    for x in [4, 32, 0, 4, 4, 1, 0] {
        be16(&mut cmap, x);
    }
    let delta = 1u16.wrapping_sub(0x3000);
    for x in [0x3000, 0xFFFF, 0, 0x3000, 0xFFFF, delta, 1, 0, 0] {
        be16(&mut cmap, x);
    }
    one_glyph_font(cmap, 1000)
}
/// Characters that only change how the emoji before them looks (variation
/// selectors, the zero-width joiner, skin tones, tag characters). Drawn with
/// no width, so an emoji from Win+. does not show stray boxes after it.
const INVISIBLE: [(u32, u32); 5] = [
    (0x200D, 0x200D),
    (0xFE00, 0xFE0F),
    (0x1F3FB, 0x1F3FF),
    (0xE0020, 0xE007F),
    (0xE0100, 0xE01EF),
];
pub const INVISIBLE_FONT: &str = "invisible_marks";
/// A font whose one glyph, empty and without width, stands for `INVISIBLE`.
pub fn invisible_font() -> Vec<u8> {
    let mut cmap = vec![];
    cmap.extend_from_slice(&0u16.to_be_bytes());
    cmap.extend_from_slice(&1u16.to_be_bytes());
    cmap.extend_from_slice(&3u16.to_be_bytes()); // Windows
    cmap.extend_from_slice(&10u16.to_be_bytes()); // full Unicode
    cmap.extend_from_slice(&12u32.to_be_bytes());
    // Format 12: groups of (first, last, glyph).
    cmap.extend_from_slice(&12u16.to_be_bytes());
    cmap.extend_from_slice(&0u16.to_be_bytes());
    cmap.extend_from_slice(&(16 + 12 * INVISIBLE.len() as u32).to_be_bytes());
    cmap.extend_from_slice(&0u32.to_be_bytes());
    cmap.extend_from_slice(&(INVISIBLE.len() as u32).to_be_bytes());
    for (first, last) in INVISIBLE {
        for x in [first, last, 1] {
            cmap.extend_from_slice(&x.to_be_bytes());
        }
    }
    one_glyph_font(cmap, 0)
}
/// Every family falls back to the invisible marks last.
pub fn add_invisible_font(fonts: &mut egui::FontDefinitions) {
    fonts.font_data.insert(
        INVISIBLE_FONT.into(),
        egui::FontData::from_owned(invisible_font()).into(),
    );
    for entries in fonts.families.values_mut() {
        entries.push(INVISIBLE_FONT.into());
    }
}
/// A minimal font: glyph 0 (.notdef) and glyph 1, both empty, glyph 1
/// `advance` wide (of 1000), mapped by `cmap`.
fn one_glyph_font(cmap: Vec<u8>, advance: u16) -> Vec<u8> {
    fn be16(v: &mut Vec<u8>, x: u16) {
        v.extend_from_slice(&x.to_be_bytes());
    }
    fn be32(v: &mut Vec<u8>, x: u32) {
        v.extend_from_slice(&x.to_be_bytes());
    }
    let mut head = vec![];
    for x in [0x0001_0000, 0x0001_0000, 0, 0x5F0F_3CF5] {
        be32(&mut head, x);
    }
    for x in [0, 1000] {
        be16(&mut head, x); // flags, units per em
    }
    head.extend_from_slice(&[0; 16]); // created, modified
    for x in [0, 0, 1000, 1000, 0, 8, 2, 0, 0] {
        be16(&mut head, x); // bounds, style, smallest size, direction, loca and glyph formats
    }
    let mut hhea = vec![];
    be32(&mut hhea, 0x0001_0000);
    let descent = (-200i16) as u16;
    for x in [800, descent, 0, 1000, 0, 0, 1000, 1, 0, 0, 0, 0, 0, 0, 0, 2] {
        be16(&mut hhea, x);
    }
    let mut hmtx = vec![];
    for x in [0, 0, advance, 0] {
        be16(&mut hmtx, x); // (advance, left bearing) of .notdef and of glyph 1
    }
    let mut maxp = vec![];
    be32(&mut maxp, 0x0000_5000);
    be16(&mut maxp, 2);
    let tables: [(&[u8; 4], Vec<u8>); 5] = [
        (b"cmap", cmap),
        (b"head", head),
        (b"hhea", hhea),
        (b"hmtx", hmtx),
        (b"maxp", maxp),
    ];
    let mut out = vec![];
    be32(&mut out, 0x0001_0000);
    for x in [5, 64, 2, 16] {
        be16(&mut out, x); // table count and its binary-search fields
    }
    let mut offset = 12 + 16 * tables.len();
    for (tag, data) in &tables {
        out.extend_from_slice(*tag);
        be32(&mut out, 0); // checksum (not verified by the reader)
        be32(&mut out, offset as u32);
        be32(&mut out, data.len() as u32);
        offset += data.len().next_multiple_of(4);
    }
    for (_, data) in &tables {
        out.extend_from_slice(data);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    out
}
/// Registers the spacer font as its own family (nothing falls back into it
/// and it falls back to nothing).
pub fn add_spacer_font(fonts: &mut egui::FontDefinitions) {
    fonts.font_data.insert(
        SPACER_FONT.into(),
        egui::FontData::from_owned(spacer_font()).into(),
    );
    fonts.families.insert(
        FontFamily::Name(SPACER_FONT.into()),
        vec![SPACER_FONT.into()],
    );
}
fn spacer_family(ui: &egui::Ui) -> Option<FontFamily> {
    let family = FontFamily::Name(SPACER_FONT.into());
    ui.fonts(|f| f.lock().fonts.definitions().families.contains_key(&family))
        .then_some(family)
}
/// Moves the invisible spaces `inline_pictures` and `inline_tables` made
/// into the spacer font. They are told from a U+3000 the user typed by
/// their style: transparent, with a row height of their own.
#[cfg(test)]
fn set_spacer_family(job: &mut LayoutJob, family: &FontFamily) {
    for section in &mut job.sections {
        if section.format.color == Color32::TRANSPARENT
            && section.format.line_height.is_some()
            && job.text[section.byte_range.clone()].starts_with('\u{3000}')
        {
            section.format.font_id.family = family.clone();
        }
    }
}
/// Where the picture whose placeholder is character `idx` is drawn: on the
/// bottom of its own row. A soft-wrapped picture starts a new row; without
/// `prefer_next_row` its position would be the end of the row above, which
/// drew the picture over the preceding text.
fn picture_rect(galley: &egui::Galley, idx: usize, s: Vec2) -> egui::Rect {
    let caret = galley.pos_from_ccursor(CCursor {
        index: idx,
        prefer_next_row: true,
    });
    egui::Rect::from_min_size(egui::pos2(caret.min.x, caret.max.y - s.y - 2.), s)
}
/// Where the selected picture's floating size/copy/delete toolbar goes.
/// Floats above the picture by default; when that would clip above the
/// visible area (the picture sits near the top of the scroll view), it
/// drops below the picture instead so it stays reachable.
fn picture_toolbar_pos(rect: egui::Rect, clip_top: f32) -> egui::Pos2 {
    let above = rect.left_top() - Vec2::new(0., 34.);
    if above.y >= clip_top {
        above
    } else {
        rect.left_bottom() + Vec2::new(0., 2.)
    }
}
const PICTURE_DELETED: &str = "이미지를 삭제했어요 · Ctrl+Z로 되돌리기";
/// The selected picture goes with Escape, once something is written or the
/// caret is moved, and when anything but the text has the keyboard.
fn keep_picture(ui: &egui::Ui, doc: &mut Document, text_id: Id) {
    let other = ui.memory(|m| m.focused()).is_some_and(|f| f != text_id);
    let moves = [
        Key::ArrowUp,
        Key::ArrowDown,
        Key::ArrowLeft,
        Key::ArrowRight,
        Key::Home,
        Key::End,
        Key::PageUp,
        Key::PageDown,
        Key::Enter,
        Key::Tab,
    ];
    let text = |e: &egui::Event| match e {
        egui::Event::Text(_) | egui::Event::Paste(_) => true,
        egui::Event::Ime(e) => !matches!(e, egui::ImeEvent::Enabled | egui::ImeEvent::Disabled),
        egui::Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } => moves.contains(key) || *key == Key::A && modifiers.command,
        _ => false,
    };
    if other
        || doc.picture_shown().is_none()
        || ui.input(|i| i.events.iter().any(text))
        || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
    {
        doc.leave_picture();
    }
}
fn paint_pictures(
    ui: &mut egui::Ui,
    doc: &mut Document,
    id: Id,
    output: &egui::text_edit::TextEditOutput,
    pictures: &[PictureSize],
) {
    if pictures.is_empty() {
        return;
    }
    let wrap = output.galley.job.wrap.max_width;
    let origin = output.galley_pos.to_vec2();
    let painter = ui.painter().with_clip_rect(output.text_clip_rect);
    let here = doc.used_in == Some(ui.ctx().viewport_id());
    let selected = doc.selected_picture.filter(|_| here);
    let tab = doc.active;
    // A press anywhere else in the memo lets go of the selected picture.
    let mut elsewhere = here && ui.input(|i| i.pointer.any_pressed());
    let (mut clicked, mut copy, mut delete) = (None, None, None);
    for (idx, _, c) in placeholders(&doc.tabs[doc.active].body) {
        let Some(size) = pictures.iter().find(|p| p.key == c) else {
            continue;
        };
        let pid = picture_id(c).unwrap_or(0);
        let rect = picture_rect(&output.galley, idx, size.at(wrap)).translate(origin);
        let Some(Block::Picture(p)) = doc.tabs[doc.active]
            .blocks
            .iter_mut()
            .find(|b| matches!(b, Block::Picture(p) if p.id == pid))
        else {
            continue;
        };
        // Pictures are read from disk only once they scroll into view.
        if !ui.is_rect_visible(rect) || !output.text_clip_rect.intersects(rect) {
            continue;
        }
        if p.texture.is_none() {
            if let Some(image) = p.color_image() {
                p.texture = Some(
                    ui.ctx().load_texture(
                        id.with(("inline_picture", doc.active, pid))
                            .short_debug_format(),
                        image,
                        egui::TextureOptions::LINEAR,
                    ),
                );
            }
        }
        if p.texture.is_some() && (p.gif.is_some() || p.file.ends_with(".gif")) {
            gif::animate(ui.ctx(), p);
        }
        if let Some(t) = &p.texture {
            p.texture_used = ui.input(|i| i.time);
            painter.image(
                t.id(),
                rect,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                Color32::WHITE,
            );
        }
        let r = ui
            .interact(
                rect.intersect(output.text_clip_rect),
                id.with(("picture_hit", doc.active, pid, idx)),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if r.clicked() {
            clicked = Some((pid, None));
        }
        // A right click opens the toolbar right where the mouse is.
        if r.secondary_clicked() {
            let mouse = r.interact_pointer_pos();
            clicked = Some((pid, mouse.or(ui.input(|i| i.pointer.latest_pos()))));
        }
        if selected != Some((tab, pid)) {
            continue;
        }
        elsewhere &= !r.contains_pointer();
        painter.rect_stroke(
            rect,
            2.,
            Stroke::new(2.0_f32, crate::ui::accent(ui)),
            // Whole also where the picture touches the edge of the text.
            egui::StrokeKind::Inside,
        );
        // As the tools of a table: not while another window is used.
        if !ui.input(|i| i.focused) {
            continue;
        }
        // The text layout may extend beyond the viewport for oversized images.
        // Keep controls in the visible viewport, independently of that layout.
        let toolbar_bounds = output
            .text_clip_rect
            .intersect(ui.ctx().screen_rect())
            .shrink(4.);
        let toolbar_width = toolbar_bounds.width().clamp(120., 360.);
        let anchor = doc
            .picture_tool_at
            .unwrap_or_else(|| picture_toolbar_pos(rect, output.text_clip_rect.top()));
        let toolbar_pos = egui::pos2(
            anchor.x.clamp(
                toolbar_bounds.left(),
                (toolbar_bounds.right() - toolbar_width).max(toolbar_bounds.left()),
            ),
            anchor.y.clamp(
                toolbar_bounds.top(),
                (toolbar_bounds.bottom() - 76.).max(toolbar_bounds.top()),
            ),
        );
        let tools = egui::Area::new(id.with(("picture_tools", pid)))
            .order(egui::Order::Foreground)
            .fixed_pos(toolbar_pos)
            .constrain_to(toolbar_bounds)
            .fade_in(false)
            .show(ui.ctx(), |ui| {
                ui.set_width(toolbar_width);
                egui::Frame::popup(ui.style())
                    .inner_margin(egui::Margin::same(4))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::splat(2.);
                            // On one row, or on two in a narrow sticker.
                            let narrow = toolbar_width < 270.;
                            ui.spacing_mut().button_padding.x = if narrow { 3. } else { 5. };
                            for (value, label) in
                                [(0.25, "25%"), (0.5, "50%"), (0.75, "75%"), (1., "100%")]
                            {
                                if ui
                                    .selectable_label(
                                        !p.fit && (p.scale - value).abs() < 0.01,
                                        label,
                                    )
                                    .clicked()
                                {
                                    p.scale = value;
                                    p.fit = false;
                                }
                            }
                            if ui.selectable_label(p.fit, "너비 맞춤").clicked() {
                                p.fit = true;
                            }
                            if !narrow {
                                ui.separator();
                            }
                            // The icons of the tools of a table.
                            use crate::icons::{icon_button_sized, Icon};
                            if icon_button_sized(ui, Icon::Copy, "이미지 복사", 24.).clicked()
                            {
                                copy = Some(pid);
                            }
                            if icon_button_sized(ui, Icon::Trash, "이미지 삭제", 24.).clicked()
                            {
                                delete = Some(pid);
                            }
                        });
                    });
            });
        // The text keeps the keyboard: Delete removes the picture, and
        // nothing around the text gets that key.
        if tools.response.contains_pointer() {
            elsewhere = false;
            doc.undo_focus |= ui.input(|i| i.pointer.any_released());
        }
    }
    if let Some(pid) = copy {
        doc.copy_picture(pid);
    }
    if let Some(pid) = delete {
        let tab = &mut doc.tabs[tab];
        tab.body.retain(|c| c != placeholder(pid));
        doc.status = PICTURE_DELETED.into();
    }
    if elsewhere || copy.is_some() || delete.is_some() {
        doc.leave_picture();
    }
    if let Some((pid, mouse)) = clicked {
        // Only one thing in the memo has tools: not the cells as well.
        doc.leave_cells(ui.input(|i| i.time));
        doc.selected_picture = Some((tab, pid));
        doc.picture_tool_at = mouse;
        doc.undo_focus = true;
    }
}
#[derive(Clone, Copy, PartialEq)]
struct TableSize {
    key: char,
    /// The table's full, unclamped size: every column width summed, every
    /// row's height. May be wider than
    /// any wrap width `at` is asked for; `table_widget`'s own horizontal
    /// scroll area is what actually keeps it from overflowing.
    content: Vec2,
}
impl TableSize {
    fn at(&self, wrap: f32) -> Vec2 {
        let room = (wrap - 4.).max(16.);
        // Without the two points beside the columns: see `table_sizes_with`.
        let bar = if self.content.x - 2. > room {
            BAR_ROOM
        } else {
            0.
        };
        Vec2::new(self.content.x.min(room), self.content.y + bar)
    }
}
#[cfg(test)]
fn table_sizes(tab: &Tab, zoom: f32) -> Vec<TableSize> {
    table_sizes_with(tab, zoom, &|_| None)
}
/// `measured(table id)` is the height the table was last drawn with.
fn table_sizes_with(tab: &Tab, zoom: f32, measured: &dyn Fn(u32) -> Option<f32>) -> Vec<TableSize> {
    tab.blocks
        .iter()
        .filter_map(|b| match b {
            Block::Table(t) if t.positioned => Some(TableSize {
                key: placeholder(t.id),
                content: Vec2::new(
                    t.col_widths.iter().sum::<f32>() * zoom + t.col_widths.len() as f32 + 2.,
                    measured(t.id).unwrap_or((t.row_height * zoom + 1.) * t.cells.len() as f32),
                ),
            }),
            _ => None,
        })
        .collect()
}
/// Replace each table placeholder with an invisible full-width space sized
/// to the table (clamped to the available wrap width — see `TableSize::at`
/// — the same way a picture is), so text flows around it. Mirrors
/// `inline_pictures`; the two are separate functions because a table and a
/// picture size themselves differently (a table never shrinks below its
/// natural width, it scrolls instead), not because the substitution itself
/// differs.
#[cfg(test)]
fn inline_tables(job: &mut LayoutJob, tables: &[TableSize], wrap: f32, ratio: f32) {
    if tables.is_empty() {
        return;
    }
    let mut changed = false;
    for section in &mut job.sections {
        let Some(c) = job.text[section.byte_range.clone()].chars().next() else {
            continue;
        };
        let Some(size) = tables.iter().find(|t| t.key == c) else {
            continue;
        };
        block_format(&mut section.format, size.at(wrap), ratio);
        changed = true;
    }
    if changed {
        job.text = job
            .text
            .chars()
            .map(|c| {
                if tables.iter().any(|t| t.key == c) {
                    '\u{3000}'
                } else {
                    c
                }
            })
            .collect();
    }
}
/// Table selection and editing state of the one table being worked in.
/// Cells are plain text until one is edited; only that cell is a TextEdit.
#[derive(Clone, Debug, PartialEq)]
pub struct TSel {
    tab: usize,
    bi: usize,
    /// Logical (owner) cells: where the selection started and where it is now.
    anchor: (usize, usize),
    head: (usize, usize),
    editing: bool,
    /// The mouse button is held after pressing a cell.
    drag: bool,
    /// The cell's text when editing began: Esc and undo return to it.
    orig: String,
    /// Frames since editing began (focus loss only counts after the first).
    age: u8,
}
impl TSel {
    fn at(tab: usize, bi: usize, cell: (usize, usize)) -> Self {
        Self {
            tab,
            bi,
            anchor: cell,
            head: cell,
            editing: false,
            drag: false,
            orig: String::new(),
            age: 0,
        }
    }
    fn range(&self, t: &Table) -> crate::table_edit::Rng {
        crate::table_edit::expand(t, crate::table_edit::normalize(self.anchor, self.head))
    }
}
#[cfg(test)]
thread_local! {
    /// (visible body, caret) as of the last caret move, for tests.
    static LAST_CARET: std::cell::Cell<Option<(egui::Rect, egui::Rect)>> = const { std::cell::Cell::new(None) };
}
#[cfg(test)]
thread_local! {
    /// Bottom edge (screen y) of each row of the last drawn table, for tests.
    static ROW_EDGES: std::cell::RefCell<Vec<f32>> = const { std::cell::RefCell::new(Vec::new()) };
}
#[cfg(test)]
thread_local! {
    /// Where the last drawn table was, for tests (which have no window to ask).
    static LAST_TABLE_RECT: std::cell::Cell<Option<egui::Rect>> = const { std::cell::Cell::new(None) };
    /// Where its first column begins, also out of view, and what is seen of
    /// the text.
    static TABLE_LEFT: std::cell::Cell<f32> = const { std::cell::Cell::new(0.) };
    static TABLE_VIEW: std::cell::Cell<Rect> = const { std::cell::Cell::new(Rect::ZERO) };
}
/// What a table needs from its document while it is drawn.
struct TableCtx<'a> {
    tsel: &'a mut Option<TSel>,
    undo: &'a mut UndoStack,
    selected: &'a mut Option<(usize, usize, usize)>,
    status: &'a mut String,
    tab: usize,
    bi: usize,
    ime: bool,
    now: f64,
    /// The keyboard stays with the selected cells (see `keep_cells`).
    keep: bool,
    /// The cells of another table that were selected until now.
    left: &'a mut Option<TSel>,
    /// The keyboard goes on in the text, right behind the table.
    leave: bool,
    /// The keyboard went to this cell.
    show: &'a mut Option<Rect>,
    /// How high its rows are together, once it was drawn.
    height: f32,
    /// See `Document::ime_opens`.
    opens: bool,
}
#[derive(Clone, Copy, PartialEq)]
enum TAct {
    Copy,
    Cut,
    Paste,
    Clear,
    RowAbove,
    RowBelow,
    ColLeft,
    ColRight,
    DelRows,
    DelCols,
    Merge,
    Unmerge,
    EqualCols,
    EqualRows,
    CopyText,
    CopyAll,
    CopyAllText,
    Remove,
    /// A new look, and whether it still follows the mouse.
    Look(Look, bool),
}
/// Paints each positioned table at its placeholder, the same way
/// `paint_pictures` paints an image there, except what's painted is a live
/// `table_widget` rather than a static texture: it is drawn in a floating
/// `egui::Area` pinned to the reserved rect so its cells, buttons and
/// context menus stay interactive. True when a table was deleted, with its
/// place in the text and a step to undo it.
fn paint_tables(
    ui: &mut egui::Ui,
    doc: &mut Document,
    id: Id,
    output: &egui::text_edit::TextEditOutput,
    tables: &[TableSize],
    font: &FontId,
    bold_font: &FontId,
) -> bool {
    if tables.is_empty() {
        return false;
    }
    let wrap = output.galley.job.wrap.max_width;
    let origin = output.galley_pos.to_vec2();
    let tab = doc.active;
    let zoom = doc.zoom;
    let (ime, now) = (doc.ime, ui.input(|i| i.time));
    // Nothing is selected here while another window is used.
    let here = doc.used_in == Some(ui.ctx().viewport_id());
    let mut selected = doc.selected_cell.take_if(|_| here);
    let mut tsel = doc.tsel.take_if(|_| here);
    let mut left = None;
    let mut undo = std::mem::take(&mut doc.undo);
    let mut status = String::new();
    let keep = here && std::mem::take(&mut doc.keep_cells);
    let mut delete_key = None;
    for (idx, _, c) in placeholders(&doc.tabs[tab].body) {
        let Some(size) = tables.iter().find(|t| t.key == c) else {
            continue;
        };
        let tid = picture_id(c).unwrap_or(0);
        let Some(bi) = doc.tabs[tab]
            .blocks
            .iter()
            .position(|b| matches!(b, Block::Table(t) if t.id == tid))
        else {
            continue;
        };
        let rect = picture_rect(&output.galley, idx, size.at(wrap)).translate(origin);
        if !output.text_clip_rect.intersects(rect) {
            continue;
        }
        let (mut removed, mut leave, mut actual) = (false, false, 0.);
        // A child of the body's scroll content, not a floating window: the
        // scroll area clips it (it cannot cover the title or the tabs) and
        // its clicks stay inside the visible body.
        let room = Vec2::new(rect.width().max(1.), rect.height() + 600.);
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(id.with(("inline_table", tab, tid)))
                .max_rect(egui::Rect::from_min_size(rect.left_top(), room)),
        );
        child.set_width(rect.width().max(1.));
        if let Block::Table(t) = &mut doc.tabs[tab].blocks[bi] {
            let mut cx = TableCtx {
                tsel: &mut tsel,
                undo: &mut undo,
                selected: &mut selected,
                status: &mut status,
                tab,
                bi,
                ime,
                now,
                keep,
                left: &mut left,
                leave: false,
                show: &mut doc.cell_to_show,
                height: 0.,
                opens: doc.ime_opens,
            };
            removed = table_widget(&mut child, id, t, font, bold_font, zoom, &mut cx);
            (leave, actual) = (cx.leave, cx.height);
        }
        if leave {
            doc.undo_cursor = Some(idx + 1);
            doc.undo_focus = true;
        }
        #[cfg(test)]
        LAST_TABLE_RECT.with(|r| {
            let table = child.min_rect();
            r.set(Some(table.with_max_y(table.top() + actual)))
        });
        // The text reserves the table's real height from the next frame on.
        let key = id.with(("table_h", tab, tid));
        let known = ui.data(|d| d.get_temp::<f32>(key));
        if known.is_none_or(|k| (k - actual).abs() > 0.5) {
            ui.data_mut(|d| d.insert_temp(key, actual));
            ui.ctx().request_repaint();
        }
        if removed {
            delete_key = Some(c);
        }
    }
    doc.undo = undo;
    if here {
        doc.selected_cell = selected;
        doc.tsel = tsel;
    }
    if let Some(s) = left {
        doc.end_writing(s, now);
    }
    if !status.is_empty() {
        doc.status = status;
    }
    if let Some(key) = delete_key {
        let tid = picture_id(key).unwrap_or(0);
        let t = &mut doc.tabs[tab];
        if let Some(i) = t
            .blocks
            .iter()
            .position(|b| matches!(b, Block::Table(x) if x.id == tid))
        {
            if let Block::Table(x) = &t.blocks[i] {
                doc.undo.push(
                    "표 삭제",
                    UndoKind::TableDeleted {
                        tab,
                        bi: i,
                        table: x.clone(),
                        text: t.body.clone(),
                        spans: t.spans.clone(),
                    },
                    now,
                );
            }
        }
        if let Some(index) = t
            .blocks
            .iter()
            .position(|b| matches!(b, Block::Table(x) if x.id == tid))
        {
            t.remove_blocks(&[index]);
        }
        doc.selected_cell = None;
        doc.tsel = None;
        table_removed(doc);
        return true;
    }
    false
}
fn show_blocks(ui: &mut egui::Ui, doc: &mut Document, id: Id) {
    let font = font_id(ui, doc.font_size * doc.zoom, &doc.font_name, false);
    let bold_font = font_id(ui, doc.font_size * doc.zoom, &doc.font_name, true);
    let tab = doc.active;
    let zoom = doc.zoom;
    let (ime, now) = (doc.ime, ui.input(|i| i.time));
    // The common case, a memo without tables, does nothing here.
    if !doc.tabs[tab]
        .blocks
        .iter()
        .any(|b| matches!(b, Block::Table(t) if !t.positioned))
    {
        return;
    }
    let mut remove = None;
    let here = doc.used_in == Some(ui.ctx().viewport_id());
    let mut selected = doc.selected_cell.take_if(|_| here);
    let mut tsel = doc.tsel.take_if(|_| here);
    let mut left = None;
    let mut undo = std::mem::take(&mut doc.undo);
    let mut status = String::new();
    let keep = here && std::mem::take(&mut doc.keep_cells);
    for (bi, block) in doc.tabs[tab].blocks.iter_mut().enumerate() {
        // A positioned table renders inline at its placeholder (see
        // `paint_tables`); only a legacy, never-positioned one still
        // belongs in this always-below-the-text list.
        if let Block::Table(t) = block {
            if !t.positioned {
                ui.add_space(8.);
                let mut cx = TableCtx {
                    tsel: &mut tsel,
                    undo: &mut undo,
                    selected: &mut selected,
                    status: &mut status,
                    tab,
                    bi,
                    ime,
                    now,
                    keep,
                    left: &mut left,
                    leave: false,
                    show: &mut doc.cell_to_show,
                    height: 0.,
                    opens: doc.ime_opens,
                };
                if table_widget(ui, id, t, &font, &bold_font, zoom, &mut cx) {
                    remove = Some(bi);
                }
                doc.undo_focus |= cx.leave;
            }
        }
    }
    doc.undo = undo;
    if here {
        doc.selected_cell = selected;
        doc.tsel = tsel;
    }
    if let Some(s) = left {
        doc.end_writing(s, now);
    }
    if !status.is_empty() {
        doc.status = status;
    }
    if let Some(i) = remove {
        if let Block::Table(x) = doc.tabs[tab].blocks.remove(i) {
            let t = &doc.tabs[tab];
            let entry = UndoKind::TableDeleted {
                tab,
                bi: i,
                table: x,
                text: t.body.clone(),
                spans: t.spans.clone(),
            };
            doc.undo.push("표 삭제", entry, now);
        }
        doc.selected_cell = None;
        doc.tsel = None;
        table_removed(doc);
    }
}
/// The keyboard goes on in the text, where Ctrl+Z brings the table back.
fn table_removed(doc: &mut Document) {
    doc.undo_focus = true;
    doc.status = "표를 삭제했어요 · Ctrl+Z로 되돌리기".into();
}
/// Where each row of a drawn table starts and how high it is.
struct RowGeo {
    /// Top of each row, from the top of the grid.
    y: Vec<f32>,
    h: Vec<f32>,
    total: f32,
}
const ROW_SPACING: f32 = 1.;
/// Below a table that is wider than the memo: its scroll bar has this strip
/// for itself, clear of the border the last row is sized by.
const BAR_ROOM: f32 = 14.;
/// Between the border of a cell and its text.
const CELL_PAD: f32 = 6.;
/// How the bar lies in that strip: faint there, not only under the mouse,
/// and in the ink of the paper, which is bright in the dark look as well.
fn bar_in_strip(ui: &mut egui::Ui) {
    let ink = ui.visuals().text_color();
    let looks = &mut ui.visuals_mut().widgets;
    for look in [&mut looks.inactive, &mut looks.hovered, &mut looks.active] {
        look.fg_stroke.color = ink;
    }
    ui.visuals_mut().extreme_bg_color = ink.gamma_multiply(0.15);
    let bar = &mut ui.spacing_mut().scroll;
    bar.floating = true;
    bar.floating_allocated_width = 0.;
    (bar.bar_width, bar.floating_width) = (8., 4.);
    bar.bar_outer_margin = 2.;
    bar.dormant_handle_opacity = 0.2;
}
/// The left edge of every column, and the width of them all.
fn column_places(widths: &[f32]) -> (Vec<f32>, f32) {
    let mut left = 0.;
    let mut places = Vec::with_capacity(widths.len());
    for w in widths {
        places.push(left);
        left += w + ROW_SPACING;
    }
    (places, left)
}
/// The fonts of a cell: the memo's, in the cell's own size if it has one.
fn cell_fonts(cell: &Cell, font: &FontId, bold_font: &FontId, zoom: f32) -> (FontId, FontId) {
    let own = |f: &FontId| FontId {
        size: cell.size.map_or(f.size, |s| s * zoom),
        family: f.family.clone(),
    };
    (own(font), own(bold_font))
}
/// The text of a cell as it is written `wide`.
fn cell_job(
    cell: &Cell,
    (font, bold_font): (FontId, FontId),
    wide: f32,
    color: Color32,
) -> LayoutJob {
    let mut job = layout(&cell.text, &[], &cell.format, font, bold_font, color);
    job.wrap.max_width = wide;
    // Rows are aligned around the place of the text: see `cell_text`.
    job.halign = cell.align.egui();
    job
}
/// The text of a cell in the box `cr`, and its place there.
fn cell_text(
    ui: &egui::Ui,
    cell: &Cell,
    fonts: (FontId, FontId),
    cr: Rect,
    color: Color32,
) -> (egui::Pos2, std::sync::Arc<egui::Galley>) {
    let wide = (cr.width() - 2. * CELL_PAD).max(8.);
    let galley = ui.fonts(|f| f.layout_job(cell_job(cell, fonts, wide, color)));
    let at = cr.min + Vec2::new(CELL_PAD + wide * cell.align.factor(), CELL_PAD);
    (at, galley)
}
/// Black cell borders (a light gray where the text is light: paper is
/// bright in the dark look as well).
fn cell_line(ui: &egui::Ui) -> Stroke {
    let line = if is_light(ui.visuals().text_color()) {
        Color32::from_gray(200)
    } else {
        Color32::BLACK
    };
    Stroke::new(1.0_f32, line)
}
/// [`table_view`] in the room there is: scrolled sideways if it is wider.
pub fn table_in_place(ui: &mut egui::Ui, id: impl Hash, t: &Table, doc: &Document) {
    let wide = column_places(&t.col_widths).1 > ui.available_width();
    let usual = ui.style().clone();
    bar_in_strip(ui);
    egui::ScrollArea::horizontal().id_salt(id).show(ui, |ui| {
        ui.set_style(usual.clone());
        ui.spacing_mut().item_spacing.y = 0.;
        table_view(ui, t, doc);
        if wide {
            ui.add_space(BAR_ROOM);
        }
    });
    ui.set_style(usual);
}
/// A table that is only looked at, as large as it is in the memo. Its text
/// can be selected.
pub fn table_view(ui: &mut egui::Ui, t: &Table, doc: &Document) {
    let font = font_id(ui, doc.font_size, &doc.font_name, false);
    let bold_font = font_id(ui, doc.font_size, &doc.font_name, true);
    let widths = &t.col_widths;
    let (col_x, wide) = column_places(widths);
    let geo = row_geometry(ui, t, &font, &bold_font, widths, 1.);
    let size = Vec2::new(wide, geo.total).max(Vec2::splat(1.));
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let line = cell_line(ui);
    for (r, row) in t.cells.iter().enumerate() {
        for (c, cell) in row.iter().enumerate() {
            if cell.covered {
                continue;
            }
            let place = crate::table_edit::span_rect(t, r, c);
            let cr = cell_box(rect.min, &col_x, widths, &geo, place);
            if !ui.is_rect_visible(cr) {
                continue;
            }
            let (fill, color) = cell_colors(cell, ui.visuals().text_color());
            if let Some(fill) = fill {
                ui.painter().rect_filled(cr, 0., fill);
            }
            ui.painter()
                .rect_stroke(cr, 0., line, egui::StrokeKind::Inside);
            if cell.text.is_empty() {
                continue;
            }
            let inside = cr.shrink(CELL_PAD);
            let builder = egui::UiBuilder::new()
                .id_salt((r, c))
                .max_rect(inside)
                .layout(egui::Layout::top_down(cell.align.egui()));
            let mut cell_ui = ui.new_child(builder);
            cell_ui.set_clip_rect(cr.shrink(1.).intersect(ui.clip_rect()));
            let fonts = cell_fonts(cell, &font, &bold_font, 1.);
            links::label(
                &mut cell_ui,
                cell_job(cell, fonts, inside.width().max(8.), color),
            );
        }
    }
}
/// Row heights: a row the user resized keeps that height; any other is as
/// high as its tallest cell needs (a cell with line breaks or long wrapped
/// text), never less than the table's row height. A merged cell that needs
/// more than its rows give adds the difference to its last row.
#[allow(clippy::too_many_arguments)]
fn row_geometry(
    ui: &egui::Ui,
    t: &Table,
    font: &FontId,
    bold_font: &FontId,
    widths: &[f32],
    zoom: f32,
) -> RowGeo {
    let nr = t.cells.len();
    let min_h = t.row_height * zoom;
    let mut need = vec![min_h; nr];
    let mut spans: Vec<(usize, usize, f32)> = vec![];
    let color = ui.visuals().text_color();
    let one_line = |f: &FontId| ui.fonts(|x| x.row_height(f)) + 2. * CELL_PAD;
    // A row grows for the memo's own letters only when it would cut them.
    let usual = Some(one_line(font)).filter(|h| h - CELL_PAD + 1. > min_h);
    for (r, row) in t.cells.iter().enumerate() {
        for (c, cell) in row.iter().enumerate() {
            if cell.covered || cell.text.is_empty() && cell.size.is_none() {
                continue;
            }
            let cs = cell.col_span.max(1).min(row.len() - c);
            let w: f32 = widths[c..c + cs].iter().sum::<f32>() + ROW_SPACING * (cs as f32 - 1.);
            let avail = (w - 2. * CELL_PAD).max(8.);
            let fonts = cell_fonts(cell, font, bold_font, zoom);
            // Only a cell that can need a second line is laid out.
            let may_wrap = cell.text.contains('\n')
                || cell.text.chars().count() as f32 * fonts.0.size * 0.5 > avail;
            let h = if may_wrap {
                let job = cell_job(cell, fonts, avail, color);
                ui.fonts(|f| f.layout_job(job)).size().y + 2. * CELL_PAD
            } else if cell.size.is_some() {
                one_line(&fonts.0)
            } else {
                usual.unwrap_or(min_h)
            };
            let rs = cell.row_span.max(1).min(nr - r);
            if rs == 1 {
                need[r] = need[r].max(h);
            } else {
                spans.push((r, rs, h));
            }
        }
    }
    let mut h: Vec<f32> = (0..nr)
        .map(|r| match t.row_manual.get(r) {
            Some(m) if *m > 0. => m * zoom,
            _ => need[r],
        })
        .collect();
    for (r, rs, need_h) in spans {
        let have: f32 = h[r..r + rs].iter().sum::<f32>() + ROW_SPACING * (rs as f32 - 1.);
        let last = r + rs - 1;
        if need_h > have && t.row_manual.get(last).is_none_or(|m| *m <= 0.) {
            h[last] += need_h - have;
        }
    }
    let mut y = Vec::with_capacity(nr);
    let mut top = 0.;
    for &hh in &h {
        y.push(top);
        top += hh + ROW_SPACING;
    }
    RowGeo { y, h, total: top }
}
fn cell_box(
    origin: egui::Pos2,
    col_x: &[f32],
    widths: &[f32],
    geo: &RowGeo,
    rg: crate::table_edit::Rng,
) -> Rect {
    // A paste can make the table larger in the middle of a frame: what is
    // new has a place from the next one on.
    let (row, col) = (geo.y.len() - 1, widths.len() - 1);
    let (r0, c0, r1, c1) = (rg.0.min(row), rg.1.min(col), rg.2.min(row), rg.3.min(col));
    Rect::from_min_max(
        origin + Vec2::new(col_x[c0], geo.y[r0]),
        origin + Vec2::new(col_x[c1] + widths[c1], geo.y[r1] + geo.h[r1]),
    )
}
/// The commands for rows, columns and merges, in the menu of a right click
/// and behind the last button of the bar.
fn cells_menu(ui: &mut egui::Ui, t: &Table, s: &TSel) -> Option<TAct> {
    use crate::icons::Icon;
    let g = s.range(t);
    let first = crate::table_edit::span_rect(t, g.0, g.1);
    let (several, merged) = (first != g, first != (g.0, g.1, g.0, g.1));
    let mut act = None;
    for group in [
        &[
            (Icon::RowAbove, "위에 행 추가", TAct::RowAbove, true),
            (Icon::RowBelow, "아래에 행 추가", TAct::RowBelow, true),
            (Icon::ColLeft, "왼쪽에 열 추가", TAct::ColLeft, true),
            (Icon::ColRight, "오른쪽에 열 추가", TAct::ColRight, true),
        ][..],
        &[
            (Icon::RowDelete, "선택한 행 삭제", TAct::DelRows, true),
            (Icon::ColDelete, "선택한 열 삭제", TAct::DelCols, true),
        ],
        &[
            (Icon::CellsMerge, "선택한 셀 병합", TAct::Merge, several),
            (Icon::CellsSplit, "병합 해제", TAct::Unmerge, merged),
        ],
        &[
            (Icon::ColsEqual, "열 너비 일정하게", TAct::EqualCols, true),
            (Icon::RowsEqual, "행 높이 일정하게", TAct::EqualRows, true),
        ],
    ] {
        if act.is_none() && group[0].2 != TAct::RowAbove {
            ui.separator();
        }
        for &(icon, label, a, on) in group {
            let item = |ui: &mut egui::Ui| crate::icons::menu_item(ui, icon, label, None);
            if ui.add_enabled_ui(on, item).inner.clicked() {
                act = Some(a);
            }
        }
    }
    act
}
fn grid_cell(
    t: &Table,
    origin: egui::Pos2,
    col_x: &[f32],
    geo: &RowGeo,
    p: egui::Pos2,
) -> Option<(usize, usize)> {
    let (x, y) = (p.x - origin.x, p.y - origin.y);
    if x < 0. || y < 0. {
        return None;
    }
    let r = geo.y.partition_point(|&top| top <= y).checked_sub(1)?;
    let c = col_x.iter().rposition(|&cx| cx <= x)?;
    (r < t.cells.len() && c < t.cells[0].len()).then(|| crate::table_edit::owner_of(t, r, c))
}
/// The table as it was before a new look: a cell being written in goes back
/// to its text before that, which is a step of its own once it ends.
fn before_look(t: &Table, typing: Option<&TSel>, (tab, bi): (usize, usize)) -> UndoKind {
    let mut table = t.clone();
    if let Some(s) = typing {
        table.cells[s.head.0][s.head.1].text.clone_from(&s.orig);
    }
    UndoKind::Table { tab, bi, table }
}
/// Ends editing; the change becomes one undo step.
fn tbl_commit(t: &Table, s: &mut TSel, cx: &mut TableCtx) {
    tbl_end(t, s, cx.undo, cx.now);
}
fn tbl_end(t: &Table, s: &mut TSel, undo: &mut UndoStack, now: f64) {
    if !s.editing {
        return;
    }
    s.editing = false;
    let (r, c) = s.head;
    let orig = std::mem::take(&mut s.orig);
    let cell = t.cells.get(r).and_then(|row| row.get(c));
    if cell.is_some_and(|cell| cell.text != orig) {
        let mut snap = t.clone();
        snap.cells[r][c].text = orig;
        let kind = UndoKind::Table {
            tab: s.tab,
            bi: s.bi,
            table: snap,
        };
        undo.push("셀 편집", kind, now);
    }
}
fn tbl_cancel(t: &mut Table, s: &mut TSel) {
    if s.editing {
        let (r, c) = s.head;
        t.cells[r][c].text = std::mem::take(&mut s.orig);
        s.editing = false;
    }
}
fn tbl_begin_edit(t: &mut Table, s: &mut TSel, replace: bool, ctx: &egui::Context, edit_id: Id) {
    let (r, c) = s.head;
    s.editing = true;
    s.age = 0;
    s.orig = t.cells[r][c].text.clone();
    if replace {
        t.cells[r][c].text.clear();
    }
    let mut st = egui::TextEdit::load_state(ctx, edit_id).unwrap_or_default();
    // Its history is of what was written here before: maybe another cell.
    st.clear_undoer();
    let end = t.cells[r][c].text.chars().count();
    st.cursor
        .set_char_range(Some(CCursorRange::one(CCursor::new(end))));
    st.store(ctx, edit_id);
    give_keys(ctx, edit_id);
}
/// Copies cells as a table and as text, or (`text_only`) as nothing but tab
/// separated text. Returns whether they are on the clipboard: only then may
/// a cut empty them.
fn copy_range(
    t: &Table,
    rng: crate::table_edit::Rng,
    text_only: bool,
    status: &mut String,
) -> bool {
    let html = (!text_only).then(|| crate::table_edit::range_html(t, rng));
    let text = crate::table_edit::range_tsv(t, rng);
    let copied = put_on_clipboard(html, text);
    let done = copied.is_ok();
    *status = match copied {
        Ok(()) if text_only => "표를 텍스트로 복사했어요".into(),
        Ok(()) => "표를 복사했어요".into(),
        Err(e) => format!("복사하지 못했어요: {e}"),
    };
    done
}
pub(crate) fn put_on_clipboard(html: Option<String>, text: String) -> Result<(), arboard::Error> {
    #[cfg(test)]
    {
        tests::CLIPBOARD_HTML.with(|h| *h.borrow_mut() = html);
        tests::CLIPBOARD_TEXT.with(|t| *t.borrow_mut() = Some(text));
        Ok(())
    }
    #[cfg(not(test))]
    crate::clipboard_copy::Clipboard::new().and_then(|mut c| match html {
        Some(html) => c.set_html(html, Some(text)),
        None => c.set_text(text),
    })
}
/// The `<table>` on the clipboard. The whole CF_HTML is read (its style
/// block holds the fill, text color and alignment Excel puts in classes);
/// the fragment arboard hands over has no style block.
fn clipboard_html_table() -> Option<Table> {
    clipboard_html_source().and_then(|h| Table::from_html(&h))
}
/// The clipboard's HTML: the whole CF_HTML when it can be read, else the
/// fragment arboard hands over.
fn clipboard_html_source() -> Option<String> {
    #[cfg(test)]
    return tests::CLIPBOARD_HTML.with(|h| h.borrow().clone());
    #[cfg(not(test))]
    crate::clipboard_html::read().or_else(|| {
        crate::clipboard_copy::Clipboard::new()
            .ok()
            .and_then(|mut c| c.get().html().ok())
    })
}
/// '표 붙여넣기' in 설정 › 일반: on, a copied table is pasted as tab
/// separated text instead of a table.
#[cfg(not(test))]
static PASTE_TABLES_AS_TEXT: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
#[cfg(test)]
thread_local! {
    // Tests run in parallel: each keeps its own choice.
    static PASTE_TABLES_AS_TEXT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
pub fn set_paste_tables_as_text(on: bool) {
    #[cfg(not(test))]
    PASTE_TABLES_AS_TEXT.store(on, std::sync::atomic::Ordering::Relaxed);
    #[cfg(test)]
    PASTE_TABLES_AS_TEXT.with(|c| c.set(on));
}
fn paste_tables_as_text() -> bool {
    #[cfg(not(test))]
    return PASTE_TABLES_AS_TEXT.load(std::sync::atomic::Ordering::Relaxed);
    #[cfg(test)]
    PASTE_TABLES_AS_TEXT.with(|c| c.get())
}
/// Cells keep the keys that would move the keyboard to another field.
const CELL_KEYS: egui::EventFilter = egui::EventFilter {
    tab: true,
    horizontal_arrows: true,
    vertical_arrows: true,
    escape: true,
};
/// The keyboard is on its way from the title of a memo into its text.
#[derive(Clone)]
struct FromTitle {
    window: egui::ViewportId,
    /// The pass in which the key was pressed.
    pass: u64,
    /// What was typed behind it in the same frame.
    keys: Vec<egui::Event>,
}
/// Enter and Tab lead from the title of a memo into its text. To be called
/// before the title, the field `title`, is drawn.
///
/// The text takes the keyboard with the next frame: in this one it would get
/// what the title still takes, the end of a syllable, once more. Until then
/// the title keeps it, and with it the input method on: somebody who types on
/// at once found Latin letters in the text, or nothing of it.
pub(crate) fn leave_title(ui: &egui::Ui, title: Id, doc: &mut Document) {
    use egui::Event;
    if !ui.memory(|m| m.has_focus(title)) {
        return;
    }
    let leads = |e: &Event| match e {
        Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } => matches!(key, Key::Enter | Key::Tab) && modifiers.is_none(),
        _ => false,
    };
    let typed = |e: &Event| match e {
        Event::Key { pressed, .. } => *pressed,
        Event::Text(_) | Event::Ime(_) | Event::Paste(_) | Event::Copy | Event::Cut => true,
        _ => false,
    };
    let keys = ui.input_mut(|i| {
        let at = i.events.iter().position(leads)?;
        let behind = i.events.split_off(at).into_iter().skip(1);
        let (keys, others): (Vec<_>, Vec<_>) = behind.partition(typed);
        i.events.extend(others);
        Some(keys)
    });
    if let Some(keys) = keys {
        doc.from_title = Some(FromTitle {
            window: ui.ctx().viewport_id(),
            pass: ui.ctx().cumulative_pass_nr(),
            keys,
        });
        ui.ctx().request_repaint();
    }
}
/// The input method stays on for what is typed next, near `rect`.
fn keep_ime(ctx: &egui::Context, rect: Rect) {
    let cursor_rect = Rect::from_min_size(rect.min, Vec2::new(1., rect.height()));
    let ime = egui::output::IMEOutput { rect, cursor_rect };
    ctx.output_mut(|o| {
        o.ime.get_or_insert(ime);
    });
}
/// The keyboard goes to the selected cells, or to the field of one.
fn give_keys(ctx: &egui::Context, id: Id) {
    ctx.memory_mut(|m| m.request_focus_with(id, CELL_KEYS));
}
/// What takes the keys: the text, the selected cells, or the field of one.
#[derive(Clone, Copy, PartialEq)]
enum Taker {
    Text,
    Cells,
    Field,
}
/// Keys that wait for the next frame, and the pass they were put aside in.
type HeldKeys = (u64, Vec<egui::Event>);
/// The keys that are taken in this frame. The IME hands over a syllable
/// together with the key that ends it, and after a frame that took long
/// several come at once: letters and the key that ends writing, a move and
/// what is typed next. Taken together, letters were lost or went into
/// another cell, and a date took the place of the syllable before it. So
/// they are taken in their order, letters or one other key a frame, and the
/// rest waits.
///
/// True when the letter of an IME comes to a selected cell, which opens it.
/// Its field takes nothing of the IME in its first frame: that waits too.
fn keys_in_order(ui: &egui::Ui, id: Id, to: Taker) -> bool {
    use crate::keys::{is, Action};
    use egui::{Event, ImeEvent};
    let writing = to == Taker::Field;
    let enter = |e: &Event| {
        matches!(
            e,
            Event::Key {
                key: Key::Enter,
                ..
            }
        )
    };
    let other = |e: &Event| match e {
        // The editor acts on these itself, before the text takes its letters
        // (on Enter after that: a list goes on).
        Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } if to == Taker::Text => {
            use Action::{Bold, Date, DateTime, Italic, Underline};
            let own = [Bold, Italic, Underline, Date, DateTime];
            matches!(key, Key::Enter | Key::Tab | Key::Paste)
                || modifiers.ctrl && matches!(key, Key::Z | Key::Y)
                || own.into_iter().any(|a| is(e, a))
        }
        Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } => match key {
            Key::Enter | Key::Tab | Key::Escape => true,
            Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight => !writing,
            Key::F2 | Key::Delete | Key::Backspace => !writing,
            _ => modifiers.ctrl || modifiers.command || modifiers.alt,
        },
        Event::Copy | Event::Cut => to == Taker::Cells,
        Event::Paste(_) => !writing,
        _ => false,
    };
    // Also what moves the caret and deletes is for the field.
    let letter = |e: &Event| match e {
        Event::Text(text) => !text.chars().all(char::is_control),
        Event::Ime(_) => true,
        Event::Key { pressed: true, .. } | Event::Paste(_) | Event::Cut => {
            to != Taker::Cells && !other(e)
        }
        _ => false,
    };
    let (opens, held) = ui.input_mut(|i| {
        let events = &mut i.events;
        let Some(first) = events.iter().position(|e| letter(e) || other(e)) else {
            return (false, vec![]);
        };
        // What follows the other key may be for another cell: all of it.
        let mut cut = match events.iter().skip(first).position(other) {
            Some(0) => first + 1,
            // It ends a line of the text that is written in this frame.
            Some(k) if to == Taker::Text && enter(&events[first + k]) => first + k + 1,
            Some(k) => first + k,
            None => events.len(),
        };
        let opens = to == Taker::Cells
            && events[first..cut].iter().any(|e| match e {
                Event::Ime(ImeEvent::Preedit(text)) => !text.is_empty(),
                Event::Ime(ImeEvent::Commit(_)) => true,
                _ => false,
            });
        if opens {
            cut = first;
        }
        let mut rest = events.split_off(cut);
        // A key held down counts once a frame, or it would go on for a while
        // after it was let go.
        rest.retain(|e| !(other(e) && matches!(e, Event::Key { repeat: true, .. })));
        let key = |e: &Event| match e {
            Event::Key { pressed, .. } => *pressed,
            Event::Copy | Event::Cut | Event::Paste(_) | Event::Text(_) | Event::Ime(_) => true,
            _ => false,
        };
        let (held, now): (Vec<_>, Vec<_>) = rest.into_iter().partition(key);
        events.extend(now);
        (opens, held)
    });
    if !held.is_empty() {
        let pass = ui.ctx().cumulative_pass_nr();
        ui.data_mut(|d| d.insert_temp::<HeldKeys>(id.with("held_keys"), (pass, held)));
        ui.ctx().request_repaint();
    }
    opens
}
/// Puts the keys that waited before those of this frame.
fn take_held_keys(ui: &egui::Ui, id: Id) {
    let held = ui.data_mut(|d| d.remove_temp::<HeldKeys>(id.with("held_keys")));
    let pass = ui.ctx().cumulative_pass_nr();
    // Not those of a memo that was closed meanwhile.
    if let Some((_, mut keys)) = held.filter(|(at, _)| pass.saturating_sub(*at) <= 5) {
        ui.input_mut(|i| {
            keys.append(&mut i.events);
            i.events = keys;
        });
    }
}
/// Puts pasted text and tables in place of `range`, in order, and returns
/// the cursor after them. Each table is one undo step; undoing the first
/// brings back the text as it was before the paste.
fn insert_pieces(
    doc: &mut Document,
    range: Range<usize>,
    pieces: Vec<crate::table_edit::Piece>,
    before: &str,
    spans_before: &[Span],
    now: f64,
) -> usize {
    use crate::table_edit::Piece;
    let active = doc.active;
    let mut at = range.start;
    replace_chars(&mut doc.tabs[active].body, range, "");
    let (mut first, mut after_table) = (true, false);
    for piece in pieces {
        match piece {
            Piece::Text(t) => {
                // Symbol fonts have letters of their own where pictures and
                // tables have their places.
                let t = strip_pictures(&t);
                replace_chars(&mut doc.tabs[active].body, at..at, &t);
                at += t.chars().count();
                after_table = false;
            }
            Piece::Table(table) => {
                if after_table {
                    replace_chars(&mut doc.tabs[active].body, at..at, "\n");
                    at += 1;
                }
                let text = if first {
                    before.to_owned()
                } else {
                    doc.tabs[active].body.clone()
                };
                at = doc.tabs[active].insert_table(at..at, table);
                if let Some(Block::Table(t)) = doc.tabs[active].blocks.last() {
                    let entry = UndoKind::TableInserted {
                        tab: active,
                        id: t.id,
                        text,
                        spans: spans_before.to_vec(),
                    };
                    doc.undo.push("표 붙여넣기", entry, now);
                }
                first = false;
                after_table = true;
            }
        }
    }
    at
}
/// What a paste puts into a table: the clipboard's `<table>` markup when
/// there is one, else (true: it has no looks) the text split with Excel's
/// quoting.
/// What to say once `src`, made of `text`, was pasted into a table: that has
/// its limits.
fn pasted_note(src: &Table, text: &str, area: crate::table_edit::Rng) -> String {
    use crate::table_edit as te;
    let fits = area.2 + 1 == area.0 + te::rows(src) && area.3 + 1 == area.1 + te::cols(src);
    if fits && !te::cut_off(src, text) {
        "표에 붙여넣었어요".into()
    } else {
        let (rows, cols) = (te::MAX_ROWS, te::MAX_COLS);
        format!("표는 {rows}줄 {cols}칸까지예요 · 넘는 칸은 붙이지 않았어요")
    }
}
fn clipboard_table(event_text: Option<&str>) -> Option<(Table, bool)> {
    if let Some(table) = clipboard_html_table() {
        return Some((table, false));
    }
    #[cfg(test)]
    let on_clipboard = || tests::CLIPBOARD_TEXT.with(|t| t.borrow().clone());
    #[cfg(not(test))]
    let on_clipboard = || {
        crate::clipboard_copy::Clipboard::new()
            .ok()
            .and_then(|mut c| c.get_text().ok())
    };
    let text = event_text.map(str::to_owned).or_else(on_clipboard)?;
    (!text.is_empty() && text.len() < 4 * 1024 * 1024).then(|| {
        let grid = crate::table_edit::parse_tsv(&text);
        (crate::table_edit::table_from_grid(grid), true)
    })
}
/// Renders one table. Cells are painted as text; a click selects, dragging
/// selects a range, double-click / typing / F2 edits (only then is a
/// TextEdit created, for that one cell). A merged cell is drawn at the size
/// of every column/row it covers. Returns true when "표 삭제" was chosen.
#[allow(clippy::too_many_arguments, clippy::needless_range_loop)]
fn table_widget(
    ui: &mut egui::Ui,
    id: Id,
    t: &mut Table,
    font: &FontId,
    bold_font: &FontId,
    zoom: f32,
    cx: &mut TableCtx,
) -> bool {
    use crate::table_edit as te;
    let (tab, bi) = (cx.tab, cx.bi);
    let mut sel: Option<TSel> = cx.tsel.take_if(|s| s.tab == tab && s.bi == bi);
    let (nr, nc) = (te::rows(t), te::cols(t));
    if let Some(s) = &mut sel {
        s.anchor = te::owner_of(t, s.anchor.0.min(nr - 1), s.anchor.1.min(nc - 1));
        s.head = te::owner_of(t, s.head.0.min(nr - 1), s.head.1.min(nc - 1));
    }
    let widths: Vec<f32> = t.col_widths.iter().map(|w| w * zoom).collect();
    let (col_x, total_w) = column_places(&widths);
    t.fit_rows();
    let geo = row_geometry(ui, t, font, bold_font, &widths, zoom);
    let total_h = geo.total;
    let gid = id.with(("table_grid", tab, bi));
    let edit_id = |r: usize, c: usize| id.with(("table_cell", tab, bi, r, c));
    let mut act: Option<TAct> = None;
    let accent = crate::ui::accent(ui);
    cx.height = total_h.max(1.);
    let mut view = ui.clip_rect();
    let mut origin = ui.cursor().min;
    let margin = origin.x;
    // The strip for its scroll bar. While the table goes on below what is
    // seen, egui keeps the bar in view: it lies on the cells there, unless
    // only the first of them are seen.
    let wide = total_w > ui.available_width();
    let strip = if wide { BAR_ROOM } else { 0. };
    let foot = origin.y + cx.height + strip;
    let below = foot > view.bottom();
    let with_bar = wide && (!below || view.bottom() - origin.y > 3. * BAR_ROOM);
    let scroll_bar = if with_bar {
        let end = foot.min(view.bottom());
        Rect::from_x_y_ranges(view.x_range(), end - 10.0..=end)
    } else {
        Rect::NOTHING
    };
    let on_scroll_bar = ui.input(|i| {
        let mouse = i.pointer.interact_pos();
        i.pointer.any_pressed() && mouse.is_some_and(|p| scroll_bar.contains(p))
    });
    // Used the bar, a tool of the memo, or scrolled the table: the cells keep
    // the keyboard.
    let keep = sel.is_some() && (cx.keep || on_scroll_bar || table_bar::pressed(ui.ctx(), gid));
    let usual = ui.style().clone();
    bar_in_strip(ui);
    if below {
        // It would not grow under the mouse there.
        ui.spacing_mut().scroll.floating_width = 8.;
    }
    egui::ScrollArea::horizontal()
        .id_salt(id.with(("table_scroll", tab, bi)))
        .drag_to_scroll(false)
        .scroll_bar_visibility(if with_bar {
            egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded
        } else {
            egui::scroll_area::ScrollBarVisibility::AlwaysHidden
        })
        .show(ui, |ui| {
            ui.set_style(usual.clone());
            let size = Vec2::new(total_w.max(1.), cx.height);
            let (rect, _) = ui.allocate_exact_size(size + Vec2::new(0., strip), Sense::hover());
            let rect = Rect::from_min_size(rect.min, size);
            if wide {
                // What misses the bar in it is not for the text below.
                let strip = Rect::from_x_y_ranges(ui.clip_rect().x_range(), rect.bottom()..=foot);
                ui.interact(strip, gid.with("strip"), Sense::click_and_drag());
            }
            let resp = ui.interact(rect, gid, Sense::click_and_drag());
            origin = rect.min;
            #[cfg(test)]
            {
                TABLE_LEFT.with(|l| l.set(origin.x));
                TABLE_VIEW.with(|v| v.set(view));
            }
            let head_box = |t: &Table, s: &TSel| {
                let place = te::span_rect(t, s.head.0, s.head.1);
                cell_box(rect.min, &col_x, &widths, &geo, place)
            };
            let ctx = ui.ctx().clone();
            if keep && sel.as_ref().is_some_and(|s| !s.editing) {
                give_keys(&ctx, gid);
            }
            let layer = ui.layer_id();
            // Row borders: drag to set a row's height (kept as set, whatever the
            // content), double-click to let it follow its content again.
            let mut edge_pressed = false;
            #[cfg(test)]
            ROW_EDGES.with(|e| {
                *e.borrow_mut() = (0..nr).map(|r| origin.y + geo.y[r] + geo.h[r]).collect()
            });
            let row_key = gid.with("row_resize");
            type RowResize = (usize, f32, f32, std::sync::Arc<Table>);
            let pointer = ui.input(|i| i.pointer.clone());
            for r in 0..nr {
                let edge = origin.y + geo.y[r] + geo.h[r];
                let handle = Rect::from_min_max(
                    egui::pos2(rect.left(), edge - 2.5),
                    egui::pos2(rect.right(), edge + 3.5),
                )
                .intersect(ui.clip_rect());
                let hit_pos = if pointer.primary_pressed() {
                    pointer.press_origin()
                } else {
                    pointer.interact_pos()
                };
                let over = hit_pos.is_some_and(|p| {
                    handle.contains(p)
                        && !scroll_bar.contains(p)
                        && ctx.layer_id_at(p) == Some(layer)
                });
                let response = ui
                    .interact(handle, gid.with(("row_edge", r)), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::ResizeVertical)
                    .on_hover_text("드래그해서 행 높이 조절 · 더블클릭으로 내용에 맞춤");
                if over && pointer.primary_pressed() {
                    edge_pressed = true;
                    if let Some(s) = sel.as_mut() {
                        tbl_commit(t, s, cx);
                    }
                    ctx.data_mut(|d| {
                        d.insert_temp(
                            row_key,
                            (
                                r,
                                pointer.press_origin().unwrap().y,
                                geo.h[r] / zoom,
                                std::sync::Arc::new(t.clone()),
                            ),
                        )
                    });
                    sel = Some(TSel::at(tab, bi, (r, 0)));
                    give_keys(&ctx, gid);
                }
                if response.double_clicked() && t.row_manual[r] > 0. {
                    ctx.data_mut(|d| d.remove::<RowResize>(row_key));
                    let before = t.clone();
                    t.row_manual[r] = 0.;
                    cx.undo.push(
                        "행 높이",
                        UndoKind::Table {
                            tab,
                            bi,
                            table: before,
                        },
                        cx.now,
                    );
                }
            }
            // Not once the row went away while it was dragged.
            let row = (ctx.data(|d| d.get_temp::<RowResize>(row_key)))
                .filter(|(r, ..)| *r < t.row_manual.len());
            if let Some((r, start, height, before)) = row {
                if let Some(pos) = pointer.interact_pos() {
                    if pos.y != start {
                        t.row_manual[r] = (height + (pos.y - start) / zoom).clamp(14., 800.);
                    }
                }
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
                if !pointer.primary_down() {
                    ctx.data_mut(|d| d.remove::<RowResize>(row_key));
                    if before.row_manual != t.row_manual {
                        cx.undo.push(
                            "행 높이",
                            UndoKind::Table {
                                tab,
                                bi,
                                table: (*before).clone(),
                            },
                            cx.now,
                        );
                    }
                }
            }
            let resize_key = gid.with("column_resize");
            type ColumnResize = (usize, f32, std::sync::Arc<Table>);
            let pointer = ui.input(|i| i.pointer.clone());
            for c in 0..nc {
                let edge = origin.x + col_x[c] + widths[c];
                let handle = Rect::from_min_max(
                    egui::pos2(edge - 3., rect.top()),
                    egui::pos2(edge + 3., rect.bottom()),
                )
                .intersect(ui.clip_rect());
                let hit_pos = if pointer.primary_pressed() {
                    pointer.press_origin()
                } else {
                    pointer.interact_pos()
                };
                let over = hit_pos.is_some_and(|p| {
                    handle.contains(p)
                        && !scroll_bar.contains(p)
                        && ctx.layer_id_at(p) == Some(layer)
                });
                if over {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                }
                if over && pointer.primary_pressed() {
                    edge_pressed = true;
                    if let Some(s) = sel.as_mut() {
                        tbl_commit(t, s, cx);
                    }
                    let start = pointer.press_origin().unwrap().x;
                    ctx.data_mut(|d| {
                        d.insert_temp(resize_key, (c, start, std::sync::Arc::new(t.clone())))
                    });
                    sel = Some(TSel::at(tab, bi, (0, c)));
                    give_keys(&ctx, gid);
                    break;
                }
            }
            let column = (ctx.data(|d| d.get_temp::<ColumnResize>(resize_key)))
                .filter(|(c, ..)| *c < t.col_widths.len());
            if let Some((c, start, before)) = column {
                if let Some(pos) = pointer.interact_pos() {
                    t.col_widths[c] =
                        (before.col_widths[c] + (pos.x - start) / zoom).clamp(24., 2000.);
                }
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                if !pointer.primary_down() {
                    ctx.data_mut(|d| d.remove::<ColumnResize>(resize_key));
                    if before.col_widths != t.col_widths {
                        cx.undo.push(
                            "열 너비",
                            UndoKind::Table {
                                tab,
                                bi,
                                table: (*before).clone(),
                            },
                            cx.now,
                        );
                    }
                }
            }
            let (pressed, down, pos, mods) = ui.input(|i| {
                (
                    i.pointer.primary_pressed(),
                    i.pointer.primary_down(),
                    i.pointer.interact_pos(),
                    i.modifiers,
                )
            });
            // A web address in a cell, as in the text.
            let link_at = |ui: &egui::Ui, t: &Table, (r, c): (usize, usize), p: egui::Pos2| {
                let place = te::span_rect(t, r, c);
                let cr = cell_box(origin, &col_x, &widths, &geo, place);
                let cell = &t.cells[r][c];
                let fonts = cell_fonts(cell, font, bold_font, zoom);
                let (at, galley) = cell_text(ui, cell, fonts, cr, Color32::BLACK);
                links::under(&galley, p - at)
            };
            if mods.command && resp.hovered() {
                let over = pos.and_then(|p| {
                    let cell = grid_cell(t, origin, &col_x, &geo, p)?;
                    link_at(ui, t, cell, p)
                });
                if over.is_some() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
            }
            // ---- mouse: select, extend, drag a range
            if pressed && !edge_pressed {
                if let Some(p) = pos.filter(|p| {
                    rect.contains(*p)
                        && ui.clip_rect().contains(*p)
                        && !scroll_bar.contains(*p)
                        && ctx.layer_id_at(*p) == Some(layer)
                }) {
                    let editing_box = sel.as_ref().filter(|s| s.editing).map(|s| {
                        cell_box(
                            origin,
                            &col_x,
                            &widths,
                            &geo,
                            te::span_rect(t, s.head.0, s.head.1),
                        )
                    });
                    if !editing_box.is_some_and(|b| b.contains(p)) {
                        if let Some(cell) = grid_cell(t, origin, &col_x, &geo, p) {
                            if let Some(url) = link_at(ui, t, cell, p).filter(|_| mods.command) {
                                ctx.open_url(egui::OpenUrl::new_tab(url));
                            }
                            if let Some(s) = sel.as_mut() {
                                tbl_commit(t, s, cx);
                            }
                            match sel.as_mut() {
                                Some(s) if mods.shift => s.head = cell,
                                _ => sel = Some(TSel::at(tab, bi, cell)),
                            }
                            if let Some(s) = sel.as_mut() {
                                s.drag = true;
                            }
                            // What was typed before the click in a frame that
                            // took long is not for this cell.
                            ui.input_mut(|i| {
                                let press = |e: &egui::Event| {
                                    matches!(e, egui::Event::PointerButton { pressed: true, .. })
                                };
                                let at = i.events.iter().rposition(press).unwrap_or(0);
                                i.events.drain(..at);
                            });
                            give_keys(&ctx, gid);
                        }
                    }
                }
            }
            if let Some(s) = sel.as_mut().filter(|s| s.drag) {
                if down {
                    if let Some(p) = pos {
                        let p = egui::Pos2::new(
                            p.x.clamp(rect.min.x + 0.5, rect.max.x - 0.5),
                            p.y.clamp(rect.min.y + 0.5, rect.max.y - 0.5),
                        );
                        if let Some(cell) = grid_cell(t, origin, &col_x, &geo, p) {
                            s.head = cell;
                        }
                    }
                } else {
                    s.drag = false;
                }
            }
            if resp.double_clicked() {
                if let Some(s) = sel.as_mut().filter(|s| !s.editing) {
                    s.drag = false;
                    tbl_begin_edit(t, s, false, &ctx, edit_id(s.head.0, s.head.1));
                }
            }
            if resp.secondary_clicked() {
                if let Some(cell) = resp
                    .interact_pointer_pos()
                    .and_then(|p| grid_cell(t, origin, &col_x, &geo, p))
                {
                    let mouse = resp.interact_pointer_pos().expect("a click");
                    links::offer(ui, gid, link_at(ui, t, cell, mouse));
                    let inside = sel.as_ref().is_some_and(|s| {
                        let g = s.range(t);
                        cell.0 >= g.0 && cell.0 <= g.2 && cell.1 >= g.1 && cell.1 <= g.3
                    });
                    if !inside {
                        if let Some(s) = sel.as_mut() {
                            tbl_commit(t, s, cx);
                        }
                        sel = Some(TSel::at(tab, bi, cell));
                    }
                    give_keys(&ctx, gid);
                }
            }
            // ---- keyboard on the selection (no cell being edited)
            let grid_focus = ctx.memory(|m| m.has_focus(gid));
            if grid_focus {
                ctx.memory_mut(|m| m.set_focus_lock_filter(gid, CELL_KEYS));
            }
            let typing = sel.as_ref().is_some_and(|s| {
                s.editing && ctx.memory(|m| m.has_focus(edit_id(s.head.0, s.head.1)))
            });
            if (grid_focus || typing) && !cx.ime {
                use crate::keys::{consume, Action};
                for (action, kind) in [
                    (Action::Bold, 0),
                    (Action::Italic, 1),
                    (Action::Underline, 2),
                ] {
                    if let Some(s) = &sel {
                        if ui.input_mut(|i| consume(i, action)) {
                            let now = Looks::of(t, s.range(t));
                            act = Some(TAct::Look(Look::toggle(kind, &now), false));
                        }
                    }
                }
            }
            let selecting = grid_focus && sel.as_ref().is_some_and(|s| !s.editing);
            let opened = selecting && cx.opens;
            let from = sel.as_ref().map(|s| s.head);
            if let Some(s) = sel.as_mut().filter(|_| opened) {
                tbl_begin_edit(t, s, true, &ctx, edit_id(s.head.0, s.head.1));
            }
            let keys_on = selecting && !opened && !cx.ime;
            if keys_on {
                let take = |m: Modifiers, k: Key| ui.input_mut(|i| i.consume_key(m, k));
                let s = sel.as_mut().expect("checked above");
                if take(Modifiers::CTRL, Key::A) {
                    s.anchor = (0, 0);
                    s.head = (nr - 1, nc - 1);
                }
                for (key, dir) in [
                    (Key::ArrowUp, 0u8),
                    (Key::ArrowDown, 1),
                    (Key::ArrowLeft, 2),
                    (Key::ArrowRight, 3),
                ] {
                    if take(Modifiers::SHIFT, key) {
                        s.head = te::step(t, s.head, dir);
                    } else if take(Modifiers::NONE, key) {
                        s.head = te::step(t, s.head, dir);
                        s.anchor = s.head;
                    }
                }
                // (`consume_key` also matches the key with extra modifiers held,
                // so the modified shortcuts are asked first.)
                let mut go = None;
                if take(Modifiers::SHIFT, Key::Tab) {
                    go = Some(te::next_cell(t, s.head, true));
                } else if take(Modifiers::NONE, Key::Tab) {
                    go = Some(te::next_cell(t, s.head, false));
                } else if take(Modifiers::SHIFT, Key::Enter) {
                    go = Some(te::step(t, s.head, 0));
                } else if take(Modifiers::NONE, Key::Enter) {
                    go = Some(te::step(t, s.head, 1));
                }
                if let Some(n) = go {
                    s.head = n;
                    s.anchor = n;
                }
                if take(Modifiers::NONE, Key::F2) {
                    tbl_begin_edit(t, s, false, &ctx, edit_id(s.head.0, s.head.1));
                }
                if take(Modifiers::NONE, Key::Delete) || take(Modifiers::NONE, Key::Backspace) {
                    act = Some(TAct::Clear);
                }
                let (copy, cut, paste, typed) = ui.input(|i| {
                    let (mut copy, mut cut, mut paste, mut typed) = (false, false, None, false);
                    for e in &i.events {
                        match e {
                            egui::Event::Copy => copy = true,
                            egui::Event::Cut => cut = true,
                            egui::Event::Paste(s) => paste = Some(s.clone()),
                            egui::Event::Text(s) if !s.chars().all(char::is_control) => {
                                typed = true
                            }
                            _ => {}
                        }
                    }
                    (copy, cut, paste, typed)
                });
                if copy || cut || paste.is_some() {
                    ui.input_mut(|i| {
                        i.events.retain(|e| {
                            !matches!(
                                e,
                                egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_)
                            )
                        })
                    });
                }
                if copy {
                    act = Some(TAct::Copy);
                } else if cut {
                    act = Some(TAct::Cut);
                } else if let Some(text) = paste {
                    ctx.data_mut(|d| d.insert_temp(gid.with("paste_text"), text));
                    act = Some(TAct::Paste);
                } else if typed {
                    tbl_begin_edit(t, s, true, &ctx, edit_id(s.head.0, s.head.1));
                }
                if take(Modifiers::NONE, Key::Escape) {
                    sel = None;
                    cx.leave = true;
                }
            }
            let mut moved = sel.as_ref().is_some_and(|s| Some(s.head) != from) || opened;
            // ---- paint the cells as text
            let painter = ui.painter().clone();
            let clip = ui.clip_rect();
            let stroke = cell_line(ui);
            let theme_text = ui.visuals().text_color();
            let editing_cell = sel.as_ref().filter(|s| s.editing).map(|s| s.head);
            for r in 0..nr {
                for c in 0..nc {
                    let cell = &t.cells[r][c];
                    if cell.covered {
                        continue;
                    }
                    let cr = cell_box(origin, &col_x, &widths, &geo, te::span_rect(t, r, c));
                    if !cr.intersects(clip) {
                        continue;
                    }
                    let (fill, text_color) = cell_colors(cell, theme_text);
                    if let Some(f) = fill {
                        painter.rect_filled(cr, 0.0, f);
                    }
                    painter.rect_stroke(cr, 0.0, stroke, egui::StrokeKind::Inside);
                    if editing_cell == Some((r, c)) || cell.text.is_empty() {
                        continue;
                    }
                    let fonts = cell_fonts(cell, font, bold_font, zoom);
                    let (at, galley) = cell_text(ui, cell, fonts, cr, text_color);
                    painter
                        .with_clip_rect(cr.shrink(1.).intersect(clip))
                        .galley(at, galley, text_color);
                }
            }
            // ---- selection highlight
            if let Some(s) = &sel {
                let g = s.range(t);
                let sr = cell_box(origin, &col_x, &widths, &geo, g);
                if !s.editing {
                    painter.rect_filled(
                        sr,
                        0.0,
                        accent.gamma_multiply(if grid_focus { 0.16 } else { 0.08 }),
                    );
                }
                painter.rect_stroke(
                    sr,
                    0.0,
                    Stroke::new(2.0_f32, accent),
                    egui::StrokeKind::Inside,
                );
                if !s.editing && (g.0 != g.2 || g.1 != g.3) {
                    let hb = cell_box(
                        origin,
                        &col_x,
                        &widths,
                        &geo,
                        te::span_rect(t, s.head.0, s.head.1),
                    );
                    painter.rect_stroke(
                        hb,
                        0.0,
                        Stroke::new(1.0_f32, accent),
                        egui::StrokeKind::Inside,
                    );
                }
            }
            // ---- the one cell being edited
            let mut finished_move: Option<(usize, usize)> = None;
            if let Some(s) = sel.as_mut().filter(|s| s.editing) {
                let (r, c) = s.head;
                let eid = edit_id(r, c);
                if !cx.ime {
                    let take = |m: Modifiers, k: Key| ui.input_mut(|i| i.consume_key(m, k));
                    if take(Modifiers::NONE, Key::Escape) {
                        tbl_cancel(t, s);
                        give_keys(&ctx, gid);
                    } else if take(Modifiers::SHIFT, Key::Tab) {
                        tbl_commit(t, s, cx);
                        finished_move = Some(te::next_cell(t, (r, c), true));
                    } else if take(Modifiers::NONE, Key::Tab) {
                        tbl_commit(t, s, cx);
                        finished_move = Some(te::next_cell(t, (r, c), false));
                    } else if take(Modifiers::ALT, Key::Enter) || take(Modifiers::SHIFT, Key::Enter)
                    {
                        // A line break inside the cell.
                        let mut st = egui::TextEdit::load_state(&ctx, eid).unwrap_or_default();
                        let (a, b) = st
                            .cursor
                            .char_range()
                            .map(|r| {
                                let [a, b] = r.sorted();
                                (a.index, b.index)
                            })
                            .unwrap_or_default();
                        replace_chars(&mut t.cells[r][c].text, a..b, "\n");
                        st.cursor
                            .set_char_range(Some(CCursorRange::one(CCursor::new(a + 1))));
                        st.store(&ctx, eid);
                    } else if take(Modifiers::NONE, Key::Enter) {
                        tbl_commit(t, s, cx);
                        finished_move = Some(te::step(t, (r, c), 1));
                    }
                }
                // Pasting a table (tabs, or HTML) into the cell fills cells from here.
                let pasted = ui.input(|i| {
                    i.events.iter().find_map(|e| match e {
                        egui::Event::Paste(s) => Some(s.clone()),
                        _ => None,
                    })
                });
                if s.editing {
                    if let Some(text) = pasted {
                        let src = clipboard_table(Some(&text)).filter(|(x, _)| {
                            x.cells.len() > 1 || x.cells[0].len() > 1 || text.contains('\t')
                        });
                        if let Some((src, text_only)) = src {
                            ui.input_mut(|i| {
                                i.events.retain(|e| !matches!(e, egui::Event::Paste(_)))
                            });
                            let at = s.head;
                            tbl_cancel(t, s);
                            let snap = t.clone();
                            let area = te::paste_table(t, at.0, at.1, &src, text_only);
                            cx.undo.push(
                                "표에 붙여넣기",
                                UndoKind::Table {
                                    tab,
                                    bi,
                                    table: snap,
                                },
                                cx.now,
                            );
                            s.anchor = (area.0, area.1);
                            s.head = te::owner_of(t, area.2, area.3);
                            give_keys(&ctx, gid);
                            *cx.status = pasted_note(&src, &text, area);
                        } else if text.starts_with('"') {
                            // A single Excel cell arrives quoted.
                            let g = te::parse_tsv(&text);
                            if g.len() == 1 && g[0].len() == 1 {
                                let one = g[0][0].clone();
                                ui.input_mut(|i| {
                                    for e in &mut i.events {
                                        if let egui::Event::Paste(p) = e {
                                            *p = one.clone();
                                        }
                                    }
                                });
                            }
                        }
                    }
                }
                if s.editing {
                    let (r, c) = s.head;
                    let cr = cell_box(origin, &col_x, &widths, &geo, te::span_rect(t, r, c));
                    let mut cell_ui =
                        ui.new_child(egui::UiBuilder::new().id_salt(eid).max_rect(cr));
                    let cf = t.cells[r][c].format.clone();
                    let (_, col_color) =
                        cell_colors(&t.cells[r][c], cell_ui.visuals().text_color());
                    let h_align = t.cells[r][c].align.egui();
                    let (f, bf) = cell_fonts(&t.cells[r][c], font, bold_font, zoom);
                    let own = f.clone();
                    let mut lay = move |ui: &egui::Ui, txt: &str, wrap_w: f32| {
                        let mut j = layout(txt, &[], &cf, f.clone(), bf.clone(), col_color);
                        j.wrap.max_width = wrap_w;
                        ui.fonts(|f| f.layout_job(j))
                    };
                    egui::Frame::NONE.show(&mut cell_ui, |ui| {
                        let field = ui.add_sized(
                            [cr.width(), cr.height()],
                            egui::TextEdit::multiline(&mut t.cells[r][c].text)
                                .id(eid)
                                .font(own)
                                .margin(Vec2::splat(CELL_PAD))
                                .frame(false)
                                .horizontal_align(h_align)
                                .layouter(&mut lay),
                        );
                        moved |= field.changed();
                    });
                    ctx.memory_mut(|m| m.set_focus_lock_filter(eid, CELL_KEYS));
                    s.age = s.age.saturating_add(1);
                    // Clicking elsewhere ends the edit.
                    if s.age > 2 && !ctx.memory(|m| m.has_focus(eid)) {
                        if keep {
                            give_keys(&ctx, eid);
                        } else {
                            tbl_commit(t, s, cx);
                        }
                    }
                }
            }
            if let Some(n) = finished_move {
                if let Some(s) = sel.as_mut() {
                    s.head = n;
                    s.anchor = n;
                }
                give_keys(&ctx, gid);
                moved = true;
            }
            if let Some(s) = sel.as_ref().filter(|_| moved) {
                let cell = head_box(t, s);
                ui.scroll_to_rect(cell, None);
                *cx.show = Some(cell);
            }
            // Windows has the IME on only for what takes text, and that is a
            // selected cell too. Also in the frame that goes from one cell to
            // another: else the next letter of a Korean word is a Latin one.
            if let Some(s) = &sel {
                let ids = [gid, edit_id(s.head.0, s.head.1)];
                if ids.iter().any(|id| ui.memory(|m| m.has_focus(*id))) {
                    keep_ime(&ctx, head_box(t, s));
                }
            }
            // ---- context menu
            crate::float::context_menu(&resp, 230., |ui| {
                if links::menu(ui, gid) {
                    *cx.status = "링크 주소를 복사했어요".into();
                }
                let has = sel.is_some();
                // In the order and with the keys of the body's menu.
                for (label, keys, a) in [
                    ("잘라내기", "Ctrl+X", TAct::Cut),
                    ("복사", "Ctrl+C", TAct::Copy),
                    ("텍스트로 복사", "", TAct::CopyText),
                    ("붙여넣기", "Ctrl+V", TAct::Paste),
                    ("선택 영역 내용 삭제", "Delete", TAct::Clear),
                ] {
                    if ui
                        .add_enabled(has, egui::Button::new(label).shortcut_text(keys))
                        .clicked()
                    {
                        act = Some(a);
                        ui.close_menu();
                    }
                }
                ui.separator();
                if let Some(a) = sel.as_ref().and_then(|s| cells_menu(ui, t, s)) {
                    act = Some(a);
                    ui.close_menu();
                }
            });
        });
    ui.set_style(usual);
    // The bar floats: it takes no room and moves nothing. Not while cells
    // are being selected with the mouse, it would lie on them, and not over
    // other text once the table was scrolled away.
    let table = Rect::from_min_size(origin, Vec2::new(total_w, total_h));
    let active = sel.as_ref().is_some_and(|s| {
        let id = if s.editing {
            edit_id(s.head.0, s.head.1)
        } else {
            gid
        };
        (!s.drag || s.anchor == s.head)
            && view.intersects(table)
            && ui.memory(|m| m.has_focus(id))
            && ui.input(|i| i.focused)
    });
    match &sel {
        Some(s) if table_bar::wanted(ui.ctx(), gid, active) => {
            let place = |rng| cell_box(origin, &col_x, &widths, &geo, rng);
            let rng = s.range(t);
            if below && with_bar {
                view.max.y = scroll_bar.top();
            }
            let bar = table_bar::Bar {
                id: gid,
                // Where the text begins, also when it is scrolled sideways,
                // and clear of its scroll bar.
                table: (table.with_min_x(table.left().max(margin))).with_max_y(foot),
                cells: place(rng),
                head: place(te::span_rect(t, s.head.0, s.head.1)),
                view,
                looks: &Looks::of(t, rng),
            };
            act = act.or(table_bar::show(ui.ctx(), &bar, |ui| cells_menu(ui, t, s)));
        }
        _ => table_bar::hide(ui.ctx(), gid),
    }
    let mut remove = false;
    if let (Some(TAct::Look(look, live)), Some(s)) = (act, &sel) {
        // Nothing of the text changes: a cell being written in stays so.
        let before = before_look(t, Some(s).filter(|s| s.editing), (tab, bi));
        look.apply(t, s.range(t));
        cx.undo.push_look(look, live, before, cx.now);
    } else if let Some(a) = act {
        // Copying the table leaves the cell being written in as it is. After
        // anything else the keyboard is with the selected cells again.
        if let (Some(s), false) = (sel.as_mut(), matches!(a, TAct::CopyAll | TAct::CopyAllText)) {
            tbl_commit(t, s, cx);
            give_keys(ui.ctx(), gid);
        }
        let rng = sel.as_ref().map(|s| s.range(t));
        let (r0, c0, r1, c1) = rng.unwrap_or((0, 0, 0, 0));
        let snap = t.clone();
        let (nr, nc) = (te::rows(t), te::cols(t));
        let mut changed = false;
        let mut label = "";
        match a {
            TAct::Copy | TAct::CopyText => {
                if rng.is_some() {
                    copy_range(t, (r0, c0, r1, c1), a == TAct::CopyText, cx.status);
                }
            }
            TAct::CopyAll | TAct::CopyAllText => {
                let all = (0, 0, nr - 1, nc - 1);
                copy_range(t, all, a == TAct::CopyAllText, cx.status);
            }
            TAct::Cut => {
                if copy_range(t, (r0, c0, r1, c1), false, cx.status) {
                    te::clear_range(t, (r0, c0, r1, c1));
                    changed = true;
                    label = "셀 잘라내기";
                }
            }
            TAct::Clear => {
                te::clear_range(t, (r0, c0, r1, c1));
                changed = true;
                label = "셀 내용 삭제";
            }
            TAct::Paste => {
                let text: Option<String> =
                    ui.ctx().data_mut(|d| d.remove_temp(gid.with("paste_text")));
                if let Some((src, text_only)) = clipboard_table(text.as_deref()) {
                    let one = src.cells.len() == 1 && src.cells[0].len() == 1;
                    let area = te::paste_table(t, r0, c0, &src, text_only);
                    let text = text.as_deref().unwrap_or_default();
                    *cx.status = pasted_note(&src, text, area);
                    if let Some(s) = sel.as_mut() {
                        s.anchor = (area.0, area.1);
                        s.head = te::owner_of(t, area.2, area.3);
                        if one {
                            s.head = s.anchor;
                        }
                    }
                    changed = true;
                    label = "표에 붙여넣기";
                } else {
                    *cx.status = "붙여넣을 표 데이터가 없어요".into();
                }
            }
            TAct::RowAbove => {
                if te::insert_row_like(t, r0, r0) {
                    if let Some(s) = sel.as_mut() {
                        s.anchor.0 += 1;
                        s.head.0 += 1;
                    }
                    changed = true;
                    label = "행 추가";
                }
            }
            TAct::RowBelow => {
                changed = te::insert_row(t, r1 + 1);
                label = "행 추가";
            }
            TAct::ColLeft => {
                if te::insert_col_like(t, c0, c0) {
                    if let Some(s) = sel.as_mut() {
                        s.anchor.1 += 1;
                        s.head.1 += 1;
                    }
                    changed = true;
                    label = "열 추가";
                }
            }
            TAct::ColRight => {
                changed = te::insert_col(t, c1 + 1);
                label = "열 추가";
            }
            TAct::DelRows => {
                if te::delete_rows(t, r0, r1) {
                    let n = te::rows(t);
                    sel = Some(TSel::at(tab, bi, te::owner_of(t, r0.min(n - 1), c0)));
                    changed = true;
                    label = "행 삭제";
                } else {
                    *cx.status = "마지막 행은 삭제할 수 없어요 (표 삭제를 사용하세요)".into();
                }
            }
            TAct::DelCols => {
                if te::delete_cols(t, c0, c1) {
                    let n = te::cols(t);
                    sel = Some(TSel::at(tab, bi, te::owner_of(t, r0, c0.min(n - 1))));
                    changed = true;
                    label = "열 삭제";
                } else {
                    *cx.status = "마지막 열은 삭제할 수 없어요 (표 삭제를 사용하세요)".into();
                }
            }
            TAct::Merge => {
                if te::merge_range(t, (r0, c0, r1, c1)) {
                    if let Some(s) = sel.as_mut() {
                        s.anchor = (r0, c0);
                        s.head = (r0, c0);
                    }
                    changed = true;
                    label = "셀 병합";
                }
            }
            TAct::Unmerge => {
                changed = te::unmerge(t, r0, c0);
                label = "병합 해제";
            }
            TAct::EqualCols => {
                let average = t.col_widths.iter().sum::<f32>() / nc as f32;
                t.col_widths.fill(average);
                changed = true;
                label = "열 너비";
            }
            TAct::EqualRows => {
                let average = geo.h.iter().sum::<f32>() / (nr as f32 * zoom);
                t.row_height = average;
                t.row_manual.fill(average);
                changed = true;
                label = "행 높이";
            }
            TAct::Remove => remove = true,
            TAct::Look(..) => {}
        }
        if changed {
            cx.undo.push(
                label,
                UndoKind::Table {
                    tab,
                    bi,
                    table: snap,
                },
                cx.now,
            );
        }
    }
    match &sel {
        Some(s) => *cx.selected = Some((bi, s.head.0, s.head.1)),
        None if cx.selected.is_some_and(|(b, _, _)| b == bi) => *cx.selected = None,
        None => {}
    }
    if let Some(s) = sel.filter(|_| !remove) {
        // Those of a table further down, which will not hear of it.
        if let Some(other) = cx.tsel.replace(s) {
            *cx.left = Some(other);
        }
    }
    remove
}
fn picture_from_file(path: &Path, scale: f32, fit: bool) -> Result<Picture, String> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if meta.len() > 64 * 1024 * 1024 {
        return Err("64 MB 이하 이미지를 선택하세요".into());
    }
    let mut reader = image::ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    if reader.format() == Some(image::ImageFormat::Gif) {
        let mut p = gif::read(path)
            .and_then(|b| gif::picture(b, scale, fit))
            .ok_or("GIF를 읽을 수 없어요. 16 MB, 400만 화소 이하의 GIF를 사용하세요")?;
        p.name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into();
        return Ok(p);
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let img = reader
        .decode()
        .map_err(|_| "PNG/JPEG/GIF 이미지를 읽을 수 없어요")?
        .to_rgba8();
    Ok(Picture {
        instance: new_block_instance(),
        name: path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into(),
        width: img.width() as usize,
        height: img.height() as usize,
        pixels: img.into_raw(),
        gif: None,
        scale,
        fit,
        file: String::new(),
        texture: None,
        texture_used: 0.,
        id: 0,
    })
}
fn picture_from_clipboard(scale: f32, fit: bool) -> Result<Picture, String> {
    let mut clipboard = crate::clipboard_copy::Clipboard::new().map_err(|e| e.to_string())?;
    if let Some(p) = gif::clipboard(&mut clipboard, scale, fit) {
        return Ok(p);
    }
    let image = clipboard
        .get_image()
        .map_err(|_| "클립보드에 이미지가 없어요".to_string())?;
    if image.width > 8192 || image.height > 8192 || image.bytes.len() > 256 * 1024 * 1024 {
        return Err("8192×8192 이하 이미지를 사용하세요".into());
    }
    Ok(Picture {
        instance: new_block_instance(),
        name: "붙여 넣은 이미지".into(),
        width: image.width,
        height: image.height,
        pixels: image.bytes.into_owned(),
        gif: None,
        scale,
        fit,
        file: String::new(),
        texture: None,
        texture_used: 0.,
        id: 0,
    })
}
#[cfg(test)]
pub fn is_picture(c: char) -> bool {
    picture_id(c).is_some()
}
pub fn strip_pictures(text: &str) -> String {
    text.chars().filter(|c| picture_id(*c).is_none()).collect()
}
/// The text with a space where a picture or a table is: that keeps the words
/// around it apart.
fn places_as_spaces(text: &str) -> String {
    let own = |c| if picture_id(c).is_some() { ' ' } else { c };
    text.chars().map(own).collect()
}
/// What is copied of a selected text; `None`: only pictures and tables.
fn text_to_copy(text: &str) -> Option<String> {
    let out = places_as_spaces(text);
    (out == text || !out.trim().is_empty()).then_some(out)
}
/// A new line as other programs write it: Windows, and Word and PowerPoint
/// inside a paragraph. In a memo it would be a box, or cannot be seen at all.
const OTHER_BREAKS: [char; 6] = ['\r', '\u{B}', '\u{C}', '\u{85}', '\u{2028}', '\u{2029}'];
/// Text from another program with the line breaks a memo has.
pub fn own_breaks(text: &str) -> String {
    text.replace("\r\n", "\n").replace(OTHER_BREAKS, "\n")
}
fn char_byte(text: &str, index: usize) -> usize {
    text.char_indices()
        .nth(index)
        .map_or(text.len(), |(b, _)| b)
}
fn replace_chars(text: &mut String, range: Range<usize>, replacement: &str) {
    let a = char_byte(text, range.start);
    let b = char_byte(text, range.end);
    text.replace_range(a..b, replacement);
}
fn short(s: &str, n: usize) -> String {
    if s.chars().count() > n {
        format!("{}…", crate::whole_prefix(s, n))
    } else {
        s.into()
    }
}
/// How many bytes two texts share at the start and, after these, at the end;
/// only whole characters.
fn common_ends(a: &str, b: &str) -> (usize, usize) {
    // Long equal stretches are compared at once.
    const STEP: usize = 256;
    let (x, y) = (a.as_bytes(), b.as_bytes());
    let most = x.len().min(y.len());
    let mut head = 0;
    while head + STEP <= most && x[head..head + STEP] == y[head..head + STEP] {
        head += STEP;
    }
    head += (x[head..].iter().zip(&y[head..]))
        .take_while(|(x, y)| x == y)
        .count();
    while !a.is_char_boundary(head) || !b.is_char_boundary(head) {
        head -= 1;
    }
    let (x, y, most) = (&x[head..], &y[head..], most - head);
    let end = |of: &[u8], n: usize| of.len() - n;
    let mut tail = 0;
    while tail + STEP <= most
        && x[end(x, tail + STEP)..end(x, tail)] == y[end(y, tail + STEP)..end(y, tail)]
    {
        tail += STEP;
    }
    tail += (x[..end(x, tail)].iter().rev())
        .zip(y[..end(y, tail)].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    while !a.is_char_boundary(a.len() - tail) {
        tail -= 1;
    }
    (head, tail)
}
/// A place that is not in any text.
const NOWHERE: Range<usize> = usize::MAX..usize::MAX;
/// Lets the formats go along with a change of the text; what is new is
/// `typing`. `place`: the characters that were replaced, as far as is known.
fn transform_spans(
    before: &str,
    after: &str,
    spans: &mut Vec<Span>,
    typing: &Format,
    place: Range<usize>,
) {
    let (mut from, mut same) = common_ends(before, after);
    // The texts do not tell which of several equal letters is new or was
    // taken out, nor that one was replaced by its like. The place does.
    let start = char_byte(before, place.start);
    let less = before.len().saturating_sub(after.len());
    let end = char_byte(before, place.end).max(start + less);
    let rest = before.get(end..).filter(|_| start <= from);
    if let Some(rest) = rest.filter(|rest| after[start..].ends_with(rest)) {
        (from, same) = (start, rest.len());
    }
    let chars = |of: &str| of.chars().count();
    let head = chars(&before[..from]);
    let old_end = head + chars(&before[from..before.len() - same]);
    let new_end = head + chars(&after[from..after.len() - same]);
    let len = new_end + chars(&after[after.len() - same..]);
    let delta = new_end as isize - old_end as isize;
    for s in spans.iter_mut() {
        s.range.start = if s.range.start >= old_end {
            (s.range.start as isize + delta).max(0) as usize
        } else {
            s.range.start.min(head)
        };
        s.range.end = if s.range.end >= old_end {
            (s.range.end as isize + delta).max(0) as usize
        } else {
            s.range.end.min(head)
        };
    }
    spans.retain(|s| s.range.start < s.range.end && s.range.end <= len);
    // Every range reaches over all of what is new or over none of it. One is
    // added only where that would look otherwise: else the list grew with
    // every place that is ever written at.
    let there = |s: &&Span| s.range.start <= head && s.range.end >= new_end;
    let there = spans.iter().rev().find(there).map(|s| &s.format);
    if new_end > head && *there.unwrap_or(&Format::default()) != *typing {
        spans.push(Span {
            range: head..new_end,
            format: typing.clone(),
        });
    }
}
/// No web address goes on with this letter: a space, a letter without a width
/// (they come along from web pages), or the place of a picture or a table.
fn ends_address(c: char) -> bool {
    c.is_whitespace() || matches!(c, '\u{200B}' | '\u{FEFF}') || picture_id(c).is_some()
}
/// The web address (as [`urls`] finds them) at character `at`, or ending
/// right before it (a click on an address's last letter can land after it).
fn url_at(text: &str, at: usize) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    let inside = |i: usize| chars.get(i).is_some_and(|c| !ends_address(*c));
    let at = if inside(at) {
        at
    } else if at > 0 && inside(at - 1) {
        at - 1
    } else {
        return None;
    };
    let start = (0..at).rev().find(|&i| !inside(i)).map_or(0, |i| i + 1);
    let end = (at..chars.len())
        .find(|&i| !inside(i))
        .unwrap_or(chars.len());
    let word: String = chars[start..end].iter().collect();
    urls(&word).into_iter().next()
}
fn urls(text: &str) -> Vec<String> {
    let mut out = vec![];
    for t in text.split(ends_address) {
        let t = t.trim_matches([')', ']', '>', ',', ';', '"', '\'']);
        if (t.starts_with("http://") || t.starts_with("https://")) && !out.iter().any(|s| s == t) {
            out.push(t.to_owned());
        }
    }
    out
}
#[derive(Clone, Debug, PartialEq)]
struct Marker {
    family: String,
    value: String,
    indent: usize,
}
fn marker(line: &str) -> Option<Marker> {
    let indent = line.chars().take_while(|c| *c == ' ').count();
    let token = line.split_whitespace().next()?;
    if matches!(token, "-" | "*") {
        return Some(Marker {
            family: token.into(),
            value: token.into(),
            indent,
        });
    }
    let (left, inner, right) = if token.starts_with('(') && token.ends_with(')') {
        ("(", &token[1..token.len() - 1], ")")
    } else if let Some(v) = token.strip_suffix(')') {
        ("", v, ")")
    } else {
        ("", token.strip_suffix('.')?, ".")
    };
    let kind = if inner.chars().all(|c| c.is_ascii_digit()) {
        "number"
    } else if inner
        .chars()
        .all(|c| matches!(c, 'i' | 'v' | 'x' | 'l' | 'c' | 'd' | 'm'))
        && (inner.starts_with('i') || inner.len() > 1)
    {
        "roman"
    } else if inner
        .chars()
        .all(|c| matches!(c, 'I' | 'V' | 'X' | 'L' | 'C' | 'D' | 'M'))
        && (inner.starts_with('I') || inner.len() > 1)
    {
        "ROMAN"
    } else if inner.len() == 1 && inner.chars().all(|c| c.is_ascii_lowercase()) {
        "alpha"
    } else if inner.len() == 1 && inner.chars().all(|c| c.is_ascii_uppercase()) {
        "ALPHA"
    } else if inner.chars().count() == 1 && "ㄱㄴㄷㄹㅁㅂㅅㅇㅈㅊㅋㅌㅍㅎ".contains(inner)
    {
        "korean"
    } else if inner.chars().count() == 1 && "가나다라마바사아자차카타파하".contains(inner)
    {
        "hangul"
    } else {
        return None;
    };
    Some(Marker {
        family: format!("{left}{kind}{right}"),
        value: token.into(),
        indent,
    })
}
/// The text of a list item without its number or bullet (`"  1. 내용"` gives
/// `"내용"`, a marker with nothing after it gives `""`); `None` for a line
/// that is not a list item.
pub fn list_item_text(line: &str) -> Option<String> {
    marker(line)?;
    let rest = line
        .trim_start()
        .split_once(char::is_whitespace)
        .map_or("", |(_, r)| r);
    Some(rest.trim().to_owned())
}
fn continuation(text: &str, cursor: usize) -> String {
    let prefix = &text[..char_byte(text, cursor)];
    let line = prefix.rsplit('\n').next().unwrap_or("");
    if marker(line).is_none() {
        return "\n".into();
    }
    let Some(m) = contextual_markers(prefix).last().cloned() else {
        return "\n".into();
    };
    if line.trim() == m.value {
        return "\n".into();
    }
    format!(
        "\n{}{} ",
        " ".repeat(m.indent),
        next_marker(&m.value, &m.family)
    )
}
// Single-letter i/v/x can be either alphabetic or Roman. Keep the established
// sequence at this indentation level; a fresh i/I starts a Roman sequence.
fn contextual_markers(text: &str) -> Vec<Marker> {
    let mut out: Vec<Marker> = vec![];
    for line in text.lines() {
        let Some(mut m) = marker(line) else {
            continue;
        };
        let inner = m.value.trim_matches(['(', ')', '.']);
        if inner.len() == 1 && inner.chars().all(|c| "ivxlcdmIVXLCDM".contains(c)) {
            let upper = inner.chars().next().is_some_and(char::is_uppercase);
            let shape = (m.value.starts_with('('), m.value.ends_with('.'));
            if let Some(previous) = out.iter().rev().find(|p| {
                p.indent == m.indent && (p.value.starts_with('('), p.value.ends_with('.')) == shape
            }) {
                let roman = previous.family.contains("roman") || previous.family.contains("ROMAN");
                let alpha_next = next_marker(&previous.value, &previous.family) == m.value
                    && (previous.family.contains("alpha") || previous.family.contains("ALPHA"));
                let kind = if roman {
                    if upper {
                        "ROMAN"
                    } else {
                        "roman"
                    }
                } else if alpha_next {
                    if upper {
                        "ALPHA"
                    } else {
                        "alpha"
                    }
                } else if inner.eq_ignore_ascii_case("i") {
                    if upper {
                        "ROMAN"
                    } else {
                        "roman"
                    }
                } else {
                    if upper {
                        "ALPHA"
                    } else {
                        "alpha"
                    }
                };
                m.family = format!(
                    "{}{}{}",
                    if shape.0 { "(" } else { "" },
                    kind,
                    if shape.1 { "." } else { ")" }
                );
            }
        }
        out.push(m);
    }
    out
}
fn next_marker(value: &str, family: &str) -> String {
    if matches!(value, "-" | "*") {
        return value.into();
    }
    let start = usize::from(value.starts_with('('));
    let end = value.len() - 1;
    let inner = &value[start..end];
    let next = if family.contains("number") {
        inner
            .parse::<u32>()
            .ok()
            .and_then(|n| n.checked_add(1))
            .map(|n| n.to_string())
            .unwrap_or_else(|| inner.into())
    } else if family.contains("roman") || family.contains("ROMAN") {
        let upper = inner.chars().next().is_some_and(char::is_uppercase);
        let n = roman_number(inner);
        let s = roman(n + 1);
        if upper {
            s.to_uppercase()
        } else {
            s
        }
    } else if family.contains("alpha") || family.contains("ALPHA") {
        inner
            .chars()
            .next()
            .and_then(|c| char::from_u32(c as u32 + 1))
            .unwrap_or('a')
            .to_string()
    } else {
        let seq = if family.contains("korean") {
            "ㄱㄴㄷㄹㅁㅂㅅㅇㅈㅊㅋㅌㅍㅎ"
        } else {
            "가나다라마바사아자차카타파하"
        };
        let v: Vec<_> = seq.chars().collect();
        let n = v.iter().position(|c| c.to_string() == inner).unwrap_or(0);
        v.get(n + 1).unwrap_or(&v[0]).to_string()
    };
    format!(
        "{}{}{}",
        if start == 1 { "(" } else { "" },
        next,
        &value[end..]
    )
}
fn roman_number(s: &str) -> u32 {
    let mut sum = 0;
    let mut prev = 0;
    for c in s.to_ascii_lowercase().chars().rev() {
        let n = match c {
            'i' => 1,
            'v' => 5,
            'x' => 10,
            'l' => 50,
            'c' => 100,
            'd' => 500,
            'm' => 1000,
            _ => 0,
        };
        if n < prev {
            sum -= n
        } else {
            sum += n;
            prev = n;
        }
    }
    sum
}
fn roman(mut n: u32) -> String {
    let mut out = String::new();
    for (v, t) in [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ] {
        while n >= v {
            out.push_str(t);
            n -= v;
        }
    }
    out
}
/// The list item that Enter makes. `nl` is the char index of the newline the
/// editor just inserted. Returns the range to replace (it includes that
/// newline when the item is replaced), the new text and the caret.
///
/// * an item with content gets the next marker of its level on the new line;
/// * an empty item (Enter twice) is replaced by the next marker of the level
///   above it, so `    b) ` becomes `  3. `;
/// * an empty item with no level above it is removed (the line stays, empty).
fn enter_edit(text: &str, nl: usize) -> Option<(Range<usize>, String, usize)> {
    let prefix = &text[..char_byte(text, nl)];
    let line = prefix.rsplit('\n').next().unwrap_or("");
    marker(line)?;
    let m = contextual_markers(prefix).last().cloned()?;
    if line.trim() == m.value {
        let line_start = prefix.len() - line.len();
        let start = prefix[..line_start].chars().count();
        let Some(parent) = contextual_markers(&prefix[..line_start])
            .into_iter()
            .rev()
            // a level above is a different kind of marker (`a)` under `2.`),
            // not just an earlier, less indented item of the same list
            .find(|p| p.indent < m.indent && p.family != m.family)
        else {
            // nothing above: the list ends here, the empty marker goes away
            return Some((start..nl + 1, String::new(), start));
        };
        let new = format!(
            "{}{} ",
            " ".repeat(parent.indent),
            next_marker(&parent.value, &parent.family)
        );
        let caret = start + new.chars().count();
        return Some((start..nl + 1, new, caret));
    }
    let c = continuation(text, nl);
    let rest = c.strip_prefix('\n')?;
    (!rest.is_empty()).then(|| {
        (
            nl + 1..nl + 1,
            rest.to_owned(),
            nl + 1 + rest.chars().count(),
        )
    })
}
/// A marker typed at the start of a line takes its place in the list: its
/// indentation is that of the last marker of its kind, else two spaces
/// deeper than the marker before it (two spaces for the first). When it is
/// typed after an item that was left empty (`  3. a) `), that empty item is
/// dropped and the new marker goes one level deeper. Returns the new caret.
fn normalize_outline_line(text: &mut String, cursor: usize) -> Option<usize> {
    let prefix = &text[..char_byte(text, cursor)];
    let byte_start = prefix.rfind('\n').map_or(0, |x| x + 1);
    let line = &prefix[byte_start..];
    if !line.ends_with(' ') {
        return None;
    }
    let tokens: Vec<&str> = line.split_whitespace().collect();
    let (token, replaces_empty_item) = match tokens.as_slice() {
        [one] if marker(line).is_some() => (*one, false),
        [first, second] if marker(first).is_some() && marker(second).is_some() => (*second, true),
        _ => return None,
    };
    let ancestors = &text[..byte_start];
    // the marker's own family, judged in its place in the list
    let m = contextual_markers(&format!("{ancestors}{token} "))
        .last()?
        .clone();
    let prev = contextual_markers(ancestors);
    let indent = prev
        .iter()
        .rev()
        .find(|p| p.family == m.family)
        .map(|p| p.indent)
        .unwrap_or_else(|| prev.last().map_or(2, |p| p.indent + 2));
    let replacement = format!("{}{} ", " ".repeat(indent), m.value);
    if !replaces_empty_item && replacement == line {
        return None;
    }
    let line_start = text[..byte_start].chars().count();
    replace_chars(text, line_start..cursor, &replacement);
    Some(line_start + replacement.chars().count())
}
/// Moves every line that `range` (characters) touches two spaces in, or up to
/// two out, together with its formats. Returns what is selected then: the
/// same text.
fn shift_lines(tab: &mut Tab, range: &Range<usize>, out: bool) -> Range<usize> {
    // The first character of every line, and its byte.
    let mut starts = vec![(0, 0)];
    for (i, (b, c)) in tab.body.char_indices().enumerate() {
        if c == '\n' {
            starts.push((i + 1, b + 1));
        }
    }
    let first = starts.partition_point(|s| s.0 <= range.start) - 1;
    // A line that is only touched at its beginning is not part of it.
    let after = starts.partition_point(|s| s.0 < range.end).max(first + 1);
    let (mut from, mut to) = (range.start, range.end);
    for &(at, b) in starts[first..after].iter().rev() {
        if out {
            let line = tab.body[b..].bytes().take(2);
            let n = line.take_while(|c| *c == b' ').count();
            tab.body.replace_range(b..b + n, "");
            to -= n;
            if at < from {
                from -= n.min(from - at);
            }
            for s in &mut tab.spans {
                s.range.start -= n.min(s.range.start.saturating_sub(at));
                s.range.end -= n.min(s.range.end.saturating_sub(at));
            }
        } else {
            tab.body.insert_str(b, "  ");
            to += 2;
            if at < from {
                from += 2;
            }
            for s in &mut tab.spans {
                // One that ends with the line above stays there.
                s.range.start += 2 * usize::from(s.range.start >= at);
                s.range.end += 2 * usize::from(s.range.end > at);
            }
        }
    }
    tab.spans.retain(|s| s.range.start < s.range.end);
    from..to
}
fn outdent_line(text: &mut String, cursor: usize) -> usize {
    let prefix = &text[..char_byte(text, cursor)];
    let start = prefix.rfind('\n').map_or(0, |b| b + 1);
    let n = text[start..]
        .chars()
        .take_while(|c| *c == ' ')
        .count()
        .min(2);
    text.replace_range(start..start + n, "");
    cursor.saturating_sub(n)
}
fn shortcut_substitution(
    text: &str,
    cursor: usize,
) -> Option<(Range<usize>, String, Option<Range<usize>>)> {
    let prefix = &text[..char_byte(text, cursor)];
    if prefix.ends_with("[] ") {
        return Some((cursor - 3..cursor, "☐ ".into(), None));
    }
    if prefix.ends_with("~~~ ") {
        let end = cursor - 4;
        let start = prefix[..char_byte(prefix, end)]
            .rfind('\n')
            .map_or(0, |b| prefix[..b + 1].chars().count());
        return Some((end..cursor, String::new(), Some(start..end)));
    }
    if prefix.ends_with("~~ ") {
        let end = cursor - 3;
        let chars: Vec<_> = text.chars().collect();
        let mut start = end;
        while start > 0 && !chars[start - 1].is_whitespace() {
            start -= 1;
        }
        return Some((end..cursor, " ".into(), Some(start..end)));
    }
    None
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    /// Tabs were taken for 82 points each: those with long names went on
    /// under the buttons in the corner of the memo.
    #[test]
    fn the_tabs_stay_in_their_row_whatever_their_names() {
        let long = "아주 긴 탭 이름이에요";
        for names in [
            vec!["본문"],
            vec!["본문", "회의"],
            vec![long; 6],
            vec!["본문", long, "회", "자료 모음", "업무 노트 정리", "끝"],
        ] {
            for width in (150..=700).step_by(10) {
                let mut doc = Document::default();
                doc.tabs[0].title = names[0].into();
                for name in &names[1..] {
                    doc.push_tab((*name).into());
                }
                let ctx = egui::Context::default();
                let frame = |doc: &mut Document| {
                    let size = Vec2::new(width as f32, 60.);
                    let input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                        ..Default::default()
                    };
                    let out = ctx.run(input, |ctx| {
                        egui::CentralPanel::default()
                            .frame(egui::Frame::NONE)
                            .show(ctx, |ui| tabs(ui, doc, Id::new("tabs"), None));
                    });
                    let texts = crate::date_line::tests::texts(&out);
                    ctx.viewport(|v| {
                        let all = v.prev_pass.widgets.layers().flat_map(|(_, w)| w.iter());
                        for w in all.filter(|w| w.sense.senses_click()) {
                            assert!(w.rect.right() <= width as f32, "{names:?} {:?}", w.rect);
                        }
                    });
                    texts.into_iter().map(|t| t.0).collect::<Vec<_>>()
                };
                // From one end to the other every tab comes into sight.
                let (first, mut seen) = (frame(&mut doc), 0);
                for at in 0..names.len() {
                    doc.tab_scroll = at;
                    let shown = frame(&mut doc).len();
                    assert!(shown >= 1 && doc.tab_scroll <= at);
                    seen = seen.max(doc.tab_scroll + shown);
                }
                assert_eq!(seen, names.len(), "{names:?} at {width}");
                // The first of them is where it was; a new one is seen at once.
                doc.tab_scroll = 0;
                assert_eq!(frame(&mut doc), first);
            }
        }
    }
    #[test]
    fn tab_moves_all_selected_lines_and_replaces_none() {
        let start = "가나\n다라\n마바\n사아";
        let mut tab = Tab::new("본문".into());
        tab.body = start.to_owned();
        // From inside the first line to inside the third.
        let r = shift_lines(&mut tab, &(1..7), false);
        assert_eq!(tab.body, "  가나\n  다라\n  마바\n사아");
        let part: String = tab.body.chars().skip(r.start).take(r.len()).collect();
        assert_eq!(part, "나\n  다라\n  마");
        let r = shift_lines(&mut tab, &r, true);
        assert_eq!((tab.body.as_str(), r), (start, 1..7));
        // A line touched only at its beginning stays; nothing to take, nothing taken.
        let r = shift_lines(&mut tab, &(0..3), false);
        assert_eq!((tab.body.as_str(), r.end), ("  가나\n다라\n마바\n사아", 5));
        tab.body = "a\nb".to_owned();
        assert_eq!(shift_lines(&mut tab, &(0..3), true), 0..3);
        assert_eq!(tab.body, "a\nb");
    }
    #[test]
    fn lines_moved_with_tab_keep_their_formats() {
        let mut doc = Document::default();
        doc.tabs[0].body = "  가나 다\n  라 마바\n  사".into();
        let format = |color| Format {
            color,
            ..Default::default()
        };
        // Up to the end of the first line, inside the second, all of the third.
        doc.tabs[0].spans = [(5..7, 1), (11..13, 2), (14..17, 3)]
            .map(|(range, color)| Span {
                range,
                format: format(color),
            })
            .into();
        let before = doc.tabs[0].clone();
        doc.requested_selection = Some(3..16);
        let mut body = before.body.clone();
        let ctx = egui::Context::default();
        let mut run = |doc: &mut Document, key: Option<(Key, Modifiers)>| {
            let key = key.map(|(key, modifiers)| egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            });
            let input = egui::RawInput {
                events: key.into_iter().collect(),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    content(ui, &mut body, doc, "tab");
                });
            });
            let tab = &doc.tabs[0];
            let chars: Vec<char> = tab.body.chars().collect();
            let of = |s: &Span| (chars[s.range.clone()].iter().collect(), s.format.color);
            let parts: Vec<(String, u8)> = tab.spans.iter().map(of).collect();
            (tab.body.clone(), parts)
        };
        let own = |text: &str, color| (text.to_owned(), color);
        // From its second frame on, the text keeps the Tab key.
        run(&mut doc, None);
        run(&mut doc, None);
        let (text, parts) = run(&mut doc, Some((Key::Tab, Modifiers::NONE)));
        assert_eq!(text, "    가나 다\n    라 마바\n    사");
        assert_eq!(parts, [own("다\n", 1), own("마바", 2), own("  사", 3)]);
        for _ in 0..2 {
            run(&mut doc, Some((Key::Tab, Modifiers::SHIFT)));
        }
        let (text, parts) = run(&mut doc, None);
        assert_eq!(text, "가나 다\n라 마바\n사");
        assert_eq!(parts, [own("다\n", 1), own("마바", 2), own("사", 3)]);
        run(&mut doc, Some((Key::Z, Modifiers::CTRL)));
        assert_eq!(doc.tabs[0].body, before.body);
        assert_eq!(doc.tabs[0].spans, before.spans);
    }
    /// Tab goes from the title to the text: there it must not take the place
    /// of what is selected.
    #[test]
    fn the_tab_key_that_leads_into_the_text_is_not_written_there() {
        let mut doc = Document::default();
        doc.tabs[0].body = "가나 다\n라".into();
        doc.requested_selection = Some(0..6);
        let (mut body, mut title) = (doc.tabs[0].body.clone(), "제목".to_owned());
        let ctx = egui::Context::default();
        let mut frame = |doc: &mut Document, key: Option<Key>, to_title: bool| {
            let key = key.map(|key| egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            });
            let input = egui::RawInput {
                events: key.into_iter().collect(),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let title = ui.text_edit_singleline(&mut title);
                    if to_title {
                        title.request_focus();
                    }
                    content(ui, &mut body, doc, "tab_into");
                });
            });
            body.clone()
        };
        frame(&mut doc, None, false);
        frame(&mut doc, None, true);
        frame(&mut doc, None, false);
        assert_eq!(frame(&mut doc, Some(Key::Tab), false), "가나 다\n라");
        frame(&mut doc, None, false);
        // The next one is for the text: its lines move.
        assert_eq!(frame(&mut doc, Some(Key::Tab), false), "  가나 다\n  라");
    }
    #[test]
    fn the_steps_of_a_very_long_memo_do_not_fill_the_memory() {
        let steps = |text: &str, count: usize| {
            let mut undo = UndoStack::default();
            for k in 0..count {
                undo.push_body(0, text.to_owned(), vec![], 2. * k as f64);
            }
            undo.len()
        };
        // Those of all other memos are kept, as many as ever.
        assert_eq!(steps("가나다", 230), 200);
        assert_eq!(steps(&"가".repeat(50_000), 230), 200);
        // A step holds the whole text.
        let long = "가".repeat(400_000);
        let kept = steps(&long, 100);
        assert!(kept >= 20 && kept * long.len() <= 32 << 20, "{kept}");
        // The last one is always there.
        assert_eq!(steps(&"가".repeat(20_000_000), 3), 1);
    }
    #[test]
    fn replacing_everywhere_in_a_long_memo_is_done_at_once() {
        let line = "사과와 배, 사과 두 개 🙂 https://a.b\n";
        let mut doc = Document::default();
        doc.tabs[0].body = line.repeat(8000);
        let bold = Format {
            bold: true,
            ..Default::default()
        };
        // The second word of the first and of the last line.
        let last = line.chars().count() * 7999;
        doc.tabs[0].spans = [0, last]
            .map(|at| Span {
                range: at + 7..at + 9,
                format: bold.clone(),
            })
            .into();
        let before = doc.tabs[0].clone();
        let found = crate::catalog::find_ranges(&before.body, "사과");
        assert_eq!(found.len(), 16_000);
        let start = std::time::Instant::now();
        doc.replace_ranges(0, &found, "감", 0.);
        assert!(start.elapsed().as_secs_f32() < 5., "{:?}", start.elapsed());
        let tab = &doc.tabs[0];
        assert_eq!(tab.body, before.body.replace("사과", "감"));
        let at = |k: usize| tab.spans[k].range.clone();
        assert_eq!(
            (at(0), at(1)),
            (6..7, last - 2 * 7999 + 6..last - 2 * 7999 + 7)
        );
        doc.undo();
        assert_eq!(doc.tabs[0].body, before.body);
        assert_eq!(doc.tabs[0].spans, before.spans);
        // Next to each other, at both ends, and with nothing.
        doc.tabs[0].body = "가가나가".into();
        doc.tabs[0].spans.clear();
        doc.replace_ranges(0, &[0..1, 1..2, 3..4], "", 0.);
        assert_eq!(doc.tabs[0].body, "나");
        doc.replace_ranges(0, &[], "x", 0.);
        assert_eq!(doc.tabs[0].body, "나");
    }
    #[test]
    fn the_font_dialog_starts_from_what_every_selected_character_shares() {
        let mut d = Document::default();
        d.tabs[0].body = "abcdef".into();
        let bold_red = Format {
            bold: true,
            color: 1,
            ..Default::default()
        };
        d.tabs[0].spans.push(Span {
            range: 0..2,
            format: bold_red.clone(),
        });
        d.selection = 0..2;
        assert_eq!(d.font_choice().format, bold_red);
        // Half bold, two colors: neither is shown as chosen.
        d.selection = 0..4;
        let c = d.font_choice();
        assert!(!c.format.bold);
        assert_eq!(c.format.color, MIXED);
        assert_eq!(c.format.highlight, 0);
        // Nothing selected: what is typed next.
        d.selection = 3..3;
        d.format.italic = true;
        assert!(d.font_choice().format.italic);
    }
    #[test]
    fn the_font_dialog_changes_only_what_was_picked_on_the_selection_it_opened_with() {
        let mut d = Document::default();
        d.tabs[0].body = "abcdef".into();
        d.tabs[0].spans.push(Span {
            range: 0..2,
            format: Format {
                bold: true,
                color: 1,
                ..Default::default()
            },
        });
        d.selection = 0..4;
        let mut c = d.font_choice();
        c.font_name = "굴림".into();
        c.font_size = 20. / 0.75;
        c.format.underline = true;
        // The text was clicked elsewhere while the dialog was open.
        d.selection = 5..5;
        d.apply_font_choice(&c);
        assert_eq!(d.font_name, "굴림");
        assert_eq!(d.font_size, Document::default().font_size);
        let w = winning_spans(&d.tabs[0].spans, 6);
        let f = |i: usize| match w[i] {
            u32::MAX => Format::default(),
            k => d.tabs[0].spans[k as usize].format.clone(),
        };
        for i in 0..4 {
            assert!(f(i).underline, "{i}");
            assert_eq!(f(i).size_pt, 20);
        }
        // Bold and the two colors were left as they were (mixed).
        assert!(f(0).bold && f(1).bold && !f(2).bold);
        assert_eq!((f(0).color, f(3).color), (1, 0));
        assert_eq!(f(4), Format::default(), "outside the selection");
        assert_eq!(d.selection, 5..5, "the caret stays where it was put");
        // A color picked over a mixed selection colors all of it.
        d.selection = 0..4;
        let mut c = d.font_choice();
        c.format.color = 4;
        d.apply_font_choice(&c);
        let w = winning_spans(&d.tabs[0].spans, 6);
        let color = |i: usize| d.tabs[0].spans[w[i] as usize].format.color;
        assert!((0..4).all(|i| color(i) == 4));
    }
    #[test]
    fn with_nothing_selected_the_font_dialog_sets_what_is_typed_next() {
        let mut d = Document::default();
        d.tabs[0].body = "abc".into();
        d.selection = 3..3;
        let mut c = d.font_choice();
        c.format.bold = true;
        c.format.highlight = 2;
        d.apply_font_choice(&c);
        assert!(d.format.bold);
        assert_eq!(d.format.highlight, 2);
        assert!(d.tabs[0].spans.is_empty(), "no text was restyled");
        // An unchanged dialog changes nothing at all.
        let before = d.format.clone();
        let c = d.font_choice();
        d.apply_font_choice(&c);
        assert_eq!(d.format, before);
    }
    #[test]
    fn local_sizes_follow_korean_typing_and_whole_memo_size_is_undoable() {
        let mut d = Document::default();
        d.tabs[0].body = "첫둘끝".into();
        let original = d.font_size;
        d.selection = 1..2;
        d.apply_size(19, false);
        d.toggle_format(2);
        d.selection = 2..2;
        let mut c = d.font_choice();
        c.font_size = 24.;
        d.apply_font_choice(&c);
        let t = &mut d.tabs[0];
        transform_spans(&t.body, "첫둘새끝", &mut t.spans, &d.format, 2..2);
        t.body = "첫둘새끝".into();
        let before = t.spans.clone();
        let effective = |at| {
            before
                .iter()
                .rev()
                .find(|s| s.range.contains(&at))
                .map(|s| s.format.size_pt)
        };
        assert_eq!(
            (effective(0), effective(1), effective(2), effective(3)),
            (None, Some(19), Some(18), None)
        );
        assert_eq!(d.font_size, original);
        d.add_tab();
        d.tabs[1].body = "다른 탭".into();
        d.apply_size(14, true);
        assert_eq!(d.font_size, 14. / 0.75);
        assert!(d.tabs[0].spans.iter().all(|s| s.format.size_pt == 0));
        assert!(d.tabs[0].spans.last().unwrap().format.underline);
        d.undo().unwrap();
        assert_eq!(d.font_size, original);
        assert_eq!(d.tabs[0].spans, before);
        d.redo().unwrap();
        assert_eq!(d.font_size, 14. / 0.75);
    }

    #[test]
    fn journal_editor_fits_short_drafts_and_caps_long_ones() {
        let ctx = egui::Context::default();
        let height = |lines: usize| {
            let mut h = 0.;
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.set_width(500.);
                    let mut doc = Document::default();
                    let mut body = "한 줄\n".repeat(lines);
                    doc.tabs[0].body = body.clone();
                    doc.toolbar_visible = true;
                    let start = ui.cursor().top();
                    journal_draft(ui, &mut body, &mut doc, lines);
                    h = ui.cursor().top() - start;
                });
            });
            h
        };
        assert_eq!(height(0), height(1));
        assert!(height(0) < 160.);
        assert!(height(7) > height(1));
        assert_eq!(height(20), height(100));
    }
    #[test]
    fn the_font_preview_shows_the_selected_line_or_a_sample() {
        let mut d = Document::default();
        d.tabs[0].body = "첫 줄여요\n둘째 줄".into();
        d.selection = 2..9;
        assert_eq!(d.font_choice().sample(&d), "줄여요");
        d.selection = 1..1;
        assert_eq!(d.font_choice().sample(&d), "가나다라 AaBbCc 123");
    }
    #[test]
    fn coloring_a_selection_keeps_its_bold_and_paints_the_layout() {
        let mut d = Document::default();
        d.tabs[0].body = "abcdef".into();
        d.tabs[0].spans.push(Span {
            range: 0..3,
            format: Format {
                bold: true,
                ..Default::default()
            },
        });
        d.selection = 1..5;
        d.paint_selection(false, 1);
        d.paint_selection(true, 2);
        let w = winning_spans(&d.tabs[0].spans, 6);
        let f = |i: usize| d.tabs[0].spans[w[i] as usize].format.clone();
        assert!(f(1).bold && f(1).color == 1 && f(1).highlight == 2);
        assert!(!f(3).bold && f(4).color == 1);
        assert_eq!(w[5], u32::MAX, "outside the selection: untouched");
        assert_eq!(w[0], 0);
        let font = FontId::proportional(14.);
        let job = layout(
            "abcdef",
            &d.tabs[0].spans,
            &Format::default(),
            font.clone(),
            font,
            Color32::BLACK,
        );
        assert_eq!(job.sections[2].format.color, TEXT_COLORS[1].1);
        assert_eq!(job.sections[2].format.background, HIGHLIGHTS[2].1);
        assert_eq!(job.sections[5].format.background, Color32::TRANSPARENT);
    }
    #[test]
    fn bold_after_coloring_keeps_colors_and_does_not_spread_them() {
        let mut d = Document::default();
        d.tabs[0].body = "red bold".into();
        d.selection = 0..3;
        d.paint_selection(false, 1);
        assert_eq!(
            d.format.color, 0,
            "a colored selection leaves the typing color"
        );
        d.selection = 4..8;
        d.toggle_format(0);
        d.selection = 0..3;
        d.toggle_format(0);
        let w = winning_spans(&d.tabs[0].spans, 8);
        let f = |i: usize| d.tabs[0].spans[w[i] as usize].format.clone();
        assert!(f(5).bold && f(5).color == 0, "'bold' is not red");
        assert!(
            f(1).bold && f(1).color == 1,
            "'red' keeps its color when bolded"
        );
    }
    thread_local! {
        /// Stands in for the clipboard's picture (`None`: no image, or text).
        pub(super) static CLIPBOARD_PICTURE: std::cell::RefCell<Option<Picture>> =
            const { std::cell::RefCell::new(None) };
        /// Stands in for the clipboard's HTML (`None`: no HTML).
        pub(crate) static CLIPBOARD_TEXT: std::cell::RefCell<Option<String>> =
            const { std::cell::RefCell::new(None) };
        pub(crate) static CLIPBOARD_HTML: std::cell::RefCell<Option<String>> =
            const { std::cell::RefCell::new(None) };
    }
    #[test]
    fn remap_cursor_moves_to_the_cut_point_when_a_leading_prefix_is_removed() {
        // "#프로젝트 " (5 chars incl. the trailing space) is stripped from the
        // front, as consume_body_project does. A cursor that was right after
        // the stripped prefix should land at the very start of what's left.
        let old = "#프로젝트 나머지내용";
        let new = "나머지내용";
        assert_eq!(remap_cursor(old, new, 5), 0);
        // A cursor further into the untouched tail keeps its relative
        // distance from the end.
        assert_eq!(
            remap_cursor(old, new, old.chars().count()),
            new.chars().count()
        );
    }
    #[test]
    fn remap_cursor_takes_a_position_past_the_end_for_the_end() {
        // The caret was left in a longer text, which another window or
        // another workspace has cut short since.
        assert_eq!(remap_cursor("abc", "xabc", 40), 4);
        assert_eq!(remap_cursor("", "가", 7), 0);
    }
    #[test]
    fn remap_cursor_keeps_a_position_inside_an_untouched_common_prefix() {
        let old = "안녕하세요 세계";
        let new = "안녕하세요 월드";
        // "안녕하세요 " is common to both; a cursor inside it is unaffected.
        assert_eq!(remap_cursor(old, new, 3), 3);
    }
    #[test]
    fn remap_cursor_clamps_a_position_inside_the_replaced_middle_region() {
        let old = "앞 가운데 뒤";
        let new = "앞 뒤";
        // "가운데" was removed from the middle; a cursor that was inside it
        // clamps to right after the common prefix ("앞 ").
        let inside = old.chars().position(|c| c == '운').unwrap();
        assert_eq!(remap_cursor(old, new, inside), 2);
    }
    #[test]
    fn project_tag_strip_remaps_a_live_cursor_instead_of_leaving_it_stale() {
        // Reproduces #62: typing "#프로젝트 " at the body's start and letting
        // the project-tag conversion strip that prefix (as desktop.rs's
        // consume_body_project does) must not leave the TextEdit's persisted
        // cursor pointing at a now-invalid char index in the shorter text,
        // which is what corrupted subsequent Hangul composition.
        let mut body = "#프로젝트 나머지내용".to_owned();
        let mut doc = Document::default();
        let id = "project_tag_cursor_test";
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(400., 300.));
        // First frame: render once so the TextEdit's state exists, then
        // place its cursor right after the "#프로젝트 " prefix (char index 5),
        // mimicking where the user's caret sits right after typing the
        // triggering space.
        let mut text_id = None;
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    // The TextEdit response's id is the editor's real
                    // `text_id` for the active tab, salted by the enclosing
                    // Ui's own id (unlike a bare `Id::new(id)`).
                    text_id = Some(show(ui, &mut body, &mut doc, id).id);
                });
            },
        );
        let text_id = text_id.unwrap();
        let mut state = egui::TextEdit::load_state(&ctx, text_id).unwrap_or_default();
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(5))));
        state.store(&ctx, text_id);
        // The project-tag conversion mutates the legacy body externally,
        // outside this editor, exactly like consume_body_project does.
        body.replace_range(.."#프로젝트 ".len(), "");
        // Next frame: content_impl must notice the external change and
        // remap the stale cursor rather than leave it at index 5 (now past
        // the end of the shrunk "나머지내용" selection start).
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    show(ui, &mut body, &mut doc, id);
                });
            },
        );
        let state = egui::TextEdit::load_state(&ctx, text_id).unwrap();
        let range = state.cursor.char_range().unwrap();
        assert_eq!(range.primary.index, 0);
        assert_eq!(range.secondary.index, 0);
        assert_eq!(body, "나머지내용");
    }
    #[test]
    fn picture_toolbar_drops_below_when_above_would_clip() {
        let clip_top = 40.;
        // Plenty of room above: the toolbar floats above the picture.
        let roomy = egui::Rect::from_min_size(egui::pos2(10., 100.), Vec2::new(200., 80.));
        let pos = picture_toolbar_pos(roomy, clip_top);
        assert_eq!(pos, roomy.left_top() - Vec2::new(0., 34.));
        // The picture sits right at the top of the scroll view: no room
        // above, so the toolbar drops below the picture instead.
        let at_top = egui::Rect::from_min_size(egui::pos2(10., 42.), Vec2::new(200., 80.));
        let pos = picture_toolbar_pos(at_top, clip_top);
        assert_eq!(pos, at_top.left_bottom() + Vec2::new(0., 2.));
    }
    #[test]
    fn tabs_keep_bodies_and_deleted_tab_content() {
        let mut d = Document::default();
        d.tabs[0].body = "처음".into();
        d.add_tab();
        d.tabs[1].body = "둘째".into();
        d.delete_tab(1);
        assert_eq!(d.tabs[0].body, "처음");
        assert_eq!(d.trash[0].body, "둘째");
        assert_eq!(d.active, 0);
    }
    #[test]
    fn html_table_keeps_multiline_cells_and_tracks_merges() {
        let html = "<table>\
            <tr><td colspan=\"2\">제목</td></tr>\
            <tr><td>첫 줄<br>둘째 줄</td><td>가\t나</td></tr>\
            </table>";
        let t = Table::from_html(html).expect("table parses");
        assert_eq!(t.cells.len(), 2);
        assert_eq!(
            t.cells[0].len(),
            2,
            "the grid stays rectangular underneath the merge"
        );
        assert_eq!(t.cells[0][0].text, "제목");
        assert_eq!(
            t.cells[0][0].col_span, 2,
            "colspan becomes a real merge, not two cells padded with blank text"
        );
        assert!(
            t.cells[0][1].covered,
            "the cell colspan covers is marked covered rather than holding its own blank text"
        );
        assert_eq!(
            t.cells[1][0].text, "첫 줄\n둘째 줄",
            "<br> becomes a newline instead of running the lines together"
        );
        assert_eq!(
            t.cells[1][1].text, "가\t나",
            "a tab inside a cell's own text is not mistaken for a column boundary"
        );
    }
    #[test]
    fn html_table_rowspan_covers_cells_in_later_rows() {
        let html = "<table>\
            <tr><td rowspan=\"2\">왼쪽</td><td>위</td></tr>\
            <tr><td>아래</td></tr>\
            </table>";
        let t = Table::from_html(html).expect("table parses");
        assert_eq!(t.cells.len(), 2);
        assert_eq!(t.cells[0][0].text, "왼쪽");
        assert_eq!(t.cells[0][0].row_span, 2);
        assert_eq!(
            t.cells[1].len(),
            2,
            "the row the rowspan reaches into still has both columns"
        );
        assert!(
            t.cells[1][0].covered,
            "the rowspan's covered cell carries no text of its own"
        );
        assert_eq!(t.cells[1][1].text, "아래");
    }
    #[test]
    fn non_table_html_falls_back_to_none() {
        assert!(Table::from_html("<p>표가 아니에요</p>").is_none());
    }
    #[test]
    fn enter_continues_the_level_and_an_empty_item_goes_up_a_level() {
        let apply = |text: &str, nl: usize| {
            let (range, with, caret) = enter_edit(text, nl)?;
            let mut t = text.to_owned();
            replace_chars(&mut t, range, &with);
            Some((t, caret))
        };
        // content: the next marker of the same level
        let t = "  1. 테스트\n";
        assert_eq!(
            apply(t, t.chars().count() - 1).unwrap().0,
            "  1. 테스트\n  2. "
        );
        let t = "  1. 테스트\n  2. ㅇㅇ\n    a) 내용\n";
        let n = t.chars().count() - 1;
        let (out, caret) = apply(t, n).unwrap();
        assert!(out.ends_with("    a) 내용\n    b) "));
        assert_eq!(caret, out.chars().count());
        // an empty item is replaced by the next number of the level above
        let t = "  1. 테스트\n  2. ㅇㅇ\n    a) 내용\n    b) \n";
        let n = t.chars().count() - 1;
        let (out, caret) = apply(t, n).unwrap();
        assert_eq!(out, "  1. 테스트\n  2. ㅇㅇ\n    a) 내용\n  3. ");
        assert_eq!(caret, out.chars().count());
        // two levels deep goes up one level at a time
        let t = "  1. 가\n    a) 나\n      i) 다\n      ii) \n";
        let n = t.chars().count() - 1;
        assert!(apply(t, n).unwrap().0.ends_with("      i) 다\n    b) "));
        // nothing above: the empty marker is removed; a plain line: nothing
        assert_eq!(apply("  1. \n", 5), Some((String::new(), 0)));
        assert_eq!(apply("끝\n  1. \n", 7).unwrap().0, "끝\n");
        assert!(apply("일반 문장\n", 5).is_none());
        // the whole example, one empty item after another
        let t = "1. dd\n  2. dd\n    a) dd\n      - dd\n      - \n";
        let n = t.chars().count() - 1;
        let (out, _) = apply(t, n).unwrap();
        assert!(out.ends_with("      - dd\n    b) "), "{out:?}");
        let (out, _) = apply(&format!("{out}\n"), out.chars().count()).unwrap();
        assert!(out.ends_with("      - dd\n  3. "), "{out:?}");
        let (out, caret) = apply(&format!("{out}\n"), out.chars().count()).unwrap();
        assert!(out.ends_with("      - dd\n"), "{out:?}");
        assert_eq!(caret, out.chars().count());
    }
    #[test]
    fn a_marker_typed_after_an_empty_item_replaces_it_one_level_deeper() {
        let mut t = "  1. 테스트\n  2. ㅇㅇ\n  3. a) ".to_string();
        let n = t.chars().count();
        let caret = normalize_outline_line(&mut t, n).unwrap();
        assert_eq!(t, "  1. 테스트\n  2. ㅇㅇ\n    a) ");
        assert_eq!(caret, t.chars().count());
        // the first marker of a memo is indented two spaces
        let mut t = "1. ".to_string();
        assert_eq!(normalize_outline_line(&mut t, 3), Some(5));
        assert_eq!(t, "  1. ");
        // already in place: nothing to do
        let mut t = "  1. a\n  2. ".to_string();
        let n = t.chars().count();
        assert!(normalize_outline_line(&mut t, n).is_none());
        // text after the marker is not a second marker
        let mut t = "  1. 가 ".to_string();
        let n = t.chars().count();
        assert!(normalize_outline_line(&mut t, n).is_none());
    }
    #[test]
    fn indentation_continues_same_level_and_returns_to_known_family() {
        assert_eq!(continuation("  1) 한글", 7), "\n  2) ");
        let mut t = "  1. 부모\n    a) 자식\n      2. ".to_string();
        let n = t.chars().count();
        normalize_outline_line(&mut t, n);
        assert!(t.ends_with("\n  2. "));
        let n = t.chars().count();
        outdent_line(&mut t, n);
        assert!(t.ends_with("\n2. "));
    }
    #[test]
    fn roman_and_alphabet_families_are_deterministic() {
        assert_eq!(next_marker("i)", "roman)"), "ii)");
        assert_eq!(next_marker("(iv)", "(roman)"), "(v)");
        assert_eq!(next_marker("h)", "alpha)"), "i)");
        assert_ne!(
            marker("i) x").unwrap().family,
            marker("h) x").unwrap().family
        );
        let roman = "  i) 하나\n  ii) 둘\n  iii) 셋\n  iv) 넷\n  v) 다섯";
        assert_eq!(continuation(roman, roman.chars().count()), "\n  vi) ");
        let alphabet = "  h) 여덟\n  i) 아홉";
        assert_eq!(continuation(alphabet, alphabet.chars().count()), "\n  j) ");
        assert_eq!(continuation("  i) 항목\n일반 문장", 17), "\n");
    }
    #[test]
    fn emoji_modifiers_take_no_room() {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        add_invisible_font(&mut fonts);
        ctx.set_fonts(fonts);
        let _ = ctx.run(Default::default(), |_| {});
        let width = |c: &egui::Context, s: &str| {
            c.fonts(|f| {
                f.layout_no_wrap(s.into(), FontId::proportional(14.), Color32::BLACK)
                    .size()
                    .x
            })
        };
        assert!((width(&ctx, "A\u{2764}\u{FE0F}B") - width(&ctx, "A\u{2764}B")).abs() < 0.5);
        assert!((width(&ctx, "\u{1F44D}\u{1F3FB}") - width(&ctx, "\u{1F44D}")).abs() < 0.5);
        assert!((width(&ctx, "A\u{200D}B") - width(&ctx, "AB")).abs() < 0.5);
        // Without it, a box is drawn for each.
        let plain = egui::Context::default();
        let _ = plain.run(Default::default(), |_| {});
        assert!(width(&plain, "A\u{FE0F}B") > width(&plain, "AB") + 1.);
    }
    #[test]
    fn unicode_shortcuts_do_not_split_korean_chars() {
        let s = "한글단어~~ ";
        let n = s.chars().count();
        let (r, rep, style) = shortcut_substitution(s, n).unwrap();
        let mut t = s.to_owned();
        replace_chars(&mut t, r, &rep);
        assert_eq!(t, "한글단어 ");
        assert_eq!(style, Some(0..4));
        let mut s = "안녕[] ".to_string();
        let (r, rep, _) = shortcut_substitution(&s, s.chars().count()).unwrap();
        replace_chars(&mut s, r, &rep);
        assert_eq!(s, "안녕☐ ");
    }
    #[test]
    fn table_edits_keep_rectangular_shape() {
        use crate::table_edit as te;
        let mut t = Table::from_tsv("가\t나\n다\t라");
        assert!(te::insert_col(&mut t, 1));
        assert!(te::insert_row(&mut t, 2));
        assert_eq!(t.cells.len(), 3);
        assert!(t.cells.iter().all(|r| r.len() == 3));
        assert!(te::delete_cols(&mut t, 1, 1));
        assert!(te::delete_rows(&mut t, 2, 2));
        assert_eq!(t.tsv(), "가\t나\n다\t라");
    }
    #[test]
    fn redo_restores_body_and_new_typing_discards_redo() {
        let mut d = Document::default();
        d.undo.push_body(0, String::new(), vec![], 0.);
        d.tabs[0].body = "한글 입력".into();
        d.undo().unwrap();
        assert_eq!(d.tabs[0].body, "");
        d.redo().unwrap();
        assert_eq!(d.tabs[0].body, "한글 입력");
        d.undo().unwrap();
        d.undo.push_body(0, String::new(), vec![], 0.5);
        d.tabs[0].body = "다른 입력".into();
        assert!(d.redo().is_none());
    }

    #[test]
    fn undo_walks_back_through_body_and_table_steps_in_order() {
        let mut d = Document::default();
        d.tabs[0].body = "처음".into();
        d.undo.push_body(0, String::new(), vec![], 0.0);
        d.tabs[0]
            .blocks
            .push(Block::Table(Table::from_tsv("가\t나")));
        let snap = Table::from_tsv("가\t나");
        if let Block::Table(t) = &mut d.tabs[0].blocks[0] {
            t.cells[0][0].text = "바뀜".into();
        }
        d.undo.push(
            "셀 편집",
            UndoKind::Table {
                tab: 0,
                bi: 0,
                table: snap,
            },
            5.0,
        );
        d.tabs[0].body = "처음 둘째".into();
        d.undo.push_body(0, "처음".into(), vec![], 9.0);
        assert_eq!(d.undo_steps(), 3);
        assert!(d.undo().unwrap().contains("#3"));
        assert_eq!(d.tabs[0].body, "처음");
        assert!(d.undo().unwrap().contains("셀 편집"));
        assert!(matches!(&d.tabs[0].blocks[0], Block::Table(t) if t.cells[0][0].text == "가"));
        assert!(d.undo().is_some());
        assert_eq!(d.tabs[0].body, "");
        assert!(d.undo().is_none());
    }
    #[test]
    fn typing_within_a_second_is_one_undo_step_and_clones_start_empty() {
        let mut u = UndoStack::default();
        u.push_body(0, "a".into(), vec![], 1.0);
        u.push_body(0, "ab".into(), vec![], 1.4);
        u.push_body(0, "abc".into(), vec![], 3.0);
        u.push_body(1, "x".into(), vec![], 3.1);
        assert_eq!(u.len(), 3);
        assert_eq!(u.clone().len(), 0);
    }
    #[test]
    fn undoing_a_table_paste_and_a_table_delete_restores_text_and_blocks() {
        let mut d = Document::default();
        let caret = d.tabs[0].insert_table(0..0, Table::from_tsv("가\t나"));
        assert_eq!(caret, 1);
        let id = match &d.tabs[0].blocks[0] {
            Block::Table(t) => t.id,
            _ => unreachable!(),
        };
        d.undo.push(
            "표 붙여넣기",
            UndoKind::TableInserted {
                tab: 0,
                id,
                text: String::new(),
                spans: vec![],
            },
            0.0,
        );
        d.undo().unwrap();
        assert!(d.tabs[0].blocks.is_empty() && d.tabs[0].body.is_empty());
        let t = Table::from_tsv("다");
        d.undo.push(
            "표 삭제",
            UndoKind::TableDeleted {
                tab: 0,
                bi: 0,
                table: t,
                text: "본문".into(),
                spans: vec![],
            },
            1.0,
        );
        d.undo().unwrap();
        assert_eq!(d.tabs[0].blocks.len(), 1);
        assert_eq!(d.tabs[0].body, "본문");
    }
    #[test]
    fn spans_follow_unicode_insertions() {
        let mut s = vec![Span {
            range: 2..4,
            format: Format {
                strike: true,
                ..Default::default()
            },
        }];
        let plain = Format::default();
        transform_spans("가나다라", "한글가나다라", &mut s, &plain, NOWHERE);
        assert_eq!(s[0].range, 4..6);
    }
    #[test]
    fn deleting_the_first_or_last_tab_never_revives_its_content() {
        let mut d = Document::default();
        d.tabs[0].body = "첫 탭".into();
        d.add_tab();
        d.tabs[1].body = "남은 탭".into();
        d.delete_tab(0);
        assert_eq!(d.tabs[0].body, "남은 탭");
        assert_eq!(d.trash[0].body, "첫 탭");
        let legacy = d.tabs[0].body.clone();
        assert_eq!(legacy, "남은 탭");
        d.delete_tab(0);
        assert_eq!(d.tabs.len(), 1);
        assert!(d.tabs[0].body.is_empty());
        assert_eq!(d.trash[1].body, "남은 탭");
    }
    #[test]
    fn formatting_selection_does_not_change_unselected_text() {
        let mut d = Document::default();
        d.tabs[0].body = "처음 선택 나중".into();
        d.selection = 3..5;
        d.toggle_format(2);
        assert!(d.tabs[0].spans[0].format.underline);
        assert_eq!(d.tabs[0].spans[0].range, 3..5);
        let font = FontId::proportional(14.);
        let job = layout(
            &d.tabs[0].body,
            &d.tabs[0].spans,
            &Format::default(),
            font.clone(),
            font,
            Color32::BLACK,
        );
        assert_eq!(job.sections[0].format.underline, Stroke::NONE);
        assert_ne!(job.sections[3].format.underline, Stroke::NONE);
        assert_eq!(job.sections[6].format.underline, Stroke::NONE);
    }
    #[test]
    fn compact_sticker_keeps_tabs_below_two_tool_rows_inside_viewport() {
        let ctx = egui::Context::default();
        let mut doc = Document::default();
        let mut text = "짧은 메모".to_string();
        let mut bottom = 0.;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::splat(360.),
            )),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.inner_margin(14.))
                .show(ctx, |ui| {
                    ui.add_space(96.);
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        show(ui, &mut text, &mut doc, "sticker_test");
                        bottom = ui.cursor().top();
                    });
                });
        });
        assert!(
            bottom < 350.,
            "footer bottom {bottom} exceeds the compact sticker"
        );
    }
    #[test]
    fn search_selection_targets_the_requested_tab_without_replacing_first_body() {
        let ctx = egui::Context::default();
        let mut doc = Document::default();
        let mut body = "첫 탭 원문".to_owned();
        doc.add_tab();
        doc.tabs[1].body = "둘째 탭의 검색어".into();
        doc.active = 0;
        doc.requested_tab = Some(1);
        doc.requested_selection = Some(2..5);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                show(ui, &mut body, &mut doc, "requested_tab_test");
            });
        });
        assert_eq!(doc.active, 1);
        assert_eq!(doc.selection, 2..5);
        assert_eq!(body, "첫 탭 원문");
        assert!(doc.requested_tab.is_none());
        assert!(doc.requested_selection.is_none());
    }
    #[test]
    fn a_footer_message_goes_away_by_itself() {
        let ctx = egui::Context::default();
        let mut doc = Document::default();
        let frame = |doc: &mut Document, time: f64| {
            let input = egui::RawInput {
                time: Some(time),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    footer(ui, doc, "status_test", 0., false);
                });
            });
        };
        doc.status = "되돌릴 내용이 없어요".into();
        frame(&mut doc, 1.);
        frame(&mut doc, 1. + STATUS_SECS - 0.5);
        assert_eq!(doc.status, "되돌릴 내용이 없어요", "still within its time");
        // A new message starts its own time.
        doc.status = "이미지를 복사했어요".into();
        frame(&mut doc, 1. + STATUS_SECS + 0.5);
        assert_eq!(doc.status, "이미지를 복사했어요");
        frame(&mut doc, 2. + 2. * STATUS_SECS);
        assert!(doc.status.is_empty(), "gone after its time");
    }
    #[test]
    fn a_right_click_finds_the_web_address_under_it() {
        let text = "참고 https://a.com/x, 끝 http://b.kr";
        let at = |s: &str| text[..text.find(s).unwrap()].chars().count();
        let a = Some("https://a.com/x".to_owned());
        assert_eq!(url_at(text, at("https") + 3), a, "inside");
        assert_eq!(url_at(text, at("https")), a, "first letter");
        assert_eq!(url_at(text, at("x,")), a, "last letter");
        assert_eq!(
            url_at(text, at(", 끝")),
            a,
            "right after it, before the comma"
        );
        assert_eq!(url_at(text, at(" 끝") + 1), None, "next word");
        assert_eq!(url_at(text, at("참고")), None, "plain word");
        let end = text.chars().count();
        assert_eq!(
            url_at(text, end),
            Some("http://b.kr".into()),
            "at the very end"
        );
        assert_eq!(url_at("", 0), None);
        assert_eq!(url_at("a  b", 2), None, "between spaces");
        // Copied from a web page: letters without a width behind it.
        assert_eq!(url_at("https://a.com/x\u{200B}\u{FEFF}, 끝", 3), a);
        assert_eq!(url_at("\u{FEFF}https://a.com/x 끝", 3), a, "and before it");
        // A picture or a table right behind it is no part of it.
        let text = format!("https://a.com/x{}설명", placeholder(0));
        assert_eq!(url_at(&text, 3), a);
        assert_eq!(url_at(&text, 15), a, "right after it");
        assert_eq!(url_at(&text, 17), None, "behind the picture");
        let text = format!("설명{}https://a.com/x", placeholder(0));
        assert_eq!(url_at(&text, 5), a, "right behind a picture");
        let font = FontId::proportional(14.);
        let ink = Color32::BLACK;
        let job = layout(&text, &[], &Format::default(), font.clone(), font, ink);
        let blue = job.sections.iter().map(|s| s.format.color != ink);
        let as_shown: Vec<bool> = (0..text.chars().count()).map(|k| k > 2).collect();
        assert_eq!(blue.collect::<Vec<_>>(), as_shown);
    }
    #[test]
    fn select_all_from_the_menu_stays_on_the_tab_shown() {
        let ctx = egui::Context::default();
        let mut doc = Document::default();
        let mut body = "첫 탭".to_owned();
        doc.add_tab();
        doc.tabs[1].body = "둘째 탭 전체".into();
        assert_eq!(doc.active, 1);
        doc.select_all();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                show(ui, &mut body, &mut doc, "select_all_test");
            });
        });
        assert_eq!(doc.active, 1);
        assert_eq!(doc.selection, 0.."둘째 탭 전체".chars().count());
    }
    #[test]
    fn saved_rich_view_keeps_the_comment_and_formats_immutable() {
        let ctx = egui::Context::default();
        let mut doc = Document::default();
        doc.tabs[0].body = "읽기 전용 댓글".into();
        doc.tabs[0].spans.push(Span {
            range: 0..2,
            format: Format {
                underline: true,
                ..Default::default()
            },
        });
        doc.tabs[0]
            .blocks
            .push(Block::Table(Table::from_tsv("가\t나\n다\t라")));
        let before = doc.tabs[0].body.clone();
        let spans = doc.tabs[0].spans.len();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                view(ui, &before, &doc, "comment_view_test");
            });
        });
        assert_eq!(doc.tabs[0].body, before);
        assert_eq!(doc.tabs[0].spans.len(), spans);
        assert!(doc.tabs[0].spans[0].format.underline);
        assert_eq!(doc.active, 0);
        assert!(matches!(&doc.tabs[0].blocks[0],Block::Table(t) if t.tsv()=="가\t나\n다\t라"));
    }
    #[test]
    fn icon_toolbar_fits_one_row_and_wraps_without_visible_text_controls() {
        for (width, max_height) in [(360., 32.), (200., 64.)] {
            let ctx = egui::Context::default();
            let mut doc = Document::default();
            let mut height = 0.;
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        Vec2::new(width, 360.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE.inner_margin(14.))
                        .show(ctx, |ui| {
                            height = toolbar(ui, &mut doc, Id::new("icon_toolbar_test"), true)
                                .rect
                                .height();
                        });
                },
            );
            assert!(
                height <= max_height,
                "toolbar at width {width} used {height} px"
            );
            // Only the font size number is drawn as text, as the design asks.
            assert!(
                !output.shapes.iter().any(|s| matches!(&s.shape,
                    egui::Shape::Text(t) if !t.galley.job.text.chars().all(|c| c.is_ascii_digit()))),
                "closed toolbar contains a text control"
            );
            assert_eq!(
                toolbar_height(width - 28., TOOLS.len()),
                if width == 360. { 28. } else { 58. }
            );
        }
    }
    #[test]
    fn split_footer_stays_at_panel_bottom_without_consuming_body_scroll_height() {
        let ctx = egui::Context::default();
        let mut doc = Document::default();
        let mut text = "본문\n".repeat(40);
        let mut footer_rect = egui::Rect::NOTHING;
        let mut body_rect = egui::Rect::NOTHING;
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::splat(360.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::TopBottomPanel::bottom("separate_footer")
                    .default_height(80.)
                    .frame(egui::Frame::NONE.inner_margin(8.))
                    .show(ctx, |ui| {
                        footer_rect = footer(ui, &mut doc, "split_memo", 32., false).0.rect;
                    });
                egui::CentralPanel::default().show(ctx, |ui| {
                    body_rect = ui.available_rect_before_wrap();
                    content(ui, &mut text, &mut doc, "split_memo");
                });
            },
        );
        assert!(
            footer_rect.bottom() >= 345. && footer_rect.bottom() <= 360.,
            "footer {footer_rect:?}, body {body_rect:?}"
        );
        assert!(
            footer_rect.height() < 100.,
            "compact footer became taller than expected: {footer_rect:?}"
        );
        assert!(
            body_rect.bottom() <= footer_rect.top(),
            "body and pinned footer overlap"
        );
        assert_eq!(text.lines().count(), 40);
    }
    #[test]
    fn footer_first_tab_delete_cannot_revive_legacy_content_in_separate_body() {
        let ctx = egui::Context::default();
        let mut doc = Document::default();
        let mut legacy = "지워진 첫 본문".to_owned();
        doc.tabs[0].body = legacy.clone();
        doc.add_tab();
        doc.tabs[1].body = "살아 있는 본문".into();
        doc.delete_tab(0);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::TopBottomPanel::bottom("delete_footer").show(ctx, |ui| {
                footer(ui, &mut doc, "delete_memo", 0., false);
            });
            egui::CentralPanel::default().show(ctx, |ui| {
                content(ui, &mut legacy, &mut doc, "delete_memo");
            });
        });
        assert_eq!(legacy, "살아 있는 본문");
        assert_eq!(doc.tabs[0].body, "살아 있는 본문");
        assert_eq!(doc.trash[0].body, "지워진 첫 본문");
    }
    #[test]
    fn wrapped_tools_stay_inside_a_bottom_up_inline_preview() {
        for width in [220., 260., 300.] {
            let ctx = egui::Context::default();
            let mut doc = Document::default();
            let mut bounds = egui::Rect::NOTHING;
            let mut tools = egui::Rect::NOTHING;
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        Vec2::new(width, 240.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE.inner_margin(20.))
                        .show(ctx, |ui| {
                            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                                bounds = ui.max_rect();
                                tools = toolbar(ui, &mut doc, Id::new("inline_tools_bounds"), true)
                                    .rect;
                            });
                        });
                },
            );
            assert!(
                bounds.expand(0.5).contains_rect(tools),
                "width={width}: tools={tools:?}, bounds={bounds:?}"
            );
        }
    }
    #[test]
    fn status_line_footer_keeps_tools_tabs_and_body_inside_active_and_passive_bounds() {
        let mut errors = vec![];
        for (active, width, base_height) in
            [(true, 360., 92.), (true, 320., 122.), (false, 360., 48.)]
        {
            let ctx = egui::Context::default();
            if let Ok(bytes) = std::fs::read("C:/Windows/Fonts/malgun.ttf") {
                let mut fonts = egui::FontDefinitions::default();
                fonts.font_data.insert(
                    "actual_windows_malgun".into(),
                    egui::FontData::from_owned(bytes).into(),
                );
                fonts
                    .families
                    .get_mut(&FontFamily::Proportional)
                    .unwrap()
                    .insert(0, "actual_windows_malgun".into());
                ctx.set_fonts(fonts);
            }
            ctx.style_mut(|s| {
                s.spacing.item_spacing = Vec2::splat(8.);
                s.spacing.button_padding = Vec2::new(9., 6.);
                s.text_styles
                    .insert(egui::TextStyle::Button, FontId::proportional(15.));
                s.text_styles
                    .insert(egui::TextStyle::Small, FontId::proportional(12.));
            });
            let mut doc = Document {
                toolbar_visible: active,
                status: "이미지 처리 안내가 긴 한 줄로 표시돼요".into(),
                ..Default::default()
            };
            let mut legacy = "원본 본문\n".repeat(30);
            let original = legacy.clone();
            let mut bounds = egui::Rect::NOTHING;
            let mut footer_rect = egui::Rect::NOTHING;
            let mut body = egui::Rect::NOTHING;
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        Vec2::new(width, 360.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    let small_font = egui::TextStyle::Small.resolve(&ctx.style());
                    let status_height = ctx.fonts(|f| f.row_height(&small_font)) + 4.;
                    egui::TopBottomPanel::bottom("status_footer")
                        .exact_height(base_height + status_height)
                        .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(12, 6)))
                        .show(ctx, |ui| {
                            bounds = ui.max_rect().intersect(ui.clip_rect());
                            footer_rect = footer(
                                ui,
                                &mut doc,
                                "status_document",
                                if active { 32. } else { 0. },
                                false,
                            )
                            .0
                            .rect;
                        });
                    egui::CentralPanel::default().show(ctx, |ui| {
                        body = ui.available_rect_before_wrap();
                        content(ui, &mut legacy, &mut doc, "status_document");
                    });
                },
            );
            if !bounds.expand(0.5).contains_rect(footer_rect) {
                errors.push(format!(
                    "active={active} width={width}: footer={footer_rect:?}, bounds={bounds:?}"
                ));
            }
            if body.bottom() > footer_rect.top() {
                errors.push(format!(
                    "active={active} width={width}: body overlaps footer"
                ));
            }
            assert_eq!(legacy, original);
        }
        assert!(errors.is_empty(), "{}", errors.join("\n"));
    }
}
#[cfg(test)]
mod inline_picture_tests {
    use super::*;
    #[test]
    fn non_fit_images_can_exceed_body_width_without_changing_fit_behavior() {
        let size = PictureSize {
            key: 'x',
            width: 1000.,
            ratio: 0.5,
            fit: false,
        };
        assert_eq!(size.at(320.), Vec2::new(1000., 500.));
        assert_eq!(
            PictureSize { fit: true, ..size }.at(320.),
            Vec2::new(316., 158.)
        );
    }
    fn picture(w: usize, h: usize) -> Picture {
        Picture {
            id: 0,
            instance: new_block_instance(),
            name: "test".into(),
            pixels: vec![255; w * h * 4],
            gif: None,
            width: w,
            height: h,
            scale: 1.,
            fit: false,
            file: String::new(),
            texture: None,
            texture_used: 0.,
        }
    }
    #[test]
    fn pasted_picture_sits_in_the_text_and_follows_deletion() {
        let mut tab = Tab::new("본문".into());
        tab.body = "앞뒤".into();
        let caret = tab.insert_picture(1..1, picture(40, 20));
        assert_eq!(caret, 2);
        assert_eq!(tab.body.chars().count(), 3);
        assert!(is_picture(tab.body.chars().nth(1).unwrap()));
        assert!(tab.shows(&tab.blocks[0]));
        assert_eq!(strip_pictures(&tab.body), "앞뒤");
        let second = tab.insert_picture(3..3, picture(10, 10));
        assert_eq!(second, 4);
        assert_ne!(tab.body.chars().nth(1), tab.body.chars().nth(3));
        // Deleting the placeholder hides the picture from the note and its collections.
        replace_chars(&mut tab.body, 1..2, "");
        assert!(!tab.shows(&tab.blocks[0]));
        assert!(tab.shows(&tab.blocks[1]));
    }
    #[test]
    fn a_wrapped_fit_picture_is_drawn_below_the_text_before_it() {
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |_| {});
        let mut tab = Tab::new("본문".into());
        tab.body = "가나다라마바사아자차카타파하".into();
        let at = tab.body.chars().count();
        let mut p = picture(400, 200);
        p.fit = true;
        tab.insert_picture(at..at, p);
        let font = FontId::proportional(14.);
        let ratio = ctx.fonts(|f| f.glyph_width(&FontId::proportional(100.), '\u{3000}')) / 100.;
        let mut job = layout(
            &tab.body,
            &[],
            &Format::default(),
            font.clone(),
            font,
            Color32::BLACK,
        );
        let wrap = 200.;
        job.wrap.max_width = wrap;
        let sizes = picture_sizes(&tab, 1.);
        inline_pictures(&mut job, &sizes, wrap, ratio);
        let galley = ctx.fonts(|f| f.layout_job(job));
        assert!(galley.rows.len() >= 2, "the picture wraps onto its own row");
        let text_bottom = galley.rows[0].rect.max.y;
        let rect = picture_rect(&galley, at, sizes[0].at(wrap));
        assert!(
            rect.min.y >= text_bottom - 0.5,
            "{rect:?} overlaps text ending at {text_bottom}"
        );
    }
    #[test]
    fn layout_reserves_the_picture_size_and_keeps_byte_ranges_valid() {
        let mut tab = Tab::new("본문".into());
        tab.body = "가".into();
        tab.insert_picture(1..1, picture(80, 40));
        tab.body.push('나');
        let sizes = picture_sizes(&tab, 1.);
        let font = FontId::proportional(14.);
        let mut job = layout(
            &tab.body,
            &[],
            &Format::default(),
            font.clone(),
            font,
            Color32::BLACK,
        );
        inline_pictures(&mut job, &sizes, 300., 1.);
        assert_eq!(job.text, "가\u{3000}나");
        for s in &job.sections {
            assert!(job.text.get(s.byte_range.clone()).is_some());
        }
        let image = &job.sections[1].format;
        assert_eq!(image.font_id.size, 80.);
        assert_eq!(image.line_height, Some(44.));
        assert_eq!(image.color, Color32::TRANSPARENT);
        // Fit-to-width follows the wrap width.
        if let Block::Picture(p) = &mut tab.blocks[0] {
            p.fit = true;
        }
        let fit = picture_sizes(&tab, 1.)[0].at(201.);
        assert_eq!(fit, Vec2::new(196., 98.));
    }
    #[test]
    fn writing_here_and_there_adds_no_formats_that_change_nothing() {
        let (plain, bold) = (
            Format::default(),
            Format {
                bold: true,
                ..Default::default()
            },
        );
        let (mut text, mut spans) = ("가나다라마바사".to_owned(), vec![]);
        let mut write = |at: usize, word: &str, spans: &mut Vec<Span>, format: &Format| {
            let before = text.clone();
            replace_chars(&mut text, at..at, word);
            transform_spans(&before, &text, spans, format, at..at);
            text.clone()
        };
        for at in [3, 1, 6, 0, 9] {
            write(at, "x", &mut spans, &plain);
        }
        assert!(spans.is_empty(), "plain text in plain text: {spans:?}");
        write(2, "굵게", &mut spans, &bold);
        write(4, "더", &mut spans, &bold);
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].range, 2..5);
        // Plain letters inside bold ones have to say so.
        write(3, "얇게", &mut spans, &plain);
        assert_eq!(spans.len(), 2);
        assert_eq!((spans[1].range.clone(), &spans[1].format), (3..5, &plain));
        write(4, "또", &mut spans, &plain);
        assert_eq!(spans.len(), 2);
        assert_eq!(
            (spans[0].range.clone(), spans[1].range.clone()),
            (2..8, 3..6)
        );
    }

    #[test]
    fn plain_text_and_title_inference_skip_picture_placeholders() {
        let mut doc = Document::default();
        doc.tabs[0].insert_picture(0..0, picture(4, 4));
        let body = doc.tabs[0].body.clone() + "제목 줄\n본문";
        assert_eq!(doc.plain_text(&body), "제목 줄\n본문");
        let mut title = String::new();
        crate::desktop::infer_title(&mut title, &body);
        assert_eq!(title, "제목 줄");
        assert_eq!(body.chars().filter(|c| is_picture(*c)).count(), 1);
        assert!(body.ends_with("본문"));
    }
}
#[cfg(test)]
mod inline_table_tests {
    use super::tests::CLIPBOARD_HTML;
    use super::*;
    #[test]
    fn pasted_table_sits_in_the_text_and_follows_deletion() {
        let mut tab = Tab::new("본문".into());
        tab.body = "앞뒤".into();
        let table = Table::new(2, 2);
        let caret = tab.insert_table(1..1, table);
        assert_eq!(caret, 2);
        assert_eq!(tab.body.chars().count(), 3);
        assert!(is_picture(tab.body.chars().nth(1).unwrap()));
        assert!(tab.shows(&tab.blocks[0]));
        assert_eq!(strip_pictures(&tab.body), "앞뒤");
        // Deleting the placeholder hides the table from the note, the same
        // way it would a picture — it is removed with the surrounding text,
        // not left behind as an orphaned block.
        replace_chars(&mut tab.body, 1..2, "");
        assert!(!tab.shows(&tab.blocks[0]));
    }
    fn ui_frame(
        ctx: &egui::Context,
        doc: &mut Document,
        body: &mut String,
        events: Vec<egui::Event>,
        time: f64,
    ) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(700., 500.),
            )),
            events,
            time: Some(time),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                show(ui, body, doc, "tbl_ui_test");
            });
        });
    }
    /// A memo whose body has the keyboard focus, after two frames.
    fn focused_memo(body: &str) -> (egui::Context, Document, String) {
        let ctx = egui::Context::default();
        let mut doc = Document::default();
        let mut body = body.to_owned();
        let end = body.chars().count();
        doc.requested_selection = Some(end..end);
        ui_frame(&ctx, &mut doc, &mut body, vec![], 0.);
        ui_frame(&ctx, &mut doc, &mut body, vec![], 0.2);
        (ctx, doc, body)
    }
    fn tables_in(doc: &Document) -> usize {
        doc.tabs[0]
            .blocks
            .iter()
            .filter(|b| matches!(b, Block::Table(t) if doc.tabs[0].shows(b) && t.positioned))
            .count()
    }
    #[test]
    fn text_around_a_copied_table_keeps_its_order() {
        let (ctx, mut doc, mut body) = focused_memo("메모 ");
        CLIPBOARD_HTML.with(|h| {
            *h.borrow_mut() = Some(
                "<p>앞 문단</p><table><tr><td>가</td><td>나</td></tr>\
                 <tr><td>다</td><td>라</td></tr></table><p>뒤 문단</p>"
                    .into(),
            )
        });
        let plain = "앞 문단\n가\t나\n다\t라\n뒤 문단".to_owned();
        ui_frame(
            &ctx,
            &mut doc,
            &mut body,
            vec![egui::Event::Paste(plain)],
            0.4,
        );
        CLIPBOARD_HTML.with(|h| *h.borrow_mut() = None);
        assert_eq!(tables_in(&doc), 1, "one table");
        let text = strip_pictures(&doc.tabs[0].body);
        assert_eq!(
            text, "메모 앞 문단\n\n뒤 문단",
            "text before and after, in order"
        );
        let at = doc.tabs[0].body.chars().position(is_picture).unwrap();
        let before: String = doc.tabs[0].body.chars().take(at).collect();
        assert!(before.ends_with("앞 문단\n"));
        doc.undo().unwrap();
        assert_eq!(doc.tabs[0].body, "메모 ");
    }
    /// The menu of a right click hands over the text as Windows keeps it.
    #[test]
    fn pasted_lines_end_like_written_ones() {
        let (ctx, mut doc, mut body) = focused_memo("앞\n");
        let paste = vec![egui::Event::Paste("한 줄\r\n두 줄\r\n".into())];
        ui_frame(&ctx, &mut doc, &mut body, paste, 0.4);
        assert_eq!(doc.tabs[0].body, "앞\n한 줄\n두 줄\n");
        // PowerPoint and Word have others for a line inside a paragraph, and
        // web pages have some of their own.
        let (ctx, mut doc, mut body) = focused_memo("");
        let text = "제목\u{B}부제\r\n\r\n쪽\u{C}끝\u{2028}줄\u{2029}글\u{85}끝\r";
        let paste = vec![egui::Event::Paste(text.into())];
        ui_frame(&ctx, &mut doc, &mut body, paste, 0.4);
        assert_eq!(doc.tabs[0].body, "제목\n부제\n\n쪽\n끝\n줄\n글\n끝\n");
    }
    /// Their letters are for this program only: elsewhere, and in the font
    /// for signs, they are something else.
    #[test]
    fn the_places_of_pictures_and_tables_are_neither_copied_nor_seen() {
        let picture = Picture::from_rgba(0, "p".into(), vec![9; 16], [2, 2], 1., false);
        let mut tab = Document::default();
        tab.tabs[0].body = "http://a.b뒤 굵게".into();
        tab.tabs[0].insert_picture(10..10, picture);
        tab.tabs[0].insert_table(12..12, Table::new(1, 1));
        let body = tab.tabs[0].body.clone();
        assert_eq!(body.chars().filter(|c| is_picture(*c)).count(), 2);
        let bold = Format {
            bold: true,
            ..Default::default()
        };
        tab.tabs[0].spans = vec![Span {
            range: 14..16,
            format: bold,
        }];
        let (ctx, mut doc, mut written) = focused_memo("");
        doc.tabs[0] = tab.tabs[0].clone();
        written.clone_from(&body);
        doc.select_all();
        ui_frame(&ctx, &mut doc, &mut written, vec![], 0.4);
        let mut copied = vec![];
        let mut seen = vec![];
        for (n, events) in [vec![egui::Event::Copy], vec![]].into_iter().enumerate() {
            let input = egui::RawInput {
                events,
                time: Some(0.6 + n as f64),
                ..Default::default()
            };
            let out = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    if n == 0 {
                        show(ui, &mut written, &mut doc, "tbl_ui_test");
                    } else {
                        view(ui, &body, &tab, "comment");
                    }
                });
            });
            for command in out.platform_output.commands {
                if let egui::OutputCommand::CopyText(text) = command {
                    copied.push(text);
                }
            }
            if n == 1 {
                seen.extend(out.shapes.into_iter().filter_map(|s| match s.shape {
                    egui::Shape::Text(t) => Some(t.galley.clone()),
                    _ => None,
                }));
            }
        }
        // The address is still one of its own.
        assert_eq!(copied, ["http://a.b 뒤  굵게"]);
        let text = seen.first().expect("the comment is drawn");
        assert_eq!(text.text(), "http://a.b 뒤  굵게");
        let sections = text.job.sections.iter();
        let bold: Vec<bool> = sections
            .map(|s| s.format.extra_letter_spacing > 0.)
            .collect();
        assert_eq!(bold.iter().position(|b| *b), Some(14));
        // A picture alone is no text: what was copied before stays.
        assert!(text_to_copy("\u{E000}\n").is_none());
        assert_eq!(text_to_copy(" ").as_deref(), Some(" "));
    }
    /// A memo's table has a hundred rows at most.
    #[test]
    fn a_sheet_larger_than_a_table_is_pasted_whole_as_text() {
        let sheet = |rows: usize| -> String {
            let row = |r: usize| format!("{r}\t값 {r}");
            (0..rows).map(row).collect::<Vec<_>>().join("\n")
        };
        for (rows, tables) in [(100, 1), (150, 0)] {
            let (ctx, mut doc, mut body) = focused_memo("");
            let paste = vec![egui::Event::Paste(sheet(rows))];
            ui_frame(&ctx, &mut doc, &mut body, paste, 0.4);
            assert_eq!(tables_in(&doc), tables, "{rows} rows");
            if tables == 0 {
                assert_eq!(doc.tabs[0].body, sheet(rows));
                assert_eq!(doc.status, "표가 커서 글로 붙였어요");
            }
        }
        // With its markup, as Excel gives it.
        let (ctx, mut doc, mut body) = focused_memo("");
        let row = |r: usize| format!("<tr><td>{r}</td><td>값 {r}</td></tr>");
        let html = (0..150).map(row).collect::<String>();
        CLIPBOARD_HTML.with(|h| *h.borrow_mut() = Some(format!("<table>{html}</table>")));
        let paste = vec![egui::Event::Paste(sheet(150))];
        ui_frame(&ctx, &mut doc, &mut body, paste, 0.4);
        CLIPBOARD_HTML.with(|h| *h.borrow_mut() = None);
        assert_eq!((tables_in(&doc), &doc.tabs[0].body), (0, &sheet(150)));
        // The markup of such a sheet is not even read.
        let (ctx, mut doc, mut body) = focused_memo("");
        let other = "<table><tr><td>a</td><td>b</td></tr></table>";
        CLIPBOARD_HTML.with(|h| *h.borrow_mut() = Some(other.into()));
        let paste = vec![egui::Event::Paste(sheet(150))];
        ui_frame(&ctx, &mut doc, &mut body, paste, 0.4);
        CLIPBOARD_HTML.with(|h| *h.borrow_mut() = None);
        assert_eq!((tables_in(&doc), &doc.tabs[0].body), (0, &sheet(150)));
        // Into a table goes what fits, and it is told.
        let (mut t, src) = (Table::new(3, 2), Table::from_tsv(&sheet(150)));
        let area = crate::table_edit::paste_table(&mut t, 1, 0, &src, true);
        assert!(pasted_note(&src, &sheet(150), area).contains("100줄"));
        let src = Table::from_tsv(&sheet(5));
        let area = crate::table_edit::paste_table(&mut Table::new(3, 2), 1, 0, &src, true);
        assert_eq!(pasted_note(&src, &sheet(5), area), "표에 붙여넣었어요");
    }
    #[test]
    fn a_link_can_be_read_wherever_the_text_can() {
        let light = |c: Color32| {
            let part = |v: u8| (v as f32 / 255.).powf(2.2);
            0.2126 * part(c.r()) + 0.7152 * part(c.g()) + 0.0722 * part(c.b())
        };
        let contrast = |a: Color32, b: Color32| {
            let (a, b) = (light(a), light(b));
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        };
        let ink = Color32::from_rgb(44, 43, 40);
        // The memos' own colors, and the deepest a project can give.
        let deep = [[236, 106, 106], [116, 144, 226], [147, 166, 146]];
        let deep = deep.map(|[r, g, b]| Color32::from_rgb(r, g, b));
        for paper in crate::PALETTE.into_iter().chain(deep) {
            let at = contrast(link_color(ink), paper);
            assert!(at > 2.6, "{at} on {paper:?}");
        }
        let (light_ink, dark_paper) = (Color32::from_gray(230), Color32::from_gray(32));
        assert!(contrast(link_color(light_ink), dark_paper) > 6.);
        // Highlighters are bright on every paper.
        for ink in [ink, light_ink] {
            for (k, (name, paper)) in HIGHLIGHTS.iter().enumerate().skip(1) {
                let format = Format {
                    highlight: k as u8,
                    ..Default::default()
                };
                let font = FontId::proportional(14.);
                let link = layout("https://a.b", &[], &format, font.clone(), font, ink);
                let link = link.sections[0].format.color;
                assert!(contrast(link, *paper) > 4.5, "{link:?} on {name}");
            }
        }
    }
    /// The text does not tell which of several equal letters is new, or was
    /// taken out, nor that one was written over by its like.
    #[test]
    fn a_letter_has_the_format_it_was_written_with_also_among_equal_ones() {
        let key = |key, modifiers| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let write = |text: &str| egui::Event::Text(text.into());
        let (none, ctrl) = (Modifiers::NONE, Modifiers::CTRL);
        // The bold letters, what is selected, and which are bold after it;
        // what is written is plain.
        for (text, bold, selected, event, after, now) in [
            ("가나나다", 1..3, 1..1, write("나"), "가나나나다", 2..4),
            (
                "가나나다",
                1..2,
                1..1,
                key(Key::Delete, none),
                "가나다",
                0..0,
            ),
            (
                "가나나다",
                1..2,
                3..3,
                key(Key::Backspace, none),
                "가나다",
                1..2,
            ),
            (
                "가나나다",
                2..3,
                2..2,
                key(Key::Backspace, none),
                "가나다",
                1..2,
            ),
            (
                "가가가나",
                2..3,
                2..2,
                key(Key::Backspace, ctrl),
                "가나",
                0..1,
            ),
            ("20일, 21일", 0..3, 0..2, write("2"), "2일, 21일", 1..2),
            ("올해 2026", 3..7, 3..7, write("2027"), "올해 2027", 0..0),
            ("올해 2026", 3..7, 3..7, egui::Event::Cut, "올해 ", 0..0),
        ] {
            let what = format!("{event:?} at {selected:?} in {text}");
            let (ctx, mut doc, mut body) = focused_memo(text);
            let format = Format {
                bold: true,
                ..Default::default()
            };
            doc.tabs[0].spans = vec![Span {
                range: bold,
                format,
            }];
            doc.requested_selection = Some(selected);
            ui_frame(&ctx, &mut doc, &mut body, vec![], 0.4);
            ui_frame(&ctx, &mut doc, &mut body, vec![event], 0.6);
            assert_eq!(body, after, "{what}");
            let shown = winning_spans(&doc.tabs[0].spans, body.chars().count());
            let is_bold = |k: &u32| {
                let span = doc.tabs[0].spans.get(*k as usize);
                span.is_some_and(|s| s.format.bold)
            };
            let shown: Vec<bool> = shown.iter().map(is_bold).collect();
            let want: Vec<bool> = (0..shown.len()).map(|k| now.contains(&k)).collect();
            assert_eq!(shown, want, "{what}");
        }
    }
    /// In a slow frame the caret is somewhere else by its end: all between
    /// there and what was written lost its formats.
    #[test]
    fn text_the_caret_only_moves_over_keeps_its_formats() {
        for (events, after) in [
            (vec![egui::Event::Text("a".into())], "제목\n굵게 글a"),
            (vec![key(Key::Backspace, Modifiers::NONE)], "제목\n굵게 "),
        ] {
            for to in [Key::Home, Key::ArrowUp] {
                let (ctx, mut doc, mut body) = focused_memo("제목\n굵게 글");
                let format = Format {
                    bold: true,
                    ..Default::default()
                };
                let spans = [0..2, 3..5].map(|range| Span {
                    range,
                    format: format.clone(),
                });
                doc.tabs[0].spans = spans.clone().into();
                let events = [events.clone(), vec![key(to, Modifiers::NONE)]].concat();
                ui_frame(&ctx, &mut doc, &mut body, events, 0.4);
                assert_eq!(body, after);
                assert_eq!(doc.tabs[0].spans, spans, "{after} {to:?}");
            }
        }
    }
    /// The field's own history would hold the whole text for every place the
    /// caret rested at, also after the memo was closed.
    #[test]
    fn reading_a_memo_keeps_no_copies_of_it() {
        let (ctx, mut doc, mut body) = focused_memo("한 줄\n두 줄");
        for k in 0..6 {
            doc.requested_selection = Some(k..k);
            for wait in [0.1, 1.5] {
                let time = 1. + 2. * k as f64 + wait;
                ui_frame(&ctx, &mut doc, &mut body, vec![], time);
            }
        }
        let text = ctx.memory(|m| m.focused()).expect("the text is focused");
        let state = egui::TextEdit::load_state(&ctx, text).unwrap();
        let elsewhere = (CCursorRange::one(CCursor::new(9)), String::new());
        assert!(!state.undoer().has_undo(&elsewhere), "{:?}", state.undoer());
    }
    /// Looks, ticks and pictures are steps to undo like what is written: else
    /// Ctrl+Z took back what was written before them.
    #[test]
    fn every_change_of_a_memo_is_a_step_of_its_own() {
        let ctrl = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::CTRL,
        };
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let (ctx, mut doc, mut body) = focused_memo("☐ 할 일\n강조 ");
        let marked = Format {
            highlight: 1,
            ..Default::default()
        };
        doc.tabs[0].spans = vec![Span {
            range: 6..8,
            format: marked,
        }];
        let mut time = 1.;
        let mut run = |doc: &mut Document, frames: Vec<Vec<egui::Event>>| {
            for events in frames.into_iter().chain([vec![], vec![]]) {
                time += 0.5;
                ui_frame(&ctx, doc, &mut body, events, time);
            }
            let tab = &doc.tabs[0];
            let shown = winning_spans(&tab.spans, tab.body.chars().count());
            let of = |k: &u32| tab.spans.get(*k as usize).map(|s| s.format.clone());
            let looks: Vec<Format> = shown.iter().map(|k| of(k).unwrap_or_default()).collect();
            let high = |(c, f): (char, &Format)| (f.highlight > 0).then_some(c);
            let high: String = tab.body.chars().zip(&looks).filter_map(high).collect();
            assert_eq!(high, "강조", "the mark stays on its word: {:?}", tab.body);
            (tab.body.clone(), looks)
        };
        let mut states = vec![run(&mut doc, vec![vec![egui::Event::Text("글".into())]])];
        // A box is ticked.
        let on = egui::pos2(18., 18.);
        let over = egui::Event::PointerMoved(on);
        let click = vec![vec![over, button(on, true)], vec![button(on, false)]];
        states.push(run(&mut doc, click));
        assert!(states[1].0.starts_with("☑ 할 일\n강조 글"), "{states:?}");
        // The word is made bold, and then something else of it is changed.
        for (key, kind) in [(Key::B, 0), (Key::U, 2)] {
            doc.requested_selection = Some(6..8);
            let mut state = run(&mut doc, vec![vec![], vec![ctrl(key)]]);
            assert!(*flag(&mut state.1[6], kind) && !*flag(&mut state.1[5], kind));
            states.push(state);
        }
        // Several things at once in the dialog for fonts: one step.
        let mut choice = doc.font_choice();
        choice.format.italic = true;
        choice.format.color = 3;
        doc.apply_font_choice(&choice);
        states.push(run(&mut doc, vec![]));
        // A picture is dropped before it, and a box put there from the menu.
        doc.requested_selection = Some(5..6);
        run(&mut doc, vec![]);
        doc.drop_picture(Picture::from_rgba(
            0,
            "p".into(),
            vec![9; 16],
            [2, 2],
            1.,
            false,
        ));
        // Else a change made between two frames is taken for an old one.
        doc.first_tab_changed = true;
        states.push(run(&mut doc, vec![]));
        let id = doc.tabs[0].body.chars().nth(5).and_then(picture_id);
        assert_eq!((id, doc.selection_range()), (Some(0), 6..6));
        let mut memo = None;
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default()
                .show(ctx, |ui| memo = Some(ui.make_persistent_id("tbl_ui_test")));
        });
        doc.write_next(&ctx, memo.unwrap(), "☐ ");
        states.push(run(&mut doc, vec![]));
        assert!(states[6].0.contains("☐ 강조"), "{states:?}");
        assert_eq!(doc.undo_steps(), states.len());
        for back in states[..states.len() - 1].iter().rev() {
            assert_eq!(&run(&mut doc, vec![vec![ctrl(Key::Z)]]), back);
        }
        for again in &states[1..] {
            assert_eq!(&run(&mut doc, vec![vec![ctrl(Key::Y)]]), again);
        }
    }
    /// What Windows tells while a word is composed, and at its end.
    fn composed(syllables: &[&str]) -> Vec<egui::Event> {
        use egui::{
            Event::Ime,
            ImeEvent::{Commit, Disabled, Enabled, Preedit},
        };
        let one = |s: &&str| {
            let (open, whole) = (Preedit("ㅇ".into()), Preedit(s.to_string()));
            let end = Commit(s.to_string());
            [Enabled, open, whole, Disabled, end, Disabled].map(Ime)
        };
        syllables.iter().flat_map(one).collect()
    }
    /// On a slow computer several keys come in one frame. Letters behind a
    /// space went before it or were lost, and an arrow right behind a
    /// syllable did nothing.
    #[test]
    fn what_is_typed_in_one_frame_is_written_in_its_order() {
        let write = |text: &str| vec![egui::Event::Text(text.into())];
        let press = |k| vec![key(k, Modifiers::NONE)];
        let all = [
            composed(&["회", "의"]),
            write(" "),
            composed(&["자", "료"]),
            press(Key::Enter),
            composed(&["첫"]),
            press(Key::ArrowLeft),
            write("a"),
            press(Key::End),
            press(Key::Backspace),
            composed(&["둘"]),
        ]
        .concat();
        // Wherever the frame ends: also in the middle of a syllable.
        for cut in 0..=all.len() {
            let (ctx, mut doc, mut body) = focused_memo("");
            let (first, then) = all.split_at(cut);
            for (n, events) in [first, then, &[], &[]].into_iter().enumerate() {
                let time = 0.4 + n as f64 * 0.1;
                ui_frame(&ctx, &mut doc, &mut body, events.to_vec(), time);
            }
            assert_eq!(body, "회의 자료\na둘", "{cut}");
        }
    }
    /// The IME hands over the last syllable together with the key that ends
    /// it. What the key does is not for that syllable: a date took its
    /// place, a picture was lost, and it became bold.
    #[test]
    fn a_shortcut_right_behind_a_syllable_leaves_it_alone() {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let picture = Picture::from_rgba(0, "p".into(), vec![9; 16], [2, 2], 1., false);
        tests::CLIPBOARD_PICTURE.with(|p| *p.borrow_mut() = Some(picture));
        let date = chrono::Local::now().format("%y-%m-%d").to_string();
        for (event, after, steps) in [
            (key(Key::Semicolon, ctrl), date.as_str(), 1),
            (key(Key::Tab, Modifiers::NONE), "  ", 1),
            (key(Key::Paste, ctrl), "\u{E000}", 1),
            (egui::Event::Paste("붙임".into()), "붙임", 1),
            (key(Key::B, ctrl), "", 1),
        ] {
            // The next word comes in the same frame, or later.
            for together in [false, true] {
                let (ctx, mut doc, mut body) = focused_memo("앞 ");
                let mut time = 0.4;
                let mut run = |events: Vec<egui::Event>| {
                    time += 0.1;
                    ui_frame(&ctx, &mut doc, &mut body, events, time);
                };
                let word = composed(&["나"]);
                let (open, end) = word.split_at(3);
                run(open.to_vec());
                let last = [end.to_vec(), vec![event.clone()]].concat();
                if together {
                    run([last, composed(&["뒤"])].concat());
                } else {
                    run(last);
                    run(vec![]);
                    run(composed(&["뒤"]));
                }
                (0..3).for_each(|_| run(vec![]));
                let what = format!("{event:?} {together}");
                assert_eq!(body, format!("앞 나{after}뒤"), "{what}");
                assert_eq!(doc.undo_steps(), steps, "{what}");
                let mut bold = doc.tabs[0].spans.iter().filter(|s| s.format.bold);
                let bold = bold.next().map(|s| s.range.clone());
                let is_bold = matches!(event, egui::Event::Key { key: Key::B, .. });
                assert_eq!(bold, is_bold.then_some(3..4), "{what}");
            }
        }
        tests::CLIPBOARD_PICTURE.with(|p| *p.borrow_mut() = None);
    }
    /// The IME hands over the syllable it still composed together with the
    /// key that ends it.
    #[test]
    fn an_undo_right_after_hangul_is_a_step_like_any_other() {
        use egui::ImeEvent::{Commit, Enabled, Preedit};
        let (ctx, mut doc, mut body) = focused_memo("앞 ");
        let ctrl = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::CTRL,
        };
        let ime = |event| vec![egui::Event::Ime(event)];
        let mut time = 0.4;
        let mut run = |events: Vec<egui::Event>| {
            for events in [events, vec![]] {
                ui_frame(&ctx, &mut doc, &mut body, events, time);
                time += 0.1;
            }
            (doc.tabs[0].body.clone(), doc.undo_steps())
        };
        run(ime(Enabled));
        run(ime(Preedit("가".into())));
        assert_eq!(run(ime(Commit("가".into()))).0, "앞 가");
        run(ime(Enabled));
        assert_eq!(run(ime(Preedit("나".into()))), ("앞 가나".into(), 1));
        let commit = egui::Event::Ime(Commit("나".into()));
        assert_eq!(run(vec![commit, ctrl(Key::Z)]), ("앞 ".into(), 0));
        assert_eq!(run(vec![ctrl(Key::Y)]), ("앞 가나".into(), 1));
        assert_eq!(run(vec![ctrl(Key::Z)]), ("앞 ".into(), 0));
    }
    #[test]
    fn a_paste_after_a_lost_ime_commit_still_makes_a_table() {
        let (ctx, mut doc, mut body) = focused_memo("");
        // A composition that never got its commit (the memo lost focus).
        doc.ime = true;
        let tsv = "가\t나\n다\t라".to_owned();
        ui_frame(
            &ctx,
            &mut doc,
            &mut body,
            vec![egui::Event::Paste(tsv)],
            0.4,
        );
        assert_eq!(tables_in(&doc), 1);
        assert!(!doc.ime);
    }
    #[test]
    fn a_paste_in_the_same_frame_as_an_ime_commit_waits_a_frame() {
        let (ctx, mut doc, mut body) = focused_memo("");
        let tsv = "가\t나\n다\t라".to_owned();
        ui_frame(
            &ctx,
            &mut doc,
            &mut body,
            vec![
                egui::Event::Ime(egui::ImeEvent::Commit("한".into())),
                egui::Event::Paste(tsv),
            ],
            0.4,
        );
        ui_frame(&ctx, &mut doc, &mut body, vec![], 0.5);
        assert_eq!(tables_in(&doc), 1, "the held paste became a table");
        assert!(
            !strip_pictures(&doc.tabs[0].body).contains('\t'),
            "no tab separated text"
        );
    }
    #[test]
    fn tables_paste_as_tab_separated_text_when_chosen() {
        let (ctx, mut doc, mut body) = focused_memo("");
        set_paste_tables_as_text(true);
        let tsv = "가\t나\n다\t라".to_owned();
        ui_frame(
            &ctx,
            &mut doc,
            &mut body,
            vec![egui::Event::Paste(tsv)],
            0.4,
        );
        set_paste_tables_as_text(false);
        assert_eq!(tables_in(&doc), 0);
        assert!(body.contains("가\t나"), "{body:?}");
    }
    #[test]
    fn body_selection_survives_menu_copy_event() {
        let ctx = egui::Context::default();
        let mut doc = Document::default();
        let mut body = "클립보드 ABC".to_owned();
        doc.requested_selection = Some(0..body.chars().count());
        ui_frame(&ctx, &mut doc, &mut body, vec![], 0.);
        ui_frame(&ctx, &mut doc, &mut body, vec![], 0.2);
        assert_eq!(doc.selection, 0..body.chars().count());
        ui_frame(&ctx, &mut doc, &mut body, vec![egui::Event::Copy], 0.4);
        assert_eq!(doc.selection, 0..body.chars().count());
        assert_eq!(body, "클립보드 ABC");
    }

    #[test]
    fn popup_can_move_outside_when_the_body_has_no_free_space() {
        let rect = |a: (f32, f32), b: (f32, f32)| {
            egui::Rect::from_min_max(egui::pos2(a.0, a.1), egui::pos2(b.0, b.1))
        };
        let sticker = rect((500., 120.), (800., 400.));
        let body = rect((514., 205.), (786., 362.));
        let selection = rect((514., 210.), (786., 358.));
        let work = rect((0., 0.), (802., 450.));
        let size = Vec2::new(232., 86.);
        let at = selection_popup_position(sticker, body, selection, selection.center(), work, size)
            .unwrap();
        let popup = egui::Rect::from_min_size(at, size);
        assert!(work.contains_rect(popup));
        assert!(!sticker.intersects(popup));
        assert!(popup.right() < sticker.left());
    }

    #[test]
    fn undo_and_redo_walk_through_color_and_highlighter_before_typing() {
        let mut doc = Document::default();
        doc.undo.push_body(0, String::new(), vec![], 0.);
        doc.tabs[0].body = "색연습".into();
        doc.selection = 1..3;

        doc.paint_selection(false, 1);
        doc.paint_selection(true, 2);
        let styled = doc.tabs[0].spans.clone();
        assert_eq!(
            (
                styled.last().unwrap().format.color,
                styled.last().unwrap().format.highlight
            ),
            (1, 2)
        );
        doc.undo().unwrap();
        assert_eq!(doc.tabs[0].body, "색연습");
        assert_eq!(doc.tabs[0].spans.last().unwrap().format.highlight, 0);
        doc.undo().unwrap();
        assert_eq!(doc.tabs[0].body, "색연습");
        assert!(doc.tabs[0].spans.is_empty());
        doc.redo().unwrap();
        doc.redo().unwrap();
        assert_eq!(doc.tabs[0].body, "색연습");
        assert_eq!(doc.tabs[0].spans, styled);
    }

    #[test]
    fn sticker_selection_popup_applies_color_and_keeps_copy_and_cut_on_the_selection() {
        let ctx = egui::Context::default();
        let mut doc = Document::default();
        let mut body = "메모 ABC".to_owned();
        let end = body.chars().count();
        doc.requested_selection = Some(end..end);
        let mut time = 0.;
        let mut frame = |events| {
            time += 0.1;
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        Vec2::new(360., 270.),
                    )),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let host = Id::new(HOST_MENU);
                        ui.data_mut(|d| {
                            d.insert_temp(host, true);
                            d.remove::<std::sync::Arc<Vec<egui::Rect>>>(
                                Id::new("eframe_stable_hover_rects").with(egui::ViewportId::ROOT),
                            );
                        });
                        content(ui, &mut body, &mut doc, "selection_popup_test");
                        ui.data_mut(|d| d.remove::<bool>(host));
                    });
                },
            )
        };
        let controls = || {
            ctx.data(|d| {
                d.get_temp::<std::sync::Arc<Vec<egui::Rect>>>(
                    Id::new("eframe_stable_hover_rects").with(egui::ViewportId::ROOT),
                )
                .unwrap()
            })
        };
        let shift_left = || key(Key::ArrowLeft, Modifiers::SHIFT);
        let _ = frame(vec![]);
        let _ = frame(vec![shift_left()]);
        let _ = frame(vec![]);
        for index in [3, 4, 9] {
            for events in click(controls()[index].center()) {
                let _ = frame(events);
            }
            let _ = frame(vec![]);
        }
        let _ = frame(vec![shift_left()]);
        let _ = frame(vec![]);
        for events in click(controls()[1].center()) {
            let _ = frame(events);
        }
        let copied = frame(vec![]);
        assert!(copied
            .platform_output
            .commands
            .iter()
            .any(|c| matches!(c, egui::OutputCommand::CopyText(text) if text == "BC")));

        let _ = frame(vec![shift_left()]);
        let _ = frame(vec![]);
        for events in click(controls()[0].center()) {
            let _ = frame(events);
        }
        let cut = frame(vec![]);
        assert!(cut
            .platform_output
            .commands
            .iter()
            .any(|c| matches!(c, egui::OutputCommand::CopyText(text) if text == "ABC")));
        let _ = frame(vec![key(Key::Z, Modifiers::CTRL)]);
        let _ = frame(vec![key(Key::End, Modifiers::NONE)]);
        let end_of_line = LAST_CARET.with(|r| r.get().unwrap().1.center());
        let from = end_of_line - Vec2::new(2., 0.);
        let to = from - Vec2::new(36., 0.);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        let _ = frame(vec![egui::Event::PointerMoved(from), button(from, true)]);
        let _ = frame(vec![egui::Event::PointerMoved(to)]);
        assert!(!ctx
            .data(|d| d.get_temp::<std::sync::Arc<Vec<egui::Rect>>>(
                Id::new("eframe_stable_hover_rects").with(egui::ViewportId::ROOT),
            ))
            .is_some());
        let _ = frame(vec![button(to, false)]);
        assert_eq!(controls().len(), 21);
        assert!(doc.tabs[0].spans.last().unwrap().format.bold);
        assert_eq!(doc.tabs[0].spans.last().unwrap().format.size_pt, 11);
        assert_eq!(body, "메모 ABC");
        assert_eq!(doc.tabs[0].spans.last().unwrap().range, end - 1..end);
        assert_eq!(doc.tabs[0].spans.last().unwrap().format.color, 1);
    }

    fn table_area(_ctx: &egui::Context) -> egui::Rect {
        LAST_TABLE_RECT
            .with(|r| r.get())
            .expect("the inline table was drawn")
    }
    fn key(k: Key, mods: Modifiers) -> egui::Event {
        egui::Event::Key {
            key: k,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: mods,
        }
    }
    fn click(p: egui::Pos2) -> Vec<Vec<egui::Event>> {
        let b = |pressed| egui::Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        vec![
            vec![egui::Event::PointerMoved(p)],
            vec![b(true)],
            vec![b(false)],
        ]
    }
    /// Whoever types on at once behind the title finds all of it in the text,
    /// however the keys are spread over the frames: Latin letters stood there
    /// before, or nothing.
    #[test]
    fn enter_and_tab_lead_from_the_title_into_the_text() {
        let plain = |k| key(k, Modifiers::NONE);
        for lead in [Key::Enter, Key::Tab] {
            let all = [
                composed(&["제", "목"]),
                vec![plain(lead)],
                composed(&["첫"]),
                vec![egui::Event::Text(" ".into())],
                composed(&["줄"]),
                vec![plain(Key::Enter)],
                composed(&["둘"]),
            ]
            .concat();
            // All in one frame, a few at a time, or one by one.
            for part in [all.len(), 7, 4, 3, 2, 1] {
                let ctx = egui::Context::default();
                let mut doc = Document::default();
                let (mut title, mut body) = (String::new(), "있던 글".to_owned());
                let (mut time, mut n) = (0., 0);
                let mut frame = |events: Vec<egui::Event>, start: bool| {
                    (time, n) = (time + 0.02, n + 1);
                    let input = egui::RawInput {
                        events,
                        time: Some(time),
                        ..Default::default()
                    };
                    let out = ctx.run(input, |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            let field = ui.make_persistent_id("title");
                            leave_title(ui, field, &mut doc);
                            let line = egui::TextEdit::singleline(&mut title);
                            let line = ui.add(line.id(field).lock_focus(true));
                            if start {
                                line.request_focus();
                            }
                            show(ui, &mut body, &mut doc, "titled");
                        });
                    });
                    let ime = out.platform_output.ime.is_some();
                    assert!(ime || start, "{lead:?} by {part}, frame {n}");
                };
                frame(vec![], true);
                frame(vec![], false);
                all.chunks(part)
                    .for_each(|some| frame(some.to_vec(), false));
                (0..6).for_each(|_| frame(vec![], false));
                assert_eq!(title, "제목", "{lead:?} by {part}");
                assert_eq!(body, "첫 줄\n둘있던 글", "{lead:?} by {part}");
            }
        }
    }
    /// The list shows a memo that also stands on the desktop.
    #[test]
    fn a_memo_open_in_two_windows_is_worked_on_in_the_one_being_used() {
        let mut cam = crate::picture::Camera::new(Vec2::new(420., 300.));
        cam.size_of("sticker", Vec2::new(420., 300.));
        let mut doc = Document::default();
        doc.tabs[0].body = "사과 배\n\n".into();
        doc.tabs[0].insert_table(6..6, Table::new(2, 2));
        let mut body = doc.tabs[0].body.clone();
        let mut run = |window: &str, frames: Vec<Vec<egui::Event>>| {
            for events in frames {
                let (list, sticker) = match window {
                    "" => (events, vec![]),
                    _ => (vec![], events),
                };
                cam.send("sticker", sticker);
                cam.frame(list, |ctx| {
                    let mut show = |ctx: &egui::Context, id: &str| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            show_with(ui, &mut body, &mut doc, id, 0.);
                        });
                    };
                    show(ctx, "list");
                    let builder = egui::ViewportBuilder::default().with_title("sticker");
                    let id = egui::ViewportId::from_hash_of("sticker");
                    ctx.show_viewport_immediate(id, builder, |ctx, _| show(ctx, "sticker"));
                });
            }
            doc.clone()
        };
        run("", vec![vec![]; 4]);
        let cell = table_area(&egui::Context::default()).min + Vec2::new(20., 16.);
        // The caret stays in the text of the list.
        let line = egui::pos2(100., 15.);
        run("", click(line));
        run("sticker", click(cell));
        let doc = run("sticker", vec![vec![]; 3]);
        assert_eq!(doc.tsel.map(|s| s.head), Some((0, 0)));
        for text in ["가", "나", "다"] {
            run("sticker", vec![vec![egui::Event::Text(text.into())]]);
            run("sticker", vec![vec![]; 3]);
        }
        let doc = run("sticker", vec![vec![]]);
        assert!(
            matches!(&doc.tabs[0].blocks[0], Block::Table(t) if t.cells[0][0].text == "가나다")
        );
        assert!(doc.tsel.is_some_and(|s| s.editing));
        // A line of the text in the list: its formats are for it.
        for _ in 0..3 {
            run("", click(line)[1..].to_vec());
        }
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let doc = run("", vec![vec![key(Key::B, ctrl)], vec![]]);
        let bold = &doc.tabs[0].spans[0];
        assert_eq!((bold.range.clone(), bold.format.bold), (0..4, true));
        assert!(doc.tsel.is_none(), "the cell was left, as a step to undo");
        for (text, spans) in [("가나다", 0), ("", 0)] {
            run("", vec![vec![key(Key::Z, Modifiers::CTRL)], vec![]]);
            let doc = run("", vec![vec![]]);
            assert_eq!(doc.tabs[0].spans.len(), spans);
            let cell = |t: &Table| t.cells[0][0].text == text;
            assert!(matches!(&doc.tabs[0].blocks[0], Block::Table(t) if cell(t)));
        }
        // Each has a selection of its own, also for the first key in it.
        for _ in 0..3 {
            run("sticker", click(line)[1..].to_vec());
        }
        run("", click(line));
        let doc = run("sticker", vec![vec![key(Key::B, ctrl)], vec![]]);
        let bold = doc.tabs[0].spans.first().map(|s| s.range.clone());
        assert_eq!(bold, Some(0..4));
    }

    #[test]
    fn table_cells_select_edit_range_delete_and_undo_through_the_ui() {
        let ctx = egui::Context::default();
        let mut doc = Document::default();
        let mut table = Table::new(3, 3);
        table.cells[1][1].text = "원래".into();
        table.cells[0][0].text = "가".into();
        doc.tabs[0].insert_table(0..0, table);
        let mut body = doc.tabs[0].body.clone();
        let mut t = 0.0;
        let mut run = |doc: &mut Document, body: &mut String, ev: Vec<egui::Event>| {
            t += 0.2;
            ui_frame(&ctx, doc, body, ev, t);
        };
        for _ in 0..3 {
            run(&mut doc, &mut body, vec![]);
        }
        let area = table_area(&ctx);
        let cell =
            |r: usize, c: usize| area.min + Vec2::new(c as f32 * 121. + 60., r as f32 * 33. + 16.);
        // click selects (no edit yet)
        for ev in click(cell(1, 1)) {
            run(&mut doc, &mut body, ev);
        }
        let s = doc.tsel.clone().expect("a click selects a cell");
        assert_eq!((s.head, s.editing), ((1, 1), false));
        // typing replaces the content and edits
        run(&mut doc, &mut body, vec![egui::Event::Text("새".into())]);
        assert!(doc.tsel.as_ref().unwrap().editing);
        run(&mut doc, &mut body, vec![]);
        let text = |doc: &Document, r: usize, c: usize| match &doc.tabs[0].blocks[0] {
            Block::Table(t) => t.cells[r][c].text.clone(),
            _ => unreachable!(),
        };
        assert_eq!(text(&doc, 1, 1), "새");
        // Enter commits and moves down; one undo step was recorded
        run(&mut doc, &mut body, vec![key(Key::Enter, Modifiers::NONE)]);
        run(&mut doc, &mut body, vec![]);
        let s = doc.tsel.clone().unwrap();
        assert_eq!((s.head, s.editing), ((2, 1), false));
        assert_eq!(doc.undo_steps(), 1);
        // Ctrl+Z puts the old text back
        run(&mut doc, &mut body, vec![key(Key::Z, Modifiers::CTRL)]);
        assert_eq!(text(&doc, 1, 1), "원래");
        assert!(doc.status.contains("셀 편집"), "{}", doc.status);
        assert_eq!(doc.undo_steps(), 0);
        // drag a range, then Delete clears it (one undo step)
        let (a, b) = (cell(0, 0), cell(1, 1));
        let press = egui::Event::PointerButton {
            pos: a,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        };
        let release = egui::Event::PointerButton {
            pos: b,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        };
        run(&mut doc, &mut body, vec![egui::Event::PointerMoved(a)]);
        run(&mut doc, &mut body, vec![press]);
        run(&mut doc, &mut body, vec![egui::Event::PointerMoved(b)]);
        run(&mut doc, &mut body, vec![]);
        run(&mut doc, &mut body, vec![release]);
        let s = doc.tsel.clone().unwrap();
        assert_eq!((s.anchor, s.head), ((0, 0), (1, 1)));
        run(&mut doc, &mut body, vec![key(Key::Delete, Modifiers::NONE)]);
        run(&mut doc, &mut body, vec![]);
        assert_eq!(
            (text(&doc, 0, 0), text(&doc, 1, 1)),
            (String::new(), String::new())
        );
        assert_eq!(doc.undo_steps(), 1);
        run(&mut doc, &mut body, vec![key(Key::Z, Modifiers::CTRL)]);
        assert_eq!(
            (text(&doc, 0, 0), text(&doc, 1, 1)),
            ("가".to_owned(), "원래".to_owned())
        );
    }
    #[test]
    fn undo_follows_one_order_across_body_typing_and_table_edits() {
        let ctx = egui::Context::default();
        let mut doc = Document::default();
        doc.tabs[0].insert_table(0..0, Table::new(2, 2));
        let mut body = doc.tabs[0].body.clone();
        let placeholder_only = body.clone();
        let mut t = 0.0;
        let mut run = |doc: &mut Document, body: &mut String, ev: Vec<egui::Event>| {
            t += 0.2;
            ui_frame(&ctx, doc, body, ev, t);
        };
        for _ in 0..3 {
            run(&mut doc, &mut body, vec![]);
        }
        // 1. type in the body (after the table placeholder)
        doc.requested_selection = Some(1..1);
        run(&mut doc, &mut body, vec![]);
        run(&mut doc, &mut body, vec![egui::Event::Text("본문".into())]);
        run(&mut doc, &mut body, vec![]);
        assert!(doc.tabs[0].body.ends_with("본문"));
        let after_body = doc.undo_steps();
        assert!(after_body >= 1);
        // 2. edit a table cell
        let area = table_area(&ctx);
        let c00 = area.min + Vec2::new(60., 16.);
        for ev in click(c00) {
            run(&mut doc, &mut body, ev);
        }
        run(&mut doc, &mut body, vec![egui::Event::Text("셀".into())]);
        run(&mut doc, &mut body, vec![]);
        run(&mut doc, &mut body, vec![key(Key::Enter, Modifiers::NONE)]);
        run(&mut doc, &mut body, vec![]);
        assert_eq!(doc.undo_steps(), after_body + 1);
        // 3. undo: the cell first, then the body text
        run(&mut doc, &mut body, vec![key(Key::Z, Modifiers::CTRL)]);
        assert!(matches!(&doc.tabs[0].blocks[0], Block::Table(t) if t.cells[0][0].text.is_empty()));
        assert!(
            doc.tabs[0].body.ends_with("본문"),
            "the body is still as typed"
        );
        run(&mut doc, &mut body, vec![key(Key::Z, Modifiers::CTRL)]);
        assert_eq!(doc.tabs[0].body, placeholder_only);
        assert!(doc.status.contains("본문 편집"), "{}", doc.status);
    }
    /// `cargo test table_frame_time -- --ignored --nocapture` (use --release for real numbers)
    #[test]
    #[ignore]
    fn table_frame_time() {
        let ctx = egui::Context::default();
        let mut doc = Document::default();
        let mut table = Table::new(100, 20);
        for r in 0..100 {
            for c in 0..20 {
                table.cells[r][c].text = format!("셀 {r}-{c} 한글 text");
            }
        }
        doc.tabs[0].insert_table(0..0, table);
        let mut body = doc.tabs[0].body.clone();
        let mut times = vec![];
        for i in 0..60 {
            let t = std::time::Instant::now();
            ui_frame(&ctx, &mut doc, &mut body, vec![], i as f64 * 0.016);
            times.push(t.elapsed().as_secs_f64() * 1000.);
        }
        let first = times[0];
        let mut rest = times[5..].to_vec();
        rest.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let mean = rest.iter().sum::<f64>() / rest.len() as f64;
        println!(
            "100x20 table: first {first:.2} ms, repeat mean {mean:.2} ms, median {:.2} ms, p95 {:.2} ms, max {:.2} ms",
            rest[rest.len() / 2],
            rest[rest.len() * 95 / 100],
            rest[rest.len() - 1]
        );
    }
    /// Reads the real clipboard (an Excel range) and prints how it was read.
    #[test]
    #[ignore]
    fn probe_real_clipboard_table() {
        let html = match crate::clipboard_html::read() {
            Some(h) => Ok(h),
            None => crate::clipboard_copy::Clipboard::new()
                .unwrap()
                .get()
                .html(),
        };
        match &html {
            Ok(h) => println!(
                "ARBOARD HTML LEN {} START: {:?}",
                h.len(),
                &h[..h.len().min(300)]
            ),
            Err(e) => println!("ARBOARD HTML ERR {e}"),
        }
        if let Ok(h) = html {
            match Table::from_html(&h) {
                None => println!("PARSE: None"),
                Some(t) => {
                    println!("PARSE: {}x{}", t.cells.len(), t.cells[0].len());
                    for (r, row) in t.cells.iter().enumerate() {
                        for (c, cell) in row.iter().enumerate() {
                            if cell.covered {
                                println!("  [{r},{c}] covered");
                            } else {
                                println!("  [{r},{c}] {}x{} {:?} fill {:?} color {:?} align {:?} bold {} italic {} underline {}", cell.row_span, cell.col_span, cell.text, cell.fill, cell.text_color, cell.align, cell.format.bold, cell.format.italic, cell.format.underline);
                            }
                        }
                    }
                    println!("widths {:?}", t.col_widths);
                    println!("valid {}", crate::table_edit::is_valid(&t));
                }
            }
        }
        let text = crate::clipboard_copy::Clipboard::new()
            .unwrap()
            .get_text()
            .unwrap_or_default();
        let grid = crate::table_edit::parse_tsv(&text);
        println!(
            "TSV GRID {}x{}: {:?}",
            grid.len(),
            grid.iter().map(Vec::len).max().unwrap_or(0),
            grid
        );
    }
    /// Real clipboard: paste an Excel range into the memo, then copy the
    /// whole memo table back (leaves the memo's Excel-format data on the clipboard).
    #[test]
    #[ignore]
    fn real_clipboard_paste_into_memo_then_copy_back() {
        let pasted_text = crate::clipboard_copy::Clipboard::new()
            .unwrap()
            .get_text()
            .unwrap();
        let ctx = egui::Context::default();
        let mut doc = Document::default();
        let mut body = String::new();
        let mut t = 0.0;
        let mut run = |doc: &mut Document, body: &mut String, ev: Vec<egui::Event>| {
            t += 0.2;
            ui_frame(&ctx, doc, body, ev, t);
        };
        run(&mut doc, &mut body, vec![]);
        doc.requested_selection = Some(0..0);
        run(&mut doc, &mut body, vec![]);
        run(&mut doc, &mut body, vec![egui::Event::Paste(pasted_text)]);
        for _ in 0..3 {
            run(&mut doc, &mut body, vec![]);
        }
        let table = match doc.tabs[0].blocks.first() {
            Some(Block::Table(t)) => t.clone(),
            _ => panic!("no table was pasted into the memo"),
        };
        println!("MEMO TABLE {}x{}", table.cells.len(), table.cells[0].len());
        assert!(crate::table_edit::is_valid(&table));
        assert_eq!(
            (table.cells[0][0].row_span, table.cells[0][0].col_span),
            (3, 1)
        );
        assert_eq!(
            table.cells[0][0].text,
            "병합1\n 줄바꿈 앞에 띄어쓰기 1칸\n  띄어쓰기 2칸"
        );
        assert_eq!(table.cells[2][1].col_span, 2);
        assert_eq!(
            (table.cells[3][2].row_span, table.cells[3][2].col_span),
            (2, 2)
        );
        assert_eq!(table.cells[6][0].col_span, 4);
        // select everything by dragging, then Ctrl+C
        let area = table_area(&ctx);
        let xs = [0., 266., 339., 412.];
        let ws = [265., 72., 72., 72.];
        let cell =
            |r: usize, c: usize| area.min + Vec2::new(xs[c] + ws[c] / 2., r as f32 * 33. + 16.);
        let (a, b) = (cell(0, 0), cell(6, 3));
        let btn = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        run(&mut doc, &mut body, vec![egui::Event::PointerMoved(a)]);
        run(&mut doc, &mut body, vec![btn(a, true)]);
        run(&mut doc, &mut body, vec![egui::Event::PointerMoved(b)]);
        run(&mut doc, &mut body, vec![]);
        run(&mut doc, &mut body, vec![btn(b, false)]);
        let s = doc.tsel.clone().expect("range selected");
        println!("SELECTION {:?} -> {:?}", s.anchor, s.head);
        run(&mut doc, &mut body, vec![egui::Event::Copy]);
        println!("STATUS {}", doc.status);
        assert!(doc.status.contains("복사"), "{}", doc.status);
    }
    /// Puts what Excel really put on the clipboard for the user's merged range
    /// back on it: Excel's HTML fragment (arboard hands over only the part
    /// after `<table>`) and its tab separated text.
    #[test]
    #[ignore]
    fn seed_excel_like_clipboard() {
        let fragment = "\r\n <col width=265 style='mso-width-source:userset;mso-width-alt:8464;width:198pt'>\r\n <col width=72 span=3 style='width:54pt'>\r\n <tr height=23 style='height:16.9pt'>\r\n  <td rowspan=3 height=69 class=xl81 width=265 style='border-bottom:.5pt solid black;\r\n  height:50.7pt;width:198pt'>병합1<br />\r\n    <span style='mso-spacerun:yes'>&nbsp;</span>줄바꿈 앞에 띄어쓰기 1칸<br />\r\n    <span style='mso-spacerun:yes'>&nbsp; </span>띄어쓰기 2칸</td>\r\n  <td class=xl65 width=72 style='width:54pt'>표 복사 테스트</td>\r\n  <td class=xl65 width=72 style='width:54pt'>표 복사 테스트</td>\r\n  <td rowspan=2 class=xl75 width=72 style='border-bottom:.5pt solid black;\r\n  width:54pt'>병합3</td>\r\n </tr>\r\n <tr height=23 style='height:16.9pt'>\r\n  <td height=23 class=xl67 style='height:16.9pt'>표 복사 테스트</td>\r\n  <td class=xl67>표 복사 테스트</td>\r\n </tr>\r\n <tr height=23 style='height:16.9pt'>\r\n  <td colspan=2 height=23 class=xl73 style='border-right:.5pt solid black;\r\n  height:16.9pt;border-left:none'>병합2</td>\r\n  <td class=xl67>표 복사 테스트</td>\r\n </tr>\r\n <tr height=23 style='height:16.9pt'>\r\n  <td height=23 class=xl66 style='height:16.9pt'>표 복사 테스트</td>\r\n  <td class=xl67>표 복사 테스트</td>\r\n  <td colspan=2 rowspan=2 class=xl77 style='border-right:.5pt solid black;\r\n  border-bottom:.5pt solid black'>병합4</td>\r\n </tr>\r\n <tr height=23 style='height:16.9pt'>\r\n  <td height=23 class=xl66 style='height:16.9pt'>표 복사 테스트</td>\r\n  <td class=xl67>표 복사 테스트</td>\r\n </tr>\r\n <tr height=23 style='height:16.9pt'>\r\n  <td height=23 class=xl66 style='height:16.9pt'>표 복사 테스트</td>\r\n  <td class=xl67>표 복사 테스트</td>\r\n  <td class=xl67>표 복사 테스트</td>\r\n  <td class=xl67>표 복사 테스트</td>\r\n </tr>\r\n <tr height=23 style='height:16.9pt'>\r\n  <td colspan=4 height=23 class=xl68 style='border-right:.5pt solid black;\r\n  height:16.9pt'>병합5</td>\r\n </tr>\r\n";
        let tsv = "\"병합1\n 줄바꿈 앞에 띄어쓰기 1칸\n  띄어쓰기 2칸\"\t표 복사 테스트\t표 복사 테스트\t병합3\r\n\t표 복사 테스트\t표 복사 테스트\t\r\n\t병합2\t\t표 복사 테스트\r\n표 복사 테스트\t표 복사 테스트\t병합4\t\r\n표 복사 테스트\t표 복사 테스트\t\t\r\n표 복사 테스트\t표 복사 테스트\t표 복사 테스트\t표 복사 테스트\r\n병합5\t\t\t\r\n";
        crate::clipboard_copy::Clipboard::new()
            .unwrap()
            .set_html(fragment, Some(tsv))
            .unwrap();
    }
    #[test]
    #[ignore]
    fn probe_halign_galley() {
        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            for a in [egui::Align::LEFT, egui::Align::Center, egui::Align::RIGHT] {
                let mut job = layout(
                    "가나다\n가",
                    &[],
                    &Format::default(),
                    FontId::proportional(14.),
                    FontId::proportional(14.),
                    Color32::BLACK,
                );
                job.wrap.max_width = 200.;
                job.halign = a;
                let g = ctx.fonts(|f| f.layout_job(job));
                println!(
                    "ALIGN {:?} rect {:?} row0 {:?} row1 {:?}",
                    a, g.rect, g.rows[0].rect, g.rows[1].rect
                );
            }
        });
    }
    #[test]
    fn table_draws_black_borders_fill_text_color_and_alignment() {
        let ctx = egui::Context::default();
        ctx.set_visuals(egui::Visuals::light());
        let mut doc = Document::default();
        let mut table = Table::new(1, 3);
        table.col_widths = vec![200., 200., 200.];
        for c in 0..3 {
            table.cells[0][c].text = "가".into();
        }
        table.cells[0][0].fill = Some([255, 255, 0]);
        table.cells[0][0].text_color = Some([255, 0, 0]);
        table.cells[0][1].align = CellAlign::Center;
        table.cells[0][2].align = CellAlign::Right;
        doc.tabs[0].insert_table(0..0, table);
        let mut body = doc.tabs[0].body.clone();
        let mut shapes = vec![];
        for i in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(800., 400.),
                )),
                time: Some(i as f64 * 0.1),
                ..Default::default()
            };
            let out = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    show(ui, &mut body, &mut doc, "tbl_look_test");
                });
            });
            shapes = out.shapes;
        }
        let mut black = 0;
        let mut yellow = false;
        let mut text_x = vec![];
        let mut red_text = false;
        for cs in &shapes {
            let mut stack = vec![&cs.shape];
            while let Some(sh) = stack.pop() {
                match sh {
                    egui::Shape::Vec(v) => stack.extend(v.iter()),
                    egui::Shape::Rect(r) => {
                        if r.stroke.color == Color32::BLACK && r.stroke.width >= 1.0 {
                            black += 1;
                        }
                        if r.fill == Color32::from_rgb(255, 255, 0) {
                            yellow = true;
                        }
                    }
                    egui::Shape::Text(t) if t.galley.job.text == "가" => {
                        text_x.push(t.pos.x);
                        if t.galley.job.sections[0].format.color == Color32::from_rgb(255, 0, 0) {
                            red_text = true;
                        }
                    }
                    _ => {}
                }
            }
        }
        assert!(black >= 3, "one black border per cell, saw {black}");
        assert!(yellow, "the fill is painted");
        assert!(red_text, "the text color is used");
        text_x.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert_eq!(text_x.len(), 3, "{text_x:?}");
        // left cell text sits at the left, center in the middle, right at the right edge
        let (l, c, r) = (text_x[0], text_x[1], text_x[2]);
        // cells are 200 wide plus 1 of spacing; the anchor of a centered text
        // is half the cell's inner width (188) further, a right one the full width
        assert!((c - l - (201. + 94.)).abs() < 3., "center {c} vs left {l}");
        assert!(
            (r - c - 201.).abs() < 100. && r > c,
            "right {r} vs center {c}"
        );
        assert!((r - l - (402. + 188.)).abs() < 3., "right {r} vs left {l}");
    }
    #[test]
    fn typing_a_numbered_outline_with_hangul_follows_the_levels() {
        let ctx = egui::Context::default();
        let mut doc = Document::default();
        let mut body = String::new();
        let mut t = 0.0;
        let mut run = |doc: &mut Document, body: &mut String, ev: Vec<egui::Event>| {
            t += 0.2;
            ui_frame(&ctx, doc, body, ev, t);
        };
        run(&mut doc, &mut body, vec![]);
        doc.requested_selection = Some(0..0);
        run(&mut doc, &mut body, vec![]);
        let text = |e: &str| egui::Event::Text(e.into());
        let enter = || key(Key::Enter, Modifiers::NONE);
        let pre = |s: &str| egui::Event::Ime(egui::ImeEvent::Preedit(s.into()));
        let commit = |s: &str| egui::Event::Ime(egui::ImeEvent::Commit(s.into()));
        // "1. " is indented at once
        for e in ["1", ".", " "] {
            run(&mut doc, &mut body, vec![text(e)]);
        }
        assert_eq!(doc.tabs[0].body, "  1. ");
        // Hangul with a real IME: composing, committing a syllable at a time
        run(
            &mut doc,
            &mut body,
            vec![egui::Event::Ime(egui::ImeEvent::Enabled)],
        );
        for (p, c) in [("ㅌ", "테"), ("ㅅ", "스")] {
            run(&mut doc, &mut body, vec![pre(p)]);
            run(&mut doc, &mut body, vec![pre(c)]);
            run(&mut doc, &mut body, vec![pre(""), commit(c)]);
        }
        run(&mut doc, &mut body, vec![pre("ㅌ")]);
        run(&mut doc, &mut body, vec![pre("트")]);
        // Enter while the last syllable is still being composed: the IME commits it
        // and the Enter key arrives in the same frame
        run(&mut doc, &mut body, vec![pre(""), commit("트"), enter()]);
        run(&mut doc, &mut body, vec![]);
        assert_eq!(
            doc.tabs[0].body, "  1. 테스트\n  2. ",
            "{:?}",
            doc.tabs[0].body
        );
        run(&mut doc, &mut body, vec![text("ㅇㅇ")]);
        run(&mut doc, &mut body, vec![enter()]);
        assert_eq!(doc.tabs[0].body, "  1. 테스트\n  2. ㅇㅇ\n  3. ");
        // a marker typed on the empty item replaces it, one level deeper
        for e in ["a", ")", " "] {
            run(&mut doc, &mut body, vec![text(e)]);
        }
        assert_eq!(
            doc.tabs[0].body, "  1. 테스트\n  2. ㅇㅇ\n    a) ",
            "{:?}",
            doc.tabs[0].body
        );
        // content, then Enter: the same level
        run(&mut doc, &mut body, vec![text("내용")]);
        run(&mut doc, &mut body, vec![enter()]);
        assert!(
            doc.tabs[0].body.ends_with("    a) 내용\n    b) "),
            "{:?}",
            doc.tabs[0].body
        );
        // Enter on the empty item: the next number of the level above
        run(&mut doc, &mut body, vec![enter()]);
        assert_eq!(
            doc.tabs[0].body,
            "  1. 테스트\n  2. ㅇㅇ\n    a) 내용\n  3. "
        );
        // the caret is at the end, typing continues there
        run(&mut doc, &mut body, vec![text("끝")]);
        assert!(
            doc.tabs[0].body.ends_with("  3. 끝"),
            "{:?}",
            doc.tabs[0].body
        );
    }
    #[test]
    fn a_cancelled_composition_does_not_switch_the_list_helpers_off() {
        let ctx = egui::Context::default();
        let mut doc = Document::default();
        let mut body = String::new();
        let mut t = 0.0;
        let mut run = |doc: &mut Document, body: &mut String, ev: Vec<egui::Event>| {
            t += 0.2;
            ui_frame(&ctx, doc, body, ev, t);
        };
        run(&mut doc, &mut body, vec![]);
        doc.requested_selection = Some(0..0);
        run(&mut doc, &mut body, vec![]);
        let pre = |s: &str| egui::Event::Ime(egui::ImeEvent::Preedit(s.into()));
        // compose a jamo, then Backspace it away: only an empty preedit arrives
        run(
            &mut doc,
            &mut body,
            vec![egui::Event::Ime(egui::ImeEvent::Enabled)],
        );
        run(&mut doc, &mut body, vec![pre("ㅇ")]);
        run(&mut doc, &mut body, vec![pre("")]);
        for e in ["1", ".", " "] {
            run(&mut doc, &mut body, vec![egui::Event::Text(e.into())]);
        }
        assert_eq!(doc.tabs[0].body, "  1. ", "{:?}", doc.tabs[0].body);
    }
    #[test]
    fn a_symbol_or_hanja_picked_from_the_ime_list_replaces_the_composition() {
        // ㅁ + 한자 opens the symbol list; the Enter, arrows or digit that pick
        // from it stay with the IME (vendor winit drops VK_PROCESSKEY presses),
        // so the frame carries only what egui-winit makes of the commit.
        let ctx = egui::Context::default();
        let mut doc = Document::default();
        let mut body = String::new();
        let mut t = 0.0;
        let mut run = |doc: &mut Document, body: &mut String, ev: Vec<egui::Event>| {
            t += 0.2;
            ui_frame(&ctx, doc, body, ev, t);
        };
        run(&mut doc, &mut body, vec![]);
        doc.requested_selection = Some(0..0);
        run(&mut doc, &mut body, vec![]);
        let ime = |e: egui::ImeEvent| egui::Event::Ime(e);
        let pre = |s: &str| ime(egui::ImeEvent::Preedit(s.into()));
        let picked = |s: &str| {
            vec![
                ime(egui::ImeEvent::Disabled),
                ime(egui::ImeEvent::Commit(s.into())),
                ime(egui::ImeEvent::Disabled),
                ime(egui::ImeEvent::Disabled),
            ]
        };
        for e in ["1", ".", " "] {
            run(&mut doc, &mut body, vec![egui::Event::Text(e.into())]);
        }
        run(&mut doc, &mut body, vec![ime(egui::ImeEvent::Enabled)]);
        run(&mut doc, &mut body, vec![pre("ㅁ")]);
        // the list is open: the jamo stays as the composition
        run(&mut doc, &mut body, vec![pre("ㅁ")]);
        assert!(doc.ime);
        run(&mut doc, &mut body, picked("※"));
        assert!(!doc.ime);
        assert_eq!(doc.tabs[0].body, "  1. ※", "{:?}", doc.tabs[0].body);
        // a syllable converted to Hanja, then plain Hangul after it
        run(&mut doc, &mut body, vec![ime(egui::ImeEvent::Enabled)]);
        run(&mut doc, &mut body, vec![pre("ㅎ")]);
        run(&mut doc, &mut body, vec![pre("한")]);
        run(&mut doc, &mut body, picked("韓"));
        run(&mut doc, &mut body, vec![ime(egui::ImeEvent::Enabled)]);
        run(&mut doc, &mut body, vec![pre("ㄱ")]);
        run(&mut doc, &mut body, vec![pre("글")]);
        run(
            &mut doc,
            &mut body,
            vec![
                ime(egui::ImeEvent::Disabled),
                ime(egui::ImeEvent::Commit("글".into())),
                ime(egui::ImeEvent::Disabled),
            ],
        );
        assert_eq!(doc.tabs[0].body, "  1. ※韓글", "{:?}", doc.tabs[0].body);
        // the list helpers still work after a picked symbol
        run(&mut doc, &mut body, vec![key(Key::Enter, Modifiers::NONE)]);
        assert_eq!(
            doc.tabs[0].body, "  1. ※韓글\n  2. ",
            "{:?}",
            doc.tabs[0].body
        );
    }
    #[test]
    fn a_caret_moved_by_undo_scrolls_into_view() {
        let ctx = egui::Context::default();
        let mut doc = Document::default();
        let mut body: String = (0..120).map(|i| format!("줄 {i}\n")).collect();
        doc.tabs[0].body = body.clone();
        let mut t = 0.0;
        let mut run = |doc: &mut Document, body: &mut String, ev: Vec<egui::Event>| {
            t += 0.2;
            ui_frame(&ctx, doc, body, ev, t);
        };
        run(&mut doc, &mut body, vec![]);
        // caret at the very end (scrolls to the bottom), then type there
        doc.requested_selection = Some(body.chars().count()..body.chars().count());
        for _ in 0..3 {
            run(&mut doc, &mut body, vec![]);
        }
        run(&mut doc, &mut body, vec![egui::Event::Text("끝".into())]);
        run(&mut doc, &mut body, vec![]);
        // an undo step far above: the caret jumps to the first line
        let old = doc.tabs[0].body.replacen("줄 0", "줄 영", 1);
        doc.undo.push(
            "본문 편집",
            UndoKind::Body {
                tab: 0,
                text: old,
                spans: vec![],
            },
            99.0,
        );
        run(&mut doc, &mut body, vec![key(Key::Z, Modifiers::CTRL)]);
        for _ in 0..4 {
            run(&mut doc, &mut body, vec![]);
        }
        let (clip, caret) = LAST_CARET.with(|c| c.get()).expect("the caret moved");
        assert!(
            caret.top() < 200.,
            "the caret is near the top of the text: {caret:?}"
        );
        assert!(
            clip.contains_rect(caret),
            "the view follows the caret: view {clip:?} caret {caret:?}"
        );
    }
    #[test]
    fn a_table_scrolled_half_out_of_the_body_is_clipped_to_the_body() {
        let ctx = egui::Context::default();
        ctx.set_visuals(egui::Visuals::light());
        let mut doc = Document::default();
        let mut table = Table::new(8, 2);
        for r in 0..8 {
            table.cells[r][0].text = format!("셀{r}");
        }
        let mut body = "\n".repeat(3);
        doc.tabs[0].body = body.clone();
        doc.tabs[0].insert_table(3..3, table);
        body = doc.tabs[0].body.clone();
        let mut top_of_body = 0.0_f32;
        let mut shapes = vec![];
        for i in 0..6 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(500., 260.),
                )),
                time: Some(i as f64 * 0.1),
                ..Default::default()
            };
            if i == 2 {
                // put the caret after the table so the view scrolls down past its top
                doc.requested_selection = Some(5..5);
            }
            let out = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.label("제목 영역");
                    ui.separator();
                    top_of_body = ui.cursor().top();
                    show(ui, &mut body, &mut doc, "tbl_clip_test");
                });
            });
            shapes = out.shapes;
        }
        let mut seen = 0;
        for cs in &shapes {
            let mut stack = vec![&cs.shape];
            while let Some(sh) = stack.pop() {
                match sh {
                    egui::Shape::Vec(v) => stack.extend(v.iter()),
                    egui::Shape::Rect(r) if r.stroke.color == Color32::BLACK => {
                        seen += 1;
                        assert!(
                            cs.clip_rect.top() >= top_of_body - 4.0,
                            "a table border is clipped to the body: clip {:?}, body top {top_of_body}",
                            cs.clip_rect
                        );
                    }
                    _ => {}
                }
            }
        }
        assert!(seen > 0, "table borders were drawn");
    }
    #[test]
    fn alt_enter_breaks_a_line_inside_the_edited_cell_and_the_copy_keeps_it_in_one_cell() {
        let ctx = egui::Context::default();
        let mut doc = Document::default();
        doc.tabs[0].insert_table(0..0, Table::new(2, 2));
        let mut body = doc.tabs[0].body.clone();
        let mut t = 0.0;
        let mut run = |doc: &mut Document, body: &mut String, ev: Vec<egui::Event>| {
            t += 0.2;
            ui_frame(&ctx, doc, body, ev, t);
        };
        for _ in 0..3 {
            run(&mut doc, &mut body, vec![]);
        }
        let area = table_area(&ctx);
        for ev in click(area.min + Vec2::new(60., 16.)) {
            run(&mut doc, &mut body, ev);
        }
        run(&mut doc, &mut body, vec![egui::Event::Text("첫줄".into())]);
        run(&mut doc, &mut body, vec![]);
        run(&mut doc, &mut body, vec![key(Key::Enter, Modifiers::ALT)]);
        run(&mut doc, &mut body, vec![]);
        run(&mut doc, &mut body, vec![egui::Event::Text("둘째".into())]);
        run(&mut doc, &mut body, vec![]);
        assert!(
            doc.tsel.as_ref().unwrap().editing,
            "Alt+Enter keeps editing the cell"
        );
        run(&mut doc, &mut body, vec![key(Key::Enter, Modifiers::NONE)]);
        run(&mut doc, &mut body, vec![]);
        let Block::Table(table) = &doc.tabs[0].blocks[0] else {
            unreachable!()
        };
        assert_eq!(table.cells[0][0].text, "첫줄\n둘째");
        // Excel gets the line break inside one cell: quoted text, <br> in the cell
        assert!(crate::table_edit::table_tsv(table).starts_with("\"첫줄\n둘째\"\t"));
        let html = crate::table_edit::table_html(table);
        assert!(html.contains("첫줄<br style='mso-data-placement:same-cell;'>둘째"));
    }
    #[test]
    fn a_right_click_on_a_picture_opens_its_toolbar_at_the_mouse() {
        let ctx = egui::Context::default();
        let mut doc = Document::default();
        let pic = Picture::from_rgba(0, "p".into(), vec![255; 40 * 40 * 4], [40, 40], 1., false);
        doc.tabs[0].insert_picture(0..0, pic);
        let mut body = doc.tabs[0].body.clone();
        let mut t = 0.0;
        let mut run = |doc: &mut Document, body: &mut String, ev: Vec<egui::Event>| {
            t += 0.2;
            ui_frame(&ctx, doc, body, ev, t);
        };
        for _ in 0..3 {
            run(&mut doc, &mut body, vec![]);
        }
        let at = egui::pos2(30., 30.);
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        run(&mut doc, &mut body, vec![egui::Event::PointerMoved(at)]);
        run(&mut doc, &mut body, vec![button(true)]);
        run(&mut doc, &mut body, vec![button(false)]);
        run(&mut doc, &mut body, vec![]);
        assert!(doc.selected_picture.is_some(), "the picture is selected");
        let tool = ctx
            .memory(|m| {
                m.areas()
                    .visible_layer_ids()
                    .into_iter()
                    .filter(|l| l.order == egui::Order::Foreground)
                    .find_map(|l| m.area_rect(l.id))
            })
            .expect("the picture toolbar is shown");
        assert!(
            (tool.min - at).length() < 40.,
            "the toolbar is at the mouse: toolbar {tool:?}, mouse {at:?}"
        );
    }
    #[test]
    fn a_right_click_on_a_table_cell_opens_the_table_menu() {
        let ctx = egui::Context::default();
        let mut doc = Document::default();
        doc.tabs[0].insert_table(0..0, Table::new(2, 2));
        let mut body = doc.tabs[0].body.clone();
        let mut t = 0.0;
        let mut run = |doc: &mut Document, body: &mut String, ev: Vec<egui::Event>| {
            t += 0.2;
            ui_frame(&ctx, doc, body, ev, t);
        };
        for _ in 0..3 {
            run(&mut doc, &mut body, vec![]);
        }
        let area = table_area(&ctx);
        let at = area.left_top() + egui::vec2(12., 10.);
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        run(&mut doc, &mut body, vec![egui::Event::PointerMoved(at)]);
        run(&mut doc, &mut body, vec![button(true)]);
        run(&mut doc, &mut body, vec![button(false)]);
        run(&mut doc, &mut body, vec![]);
        assert!(crate::float::shown_in(&ctx), "the table menu is shown");
    }
    #[test]
    fn column_drag_resizes_and_round_trips_history() {
        let ctx = egui::Context::default();
        let mut doc = Document::default();
        doc.tabs[0].insert_table(0..0, Table::new(2, 2));
        let mut body = doc.tabs[0].body.clone();
        let mut time = 0.;
        let mut run = |doc: &mut Document, body: &mut String, events| {
            time += 0.2;
            ui_frame(&ctx, doc, body, events, time);
        };
        for _ in 0..4 {
            run(&mut doc, &mut body, vec![]);
        }
        let area = table_area(&ctx);
        let from = area.min + egui::vec2(120., 15.);
        let to = from + egui::vec2(45., 0.);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        run(&mut doc, &mut body, vec![egui::Event::PointerMoved(from)]);
        run(&mut doc, &mut body, vec![button(from, true)]);
        run(&mut doc, &mut body, vec![egui::Event::PointerMoved(to)]);
        run(&mut doc, &mut body, vec![]);
        run(&mut doc, &mut body, vec![button(to, false)]);
        let width = |doc: &Document| match &doc.tabs[0].blocks[0] {
            Block::Table(t) => t.col_widths[0],
            _ => unreachable!(),
        };
        assert!((width(&doc) - 165.).abs() < 1., "width {}", width(&doc));
        assert_eq!(doc.undo_steps(), 1);
        doc.undo().unwrap();
        assert_eq!(width(&doc), 120.);
        doc.redo().unwrap();
        assert!((width(&doc) - 165.).abs() < 1.);
    }

    #[test]
    fn a_row_grows_with_line_breaks_and_keeps_the_height_the_user_drags_it_to() {
        let ctx = egui::Context::default();
        let mut doc = Document::default();
        let mut table = Table::new(2, 2);
        table.cells[0][0].text = "첫째\n둘째\n셋째".into();
        table.cells[1][0].text = "짧음".into();
        doc.tabs[0].insert_table(0..0, table);
        let mut body = doc.tabs[0].body.clone();
        let mut t = 0.0;
        let mut run = |doc: &mut Document, body: &mut String, ev: Vec<egui::Event>| {
            t += 0.2;
            ui_frame(&ctx, doc, body, ev, t);
        };
        for _ in 0..4 {
            run(&mut doc, &mut body, vec![]);
        }
        let edges = ROW_EDGES.with(|e| e.borrow().clone());
        let area = table_area(&ctx);
        let first_h = edges[0] - area.min.y;
        let second_h = edges[1] - edges[0] - 1.;
        assert!(first_h > 55., "three lines make the row taller: {first_h}");
        assert!(
            (second_h - 32.).abs() < 1.,
            "a short row keeps the table's row height: {second_h}"
        );
        // drag the first row's bottom edge up: the new height is kept
        let from = egui::pos2(area.min.x + 100., edges[0] + 0.5);
        let to = egui::pos2(from.x, from.y - 30.);
        let btn = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        run(&mut doc, &mut body, vec![egui::Event::PointerMoved(from)]);
        run(&mut doc, &mut body, vec![btn(from, true)]);
        run(&mut doc, &mut body, vec![egui::Event::PointerMoved(to)]);
        run(&mut doc, &mut body, vec![]);
        run(&mut doc, &mut body, vec![btn(to, false)]);
        run(&mut doc, &mut body, vec![]);
        let Block::Table(tb) = &doc.tabs[0].blocks[0] else {
            unreachable!()
        };
        let manual = tb.row_manual[0];
        assert!(
            manual > 20. && manual < first_h - 20.,
            "the row was set shorter than its content: {manual} (was {first_h})"
        );
        assert_eq!(doc.undo_steps(), 1, "the drag is one undo step");
        // more lines in the cell do not change a height the user set
        if let Block::Table(tb) = &mut doc.tabs[0].blocks[0] {
            tb.cells[0][0].text.push_str("\n넷째\n다섯째");
        }
        run(&mut doc, &mut body, vec![]);
        let edges2 = ROW_EDGES.with(|e| e.borrow().clone());
        assert!(
            ((edges2[0] - table_area(&ctx).min.y) - (manual + 0.)).abs() < 1.5,
            "the dragged height stays"
        );
        // undo gives the automatic height back
        run(
            &mut doc,
            &mut body,
            vec![egui::Event::PointerMoved(egui::pos2(
                area.min.x + 100.,
                area.min.y + 10.,
            ))],
        );
        let steps = doc.undo_steps();
        assert!(steps >= 1);
        let before = doc.undo.entries.len();
        let _ = doc.undo();
        assert_eq!(doc.undo.entries.len(), before - 1);
        let Block::Table(tb) = &doc.tabs[0].blocks[0] else {
            unreachable!()
        };
        assert_eq!(tb.row_manual[0], 0., "back to growing with the content");
    }
    #[test]
    fn row_heights_follow_row_inserts_and_deletes() {
        let mut t = Table::new(3, 2);
        t.row_manual = vec![50., 0., 70.];
        crate::table_edit::insert_row(&mut t, 1);
        assert_eq!(t.row_manual, vec![50., 0., 0., 70.]);
        crate::table_edit::delete_rows(&mut t, 0, 0);
        assert_eq!(t.row_manual, vec![0., 0., 70.]);
        assert_eq!(t.row_manual.len(), t.cells.len());
    }
    #[test]
    fn layout_reserves_the_table_size_and_clamps_to_wrap_width() {
        let mut tab = Tab::new("본문".into());
        tab.body = "가".into();
        let mut table = Table::new(3, 2);
        table.col_widths = vec![120., 120.];
        table.row_height = 32.;
        tab.insert_table(1..1, table);
        tab.body.push('나');
        let sizes = table_sizes(&tab, 1.);
        let font = FontId::proportional(14.);
        let mut job = layout(
            &tab.body,
            &[],
            &Format::default(),
            font.clone(),
            font,
            Color32::BLACK,
        );
        // Wide enough that the table's natural width (120+120+2+2) fits.
        inline_tables(&mut job, &sizes, 300., 1.);
        assert_eq!(job.text, "가\u{3000}나");
        let full = &job.sections[1].format;
        assert_eq!(full.font_id.size, 244.);
        assert_eq!(full.line_height, Some(3. * 33. + 4.));
        assert_eq!(full.color, Color32::TRANSPARENT);
        // A narrower wrap clamps the reserved width: `table_widget`'s own
        // horizontal scroll area absorbs the rest, with its bar below.
        let clamped = sizes[0].at(100.);
        assert_eq!(clamped.x, 96.);
        assert_eq!(clamped.y, 3. * 33. + BAR_ROOM);
    }
}
#[cfg(test)]
mod spacer_tests {
    use super::*;
    fn context(spacer: bool) -> egui::Context {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        if let Ok(bytes) = std::fs::read("C:/Windows/Fonts/malgun.ttf") {
            fonts
                .font_data
                .insert("korean".into(), egui::FontData::from_owned(bytes).into());
            fonts
                .families
                .get_mut(&FontFamily::Proportional)
                .unwrap()
                .insert(0, "korean".into());
        }
        if spacer {
            add_spacer_font(&mut fonts);
        }
        ctx.set_fonts(fonts);
        ctx
    }
    fn memo() -> (Document, String) {
        let mut doc = Document::default();
        let mut table = Table::new(30, 14);
        for r in 0..30 {
            for c in 0..14 {
                table.cells[r][c].text = format!("셀 {r}-{c} 한글");
            }
        }
        doc.tabs[0].body = "앞 글\n\n뒤 글".into();
        doc.tabs[0].insert_table(4..4, table);
        let body = doc.tabs[0].body.clone();
        (doc, body)
    }
    /// One frame at a window size: (time in ms, where the table was drawn).
    fn frame(
        ctx: &egui::Context,
        doc: &mut Document,
        body: &mut String,
        size: Vec2,
        i: usize,
    ) -> (f64, egui::Rect) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            time: Some(i as f64 * 0.016),
            max_texture_side: Some(16384),
            ..Default::default()
        };
        let t = std::time::Instant::now();
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                show(ui, body, doc, "spacer_test");
            });
        });
        let ms = t.elapsed().as_secs_f64() * 1000.;
        (ms, LAST_TABLE_RECT.with(|r| r.get()).expect("table drawn"))
    }
    #[test]
    fn the_spacer_font_has_one_em_wide_glyph_and_nothing_to_draw() {
        let ctx = context(true);
        let _ = ctx.run(Default::default(), |ctx| {
            let family = FontFamily::Name(SPACER_FONT.into());
            for size in [10., 100., 1500.] {
                let w =
                    ctx.fonts(|f| f.glyph_width(&FontId::new(size, family.clone()), '\u{3000}'));
                assert!((w - size).abs() < 0.01, "{size}: {w}");
            }
        });
    }
    /// Tables sit exactly where they did with the old (text font) spacer,
    /// narrow, maximized and at widths in between.
    #[test]
    fn a_table_is_laid_out_the_same_with_the_spacer_font() {
        let (old, new) = (context(false), context(true));
        let (mut doc_a, mut body_a) = memo();
        let (mut doc_b, mut body_b) = memo();
        let mut i = 0;
        for size in [
            Vec2::new(420., 360.),
            Vec2::new(1920., 1040.),
            Vec2::new(733., 500.),
            Vec2::new(1111., 640.),
        ] {
            let (mut a, mut b) = (egui::Rect::NOTHING, egui::Rect::NOTHING);
            for _ in 0..3 {
                a = frame(&old, &mut doc_a, &mut body_a, size, i).1;
                b = frame(&new, &mut doc_b, &mut body_b, size, i).1;
                i += 1;
            }
            for (x, y) in [
                (a.left(), b.left()),
                (a.top(), b.top()),
                (a.right(), b.right()),
                (a.bottom(), b.bottom()),
            ] {
                assert!((x - y).abs() <= 1., "{size:?}: {a:?} vs {b:?}");
            }
        }
        assert_eq!(body_a, body_b);
    }
    /// Maximizing or resizing a memo with a table must not put a
    /// table-sized glyph into the font atlas.
    #[test]
    fn resizing_a_memo_with_a_table_does_not_grow_the_font_atlas() {
        let ctx = context(true);
        let (mut doc, mut body) = memo();
        for i in 0..3 {
            frame(&ctx, &mut doc, &mut body, Vec2::new(420., 360.), i);
        }
        // Every glyph the memo uses is in the atlas now.
        frame(&ctx, &mut doc, &mut body, Vec2::new(1920., 1040.), 3);
        let before = ctx.fonts(|f| f.font_image_size());
        for i in 4..40 {
            frame(
                &ctx,
                &mut doc,
                &mut body,
                Vec2::new(500. + i as f32 * 30., 700.),
                i,
            );
        }
        frame(&ctx, &mut doc, &mut body, Vec2::new(1920., 1040.), 40);
        assert_eq!(ctx.fonts(|f| f.font_image_size()), before);
        assert!(before[1] <= 512, "atlas {before:?}");
    }
    /// `cargo test --release maximize_frame_time -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn maximize_frame_time() {
        for spacer in [false, true] {
            let ctx = context(spacer);
            let (mut doc, mut body) = memo();
            for i in 0..4 {
                frame(&ctx, &mut doc, &mut body, Vec2::new(420., 360.), i);
            }
            let (ms, _) = frame(&ctx, &mut doc, &mut body, Vec2::new(1920., 1040.), 4);
            println!(
                "spacer font {spacer}: maximize frame {ms:.2} ms, atlas {:?}",
                ctx.fonts(|f| f.font_image_size())
            );
        }
    }
}
#[cfg(test)]
mod layout_tests {
    use super::*;
    /// A small deterministic generator (no extra crate for tests).
    struct Rng(u64);
    impl Rng {
        fn next(&mut self, below: usize) -> usize {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((self.0 >> 33) as usize) % below.max(1)
        }
    }
    fn fonts() -> (FontId, FontId) {
        (
            FontId::proportional(14.),
            FontId::new(14., FontFamily::Name("bold".into())),
        )
    }
    fn random_spans(rng: &mut Rng, chars: usize, count: usize) -> Vec<Span> {
        (0..count)
            .map(|_| {
                // Past the end, empty and reversed ranges are all possible.
                let a = rng.next(chars + 4);
                let b = match rng.next(6) {
                    0 => a,
                    1 => a.saturating_sub(rng.next(5)),
                    2 => chars + rng.next(9),
                    _ => a + rng.next(12),
                };
                let bits = rng.next(16);
                Span {
                    range: a..b,
                    format: Format {
                        bold: bits & 1 != 0,
                        italic: bits & 2 != 0,
                        underline: bits & 4 != 0,
                        strike: bits & 8 != 0,
                        ..Default::default()
                    },
                }
            })
            .collect()
    }
    /// The quick `layout` gives exactly the job the original one did.
    #[test]
    fn layout_matches_the_reference_for_any_spans_and_links() {
        let (font, bold) = fonts();
        let color = Color32::from_rgb(20, 30, 40);
        let pieces = [
            "한글 메모 ",
            "plain ",
            "https://example.com/a?b=c ",
            "http://x.kr\n",
            "\n",
            "☐ 할 일\t",
            "xhttps://not.a.link ",
            "https://",
            "  ",
            "\u{3000}",
            "끝",
            "http:/no ",
            "https://a\u{3000}b ",
            "\u{1F642} ",
        ];
        let mut rng = Rng(7);
        for round in 0..400 {
            let mut text = String::new();
            for _ in 0..rng.next(14) {
                text.push_str(pieces[rng.next(pieces.len())]);
            }
            if round % 9 == 0 {
                text.push(placeholder(3));
            }
            let chars = text.chars().count();
            let count = rng.next(9);
            let spans = random_spans(&mut rng, chars, count);
            let base = Format {
                bold: round % 5 == 0,
                ..Default::default()
            };
            let got = layout(&text, &spans, &base, font.clone(), bold.clone(), color);
            let want = layout_reference(&text, &spans, &base, font.clone(), bold.clone(), color);
            assert!(got == want, "round {round}: {text:?} {spans:?}");
        }
        for text in [
            "",
            "https://only",
            " https://after.space",
            "\nhttp://after.line",
        ] {
            let base = Format::default();
            let got = layout(text, &[], &base, font.clone(), bold.clone(), color);
            let want = layout_reference(text, &[], &base, font.clone(), bold.clone(), color);
            assert!(got == want, "{text:?}");
        }
    }
    fn long_memo(spans: usize) -> (String, Vec<Span>) {
        let text =
            "긴 메모의 한 줄여요. plain text and 한글 https://example.com/page\n".repeat(400);
        let chars = text.chars().count();
        let mut rng = Rng(11);
        let spans = (0..spans)
            .map(|_| {
                let a = rng.next(chars);
                Span {
                    range: a..a + 1 + rng.next(30),
                    format: Format {
                        bold: true,
                        ..Default::default()
                    },
                }
            })
            .collect();
        (text, spans)
    }
    /// `cargo test --release layout_build_time -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn layout_build_time() {
        let (font, bold) = fonts();
        let base = Format::default();
        for count in [0, 50, 500, 3000] {
            let (text, spans) = long_memo(count);
            let time = |f: &dyn Fn() -> LayoutJob| {
                let t = std::time::Instant::now();
                for _ in 0..20 {
                    std::hint::black_box(f());
                }
                t.elapsed().as_secs_f64() * 1000. / 20.
            };
            let black = Color32::BLACK;
            let old =
                time(&|| layout_reference(&text, &spans, &base, font.clone(), bold.clone(), black));
            let new = time(&|| layout(&text, &spans, &base, font.clone(), bold.clone(), black));
            println!(
                "{} chars, {count} spans: before {old:.3} ms, after {new:.3} ms per frame",
                text.chars().count()
            );
        }
    }
}

#[cfg(test)]
mod flow_tests;
#[cfg(test)]
mod resize_bench;

/// Ctrl+V with an image on the clipboard, with two sticker windows open.
#[cfg(test)]
mod paste_focus_tests {
    use super::tests::CLIPBOARD_PICTURE;
    use super::*;

    fn picture() -> Picture {
        Picture {
            id: 0,
            instance: new_block_instance(),
            name: "붙여 넣은 이미지".into(),
            pixels: vec![255; 2 * 2 * 4],
            gif: None,
            width: 2,
            height: 2,
            scale: 1.,
            fit: false,
            file: String::new(),
            texture: None,
            texture_used: 0.,
        }
    }
    fn pictures(doc: &Document) -> usize {
        doc.tabs[0]
            .blocks
            .iter()
            .filter(|b| matches!(b, Block::Picture(_)))
            .count()
    }
    /// One frame of one window (viewport) of the shared context; `focused`
    /// is what the operating system says about that window.
    fn frame(
        ctx: &egui::Context,
        window: egui::ViewportId,
        focused: bool,
        doc: &mut Document,
        body: &mut String,
        events: Vec<egui::Event>,
        time: f64,
    ) {
        let mut viewports = egui::ViewportIdMap::default();
        viewports.insert(
            window,
            egui::ViewportInfo {
                focused: Some(focused),
                ..Default::default()
            },
        );
        let input = egui::RawInput {
            viewport_id: window,
            viewports,
            focused,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(500., 400.),
            )),
            events,
            time: Some(time),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                show(ui, body, doc, "sticker_body");
            });
        });
    }
    fn click(pos: egui::Pos2) -> Vec<egui::Event> {
        [true, false]
            .into_iter()
            .map(|pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            })
            .collect()
    }

    /// Two stickers both keep the text cursor of their last edit; the
    /// keyboard is only in the one the operating system gave the focus to.
    /// Pasting must not put the picture into the other one as well.
    #[test]
    fn a_pasted_picture_goes_only_to_the_window_with_the_keyboard_focus() {
        let ctx = egui::Context::default();
        let (win_a, win_b) = (
            egui::ViewportId::from_hash_of("a"),
            egui::ViewportId::from_hash_of("b"),
        );
        let (mut a, mut b) = (Document::default(), Document::default());
        let (mut body_a, mut body_b) = (a.tabs[0].body.clone(), b.tabs[0].body.clone());
        let mut t = 0.;
        let mut step = || {
            t += 0.05;
            t
        };
        // The user edited in both stickers: both have a text cursor.
        for (win, doc, body) in [(win_a, &mut a, &mut body_a), (win_b, &mut b, &mut body_b)] {
            frame(&ctx, win, true, doc, body, vec![], step());
            frame(
                &ctx,
                win,
                true,
                doc,
                body,
                click(egui::pos2(100., 80.)),
                step(),
            );
            frame(&ctx, win, true, doc, body, vec![], step());
        }
        // Now working in A; B is behind it. The key goes to one window only.
        let paste = || {
            vec![egui::Event::Key {
                key: Key::Paste,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            }]
        };
        CLIPBOARD_PICTURE.with(|p| *p.borrow_mut() = Some(picture()));
        frame(&ctx, win_a, true, &mut a, &mut body_a, paste(), step());
        frame(&ctx, win_b, false, &mut b, &mut body_b, vec![], step());
        assert_eq!(
            pictures(&a),
            1,
            "the window being typed in gets the picture"
        );
        assert_eq!(
            pictures(&b),
            0,
            "a window without the keyboard focus must not"
        );
        // Nothing more comes of the same key press, then the other direction.
        frame(&ctx, win_a, false, &mut a, &mut body_a, vec![], step());
        frame(&ctx, win_b, true, &mut b, &mut body_b, vec![], step());
        assert_eq!((pictures(&a), pictures(&b)), (1, 0));
        frame(&ctx, win_a, false, &mut a, &mut body_a, vec![], step());
        frame(&ctx, win_b, true, &mut b, &mut body_b, paste(), step());
        assert_eq!((pictures(&a), pictures(&b)), (1, 1));
        CLIPBOARD_PICTURE.with(|p| *p.borrow_mut() = None);
    }
}
