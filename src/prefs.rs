//! Settings kept between runs: the start screen, hidden menus and the
//! calendar options. Stored as `key=value` lines in the user's settings
//! folder (`%APPDATA%\OhMemoJang\settings.txt` on Windows).
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(default)]
pub struct MainWidths {
    /// The calendar of 내 작업실, with the day's list below and beside it.
    /// 0: what the memo list leaves.
    pub work_calendar: [f32; 2],
    pub calendar_detail: [f32; 2],
    pub agenda_preview: [f32; 2],
    pub memo_preview: f32,
    pub project_preview: f32,
    pub memo_columns: [f32; crate::catalog::COLUMN_COUNT],
    pub wiki_tree: f32,
    pub wiki_detail: f32,
    /// The folder tree's share of the height above the unfiled memos (0–1).
    /// 0: the usual one.
    pub wiki_shelf: f32,
    /// Panes of the development project and folder views.
    pub catalog: CatalogPanes,
}

impl Default for MainWidths {
    fn default() -> Self {
        Self {
            work_calendar: [0.; 2],
            calendar_detail: [0.; 2],
            agenda_preview: [380.; 2],
            memo_preview: 0.,
            project_preview: 0.,
            memo_columns: [0.; crate::catalog::COLUMN_COUNT],
            wiki_tree: 0.,
            wiki_detail: 0.,
            wiki_shelf: 0.,
            catalog: CatalogPanes::default(),
        }
    }
}

/// Pane sizes of the development project and folder views on this PC, by
/// view (`[project, folder]`). `0.` is the default; every value is checked
/// again when drawn (`sanitized`).
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(default)]
pub struct CatalogPanes {
    /// Two panes: the tree's width.
    pub tree: [f32; 2],
    /// Three panes: the group tree's and the memo list's widths.
    pub groups: [f32; 2],
    pub list: [f32; 2],
    /// Folder view, two panes: the folder tree's share of the height above
    /// the unfiled memos (0–1).
    pub folder_share: f32,
    /// Project cards (M5-5): the cards' width beside the preview.
    pub cards: f32,
}

impl CatalogPanes {
    /// Finite sizes in range; anything else is the default.
    pub fn sanitized(self) -> Self {
        let width = |w: f32| {
            if w.is_finite() && (0. ..=4000.).contains(&w) {
                w
            } else {
                0.
            }
        };
        Self {
            tree: self.tree.map(width),
            groups: self.groups.map(width),
            list: self.list.map(width),
            folder_share: if self.folder_share.is_finite()
                && (0. ..=1.).contains(&self.folder_share)
            {
                self.folder_share
            } else {
                0.
            },
            cards: width(self.cards),
        }
    }
}

/// The room inside the sidebar in which all its names can be read.
pub const SIDEBAR_LABELS: f32 = 160.;
/// The sidebar's left and right padding together.
pub const SIDEBAR_PADDING: f32 = 24.;
/// Its width with icons only, and the most it can have.
pub const SIDEBAR_ICONS: f32 = 34. + SIDEBAR_PADDING;
pub const SIDEBAR_MAX: f32 = 360.;
/// The width it starts with when `width` was saved: it rests with its names
/// or with its icons, never in between.
fn sidebar_fits(width: f32) -> f32 {
    if width < SIDEBAR_LABELS + SIDEBAR_PADDING {
        SIDEBAR_ICONS
    } else {
        width.min(SIDEBAR_MAX)
    }
}
/// The width the sidebar starts with: the narrowest that keeps the labels
/// (2pt spare against rounding to pixels).
pub const SIDEBAR_START: f32 = SIDEBAR_LABELS + SIDEBAR_PADDING + 2.;
// The start width shows the labels, not the icon-only sidebar.
const _: () = assert!(SIDEBAR_START - SIDEBAR_PADDING >= SIDEBAR_LABELS);

#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    pub sidebar_width: f32,
    /// Its width with names, while it shows only icons.
    pub sidebar_wide: f32,
    pub main_widths: MainWidths,
    pub drop_schedule_choice: bool,
    pub completion_effect: bool,
    pub completion_length: usize,
    pub close_completed_sticker: bool,
    pub rearrange_completed_stickers: bool,

    /// Page shown when the app starts (a page index of the main menu).
    pub start_page: usize,
    /// Menu pages hidden from the sidebar (never page 0, 내 작업실).
    pub hidden_pages: BTreeSet<usize>,
    /// Calendar window theme: 0 follows the app, 1.. picks a theme.
    pub cal_theme: usize,
    /// Text size of memos inside the calendar grid.
    pub cal_font: f32,
    pub cal_hide_done: bool,
    pub cal_strike: bool,
    /// 0: month, 1: one week, 2: two weeks.
    pub cal_weeks: usize,
    /// Data folder chosen in settings (empty: the default folder).
    pub data_path: String,
    /// The usage guide was shown on the first run.
    pub first_run_done: bool,
    /// The "still running in the tray" notice was shown once.
    pub tray_hint_done: bool,
    /// The main window's calendar shows the selected day's schedule beside the
    /// grid, not below it: in 내 작업실 and in the 캘린더 page.
    pub cal_side_work: bool,
    pub cal_side_page: bool,
    /// A copied table is pasted as tab separated text, not as a table.
    pub paste_table_text: bool,
    /// Where the main window was last (`None`: never moved, maximized).
    pub main_place: Option<crate::win_style::Placement>,
    /// The standing calendar can be worked on, with the features chosen below.
    pub stand_input: bool,
    pub stand_new_memo: bool,
    pub stand_range: bool,
    pub stand_drop: bool,
    pub stand_band: bool,
    pub stand_move: bool,
    pub sticker_reopen_position: usize,
    pub keep_stickers_on_desktop: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            sidebar_width: SIDEBAR_START,
            sidebar_wide: SIDEBAR_START,
            main_widths: MainWidths::default(),
            drop_schedule_choice: false,
            completion_effect: true,
            completion_length: 1,
            close_completed_sticker: true,
            rearrange_completed_stickers: false,
            start_page: 0,
            hidden_pages: BTreeSet::new(),
            cal_theme: 0,
            cal_font: 11.5,
            cal_hide_done: false,
            cal_strike: true,
            cal_weeks: 0,
            data_path: String::new(),
            first_run_done: false,
            tray_hint_done: false,
            cal_side_work: false,
            cal_side_page: false,
            paste_table_text: false,
            main_place: None,
            stand_input: true,
            stand_new_memo: true,
            stand_range: true,
            stand_drop: true,
            stand_band: true,
            stand_move: true,
            sticker_reopen_position: 0,
            keep_stickers_on_desktop: true,
        }
    }
}

impl Prefs {
    pub fn to_text(&self) -> String {
        let hidden: Vec<String> = self.hidden_pages.iter().map(|p| p.to_string()).collect();
        format!(
            "sidebar_width={}\nsidebar_wide={}\nsidebar_v2=true\ndrop_schedule_choice={}\ncompletion_effect={}\ncompletion_length={}\nclose_completed_sticker={}\nrearrange_completed_stickers={}\nstart_page={}\nhidden_pages={}\ncal_theme={}\ncal_font={}\ncal_hide_done={}\ncal_strike={}\ncal_weeks={}\ndata_path={}\nfirst_run_done={}\ntray_hint_done={}\ncal_side_work={}\ncal_side_page={}\npaste_table_text={}\nmain_place={}\nstand_edit={}\nstand_new_memo={}\nstand_range={}\nstand_drop={}\nstand_band={}\nstand_move={}\nsticker_reopen_position={}\nkeep_stickers_on_desktop={}\nmain_widths={}\n",
            self.sidebar_width,
            self.sidebar_wide,
            self.drop_schedule_choice,
            self.completion_effect,
            self.completion_length,
            self.close_completed_sticker,
            self.rearrange_completed_stickers,
            self.start_page,
            hidden.join(","),
            self.cal_theme,
            self.cal_font,
            self.cal_hide_done,
            self.cal_strike,
            self.cal_weeks,
            self.data_path.replace('\n', " "),
            self.first_run_done,
            self.tray_hint_done,
            self.cal_side_work,
            self.cal_side_page,
            self.paste_table_text,
            self.main_place.map(|p| p.to_text()).unwrap_or_default(),
            self.stand_input,
            self.stand_new_memo,
            self.stand_range,
            self.stand_drop,
            self.stand_band,
            self.stand_move,
            self.sticker_reopen_position,
            self.keep_stickers_on_desktop,
            serde_json::to_string(&self.main_widths).unwrap_or_default(),
        )
    }
    /// Unknown keys and bad values fall back to the defaults. A sidebar
    /// width saved before `sidebar_v2` (when the sidebar started at 236pt)
    /// starts at most at `SIDEBAR_START`; a narrower one is kept.
    pub fn from_text(text: &str) -> Self {
        let mut p = Self::default();
        let mut sidebar_v2 = false;
        let mut before_3 = true;
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            match key.trim() {
                "sidebar_width" => {
                    p.sidebar_width = sidebar_fits(value.parse().unwrap_or(p.sidebar_width))
                }
                "sidebar_wide" => {
                    let wide = value.parse().unwrap_or(p.sidebar_wide);
                    if (SIDEBAR_START..=SIDEBAR_MAX).contains(&wide) {
                        p.sidebar_wide = wide;
                    }
                }
                "sidebar_v2" => sidebar_v2 = value == "true",
                "main_widths" => {
                    if let Ok(widths) = serde_json::from_str(value) {
                        p.main_widths = widths;
                    }
                }
                "drop_schedule_choice" => p.drop_schedule_choice = value == "true",
                "completion_length" => {
                    p.completion_length = value.parse().ok().filter(|&v| v <= 2).unwrap_or(1)
                }
                "completion_effect" => p.completion_effect = value == "true",
                "close_completed_sticker" => p.close_completed_sticker = value == "true",
                "rearrange_completed_stickers" => p.rearrange_completed_stickers = value == "true",
                "start_page" => p.start_page = value.parse().unwrap_or(p.start_page),
                "hidden_pages" => {
                    p.hidden_pages = value
                        .split(',')
                        .filter_map(|v| v.trim().parse().ok())
                        .filter(|&v| v != 0)
                        .collect()
                }
                "cal_theme" => p.cal_theme = value.parse().unwrap_or(p.cal_theme),
                "cal_font" => p.cal_font = value.parse().unwrap_or(p.cal_font).clamp(9., 18.),
                "cal_hide_done" => p.cal_hide_done = value == "true",
                "cal_strike" => p.cal_strike = value == "true",
                "cal_weeks" => p.cal_weeks = value.parse().unwrap_or(p.cal_weeks).min(2),
                "data_path" => p.data_path = value.to_owned(),
                "first_run_done" => p.first_run_done = value == "true",
                "tray_hint_done" => p.tray_hint_done = value == "true",
                "cal_side_work" => p.cal_side_work = value == "true",
                "cal_side_page" => p.cal_side_page = value == "true",
                "paste_table_text" => p.paste_table_text = value == "true",
                "main_place" => p.main_place = crate::win_style::Placement::from_text(value),
                // before 3.0 `stand_input` (off unless chosen) meant that the
                // calendar was lifted above the icons, which it always is now.
                "stand_edit" => {
                    p.stand_input = value == "true";
                    before_3 = false;
                }
                "stand_new_memo" => p.stand_new_memo = value == "true",
                "stand_range" => p.stand_range = value == "true",
                "stand_drop" => p.stand_drop = value == "true",
                "stand_band" => p.stand_band = value == "true",
                "stand_move" => p.stand_move = value == "true",
                "keep_stickers_on_desktop" => p.keep_stickers_on_desktop = value == "true",
                "sticker_reopen_position" => {
                    p.sticker_reopen_position = value.parse::<usize>().unwrap_or(0).min(3)
                }
                _ => {}
            }
        }
        if !sidebar_v2 {
            p.sidebar_width = p.sidebar_width.min(SIDEBAR_START);
        }
        // Today's and the next to-dos had a menu entry each: the one for both
        // is hidden only if both were.
        if before_3 && !p.hidden_pages.contains(&3) {
            p.hidden_pages.remove(&2);
        }
        p
    }
    fn path() -> Option<PathBuf> {
        // Tests must never read or overwrite the user's real settings.
        if cfg!(test) {
            return None;
        }
        let base = std::env::var_os("APPDATA")
            .map(|d| PathBuf::from(d).join("OhMemoJang"))
            .or_else(|| {
                std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config/ohmemojang"))
            })?;
        Some(base.join("settings.txt"))
    }
    pub fn load() -> Self {
        Self::path()
            .and_then(|p| read_kept(&p))
            .map(|t| Self::from_text(&t))
            .unwrap_or_default()
    }
    /// Returns whether it was written.
    pub fn save(&self) -> bool {
        Self::path().is_none_or(|path| write_kept(&path, &self.to_text()).is_ok())
    }
}

/// The version before the last one, beside the settings file.
fn before(path: &Path) -> PathBuf {
    path.with_extension("bak")
}
/// The settings file, or the version before it when it is damaged. It names
/// the data folder: taken for empty, all memos would seem to be gone.
fn read_kept(path: &Path) -> Option<String> {
    let fine = |t: &String| t.contains('=') && !t.contains('\0');
    for _ in 0..10 {
        match std::fs::read_to_string(path) {
            Ok(t) if fine(&t) => return Some(t),
            // A virus scanner may hold it for a moment.
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {}
            Err(e) if e.raw_os_error() == Some(32) => {}
            _ => break,
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    std::fs::read_to_string(before(path)).ok().filter(fine)
}
/// Replaces the file as a whole, so that a crash never leaves half of it.
fn write_kept(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    let mut file = std::fs::File::create(&tmp)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    drop(file);
    // The last good version stays beside it.
    if std::fs::read_to_string(path).is_ok_and(|t| t.contains('=') && !t.contains('\0')) {
        let _ = std::fs::copy(path, before(path));
    }
    crate::storage::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_survive_a_round_trip_and_bad_lines_fall_back() {
        assert!(Prefs::from_text("close_completed_sticker=true\n").completion_effect);
        for prefs in ["", "completion_length=-1", "completion_length=3"] {
            assert_eq!(Prefs::from_text(prefs).completion_length, 1);
        }
        let p = Prefs {
            completion_effect: false,
            completion_length: 2,
            start_page: 5,
            hidden_pages: BTreeSet::from([4, 6]),
            cal_theme: 2,
            cal_font: 13.,
            cal_hide_done: true,
            cal_strike: false,
            cal_weeks: 2,
            data_path: "D:\\메모".into(),
            first_run_done: true,
            tray_hint_done: true,
            cal_side_work: false,
            cal_side_page: true,
            ..Prefs::default()
        };
        assert_eq!(Prefs::from_text(&p.to_text()), p);
        let q = Prefs::from_text("start_page=x\nhidden_pages=0,3\ncal_font=99\nnoise");
        assert_eq!(q.start_page, 0);
        assert_eq!(q.hidden_pages, BTreeSet::from([3]));
        assert_eq!(q.cal_font, 18.);
    }

    #[test]
    fn the_one_entry_for_todos_is_hidden_only_if_both_of_before_were() {
        let hidden = |text: &str| Prefs::from_text(text).hidden_pages;
        assert_eq!(hidden("hidden_pages=2,5"), BTreeSet::from([5]));
        assert_eq!(hidden("hidden_pages=2,3"), BTreeSet::from([2, 3]));
        assert_eq!(hidden("hidden_pages=3"), BTreeSet::from([3]));
        // Chosen in 3.0 itself.
        let mut p = Prefs::default();
        p.hidden_pages.insert(2);
        assert_eq!(hidden(&p.to_text()), BTreeSet::from([2]));
    }

    #[test]
    fn a_damaged_settings_file_falls_back_to_the_one_before() {
        let dir = std::env::temp_dir().join(format!("ohmemojang-prefs-{}", std::process::id()));
        let path = dir.join("settings.txt");
        write_kept(&path, "data_path=D:\\하나\n").unwrap();
        write_kept(&path, "data_path=D:\\둘\n").unwrap();
        assert_eq!(read_kept(&path).unwrap(), "data_path=D:\\둘\n");
        // What a blue screen leaves behind.
        for damaged in ["", "\0\0\0\0"] {
            std::fs::write(&path, damaged).unwrap();
            assert_eq!(read_kept(&path).unwrap(), "data_path=D:\\하나\n");
        }
        // The damaged one never replaces the good one.
        write_kept(&path, "data_path=D:\\셋\n").unwrap();
        std::fs::write(&path, "").unwrap();
        assert_eq!(read_kept(&path).unwrap(), "data_path=D:\\하나\n");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_sidebar_starts_as_narrow_as_its_labels_allow() {
        assert_eq!(Prefs::default().sidebar_width, SIDEBAR_START);
        // Saved by an older version (it started at 236pt): narrowed once.
        assert_eq!(
            Prefs::from_text("sidebar_width=236").sidebar_width,
            SIDEBAR_START
        );
        assert_eq!(
            Prefs::from_text("sidebar_width=213").sidebar_width,
            SIDEBAR_START
        );
        // An icon-only sidebar is as wide as its icons, whatever it was.
        for old in ["64", "100", "180"] {
            let p = Prefs::from_text(&format!("sidebar_width={old}\nsidebar_v2=true"));
            assert_eq!(p.sidebar_width, SIDEBAR_ICONS);
        }
        // Widened since: kept.
        let wide = Prefs {
            sidebar_width: 300.,
            ..Prefs::default()
        };
        assert_eq!(Prefs::from_text(&wide.to_text()).sidebar_width, 300.);
    }
}
