//! Saving and loading everything the user makes: memos, projects, links,
//! the wiki tree, folders, trash and settings.
//!
//! Data lives in `data.db` (SQLite) in the data folder (by default
//! `%APPDATA%\OhMemoJang\data`): one row per memo plus one row for the
//! rest (projects, wiki tree, settings, open memo windows). Pictures are PNG
//! or original GIF files named by their content, written once and never
//! deleted; a saved picture is read back only while it is on screen, and lists
//! use small cached thumbnails (`images\thumbs`).
//!
//! `App::autosave` runs after user input (at most every two seconds), once a
//! minute as a safety net, and on exit; it writes only the memos that changed.
//! An older `data.json` is moved into the database on first start, and
//! deleted once the database reads back the same.
use crate::composer::{Block, Cell, Document, Format, Picture, Span, Tab, Table};
use crate::*;
use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

mod place;
pub mod start;
mod writer;

/// The database file.
pub const DB: &str = "data.db";
/// The single-file format used before 0.4 (and still readable).
pub const FILE: &str = "data.json";

#[derive(Serialize, Deserialize, Default, Clone, PartialEq)]
#[serde(default)]
pub struct Saved {
    pub version: u32,
    pub notes: Vec<NoteRec>,
    pub projects: Vec<String>,
    pub links: Vec<(usize, usize)>,
    pub wiki_tabs: Vec<String>,
    pub wiki_folders: Vec<WikiFolderRec>,
    pub folder_open: Vec<usize>,
    pub catalog_folders: Vec<CatalogFolderRec>,
    pub catalog_assignments: Vec<(usize, usize)>,
    pub catalog_manual_order: Vec<(crate::catalog::OrderScope, Vec<usize>)>,
    pub project_folders: Vec<crate::catalog::ProjectFolder>,
    pub project_folder_assignments: Vec<(usize, usize)>,
    /// Catalog view settings (`CatalogViewRec`), kept as raw JSON: a record
    /// this version cannot read never fails the load and is written back
    /// unchanged. Absent when there is nothing to keep.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub catalog_view_v1: Option<serde_json::Value>,
    pub hidden_projects: Vec<usize>,
    pub deleted_projects: Vec<usize>,
    /// Wiki tabs deleted (soft) so they stay gone after a restart.
    pub deleted_wiki_tabs: Vec<usize>,
    /// The tabs in the user's order, and those hidden from the bar.
    #[serde(deserialize_with = "lenient_list")]
    pub wiki_tab_order: Vec<usize>,
    #[serde(deserialize_with = "lenient_list")]
    pub hidden_wiki_tabs: Vec<usize>,
    /// Version of the usage guide the memos in the guide tab were written for.
    pub guide_version: u32,
    /// The wiki tab with the guide, whatever it is called.
    pub guide_tab: Option<usize>,
    /// Colors given to wiki tabs.
    pub wiki_tab_colors: BTreeMap<usize, [u8; 4]>,
    /// Where the first-run tutorial stands (0: not running).
    pub tutorial: u32,
    pub tutorial_notes: Vec<usize>,
    pub my_holidays: Vec<crate::holidays::MyHoliday>,
    #[serde(deserialize_with = "lenient_list")]
    pub my_days: Vec<crate::anniversary::MyDay>,
    #[serde(deserialize_with = "lenient_list")]
    pub vacations: Vec<crate::vacation::Vacation>,
    /// Pinned tables / pictures of the collections (memo, tab, block id,
    /// picture).
    pub pinned_content: Vec<(usize, usize, u32, bool)>,
    pub pinned_content_by_tab: Option<Vec<(usize, u64, u32, bool)>>,
    /// Flat bookmark fallback for saves and applications without folder support.
    pub bookmarks: Option<Vec<(String, String)>>,
    pub bookmark_sources: Vec<crate::media::BookmarkSource>,
    pub bookmark_layout: crate::media::BookmarkLayout,
    /// Bookmark comments and pins: (address, comment, pinned).
    pub bookmark_marks: Vec<(String, String, bool)>,
    pub deleted_at: Vec<(usize, NaiveDateTime)>,
    /// Salted SHA-256 of memo passwords: "salt$hex".
    pub password_hashes: Vec<(usize, String)>,
    pub settings: SettingsRec,
    /// Memo windows open at the last save, reopened at start-up.
    pub session: Vec<SessionRec>,
}

impl Saved {
    fn needs_tab_id_upgrade(&self) -> bool {
        self.pinned_content_by_tab.is_none()
            || self.notes.iter().any(|note| {
                let mut ids = HashSet::new();
                note.document
                    .tabs
                    .iter()
                    .chain(&note.document.trash)
                    .any(|tab| tab.id == 0 || !ids.insert(tab.id))
            })
    }
}

/// An open memo window (sticker, title bar, color box or editor).
#[derive(Serialize, Deserialize, Default, Clone, PartialEq)]
#[serde(default)]
pub struct SessionRec {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dock: Option<crate::studio::edge::Dock>,
    pub note: usize,
    /// 0 editor, 1 title bar, 2 color box, 3 sticker.
    pub mode: u8,
    pub sticker_preferred: bool,
    /// Where it was, in points of its monitor (before 3.0).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pos: Option<[f32; 2]>,
    /// Where it is, in pixels of the whole desktop.
    pub px: Option<[f32; 2]>,
    pub full_size: [f32; 2],
    pub sticker_size: [f32; 2],
    pub title_width: f32,
    pub swatch_size: [f32; 2],
    /// A memo window that was closed: only its place and sizes are kept, so
    /// it reopens where the user left it instead of in a new-memo slot.
    pub closed: bool,
}

#[derive(Serialize, Deserialize, Default, Clone, PartialEq)]
#[serde(default)]
pub struct NoteRec {
    pub deadline: bool,
    pub title: String,
    pub body: String,
    pub document: DocRec,
    pub reminder: Option<NaiveDateTime>,
    pub alarm_repeat: u8,
    pub alarm_lead: u16,
    #[serde(skip_serializing_if = "is_zero")]
    pub alarm_day: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alarm_early_done: Option<NaiveDateTime>,
    pub alarm_more: Vec<NaiveDateTime>,
    pub locked: bool,
    pub purged: bool,
    pub date: Option<NaiveDate>,
    pub duration: u16,
    pub end_time: Option<chrono::NaiveTime>,
    pub occurrence_completed: BTreeMap<NaiveDate, NaiveDateTime>,
    pub occurrence_comments: BTreeMap<NaiveDate, Vec<String>>,
    pub time: Option<chrono::NaiveTime>,
    /// No time was chosen (since 3.0; older memos all have one).
    #[serde(skip_serializing_if = "is_false")]
    pub untimed: bool,
    pub done: bool,
    pub completed: Option<NaiveDateTime>,
    pub starred: bool,
    pub recurring: bool,
    pub repeat: crate::repeat::Repeat,
    pub project: Option<usize>,
    pub parents: Vec<usize>,
    pub created: Option<NaiveDateTime>,
    pub wiki: bool,
    pub folder: Option<usize>,
    pub wiki_tab: Option<usize>,
    pub wiki_comments: Vec<String>,
    pub journal_comments: Vec<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub comment_docs: BTreeMap<String, DocRec>,
    pub color: [u8; 4],
    pub topmost: bool,
    pub close_locked: bool,
    pub fold: u8,
    pub deleted: bool,
    pub has_image: bool,
    pub has_table: bool,
    pub has_link: bool,
    pub pos: [f32; 2],
    /// Recorded activity times (M5-4); absent when never recorded, so older
    /// records read and write as they were. A value that cannot be read is
    /// "not recorded", never a memo that cannot be read.
    #[serde(
        default,
        deserialize_with = "lenient_time",
        skip_serializing_if = "Option::is_none"
    )]
    pub content_modified_at: Option<NaiveDateTime>,
    #[serde(
        default,
        deserialize_with = "lenient_time",
        skip_serializing_if = "Option::is_none"
    )]
    pub last_accessed_at: Option<NaiveDateTime>,
    #[serde(
        default,
        deserialize_with = "lenient_time",
        skip_serializing_if = "Option::is_none"
    )]
    pub membership_changed_at: Option<NaiveDateTime>,
}

/// An activity time as saved, or none when it is missing or unreadable.
fn lenient_time<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<NaiveDateTime>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(value).ok())
}

// What was added since 3.0 is read with these: one odd value, from a damaged
// file or a later version, would make all memos unreadable otherwise.

/// As saved, or the default where that cannot be read.
pub(crate) fn lenient<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned + Default,
{
    let value = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}
/// A list without the entries that cannot be read.
pub(crate) fn lenient_list<'de, D, L>(d: D) -> Result<L, D::Error>
where
    D: serde::Deserializer<'de>,
    L: IntoIterator + FromIterator<<L as IntoIterator>::Item>,
    L::Item: serde::de::DeserializeOwned,
{
    let serde_json::Value::Array(all) = serde_json::Value::deserialize(d)? else {
        return Ok(std::iter::empty().collect());
    };
    let read = all.into_iter().map(serde_json::from_value);
    Ok(read.filter_map(Result::ok).collect())
}
/// A record in which every field that cannot be read has its default.
pub(crate) fn lenient_fields<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned + Default,
{
    use serde_json::{Map, Value};
    let value = Value::deserialize(d)?;
    if let Ok(whole) = T::deserialize(&value) {
        return Ok(whole);
    }
    let Value::Object(all) = value else {
        return Ok(T::default());
    };
    let good = |(name, field): &(String, Value)| {
        let alone = Map::from_iter([(name.clone(), field.clone())]);
        T::deserialize(&Value::Object(alone)).is_ok()
    };
    let good: Map<String, Value> = all.into_iter().filter(good).collect();
    Ok(serde_json::from_value(Value::Object(good)).unwrap_or_default())
}

#[derive(Serialize, Deserialize, Default, Clone, PartialEq)]
#[serde(default)]
pub struct DocRec {
    pub tabs: Vec<TabRec>,
    pub active: usize,
    pub trash: Vec<TabRec>,
    pub font_size: f32,
    pub font_name: String,
    pub opacity: f32,
    pub toolbar_visible: bool,
    pub zoom: f32,
    pub image_scale: f32,
    pub image_fit: bool,
}

#[derive(Serialize, Deserialize, Default, Clone, PartialEq)]
#[serde(default)]
pub struct TabRec {
    pub id: u64,
    pub title: String,
    pub body: String,
    pub hidden: bool,
    /// (start, end, bold, italic, underline, strike)
    pub spans: Vec<(usize, usize, [bool; 4])>,
    /// (text color, highlighter) of each span, in `spans` order; empty in
    /// saves from before colors.
    pub span_colors: Vec<(u8, u8)>,
    /// Optional parallel list, indexed like span_colors. Old documents inherit.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub span_sizes: Vec<u8>,
    pub blocks: Vec<BlockRec>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub enum BlockRec {
    /// Legacy shape, kept only so old saves keep deserializing: a single
    /// column width, no merged cells. Never written; a load migrates this
    /// into a `TableV2` with `positioned: false` and a uniform
    /// `col_widths`. A new variant name (rather than new fields on this
    /// one) is what lets that migration tell old data from new on sight.
    Table {
        cells: Vec<Vec<(String, [bool; 4])>>,
        width: f32,
        row_height: f32,
    },
    /// Current shape: per-column widths, cell merges, and whether the
    /// table is positioned inline in the body text (like a picture) or
    /// always rendered below it (pre-migration tables, until re-saved).
    TableV2 {
        id: u32,
        cells: Vec<Vec<CellRec>>,
        col_widths: Vec<f32>,
        row_height: f32,
        positioned: bool,
        /// Rows the user dragged to a height (0: grows with its content).
        /// Added later: older saves have none.
        #[serde(default)]
        row_manual: Vec<f32>,
    },
    Picture {
        id: u32,
        name: String,
        /// File name in the images folder.
        file: String,
        width: usize,
        height: usize,
        scale: f32,
        fit: bool,
    },
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct CellRec {
    pub text: String,
    pub format: [bool; 4],
    pub col_span: usize,
    pub row_span: usize,
    pub covered: bool,
    /// Added later: saves made before have none of these.
    #[serde(default)]
    pub fill: Option<[u8; 3]>,
    #[serde(default)]
    pub text_color: Option<[u8; 3]>,
    #[serde(default)]
    pub align: u8,
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub size: Option<f32>,
}

#[derive(Serialize, Deserialize, Default, Clone, PartialEq)]
#[serde(default)]
pub struct WikiFolderRec {
    pub title: String,
    pub description: String,
    pub parent: Option<usize>,
    pub tab: usize,
}

#[derive(Serialize, Deserialize, Default, Clone, PartialEq)]
#[serde(default)]
pub struct CatalogFolderRec {
    pub title: String,
    pub parent: Option<usize>,
    pub open: bool,
    pub deleted: bool,
}

/// Version of `CatalogViewRec` this program writes and reads. A record with
/// a higher schema is kept as it is and treated as read-only.
pub const CATALOG_VIEW_SCHEMA: u32 = 1;

/// The catalog view settings of a workspace (`Saved::catalog_view_v1`):
/// general folders hidden in the folder view, by folder ID.
#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct CatalogViewRec {
    pub schema: u32,
    /// Sorted, without duplicates. Marks of deleted folders stay, so a
    /// folder restored from the recycle bin keeps being hidden.
    pub hidden_folders: Vec<usize>,
    /// Fields a later version of the same schema wrote: kept as they are.
    #[serde(flatten)]
    pub other: serde_json::Map<String, serde_json::Value>,
}

/// User settings that are not in `prefs` (those are needed before the data
/// folder is known).
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct SettingsRec {
    #[serde(deserialize_with = "lenient_fields")]
    pub edge: crate::studio::edge::Settings,
    pub(crate) edge_off: crate::studio::edge::SidesOff,
    /// Where the calendar and the notebook hide, and how they come out.
    #[serde(deserialize_with = "lenient_fields")]
    pub(crate) edge_panels: crate::studio::edge::Panels,
    pub dark: bool,
    pub dark_brighter: bool,
    /// None means a save made before the light-only themes existed.
    pub light_theme: Option<usize>,
    pub shortcuts: Vec<String>,
    /// The program's own shortcuts by `keys::Action::id` ("Ctrl+B" ...).
    pub key_bindings: std::collections::BTreeMap<String, String>,
    pub hide_completed: bool,
    pub hide_locked: bool,
    pub show_preview: bool,
    pub auto_toolbar: bool,
    pub skip_title: bool,
    /// Width of the title line folded once; 0 in saves made before it.
    pub title_width: f32,
    pub skip_swatch: bool,
    /// Saved inverted, so saves made before it have it on.
    pub memo_front_off: bool,
    pub cycle_color: bool,
    pub color_turn: u32,
    /// Size of the color box (step 2); zero in saves made before it.
    pub swatch_size: [f32; 2],
    /// Saved inverted, so saves made before it have the magnets on.
    pub magnet_off: bool,
    /// Zero in saves made before it: the default.
    pub magnet_pt: f32,
    pub unpin_minimized: bool,
    pub default_color: [u8; 4],
    pub font: String,
    pub note_font: String,
    pub font_size: f32,
    pub note_font_size: f32,
    #[serde(deserialize_with = "lenient")]
    pub emoji_off: bool,
    #[serde(deserialize_with = "lenient")]
    pub emoji_size: u16,
    pub letter_spacing: f32,
    pub row_spacing: usize,
    pub opacity: f32,
    pub image_scale: usize,
    pub autostart: bool,
    pub taskbar: bool,
    pub retention: usize,
    pub auto_lock: usize,
    pub sound: bool,
    pub popup: bool,
    pub toast_center: bool,
    pub mute: bool,
    pub calendar_basis: usize,
    pub always_sticker: bool,
    pub sticker_size: [f32; 2],
    pub daily_today: bool,
    pub arrange_monitor: Option<usize>,
    pub new_monitor: Option<usize>,
    pub new_right: bool,
    pub show_done: bool,
    pub cal_box_color: [u8; 4],
    pub cal_box_size: f32,
    /// Saved by 2.1 or later: autostart was turned on once for saves
    /// written before it was on by default.
    pub autostart_v21: bool,
    /// The calendar at quit: 0 closed, 1 window, 2 color box.
    pub cal_state: u8,
    /// Calendar window position and size (x, y, w, h); w 0: none yet.
    /// Places of the calendar window and box before 3.0, in points.
    pub cal_window: [f32; 4],
    pub cal_box_at: Option<[f32; 2]>,
    /// The same in pixels of the whole desktop; the window's size in points.
    pub cal_px: Option<[f32; 4]>,
    pub cal_box_px: Option<[f32; 2]>,
    /// The calendar window shows the day's memos beside the grid, and how
    /// much of its width they take (0: as usual).
    pub cal_horizontal: bool,
    pub cal_split: f32,
    /// The calendar stood on the desktop at quit.
    pub cal_standing: bool,
    #[serde(deserialize_with = "lenient_fields")]
    pub project_dock: crate::project_dock::Preferences,
}

impl Default for SettingsRec {
    fn default() -> Self {
        let d = crate::desktop::Desktop::default();
        let mut s = Self {
            dark: false,
            dark_brighter: false,
            light_theme: None,
            shortcuts: vec![],
            key_bindings: Default::default(),
            hide_completed: false,
            hide_locked: false,
            show_preview: false,
            auto_toolbar: false,
            skip_title: false,
            title_width: 0.,
            skip_swatch: false,
            memo_front_off: false,
            cycle_color: false,
            color_turn: 0,
            swatch_size: [0.; 2],
            magnet_off: false,
            magnet_pt: 0.,
            unpin_minimized: false,
            default_color: [0; 4],
            font: String::new(),
            note_font: String::new(),
            font_size: 0.,
            note_font_size: 0.,
            emoji_off: false,
            emoji_size: 100,
            letter_spacing: 0.,
            row_spacing: 0,
            opacity: 100.,
            image_scale: 0,
            autostart: false,
            taskbar: false,
            retention: 1,
            auto_lock: 1,
            sound: true,
            popup: true,
            toast_center: true,
            mute: false,
            calendar_basis: 1,
            always_sticker: true,
            sticker_size: [360., 360.],
            daily_today: false,
            arrange_monitor: None,
            edge: Default::default(),
            edge_off: Default::default(),
            edge_panels: Default::default(),
            new_monitor: None,
            new_right: true,
            show_done: false,
            cal_box_color: color(PALETTE[6]),
            cal_box_size: 56.,
            autostart_v21: false,
            cal_state: 0,
            cal_window: [0.; 4],
            cal_box_at: None,
            cal_px: None,
            cal_box_px: None,
            cal_horizontal: false,
            cal_split: 0.,
            cal_standing: false,
            project_dock: Default::default(),
        };
        s.read_desktop(&d);
        s
    }
}

impl SettingsRec {
    pub(crate) fn read_desktop(&mut self, d: &crate::desktop::Desktop) {
        self.hide_completed = d.hide_completed;
        self.hide_locked = d.hide_locked;
        self.show_preview = d.show_preview;
        self.auto_toolbar = d.auto_toolbar;
        self.skip_title = d.skip_title;
        self.title_width = d.title_width;
        self.skip_swatch = d.skip_swatch;
        self.cycle_color = d.cycle_color;
        self.memo_front_off = !d.memo_front;
        self.color_turn = d.color_turn as u32;
        self.swatch_size = [d.swatch_size.x, d.swatch_size.y];
        self.magnet_off = !d.magnet;
        self.magnet_pt = d.magnet_pt;
        self.unpin_minimized = d.unpin_minimized;
        self.default_color = color(d.default_color);
        self.font = d.font.clone();
        self.note_font = d.note_font.clone();
        self.font_size = d.font_size;
        self.note_font_size = d.note_font_size;
        self.emoji_off = !d.color_emoji;
        self.emoji_size = d.emoji_size;
        self.letter_spacing = d.letter_spacing;
        self.row_spacing = d.row_spacing;
        self.opacity = d.opacity;
        self.image_scale = d.image_scale;
        self.autostart = d.autostart;
        self.taskbar = d.taskbar;
        self.retention = d.retention;
        self.auto_lock = d.auto_lock;
        self.sound = d.sound;
        self.popup = d.popup;
        self.toast_center = d.toast_center;
        self.mute = d.mute;
        self.calendar_basis = d.calendar_basis;
        self.always_sticker = d.always_sticker;
        self.sticker_size = [d.sticker_size.x, d.sticker_size.y];
        self.daily_today = d.daily_today;
        self.edge = d.edge;
        self.edge_off.clone_from(&d.edge_off);
        self.edge_panels.clone_from(&d.panels);
        self.arrange_monitor = d.arrange_monitor;
        self.new_monitor = d.new_monitor;
        self.new_right = d.new_right;
    }
    pub(crate) fn write_desktop(&self, d: &mut crate::desktop::Desktop) {
        d.hide_completed = self.hide_completed;
        d.hide_locked = self.hide_locked;
        d.show_preview = self.show_preview;
        d.auto_toolbar = self.auto_toolbar;
        d.skip_title = self.skip_title;
        d.skip_swatch = self.skip_swatch && !self.skip_title;
        d.swatch_size = if self.swatch_size[0] > 0. && self.swatch_size[1] > 0. {
            eframe::egui::Vec2::from(self.swatch_size).clamp(
                eframe::egui::Vec2::splat(crate::studio::SWATCH_MIN),
                eframe::egui::Vec2::splat(crate::studio::SWATCH_MAX),
            )
        } else {
            eframe::egui::Vec2::splat(crate::studio::SWATCH_SIZE)
        };
        d.magnet = !self.magnet_off;
        d.cycle_color = self.cycle_color;
        d.memo_front = !self.memo_front_off;
        d.color_turn = self.color_turn as usize % crate::PALETTE.len();
        d.magnet_pt = if self.magnet_pt > 0. {
            self.magnet_pt
                .clamp(crate::magnet::SNAP_MIN, crate::magnet::SNAP_MAX)
        } else {
            crate::magnet::SNAP
        };
        d.title_width = if self.title_width > 0. {
            self.title_width
                .clamp(crate::studio::TITLE_MIN, crate::studio::TITLE_MAX)
        } else {
            crate::studio::TITLE_WIDTH
        };
        d.unpin_minimized = self.unpin_minimized;
        d.default_color = to_color(self.default_color);
        // Left out by an old or damaged file: a memo made without a font name
        // looked different after the next start.
        let named =
            |name: &String, usual: &String| if name.is_empty() { usual } else { name }.clone();
        let usual = crate::desktop::Desktop::default();
        d.font = named(&self.font, &usual.font);
        d.note_font = named(&self.note_font, &usual.note_font);
        d.font_size = self.font_size.clamp(8., 32.);
        d.note_font_size = self.note_font_size.clamp(8., 48.);
        d.color_emoji = !self.emoji_off;
        d.emoji_size = if (80..=150).contains(&self.emoji_size) {
            self.emoji_size
        } else {
            100
        };
        d.letter_spacing = self.letter_spacing;
        d.row_spacing = self.row_spacing.min(2);
        d.opacity = self.opacity.clamp(20., 100.);
        d.image_scale = self.image_scale.min(4);
        d.autostart = self.autostart;
        d.taskbar = self.taskbar;
        d.retention = self.retention.min(4);
        d.auto_lock = self.auto_lock.min(3);
        d.sound = self.sound;
        d.popup = self.popup;
        d.toast_center = self.toast_center;
        d.mute = self.mute;
        d.calendar_basis = self.calendar_basis.min(2);
        d.always_sticker = self.always_sticker;
        d.sticker_size = Vec2::new(
            self.sticker_size[0].clamp(crate::studio::STICKER_MIN.x, 900.),
            self.sticker_size[1].clamp(220., 900.),
        );
        d.daily_today = self.daily_today;
        d.edge = self.edge.normalized();
        d.edge_off.clone_from(&self.edge_off);
        d.panels = self.edge_panels.clone().normalized();
        d.arrange_monitor = self.arrange_monitor;
        d.new_monitor = self.new_monitor;
        d.new_right = self.new_right;
    }
}

fn is_false(v: &bool) -> bool {
    !*v
}
fn is_zero(v: &u8) -> bool {
    *v == 0
}
fn color(c: Color32) -> [u8; 4] {
    c.to_array()
}
fn to_color(c: [u8; 4]) -> Color32 {
    Color32::from_rgba_premultiplied(c[0], c[1], c[2], c[3])
}
/// Sets iterate in no fixed order; sorting keeps snapshots comparable.
fn sorted(items: impl Iterator<Item = usize>) -> Vec<usize> {
    let mut v: Vec<usize> = items.collect();
    v.sort_unstable();
    v
}
fn format_bits(f: &Format) -> [bool; 4] {
    [f.bold, f.italic, f.underline, f.strike]
}
fn bits_format(b: [bool; 4]) -> Format {
    Format {
        bold: b[0],
        italic: b[1],
        underline: b[2],
        strike: b[3],
        ..Default::default()
    }
}

/// Salted SHA-256 of a memo password, as "salt$hex".
pub fn hash_password(password: &str) -> String {
    let salt = format!(
        "{:x}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    format!("{salt}${}", digest(&salt, password))
}
/// True when `password` matches a hash from `hash_password`.
pub fn check_password(hash: &str, password: &str) -> bool {
    hash.split_once('$')
        .is_some_and(|(salt, hex)| digest(salt, password) == hex)
}
fn digest(salt: &str, password: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(salt.as_bytes());
    h.update([0]);
    h.update(password.as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// The data folder: the one chosen in settings, else the user's app data.
pub fn data_dir(custom: &str) -> PathBuf {
    if !custom.trim().is_empty() {
        return PathBuf::from(custom.trim());
    }
    std::env::var_os("APPDATA")
        .map(|d| PathBuf::from(d).join("OhMemoJang").join("data"))
        .or_else(|| {
            std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share/ohmemojang"))
        })
        .unwrap_or_else(|| PathBuf::from("ohmemojang-data"))
}

/// Folders searched for picture files, current data folder first (an older
/// one stays while its pictures are copied after the data folder changed).
static IMAGE_DIRS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
/// Picture files that could not be read, so they are not retried every frame.
static MISSING: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// Make `dir`'s images folder the first place pictures are read from.
pub fn use_image_dir(dir: &Path) {
    let images = dir.join("images");
    let mut dirs = IMAGE_DIRS.lock().unwrap_or_else(|e| e.into_inner());
    dirs.retain(|d| *d != images);
    dirs.insert(0, images);
    // load_picture holds MISSING while find_image reads IMAGE_DIRS.
    // Release the directory list before invalidating the negative cache.
    drop(dirs);
    if let Ok(mut m) = MISSING.lock() {
        *m = None;
    }
}

pub(crate) fn find_image(file: &str) -> Option<PathBuf> {
    if file.is_empty() || file.contains(['/', '\\']) {
        return None;
    }
    let dirs = IMAGE_DIRS.lock().unwrap_or_else(|e| e.into_inner());
    dirs.iter().map(|d| d.join(file)).find(|p| p.exists())
}

/// The file of a saved picture, when it is a PNG of the picture's own size.
pub fn stored_png(p: &Picture) -> Option<Vec<u8>> {
    let bytes = std::fs::read(find_image(&p.file)?).ok()?;
    let reader = image::ImageReader::new(std::io::Cursor::new(&bytes))
        .with_guessed_format()
        .ok()?;
    let png = reader.format() == Some(image::ImageFormat::Png);
    let size = reader.into_dimensions().ok()?;
    (png && size == (p.width as u32, p.height as u32)).then_some(bytes)
}

/// RGBA pixels of a saved picture, at its recorded size.
pub fn load_picture(file: &str, size: [usize; 2]) -> Option<Vec<u8>> {
    if file.is_empty() {
        return None;
    }
    let mut missing = MISSING.lock().unwrap_or_else(|e| e.into_inner());
    if missing.as_ref().is_some_and(|m| m.contains(file)) {
        return None;
    }
    let img = find_image(file)
        .and_then(|p| image::open(p).ok())
        .map(|i| i.to_rgba8());
    let Some(mut img) = img else {
        missing
            .get_or_insert_with(Default::default)
            .insert(file.into());
        return None;
    };
    let (w, h) = (size[0] as u32, size[1] as u32);
    if (img.width(), img.height()) != (w, h) && w > 0 && h > 0 {
        img = image::imageops::resize(&img, w, h, image::imageops::FilterType::Triangle);
    }
    Some(img.into_raw())
}

/// Longest side of list thumbnails, in pixels.
const THUMB: u32 = 320;

/// A small version of a picture for lists and galleries. Saved pictures keep
/// their thumbnail in `images\thumbs`, so the full picture is decoded once.
pub fn thumbnail(p: &Picture) -> Option<egui::ColorImage> {
    let cached = find_image(&p.file).and_then(|f| {
        let thumbs = f.parent()?.join("thumbs");
        let mut path = thumbs.join(&p.file);
        if p.file.ends_with(".gif") {
            path.set_extension("gif.png");
        }
        Some((path, thumbs))
    });
    if let Some((path, _)) = &cached {
        if let Ok(img) = image::open(path) {
            let img = img.to_rgba8();
            let size = [img.width() as usize, img.height() as usize];
            return Some(egui::ColorImage::from_rgba_unmultiplied(size, &img));
        }
    }
    let px = p.rgba();
    let img = image::RgbaImage::from_raw(p.width as u32, p.height as u32, px.into_owned())?;
    let img = fit_thumb(img);
    if let Some((path, thumbs)) = cached {
        let _ = std::fs::create_dir_all(thumbs);
        let _ = img.save(path);
    }
    let size = [img.width() as usize, img.height() as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(size, &img))
}

/// Scale down keeping the aspect ratio so the longest side is `THUMB`.
fn fit_thumb(img: image::RgbaImage) -> image::RgbaImage {
    let (w, h) = (img.width(), img.height());
    let long = w.max(h);
    if long <= THUMB {
        return img;
    }
    let (nw, nh) = (
        (w as u64 * THUMB as u64 / long as u64).max(1) as u32,
        (h as u64 * THUMB as u64 / long as u64).max(1) as u32,
    );
    image::imageops::thumbnail(&img, nw, nh)
}

/// Gives a new picture its file name, made from its content. Its pixels stay
/// in memory until the file is written ([`write_picture`]).
fn name_picture(p: &mut Picture) -> bool {
    if p.width == 0 || p.pixels.len() != p.width * p.height * 4 {
        return false;
    }
    if p.file.is_empty() {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        if let Some(bytes) = &p.gif {
            bytes.hash(&mut h);
            p.file = format!("{:016x}.gif", h.finish());
        } else {
            p.pixels.hash(&mut h);
            (p.width, p.height).hash(&mut h);
            p.file = format!("{:016x}.png", h.finish());
        }
    }
    true
}

/// Writes a picture into the images folder unless it is there already.
fn write_picture(dir: &Path, p: &writer::NewPicture) -> Result<(), String> {
    let images = dir.join("images");
    let path = images.join(&p.name);
    let size = (p.size[0] as u32, p.size[1] as u32);
    // One cut short by a power failure is written again.
    if image::image_dimensions(&path).is_ok_and(|d| d == size)
        && p.gif
            .as_ref()
            .is_none_or(|b| std::fs::metadata(&path).is_ok_and(|m| m.len() == b.len() as u64))
    {
        return Ok(());
    }
    std::fs::create_dir_all(&images).map_err(|e| e.to_string())?;
    // Written under a temporary name so a crash never leaves half a file.
    let tmp = images.join(format!("{}.tmp", p.name));
    let written = (|| {
        let mut file = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
        if let Some(bytes) = &p.gif {
            std::io::Write::write_all(&mut file, bytes)?;
        } else {
            image::write_buffer_with_format(
                &mut file,
                &p.pixels,
                size.0,
                size.1,
                image::ExtendedColorType::Rgba8,
                image::ImageFormat::Png,
            )
            .map_err(std::io::Error::other)?;
        }
        file.into_inner()?.sync_all()?;
        rename(&tmp, &path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written.map_err(|e| e.to_string())
}

/// Puts a finished file in its place. Virus scanners hold a new file open for
/// a moment: tried again for a while.
pub(crate) fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut wait = 10;
    loop {
        match std::fs::rename(from, to) {
            Err(e) if wait <= 320 && e.kind() == std::io::ErrorKind::PermissionDenied => {
                std::thread::sleep(std::time::Duration::from_millis(wait));
                wait *= 2;
            }
            done => return done,
        }
    }
}

fn tab_rec(t: &Tab) -> TabRec {
    TabRec {
        id: t.id,
        title: t.title.clone(),
        body: t.body.clone(),
        hidden: t.hidden,
        spans: t
            .spans
            .iter()
            .map(|s| (s.range.start, s.range.end, format_bits(&s.format)))
            .collect(),
        span_sizes: if t.spans.iter().any(|s| s.format.size_pt != 0) {
            t.spans.iter().map(|s| s.format.size_pt).collect()
        } else {
            vec![]
        },
        span_colors: if t
            .spans
            .iter()
            .any(|s| s.format.color > 0 || s.format.highlight > 0)
        {
            t.spans
                .iter()
                .map(|s| (s.format.color, s.format.highlight))
                .collect()
        } else {
            vec![]
        },
        blocks: t
            .blocks
            .iter()
            .map(|b| match b {
                Block::Table(t) => table_rec(t),
                Block::Picture(p) => BlockRec::Picture {
                    id: p.id,
                    name: p.name.clone(),
                    file: p.file.clone(),
                    width: p.width,
                    height: p.height,
                    scale: p.scale,
                    fit: p.fit,
                },
            })
            .collect(),
    }
}

/// All that is kept of a table, also on the clipboard.
pub(crate) fn table_rec(t: &Table) -> BlockRec {
    BlockRec::TableV2 {
        id: t.id,
        cells: t
            .cells
            .iter()
            .map(|row| {
                row.iter()
                    .map(|c| CellRec {
                        text: c.text.clone(),
                        format: format_bits(&c.format),
                        col_span: c.col_span,
                        row_span: c.row_span,
                        covered: c.covered,
                        fill: c.fill,
                        text_color: c.text_color,
                        align: c.align.to_u8(),
                        size: c.size,
                    })
                    .collect()
            })
            .collect(),
        col_widths: t.col_widths.clone(),
        row_height: t.row_height,
        positioned: t.positioned,
        row_manual: t.row_manual.clone(),
    }
}

/// The table of a record, whole whatever the record says.
pub(crate) fn table_from(rec: &BlockRec) -> Table {
    let table = match rec {
        // Legacy shape: migrate into the current one, unpositioned
        // (it always rendered below the text) and with one width
        // applied to every column.
        BlockRec::Table {
            cells,
            width,
            row_height,
        } => Table {
            instance: crate::composer::new_block_instance(),
            id: 0,
            cells: cells
                .iter()
                .map(|row| {
                    row.iter()
                        .map(|(text, f)| Cell {
                            text: text.clone(),
                            format: bits_format(*f),
                            ..Cell::plain()
                        })
                        .collect()
                })
                .collect(),
            col_widths: vec![*width; cells.first().map_or(1, Vec::len)],
            row_height: *row_height,
            row_manual: vec![0.; cells.len()],
            positioned: false,
        },
        BlockRec::TableV2 {
            id,
            cells,
            col_widths,
            row_height,
            positioned,
            row_manual,
        } => Table {
            instance: crate::composer::new_block_instance(),
            id: *id,
            cells: cells
                .iter()
                .map(|row| {
                    row.iter()
                        .map(|c| Cell {
                            text: c.text.clone(),
                            format: bits_format(c.format),
                            col_span: c.col_span,
                            row_span: c.row_span,
                            covered: c.covered,
                            fill: c.fill,
                            text_color: c.text_color,
                            align: crate::composer::CellAlign::from_u8(c.align),
                            size: c.size,
                        })
                        .collect()
                })
                .collect(),
            col_widths: col_widths.clone(),
            row_height: *row_height,
            row_manual: {
                let mut m = row_manual.clone();
                m.resize(cells.len(), 0.);
                m
            },
            positioned: *positioned,
        },
        BlockRec::Picture { .. } => Table::new(1, 1),
    };
    table.made_whole()
}

fn tab_from(r: &TabRec) -> Tab {
    Tab {
        id: r.id,
        title: r.title.clone(),
        body: r.body.clone(),
        hidden: r.hidden,
        spans: r
            .spans
            .iter()
            .enumerate()
            .map(|(k, &(a, b, f))| {
                let mut format = bits_format(f);
                format.size_pt = r
                    .span_sizes
                    .get(k)
                    .copied()
                    .filter(|pt| (6..=48).contains(pt))
                    .unwrap_or_default();
                if let Some(&(c, h)) = r.span_colors.get(k) {
                    format.color = c.min(crate::composer::TEXT_COLORS.len() as u8 - 1);
                    format.highlight = h.min(crate::composer::HIGHLIGHTS.len() as u8 - 1);
                }
                Span {
                    range: a..b,
                    format,
                }
            })
            .collect(),
        blocks: r
            .blocks
            .iter()
            .map(|b| match b {
                BlockRec::Picture {
                    id,
                    name,
                    file,
                    width,
                    height,
                    scale,
                    fit,
                } => Block::Picture(Picture::saved(
                    *id,
                    name.clone(),
                    file.clone(),
                    [*width, *height],
                    *scale,
                    *fit,
                )),
                table => Block::Table(table_from(table)),
            })
            .collect(),
    }
}

fn doc_rec(d: &Document) -> DocRec {
    DocRec {
        tabs: d.tabs.iter().map(tab_rec).collect(),
        active: d.active,
        trash: d.trash.iter().map(tab_rec).collect(),
        font_size: d.font_size,
        font_name: d.font_name.clone(),
        opacity: d.opacity,
        toolbar_visible: d.toolbar_visible,
        zoom: d.zoom,
        image_scale: d.image_scale,
        image_fit: d.image_fit,
    }
}

fn doc_from(r: &DocRec) -> Document {
    let mut d = Document::default();
    if !r.tabs.is_empty() {
        d.tabs = r.tabs.iter().map(tab_from).collect();
    }
    d.active = r.active.min(d.tabs.len() - 1);
    d.trash = r.trash.iter().map(tab_from).collect();
    d.normalize_tab_ids();
    if r.font_size > 0. {
        d.font_size = r.font_size;
    }
    if !r.font_name.is_empty() {
        d.font_name = r.font_name.clone();
    }
    d.opacity = if r.opacity > 0. {
        r.opacity.clamp(0.2, 1.)
    } else {
        1.
    };
    d.toolbar_visible = r.toolbar_visible;
    if r.zoom > 0. {
        d.zoom = r.zoom;
    }
    if r.image_scale > 0. {
        d.image_scale = r.image_scale;
    }
    d.image_fit = r.image_fit;
    d
}

fn note_rec(n: &Note) -> NoteRec {
    NoteRec {
        title: n.title.clone(),
        body: n.body.clone(),
        document: doc_rec(&n.document),
        reminder: n.reminder,
        alarm_repeat: n.alarm_repeat,
        alarm_lead: n.alarm_lead,
        alarm_day: n.alarm_day,
        alarm_early_done: n.alarm_early_done,
        alarm_more: n.alarm_more.clone(),
        locked: n.locked,
        purged: n.purged,
        date: n.date,
        duration: n.duration,
        end_time: n.end_time,
        occurrence_completed: n.occurrence_completed.clone(),
        occurrence_comments: n.occurrence_comments.clone(),
        time: Some(n.time),
        untimed: n.untimed,
        done: n.done,
        deadline: n.deadline,
        completed: n.completed,
        starred: n.starred,
        recurring: n.recurring,
        repeat: n.repeat,
        project: n.project,
        parents: n.parents.clone(),
        created: Some(n.created),
        wiki: n.wiki,
        folder: n.folder,
        wiki_tab: n.wiki_tab,
        wiki_comments: n.wiki_comments.clone(),
        journal_comments: n.journal_comments.clone(),
        comment_docs: n
            .comment_docs
            .iter()
            .map(|(when, d)| (when.clone(), doc_rec(d)))
            .collect(),
        color: color(n.color),
        topmost: n.topmost,
        close_locked: n.close_locked,
        fold: n.fold,
        deleted: n.deleted,
        has_image: n.has_image,
        has_table: n.has_table,
        has_link: n.has_link,
        pos: [n.pos.x, n.pos.y],
        content_modified_at: n.content_modified_at,
        last_accessed_at: n.last_accessed_at,
        membership_changed_at: n.membership_changed_at,
    }
}

/// A memo as it is saved (M5-4 tests compare contents with it).
#[cfg(all(test, feature = "catalog-revamp"))]
pub(crate) fn note_record(n: &Note) -> NoteRec {
    note_rec(n)
}

fn note_from(r: &NoteRec, i: usize) -> Note {
    let mut n = Note::new(&r.title, r.date, i);
    n.body = r.body.clone();
    n.content_modified_at = r.content_modified_at;
    n.last_accessed_at = r.last_accessed_at;
    n.membership_changed_at = r.membership_changed_at;
    n.document = doc_from(&r.document);
    n.reminder = r.reminder;
    n.alarm_repeat = r.alarm_repeat.min(4);
    n.alarm_lead = r.alarm_lead;
    n.alarm_day = r.alarm_day.min(31);
    n.alarm_early_done = r.alarm_early_done;
    n.alarm_more = r.alarm_more.clone();
    n.locked = r.locked;
    n.purged = r.purged;
    n.duration = r.duration.max(1);
    n.end_time = r.end_time;
    n.occurrence_completed = r.occurrence_completed.clone();
    n.occurrence_comments = r.occurrence_comments.clone();
    if let Some(t) = r.time {
        n.time = t;
    }
    n.untimed = r.untimed;
    n.done = r.done;
    n.deadline = r.deadline;
    n.completed = r.completed;
    n.starred = r.starred;
    n.recurring = r.recurring;
    n.repeat = r.repeat;
    n.project = r.project;
    n.parents = r.parents.clone();
    if let Some(c) = r.created {
        n.created = c;
    }
    n.wiki = r.wiki;
    n.folder = r.folder;
    n.wiki_tab = r.wiki_tab;
    n.wiki_comments = r.wiki_comments.clone();
    n.journal_comments = r.journal_comments.clone();
    n.comment_docs = r
        .comment_docs
        .iter()
        .map(|(when, d)| (when.clone(), doc_from(d)))
        .collect();
    if r.color[3] > 0 {
        n.color = to_color(r.color);
    }
    n.topmost = r.topmost;
    n.close_locked = r.close_locked;
    n.fold = r.fold;
    n.deleted = r.deleted;
    n.has_image = r.has_image;
    n.has_table = r.has_table;
    n.has_link = r.has_link;
    n.pos = Vec2::new(r.pos[0], r.pos[1]);
    if !n.repeat.is_none() && n.done {
        // Saved before 3.0: one tick completed every day to come.
        n.refresh_done();
    }
    n
}

impl App {
    /// Everything worth keeping, ready to write. New pictures are written to
    /// the images folder as a side effect (once per picture).
    #[cfg(test)]
    pub fn snapshot(&mut self, dir: &Path) -> Saved {
        let pictures = self.new_pictures().0;
        let written: Vec<String> = pictures
            .iter()
            .filter(|p| write_picture(dir, p).is_ok())
            .map(|p| p.name.clone())
            .collect();
        self.pictures_written(&written);
        let mut saved = self.meta();
        saved.notes = self.data.notes.iter().map(note_rec).collect();
        saved
    }
    /// The pictures that are not in the images folder yet, and the memos in
    /// which one was just given its name.
    fn new_pictures(&mut self) -> (Vec<writer::NewPicture>, Vec<usize>) {
        let (mut pictures, mut named) = (Vec::<writer::NewPicture>::new(), vec![]);
        for (i, n) in self.data.notes.untracked_mut().iter_mut().enumerate() {
            for b in n
                .documents_mut()
                .flat_map(|d| d.tabs.iter_mut().chain(&mut d.trash))
                .flat_map(|t| &mut t.blocks)
            {
                let Block::Picture(p) = b else { continue };
                let new = p.file.is_empty();
                if !name_picture(p) {
                    continue;
                }
                if new {
                    named.push(i);
                }
                if !pictures.iter().any(|q| q.name == p.file) {
                    pictures.push(writer::NewPicture {
                        name: p.file.clone(),
                        size: [p.width, p.height],
                        pixels: if p.gif.is_some() {
                            vec![]
                        } else {
                            p.pixels.clone()
                        },
                        gif: p.gif.clone(),
                    });
                }
            }
        }
        (pictures, named)
    }
    /// These are in their files now: their pixels need not stay in memory.
    fn pictures_written(&mut self, names: &[String]) {
        if names.is_empty() {
            return;
        }
        for n in self.data.notes.untracked_mut() {
            for b in n
                .documents_mut()
                .flat_map(|d| d.tabs.iter_mut().chain(&mut d.trash))
                .flat_map(|t| &mut t.blocks)
            {
                if let Block::Picture(p) = b {
                    if names.contains(&p.file) {
                        p.pixels = Vec::new();
                        p.gif = None;
                    }
                }
            }
        }
    }
    /// Everything except the memos themselves.
    fn meta(&self) -> Saved {
        let mut settings = SettingsRec::default();
        settings.read_desktop(&self.desktop);
        // Keep dark mode in the original fields for backward compatibility.
        settings.dark = self.dark;
        settings.dark_brighter = self.dark_brighter;
        settings.light_theme = Some(self.light_theme.min(2));
        settings.shortcuts = self.shortcuts.to_vec();
        settings.key_bindings = crate::keys::ACTIONS
            .iter()
            .map(|&a| (a.id().to_owned(), crate::keys::combo(a).to_string()))
            .collect();
        settings.show_done = self.extra.show_done;
        settings.cal_box_color = color(self.cal.box_color);
        settings.cal_box_size = self.cal.box_size;
        settings.autostart_v21 = true;
        self.cal.write_place(&mut settings);
        settings.project_dock = self.project_dock.prefs.clone();
        // Whether one of an edge is out just now is no matter for the next
        // start, nor for saving.
        if self.panel_hides(crate::studio::edge::Panel::Calendar) {
            (settings.cal_state, settings.cal_standing) = (0, false);
        }
        if self.panel_hides(crate::studio::edge::Panel::Notebook) {
            settings.project_dock.open = false;
        }
        Saved {
            version: 2,
            notes: vec![],
            projects: self.data.projects.clone(),
            links: self.data.links.clone(),
            wiki_tabs: self.extra.wiki_tabs.clone(),
            wiki_folders: self
                .extra
                .folders
                .iter()
                .map(|f| WikiFolderRec {
                    title: f.title.clone(),
                    description: f.description.clone(),
                    parent: f.parent,
                    tab: f.tab,
                })
                .collect(),
            folder_open: sorted(self.extra.folder_open.iter().copied()),
            catalog_folders: self
                .catalog
                .folders
                .iter()
                .map(|f| CatalogFolderRec {
                    title: f.title.clone(),
                    parent: f.parent,
                    open: f.open,
                    deleted: f.deleted,
                })
                .collect(),
            catalog_assignments: self
                .catalog
                .assignments
                .iter()
                .map(|(a, b)| (*a, *b))
                .collect(),
            hidden_projects: sorted(self.extra.hidden_projects.iter().copied()),
            deleted_projects: sorted(self.extra.deleted_projects.iter().copied()),
            deleted_wiki_tabs: sorted(self.extra.deleted_wiki_tabs.iter().copied()),
            wiki_tab_order: self.extra.wiki_tab_order.clone(),
            hidden_wiki_tabs: sorted(self.extra.hidden_wiki_tabs.iter().copied()),
            guide_version: self.extra.guide_version,
            guide_tab: self.extra.guide_tab,
            wiki_tab_colors: self
                .extra
                .wiki_tab_colors
                .iter()
                .map(|(t, c)| (*t, color(*c)))
                .collect(),
            tutorial: self.extra.tutorial,
            tutorial_notes: self.extra.tutorial_notes.clone(),
            my_holidays: self.extra.my_holidays.clone(),
            my_days: self.extra.my_days.clone(),
            vacations: self.extra.vacations.list.clone(),
            catalog_manual_order: self
                .catalog
                .manual_order
                .iter()
                .map(|(scope, ids)| (*scope, ids.clone()))
                .collect(),
            project_folders: self.catalog.project_folders.clone(),
            catalog_view_v1: self.catalog.view_record(),
            project_folder_assignments: self
                .catalog
                .project_assignments
                .iter()
                .map(|(&memo, &folder)| (memo, folder))
                .collect(),
            pinned_content: self
                .extra
                .pinned_content
                .iter()
                .filter_map(|&(note, tab, block, image)| {
                    let index = self
                        .data
                        .notes
                        .get(note)?
                        .document
                        .tabs
                        .iter()
                        .position(|t| t.id == tab)?;
                    Some((note, index, block, image))
                })
                .collect(),
            pinned_content_by_tab: Some(self.extra.pinned_content.iter().copied().collect()),
            bookmarks: Some(crate::media::legacy_bookmarks(
                &self.extra.bookmarks,
                &self.extra.bookmark_sources,
            )),
            bookmark_sources: self.extra.bookmark_sources.clone(),
            bookmark_layout: self.extra.bookmark_layout,
            bookmark_marks: self
                .extra
                .bookmark_marks
                .iter()
                .filter(|(_, (c, p))| *p || !c.trim().is_empty())
                .map(|(u, (c, p))| (u.clone(), c.clone(), *p))
                .collect(),
            deleted_at: self
                .desktop
                .deleted_at
                .iter()
                .map(|(a, b)| (*a, *b))
                .collect(),
            password_hashes: self
                .desktop
                .passwords
                .iter()
                .map(|(a, b)| (*a, b.clone()))
                .collect(),
            settings,
            session: self
                .studio
                .windows
                .iter()
                .filter(|(&i, w)| {
                    w.open || (w.has_place() && self.data.notes.get(i).is_some_and(|n| !n.deleted))
                })
                .map(|(&i, w)| w.session(i))
                .collect(),
        }
    }
    /// A restored workspace can reuse note indices. Never dispatch an old
    /// pointer release, popup result or queued close into the new workspace.
    fn reset_memo_windows(&mut self) {
        self.studio = Default::default();
        self.drag = None;
        self.pending_date_drop = None;
        self.sources.clear();
        self.targets.clear();
        self.band_resize = None;
        self.range_drag = None;
        self.extra.vacations.rest();
        self.alarms = Default::default();
        self.completed_stickers.clear();
        self.drafts.clear();
        self.untitled.clear();
        self.arrange = None;
        self.extra.picker = None;
        self.extra.completion_scope = None;
        self.desktop.last_escape.clear();
        self.desktop.unlocked_at.clear();
        self.desktop.schedule = None;
        self.desktop.reminder_target = None;
        self.desktop.lock_target = None;
        self.undo = None;
        self.picked.clear();
        self.link_source = None;
        self.project_filter = None;
        self.board_project_filter = None;
        self.project_rename = None;
        self.search_from = None;
        self.extra.search_mode = false;
        self.extra.clear_search_conditions();
        self.extra.deleting = None;
        self.extra.wiki_folder_delete = None;
        self.extra.wiki_rename = None;
        self.extra.tree_selected = None;
        self.extra.drafts.clear();
        self.extra.draft_documents.clear();
        self.extra.journal_open.clear();
        self.catalog.project = None;
    }
    /// Replace the workspace with saved data.
    pub fn restore(&mut self, s: &Saved) {
        self.reset_workspace_interactions();
        self.data.notes = s
            .notes
            .iter()
            .enumerate()
            .map(|(i, r)| note_from(r, i))
            .collect::<Vec<_>>()
            .into();
        self.data.projects = s.projects.clone();
        let count = self.data.notes.len();
        // Numbers of projects, folders and memos that are not there (a
        // damaged or mixed-up file) must not lead anywhere.
        let (projects, folders) = (s.projects.len(), s.wiki_folders.len());
        for n in self.data.notes.untracked_mut() {
            n.project = n.project.filter(|p| *p < projects);
            n.folder = n.folder.filter(|f| *f < folders);
            n.parents.retain(|p| *p < count);
        }
        self.data.links = s
            .links
            .iter()
            .copied()
            .filter(|(a, b)| *a < count && *b < count)
            .collect();
        self.extra.wiki_tabs = if s.wiki_tabs.is_empty() {
            vec!["위키 1".into()]
        } else {
            s.wiki_tabs.clone()
        };
        self.extra.wiki_tab = 0;
        self.extra.wiki_panes = [None; 2];
        self.extra.wiki_blank = false;
        self.extra.folders = s
            .wiki_folders
            .iter()
            .map(|f| crate::extras::Folder {
                title: f.title.clone(),
                description: f.description.clone(),
                parent: f.parent.filter(|p| *p < folders),
                tab: f.tab,
            })
            .collect();
        self.extra.folder_open = s.folder_open.iter().copied().collect();
        self.extra.folder_selected = None;
        self.catalog.folders = s
            .catalog_folders
            .iter()
            .map(|f| crate::catalog::Folder {
                title: f.title.clone(),
                parent: f.parent,
                open: f.open,
                deleted: f.deleted,
            })
            .collect();
        self.catalog.assignments = s.catalog_assignments.iter().copied().collect();
        self.catalog.manual_order = s.catalog_manual_order.iter().cloned().collect();
        self.catalog.project_folders = s.project_folders.clone();
        self.catalog.project_assignments = s.project_folder_assignments.iter().copied().collect();
        // After the folders and projects: marks and styles are checked
        // against them.
        self.catalog
            .load_view_record(s.catalog_view_v1.as_ref(), self.data.projects.len());
        self.catalog.selected = None;
        self.extra.hidden_projects = s.hidden_projects.iter().copied().collect();
        // Older versions changed the project of a memo and left it in a folder
        // of the project before: it was reported as damage ever after.
        let (notes, folders) = (&self.data.notes, &self.catalog.project_folders);
        self.catalog
            .project_assignments
            .retain(|&note, &mut folder| {
                let project = notes.get(note).and_then(|n| n.project);
                (folders.get(folder)).is_some_and(|f| Some(f.project) == project)
            });
        self.extra.deleted_projects = s.deleted_projects.iter().copied().collect();
        self.extra.deleted_wiki_tabs = s.deleted_wiki_tabs.iter().copied().collect();
        self.extra.wiki_tab_order = s.wiki_tab_order.clone();
        self.extra.hidden_wiki_tabs = s.hidden_wiki_tabs.iter().copied().collect();
        self.extra.wiki_tab = self.first_wiki_tab();
        self.extra.guide_version = s.guide_version;
        // before 3.0 it was found by its name.
        let named = || {
            self.extra
                .wiki_tabs
                .iter()
                .position(|t| t == crate::guide::TAB)
        };
        let tabs = self.extra.wiki_tabs.len();
        self.extra.guide_tab = s
            .guide_tab
            .or_else(|| (s.guide_version > 0).then(named).flatten())
            .filter(|t| *t < tabs);
        self.extra.wiki_tab_colors = s
            .wiki_tab_colors
            .iter()
            .map(|(t, c)| (*t, to_color(*c)))
            .collect();
        self.extra.tutorial = s.tutorial;
        self.extra.tutorial_notes = s.tutorial_notes.clone();
        self.extra.my_holidays = s.my_holidays.clone();
        self.extra.my_days = crate::anniversary::loaded(&s.my_days);
        self.extra.vacations.list = crate::vacation::loaded(&s.vacations);
        self.extra.pinned_content = if let Some(pins) = &s.pinned_content_by_tab {
            pins.iter().copied().collect()
        } else {
            s.pinned_content
                .iter()
                .filter_map(|&(note, index, block, image)| {
                    let tab = self.data.notes.get(note)?.document.tabs.get(index)?;
                    Some((note, tab.id, block, image))
                })
                .collect()
        };
        if let Some(b) = &s.bookmarks {
            self.extra.bookmarks = b.clone();
        }
        self.extra.bookmark_sources = s.bookmark_sources.clone();
        self.extra.bookmark_layout = s.bookmark_layout;
        self.extra.bookmark_ui = Default::default();
        crate::media::remove_imported_bookmark_copies(
            &mut self.extra.bookmarks,
            &self.extra.bookmark_sources,
        );
        self.extra.bookmark_marks = s
            .bookmark_marks
            .iter()
            .map(|(u, c, p)| (u.clone(), (c.clone(), *p)))
            .collect();
        self.own_days_changed();
        self.desktop.deleted_at = s.deleted_at.iter().copied().collect();
        self.desktop.passwords = s.password_hashes.iter().cloned().collect();
        // Memos with a password start locked.
        for i in self.desktop.passwords.keys().copied().collect::<Vec<_>>() {
            if let Some(n) = self.data.notes.get_mut(i) {
                n.locked = true;
            }
        }
        let st = &s.settings;
        st.write_desktop(&mut self.desktop);
        // The original dark fields remain authoritative for old and new saves.
        self.dark = st.dark;
        self.dark_brighter = st.dark_brighter;
        self.light_theme = st.light_theme.filter(|v| *v < 3).unwrap_or(1);
        for (k, v) in st.shortcuts.iter().enumerate().take(self.shortcuts.len()) {
            if !v.trim().is_empty() {
                self.shortcuts[k] = v.clone();
            }
        }
        for a in crate::keys::ACTIONS {
            let saved = st
                .key_bindings
                .get(a.id())
                .and_then(|t| crate::keys::Combo::parse(t));
            crate::keys::set(a, &saved.unwrap_or_else(|| a.default_combo()));
        }
        self.yield_new_shortcut(&st.shortcuts);
        self.extra.show_done = st.show_done;
        if st.cal_box_color[3] > 0 {
            self.cal.box_color = to_color(st.cal_box_color);
        }
        if st.cal_box_size >= 32. {
            self.cal.box_size = st.cal_box_size.min(200.);
        }
        if !st.autostart_v21 {
            // Saved before autostart was on by default: turned on once.
            self.desktop.autostart = true;
        }
        self.restore_standing();
        self.cal.read_place(st);
        self.project_dock.restore(st.project_dock.clone());
        self.hide_panels_at_start();
        self.reset_memo_windows();
        // Memo windows left open (stickers on the desktop) come back.
        for r in &s.session {
            if self.data.notes.get(r.note).is_some_and(|n| !n.deleted) {
                let mut w = crate::studio::Window::from_session(r);
                w.open = !r.closed;
                self.studio.windows.insert(r.note, w);
            }
        }
        self.active = 0;
        // M5-4: what was just read is the content seen, so the next save
        // never stamps a memo for differing from the workspace before.
        #[cfg(feature = "catalog-revamp")]
        {
            let content = self
                .data
                .notes
                .iter()
                .map(|n| crate::catalog::content_print(&note_rec(n)))
                .collect();
            self.revamp_activity_seen(content);
        }
    }
    /// The data folder being saved to (once the first save set it up).
    pub fn saving_dir(&self) -> Option<PathBuf> {
        self.saving.writer.as_ref().map(|w| w.dir().to_path_buf())
    }
    /// Save what changed: after user input at most every two seconds, once a
    /// minute regardless, or now when `force` (e.g. on exit), which waits
    /// until it is written. Otherwise the writing is done on a thread
    /// ([`writer`]); how it ended is seen in a later call.
    pub fn autosave(&mut self, now: f64, force: bool) {
        self.save(now, force, force);
    }
    /// Sends everything new to the writer now, without waiting for it.
    pub fn save_soon(&mut self) {
        self.save(0., true, false);
    }
    fn save(&mut self, now: f64, force: bool, wait: bool) {
        if self.saving.problem.is_some() || self.saving.over {
            // The saved memos could not be read: nothing goes over them. Or
            // this run is over and everything was saved.
            return;
        }
        if INPUT.swap(false, Ordering::Relaxed) {
            self.saving.pending = true;
        }
        self.take_written(now, wait.then(|| self.patience()));
        if let Some(flight) = &self.saving.flight {
            // What changed since goes with the next one.
            if flight.since.elapsed() > LONGEST {
                self.save_late();
            }
            return;
        }
        let again = self.saving.retry.is_some_and(|r| now >= r.at);
        if !force && !again {
            let since = now - self.saving.checked;
            let due = self.saving.pending && self.saving.retry.is_none();
            if since < 2. || (!due && since < 60.) {
                return;
            }
        }
        self.saving.checked = now;
        self.saving.pending = false;
        let requested = data_dir(&self.prefs.data_path);
        match self.saving_dir() {
            None => self.start_saving(&requested, None, None),
            Some(dir) if dir != requested => self.move_workspace(&requested, now),
            Some(_) => {}
        }
        self.write_changes(now, force);
        if self.saving.flight.is_none() && !force {
            return;
        }
        // Tests look at the file right away.
        if wait || cfg!(test) {
            self.take_written(now, Some(self.patience()));
            if std::mem::take(&mut self.saving.once_more) {
                self.write_changes(now, true);
                self.take_written(now, Some(self.patience()));
            }
        }
    }
    /// How long a write may be waited for: less when the program has to end.
    fn patience(&self) -> std::time::Duration {
        self.saving.until.map_or(LONGEST, |t| {
            t.saturating_duration_since(std::time::Instant::now())
        })
    }
    /// Sends what changed since the last write to the writer.
    fn write_changes(&mut self, now: f64, force: bool) {
        #[cfg(not(feature = "catalog-revamp"))]
        let _ = (now, force);
        let (pictures, named) = self.new_pictures();
        #[cfg_attr(not(feature = "catalog-revamp"), allow(unused_mut))]
        let mut meta = self.meta();
        #[cfg(feature = "catalog-revamp")]
        let (meta_hash, view_hash) = self.settled_hashes(&mut meta);
        #[cfg(not(feature = "catalog-revamp"))]
        let meta_hash = fingerprint(&meta);
        // Only memos handed out for changing since the last save are looked
        // at (all of them after a failed write or a new folder), and
        // only a fingerprint of each memo is kept, not a second copy.
        let count = self.data.notes.len();
        let touched = self.data.notes.take_touched();
        let look: Vec<usize> = match touched {
            Some(mut t) if !std::mem::take(&mut self.saving.full) => {
                t.extend(
                    named
                        .into_iter()
                        .filter(|i| !t.contains(i))
                        .collect::<Vec<_>>(),
                );
                t
            }
            _ => {
                self.saving.full = false;
                (0..count).collect()
            }
        };
        let mut hashes = self.saving.notes.clone();
        hashes.resize(count, 0);
        let mut changed = vec![];
        for i in look.into_iter().filter(|&i| i < count) {
            let rec = note_rec(&self.data.notes[i]);
            // M5-4: a real change of what the memo says stamps it (the
            // record is made again with the time).
            #[cfg(feature = "catalog-revamp")]
            let rec = if self.revamp_stamp_content(i, &rec) {
                note_rec(&self.data.notes[i])
            } else {
                rec
            };
            let h = fingerprint(&rec);
            if self.saving.notes.get(i) != Some(&h) {
                changed.push((i, rec));
            }
            hashes[i] = h;
        }
        let meta_changed = self.saving.meta != Some(meta_hash);
        // Navigation alone (selection, expansion, recent groups) is written
        // with the next real change, on exit, or at most once a minute.
        #[cfg(feature = "catalog-revamp")]
        let meta_changed = meta_changed
            || (self.saving.view != Some(view_hash)
                && (force
                    || !changed.is_empty()
                    || now - self.saving.view_at >= NAVIGATION_SAVE_EVERY));
        let shrank = self.saving.notes.len() > hashes.len();
        // A folder that could not be opened is tried even without a change.
        let failed = self.saving.retry.is_some() || !self.saving.error.is_empty();
        if changed.is_empty() && !meta_changed && !shrank && pictures.is_empty() && !failed {
            return;
        }
        let Some(writer) = &self.saving.writer else {
            return;
        };
        self.saving.flight = Some(Flight {
            since: std::time::Instant::now(),
            notes: hashes,
            meta: meta_changed.then_some(meta_hash),
            #[cfg(feature = "catalog-revamp")]
            view: meta_changed.then_some(view_hash),
            pictures: pictures.iter().map(|p| p.name.clone()).collect(),
        });
        writer.save(writer::Job {
            whole: changed.len() == count && meta_changed,
            notes: changed,
            count,
            meta: meta_changed.then_some(meta),
            pictures,
        });
    }
    /// Takes note of how writing ended, waiting `longest` for it. What takes
    /// longer goes on: its answer counts when it comes, and nothing else is
    /// sent before.
    fn take_written(&mut self, now: f64, longest: Option<std::time::Duration>) {
        while let Some(writer) = &self.saving.writer {
            let waiting = longest.filter(|_| self.saving.flight.is_some());
            let done = match waiting {
                Some(longest) => match writer.wait(longest) {
                    Some(done) => Some(done),
                    None => return self.save_late(),
                },
                None => writer.try_done(),
            };
            match done {
                None => return,
                Some(writer::Done::BackedUp(Ok(_))) => {}
                Some(writer::Done::BackedUp(Err(e))) => {
                    self.toast = format!("자동 백업을 만들지 못했어요: {e}");
                }
                Some(writer::Done::Saved(result)) => self.written(now, result),
            }
        }
    }
    fn written(&mut self, now: f64, result: Result<(), writer::Failure>) {
        let Some(flight) = self.saving.flight.take() else {
            return;
        };
        match result {
            Ok(()) => {
                self.saving.notes = flight.notes;
                if flight.meta.is_some() {
                    self.saving.meta = flight.meta;
                    #[cfg(feature = "catalog-revamp")]
                    {
                        self.saving.view = flight.view;
                        self.saving.view_at = now;
                    }
                }
                self.pictures_written(&flight.pictures);
                self.saving.error.clear();
                self.saving.replaced = false;
                self.saving.retry = None;
                if std::mem::take(&mut self.saving.told) {
                    self.toast = "다시 저장되고 있어요".into();
                    self.tray.say(None);
                    // Pictures that could not be read meanwhile can be now.
                    drop(Forget);
                }
            }
            Err(writer::Failure::Empty) => {
                // An empty folder in its place: everything goes there.
                self.saving.rewrite();
                self.saving.once_more = true;
            }
            Err(e) => self.save_failed(now, &e),
        }
    }
    fn save_failed(&mut self, now: f64, e: &writer::Failure) {
        self.saving.full = true;
        let times = self.saving.retry.map_or(0, |r| r.times);
        let wait = [5., 15., 60.][times.min(2)];
        self.saving.retry = Some(Retry {
            at: now + wait,
            times: times + 1,
        });
        self.saving.error = format!("저장하지 못했어요: {e}");
        self.saving.replaced = *e == writer::Failure::Replaced;
        // A folder that is back within seconds is not worth a word.
        if times == 1 || self.saving.replaced {
            self.say_unsaved(&e.to_string());
        }
    }
    /// The folder does not answer.
    fn save_late(&mut self) {
        const WHY: &str = "저장 폴더가 응답하지 않아요";
        if self.saving.error.is_empty() {
            self.saving.error = format!("저장하지 못했어요: {WHY}");
        }
        self.say_unsaved(WHY);
    }
    /// Said once, where the user is; the main window goes on showing it.
    fn say_unsaved(&mut self, why: &str) {
        // At the end of the program a question says it instead.
        let ending = self.saving.until.is_some() || self.saving.over;
        if ending || std::mem::replace(&mut self.saving.told, true) {
            return;
        }
        let what = if self.saving.replaced {
            "메인 창에서 ‘다시 열기’를 눌러 주세요."
        } else {
            "저장 폴더를 확인해 주세요. 계속 다시 시도해요."
        };
        let _ = crate::toast::notice("메모를 저장하지 못하고 있어요", &format!("{why} · {what}"));
        self.tray.say(Some("메모를 저장하지 못하고 있어요"));
    }
    /// The last save of a run. What cannot be written into the data folder is
    /// kept on this PC and offered at the next start. `ask`: whether the user
    /// can be asked to look after the folder first.
    pub fn save_for_good(&mut self, ask: bool) {
        if std::mem::replace(&mut self.saving.over, true) || self.saving.problem.is_some() {
            return;
        }
        let mut kept: Option<start::RescueCopy> = None;
        loop {
            self.saving.over = false;
            // There has to be time left for the copy on this PC.
            let longest = if ask { AT_QUIT } else { AT_SHUTDOWN };
            self.saving.until = Some(std::time::Instant::now() + longest);
            self.autosave(0., true);
            if !self.saving.error.is_empty() && self.saving.flight.is_none() {
                // That may have been how an earlier write ended.
                self.autosave(0., true);
            }
            self.saving.over = true;
            let error = self.saving.error.clone();
            if error.is_empty() {
                if let Some(old) = kept {
                    let _ = std::fs::remove_dir_all(old.dir);
                }
                break;
            }
            kept = self.keep_rescue(kept);
            // Trying again does not help when another PC wrote there.
            if !ask || self.saving.replaced || !start::ask_to_retry(&error, kept.as_ref()) {
                break;
            }
        }
        if let Some(writer) = self.saving.writer.take() {
            // A folder that does not answer is not waited for again.
            writer.close(self.saving.error.is_empty());
        }
    }
    /// Asks for the daily backup; it is made on the writer's thread.
    pub fn backup_daily(&mut self) {
        self.save_soon();
        if let Some(writer) = &self.saving.writer {
            writer.backup(Local::now().naive_local());
        }
    }
    /// What was just read from the database is what is saved: the first
    /// autosave then writes only what differs.
    fn mark_saved(&mut self, dir: &Path, owner: place::Owner) {
        self.start_saving(dir, Some(owner), base(dir));
        #[cfg_attr(not(feature = "catalog-revamp"), allow(unused_mut))]
        let mut meta = self.meta();
        // The development build also keeps each memo's content print (M5-4)
        // from the same records.
        #[cfg(feature = "catalog-revamp")]
        {
            let (notes, content): (Vec<u64>, Vec<u64>) = self
                .data
                .notes
                .iter()
                .map(|n| {
                    let rec = note_rec(n);
                    (fingerprint(&rec), crate::catalog::content_print(&rec))
                })
                .unzip();
            self.saving.notes = notes;
            self.revamp_activity_seen(content);
        }
        #[cfg(not(feature = "catalog-revamp"))]
        {
            self.saving.notes = self
                .data
                .notes
                .iter()
                .map(|n| fingerprint(&note_rec(n)))
                .collect();
        }
        #[cfg(feature = "catalog-revamp")]
        {
            let (settled, view) = self.settled_hashes(&mut meta);
            self.saving.meta = Some(settled);
            self.saving.view = Some(view);
        }
        #[cfg(not(feature = "catalog-revamp"))]
        {
            self.saving.meta = Some(fingerprint(&meta));
        }
        self.saving.full = false;
        self.data.notes.take_touched();
    }
    /// Fingerprints of the rest without the navigation state, and of the
    /// catalog view record with it. `meta` keeps the full record.
    #[cfg(feature = "catalog-revamp")]
    fn settled_hashes(&self, meta: &mut Saved) -> (u64, u64) {
        let full = std::mem::replace(
            &mut meta.catalog_view_v1,
            self.catalog.view_record_settled(),
        );
        let settled = fingerprint(meta);
        let view = fingerprint(&full);
        meta.catalog_view_v1 = full;
        (settled, view)
    }
    /// Initial connection only. Later switches use move_workspace.
    fn start_saving(
        &mut self,
        dir: &Path,
        owner: Option<place::Owner>,
        base: Option<writer::Base>,
    ) {
        use_image_dir(dir);
        // The one before lets go of its folder first.
        self.saving.writer = None;
        self.saving.flight = None;
        self.saving.notes.clear();
        self.saving.meta = None;
        self.saving.full = true;
        self.saving.writer = Some(writer::Writer::start(dir, owner, base));
        self.saving.applied_path = Some(self.prefs.data_path.clone());
    }
    /// Continues in another folder: everything is written there first. If
    /// that fails, it goes on here and the setting goes back.
    fn move_workspace(&mut self, dir: &Path, now: f64) {
        // What is new is safe here before anything else happens.
        self.write_changes(now, true);
        self.take_written(now, Some(LONGEST));
        let Some(old) = self.saving_dir() else {
            return;
        };
        let moved = (|| {
            if self.saving.flight.is_some() {
                return Err("지금 저장 폴더가 응답하지 않아요".to_owned());
            }
            if dir.join(DB).try_exists().map_err(|e| e.to_string())? {
                backup(dir).map_err(|e| format!("새 폴더의 기존 데이터 백업 실패: {e}"))?;
            }
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            copy_images(
                &old.join("images"),
                &dir.join("images"),
                &Default::default(),
            )
            .map_err(|e| format!("그림 복사 실패: {e}"))?;
            let writer = writer::Writer::start(dir, None, None);
            writer.open(false).map_err(|e| e.to_string())?;
            let notes: Vec<_> = self.data.notes.iter().map(note_rec).enumerate().collect();
            writer.save(writer::Job {
                count: notes.len(),
                notes,
                meta: Some(self.meta()),
                pictures: self.new_pictures().0,
                whole: true,
            });
            match writer.wait(LONGEST) {
                Some(writer::Done::Saved(Ok(()))) => Ok(writer),
                Some(writer::Done::Saved(Err(e))) => Err(e.to_string()),
                _ => Err("새 폴더가 응답하지 않아요".to_owned()),
            }
        })();
        match moved {
            Ok(writer) => {
                if let Some(old) = self.saving.writer.replace(writer) {
                    old.close(true);
                }
                self.saving.applied_path = Some(self.prefs.data_path.clone());
                self.saving.rewrite();
                self.saving.checked = now;
                use_image_dir(dir);
                #[cfg(feature = "catalog-revamp")]
                self.clear_catalog_transients();
                self.desktop.last_action = format!("메모를 옮겼어요: {}", dir.display());
            }
            Err(e) => {
                let message = format!("데이터 위치를 바꾸지 않았어요: {e}");
                self.toast = message.clone();
                self.desktop.last_action = message;
                self.prefs.data_path = self.saving.applied_path.clone().unwrap_or_default();
            }
        }
    }
}

/// How far the copying of pictures is, and whether it should stop.
#[derive(Default)]
pub struct Copying {
    pub done: std::sync::atomic::AtomicUsize,
    pub all: std::sync::atomic::AtomicUsize,
    pub stop: AtomicBool,
}

/// Copies the pictures of `from` that `to` lacks. A partially written file
/// must never masquerade as a complete image on the next attempt.
pub fn copy_images(from: &Path, to: &Path, how: &Copying) -> std::io::Result<()> {
    // Whatever could not be read while the files were still being copied
    // is looked for again.
    let _done = Forget;
    if !from.try_exists()? {
        return Ok(());
    }
    std::fs::create_dir_all(to)?;
    let files: Vec<_> = std::fs::read_dir(from)?
        .collect::<std::io::Result<Vec<_>>>()?
        .into_iter()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .collect();
    how.all.store(files.len(), Ordering::Relaxed);
    for entry in files {
        if how.stop.load(Ordering::Relaxed) {
            return Err(std::io::Error::other("그만두었어요"));
        }
        how.done.fetch_add(1, Ordering::Relaxed);
        let target = to.join(entry.file_name());
        if target.try_exists()? {
            continue;
        }
        let tmp = to.join(format!(".moving-{}", std::process::id()));
        let copied = (|| {
            let mut out = std::fs::File::create(&tmp)?;
            std::io::copy(&mut std::fs::File::open(entry.path())?, &mut out)?;
            out.sync_all()?;
            drop(out);
            rename(&tmp, &target)
        })();
        if copied.is_err() {
            let _ = std::fs::remove_file(tmp);
        }
        copied?;
    }
    Ok(())
}

/// Set by any user input that may change something (keys, clicks, drops) in
/// any window; the next autosave then looks for changes.
pub static INPUT: AtomicBool = AtomicBool::new(true);

/// Whether what the user did can have changed something. Moving the pointer
/// and the wheel cannot: every list made again for each notch of the wheel
/// is what made scrolling through thousands of memos heavy.
pub(crate) fn may_change(event: &egui::Event) -> bool {
    match event {
        egui::Event::PointerMoved(_)
        | egui::Event::MouseMoved(_)
        | egui::Event::PointerGone
        | egui::Event::WindowFocused(_) => false,
        // With Ctrl it changes the size of a memo's text.
        egui::Event::MouseWheel { modifiers, .. } => !modifiers.is_none(),
        _ => true,
    }
}

/// Watch user input in every window for `INPUT` and `lists::CHANGES`.
pub fn watch_input(ctx: &egui::Context) {
    ctx.on_begin_pass(
        "autosave-input",
        std::sync::Arc::new(|ctx| {
            let input =
                ctx.input(|i| !i.raw.dropped_files.is_empty() || i.events.iter().any(may_change));
            if input {
                INPUT.store(true, Ordering::Relaxed);
                FRAME_INPUT.store(true, Ordering::Relaxed);
                crate::lists::CHANGES.fetch_add(1, Ordering::Relaxed);
            }
        }),
    );
    // Input changes data later in the same frame, after lists were made:
    // count once more when the whole frame (the root pass) ends.
    ctx.on_end_pass(
        "list-changes",
        std::sync::Arc::new(|ctx| {
            if ctx.viewport_id() == egui::ViewportId::ROOT
                && FRAME_INPUT.swap(false, Ordering::Relaxed)
            {
                crate::lists::CHANGES.fetch_add(1, Ordering::Relaxed);
            }
        }),
    );
}

/// Input happened somewhere during the current frame.
static FRAME_INPUT: AtomicBool = AtomicBool::new(false);

/// Clears the list of unreadable pictures when dropped.
struct Forget;
impl Drop for Forget {
    fn drop(&mut self) {
        if let Ok(mut m) = MISSING.lock() {
            *m = None;
        }
    }
}

/// Picture files in `dir\images` that no memo and no backup uses, with their
/// sizes. `used` holds the picture files of the memos open in the program.
/// Backups (`backups\*\data.db`, the older `data.json`) count as users, so
/// restoring one never finds a picture missing; if any of them cannot be
/// read the answer is an error rather than a guess.
pub fn unused_images(dir: &Path, used: &HashSet<String>) -> Result<Vec<(String, u64)>, String> {
    let images = dir.join("images");
    let Ok(entries) = std::fs::read_dir(&images) else {
        return Ok(vec![]);
    };
    let mut files: Vec<(String, u64)> = entries
        .flatten()
        .filter(|e| e.path().is_file())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let size = e.metadata().ok()?.len();
            Some((name, size))
        })
        .collect();
    let mut used = used.clone();
    let mut texts = vec![];
    let mut sources = vec![dir.join(DB)];
    let mut loose = vec![
        dir.join(FILE),
        dir.join(MOVED_JSON),
        dir.join("data.unreadable.json"),
    ];
    if let Ok(backups) = std::fs::read_dir(dir.join("backups")) {
        for b in backups.flatten() {
            sources.push(b.path().join(DB));
            loose.push(b.path().join(FILE));
        }
    }
    for path in sources.into_iter().filter(|p| p.exists()) {
        let saved = read_db(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        used.extend(saved_pictures(&saved));
    }
    for path in loose.into_iter().filter(|p| p.exists()) {
        texts.push(std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?);
    }
    files.retain(|(name, _)| !used.contains(name) && !texts.iter().any(|t| t.contains(name)));
    files.sort();
    Ok(files)
}

/// Every picture file the records name (tabs and the tabs in the trash).
fn saved_pictures(saved: &Saved) -> impl Iterator<Item = String> + '_ {
    saved
        .notes
        .iter()
        .flat_map(|n| std::iter::once(&n.document).chain(n.comment_docs.values()))
        .flat_map(|d| d.tabs.iter().chain(&d.trash))
        .flat_map(|t| t.blocks.iter())
        .filter_map(|b| match b {
            BlockRec::Picture { file, .. } if !file.is_empty() => Some(file.clone()),
            _ => None,
        })
}

/// Move unused pictures (see `unused_images`) into `images\unused`, never
/// deleting them: moving them back restores them. Their small previews are
/// made again when needed, so those are deleted. Returns how many moved.
pub fn shelve_images(dir: &Path, names: &[(String, u64)]) -> usize {
    let images = dir.join("images");
    let shelf = images.join("unused");
    let mut moved = 0;
    for (name, _) in names {
        if name.contains(['/', '\\']) {
            continue;
        }
        if std::fs::create_dir_all(&shelf).is_err() {
            break;
        }
        let target = shelf.join(name);
        if !target.exists() && std::fs::rename(images.join(name), &target).is_ok() {
            moved += 1;
            let _ = std::fs::remove_file(images.join("thumbs").join(name));
        }
    }
    moved
}

impl App {
    /// Picture files of every memo in the program.
    pub fn picture_files(&self) -> HashSet<String> {
        let mut used = HashSet::new();
        for n in self.data.notes.iter() {
            let tabs = n.documents().flat_map(|d| d.tabs.iter().chain(&d.trash));
            for tab in tabs {
                for b in &tab.blocks {
                    if let Block::Picture(p) = b {
                        if !p.file.is_empty() {
                            used.insert(p.file.clone());
                        }
                    }
                }
            }
        }
        used
    }
    /// At startup: load saved data, or start a new workspace with the usage
    /// guide. What is in the way is settled with the user in the main window
    /// (`start::Problem`); nothing is written until then.
    pub fn load_or_start(&mut self) {
        let dir = data_dir(&self.prefs.data_path);
        self.saving.problem = self
            .load(&dir, false)
            .err()
            .map(|what| start::Problem::new(what, dir));
    }
    /// Loads what is in `dir`. `anyway`: also when another PC seems to have
    /// the folder open.
    fn load(&mut self, dir: &Path, anyway: bool) -> Result<(), start::Trouble> {
        use start::Trouble;
        // Without a word about the missing memos, an empty workspace in
        // their place would look as if they were lost.
        let there = |name: &str| dir.join(name).try_exists().unwrap_or(false);
        if self.prefs.first_run_done && !there(DB) && !there(FILE) {
            return Err(Trouble::Missing);
        }
        let owner = start::own(dir, anyway)?;
        use_image_dir(dir);
        match read(dir) {
            Ok(Some(saved)) => {
                let upgrade_tabs = saved.needs_tab_id_upgrade();
                self.restore(&saved);
                self.mark_saved(dir, owner);
                if upgrade_tabs {
                    match backup_named(dir, "before-tab-ids-") {
                        Ok(_) => self.saving.rewrite(),
                        Err(e) => {
                            self.toast = format!("탭 ID 갱신 전에 백업하지 못했어요: {e}");
                        }
                    }
                }
                // A newer guide replaces the old pages (saved with the next save).
                self.refresh_guide();
            }
            // A first run starts right away in the default folder; the
            // welcome screen says where it is and how to move it.
            Ok(None) => self.start_here(dir, owner)?,
            // A temporary lock or failed migration can also cause a read
            // error. Do not rename a valid DB, delete its WAL or autosave
            // an empty workspace over the user's data.
            Err(e) => return Err(Trouble::Unreadable(e)),
        }
        self.saving.rescue = start::left_rescue();
        if self.prefs.first_run_done {
            self.page = self.prefs.start_page;
        } else {
            self.prefs.first_run_done = true;
            self.prefs.save();
            self.open_guide();
            self.tutorial_offer();
        }
        Ok(())
    }
    /// A new workspace in `dir`.
    fn start_here(&mut self, dir: &Path, owner: place::Owner) -> Result<(), start::Trouble> {
        self.start_fresh();
        self.start_saving(dir, Some(owner), None);
        self.write_changes(0., true);
        self.take_written(0., Some(LONGEST));
        if !self.saving.error.is_empty() {
            self.saving.writer = None;
            self.saving.flight = None;
            return Err(start::Trouble::Unreadable(self.saving.error.clone()));
        }
        Ok(())
    }
    /// An empty workspace holding only the usage guide.
    pub fn start_fresh(&mut self) {
        // Nothing of the memos before, if there were some, but the settings
        // stay.
        let new = Saved {
            projects: vec!["개인 업무".into()],
            bookmarks: Some(crate::extras::Extra::default().bookmarks),
            settings: SettingsRec {
                project_dock: Default::default(),
                ..self.meta().settings
            },
            ..Default::default()
        };
        self.restore(&new);
        crate::guide::install(self);
    }
}

fn open(dir: &Path) -> Result<rusqlite::Connection, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let db = rusqlite::Connection::open(dir.join(DB)).map_err(|e| e.to_string())?;
    // Each save is on the disk when it is done: a blue screen or a power cut
    // right after it loses nothing.
    db.execute_batch(&format!(
        "PRAGMA journal_mode={};
         PRAGMA synchronous=FULL;
         PRAGMA journal_size_limit=4194304;
         PRAGMA wal_checkpoint(TRUNCATE);
         CREATE TABLE IF NOT EXISTS notes(id INTEGER PRIMARY KEY, rec TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS meta(key TEXT PRIMARY KEY, value TEXT NOT NULL);",
        writer::journal(dir)
    ))
    .map_err(|e| e.to_string())?;
    Ok(db)
}

/// A name for a new database, to know it by.
fn new_id() -> String {
    use std::hash::BuildHasher;
    let random = || std::collections::hash_map::RandomState::new().hash_one(0);
    format!("{:016x}{:016x}", random(), random())
}

/// Write changed memos (and the rest, when given); memo rows from `count` on
/// are removed. Returns the mark of this write (see [`writer::Base`]).
fn write(
    tx: &rusqlite::Transaction<'_>,
    notes: &[(usize, &NoteRec)],
    count: usize,
    meta: Option<&Saved>,
) -> Result<String, String> {
    let err = |e: rusqlite::Error| e.to_string();
    {
        let mut put = tx
            .prepare_cached("INSERT OR REPLACE INTO notes(id, rec) VALUES (?1, ?2)")
            .map_err(err)?;
        for (i, r) in notes {
            let json = serde_json::to_string(r).map_err(|e| e.to_string())?;
            put.execute(rusqlite::params![*i as i64, json])
                .map_err(err)?;
        }
    }
    tx.execute("DELETE FROM notes WHERE id >= ?1", [count as i64])
        .map_err(err)?;
    if let Some(m) = meta {
        let json = serde_json::to_string(m).map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT OR REPLACE INTO meta(key, value) VALUES ('workspace', ?1)",
            [json],
        )
        .map_err(err)?;
    }
    let rev = new_id();
    tx.execute(
        "INSERT OR REPLACE INTO meta(key, value) VALUES ('rev', ?1)",
        [&rev],
    )
    .map_err(err)?;
    Ok(rev)
}

/// Write a whole workspace into the database in `dir`.
pub fn write_all(dir: &Path, saved: &Saved) -> Result<(), String> {
    let mut db = open(dir)?;
    let notes: Vec<(usize, &NoteRec)> = saved.notes.iter().enumerate().collect();
    let meta = Saved {
        notes: vec![],
        ..saved.clone()
    };
    let tx = db.transaction().map_err(|e| e.to_string())?;
    write(&tx, &notes, notes.len(), Some(&meta))?;
    tx.commit().map_err(|e| e.to_string())
}
/// The state of the database in `dir`, for [`writer::Writer::start`].
fn base(dir: &Path) -> Option<writer::Base> {
    let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY;
    let db = rusqlite::Connection::open_with_flags(dir.join(DB), flags).ok()?;
    writer::Base::of(&db).ok()
}

/// The name an older `data.json` had after its move, before it was deleted.
const MOVED_JSON: &str = "data.before-db.json";

/// `data.json` was just written into the database: it goes once the
/// database reads back the same workspace, else it stays (renamed).
fn drop_moved_json(dir: &Path, saved: &Saved) {
    let json = dir.join(FILE);
    if read_db(&dir.join(DB)).is_ok_and(|back| back == *saved) {
        let _ = std::fs::remove_file(&json);
    } else {
        let _ = std::fs::rename(&json, dir.join(MOVED_JSON));
    }
}

/// Read the workspace from `dir`. `Ok(None)` when there is none yet. An
/// older `data.json` is moved into the database and deleted once the
/// database reads back the same. If an older version wrote `data.json`
/// after the move (it is newer than the database), that newer data wins;
/// the database is backed up first. A `data.before-db.json` left by an
/// earlier move goes once the database can be read.
pub fn read(dir: &Path) -> Result<Option<Saved>, String> {
    let json = dir.join(FILE);
    let modified = |name: &str| {
        std::fs::metadata(dir.join(name))
            .and_then(|m| m.modified())
            .ok()
    };
    let has_json = json.try_exists().map_err(|e| e.to_string())?;
    if dir.join(DB).try_exists().map_err(|e| e.to_string())? {
        let db_time = modified(DB).max(modified(&format!("{DB}-wal")));
        // Made by a first start that did not get to save anything.
        if holds_nothing(&dir.join(DB)) {
            if !has_json {
                return Ok(None);
            }
            let saved = read_file(&json)?;
            write_all(dir, &saved)?;
            drop_moved_json(dir, &saved);
            return Ok(Some(saved));
        }
        if !has_json || modified(FILE) <= db_time {
            let saved = read_db(&dir.join(DB))?;
            let _ = std::fs::remove_file(dir.join(MOVED_JSON));
            return Ok(Some(saved));
        }
        // An unreadable newer file must not cost the good database.
        let Ok(saved) = read_file(&json) else {
            let _ = std::fs::rename(&json, dir.join("data.unreadable.json"));
            return read_db(&dir.join(DB)).map(Some);
        };
        backup(dir)?;
        write_all(dir, &saved)?;
        drop_moved_json(dir, &saved);
        return Ok(Some(saved));
    }
    if !has_json {
        return Ok(None);
    }
    let saved = read_file(&json)?;
    write_all(dir, &saved)?;
    drop_moved_json(dir, &saved);
    Ok(Some(saved))
}

/// A database into which no workspace was ever written.
fn holds_nothing(path: &Path) -> bool {
    if std::fs::metadata(path).is_ok_and(|m| m.len() == 0) {
        return true;
    }
    let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY;
    rusqlite::Connection::open_with_flags(path, flags).is_ok_and(|db| {
        let count = |sql: &str| db.query_row(sql, [], |r| r.get::<_, i64>(0));
        count("SELECT count(*) FROM meta WHERE key = 'workspace'") == Ok(0)
            && count("SELECT count(*) FROM notes") == Ok(0)
    })
}

/// How many memos the database holds that are not in the trash, and when it
/// was last written. `None` when there is none that can be read.
pub fn look_into(db: &Path) -> Option<(usize, chrono::DateTime<Local>)> {
    let saved = read_db(db).ok()?;
    let when = std::fs::metadata(db).and_then(|m| m.modified()).ok()?;
    let memos = saved.notes.iter().filter(|n| !n.deleted && !n.purged);
    Some((memos.count(), when.into()))
}

fn read_db(path: &Path) -> Result<Saved, String> {
    let err = |e: rusqlite::Error| e.to_string();
    let db =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(err)?;
    let meta: String = db
        .query_row("SELECT value FROM meta WHERE key = 'workspace'", [], |r| {
            r.get(0)
        })
        .map_err(err)?;
    let mut saved: Saved = serde_json::from_str(&meta).map_err(|e| e.to_string())?;
    let mut rows = db
        .prepare("SELECT id, rec FROM notes ORDER BY id")
        .map_err(err)?;
    let rows = rows
        .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
        .map_err(err)?;
    for row in rows {
        let (id, json) = row.map_err(err)?;
        let rec: NoteRec = serde_json::from_str(&json).map_err(|e| e.to_string())?;
        // Memo numbers are positions; a gap would shift every later memo.
        while (saved.notes.len() as i64) < id {
            saved.notes.push(NoteRec {
                purged: true,
                deleted: true,
                ..Default::default()
            });
        }
        saved.notes.push(rec);
    }
    Ok(saved)
}

/// Read a backup the user picked: a `data.db`, or a `data.json` from older
/// versions.
pub fn read_file(path: &Path) -> Result<Saved, String> {
    if path.extension().is_some_and(|e| e == "db") {
        return read_db(path);
    }
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

/// Copy the database into `backups\<time>\data.db`. Pictures are not copied:
/// they are never changed or deleted, so the images folder serves every
/// backup.
pub fn backup(dir: &Path) -> Result<PathBuf, String> {
    backup_named(dir, "")
}

/// Daily automatic backups are named `auto-<time>`; this many are kept.
const AUTO_BACKUPS: usize = 7;

/// A backup a day, made by itself; the oldest automatic ones beyond
/// `AUTO_BACKUPS` are removed (backups made by hand are never touched).
/// Returns whether one was made.
pub fn auto_backup(dir: &Path, now: chrono::NaiveDateTime) -> Result<bool, String> {
    if !dir.join(DB).exists() {
        return Ok(false);
    }
    // One that failed half-way in an older version left an empty file.
    let empty = |db: &Path| std::fs::metadata(db).is_ok_and(|m| m.len() == 0);
    let mut autos = vec![];
    for (name, db) in backups(dir) {
        if !name.starts_with("auto-") {
            continue;
        }
        if empty(&db) {
            let _ = std::fs::remove_dir_all(dir.join("backups").join(name));
        } else {
            autos.push(name);
        }
    }
    autos.sort();
    let newest = autos
        .last()
        .and_then(|n| chrono::NaiveDateTime::parse_from_str(n.get(5..20)?, "%Y%m%d-%H%M%S").ok());
    let made = if newest.is_none_or(|t| now - t >= chrono::Duration::hours(24)) {
        // Without a new one, no old one goes.
        let path = backup_named(dir, "auto-")?;
        autos.push(
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
        );
        true
    } else {
        false
    };
    while autos.len() > AUTO_BACKUPS {
        let old = autos.remove(0);
        let _ = std::fs::remove_dir_all(dir.join("backups").join(old));
    }
    Ok(made)
}

/// The backups in the data folder: their names and databases.
pub fn backups(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(dir.join("backups")) else {
        return vec![];
    };
    entries
        .flatten()
        .map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            (name, e.path().join(DB))
        })
        .filter(|(name, db)| !name.ends_with(PARTIAL) && db.exists())
        .collect()
}
/// Ending of a backup that is being made.
const PARTIAL: &str = ".partial";

fn backup_named(dir: &Path, prefix: &str) -> Result<PathBuf, String> {
    let stamp = format!("{prefix}{}", Local::now().format("%Y%m%d-%H%M%S"));
    let mut target = dir.join("backups").join(&stamp);
    let mut n = 1;
    while target.exists() {
        n += 1;
        target = dir.join("backups").join(format!("{stamp}-{n}"));
    }
    // It is one only once it was read back: a full disk or a virus scanner
    // must not leave an empty file that passes for a backup.
    let partial = PathBuf::from(format!("{}{PARTIAL}", target.display()));
    let _ = std::fs::remove_dir_all(&partial);
    std::fs::create_dir_all(&partial).map_err(|e| e.to_string())?;
    let made = (|| {
        let db = open(dir)?;
        let count = |db: &rusqlite::Connection| {
            db.query_row("SELECT count(*) FROM notes", [], |r| r.get::<_, i64>(0))
                .map_err(|e| e.to_string())
        };
        let copy = partial.join(DB);
        db.execute("VACUUM INTO ?1", [copy.to_string_lossy()])
            .map_err(|e| e.to_string())?;
        let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY;
        let back =
            rusqlite::Connection::open_with_flags(&copy, flags).map_err(|e| e.to_string())?;
        if count(&back)? != count(&db)? {
            return Err("백업에 모든 메모가 들어가지 않았어요".to_owned());
        }
        drop(back);
        rename(&partial, &target).map_err(|e| e.to_string())
    })();
    if let Err(e) = made {
        let _ = std::fs::remove_dir_all(&partial);
        return Err(e);
    }
    Ok(target)
}

/// A fingerprint of any record (streamed, nothing kept).
#[cfg(feature = "catalog-revamp")]
pub(crate) fn print(rec: &impl Serialize) -> u64 {
    fingerprint(rec)
}

/// A fingerprint of a record as it would be written.
fn fingerprint(rec: &impl Serialize) -> u64 {
    struct Sink(std::collections::hash_map::DefaultHasher);
    impl std::io::Write for Sink {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.write(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut sink = Sink(Default::default());
    let _ = serde_json::to_writer(&mut sink, rec);
    sink.0.finish()
}

/// How long a save that must be done now is waited for.
const LONGEST: std::time::Duration = std::time::Duration::from_secs(20);
/// And at the end of the program, all in all (see `quit::FINISH_DEADLINE`).
const AT_QUIT: std::time::Duration = std::time::Duration::from_secs(10);
/// Windows is shutting down: it ends programs that take more than 5 seconds.
const AT_SHUTDOWN: std::time::Duration =
    std::time::Duration::from_millis(if cfg!(test) { 400 } else { 3000 });

/// Autosave bookkeeping kept in `App`.
#[derive(Default)]
pub struct Saving {
    /// Fingerprints of the memos and of the rest as last written.
    notes: Vec<u64>,
    meta: Option<u64>,
    /// Look at every memo at the next save, not only the touched ones.
    full: bool,
    pub checked: f64,
    /// Input happened since the last check.
    pending: bool,
    pub error: String,
    /// When a failed save is tried again.
    retry: Option<Retry>,
    /// The user was told that saving fails.
    told: bool,
    /// It fails because another PC wrote to the folder meanwhile.
    replaced: bool,
    /// The program ends: writes are waited for until then.
    until: Option<std::time::Instant>,
    /// The data location setting the writer's folder came from (put back
    /// when a switch is refused).
    applied_path: Option<String>,
    writer: Option<writer::Writer>,
    /// What is being written.
    flight: Option<Flight>,
    /// Write again at once: the folder turned out to be an empty one.
    once_more: bool,
    /// The last save of this run was made ([`App::save_for_good`]).
    over: bool,
    /// The memos could not be read: nothing is saved until this is settled.
    pub problem: Option<start::Problem>,
    /// Memos that could not be saved at the end of the last run.
    pub rescue: Option<start::Rescue>,
    /// Another data folder that is being looked at or filled.
    pub change: Option<start::Change>,
    /// Fingerprint of the catalog view record with its navigation state as
    /// last written, and when (`autosave`'s clock).
    #[cfg(feature = "catalog-revamp")]
    view: Option<u64>,
    #[cfg(feature = "catalog-revamp")]
    view_at: f64,
}

#[derive(Clone, Copy)]
struct Retry {
    at: f64,
    times: usize,
}

/// The fingerprints that count once the write under way is done.
struct Flight {
    since: std::time::Instant,
    notes: Vec<u64>,
    meta: Option<u64>,
    #[cfg(feature = "catalog-revamp")]
    view: Option<u64>,
    pictures: Vec<String>,
}

/// Navigation alone is written at most this often (seconds).
#[cfg(feature = "catalog-revamp")]
const NAVIGATION_SAVE_EVERY: f64 = 60.;

impl Saving {
    pub fn request(&mut self) {
        self.pending = true;
    }
    /// A save is waiting for its short delay to pass.
    pub fn save_due(&self) -> bool {
        self.pending && self.retry.is_none()
    }
    /// Seconds until a failed save is tried again.
    pub fn retry_in(&self, now: f64) -> Option<f64> {
        self.retry.map(|r| (r.at - now).max(0.1))
    }
    /// What was wrong is over.
    fn settled(&mut self) {
        self.error.clear();
        self.retry = None;
        self.replaced = false;
        self.told = false;
        self.flight = None;
    }
    /// Try a failed save again at the next frame.
    fn try_now(&mut self) {
        if let Some(r) = &mut self.retry {
            r.at = f64::MIN;
        }
    }
    /// Write everything again at the next autosave.
    pub fn rewrite(&mut self) {
        self.notes.clear();
        self.meta = None;
        #[cfg(feature = "catalog-revamp")]
        {
            self.view = None;
        }
        self.full = true;
        self.checked = f64::MIN;
        self.pending = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_lookup_and_directory_switch_can_run_concurrently() {
        let dir = temp(270);
        let barrier = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for _ in 0..32 {
                    barrier.wait();
                    use_image_dir(&dir);
                }
            });
            for i in 0..32 {
                barrier.wait();
                let name = format!("missing-review-{}-{i}.png", std::process::id());
                assert!(load_picture(&name, [1, 1]).is_none());
            }
        });
    }

    #[test]
    fn legacy_tab_ids_are_backed_up_and_written_once() {
        let dir = temp(242);
        let first = TabRec {
            title: "본문".into(),
            ..Default::default()
        };
        let trash = TabRec {
            title: "삭제한 탭".into(),
            ..Default::default()
        };
        let legacy = Saved {
            notes: vec![NoteRec {
                title: "구형 메모".into(),
                document: DocRec {
                    tabs: vec![first],
                    trash: vec![trash],
                    ..Default::default()
                },
                ..Default::default()
            }],
            pinned_content: vec![(0, 0, 4, false)],
            ..Default::default()
        };
        write_all(&dir, &legacy).unwrap();
        let mut app = App::sample(NaiveDate::from_ymd_opt(2026, 11, 23).unwrap());
        app.prefs.data_path = dir.display().to_string();
        app.prefs.first_run_done = true;
        app.load_or_start();
        assert!(app.saving.problem.is_none());
        app.autosave(3., true);
        let saved = read(&dir).unwrap().unwrap();
        assert!(!saved.needs_tab_id_upgrade());
        let doc = &saved.notes[0].document;
        assert_ne!(doc.tabs[0].id, doc.trash[0].id);
        assert_eq!(
            saved.pinned_content_by_tab,
            Some(vec![(0, doc.tabs[0].id, 4, false)])
        );
        let backups = dir.join("backups");
        let old = std::fs::read_dir(&backups)
            .unwrap()
            .next()
            .unwrap()
            .unwrap();
        assert!(read_db(&old.path().join(DB))
            .unwrap()
            .needs_tab_id_upgrade());
        drop(app);
        let mut again = App::sample(NaiveDate::from_ymd_opt(2026, 11, 23).unwrap());
        again.prefs.data_path = dir.display().to_string();
        again.prefs.first_run_done = true;
        again.load_or_start();
        assert_eq!(std::fs::read_dir(backups).unwrap().count(), 1);
        assert_eq!(again.data.notes[0].document.tabs[0].id, doc.tabs[0].id);
    }
    #[test]
    fn deadline_roundtrip_and_legacy_default() {
        let old: NoteRec = serde_json::from_str("{\"title\":\"old\"}").unwrap();
        assert!(!old.deadline);
        let current = NoteRec {
            deadline: true,
            ..old
        };
        let serialized = serde_json::to_string(&current).unwrap();
        assert!(
            serde_json::from_str::<NoteRec>(&serialized)
                .unwrap()
                .deadline
        );
    }
    #[test]
    fn autostart_is_turned_on_once_for_older_saves_and_the_calendar_comes_back() {
        let dir = std::env::temp_dir().join(format!(
            "ohmemojang-store-{}-{}",
            std::process::id(),
            line!()
        ));
        let day = NaiveDate::from_ymd_opt(2026, 11, 11).unwrap();
        let mut a = App::sample(day);
        a.desktop.autostart = false;
        let mut old = a.snapshot(&dir);
        // A save written before 2.1 has no `autostart_v21`.
        old.settings.autostart_v21 = false;
        let mut b = App::sample(day);
        b.restore(&old);
        assert!(b.desktop.autostart, "turned on once");
        // Turned off again after that, it stays off.
        b.desktop.autostart = false;
        let new = b.snapshot(&dir);
        assert!(new.settings.autostart_v21);
        let mut c = App::sample(day);
        c.restore(&new);
        assert!(!c.desktop.autostart);
        // The calendar window, standing at quit, comes back standing.
        c.cal.read_place(&SettingsRec {
            cal_state: 1,
            cal_px: Some([120., 80., 860., 760.]),
            cal_standing: true,
            ..SettingsRec::default()
        });
        assert!(c.cal.state == crate::calendar_dock::DockState::Window);
        let mut s = SettingsRec::default();
        c.cal.write_place(&mut s);
        assert_eq!(s.cal_state, 1);
        assert_eq!(s.cal_px, Some([120., 80., 860., 760.]));
        assert!(s.cal_standing, "still pending: kept for the next start");
        // A closed calendar stays closed; a bad size is ignored.
        c.cal.read_place(&SettingsRec {
            cal_state: 0,
            cal_window: [0., 0., 10., 10.],
            ..SettingsRec::default()
        });
        assert!(c.cal.state == crate::calendar_dock::DockState::Hidden);
    }
    #[test]
    fn light_theme_defaults_and_legacy_dark_settings_restore_safely() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 11).unwrap();
        let mut app = App::sample(today);
        assert_eq!(app.light_theme, 1);
        let mut saved = app.snapshot(&std::env::temp_dir());
        // Old settings have no light_theme field; preserve their dark selection.
        saved.settings = serde_json::from_str(r#"{"dark":true,"dark_brighter":true}"#).unwrap();
        app.restore(&saved);
        assert_eq!(app.light_theme, 1);
        assert!(app.dark);
        assert!(app.dark_brighter);
        let roundtrip = app.snapshot(&std::env::temp_dir());
        assert!(roundtrip.settings.dark);
        assert!(roundtrip.settings.dark_brighter);
        assert_eq!(roundtrip.settings.light_theme, Some(1));
        saved.settings.light_theme = Some(99);
        app.restore(&saved);
        assert_eq!(app.light_theme, 1);
        saved.settings.light_theme = Some(0);
        app.restore(&saved);
        assert_eq!(app.light_theme, 0);
    }

    #[test]
    fn memos_wiki_settings_and_pictures_survive_saving() {
        let dir = std::env::temp_dir().join(format!(
            "ohmemojang-store-{}-{}",
            std::process::id(),
            line!()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let mut a = App::sample(NaiveDate::from_ymd_opt(2026, 11, 11).unwrap());
        a.data.notes[1].duration = 3;
        a.data.notes[1].title = "기간 일정".into();
        a.data.notes[2].reminder = Some(
            NaiveDate::from_ymd_opt(2026, 11, 12)
                .unwrap()
                .and_hms_opt(9, 30, 0)
                .unwrap(),
        );
        let pic = Picture::from_rgba(0, "점".into(), vec![255, 0, 0, 255], [1, 1], 1., true);
        a.data.notes[0].document.tabs[0]
            .blocks
            .push(Block::Picture(pic));
        a.data.notes[0].body.push(crate::composer::placeholder(0));
        a.extra.wiki_tabs.push("사용법".into());
        a.extra.wiki_tab_order = vec![1, 0];
        a.extra.hidden_wiki_tabs.insert(1);
        a.desktop.passwords.insert(3, hash_password("1234"));
        a.data.notes[3].locked = true;
        a.light_theme = 2;
        let snap = a.snapshot(&dir);
        write_all(&dir, &snap).unwrap();
        let loaded = read(&dir).unwrap().unwrap();
        assert!(loaded == snap);
        use_image_dir(&dir);
        let mut b = App::sample(NaiveDate::from_ymd_opt(2026, 11, 11).unwrap());
        b.restore(&loaded);
        assert_eq!(b.data.notes.len(), a.data.notes.len());
        assert_eq!(b.data.notes[1].title, "기간 일정");
        assert_eq!(b.data.notes[1].duration, 3);
        assert_eq!(b.data.notes[2].reminder, a.data.notes[2].reminder);
        assert_eq!(b.extra.wiki_tabs, a.extra.wiki_tabs);
        assert_eq!(b.extra.wiki_tab_order, [1, 0]);
        assert_eq!(b.extra.hidden_wiki_tabs, a.extra.hidden_wiki_tabs);
        assert_eq!(b.extra.wiki_tab, 0, "the first tab of the bar");
        assert_eq!(b.light_theme, 2);
        assert!(b.data.notes[3].locked);
        assert!(check_password(&b.desktop.passwords[&3], "1234"));
        assert!(!check_password(&b.desktop.passwords[&3], "0000"));
        match &b.data.notes[0].document.tabs[0].blocks.last() {
            Some(Block::Picture(p)) => {
                // Not in memory until shown, then read from its file.
                assert!(p.pixels.is_empty());
                assert_eq!(&*p.rgba(), &[255, 0, 0, 255]);
                assert!(thumbnail(p).is_some());
            }
            _ => panic!("picture not restored"),
        }
        // Saving the restored workspace changes nothing.
        assert!(b.snapshot(&dir) == snap);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_new_start_after_other_memos_holds_nothing_of_them() {
        let day = NaiveDate::from_ymd_opt(2026, 11, 11).unwrap();
        let mut new = App::sample(day);
        new.start_fresh();
        let mut a = App::sample(day);
        a.start_fresh();
        // The guide tab and the first project were thrown away.
        a.trash_wiki_tab(1);
        a.delete_project(0, false);
        a.extra.wiki_tab_colors.insert(0, crate::PALETTE[2]);
        a.extra.tutorial_notes = vec![3];
        a.extra
            .bookmarks
            .push(("링크".into(), "https://a.b".into()));
        a.extra
            .pinned_content
            .insert((0, a.data.notes[0].document.tabs[0].id, 0, true));
        a.extra.vacations.list.push(crate::vacation::Vacation {
            first: day,
            last: day,
            name: "휴가".into(),
        });
        a.extra.hidden_projects.insert(0);
        a.start_fresh();
        assert!(a
            .extra
            .guide_tab
            .is_some_and(|t| t == a.first_wiki_tab() + 1));
        assert!(!a.extra.deleted_projects.contains(&0), "개인 업무 is there");
        let meta = |a: &App| serde_json::to_value(a.meta()).unwrap();
        assert_eq!(meta(&a), meta(&new));
    }

    /// Whatever the user made and named comes back the same; numbers that
    /// lead nowhere do no harm and are not made worse.
    #[test]
    fn a_workspace_full_of_odd_things_comes_back_as_it_was() {
        let mut seed = 0xA076_1D64_78BD_642F_u64;
        let mut rnd = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 20) as usize % n
        };
        let words = [
            "",
            " ",
            "회의",
            "👩‍👩‍👧",
            "a\"b\\c",
            "줄\n바꿈",
            "\u{0}",
            "\u{202e}rtl",
            "İ",
        ];
        let day = NaiveDate::from_ymd_opt(2026, 11, 11).unwrap();
        for round in 0..60 {
            let mut a = App::sample(day);
            a.extra.guide_tab = Some(rnd(4));
            for _ in 0..4 {
                a.data.projects.push(words[rnd(9)].into());
                a.extra.wiki_tabs.push(words[rnd(9)].into());
            }
            a.extra.wiki_tab_order = (0..rnd(9)).map(|_| rnd(12)).collect();
            for t in 0..6 {
                if rnd(3) == 0 {
                    a.extra.hidden_wiki_tabs.insert(t);
                }
                if rnd(3) == 0 {
                    a.extra.deleted_wiki_tabs.insert(t);
                }
                if rnd(2) == 0 {
                    a.extra.wiki_tab_colors.insert(t, PALETTE[rnd(10)]);
                }
            }
            for k in 0..3 {
                a.extra.folders.push(crate::extras::Folder {
                    title: words[rnd(9)].into(),
                    description: words[rnd(9)].into(),
                    parent: (k > 0 && rnd(2) == 0).then_some(0),
                    tab: rnd(6),
                });
                a.catalog.folders.push(crate::catalog::Folder {
                    title: words[rnd(9)].into(),
                    parent: (k > 0 && rnd(2) == 0).then(|| k - 1),
                    open: rnd(2) == 0,
                    deleted: rnd(4) == 0,
                });
            }
            for _ in 0..20 {
                let id = a.blank_note();
                let to = [None, Some(rnd(5))][rnd(2)];
                a.assign_project(id, to);
                a.catalog.assign_notes(&[id], Some(rnd(3)));
                let n = &mut a.data.notes[id];
                (n.title, n.body) = (words[rnd(9)].into(), words[rnd(9)].into());
                (n.wiki, n.wiki_tab) = (rnd(2) == 0, [None, Some(rnd(6))][rnd(2)]);
                n.folder = [None, Some(rnd(3))][rnd(2)];
                (n.done, n.starred, n.locked) = (rnd(2) == 0, rnd(2) == 0, rnd(5) == 0);
                n.date = [
                    None,
                    Some(day),
                    NaiveDate::from_ymd_opt(1, 1, 1),
                    NaiveDate::from_ymd_opt(9999, 12, 31),
                ][rnd(4)];
                n.color = PALETTE[rnd(10)];
                if rnd(6) == 0 {
                    a.trash_note(id);
                }
            }
            for p in 0..5 {
                match rnd(5) {
                    0 => a.color_project(p, Some([rnd(256) as u8, rnd(256) as u8, 9])),
                    1 => a.delete_project(p, rnd(2) == 0),
                    2 if !a.extra.deleted_projects.contains(&p) => {
                        a.extra.hidden_projects.insert(p);
                    }
                    3 if !a.extra.deleted_projects.contains(&p) => {
                        a.rename_project(p, words[rnd(9)])
                    }
                    _ => {}
                }
            }
            a.extra.my_holidays.push(crate::holidays::MyHoliday {
                date: day,
                name: words[rnd(9)].into(),
                yearly: rnd(2) == 0,
            });
            a.extra.vacations.list.push(crate::vacation::Vacation {
                first: day,
                last: day + chrono::Duration::days(rnd(9) as i64),
                name: words[rnd(9)].into(),
            });
            let want = a.snapshot(&std::env::temp_dir());
            let text = serde_json::to_string(&want).unwrap();
            let read: Saved = serde_json::from_str(&text).unwrap();
            assert!(read == want, "{round}: read");
            let mut b = App::sample(day);
            b.restore(&read);
            let got = b.snapshot(&std::env::temp_dir());
            let json = |s: &Saved| serde_json::to_value(s).unwrap();
            for (key, v) in json(&want).as_object().unwrap() {
                assert_eq!(&json(&got)[key], v, "{round}: {key}");
            }
            // It can also be drawn.
            let ctx = egui::Context::default();
            for page in [0, 1, 2, 3, 0] {
                let _ = ctx.run(Default::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| match page {
                        3 => b.wiki(ui),
                        tab => {
                            b.catalog.tab = tab;
                            b.catalog_ui(ui);
                        }
                    });
                });
            }
        }
    }

    /// What was added since 3.0 is not worth a memo: where it is damaged, or
    /// written another way by a later version, everything else is there.
    #[test]
    fn a_new_field_that_cannot_be_read_costs_no_memo() {
        use crate::composer::Table;
        let day = NaiveDate::from_ymd_opt(2026, 11, 11).unwrap();
        let mut a = App::sample(day);
        let mut t = Table::new(2, 2);
        t.cells[0][0].size = Some(20.);
        a.data.notes[1].document.tabs[0].insert_table(0..0, t);
        a.extra.wiki_tabs.push("둘".into());
        a.extra.wiki_tab_order = vec![1, 0];
        a.extra.hidden_wiki_tabs.insert(0);
        a.extra.my_days[0].lead = vec![1];
        a.extra.my_days[0].told = day.and_hms_opt(9, 0, 0);
        a.extra.my_days[0].again = Some((day.and_hms_opt(9, 5, 0).unwrap(), day));
        for first in [day, day + chrono::Duration::days(9)] {
            a.extra.vacations.list.push(crate::vacation::Vacation {
                first,
                last: first,
                name: "제주도".into(),
            });
        }
        a.put_in_project_dock(0, true);
        a.project_dock.prefs.at = Some([1., 2., 400., 600.]);
        a.desktop.edge.enabled = true;
        a.open_sticker(2, None);
        let mut whole = serde_json::to_value(a.snapshot(&std::env::temp_dir())).unwrap();
        whole["session"][0]["dock"] = serde_json::json!({
            "monitor": "A", "side": "Top", "order": 0, "at": [5, 6], "folded": true,
        });
        whole["settings"]["edge_panels"]["calendar"] = serde_json::json!({
            "monitor": "A", "side": "Left", "along": 0.5, "size": [860, 720],
            "above": 1, "open": true,
        });
        let parts = [
            "/wiki_tab_order",
            "/wiki_tab_order/0",
            "/hidden_wiki_tabs",
            "/hidden_wiki_tabs/0",
            "/my_days",
            "/my_days/0",
            "/my_days/0/id",
            "/my_days/0/name",
            "/my_days/0/date",
            "/my_days/0/every",
            "/my_days/0/off",
            "/my_days/0/lead",
            "/my_days/0/lead/0",
            "/my_days/0/at",
            "/my_days/0/told",
            "/my_days/0/again",
            "/vacations",
            "/vacations/0",
            "/vacations/0/first",
            "/vacations/0/last",
            "/vacations/0/name",
            "/settings/project_dock",
            "/settings/project_dock/open",
            "/settings/project_dock/inline_edit",
            "/settings/project_dock/pinned",
            "/settings/project_dock/projects",
            "/settings/project_dock/projects/0",
            "/settings/project_dock/expanded",
            "/settings/project_dock/expanded/0",
            "/settings/project_dock/show_completed",
            "/settings/project_dock/at",
            "/settings/project_dock/at/0",
            "/settings/project_dock/split",
            "/settings/project_dock/split/0",
            "/settings/edge_panels",
            "/settings/edge_panels/calendar",
            "/settings/edge_panels/calendar/monitor",
            "/settings/edge_panels/calendar/side",
            "/settings/edge_panels/calendar/along",
            "/settings/edge_panels/calendar/size",
            "/settings/edge_panels/calendar/size/0",
            "/settings/edge_panels/calendar/above",
            "/settings/edge_panels/calendar/open",
            "/settings/edge_panels/notebook",
            "/settings/edge_panels/at_once",
            "/settings/edge_panels/full",
            "/settings/edge_panels/show_after",
            "/settings/edge_panels/hide_after",
            "/settings/edge_panels/drag_opens",
            "/settings/edge/auto_hide",
            "/settings/edge/hide_folded",
            "/session/0/dock/at",
            "/session/0/dock/folded",
            "/notes/1/document/tabs/0/blocks/0/TableV2/cells/0/0/size",
        ];
        let odd = serde_json::json!([null, true, -1, 3.5, 1e300, "later", [], [[]], {}, {"a": 1}]);
        let mut lost = vec![];
        for part in parts {
            assert!(whole.pointer(part).is_some(), "{part} is written");
            for value in odd.as_array().unwrap() {
                let mut saved = whole.clone();
                *saved.pointer_mut(part).unwrap() = value.clone();
                let Ok(read) = serde_json::from_value::<Saved>(saved) else {
                    lost.push(format!("{part} = {value}"));
                    continue;
                };
                let mut b = App::sample(day);
                b.restore(&read);
                assert_eq!(b.data.notes.len(), 6, "{part} = {value}");
                assert_eq!(b.data.projects, a.data.projects);
                assert!(b.desktop.edge.enabled, "{part} = {value}");
                // What stands beside it is there as well.
                if part.starts_with("/vacations/0") {
                    let last = &a.extra.vacations.list[1];
                    assert!(b.extra.vacations.list.contains(last), "{part} = {value}");
                }
                if part.starts_with("/settings/project_dock/s") {
                    assert!(b.in_project_dock(0), "{part} = {value}");
                }
                let t = &b.data.notes[1].document.tabs[0].blocks;
                assert_eq!(t.len(), 1, "{part} = {value}");
            }
        }
        assert!(
            lost.is_empty(),
            "nothing at all was read:\n{}",
            lost.join("\n")
        );
    }

    #[test]
    fn only_pictures_nothing_uses_are_shelved() {
        let dir = std::env::temp_dir().join(format!("ohmemojang-unused-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut a = App::sample(NaiveDate::from_ymd_opt(2026, 11, 11).unwrap());
        let pic = |px: u8| Picture::from_rgba(0, "p".into(), vec![px, 0, 0, 255], [1, 1], 1., true);
        a.data.notes[0].document.tabs[0]
            .blocks
            .push(Block::Picture(pic(1)));
        let in_db = a.snapshot(&dir);
        write_all(&dir, &in_db).unwrap();
        let files = |d: &Path| -> HashSet<String> {
            std::fs::read_dir(d)
                .unwrap()
                .flatten()
                .filter(|e| e.path().is_file())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        };
        let images = dir.join("images");
        let used_now = files(&images);
        assert_eq!(used_now.len(), 1);
        // A picture only a backup uses, one only an old json names, one in
        // memory only, and one nobody uses.
        let mut b = App::sample(NaiveDate::from_ymd_opt(2026, 11, 11).unwrap());
        b.data.notes[0].document.tabs[0]
            .blocks
            .push(Block::Picture(pic(2)));
        let in_backup = b.snapshot(&dir);
        let backup_dir = dir.join("backups").join("20260101-000000");
        std::fs::create_dir_all(&backup_dir).unwrap();
        write_all(&backup_dir, &in_backup).unwrap();
        let _ = std::fs::remove_dir_all(backup_dir.join("images"));
        std::fs::write(images.join("0000000000000003.png"), b"x").unwrap();
        std::fs::write(dir.join("data.before-db.json"), "0000000000000003.png").unwrap();
        std::fs::write(images.join("0000000000000004.png"), b"x").unwrap();
        std::fs::write(images.join("0000000000000005.png"), b"x").unwrap();
        let memory: HashSet<String> = ["0000000000000004.png".to_string()].into();
        let unused = unused_images(&dir, &memory).unwrap();
        let names: Vec<&str> = unused.iter().map(|u| u.0.as_str()).collect();
        assert_eq!(names, ["0000000000000005.png"]);
        assert_eq!(shelve_images(&dir, &unused), 1);
        assert!(images.join("unused").join("0000000000000005.png").exists());
        assert!(!images.join("0000000000000005.png").exists());
        assert!(images.join("0000000000000004.png").exists());
        // A backup that cannot be read stops the search.
        std::fs::write(backup_dir.join(DB), b"broken").unwrap();
        assert!(unused_images(&dir, &memory).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_backup_a_day_and_only_the_last_seven_automatic_ones_are_kept() {
        let dir = std::env::temp_dir().join(format!("ohmemojang-auto-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut a = App::sample(NaiveDate::from_ymd_opt(2026, 11, 11).unwrap());
        let snap = a.snapshot(&dir);
        write_all(&dir, &snap).unwrap();
        // One made by hand is never removed.
        backup(&dir).unwrap();
        // Pretend nine automatic backups were made on earlier days.
        for d in 1..=9 {
            let old = dir
                .join("backups")
                .join(format!("auto-202611{d:02}-090000"));
            std::fs::create_dir_all(&old).unwrap();
            std::fs::write(old.join(DB), b"x").unwrap();
        }
        // One that failed half-way is no backup: it neither counts nor
        // keeps today's from being made.
        let empty = dir.join("backups").join("auto-20261109-190000");
        std::fs::create_dir_all(&empty).unwrap();
        std::fs::write(empty.join(DB), b"").unwrap();
        let now = NaiveDate::from_ymd_opt(2026, 11, 9)
            .unwrap()
            .and_hms_opt(20, 0, 0)
            .unwrap();
        // The newest is less than a day old: none made, the oldest pruned.
        assert!(!auto_backup(&dir, now).unwrap());
        let names = |dir: &Path| -> Vec<String> {
            let mut v: Vec<String> = std::fs::read_dir(dir.join("backups"))
                .unwrap()
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            v.sort();
            v
        };
        let autos = |dir: &Path| {
            names(dir)
                .into_iter()
                .filter(|n| n.starts_with("auto-"))
                .count()
        };
        assert_eq!(autos(&dir), 7);
        assert_eq!(names(&dir).len(), 8);
        // A day later: a new one, still seven kept.
        let later = now + chrono::Duration::hours(30);
        assert!(auto_backup(&dir, later).unwrap());
        assert_eq!(autos(&dir), 7);
        assert!(!names(&dir).contains(&"auto-20261103-090000".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn collection_pins_and_bookmark_comments_survive_a_save() {
        let dir = std::env::temp_dir().join(format!(
            "ohmemojang-store-{}-{}",
            std::process::id(),
            line!()
        ));
        let mut a = App::sample(NaiveDate::from_ymd_opt(2026, 11, 11).unwrap());
        a.extra.pinned_content.insert((0, 1, 3, true));
        a.extra.bookmarks = vec![("사내".into(), "https://intra.example".into())];
        a.extra
            .bookmark_marks
            .insert("https://intra.example".into(), ("매일 확인".into(), true));
        // An empty mark is not kept.
        a.extra
            .bookmark_marks
            .insert("https://x.example".into(), (String::new(), false));
        let saved = a.snapshot(&dir);
        let mut b = App::sample(NaiveDate::from_ymd_opt(2026, 11, 11).unwrap());
        b.restore(&saved);
        assert!(b.extra.pinned_content.contains(&(0, 1, 3, true)));
        assert_eq!(b.extra.bookmarks, a.extra.bookmarks);
        assert_eq!(
            b.extra.bookmark_marks.get("https://intra.example"),
            Some(&("매일 확인".to_string(), true))
        );
        assert!(!b.extra.bookmark_marks.contains_key("https://x.example"));
        // Saves from before keep the sample bookmark list.
        let mut c = App::sample(NaiveDate::from_ymd_opt(2026, 11, 11).unwrap());
        let before = c.extra.bookmarks.clone();
        c.restore(&Saved::default());
        assert_eq!(c.extra.bookmarks, before);
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn text_colors_and_highlights_survive_a_save() {
        let mut d = Document::default();
        d.tabs[0].body = "abcdef".into();
        d.tabs[0].spans.push(crate::composer::Span {
            range: 1..3,
            format: Format {
                highlight: 1,
                size_pt: 19,
                color: 4,
                ..Default::default()
            },
        });
        let back = doc_from(&doc_rec(&d));
        assert_eq!(back.tabs[0].spans, d.tabs[0].spans);
        // Old saves (no colors) read as before, and plain memos write none.
        assert!(tab_rec(&Document::default().tabs[0]).span_colors.is_empty());
    }
    #[test]
    fn table_round_trips_merges_and_legacy_data_migrates() {
        let mut table = Table::new(2, 2);
        table.id = 7;
        table.positioned = true;
        table.col_widths = vec![100., 150.];
        table.cells[0][0].text = "병합된 셀".into();
        table.cells[0][0].col_span = 2;
        table.cells[0][1].covered = true;
        let mut tab = Tab {
            id: 0,
            title: "표".into(),
            body: String::new(),
            hidden: false,
            spans: vec![],
            blocks: vec![],
        };
        tab.blocks.push(Block::Table(table));
        let rec = tab_rec(&tab);
        match &rec.blocks[0] {
            BlockRec::TableV2 { positioned, .. } => assert!(positioned),
            _ => panic!("always saved as TableV2, never the legacy shape"),
        }
        let back = tab_from(&rec);
        let Block::Table(t) = &back.blocks[0] else {
            panic!("table restored")
        };
        assert_eq!(t.id, 7);
        assert!(t.positioned);
        assert_eq!(t.col_widths, vec![100., 150.]);
        assert_eq!(t.cells[0][0].col_span, 2);
        assert!(t.cells[0][1].covered);

        // A save made before merges/positioning existed: one uniform width,
        // no span fields at all.
        let legacy = TabRec {
            title: "legacy".into(),
            blocks: vec![BlockRec::Table {
                cells: vec![vec![("가".into(), [false; 4]), ("나".into(), [false; 4])]],
                width: 90.,
                row_height: 28.,
            }],
            ..Default::default()
        };
        let migrated = tab_from(&legacy);
        let Block::Table(t) = &migrated.blocks[0] else {
            panic!("table restored")
        };
        assert!(
            !t.positioned,
            "a legacy table always rendered below the text, so it stays that way until re-saved"
        );
        assert_eq!(t.col_widths, vec![90., 90.]);
        assert_eq!(t.cells[0][0].text, "가");
        assert_eq!(t.cells[0][0].col_span, 1);
        assert!(!t.cells[0][0].covered);
    }

    /// Tables of old versions had rows of any length; the editor counts on
    /// whole ones.
    #[test]
    fn a_ragged_or_empty_table_is_made_whole_when_it_is_read() {
        let cell = |t: &str| (t.to_owned(), [false; 4]);
        let read = |cells: Vec<Vec<(String, [bool; 4])>>| {
            let rec = TabRec {
                blocks: vec![BlockRec::Table {
                    cells,
                    width: 90.,
                    row_height: 28.,
                }],
                ..Default::default()
            };
            let tab = tab_from(&rec);
            let Block::Table(t) = &tab.blocks[0] else {
                panic!("a table")
            };
            t.clone()
        };
        let t = read(vec![vec![cell("가")], vec![cell("나"), cell("다")], vec![]]);
        assert!(t.cells.iter().all(|r| r.len() == 2));
        assert_eq!(
            (t.cells.len(), t.col_widths.len(), t.row_manual.len()),
            (3, 2, 3)
        );
        assert_eq!(t.cells[1][1].text, "다");
        let t = read(vec![]);
        assert_eq!(
            (t.cells.len(), t.cells[0].len(), t.col_widths.len()),
            (1, 1, 1)
        );
    }

    fn temp(tag: u32) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ohmemojang-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// Quitting from the tray: the wrap-up saves the last edit, lets go of
    /// the tray icon and the clipboard threads, closes the windows by
    /// stopping to draw them, and asks eframe to leave its loop. A loop that
    /// is still there after two more frames is ended outright.
    #[test]
    fn wrap_up_saves_in_order_then_closes_and_ends_a_loop_that_stays() {
        use crate::quit::Quit;
        let dir = temp(line!());
        let mut a = App::sample(NaiveDate::from_ymd_opt(2026, 11, 17).unwrap());
        a.prefs.data_path = dir.display().to_string();
        a.studio.open(2, None);
        a.autosave(0., true);
        // An edit that no timer or input has saved yet.
        a.data.notes[1].title = "종료 직전에 고친 제목".into();
        assert_ne!(
            read(&dir).unwrap().unwrap().notes[1].title,
            a.data.notes[1].title
        );

        let quit = Quit::dry();
        assert!(quit.request());
        let ctx = eframe::egui::Context::default();
        let closing = |out: &eframe::egui::FullOutput| {
            out.viewport_output[&eframe::egui::ViewportId::ROOT]
                .commands
                .contains(&eframe::egui::ViewportCommand::Close)
        };
        let first = ctx.run(Default::default(), |ctx| a.wrap_up(ctx, &quit));
        assert!(closing(&first), "the root viewport is asked to close");
        assert!(!a.tray.active() && a.hotkeys.is_none());
        assert_eq!(
            read(&dir).unwrap().unwrap().notes[1].title,
            "종료 직전에 고친 제목",
            "the last edit is on disk before the windows go"
        );
        assert!(!quit.was_terminated());
        for _ in 0..2 {
            let later = ctx.run(Default::default(), |ctx| a.wrap_up(ctx, &quit));
            assert!(!closing(&later), "the wrap-up is not repeated");
            assert!(!quit.was_terminated(), "eframe gets its frames to leave");
        }
        let _ = ctx.run(Default::default(), |ctx| a.wrap_up(ctx, &quit));
        assert!(quit.was_terminated(), "a loop that stays is ended outright");
        drop(a);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn forced_save_keeps_last_edit_without_input_or_timer() {
        let dir = temp(line!());
        let day = NaiveDate::from_ymd_opt(2026, 11, 16).unwrap();
        let mut app = App::sample(day);
        app.prefs.data_path = dir.display().to_string();
        app.autosave(0., true);
        app.data.notes[0].title = "종료 직전 수정".into();
        INPUT.store(false, Ordering::Relaxed);
        app.autosave(0., true);
        assert_eq!(
            read(&dir).unwrap().unwrap().notes[0].title,
            "종료 직전 수정"
        );
        assert!(app.saving.error.is_empty());
    }

    #[test]
    fn a_closed_memo_window_keeps_its_place_across_a_restart() {
        let dir = temp(line!());
        let day = NaiveDate::from_ymd_opt(2026, 11, 20).unwrap();
        let mut a = App::sample(day);
        a.studio.open(1, None);
        a.studio.open(2, None);
        {
            let w = a.studio.windows.get_mut(&1).unwrap();
            w.last_pos = Some(egui::pos2(640., 220.));
            w.sticker_size = egui::vec2(300., 260.);
            w.open = false;
        }
        a.studio.windows.get_mut(&2).unwrap().last_pos = Some(egui::pos2(900., 40.));
        // Opened but never on screen, then closed: nothing to keep.
        a.studio.open(3, None);
        a.studio.windows.get_mut(&3).unwrap().open = false;
        let snap = a.snapshot(&dir);
        assert_eq!(snap.session.len(), 2);
        let mut b = App::sample(day);
        b.restore(&snap);
        let closed = &b.studio.windows[&1];
        assert!(!closed.open);
        assert_eq!(closed.sticker_size, egui::vec2(300., 260.));
        assert!(b.studio.windows[&2].open);
        // Saving again changes nothing.
        assert!(b.snapshot(&dir) == snap);
        // Reopened, it goes back where it was.
        b.open_sticker(1, None);
        let w = &b.studio.windows[&1];
        assert!(w.open);
        assert_eq!(w.place, Some(egui::pos2(640., 220.)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_input_that_can_change_something_counts() {
        let wheel = |modifiers| egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0., 1.),
            modifiers,
        };
        assert!(!may_change(&wheel(egui::Modifiers::NONE)));
        assert!(may_change(&wheel(egui::Modifiers::CTRL)), "text size");
        assert!(!may_change(&egui::Event::PointerMoved(egui::Pos2::ZERO)));
        assert!(may_change(&egui::Event::Text("가".into())));
    }

    #[test]
    fn autosave_writes_changed_memos_and_reopens_stickers() {
        let dir = temp(line!());
        let day = NaiveDate::from_ymd_opt(2026, 11, 12).unwrap();
        let mut a = App::sample(day);
        a.prefs.data_path = dir.display().to_string();
        a.studio.open(2, None);
        a.studio.windows.get_mut(&2).unwrap().sticker();
        a.autosave(0., true);
        assert!(dir.join(DB).exists());
        // Nothing changed and no input: no write is attempted.
        a.data.notes[1].title = "바뀐 제목".into();
        INPUT.store(false, Ordering::Relaxed);
        a.autosave(10., false);
        assert_ne!(read(&dir).unwrap().unwrap().notes[1].title, "바뀐 제목");
        // After input the change is written.
        INPUT.store(true, Ordering::Relaxed);
        a.autosave(20., false);
        let loaded = read(&dir).unwrap().unwrap();
        assert_eq!(loaded.notes[1].title, "바뀐 제목");
        assert_eq!(loaded.notes.len(), a.data.notes.len());
        let mut b = App::sample(day);
        b.restore(&loaded);
        let w = &b.studio.windows[&2];
        assert!(w.open);
        assert_eq!(w.mode, crate::studio::Mode::Sticker);
        assert_eq!(b.studio.windows.len(), 1);
        drop(a);
        // Starting from the database: nothing is pending, and afterwards
        // only memos handed out for changing are looked at.
        let mut c = App::sample(day);
        c.prefs.data_path = dir.display().to_string();
        c.prefs.first_run_done = true;
        c.load_or_start();
        assert_eq!(c.saving.notes.len(), c.data.notes.len());
        assert_eq!(c.data.notes.take_touched(), Some(vec![]));
        let before = c.saving.notes.clone();
        c.data.notes[3].title = "세 번째만 바뀜".into();
        INPUT.store(true, Ordering::Relaxed);
        c.autosave(100., false);
        let changed: Vec<usize> = (0..before.len())
            .filter(|&i| before[i] != c.saving.notes[i])
            .collect();
        assert_eq!(changed, vec![3]);
        assert_eq!(
            read(&dir).unwrap().unwrap().notes[3].title,
            "세 번째만 바뀜"
        );
        drop(c);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_data_json_moves_into_the_database() {
        let dir = temp(line!());
        let mut a = App::sample(NaiveDate::from_ymd_opt(2026, 11, 12).unwrap());
        let snap = a.snapshot(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(FILE), serde_json::to_string(&snap).unwrap()).unwrap();
        let loaded = read(&dir).unwrap().unwrap();
        assert!(loaded == snap);
        assert!(dir.join(DB).exists());
        assert!(!dir.join(FILE).exists(), "read back the same: deleted");
        assert!(!dir.join(MOVED_JSON).exists());
        assert!(read(&dir).unwrap().unwrap() == snap);
        // A copy an earlier version kept after its move goes too.
        std::fs::write(dir.join(MOVED_JSON), "{}").unwrap();
        assert!(read(&dir).unwrap().unwrap() == snap);
        assert!(!dir.join(MOVED_JSON).exists());
        let b = backup(&dir).unwrap();
        assert!(read_file(&b.join(DB)).unwrap() == snap);
        // An older version writing data.json later: the newer file wins.
        std::thread::sleep(std::time::Duration::from_millis(50));
        let mut newer = snap.clone();
        newer.notes[0].title = "이전 버전에서 쓴 메모".into();
        std::fs::write(dir.join(FILE), serde_json::to_string(&newer).unwrap()).unwrap();
        assert!(read(&dir).unwrap().unwrap() == newer);
        assert!(read(&dir).unwrap().unwrap() == newer);
        assert!(!dir.join(FILE).exists());
        // A newer file that cannot be read never replaces the database.
        std::thread::sleep(std::time::Duration::from_millis(50));
        std::fs::write(dir.join(FILE), "{ broken").unwrap();
        assert!(read(&dir).unwrap().unwrap() == newer);
        assert!(dir.join("data.unreadable.json").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An app saving into `dir`, its first memo titled `title`.
    fn saving_in(dir: &Path, title: &str) -> App {
        let mut app = App::sample(NaiveDate::from_ymd_opt(2026, 11, 11).unwrap());
        app.desktop.autostart = false;
        app.prefs.data_path = dir.display().to_string();
        app.data.notes[0].title = title.into();
        app.autosave(0., true);
        assert!(app.saving.error.is_empty(), "{}", app.saving.error);
        app
    }

    #[test]
    fn r11_a_data_folder_switch_never_writes_over_data_it_could_not_back_up() {
        let base =
            std::env::temp_dir().join(format!("ohmemojang-r11-{}-{}", std::process::id(), line!()));
        let _ = std::fs::remove_dir_all(&base);
        let (a_dir, b_dir) = (base.join("a"), base.join("b"));
        drop(saving_in(&b_dir, "b의 메모"));
        // b's data cannot be backed up: its "backups" is a file.
        let _ = std::fs::remove_dir_all(b_dir.join("backups"));
        std::fs::write(b_dir.join("backups"), b"").unwrap();
        let before = std::fs::read(b_dir.join(DB)).unwrap();
        let mut app = saving_in(&a_dir, "a의 메모");
        app.data.notes[1].title = "옮기기 전 편집".into();
        app.prefs.data_path = b_dir.display().to_string();
        app.autosave(1., true);
        assert_eq!(
            app.prefs.data_path,
            a_dir.display().to_string(),
            "the setting goes back"
        );
        assert_eq!(app.saving_dir(), Some(a_dir.clone()));
        assert!(app.toast.contains("바꾸지 않았어요"), "{}", app.toast);
        assert_eq!(
            std::fs::read(b_dir.join(DB)).unwrap(),
            before,
            "nothing written over b"
        );
        let a = read(&a_dir).unwrap().unwrap();
        assert_eq!(
            a.notes[1].title, "옮기기 전 편집",
            "the edit was saved in a"
        );
        // Once a backup can be made, it switches and keeps b's data there.
        std::fs::remove_file(b_dir.join("backups")).unwrap();
        app.prefs.data_path = b_dir.display().to_string();
        app.autosave(2., true);
        assert_eq!(app.saving_dir(), Some(b_dir.clone()));
        assert_eq!(std::fs::read_dir(b_dir.join("backups")).unwrap().count(), 1);
        drop(app);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn unreadable_workspace_is_not_replaced_on_startup() {
        let dir = temp(line!());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(DB), b"unreadable original").unwrap();
        let mut app = App::sample(NaiveDate::from_ymd_opt(2026, 11, 11).unwrap());
        app.prefs.data_path = dir.display().to_string();
        app.prefs.first_run_done = true;
        app.load_or_start();
        assert!(app.saving.problem.is_some());
        app.autosave(9., true);
        assert_eq!(std::fs::read(dir.join(DB)).unwrap(), b"unreadable original");
        assert!(app.saving_dir().is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn failed_destination_open_or_transaction_keeps_saving_edits_here() {
        let root = temp(line!());
        let here = root.join("here");
        let mut app = saving_in(&here, "original");
        let file = root.join("not a directory");
        std::fs::write(&file, b"").unwrap();
        let other = root.join("other");
        drop(saving_in(&other, "preserved"));
        open(&other).unwrap().execute_batch(
            "CREATE TRIGGER refuse BEFORE INSERT ON notes BEGIN SELECT RAISE(ABORT, 'test'); END;"
        ).unwrap();
        for (path, title) in [(&file, "open failed"), (&other, "write failed")] {
            app.data.notes[0].title = title.into();
            app.prefs.data_path = path.display().to_string();
            app.autosave(1., true);
            assert_eq!(app.saving_dir().as_ref(), Some(&here));
            assert_eq!(app.prefs.data_path, here.display().to_string());
            assert_eq!(read(&here).unwrap().unwrap().notes[0].title, title);
            assert_eq!(read(&other).unwrap().unwrap().notes[0].title, "preserved");
            assert!(app.saving.error.is_empty());
        }
        drop(app);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_move_waits_for_images_and_refuses_an_unwritable_destination() {
        let root = temp(line!());
        let here = root.join("here");
        let other = root.join("other");
        let mut app = saving_in(&here, "memo");
        std::fs::create_dir_all(here.join("images")).unwrap();
        std::fs::write(here.join("images/p.png"), b"picture").unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("images"), b"blocked").unwrap();
        app.prefs.data_path = other.display().to_string();
        app.autosave(1., true);
        assert_eq!(app.saving_dir().as_ref(), Some(&here));
        std::fs::remove_file(other.join("images")).unwrap();
        app.prefs.data_path = other.display().to_string();
        app.autosave(2., true);
        assert_eq!(app.saving_dir().as_ref(), Some(&other));
        assert_eq!(
            std::fs::read(other.join("images/p.png")).unwrap(),
            b"picture"
        );
        assert_eq!(read(&other).unwrap().unwrap().notes[0].title, "memo");
        drop(app);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn restore_refuses_to_back_up_a_different_directory() {
        let root = temp(line!());
        let here = root.join("here");
        let other = root.join("other");
        let mut app = saving_in(&here, "keep");
        drop(saving_in(&other, "other"));
        let msg = app.restore_backup_file(&other, &other.join(DB));
        assert!(msg.contains("복원하지 않았어요"), "{msg}");
        assert_eq!(read(&here).unwrap().unwrap().notes[0].title, "keep");
        drop(app);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn r11_restoring_needs_the_data_in_use_saved_and_backed_up_first() {
        let base =
            std::env::temp_dir().join(format!("ohmemojang-r11-{}-{}", std::process::id(), line!()));
        let _ = std::fs::remove_dir_all(&base);
        let (dir, source) = (base.join("data"), base.join("source"));
        drop(saving_in(&source, "백업의 메모"));
        let mut app = saving_in(&dir, "지금 메모");
        // The data in use cannot be backed up: nothing is restored.
        let _ = std::fs::remove_dir_all(dir.join("backups"));
        std::fs::write(dir.join("backups"), b"").unwrap();
        let told = app.restore_backup_file(&dir, &source.join(DB));
        assert!(told.contains("백업하지 못해 복원하지 않았어요"), "{told}");
        assert_eq!(app.data.notes[0].title, "지금 메모");
        // A file that does not read: nothing saved, backed up or restored.
        let told = app.restore_backup_file(&dir, &base.join("없는.db"));
        assert!(told.starts_with("복원하지 못했어요"), "{told}");
        // With the backup made first, it restores and says so.
        std::fs::remove_file(dir.join("backups")).unwrap();
        let told = app.restore_backup_file(&dir, &source.join(DB));
        assert!(told.starts_with("복원했어요"), "{told}");
        assert_eq!(app.data.notes[0].title, "백업의 메모");
        let kept: Vec<_> = std::fs::read_dir(dir.join("backups"))
            .unwrap()
            .flatten()
            .collect();
        assert_eq!(kept.len(), 1, "the data before, kept");
        let before = read_file(&kept[0].path().join(DB)).unwrap();
        assert_eq!(before.notes[0].title, "지금 메모");
        drop(app);
        let _ = std::fs::remove_dir_all(&base);
    }
}

#[cfg(test)]
mod cell_look_tests {
    use super::*;

    #[test]
    fn cell_look_is_saved_and_old_saves_without_it_still_load() {
        let old = r#"{"text":"가","format":[false,false,false,false],"col_span":1,"row_span":1,"covered":false}"#;
        let rec: CellRec = serde_json::from_str(old).unwrap();
        assert_eq!((rec.fill, rec.text_color, rec.align), (None, None, 0));
        let new = CellRec {
            fill: Some([1, 2, 3]),
            text_color: Some([4, 5, 6]),
            align: 2,
            ..rec
        };
        let back: CellRec = serde_json::from_str(&serde_json::to_string(&new).unwrap()).unwrap();
        assert!(back == new);
    }
}
