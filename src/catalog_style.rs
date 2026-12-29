//! Colors, fonts and row density of the project and folder views.
//!
//! The records live in `Saved::catalog_view_v1` next to the hidden folders
//! and are kept by every build; only the development view draws with them.
//! Folder colors color the list only: `Note.color`, project colors and wiki
//! colors never change through them. Project colors are read through
//! [`ProjectColors`], so a host with its own project color store can answer
//! instead of the map kept here.
#![cfg_attr(not(feature = "catalog-revamp"), allow(dead_code))]
use crate::icons::{paint_icon, Icon};
use eframe::egui::{self, Color32, FontId, Rect, Stroke, StrokeKind, Ui, Vec2};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::collections::BTreeMap;

pub(crate) type Rgb = [u8; 3];
type Map = serde_json::Map<String, serde_json::Value>;

/// The recommended palette (SPEC 3.3).
pub(crate) const PALETTE: [Rgb; 24] = [
    [0xE5, 0x73, 0x73],
    [0xF2, 0x8B, 0x82],
    [0xF6, 0xA1, 0x5F],
    [0xFB, 0xCB, 0x77],
    [0xF6, 0xD3, 0x65],
    [0xE5, 0xD9, 0x6A],
    [0xA8, 0xD7, 0x79],
    [0x72, 0xC7, 0xA5],
    [0x5D, 0xC6, 0xC2],
    [0x7A, 0xC9, 0xE7],
    [0x72, 0xA7, 0xE8],
    [0x6C, 0x8E, 0xE4],
    [0x8F, 0x88, 0xE8],
    [0xB3, 0x9D, 0xDB],
    [0xE2, 0xA6, 0xD2],
    [0xF0, 0xA9, 0xBA],
    [0xD4, 0xA4, 0x8C],
    [0xB9, 0xA6, 0x8D],
    [0xA3, 0xAC, 0xB9],
    [0x78, 0x89, 0x9B],
    [0x7E, 0x91, 0xA6],
    [0xB8, 0xC4, 0xD3],
    [0xCC, 0xD1, 0xD9],
    [0x93, 0xA3, 0x8F],
];

/// `#RRGGBB`: spaces around are ignored and `#` may be left out. Anything
/// else (three digits, an alpha pair, other characters) is refused.
pub(crate) fn parse_hex(text: &str) -> Option<Rgb> {
    let text = text.trim();
    let digits = text.strip_prefix('#').unwrap_or(text);
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let pair = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).ok();
    Some([pair(0)?, pair(2)?, pair(4)?])
}

pub(crate) fn hex(color: Rgb) -> String {
    format!("#{:02X}{:02X}{:02X}", color[0], color[1], color[2])
}

pub(crate) fn rgb(color: Rgb) -> Color32 {
    Color32::from_rgb(color[0], color[1], color[2])
}

/// The contrast text should keep against its background (WCAG AA).
pub(crate) const MIN_CONTRAST: f32 = 4.5;

fn linear(channel: u8) -> f32 {
    let c = channel as f32 / 255.;
    if c <= 0.039_28 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

pub(crate) fn luminance(c: Color32) -> f32 {
    0.2126 * linear(c.r()) + 0.7152 * linear(c.g()) + 0.0722 * linear(c.b())
}

pub(crate) fn contrast(a: Color32, b: Color32) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// Black or white, whichever reads better on `bg`; one of them always
/// reaches at least 4.58:1.
pub(crate) fn on_color(bg: Color32) -> Color32 {
    if contrast(Color32::BLACK, bg) >= contrast(Color32::WHITE, bg) {
        Color32::BLACK
    } else {
        Color32::WHITE
    }
}

/// `fg`, moved toward black or white just enough to read on `bg`.
pub(crate) fn readable(fg: Color32, bg: Color32) -> Color32 {
    let fg = Color32::from_rgb(fg.r(), fg.g(), fg.b());
    if contrast(fg, bg) >= MIN_CONTRAST {
        return fg;
    }
    let target = on_color(bg);
    (1..=10)
        .map(|k| crate::ui::lerp_color(fg, target, k as f32 / 10.))
        .find(|&c| contrast(c, bg) >= MIN_CONTRAST)
        .unwrap_or(target)
}

/// `color` as the paper of a memo, light enough for its dark letters.
pub(crate) fn paper(color: Rgb) -> Rgb {
    let light = (0..=20).map(|k| crate::ui::lerp_color(rgb(color), Color32::WHITE, k as f32 / 20.));
    let read = |c: &Color32| contrast(crate::INK, *c) >= MIN_CONTRAST;
    let c = light.into_iter().find(read).unwrap_or(Color32::WHITE);
    [c.r(), c.g(), c.b()]
}

/// `color` as a mark on `bg`: the pale colors of memos would not be seen on
/// a light window, so they are drawn deeper there.
pub(crate) fn mark(color: Color32, bg: Color32) -> Color32 {
    const SEEN: f32 = 1.7;
    let color = Color32::from_rgb(color.r(), color.g(), color.b());
    let deeper = |k: i32| {
        if luminance(bg) < 0.2 {
            return crate::ui::lerp_color(color, Color32::WHITE, k as f32 / 12.);
        }
        let power = 1. + k as f32 * 0.5;
        let deep = |c: u8| ((c as f32 / 255.).powf(power) * 255.).round() as u8;
        Color32::from_rgb(deep(color.r()), deep(color.g()), deep(color.b()))
    };
    let seen = |c: &Color32| contrast(*c, bg) >= SEEN;
    let tint = (0..=12).map(deeper).find(seen);
    // White has no deeper shade of its own.
    tint.unwrap_or_else(|| crate::ui::lerp_color(color, on_color(bg), 0.3))
}

/// The light wash of `color` used as a row background.
pub(crate) fn soft(bg: Color32, color: Color32) -> Color32 {
    crate::ui::lerp_color(bg, Color32::from_rgb(color.r(), color.g(), color.b()), 0.24)
}

/// How a group's color is shown in its row.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ColorMode {
    /// A 4 pt bar at the left edge, and the icon in the color.
    Bar,
    Dot,
    Icon,
    TitleBg,
    SoftBg,
    Text,
    Off,
}

#[cfg_attr(not(feature = "catalog-revamp"), allow(dead_code))]
impl ColorMode {
    /// Choices by saved code; 0 is the view's own default.
    pub(crate) const LABELS: [&'static str; 8] = [
        "기본",
        "왼쪽 막대",
        "점",
        "아이콘",
        "제목 배경",
        "연한 배경",
        "글자 색",
        "표시 안 함",
    ];

    /// An unknown code falls back to the view default: a left bar for
    /// projects, the icon for folders.
    pub(crate) fn from_code(code: u8, project: bool) -> Self {
        match code {
            1 => Self::Bar,
            2 => Self::Dot,
            3 => Self::Icon,
            4 => Self::TitleBg,
            5 => Self::SoftBg,
            6 => Self::Text,
            7 => Self::Off,
            _ if project => Self::Bar,
            _ => Self::Icon,
        }
    }
}

/// Fonts, sizes and density of one view (project or folder). Sizes are
/// logical points; the OS scale is egui's. `sanitized` gives the values
/// that are drawn, whatever was saved.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct ViewStyle {
    /// `PRESETS` index, or `CUSTOM`.
    pub preset: u8,
    /// A `composer::FONTS` name; empty: the program's UI font.
    pub group_font: String,
    pub group_size: f32,
    pub group_bold: bool,
    pub memo_font: String,
    pub memo_size: f32,
    pub memo_bold: bool,
    /// Counts and dates beside titles.
    pub meta_size: f32,
    /// A chosen title color (kept readable on the row); none: the theme's.
    pub group_text: Option<Rgb>,
    pub memo_text: Option<Rgb>,
    pub row_height: f32,
    pub row_gap: f32,
    pub indent: f32,
    pub icon_size: f32,
    /// `ColorMode::LABELS` index.
    pub color_mode: u8,
    pub counts: bool,
    /// Project view: done/total beside each project.
    pub progress: bool,
    pub dividers: bool,
    /// Once a choice, now always so: a memo made in a project with a color
    /// takes it. Kept for older versions that read it.
    pub project_color_new_memos: bool,
    /// Fields a later version wrote: kept as they are.
    #[serde(flatten)]
    pub other: Map,
}

pub(crate) struct Preset {
    pub name: &'static str,
    group: f32,
    memo: f32,
    meta: f32,
    row: f32,
    gap: f32,
    indent: f32,
    icon: f32,
}

/// 초슬림 · 슬림 · 기본 · 넓은형 (group title / row height as in SPEC 3.4).
pub(crate) const PRESETS: [Preset; 4] = [
    Preset {
        name: "초슬림",
        group: 12.,
        memo: 11.,
        meta: 10.,
        row: 22.,
        gap: 0.,
        indent: 12.,
        icon: 12.,
    },
    Preset {
        name: "슬림",
        group: 13.,
        memo: 12.,
        meta: 10.5,
        row: 26.,
        gap: 1.,
        indent: 14.,
        icon: 14.,
    },
    Preset {
        name: "기본",
        group: 14.,
        memo: 13.,
        meta: 11.5,
        row: 32.,
        gap: 2.,
        indent: 16.,
        icon: 16.,
    },
    Preset {
        name: "넓은형",
        group: 17.,
        memo: 15.,
        meta: 13.,
        row: 40.,
        gap: 3.,
        indent: 20.,
        icon: 20.,
    },
];
pub(crate) const CUSTOM: u8 = 4;
const DEFAULT_PRESET: usize = 2;

impl Default for ViewStyle {
    fn default() -> Self {
        let p = &PRESETS[DEFAULT_PRESET];
        Self {
            preset: DEFAULT_PRESET as u8,
            group_font: String::new(),
            group_size: p.group,
            group_bold: false,
            memo_font: String::new(),
            memo_size: p.memo,
            memo_bold: false,
            meta_size: p.meta,
            group_text: None,
            memo_text: None,
            row_height: p.row,
            row_gap: p.gap,
            indent: p.indent,
            icon_size: p.icon,
            color_mode: 0,
            counts: true,
            progress: true,
            dividers: false,
            project_color_new_memos: true,
            other: Map::new(),
        }
    }
}

fn clamp(value: f32, range: std::ops::RangeInclusive<f32>, default: f32) -> f32 {
    if value.is_finite() {
        value.clamp(*range.start(), *range.end())
    } else {
        default
    }
}

/// The smallest row that shows `size` text without cutting it.
pub(crate) fn row_for_text(size: f32) -> f32 {
    (size * 1.35 + 2.).ceil()
}

/// The largest title size a row `row` high shows without cutting it.
pub(crate) fn text_for_row(row: f32) -> f32 {
    ((row - 2.) / 1.35).floor()
}

#[cfg_attr(not(feature = "catalog-revamp"), allow(dead_code))]
impl ViewStyle {
    pub(crate) fn apply_preset(&mut self, k: usize) {
        let Some(p) = PRESETS.get(k) else {
            self.preset = CUSTOM;
            return;
        };
        self.preset = k as u8;
        self.group_size = p.group;
        self.memo_size = p.memo;
        self.meta_size = p.meta;
        self.row_height = p.row;
        self.row_gap = p.gap;
        self.indent = p.indent;
        self.icon_size = p.icon;
    }

    /// The preset these sizes are, or `CUSTOM`.
    pub(crate) fn matching_preset(&self) -> u8 {
        PRESETS
            .iter()
            .position(|p| {
                (p.group, p.memo, p.meta, p.row, p.gap, p.indent, p.icon)
                    == (
                        self.group_size,
                        self.memo_size,
                        self.meta_size,
                        self.row_height,
                        self.row_gap,
                        self.indent,
                        self.icon_size,
                    )
            })
            .map_or(CUSTOM, |k| k as u8)
    }

    /// The lowest row height the fonts and icon need.
    pub(crate) fn min_row(&self) -> f32 {
        row_for_text(self.group_size.max(self.memo_size))
            .max(self.icon_size + 6.)
            .clamp(22., 56.)
    }

    /// Values in range: sizes clamped, an unknown preset is custom, an
    /// unknown color mode is the view default, and a row is never lower
    /// than its text and icon need.
    pub(crate) fn sanitized(&self) -> Self {
        let d = Self::default();
        let mut s = self.clone();
        s.preset = if s.preset as usize <= PRESETS.len() {
            s.preset
        } else {
            CUSTOM
        };
        s.group_size = clamp(s.group_size, 10.0..=22.0, d.group_size);
        s.memo_size = clamp(s.memo_size, 10.0..=22.0, d.memo_size);
        s.meta_size = clamp(s.meta_size, 9.0..=18.0, d.meta_size);
        s.icon_size = clamp(s.icon_size, 12.0..=24.0, d.icon_size);
        s.row_gap = clamp(s.row_gap, 0.0..=8.0, d.row_gap);
        s.indent = clamp(s.indent, 8.0..=28.0, d.indent);
        s.row_height = clamp(s.row_height, 22.0..=56.0, d.row_height).max(s.min_row());
        if s.color_mode as usize >= ColorMode::LABELS.len() {
            s.color_mode = 0;
        }
        s
    }
}

/// One folder's or project's own look. For projects only the title fields
/// are used: project colors are kept by the [`ProjectColors`] provider.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct GroupStyle {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<Rgb>,
    /// Folders: do not take the nearest colored parent's color.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub no_inherit: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_size: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(flatten)]
    pub other: Map,
}

impl GroupStyle {
    pub(crate) fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// Keys of the sections in the saved view record.
pub(crate) const VIEW_KEYS: [&str; 2] = ["project_view", "folder_view"];
pub(crate) const FOLDER_STYLES: &str = "folder_styles";
pub(crate) const PROJECT_STYLES: &str = "project_styles";
pub(crate) const PROJECT_COLORS: &str = "project_colors";

/// All view styles of a workspace. `views` is indexed by catalog tab
/// (`PROJECT_TAB`, `FOLDER_TAB`).
#[derive(Default)]
pub(crate) struct Styles {
    pub views: [ViewStyle; 2],
    pub folders: BTreeMap<usize, GroupStyle>,
    pub projects: BTreeMap<usize, GroupStyle>,
    /// The public project color store (see [`ProjectColors`]).
    pub project_colors: BTreeMap<usize, Rgb>,
    /// Bumped by every change, for what is derived from the styles.
    pub revision: u64,
}

fn take<T: DeserializeOwned>(extra: &mut Map, key: &str) -> Option<T> {
    let value = serde_json::from_value(extra.get(key)?.clone()).ok()?;
    extra.remove(key);
    Some(value)
}

impl Styles {
    pub(crate) fn is_default(&self) -> bool {
        self.views.iter().all(|v| *v == ViewStyle::default())
            && self.folders.is_empty()
            && self.projects.is_empty()
            && self.project_colors.is_empty()
    }

    /// Read the sections out of `extra`, the record's fields besides the
    /// hidden folders. A section that reads is taken out of `extra`; one
    /// that does not stays there, raw, and is written back unchanged while
    /// its defaults are used. Entries beyond the folder or project list are
    /// dropped (a new folder or project would otherwise inherit them);
    /// entries of deleted ones stay for the recycle bin.
    pub(crate) fn read(extra: &mut Map, folders: usize, projects: usize) -> Self {
        let mut styles = Self::default();
        for (tab, key) in VIEW_KEYS.iter().enumerate() {
            if let Some(view) = take::<ViewStyle>(extra, key) {
                styles.views[tab] = view;
            }
        }
        if let Some(list) = take::<Vec<(usize, GroupStyle)>>(extra, FOLDER_STYLES) {
            styles.folders = list
                .into_iter()
                .filter(|(id, style)| *id < folders && !style.is_default())
                .collect();
        }
        if let Some(list) = take::<Vec<(usize, GroupStyle)>>(extra, PROJECT_STYLES) {
            styles.projects = list
                .into_iter()
                .filter(|(id, style)| *id < projects && !style.is_default())
                .collect();
        }
        if let Some(list) = take::<Vec<(usize, Rgb)>>(extra, PROJECT_COLORS) {
            styles.project_colors = list.into_iter().filter(|(id, _)| *id < projects).collect();
        }
        styles
    }

    /// Write the sections that differ from the defaults into `map`, over a
    /// raw value of the same key.
    pub(crate) fn write(&self, map: &mut Map) {
        for (tab, key) in VIEW_KEYS.iter().enumerate() {
            if self.views[tab] != ViewStyle::default() {
                if let Ok(value) = serde_json::to_value(&self.views[tab]) {
                    map.insert((*key).into(), value);
                }
            }
        }
        let mut put = |key: &str, value: serde_json::Result<serde_json::Value>, empty: bool| {
            if let (false, Ok(value)) = (empty, value) {
                map.insert(key.into(), value);
            }
        };
        put(
            FOLDER_STYLES,
            serde_json::to_value(self.folders.iter().collect::<Vec<_>>()),
            self.folders.is_empty(),
        );
        put(
            PROJECT_STYLES,
            serde_json::to_value(self.projects.iter().collect::<Vec<_>>()),
            self.projects.is_empty(),
        );
        put(
            PROJECT_COLORS,
            serde_json::to_value(self.project_colors.iter().collect::<Vec<_>>()),
            self.project_colors.is_empty(),
        );
    }
}

/// Where project colors come from. The public build keeps them in
/// `Styles::project_colors`; a host that already has project colors
/// answers from its own store instead, and the views draw whatever this
/// returns (none: the theme's neutral look).
pub(crate) trait ProjectColors {
    fn project_color(&self, id: usize) -> Option<Rgb>;
}

/// Changing a project color through the provider. Returns the color it had.
pub(crate) trait ProjectColorCommands: ProjectColors {
    fn set_project_color(&mut self, id: usize, color: Option<Rgb>) -> Option<Rgb>;
}

/// How a group row (folder, project, project folder or a status group) is
/// drawn.
#[derive(Clone, Debug)]
pub(crate) struct GroupLook {
    pub title: FontId,
    pub faux_bold: bool,
    pub count: FontId,
    pub icon: f32,
    pub mode: ColorMode,
    /// The group's color; none: the theme's.
    pub color: Option<Color32>,
    /// A title color chosen by the user.
    pub text: Option<Color32>,
}

/// What one group row shows.
pub(crate) struct GroupRow<'a> {
    pub selected: bool,
    pub hovered: bool,
    pub open: Option<bool>,
    pub icon: Icon,
    pub title: &'a str,
    pub count: Option<&'a str>,
    /// Room kept free at the right end, for a row button.
    pub reserve: f32,
}

/// Paint a group row into `rect`; returns the chevron's rectangle. The
/// geometry is the folder row's (chevron, 15 pt icon at 34, title at 48
/// with a 15 pt icon), scaled with the icon size.
/// Colors never stand alone: the chevron, icon and title stay, selection
/// is a fill or (on a colored row) an outline, and text keeps its contrast.
pub(crate) fn paint_group(ui: &Ui, rect: Rect, row: &GroupRow, look: &GroupLook) -> Rect {
    let tone = crate::ui::t(ui);
    let accent = crate::ui::accent(ui);
    let painter = ui.painter();
    let color = look
        .color
        .filter(|_| look.mode != ColorMode::Off)
        .map(|c| Color32::from_rgb(c.r(), c.g(), c.b()));
    let row_bg = match (color, look.mode) {
        (Some(c), ColorMode::TitleBg) => Some(c),
        (Some(c), ColorMode::SoftBg) => Some(soft(tone.bg, c)),
        _ => None,
    };
    if let Some(bg) = row_bg {
        painter.rect_filled(rect, 7., bg);
    }
    if row.selected {
        if row_bg.is_some() {
            painter.rect_stroke(
                rect.shrink(1.),
                7.,
                Stroke::new(2.0_f32, accent),
                StrokeKind::Inside,
            );
        } else {
            painter.rect_filled(rect, 7., tone.accent_soft);
        }
    } else if row.hovered {
        let fill = if row_bg.is_none() {
            tone.hover
        } else if ui.visuals().dark_mode {
            Color32::from_white_alpha(24)
        } else {
            Color32::from_black_alpha(16)
        };
        painter.rect_filled(rect, 7., fill);
    }
    let behind = row_bg.unwrap_or(if row.selected {
        tone.accent_soft
    } else {
        tone.bg
    });
    let title_bg = matches!((color, look.mode), (Some(_), ColorMode::TitleBg));
    let title_color = match (color, look.mode) {
        (Some(c), ColorMode::TitleBg) => on_color(c),
        _ if row.selected && row_bg.is_none() => accent,
        (Some(c), ColorMode::Text) => readable(c, behind),
        _ => match look.text {
            Some(t) => readable(t, behind),
            None if row_bg.is_some() => readable(tone.ink, behind),
            None => tone.ink,
        },
    };
    let seen = |c: Color32| mark(c, behind);
    let icon_color = match (color, look.mode) {
        _ if title_bg => title_color,
        (Some(c), ColorMode::Bar | ColorMode::Icon) => seen(c),
        _ if row.selected => accent,
        _ => tone.muted,
    };
    let cy = rect.center().y;
    if let (Some(c), ColorMode::Bar) = (color, look.mode) {
        painter.rect_filled(
            Rect::from_min_max(
                egui::pos2(rect.left() + 1., rect.top() + 4.),
                egui::pos2(rect.left() + 5., rect.bottom() - 4.),
            ),
            2.,
            seen(c),
        );
    }
    let chevron = Rect::from_center_size(egui::pos2(rect.left() + 13., cy), Vec2::splat(18.));
    if let Some(open) = row.open {
        paint_icon(
            painter,
            chevron.shrink(4.),
            if open {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            },
            if title_bg { title_color } else { tone.muted },
        );
    }
    let icon_x = rect.left() + 26.5 + look.icon / 2.;
    paint_icon(
        painter,
        Rect::from_center_size(egui::pos2(icon_x, cy), Vec2::splat(look.icon)),
        row.icon,
        icon_color,
    );
    let mut x = icon_x + look.icon / 2. + 6.5;
    if let (Some(c), ColorMode::Dot) = (color, look.mode) {
        painter.circle_filled(egui::pos2(x + 4., cy), 4., seen(c));
        x += 13.;
    }
    let mut right = rect.right() - 10. - row.reserve;
    if let Some(count) = row.count {
        let count_color = if title_bg { title_color } else { tone.faint };
        let galley = painter.layout_no_wrap(count.into(), look.count.clone(), count_color);
        let size = galley.size();
        painter.galley(
            egui::pos2(right - size.x, cy - size.y / 2.),
            galley,
            count_color,
        );
        right -= size.x + 8.;
    }
    // A long title ends in "…" before the count instead of being cut.
    let mut job =
        egui::text::LayoutJob::simple_singleline(row.title.into(), look.title.clone(), title_color);
    job.wrap = egui::text::TextWrapping::truncate_at_width((right - x).max(1.));
    let galley = painter.layout_job(job);
    let at = egui::pos2(x, cy - galley.size().y / 2.);
    let clip = Rect::from_min_max(
        egui::pos2(x, rect.top()),
        egui::pos2(right.max(x) + 1., rect.bottom()),
    );
    let text = painter.with_clip_rect(clip);
    if look.faux_bold {
        text.galley(at + Vec2::new(0.6, 0.), galley.clone(), title_color);
    }
    text.galley(at, galley, title_color);
    chevron
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_input_is_validated_before_anything_is_stored() {
        assert_eq!(parse_hex(" #e57373 "), Some([0xE5, 0x73, 0x73]));
        assert_eq!(parse_hex("72A7E8"), Some([0x72, 0xA7, 0xE8]));
        for bad in [
            "",
            "#",
            "#fff",
            "#12345",
            "#1234567",
            "#12345g",
            "＃123456",
            "#e5 73 73",
        ] {
            assert_eq!(parse_hex(bad), None, "{bad}");
        }
        for color in PALETTE {
            assert_eq!(parse_hex(&hex(color)), Some(color));
        }
        let unique: std::collections::BTreeSet<_> = PALETTE.iter().collect();
        assert_eq!(unique.len(), 24);
    }

    #[test]
    fn text_on_any_palette_color_and_theme_keeps_its_contrast() {
        let backgrounds = [
            crate::ui::light_tone(0).bg,
            crate::ui::light_tone(1).bg,
            crate::ui::light_tone(2).bg,
            crate::ui::theme_tone(true, false).bg,
            crate::ui::theme_tone(true, true).bg,
        ];
        for color in PALETTE.map(rgb) {
            assert!(contrast(on_color(color), color) >= MIN_CONTRAST);
            for bg in backgrounds {
                assert!(contrast(readable(color, bg), bg) >= MIN_CONTRAST);
                let wash = soft(bg, color);
                assert!(contrast(readable(crate::ui::tone(false).ink, wash), wash) >= MIN_CONTRAST);
            }
        }
        // A color that already reads is kept as it is.
        assert_eq!(readable(Color32::BLACK, Color32::WHITE), Color32::BLACK);
    }

    #[test]
    fn sanitizing_clamps_every_saved_value_and_keeps_rows_tall_enough() {
        let mut style = ViewStyle {
            preset: 99,
            group_size: 400.,
            memo_size: f32::NAN,
            meta_size: -3.,
            row_height: 2.,
            row_gap: 90.,
            indent: f32::INFINITY,
            icon_size: 1.,
            color_mode: 200,
            ..Default::default()
        };
        let s = style.sanitized();
        assert_eq!(s.preset, CUSTOM);
        assert_eq!((s.group_size, s.memo_size, s.meta_size), (22., 13., 9.));
        assert_eq!((s.row_gap, s.indent, s.icon_size), (8., 16., 12.));
        assert_eq!(s.color_mode, 0);
        assert!(s.row_height >= row_for_text(22.) && s.row_height <= 56.);
        style.apply_preset(0);
        let slim = style.sanitized();
        assert_eq!((slim.group_size, slim.row_height), (12., 22.));
        assert!(slim.row_height >= slim.min_row());
        assert!(text_for_row(slim.row_height) >= slim.group_size);
        style.apply_preset(7);
        assert_eq!(style.preset, CUSTOM);
    }

    #[test]
    fn unreadable_sections_stay_raw_and_readable_ones_drop_stale_ids() {
        let mut extra: Map = serde_json::from_value(serde_json::json!({
            "folder_view": {"group_size": 18.0, "color_mode": 4, "later": [1]},
            "project_view": "broken",
            "folder_styles": [[0, {"color": [1, 2, 3]}], [9, {"color": [4, 5, 6]}]],
            "project_colors": [[0, [300, 0, 0]]],
            "project_styles": [[0, {}], [1, {"bold": true}], [5, {"bold": true}]],
            "unknown": true
        }))
        .unwrap();
        let styles = Styles::read(&mut extra, 2, 2);
        assert_eq!(styles.views[1].group_size, 18.);
        assert_eq!(styles.views[1].other["later"], serde_json::json!([1]));
        assert_eq!(styles.views[0], ViewStyle::default());
        assert_eq!(styles.folders.keys().copied().collect::<Vec<_>>(), [0]);
        assert!(styles.project_colors.is_empty());
        assert_eq!(
            styles.projects.keys().copied().collect::<Vec<_>>(),
            [1],
            "an empty style is no style; ID 5 is beyond the projects"
        );
        // The unreadable sections and unknown fields are kept for writing back.
        assert_eq!(
            extra.keys().cloned().collect::<Vec<_>>(),
            ["project_colors", "project_view", "unknown"]
        );
        let mut written = extra.clone();
        styles.write(&mut written);
        assert_eq!(written["project_view"], serde_json::json!("broken"));
        assert_eq!(written["folder_view"]["later"], serde_json::json!([1]));
        assert_eq!(
            written["folder_styles"],
            serde_json::json!([[0, {"color": [1, 2, 3]}]])
        );
        assert!(Styles::default().is_default());
        let mut nothing = Map::new();
        Styles::default().write(&mut nothing);
        assert!(nothing.is_empty(), "defaults are not written");
    }
}
