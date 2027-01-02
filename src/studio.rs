pub(crate) mod edge;
mod find;
mod menu;
mod reward;
mod tab_drag;
use crate::icons::{icon_button, Icon};
use crate::*;
use egui::{Pos2, Rect, Sense};
pub(crate) use find::Find;
pub(crate) use menu::menu_window;
use menu::{open_menu, toggle_menu, Menu, MenuKind};
use std::collections::BTreeMap;

/// The color of the "중요 메모" star shown before titles.
pub const STAR: Color32 = Color32::from_rgb(236, 168, 32);
/// The smallest sticker: its top bar still shows whole (its buttons with a
/// little blank space to drag it by).
pub const STICKER_MIN: Vec2 = Vec2::new(290., 220.);
/// Width of the title line a memo folds to (step 1) unless set otherwise,
/// and the range it can be set in.
pub const TITLE_WIDTH: f32 = 360.;
pub const TITLE_MIN: f32 = 160.;
pub const TITLE_MAX: f32 = 1600.;
/// Size of the color box a memo folds to (step 2) unless set otherwise, and
/// the range it can be set in.
pub const SWATCH_SIZE: f32 = 48.;
pub const SWATCH_MIN: f32 = 16.;
pub const SWATCH_MAX: f32 = 640.;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Editor,
    Title,
    Swatch,
    Sticker,
}
pub struct Window {
    reward: Option<reward::Reward>,
    dock: Option<edge::Dock>,
    // A hover expands the view, without changing the saved fold state.
    edge_preview: Option<(Mode, bool)>,
    edge_busy: bool,
    stay: edge::Stay,
    pub mode: Mode,
    pub sticker_preferred: bool,
    pub open: bool,
    pub occurrence: Option<NaiveDate>,
    pub schedule_start: Option<NaiveDate>,
    full_size: Vec2,
    title_width: f32,
    skip_title: bool,
    /// Folding stops at the title line (the setting "컬러박스 생략").
    skip_swatch: bool,
    /// The title line width a fold into step 1 starts with (the setting).
    title_default: f32,
    /// The color box size a fold into step 2 starts with (the setting).
    swatch_default: Vec2,
    pub sticker_size: Vec2,
    swatch_size: Vec2,
    applied: Option<(Mode, bool)>,
    focus: bool,
    /// An explicitly opened memo can cover its topmost source until focus moves.
    above_source: bool,
    center: bool,
    tutorial_center: Option<Vec2>,
    reopening: bool,
    help: bool,
    native: crate::native_window::State,
    /// Where the window goes the next time it is drawn. All places are in
    /// pixels of the whole desktop, all sizes in points.
    pub(crate) place: Option<Pos2>,
    /// A folded memo that had to move to be seen whole when it was opened:
    /// where it was, and where it went.
    home: Option<(Pos2, Pos2)>,
    /// Whether the window was made with a button in the taskbar.
    in_taskbar: bool,
    shown_in_taskbar: Option<bool>,
    swatch_drag: Option<(Vec2, Pos2, Vec2)>,
    drag_opacity: bool,
    menu: Option<Menu>,
    /// The bar for finding text in this memo, while it is open.
    find: Option<Find>,
    /// The menu that a press on this window has just closed, and when.
    menu_closed: Option<(MenuKind, f64)>,
    /// Where the window was last seen on screen, for reopening it there.
    pub(crate) last_pos: Option<Pos2>,
    /// `place` is where a closed window was last seen: kept on that
    /// monitor's work area, since it may come back larger (as the editor).
    fit_place: bool,
    /// The native window, once drawn.
    hwnd: Option<isize>,
    /// A new memo in the editor window: its title takes the keyboard.
    pub write_title: bool,
    /// When the window was last built in full, and `lists::CHANGES` then.
    drawn_at: f64,
    drawn_changes: u64,
}
/// A window resting (see [`may_rest`]) is built in full again at least this
/// often, and once more this long after the last rest.
pub(crate) const REST_MAX: f64 = 0.25;
/// The same while another window is held by its border or bar.
const HELD_MAX: f64 = 10.;
/// The main window behind a memo window rests only while the pointer is at
/// least this far (points) inside that memo window: leaving it, the pointer
/// meets a main window that was built for it.
const MAIN_REST_INSET: f32 = 24.;
/// The pointer this close to a window (points) keeps it built every frame:
/// a window it enters has its widgets laid out, so the first click counts.
const REST_NEAR: f32 = 160.;
/// What decides whether a window may skip building its contents this
/// frame and keep showing the last one.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Quiet {
    /// Input, focus or the pointer in this window, or a menu, dialog,
    /// drag or window command of its own under way.
    pub busy: bool,
    pub pointer_near: bool,
    /// A window is held by its border or its bar, this one or another: that
    /// one alone is drawn at every step, or it falls behind the hand.
    pub held: Held,
    /// Data changed by input since the window was last built.
    pub changed: bool,
    pub since_drawn: f64,
}
/// Pointer moves over one window make every window run a frame (they share
/// one). A window none of that concerns keeps its last picture, so moving
/// the mouse costs about what one window costs, not all of them.
pub(crate) fn may_rest(q: Quiet) -> bool {
    let (near, longest) = match q.held {
        Held::This => return false,
        Held::Other => (false, HELD_MAX),
        Held::None => (q.pointer_near, REST_MAX),
    };
    !q.busy && !near && !q.changed && (0. ..longest).contains(&q.since_drawn)
}
/// Which window of the program is moved or sized by the user just now, seen
/// from one of them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Held {
    #[default]
    None,
    This,
    Other,
}
impl Held {
    fn of(ctx: &egui::Context) -> Self {
        match crate::win_style::held() {
            None => Self::None,
            held if held == crate::win_style::hwnd(ctx) => Self::This,
            Some(_) => Self::Other,
        }
    }
}
/// The pointer is over the window `ctx` draws, or not far from it.
fn pointer_near(ctx: &egui::Context) -> bool {
    let rect = ctx.input(|v| v.viewport().outer_rect);
    match (crate::system::cursor_pos(), rect) {
        (Some((x, y)), Some(rect)) => {
            let p = Pos2::new(x as f32, y as f32) / ctx.pixels_per_point().max(0.5);
            rect.expand(REST_NEAR).contains(p)
        }
        // Not known: never rest.
        _ => true,
    }
}
/// An area floats over the window (egui's own background layer, there in
/// every frame, aside).
fn floating_area_shown(ctx: &egui::Context) -> bool {
    ctx.memory(|m| {
        m.areas()
            .visible_layer_ids()
            .iter()
            .any(|l| *l != egui::LayerId::background())
    })
}
/// Desktop arrangement requested from a sticker's context menu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Layout {
    Right,
    Left,
    Cascade,
}
#[derive(Clone, Debug)]
pub struct Arrange {
    pub preserve_sticker_order: bool,
    pub layout: Layout,
    pub fold: Option<Mode>,
    pub screen: edge::Screen,
    /// Unfinished memos of earlier days that were not opened (the daily memos).
    pub left_out: usize,
}
impl Window {
    pub(crate) fn new(mode: Mode) -> Self {
        Self {
            mode,
            reward: None,
            dock: None,
            edge_preview: None,
            edge_busy: false,
            stay: Default::default(),
            sticker_preferred: mode == Mode::Sticker,
            open: true,
            occurrence: None,
            schedule_start: None,
            full_size: Vec2::new(620., 720.),
            title_width: 360.,
            skip_title: false,
            skip_swatch: false,
            swatch_default: Vec2::splat(SWATCH_SIZE),
            title_default: TITLE_WIDTH,
            sticker_size: Vec2::splat(360.),
            swatch_size: Vec2::splat(48.),
            applied: None,
            focus: true,
            above_source: false,
            center: true,
            tutorial_center: None,
            reopening: false,
            help: false,
            native: Default::default(),
            place: None,
            home: None,
            in_taskbar: false,
            shown_in_taskbar: None,
            swatch_drag: None,
            drag_opacity: false,
            menu: None,
            find: None,
            menu_closed: None,
            last_pos: None,
            fit_place: false,
            hwnd: None,
            write_title: false,
            drawn_at: f64::NEG_INFINITY,
            drawn_changes: 0,
        }
    }
    /// What is needed to reopen this window after a restart.
    pub fn session(&self, note: usize) -> crate::storage::SessionRec {
        let (mode, preferred) = self
            .edge_preview
            .unwrap_or((self.mode, self.sticker_preferred));
        let restore = self.dock.as_ref().and_then(|d| d.restore);
        crate::storage::SessionRec {
            note,
            dock: self.dock.clone().filter(|_| self.open),
            mode: match mode {
                Mode::Editor => 0,
                Mode::Title => 1,
                Mode::Swatch => 2,
                Mode::Sticker => 3,
            },
            sticker_preferred: preferred,
            pos: None,
            px: restore
                .map(|[x, y]| [x as f32, y as f32])
                .or_else(|| self.last_pos.map(|p| [p.x, p.y])),
            full_size: self.full_size.into(),
            sticker_size: self.sticker_size.into(),
            title_width: self.title_width,
            swatch_size: self.swatch_size.into(),
            closed: !self.open,
        }
    }
    pub(crate) fn center_for_tutorial(&mut self, offset: Vec2) {
        self.tutorial_center = Some(offset);
        self.center = true;
        self.place = None;
        self.fit_place = false;
        self.reopening = false;
    }

    /// Shows a closed window again just as it was (its memo was deleted, and
    /// that is taken back).
    pub(crate) fn bring_back(&mut self) {
        self.open = true;
        self.applied = None;
        self.native.cancel();
        self.place = self.place.or(self.last_pos);
        if self.place.is_some() {
            self.center = false;
        }
        self.focus = true;
    }

    /// Whether the window has been somewhere on screen (reopening puts it
    /// back there).
    pub fn has_place(&self) -> bool {
        self.place.or(self.last_pos).is_some()
    }
    /// A window reopened where it was, without taking focus.
    pub fn from_session(r: &crate::storage::SessionRec) -> Self {
        let mode = match r.mode {
            1 => Mode::Title,
            2 => Mode::Swatch,
            3 => Mode::Sticker,
            _ => Mode::Editor,
        };
        let mut w = Self::new(mode);
        w.dock = r
            .dock
            .clone()
            .filter(|d| !r.closed && !d.monitor.is_empty());
        w.sticker_preferred = r.sticker_preferred;
        let size =
            |s: [f32; 2], min: Vec2| (s[0] > 0. && s[1] > 0.).then(|| Vec2::from(s).max(min));
        if let Some(s) = size(r.full_size, Vec2::new(480., 480.)) {
            w.full_size = s;
        }
        if let Some(s) = size(r.sticker_size, STICKER_MIN) {
            w.sticker_size = s;
        }
        if r.title_width > 0. {
            w.title_width = r.title_width.max(160.);
        }
        if let Some(s) = size(r.swatch_size, Vec2::splat(16.)) {
            w.swatch_size = s;
        }
        w.focus = false;
        // Places saved before 3.0 are in points of the monitor they were on,
        // which is not known any more: taken for the main monitor's.
        let old = r.pos.map(|p| p.map(|v| v * edge::main_scale()));
        if let Some(p) = r.px.or(old) {
            w.center = false;
            w.place = Some(Pos2::new(p[0], p[1]));
            w.last_pos = w.place;
        }
        w
    }
    fn reconcile(&mut self, n: &Note) {
        if let (Some(old), Some(new), Some(d)) = (self.schedule_start, n.date, self.occurrence) {
            if old != new {
                self.occurrence = Some(d + (new - old));
            }
        }
        self.schedule_start = n.date;
        if !n.per_day() {
            self.occurrence = None;
        } else if n.repeat.is_none() {
            if let (Some(d), Some(start)) = (self.occurrence, n.date) {
                let end = start + chrono::Duration::days(n.duration.max(1) as i64 - 1);
                self.occurrence = Some(d.clamp(start, end));
            }
        }
    }
    pub fn fold(&mut self) {
        self.mode = match self.mode {
            Mode::Editor | Mode::Sticker if self.skip_title => self.fold_to_swatch(),
            Mode::Editor | Mode::Sticker => {
                // Folded into the title line, at the width set for it.
                self.title_width = self.title_default;
                Mode::Title
            }
            // No color box: the title line opens up again.
            Mode::Title if self.skip_swatch => self.unfolded(),
            Mode::Title => self.fold_to_swatch(),
            Mode::Swatch => self.unfolded(),
        };
    }
    /// Folded into the color box, at the size set for it.
    fn fold_to_swatch(&mut self) -> Mode {
        self.swatch_size = self.swatch_default;
        Mode::Swatch
    }
    fn unfolded(&self) -> Mode {
        if self.sticker_preferred {
            Mode::Sticker
        } else {
            Mode::Editor
        }
    }
    pub fn sticker(&mut self) {
        self.sticker_preferred = true;
        self.mode = Mode::Sticker;
    }
    pub fn edit(&mut self) {
        self.mode = Mode::Editor;
    }
    fn outer_size(&self, locked: bool) -> Vec2 {
        if locked {
            Vec2::splat(64.)
        } else {
            self.size()
        }
    }
    fn size(&self) -> Vec2 {
        match self.mode {
            Mode::Editor => self.full_size,
            Mode::Title => Vec2::new(self.title_width, 44.),
            Mode::Swatch => self.swatch_size,
            Mode::Sticker => self.sticker_size,
        }
    }
}
/// A sticker being carried over a calendar: dropped on a date it takes that
/// date, then it goes back where it was.
pub struct StickerDrag {
    pub shift: bool,
    pub note: usize,
    /// Where the window was (outer position, points) and what it showed.
    pub origin: Pos2,
    pub mode: Mode,
    /// Return the window to `origin`/`mode` wherever it is let go (a sticker
    /// pulled out by its calendar icon only borrowed the title-only look).
    pub always_restore: bool,
    pub started: f64,
    pub saw_down: bool,
    pub(crate) carry: Option<CarriedSticker>,
}

pub(crate) struct CarriedSticker {
    hwnd: isize,
    /// Where on the sticker it is held, in points.
    grab: Vec2,
    pub(crate) pointer: Option<Pos2>,
    pub(crate) preview: Option<crate::dragging::ScheduleHit>,
    filing: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum FileIn {
    Project(usize),
    Folder(Option<usize>),
}

struct FilingRow {
    target: FileIn,
    area: Rect,
    origin: Pos2,
}

impl CarriedSticker {
    /// Moves the window along with the pointer, held where it was taken. A
    /// folded one is drawn to other folded ones it comes near.
    fn follow(&self, pointer: Pos2, zoom: f32) {
        let scale = crate::win_style::scale_of(self.hwnd) * zoom;
        let at = pointer - self.grab * scale;
        let at = crate::magnet::pull(self.hwnd, at);
        crate::win_style::move_carried_sticker(self.hwnd, at);
    }
}

#[derive(Default)]
pub struct Studio {
    next_reward: usize,
    pending_completion_layout: bool,
    filing_rows: Vec<FilingRow>,
    tab_drag: tab_drag::Runtime,
    pub(crate) folders_open: bool,
    pub(crate) folders_made: edge::Made,
    pub(crate) edge: edge::Runtime,
    raw_date_drop: Option<(usize, f64)>,
    pub windows: BTreeMap<usize, Window>,
    /// The memo whose window is being built: it is not in `windows` then.
    pub(crate) building: Option<usize>,
    pub help: bool,
    pub drag: Option<StickerDrag>,
    /// When the main window was last built in full, and `lists::CHANGES` then.
    pub(crate) main_drawn: Option<(f64, u64)>,
    pub(crate) main_focused: bool,
    stack_below_main: Option<isize>,
    #[cfg(windows)]
    desktop_watch: Option<crate::win_style::ForegroundWatch>,
    #[cfg(windows)]
    desktop_entered: Option<f64>,
    #[cfg(windows)]
    desktop_stickers: Vec<isize>,
    #[cfg(windows)]
    desktop_promoted: Vec<isize>,
    /// The "글꼴" dialog of a memo window.
    pub font_dialog: Option<FontDialog>,
}
/// The "글꼴" dialog, opened from a memo window's right-click menus.
pub struct FontDialog {
    pub note: usize,
    pub choice: crate::composer::FontChoice,
    /// What the preview shows (the selected text, or a sample).
    pub sample: String,
}
impl Studio {
    /// The memos with a window on the screen, in order. Closed ones are kept
    /// too, to know where they were.
    #[cfg_attr(not(feature = "catalog-revamp"), allow(dead_code))]
    pub fn open_windows(&self) -> Vec<usize> {
        let windows = self.windows.iter();
        windows.filter(|(_, w)| w.open).map(|(&i, _)| i).collect()
    }
    pub fn open(&mut self, i: usize, occurrence: Option<NaiveDate>) {
        let w = self.windows.entry(i).or_insert_with(|| {
            let mut w = Window::new(Mode::Editor);
            w.reopening = true;
            w
        });
        w.leave_edge(true);
        w.reward = None;
        if !w.open {
            w.reopening = true;
            w.applied = None;
            w.native.cancel();
            // Back where it was last seen, wherever the user had dragged it:
            // only a memo never shown takes a new-memo place (right-aligned
            // when that is on).
            if w.place.is_none() {
                w.place = w.last_pos;
            }
            if w.place.is_some() {
                w.center = false;
                w.fit_place = true;
            }
        }
        w.open = true;
        w.mode = Mode::Editor;
        w.occurrence = occurrence;
        w.focus = true;
    }
}
/// Positions for windows of the given sizes, packed in columns from one edge
/// of `area` (or cascaded), keeping a small gap and margin.
pub fn plan(layout: Layout, area: Rect, sizes: &[Vec2]) -> Vec<Pos2> {
    let margin = 14.;
    let gap = 8.;
    if layout == Layout::Cascade {
        return sizes
            .iter()
            .enumerate()
            .map(|(k, size)| {
                // Every dozen begins a little to the right of the one before.
                let (step, group) = (30. * (k % 12) as f32, 44. * (k / 12) as f32);
                crate::native_window::fit_position(
                    area.min + Vec2::new(80. + step + group, 60. + step),
                    *size,
                    area,
                )
            })
            .collect();
    }
    let mut out = Vec::with_capacity(sizes.len());
    let right = layout == Layout::Right;
    let start = if right {
        area.right() - margin
    } else {
        area.left() + margin
    };
    let mut edge = start;
    let mut top = area.top() + margin;
    let mut y = top;
    let mut column = 0f32;
    // How often the monitor was full: the next ones lie over the first, each
    // time a little lower and further in, so every one can be seen and taken.
    let mut layer = 0f32;
    for size in sizes {
        if y + size.y > area.bottom() - margin && y > top {
            edge += if right { -(column + gap) } else { column + gap };
            y = top;
            column = 0.;
        }
        let fits = if right {
            edge - size.x >= area.left()
        } else {
            edge + size.x <= area.right()
        };
        if !fits && edge != start {
            layer += 1.;
            let aside = 28. * (layer % 8.);
            edge = if right { start - aside } else { start + aside };
            top = area.top() + margin + aside;
            y = top;
            column = 0.;
        }
        out.push(Pos2::new(if right { edge - size.x } else { edge }, y));
        y += size.y + gap;
        column = column.max(size.x);
    }
    out
}
/// Where a new window of `size` goes on the right edge of `area`: the
/// topmost spot in the rightmost column not covered by `others`, moving to the
/// next column to the left when a column is full.
pub fn right_slot(area: Rect, size: Vec2, others: &[Rect]) -> Pos2 {
    let margin = 14.;
    let gap = 8.;
    let mut x = area.right() - margin - size.x;
    while x >= area.left() + margin - 0.5 {
        let mut y = area.top() + margin;
        while y + size.y <= area.bottom() - margin + 0.5 {
            let at = Rect::from_min_size(Pos2::new(x, y), size);
            match others.iter().find(|o| o.shrink(1.).intersects(at)) {
                None => return at.min,
                Some(hit) => y = (hit.bottom() + gap).max(y + 1.),
            }
        }
        x -= size.x + gap;
    }
    // Everything is covered: stack down the right edge, shifted a little.
    let step = 30. * (others.len() % 8) as f32;
    Pos2::new(area.right() - margin - size.x, area.top() + margin + step)
}
impl App {
    /// The window for choosing the size of new stickers: a sticker-colored
    /// window to resize with the mouse. Closing it enters its size.
    pub fn size_probe_window(&mut self, ctx: &egui::Context) {
        if !self.desktop.size_probe {
            return;
        }
        let start = self.desktop.sticker_size;
        let builder = egui::ViewportBuilder::default()
            .with_title("새 스티커 메모 크기 설정")
            .with_inner_size(start)
            .with_min_inner_size(STICKER_MIN)
            .with_max_inner_size([900., 900.])
            .with_taskbar(false)
            .with_window_level(egui::WindowLevel::AlwaysOnTop);
        let fill = self.desktop.next_new_color();
        let mut closed = false;
        let mut seen = None;
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("size_probe"),
            builder,
            |ctx, _| {
                self.theme(ctx);
                if ctx.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape))
                {
                    closed = true;
                }
                seen = ctx.input(|i| i.viewport().inner_rect.map(|r| r.size()));
                egui::CentralPanel::default()
                    .frame(
                        egui::Frame::NONE
                            .fill(fill)
                            .inner_margin(egui::Margin::same(18)),
                    )
                    .show(ctx, |ui| {
                        ui.label(
                            RichText::new(
                                "창의 가장자리를 끌어 원하는 크기로 바꾼 뒤, 창을 닫으세요.",
                            )
                            .color(INK),
                        );
                        ui.add_space(6.);
                        ui.label(
                            RichText::new(
                                "닫으면 이 크기가 새 스티커 메모의 크기가 돼요 (Esc로도 닫혀요).",
                            )
                            .color(MUTED),
                        );
                        ui.add_space(14.);
                        if let Some(s) = seen {
                            ui.label(
                                RichText::new(format!(
                                    "너비 {} px  ×  높이 {} px",
                                    s.x.round(),
                                    s.y.round()
                                ))
                                .size(20.)
                                .strong()
                                .color(INK),
                            );
                        }
                    });
            },
        );
        if let Some(s) = seen {
            self.desktop.size_probe_last = Some(s);
        }
        if closed {
            self.desktop.size_probe = false;
            if let Some(s) = self.desktop.size_probe_last.take() {
                let size = Vec2::new(
                    s.x.round().clamp(STICKER_MIN.x, 900.),
                    s.y.round().clamp(220., 900.),
                );
                self.desktop.sticker_size = size;
                self.toast = format!("새 스티커 메모 크기를 {} × {}로 정했어요", size.x, size.y);
            }
        }
    }
    /// The window for choosing how wide a memo's title line is when folded
    /// once: a folded memo to stretch sideways. Closing it keeps its width.
    pub fn title_probe_window(&mut self, ctx: &egui::Context) {
        if !self.desktop.title_probe {
            return;
        }
        let builder = egui::ViewportBuilder::default()
            .with_title("1단 접기 크기 설정 · 너비를 바꾸고 닫으세요")
            .with_inner_size([self.desktop.title_width, 44.])
            .with_min_inner_size([TITLE_MIN, 44.])
            .with_max_inner_size([TITLE_MAX, 44.])
            .with_taskbar(false)
            .with_window_level(egui::WindowLevel::AlwaysOnTop);
        let fill = mix(self.desktop.next_new_color(), Color32::WHITE, 0.15);
        let mut closed = false;
        let mut seen = None;
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("title_probe"),
            builder,
            |ctx, _| {
                self.theme(ctx);
                if ctx.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape))
                {
                    closed = true;
                }
                seen = ctx.input(|i| i.viewport().inner_rect.map(|r| r.width()));
                egui::CentralPanel::default()
                    .frame(
                        egui::Frame::NONE
                            .fill(fill)
                            .inner_margin(egui::Margin::symmetric(6, 5)),
                    )
                    .show(ctx, |ui| {
                        ui.horizontal(|ui| {
                            // Looks like a folded memo: done circle, title.
                            let mut done = false;
                            crate::ui::round_check(ui, &mut done, None);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!(
                                        "제목줄 너비 {} px",
                                        seen.unwrap_or(self.desktop.title_width).round()
                                    ))
                                    .color(INK),
                                )
                                .truncate(),
                            );
                        });
                    });
            },
        );
        if let Some(width) = seen {
            self.desktop.title_probe_last = Some(width);
        }
        if closed {
            self.desktop.title_probe = false;
            if let Some(width) = self.desktop.title_probe_last.take() {
                self.desktop.title_width = width.round().clamp(TITLE_MIN, TITLE_MAX);
                self.toast = format!(
                    "1단 접기 제목줄 너비를 {} px로 정했어요",
                    self.desktop.title_width
                );
            }
        }
    }
    /// The window for setting the color box size: a box whose corner is
    /// dragged to the size wanted; closing the window keeps that size.
    pub fn swatch_probe_window(&mut self, ctx: &egui::Context) {
        if !self.desktop.swatch_probe {
            return;
        }
        let mut size = self
            .desktop
            .swatch_probe_last
            .unwrap_or(self.desktop.swatch_size);
        let fill = self.desktop.next_new_color();
        let mut open = true;
        let mut escape = false;
        crate::ui::dialog(
            ctx,
            "swatch_probe",
            "컬러박스 크기 설정",
            [460., 460.],
            true,
            &mut open,
            |ui| {
                escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
                ui.label("상자의 오른쪽 아래 모서리를 끌어 크기를 바꾼 뒤 창을 닫으세요.");
                crate::ui::caption(
                    ui,
                    "닫으면 이 크기가 2단 접기(색상 상자)의 크기가 돼요 (Esc로도 닫혀요).",
                );
                ui.horizontal(|ui| {
                    for (label, v) in [("너비", &mut size.x), ("높이", &mut size.y)] {
                        ui.label(label);
                        ui.add(
                            egui::DragValue::new(v)
                                .range(SWATCH_MIN..=SWATCH_MAX)
                                .speed(1.)
                                .fixed_decimals(0)
                                .suffix(" px"),
                        );
                    }
                });
                ui.add_space(8.);
                egui::ScrollArea::both()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(size + Vec2::splat(12.), Sense::hover());
                        let rect = Rect::from_min_size(rect.min, size);
                        ui.painter().rect_filled(rect, 6., fill);
                        let grip = Rect::from_center_size(rect.max, Vec2::splat(18.));
                        let r = ui
                            .interact(grip, ui.id().with("swatch_grip"), Sense::drag())
                            .on_hover_cursor(egui::CursorIcon::ResizeNwSe);
                        if r.dragged() {
                            size += r.drag_delta();
                        }
                        let ink =
                            INK.gamma_multiply(if r.hovered() || r.dragged() { 0.9 } else { 0.5 });
                        for k in [4., 8.] {
                            ui.painter().line_segment(
                                [rect.max - Vec2::new(k, 1.), rect.max - Vec2::new(1., k)],
                                egui::Stroke::new(1.5_f32, ink),
                            );
                        }
                    });
            },
        );
        let size = size
            .round()
            .clamp(Vec2::splat(SWATCH_MIN), Vec2::splat(SWATCH_MAX));
        self.desktop.swatch_probe_last = Some(size);
        if !open || escape {
            self.desktop.swatch_probe = false;
            if let Some(s) = self.desktop.swatch_probe_last.take() {
                self.desktop.swatch_size = s;
                self.toast = format!("색상 상자 크기를 {} × {} px로 정했어요", s.x, s.y);
            }
        }
    }
    pub fn finish_completed_stickers(&mut self, ctx: &egui::Context) {
        let completed = std::mem::take(&mut self.completed_stickers);
        if !self.prefs.close_completed_sticker {
            self.studio.pending_completion_layout = false;
            return;
        }
        let mut rearrange = std::mem::take(&mut self.studio.pending_completion_layout);
        for i in completed {
            if let Some(w) = self.studio.windows.get_mut(&i) {
                if w.open && w.reward.is_none() && matches!(w.mode, Mode::Sticker | Mode::Title) {
                    w.open = false;
                    ctx.send_viewport_cmd_to(viewport(i), egui::ViewportCommand::Close);
                    rearrange = true;
                }
            }
        }
        if rearrange && self.prefs.rearrange_completed_stickers {
            // Don't fold a second sticker in the middle of its celebration.
            if self
                .studio
                .windows
                .values()
                .any(|w| w.open && w.reward.is_some())
            {
                self.studio.pending_completion_layout = true;
                return;
            }
            self.arrange = self.arrange_screen(ctx).map(|screen| Arrange {
                left_out: 0,
                preserve_sticker_order: true,
                layout: Layout::Right,
                fold: Some(Mode::Title),
                screen,
            });
        }
    }
    /// Apply a pending desktop arrangement to every open sticker window.
    pub fn apply_arrangement(&mut self, ctx: &egui::Context) {
        let Some(a) = self.arrange.take() else {
            return;
        };
        let mut ids: Vec<_> = self
            .studio
            .windows
            .iter()
            .filter(|(&i, w)| {
                w.open
                    && w.dock.is_none()
                    && !self.data.notes[i].deleted
                    && self.visible(i)
                    && (!a.preserve_sticker_order || matches!(w.mode, Mode::Sticker | Mode::Title))
            })
            .map(|(&i, _)| i)
            .collect();
        if a.preserve_sticker_order {
            ids.sort_by(|a, b| {
                let position = |i: &usize| {
                    self.studio.windows[i]
                        .place
                        .or(self.studio.windows[i].last_pos)
                        .unwrap_or(Pos2::ZERO)
                };
                let a = position(a);
                let b = position(b);
                a.y.total_cmp(&b.y).then_with(|| b.x.total_cmp(&a.x))
            });
        }
        let mut sizes = vec![];
        for &i in &ids {
            let locked = self.data.notes[i].locked;
            let w = self.studio.windows.get_mut(&i).unwrap();
            match a.fold {
                Some(Mode::Title) if !locked => {
                    if w.mode != Mode::Title {
                        w.title_width = self.desktop.title_width;
                    }
                    w.mode = Mode::Title;
                }
                Some(Mode::Swatch) if w.mode != Mode::Swatch => {
                    w.swatch_size = self.desktop.swatch_size;
                    w.mode = Mode::Swatch
                }
                Some(Mode::Sticker) if !locked => {
                    w.mode = if w.sticker_preferred {
                        Mode::Sticker
                    } else {
                        Mode::Editor
                    }
                }
                _ => {}
            }
            if w.mode == Mode::Swatch && self.desktop.unpin_minimized {
                self.data.notes[i].topmost = false;
            }
            sizes.push(w.outer_size(locked));
        }
        let scale = a.screen.scale * ctx.zoom_factor();
        let area = a.screen.work / scale;
        for (i, p) in ids.iter().zip(plan(a.layout, area, &sizes)) {
            let w = self.studio.windows.get_mut(i).unwrap();
            w.place = Some(p * scale);
            w.home = None;
            w.center = false;
            w.stay.linger(ctx.input(|i| i.time));
        }
        self.toast = if a.left_out > 0 {
            format!(
                "지난 할 일이 {}개 더 있어요 · ‘할 일’에서 볼 수 있어요",
                a.left_out
            )
        } else {
            format!("스티커 {}개를 정렬했어요", ids.len())
        };
    }
    /// Where stickers are arranged: the monitor chosen in the settings, or
    /// the one the user is working on.
    pub(crate) fn arrange_screen(&self, ctx: &egui::Context) -> Option<edge::Screen> {
        if let Some(screen) = self.tutorial_screen() {
            return Some(screen);
        }
        self.desktop
            .arrange_monitor
            .and_then(|m| edge::screens().get(m).cloned())
            .or_else(|| crate::native_window::work_screen(ctx))
    }
    /// Once a day from 05:00, open unfinished past memos and today's memos as
    /// titles stacked on the right of the arrange monitor.
    pub fn daily_today(&mut self, ctx: &egui::Context) {
        if !self.desktop.daily_today {
            return;
        }
        let today = daily_day(daily_now());
        if self.desktop.daily_shown == Some(today) {
            return;
        }
        self.desktop.daily_shown = Some(today);
        let due = self.daily_due(today);
        if due.is_empty() {
            return;
        }
        // Someone who never ticks memos off has hundreds of old ones.
        let (mut due, mut old): (Vec<usize>, Vec<usize>) = due
            .into_iter()
            .partition(|&i| self.data.notes[i].occurs(today));
        old.sort_by_key(|&i| std::cmp::Reverse(self.data.notes[i].date));
        let left_out = old.len().saturating_sub(DAILY_OLD);
        due.extend(old.into_iter().take(DAILY_OLD));
        let mut opened = false;
        for i in due {
            if self
                .studio
                .windows
                .get(&i)
                .is_some_and(|w| w.open && w.dock.is_some())
            {
                continue;
            }
            self.open_sticker(i, Some(today));
            if let Some(w) = self.studio.windows.get_mut(&i) {
                // Nobody asked for them now: whoever is writing goes on.
                w.focus = false;
            }
            opened = true;
        }
        if !opened {
            return;
        }
        self.arrange = self.arrange_screen(ctx).map(|screen| Arrange {
            preserve_sticker_order: false,
            layout: Layout::Right,
            fold: Some(Mode::Title),
            screen,
            left_out,
        });
    }
    /// Uncompleted memos of earlier days plus the memos of `today`.
    fn daily_due(&self, today: NaiveDate) -> Vec<usize> {
        self.data
            .notes
            .iter()
            .enumerate()
            .filter(|(i, n)| {
                self.visible(*i)
                    && !n.locked
                    && ((n.occurs(today) && !n.done_on(Some(today)))
                        // Left over from earlier. One that repeats comes
                        // back by itself.
                        || (n.repeat.is_none()
                            && ((n.deadline_date().is_some() && !n.done)
                                || n.date
                                    .is_some_and(|d| d < today && !n.done_on(Some(d))))))
            })
            .map(|(i, _)| i)
            .collect()
    }
    /// Big numbered windows on every monitor; clicking one makes it the
    /// monitor stickers are arranged on.
    pub fn monitor_picker(&mut self, ctx: &egui::Context) {
        if !self.desktop.monitor_pick {
            return;
        }
        let monitors = edge::screens();
        if monitors.len() < 2 {
            self.desktop.monitor_pick = false;
            return;
        }
        let mut picked = None;
        let mut cancel = false;
        for (k, screen) in monitors.iter().enumerate() {
            let size = Vec2::new(360., 300.);
            let id = egui::ViewportId::from_hash_of(("monitor_pick", k));
            let builder = egui::ViewportBuilder::default()
                .with_title(format!("모니터 {}", k + 1))
                .with_decorations(false)
                .with_resizable(false)
                .with_taskbar(false)
                .with_window_level(egui::WindowLevel::AlwaysOnTop);
            let at = screen.work.center() - size * screen.scale * ctx.zoom_factor() / 2.;
            crate::native_window::put(ctx, id, at, Some(size));
            ctx.show_viewport_immediate(id, builder, |ctx, _| {
                crate::win_style::shape(ctx, 1.);
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE.fill(Color32::WHITE))
                    .show(ctx, |ui| {
                        let rect = ui.max_rect();
                        let r = ui
                            .interact(rect, ui.id().with("pick"), Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        ui.painter().text(
                            rect.center() - Vec2::new(0., 18.),
                            egui::Align2::CENTER_CENTER,
                            (k + 1).to_string(),
                            egui::FontId::proportional(170.),
                            if r.hovered() { ACCENT } else { INK },
                        );
                        ui.painter().text(
                            Pos2::new(rect.center().x, rect.bottom() - 34.),
                            egui::Align2::CENTER_CENTER,
                            "이 모니터에 스티커를 정렬하려면 누르세요",
                            egui::FontId::proportional(14.),
                            MUTED,
                        );
                        if r.clicked() {
                            picked = Some(k);
                        }
                        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                            cancel = true;
                        }
                    });
            });
        }
        if let Some(k) = picked {
            self.desktop.arrange_monitor = Some(k);
            self.desktop.monitor_pick = false;
            self.toast = format!("스티커 정렬 모니터를 {}번으로 정했어요", k + 1);
        } else if cancel {
            self.desktop.monitor_pick = false;
        }
    }
    /// Opens the "글꼴" dialog for memo `i`, near the pointer, on what is
    /// selected in it now.
    /// Does what was chosen in the menu of a memo's text.
    pub(crate) fn memo_action(
        &mut self,
        ctx: &egui::Context,
        i: usize,
        action: crate::composer::HostAction,
    ) {
        use crate::composer::HostAction;
        match action {
            HostAction::OpenSticker => self.open_sticker(i, None),
            HostAction::Star => self.toggle_sticker_star(i),
            HostAction::Schedule => self.open_schedule(i),
            HostAction::Alarm => self.open_reminder(i),
            HostAction::Trash => self.trash_note(i),
            HostAction::Purge => self.request_purge(i),
            HostAction::Font => self.open_font_dialog(ctx, i),
            // About the window the memo is in: for whoever has that.
            HostAction::StickerMenu | HostAction::TakeOut => {}
        }
    }
    pub fn open_font_dialog(&mut self, ctx: &egui::Context, i: usize) {
        let doc = &self.data.notes[i].document;
        let choice = doc.font_choice();
        let sample = choice.sample(doc);
        crate::ui::raise(ctx, FONT_DIALOG);
        self.studio.font_dialog = Some(FontDialog {
            note: i,
            choice,
            sample,
        });
    }
    /// The "글꼴" dialog: "확인" (or Enter) applies it to its memo; "취소",
    /// Escape or closing the window leaves the memo as it was.
    pub fn font_dialog_window(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.studio.font_dialog.take() else {
            return;
        };
        if !matches!(self.data.notes.get(d.note), Some(n) if !n.deleted && !n.locked) {
            return;
        }
        let mut open = true;
        let (mut apply, mut cancel) = (false, false);
        crate::ui::dialog(
            ctx,
            FONT_DIALOG,
            "글꼴",
            FONT_DIALOG_SIZE,
            true,
            &mut open,
            |ui| {
                crate::composer::font_panel(ui, &mut d.choice, &d.sample);
                let (ok, no) = crate::ui::dialog_buttons(ui, "확인", "취소");
                // Enter chooses in a list that is open, and clicks 취소 when
                // that has the keyboard.
                let list = ui.memory(|m| m.any_popup_open());
                let enter = !list && ui.input(|v| v.key_pressed(egui::Key::Enter));
                apply = (ok || enter) && !no;
                cancel = no || crate::ui::escape_pressed(ui);
            },
        );
        if apply {
            self.data.notes[d.note]
                .document
                .apply_font_choice(&d.choice);
            ctx.request_repaint_of(viewport(d.note));
        } else if open && !cancel {
            self.studio.font_dialog = Some(d);
        }
    }
}

/// At most this many unfinished memos of earlier days open with today's.
const DAILY_OLD: usize = 15;

/// The day the daily memos belong to: a new day starts at 05:00.
fn daily_day(now: chrono::NaiveDateTime) -> NaiveDate {
    (now - chrono::Duration::hours(5)).date()
}
/// Local time for the daily memos. `OMNIMEMOJANG_TEST_NOW`
/// (`YYYY-MM-DD HH:MM:SS`) starts a test clock at that time instead of the
/// system clock, so the 05:00 rollover can be tried without changing Windows.
fn daily_now() -> chrono::NaiveDateTime {
    static START: std::sync::OnceLock<Option<(chrono::NaiveDateTime, std::time::Instant)>> =
        std::sync::OnceLock::new();
    let start = START.get_or_init(|| {
        let text = std::env::var("OMNIMEMOJANG_TEST_NOW").ok()?;
        let at = chrono::NaiveDateTime::parse_from_str(text.trim(), "%Y-%m-%d %H:%M:%S").ok()?;
        Some((at, std::time::Instant::now()))
    });
    match start {
        Some((at, since)) => *at + chrono::Duration::from_std(since.elapsed()).unwrap_or_default(),
        None => Local::now().naive_local(),
    }
}
pub fn viewport(i: usize) -> egui::ViewportId {
    egui::ViewportId::from_hash_of(("memo", i))
}
impl App {
    /// The sticker owns the mouse capture, so egui hover events alone cannot
    /// scroll a destination list or highlight the row under the pointer.
    pub(crate) fn filing_scroll(&self, ui: &egui::Ui) {
        if self.studio.drag.is_none() {
            return;
        }
        let Some((x, y)) = crate::system::cursor_pos() else {
            return;
        };
        let origin = crate::float::to_screen(ui.ctx(), Pos2::ZERO);
        let p = (Pos2::new(x as f32, y as f32) - origin) / ui.ctx().pixels_per_point();
        let clip = ui.clip_rect();
        if !clip.contains(p.to_pos2()) {
            return;
        }
        let distance = (clip.bottom() - p.y).min(p.y - clip.top());
        if distance < 22. {
            let dt = ui.input(|i| i.stable_dt.min(0.05));
            let speed = if p.y < clip.center().y { 20. } else { -20. };
            ui.scroll_with_delta_animation(
                Vec2::new(0., (22. - distance) * speed * dt),
                egui::style::ScrollAnimation::none(),
            );
        }
    }

    pub(crate) fn filing_row(&mut self, ui: &egui::Ui, row: Rect, target: FileIn) {
        if self.studio.drag.is_none() {
            return;
        }
        let row = row.intersect(ui.clip_rect());
        if !row.is_positive() {
            return;
        }
        let ctx = ui.ctx();
        let origin = crate::float::to_screen(ctx, Pos2::ZERO);
        let area = (row * ctx.pixels_per_point()).translate(origin.to_vec2());
        self.studio.filing_rows.push(FilingRow {
            target,
            area,
            origin,
        });
        if crate::system::cursor_pos()
            .is_some_and(|(x, y)| area.contains(Pos2::new(x as f32, y as f32)))
        {
            ui.painter().rect_stroke(
                row.shrink(1.),
                5.,
                egui::Stroke::new(2_f32, crate::ui::accent(ui)),
                egui::StrokeKind::Inside,
            );
        }
    }

    fn filing_at(&self, p: Pos2, now: f64) -> Option<FileIn> {
        let mut rows = self
            .studio
            .filing_rows
            .iter()
            .filter(|r| r.area.contains(p));
        let first = rows.next()?;
        let row = if cfg!(test) {
            first
        } else {
            let hits: Vec<_> = std::iter::once(first).chain(rows).collect();
            let origins: Vec<_> = hits
                .iter()
                .map(|r| Some((r.origin.x, r.origin.y)))
                .collect();
            let solid: Vec<_> = self
                .solid
                .values()
                .filter(|(t, _)| now - t < 1.)
                .map(|(_, hwnd)| *hwnd)
                .collect();
            let index = crate::system::window_seen_at(p, &origins, &solid)?.unwrap_or(0);
            hits[index]
        };
        let panel = match row.target {
            FileIn::Project(_) if self.project_dock.prefs.open => edge::Panel::Notebook,
            FileIn::Folder(_) if self.studio.folders_open => edge::Panel::Folders,
            _ => return None,
        };
        self.panel_has_edge(panel).then_some(row.target)
    }

    pub fn begin_sticker_drag(
        &mut self,
        ctx: &egui::Context,
        note: usize,
        mode: Mode,
        restore: bool,
    ) -> bool {
        self.drag = None;
        self.studio.tab_drag.release_point = None;
        let origin = crate::win_style::window_rect(ctx).map_or(Pos2::ZERO, |r| r.min);
        let grab = ctx.input(|i| {
            let maximized = i.viewport().maximized == Some(true);
            i.pointer
                .press_origin()
                .filter(|_| !maximized)
                .map(|p| p.to_vec2())
        });
        let carry = if crate::system::left_button_down() {
            crate::win_style::hwnd(ctx)
                .zip(grab)
                .map(|(hwnd, grab)| CarriedSticker {
                    hwnd,
                    grab,
                    pointer: None,
                    preview: None,
                    filing: false,
                })
        } else {
            None
        };
        let tracked = carry.is_some();
        self.studio.drag = Some(StickerDrag {
            shift: ctx.input(|v| v.modifiers.shift) || crate::system::shift_down(),
            note,
            origin,
            mode,
            always_restore: restore,
            started: ctx.input(|v| v.time),
            saw_down: tracked,
            carry,
        });
        ctx.request_repaint();
        tracked
    }

    /// Resolve the release against the previous frame before drawing fresh
    /// rows. Dropping on a day or filing a sticker restores its position.
    pub fn finish_sticker_drag(&mut self, ctx: &egui::Context) {
        self.poll_tab_drag(ctx);
        self.finish_sticker_drag_at_pointer(ctx);
        self.studio.filing_rows.clear();
    }
    fn finish_sticker_drag_at_pointer(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.studio.drag.take() else {
            return;
        };
        if !self.studio.windows.get(&d.note).is_some_and(|w| w.open)
            || self.data.notes.get(d.note).is_none_or(|n| n.deleted)
        {
            return;
        }
        let now = ctx.input(|v| v.time);
        let at = crate::system::cursor_pos().map(|(x, y)| Pos2::new(x as f32, y as f32));
        let tab_target = self.studio.tab_drag.target;
        let filing = at.and_then(|p| self.filing_at(p, now));
        if crate::system::left_button_down() {
            if let Some(carry) = &mut d.carry {
                carry.filing = filing.is_some() || tab_target.is_some();
                carry.preview = at.and_then(|p| self.sticker_preview_at(p, now));
                if let Some(p) = at.filter(|p| Some(*p) != carry.pointer) {
                    carry.follow(p, ctx.zoom_factor());
                }
                carry.pointer = at;
            }
            d.shift |= crate::system::shift_down();
            d.saw_down = true;
            let interval = if d.carry.is_some() { 16 } else { 30 };
            self.studio.drag = Some(d);
            ctx.request_repaint_after(std::time::Duration::from_millis(interval));
            return;
        }
        if !d.saw_down && now - d.started < 0.4 {
            // the press has not shown up in the key state yet
            self.studio.drag = Some(d);
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
            return;
        }
        if let Some(target) = tab_target.filter(|_| d.saw_down) {
            self.drag = None;
            self.studio.tab_drag.clear();
            if !self.move_tabs(d.note, None, target, now) {
                if let Some(w) = self.studio.windows.get_mut(&d.note) {
                    w.mode = d.mode;
                    w.place = Some(d.origin);
                }
            }
            ctx.request_repaint();
            return;
        }
        if let Some(target) = filing.filter(|_| d.saw_down) {
            self.file_sticker(d.note, target);
            if let Some(w) = self.studio.windows.get_mut(&d.note) {
                w.mode = d.mode;
                w.place = Some(d.origin);
            }
            ctx.request_repaint();
            return;
        }
        let target = at.and_then(|p| self.schedule_target_at(p, now));
        if target.is_none() && !d.always_restore {
            if d.saw_down && at.is_some_and(|p| self.drop_at_edge(&d, p)) {
                self.drag = None;
                ctx.request_repaint();
                return;
            }
            if let (Some(carry), Some(p)) = (&d.carry, at) {
                if Some(p) != carry.pointer {
                    carry.follow(p, ctx.zoom_factor());
                }
            }
        }
        self.drop_sticker(&d, None);
        if let Some((date, calendar)) = target {
            // A schedule of several days moves as a whole.
            let n = &self.data.notes[d.note];
            let whole = n.date.filter(|_| n.duration > 1 && !n.deadline);
            self.assign_dropped_date(
                d.note,
                date,
                d.shift || crate::system::shift_down(),
                calendar,
                whole,
            );
            if let Some(w) = self.studio.windows.get_mut(&d.note) {
                w.mode = d.mode;
                w.place = Some(d.origin);
            }
        }
    }
    /// The sticker was let go: over a calendar date it takes the date, and
    /// it goes back to its place when it was dropped on a date or was only
    /// borrowing the title-only look.
    pub fn drop_sticker(&mut self, d: &StickerDrag, date: Option<NaiveDate>) {
        if let Some(date) = date {
            if d.note < self.data.notes.len() {
                self.assign_dropped_date(d.note, date, false, true, None);
            }
        }
        if date.is_some() || d.always_restore {
            if let Some(w) = self.studio.windows.get_mut(&d.note) {
                w.mode = d.mode;
                w.place = Some(d.origin);
            }
        }
    }
    pub(crate) fn sticker_preview_at(
        &self,
        point: Pos2,
        now: f64,
    ) -> Option<crate::dragging::ScheduleHit> {
        self.schedule_hit_at(point, now).filter(|hit| hit.grid)
    }

    /// The calendar date shown under a screen point (physical pixels), if a calendar
    /// drew its grid there lately.
    #[cfg(test)]
    pub fn calendar_date_at(&self, p: Pos2, now: f64) -> Option<NaiveDate> {
        self.schedule_target_at(p, now)
            .filter(|(_, calendar)| *calendar)
            .map(|(date, _)| date)
    }
    pub fn new_sticker(&mut self) -> usize {
        let i = self.blank_note();
        // The caret starts in the body, so a quick memo can be typed at once.
        self.data.notes[i].document.requested_selection = Some(0..0);
        let mut w = Window::new(Mode::Sticker);
        w.sticker_size = self.desktop.sticker_size;
        self.studio.windows.insert(i, w);
        i
    }
    /// An empty memo that looks as chosen in the settings; no window shows it.
    pub(crate) fn blank_note(&mut self) -> usize {
        let i = self.data.notes.len();
        let mut n = Note::new("", None, i);
        n.body.clear();
        n.color = self.desktop.take_new_color();
        n.document.font_name = self.desktop.note_font.clone();
        n.document.font_size = self.desktop.note_font_size * 4. / 3.;
        n.document.opacity = self.desktop.opacity / 100.;
        n.document.image_scale = [0.25, 0.5, 0.75, 1., 1.][self.desktop.image_scale];
        n.document.image_fit = self.desktop.image_scale == 4;
        self.data.notes.push(n);
        self.note_new_color(i);
        i
    }
    /// Whether memo `i` holds nothing: no title, no text, no picture or table
    /// in any body tab, and nothing else that was made for it: an alarm, a
    /// password, a comment, a link to another memo, a tab in the tab trash.
    pub fn is_blank(&self, i: usize) -> bool {
        let n = &self.data.notes[i];
        // Only the untouched initial tab is disposable. Even a tab with no
        // body can hold a heading the user wrote, including in the trash.
        let [tab] = n.document.tabs.as_slice() else {
            return false;
        };
        n.title.trim().is_empty()
            && n.body.trim().is_empty()
            && !n.has_image
            && n.document.trash.is_empty()
            && tab.title == "본문"
            && tab.body.trim().is_empty()
            && tab.blocks.is_empty()
            && n.reminder.is_none()
            && n.alarm_more.is_empty()
            && !n.locked
            && n.wiki_comments.is_empty()
            && n.journal_comments.is_empty()
            && n.occurrence_comments.is_empty()
            && n.parents.is_empty()
            && !self.data.links.iter().any(|(a, b)| *a == i || *b == i)
            && !self
                .data
                .notes
                .iter()
                .any(|other| other.parents.contains(&i))
    }
    /// A new sticker for calendar day `day` (the day's +, '+ 이 날짜에
    /// 스티커', a drag over days). Closed while still blank, it is erased for
    /// good ([`Self::drop_blank_drafts`]).
    pub fn new_sticker_on(&mut self, day: NaiveDate) -> usize {
        let i = self.new_sticker();
        self.data.notes[i].date = Some(day);
        if self.tutorial_range_active() {
            self.studio
                .windows
                .get_mut(&i)
                .unwrap()
                .center_for_tutorial(Vec2::ZERO);
        }
        self.drafts.push(i);
        i
    }
    /// Quitting closes a new memo that is still blank like its close button
    /// would: after a restart it would come back as an empty memo that no
    /// close erases any more.
    pub fn close_blank_drafts(&mut self) {
        for i in self.drafts.clone() {
            if i < self.data.notes.len() && self.is_blank(i) {
                self.project_dock.let_go(i);
                self.catalog.selected = self.catalog.selected.filter(|open| *open != i);
                if let Some(w) = self.studio.windows.get_mut(&i) {
                    w.open = false;
                }
            }
        }
        self.drop_blank_drafts();
    }
    /// A new memo ([`Self::drafts`]: from a calendar day, '+ 새 일정', a
    /// project's + or a list) that was closed while still blank is erased
    /// for good (it never reaches the trash).
    pub fn drop_blank_drafts(&mut self) {
        let drafts = std::mem::take(&mut self.drafts);
        for i in drafts {
            if i >= self.data.notes.len() {
                continue;
            }
            // It may still be written in the notebook, or in a list's preview.
            let open = self.studio.windows.get(&i).is_some_and(|w| w.open)
                || self.project_dock.holds(i)
                || self.waits_in_hidden_dock(i)
                || self.catalog.selected == Some(i);
            if open {
                self.drafts.push(i);
            } else if self.is_blank(i) && !self.data.notes[i].purged {
                self.studio.windows.remove(&i);
                self.purge_note(i);
                // No input comes with this, so the cached lists (calendar,
                // 내 작업실, …) are told to look again; else the erased memo
                // would linger there as '삭제된 메모'.
                crate::lists::CHANGES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                self.toast = "내용 없이 닫은 새 메모를 지웠어요".into();
            }
        }
    }
    /// Stickers and folded memos (not memo editor windows) on screen.
    fn memo_windows(&self) -> Vec<isize> {
        self.studio
            .windows
            .values()
            .filter(|w| {
                w.on_desktop() && matches!(w.mode, Mode::Sticker | Mode::Title | Mode::Swatch)
            })
            .filter_map(|w| w.hwnd)
            .collect()
    }
    /// On activation, group the open stickers immediately below the main window.
    pub fn request_main_memo_stack(&mut self, ctx: &egui::Context) {
        let (focused, clicked) = ctx.input(|i| (i.focused, i.pointer.any_pressed()));
        let was_focused = std::mem::replace(&mut self.studio.main_focused, focused);
        if !self.desktop.memo_front || !focused || (was_focused && !clicked) {
            return;
        }
        self.studio.stack_below_main = crate::win_style::hwnd(ctx);
    }

    pub fn stack_memos_for_main(&mut self) {
        if let Some(main) = self.studio.stack_below_main.take() {
            let memos = self.memo_windows();
            if self.main_open && !memos.is_empty() {
                crate::win_style::stack_below(main, &memos);
            }
        }
    }
    #[cfg(not(windows))]
    pub fn keep_open_stickers_on_desktop(&mut self, _: &egui::Context) {}

    #[cfg(windows)]
    pub fn keep_open_stickers_on_desktop(&mut self, ctx: &egui::Context) {
        use crate::win_style::*;

        let windows = self.memo_windows();
        if windows.is_empty() || !self.prefs.keep_stickers_on_desktop {
            self.studio.desktop_watch = None;
            self.studio.desktop_entered = None;
            self.studio.desktop_stickers.clear();
            for hwnd in self.studio.desktop_promoted.drain(..) {
                if windows.contains(&hwnd) {
                    release_desktop_sticker(hwnd);
                }
            }
            return;
        }
        self.studio
            .desktop_watch
            .get_or_insert_with(ForegroundWatch::start);
        if let Some(desktop) = desktop_foreground() {
            let now = ctx.input(|i| i.time);
            let entered = *self.studio.desktop_entered.get_or_insert(now);
            self.studio.desktop_promoted.retain(|h| windows.contains(h));
            self.studio.desktop_stickers.retain(|h| windows.contains(h));
            if desktop_is_raised(desktop, &windows) {
                for &hwnd in &self.studio.desktop_stickers {
                    if keep_desktop_sticker(desktop, hwnd)
                        && !self.studio.desktop_promoted.contains(&hwnd)
                    {
                        self.studio.desktop_promoted.push(hwnd);
                    }
                }
            }
            // Explorer can change the stacking order just after taking focus.
            if now - entered < 0.3 {
                ctx.request_repaint_after(std::time::Duration::from_millis(75));
            }
        } else {
            self.studio.desktop_entered = None;
            for hwnd in self.studio.desktop_promoted.drain(..) {
                if windows.contains(&hwnd) {
                    release_desktop_sticker(hwnd);
                }
            }
            self.studio.desktop_stickers = windows
                .into_iter()
                .filter(|&h| is_desktop_sticker_visible(h))
                .collect();
        }
    }

    /// Where a memo window goes this time, in pixels; `None`: it stays where
    /// it is. `key` is how it is shown now, `size` its size for that.
    fn memo_place(
        &mut self,
        root: &egui::Context,
        w: &mut Window,
        key: (Mode, bool),
        size: Vec2,
    ) -> Option<Pos2> {
        use crate::native_window::{fit_position, screen_at, seen_at, work_screen};
        let changed = w.applied != Some(key);
        let zoom = root.zoom_factor();
        let tutorial_center = w.tutorial_center.take();
        let reopen = if std::mem::take(&mut w.reopening) && key.0 == Mode::Sticker {
            self.prefs.sticker_reopen_position
        } else {
            0
        };
        if reopen != 0 {
            w.place = None;
            w.fit_place = false;
        }
        if let Some(p) = w.place.take() {
            // A window saved on a monitor that is gone comes back on
            // another one.
            w.center = false;
            let whole = std::mem::take(&mut w.fit_place);
            return Some(seen_at(p, size * zoom, whole));
        }
        if std::mem::take(&mut w.center) || reopen != 0 {
            // A new window opens on the monitor chosen in the settings, or
            // else where the user is.
            let screen = if tutorial_center.is_some() {
                self.tutorial_screen().or_else(|| {
                    crate::chrome::host(root)
                        .and_then(|h| crate::win_style::rect_of(h.hwnd))
                        .and_then(|r| screen_at(r.center()))
                })
            } else {
                self.desktop
                    .new_monitor
                    .and_then(|m| edge::screens().get(m).cloned())
            };
            let screen = screen.or_else(|| work_screen(root))?;
            // In the points of that monitor.
            let scale = screen.scale * zoom;
            let area = screen.work / scale;
            let others = || -> Vec<Rect> {
                self.studio
                    .windows
                    .iter()
                    .filter(|(_, o)| o.on_desktop())
                    .filter_map(|(&n, o)| {
                        let at = o.place.or(o.last_pos)? / scale;
                        let locked = self.data.notes.get(n).is_some_and(|n| n.locked);
                        Some(Rect::from_min_size(at, o.outer_size(locked)))
                    })
                    .collect()
            };
            let at = if let Some(offset) = tutorial_center {
                area.center() - size * 0.5 + offset
            } else if reopen == 2 {
                let mirror = |x| area.left() + area.right() - x;
                let mirrored: Vec<_> = others()
                    .iter()
                    .map(|r| Rect::from_min_size(Pos2::new(mirror(r.right()), r.top()), r.size()))
                    .collect();
                let right = right_slot(area, size, &mirrored);
                Pos2::new(mirror(right.x + size.x), right.y)
            } else if reopen == 1 || (reopen == 0 && self.desktop.new_right) {
                right_slot(area, size, &others())
            } else if reopen == 3 {
                area.center() - size * 0.5
            } else {
                // New windows step down-right so they do not cover the ones
                // already open.
                let open = self.studio.windows.values();
                let open = open.filter(|o| o.on_desktop()).count();
                area.center() - size * 0.5 + Vec2::splat(28. * (open % 8) as f32)
            };
            let at = fit_position(at, size, area) * scale;
            // Seen by the windows opened after this one.
            w.last_pos = Some(at);
            return Some(at);
        }
        if !changed {
            return None;
        }
        // Folded or opened where it is, moved only as far as it has to be to
        // be seen whole, and back again when it is folded again.
        let at = w.last_pos?;
        let folded = matches!(key.0, Mode::Title | Mode::Swatch);
        if folded {
            if let Some((from, to)) = w.home.take() {
                if at.distance(to) < 3. {
                    return Some(from);
                }
            }
            return Some(seen_at(at, size * zoom, true));
        }
        let to = seen_at(at, size * zoom, true);
        w.home = (to.distance(at) >= 1.).then_some((at, to)).or(w.home);
        Some(to)
    }

    pub fn render_note_windows(&mut self, root: &egui::Context) {
        self.drop_blank_drafts();
        self.update_edges(root);
        crate::magnet::configure(self.desktop.magnet, self.desktop.magnet_pt);
        let mut rested = false;
        let panel_open = edge::Panel::ALL
            .into_iter()
            .any(|p| self.panel_open(p) && self.panel_has_edge(p));
        let ids: Vec<_> = self
            .studio
            .windows
            .iter()
            .filter(|(_, w)| w.open)
            .map(|(&i, _)| i)
            .collect();
        for i in ids {
            let Some(mut w) = self.studio.windows.remove(&i) else {
                continue;
            };
            self.studio.building = Some(i);
            if self.data.notes[i].deleted
                || (!self.visible(i) && !(self.extra.search_mode && self.extra.include_hidden))
            {
                w.open = false;
                self.studio.windows.insert(i, w);
                continue;
            }
            if w.dock.is_some() && !w.stay.out && !self.studio.edge.revealed(i) {
                w.end_preview();
                w.applied = None;
                w.hwnd = None;
                w.focus = false;
                w.edge_busy = false;
                w.native.cancel();
                self.studio.windows.insert(i, w);
                continue;
            }
            w.reconcile(&self.data.notes[i]);
            w.skip_title = self.desktop.skip_title;
            w.title_default = self.desktop.title_width;
            w.skip_swatch = self.desktop.skip_swatch && !self.desktop.skip_title;
            w.swatch_default = self.desktop.swatch_size;
            let locked = self.data.notes[i].locked;
            if locked {
                w.mode = Mode::Swatch;
            }
            if w.occurrence.is_none() {
                w.occurrence = self.completion_day(i, None);
            }
            let previous_active = self.active;
            let previous_occurrence = self.extra.edit_occurrence;
            self.active = i;
            self.extra.edit_occurrence = w.occurrence;
            let mode = w.mode;
            let key = (mode, locked);
            let size = if locked { Vec2::splat(64.) } else { w.size() };
            let min = if locked {
                size
            } else {
                match mode {
                    Mode::Editor => Vec2::new(480., 480.),
                    Mode::Sticker => STICKER_MIN,
                    Mode::Title => Vec2::new(160., 40.),
                    Mode::Swatch => Vec2::splat(16.),
                }
            };
            let max = if locked {
                size
            } else {
                match mode {
                    Mode::Title => Vec2::new(1600., 40.),
                    Mode::Swatch => Vec2::splat(640.),
                    _ => Vec2::splat(8192.),
                }
            };
            // Activation alone cannot cover edge panels, pinned stickers
            // or an alarm list. Leave the user's pin preference untouched.
            if w.focus {
                w.above_source = panel_open
                    || crate::chrome::host(root).is_some_and(|source| {
                        source.viewport != viewport(i) && crate::win_style::on_top(source.hwnd)
                    });
            }
            let top = w.above_source
                || self.over_filing_panel(i)
                || w.dock.is_some() && mode != Mode::Editor
                || self.data.notes[i].topmost
                    && !(mode == Mode::Swatch && self.desktop.unpin_minimized);
            let title = if self.data.notes[i].title.is_empty() {
                "새 메모"
            } else {
                &self.data.notes[i].title
            };
            let mut builder = egui::ViewportBuilder::default()
                .with_title(title)
                .with_min_inner_size(min)
                .with_max_inner_size(max)
                .with_resizable(!locked && mode != Mode::Swatch)
                // The editor is an ordinary window with a shadow; a sticker
                // may be translucent and paints its own round corners.
                .with_transparent(mode != Mode::Editor)
                .with_decorations(false)
                .with_icon(crate::app_icon::window())
                .with_window_level(if top {
                    egui::WindowLevel::AlwaysOnTop
                } else {
                    egui::WindowLevel::Normal
                });
            if w.applied.is_none() {
                builder = builder.with_active(w.focus);
                w.in_taskbar = self.desktop.taskbar;
            }
            // Asked for with every frame: another value would make the window
            // anew. The button itself is shown or taken away further down.
            builder = builder.with_taskbar(w.in_taskbar);
            let changed = w.applied != Some(key);
            let place = self.memo_place(root, &mut w, key, size);
            if let Some(at) = place {
                crate::native_window::put(root, viewport(i), at, changed.then_some(size));
            }
            root.show_viewport_immediate(viewport(i), builder, |ctx, _| {
                let now = ctx.input(|v| v.time);
                let changes = crate::lists::CHANGES.load(std::sync::atomic::Ordering::Relaxed);
                if may_rest(self.quiet(ctx, i, &w, key, changes, now)) {
                    crate::ui::keep_picture(ctx);
                    rested = true;
                    return;
                }
                let was_done = self.data.notes[i].done_on(w.occurrence);
                let hover_key = egui::Id::new("eframe_stable_hover_rects").with(ctx.viewport_id());
                ctx.data_mut(|d| d.remove::<std::sync::Arc<Vec<Rect>>>(hover_key));
                w.drawn_at = now;
                w.drawn_changes = changes;
                crate::chrome::note_host(ctx);
                crate::tutorial::mark(ctx, crate::tutorial::Spot::Note(i), ctx.screen_rect());
                self.theme(ctx);
                let serial = self.schedule_drop_serial;
                self.drag_input(ctx);
                self.studio.raw_date_drop =
                    (serial != self.schedule_drop_serial).then_some((i, ctx.input(|v| v.time)));
                let maximized = ctx.input(|v| v.viewport().maximized.unwrap_or(false));
                if changed {
                    w.native.cancel();
                    if maximized {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
                    }
                    if place.is_none() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
                    }
                    w.applied = Some(key);
                } else if !maximized {
                    if let Some(rect) = ctx.input(|v| v.viewport().inner_rect) {
                        if rect.width() >= min.x && rect.height() >= min.y {
                            match mode {
                                Mode::Editor => w.full_size = rect.size(),
                                Mode::Sticker => w.sticker_size = rect.size(),
                                Mode::Title => w.title_width = rect.width(),
                                Mode::Swatch => w.swatch_size = rect.size(),
                            }
                        }
                    }
                }
                if w.focus {
                    // A click on the main window can also have asked to put
                    // all stickers below it. The chosen memo takes priority.
                    self.studio.stack_below_main = None;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    crate::float::focus(ctx);
                    w.focus = false;
                } else if w.above_source && !ctx.input(|v| v.focused) {
                    // Only this viewport's own input has the new focus state.
                    w.above_source = false;
                    ctx.request_repaint();
                }
                if ctx.input(|v| v.viewport().close_requested()) {
                    if self.data.notes[i].close_locked {
                        // Alt+F4 is a close button too: only the menu closes it.
                        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                        self.data.notes[i].document.status = CLOSE_LOCKED.into();
                    } else {
                        w.open = false;
                    }
                }
                // Filling the screen is no place to come back to.
                if let Some(r) = crate::win_style::window_rect(ctx).filter(|_| !maximized) {
                    w.last_pos = Some(r.min);
                }
                self.memo_shortcuts(ctx, i, &mut w);
                // The color box is resized by its own handle: Windows enforces a
                // minimum tracking width on natively resizable windows, which
                // stopped boxes from shrinking below a wide rectangle.
                // While a sticker is being worked in (focused or under the
                // pointer) its resize band is wider, so a press near its edge
                // is the sticker's, not whatever lies behind it.
                let working = ctx.input(|v| {
                    v.viewport().focused.unwrap_or(false) || v.pointer.hover_pos().is_some()
                });
                let band = if working { 11. } else { 7. };
                let resizable = !locked && !maximized && mode != Mode::Swatch;
                // A border press must not also start a drag of the header.
                let native_edges = crate::win_style::sticker_edges(
                    ctx,
                    if resizable && mode == Mode::Sticker {
                        // Entering a native edge ends client hover. Keep the
                        // hit area stable on both sides of that transition.
                        11.
                    } else {
                        0.
                    },
                );
                w.native.input(
                    ctx,
                    mode == Mode::Title,
                    false,
                    resizable && !native_edges,
                    min,
                    max,
                    band,
                );
                let base = self.data.notes[i].color;
                let opacity = self.data.notes[i].document.opacity.clamp(0.2, 1.);
                let carry = self
                    .studio
                    .drag
                    .as_ref()
                    .filter(|d| d.note == i)
                    .and_then(|d| d.carry.as_ref());
                let shown = match carry {
                    Some(_) if self.studio.tab_drag.preview == Some(i) => 0.,
                    Some(c) if c.filing => opacity.min(0.62),
                    Some(c) if c.preview.is_some() => 0.,
                    _ => opacity,
                };
                w.drag_opacity = shown != opacity;
                crate::win_style::shape(ctx, shown);
                if let Some(h) = crate::win_style::hwnd(ctx) {
                    crate::magnet::track(h, matches!(mode, Mode::Title | Mode::Swatch));
                    w.hwnd = Some(h);
                    if w.shown_in_taskbar != Some(self.desktop.taskbar) {
                        if w.shown_in_taskbar.is_some() {
                            crate::win_style::taskbar_button(h, self.desktop.taskbar);
                        }
                        w.shown_in_taskbar = Some(self.desktop.taskbar);
                    }
                }
                let alpha = 1.;
                let radius: u8 = if mode == Mode::Editor { 0 } else { 12 };
                let paper = translucent(base, alpha);
                if mode == Mode::Title {
                    egui::CentralPanel::default()
                        .frame(
                            egui::Frame::NONE
                                .fill(translucent(mix(base, Color32::WHITE, 0.15), alpha))
                                .corner_radius(radius.min(8))
                                .inner_margin(egui::Margin::symmetric(6, 5)),
                        )
                        .show(ctx, |ui| {
                            paper_style(ui, paper);
                            // Tooltips cannot fit in a 44 px tall window: egui kept
                            // flipping them above and below the pointer (flicker).
                            ui.style_mut().interaction.tooltip_delay = f32::INFINITY;
                            let hover = !self.desktop.auto_toolbar
                                || ui.rect_contains_pointer(ui.max_rect());
                            let button = 28. + ui.spacing().item_spacing.x;
                            ui.horizontal(|ui| {
                                // Done at the left end; the space of the right
                                // end's buttons is always kept, so neither they
                                // nor the title move when they appear on hover.
                                let mut done = self.data.notes[i].done_on(w.occurrence);
                                let ring = Some(INK.gamma_multiply(0.45));
                                if crate::ui::round_check(ui, &mut done, ring).changed() {
                                    self.done_at(i, w.occurrence, done);
                                    self.extra.scope_owner = ctx.viewport_id();
                                }
                                let starred = self.data.notes[i].starred;
                                if starred {
                                    ui.label(RichText::new("★").color(STAR).size(15.));
                                }
                                // No fold button with the color box left out.
                                let buttons = if w.skip_swatch { 1. } else { 2. };
                                let width = (ui.available_width() - buttons * button).max(40.);
                                let r = ui.add_sized(
                                    [width, 26.],
                                    egui::Label::new({
                                        let n = &self.data.notes[i];
                                        let title = if n.title.is_empty() {
                                            "새 메모"
                                        } else {
                                            &n.title
                                        };
                                        if n.deadline {
                                            format!(
                                                "[{}] {}",
                                                n.dday(Local::now().date_naive()),
                                                title
                                            )
                                        } else {
                                            title.to_owned()
                                        }
                                    })
                                    .truncate()
                                    .sense(Sense::click_and_drag()),
                                );
                                self.drag_source(ui, &r, i, false);
                                if r.clicked() {
                                    w.sticker();
                                } else if (r.drag_started() || r.drag_stopped())
                                    && self.studio.raw_date_drop != Some((i, ctx.input(|v| v.time)))
                                {
                                    if r.drag_started()
                                        && self.begin_sticker_drag(ctx, i, Mode::Title, false)
                                    {
                                        w.native.cancel();
                                    } else {
                                        w.native.start_drag(ctx);
                                    }
                                }
                                if r.secondary_clicked() {
                                    open_menu(ctx, &mut w);
                                }
                                if hover {
                                    if !w.skip_swatch
                                        && icon_button(ui, Icon::Fold, "색상 상자로 접기").clicked()
                                    {
                                        w.fold();
                                    }
                                    pin_button(ui, &mut self.data.notes[i].topmost);
                                }
                            });
                        });
                } else if mode == Mode::Swatch {
                    egui::CentralPanel::default()
                        .frame(
                            egui::Frame::NONE
                                .fill(translucent(base, alpha))
                                .corner_radius(radius.min(8)),
                        )
                        .show(ctx, |ui| {
                            let rect = ui.max_rect();
                            if !locked {
                                swatch_resize(ctx, ui, &mut w);
                            }
                            // A small box is mostly for clicking, not resizing.
                            let edge = (rect.size().min_elem() / 6.).clamp(2., 7.);
                            let r = ui.interact(
                                rect.shrink(edge),
                                ui.id().with("swatch"),
                                Sense::click_and_drag(),
                            );
                            if locked {
                                crate::icons::paint_icon(
                                    ui.painter(),
                                    Rect::from_center_size(rect.center(), Vec2::splat(28.)),
                                    Icon::Lock,
                                    INK,
                                );
                            }
                            if r.drag_started()
                                && self.begin_sticker_drag(ctx, i, Mode::Swatch, false)
                            {
                                w.native.cancel();
                            } else if r.drag_started() || r.drag_stopped() {
                                w.native.start_drag(ctx);
                            }
                            // A click (no movement) unfolds; moving the pointer
                            // first turns the press into a window drag instead.
                            if r.clicked() {
                                if locked {
                                    self.ask_unlock(i, crate::desktop::Unlocked::Sticker);
                                } else {
                                    w.sticker();
                                }
                            }
                            if r.on_hover_cursor(egui::CursorIcon::Grab)
                                .secondary_clicked()
                            {
                                open_menu(ctx, &mut w);
                            }
                        });
                } else {
                    let focused = ctx.input(|v| v.viewport().focused.unwrap_or(false));
                    // A footer popup (font, size, color, opacity) is a window of
                    // its own: the toolbar stays while one is open.
                    let menu_open = crate::float::was_open_in(ctx);
                    let engaged = mode == Mode::Editor
                        || !self.desktop.auto_toolbar
                        || focused
                        || menu_open
                        || ctx.input(|v| v.pointer.hover_pos().is_some());
                    egui::TopBottomPanel::top(egui::Id::new(("memo_header", i)))
                        .exact_height(38.)
                        .show_separator_line(false)
                        .frame(
                            egui::Frame::NONE
                                .fill(paper)
                                .corner_radius(egui::CornerRadius {
                                    nw: radius,
                                    ne: radius,
                                    sw: 0,
                                    se: 0,
                                })
                                .inner_margin(egui::Margin::symmetric(10, 4)),
                        )
                        .show(ctx, |ui| {
                            paper_style(ui, paper);
                            self.memo_header(ui, i, &mut w, mode, engaged, maximized);
                        });
                    if self.active != i {
                        self.active = i;
                        self.extra.edit_occurrence = w.occurrence;
                    }
                    egui::TopBottomPanel::top(egui::Id::new(("memo_title", i)))
                        .show_separator_line(false)
                        .frame(egui::Frame::NONE.fill(paper).inner_margin(
                            if mode == Mode::Sticker {
                                egui::Margin {
                                    left: 14,
                                    right: 14,
                                    top: 0,
                                    bottom: 2,
                                }
                            } else {
                                egui::Margin {
                                    left: 18,
                                    right: 18,
                                    top: 4,
                                    bottom: 6,
                                }
                            },
                        ))
                        .show(ctx, |ui| {
                            paper_style(ui, paper);
                            if mode == Mode::Sticker {
                                let font = egui::FontId::new(
                                    18.,
                                    crate::desktop::family(
                                        ui,
                                        &self.data.notes[i].document.font_name,
                                    ),
                                );
                                ui.horizontal(|ui| {
                                    if self.data.notes[i].starred {
                                        ui.label(RichText::new("★").color(STAR).size(17.))
                                            .on_hover_text("중요 메모");
                                    }
                                    let n = &mut self.data.notes[i];
                                    let field = ui.make_persistent_id("title");
                                    crate::composer::leave_title(ui, field, &mut n.document);
                                    let title = ui.add(
                                        egui::TextEdit::singleline(&mut n.title)
                                            .id(field)
                                            .lock_focus(true)
                                            .font(font)
                                            .frame(false)
                                            .desired_width(f32::INFINITY)
                                            .hint_text("제목"),
                                    );
                                    if title.changed() {
                                        self.title_edited(i);
                                    }
                                    if title.secondary_clicked() {
                                        open_menu(ctx, &mut w);
                                    }
                                });
                            } else {
                                let write = std::mem::take(&mut w.write_title);
                                self.note_editor(ui, write);
                            }
                        });
                    self.memo_find(ctx, None, i, &mut w.find, paper);
                    let width = ctx
                        .input(|v| v.viewport().inner_rect.map(|r| r.width()))
                        .unwrap_or(size.x);
                    let status_height = if self.data.notes[i].document.status.is_empty() {
                        0.
                    } else {
                        let small_font = egui::TextStyle::Small.resolve(&ctx.style());
                        ctx.fonts(|f| f.row_height(&small_font)) + 4.
                    };
                    // The tab row (40) and, in the editor window, the format
                    // buttons in as many rows as the width needs.
                    let tools = footer_tools(mode, engaged);
                    let footer_height = (if tools {
                        44. + crate::composer::footer_tools_height(width - 18.)
                    } else {
                        40.
                    }) + status_height;
                    egui::TopBottomPanel::bottom(egui::Id::new(("memo_footer", i)))
                        .exact_height(footer_height)
                        .show_separator_line(false)
                        .frame(
                            egui::Frame::NONE
                                .fill(paper)
                                .corner_radius(egui::CornerRadius {
                                    nw: 0,
                                    ne: 0,
                                    sw: radius,
                                    se: radius,
                                })
                                .inner_margin(egui::Margin {
                                    left: 10,
                                    right: 8,
                                    top: 2,
                                    bottom: 6,
                                }),
                        )
                        .show(ctx, |ui| {
                            paper_style(ui, paper);
                            self.data.notes[i].document.toolbar_visible = tools;
                            let rect = ui.max_rect();
                            let (_, strip) = crate::composer::footer(
                                ui,
                                &mut self.data.notes[i].document,
                                ("memo_document", i),
                                if engaged {
                                    CORNER_ICONS_W + CORNER_ICONS_GAP
                                } else {
                                    0.
                                },
                                mode == Mode::Editor,
                            );
                            self.track_tabs(ui, i, strip);
                            if engaged {
                                // On the tab row, kept clear of the corner where
                                // the window is resized.
                                let arrows = Rect::from_min_size(
                                    Pos2::new(
                                        rect.right() - CORNER_ICONS_W - CORNER_ICONS_GAP,
                                        rect.bottom() - status_height - 28.,
                                    ),
                                    Vec2::new(CORNER_ICONS_W, 28.),
                                );
                                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(arrows), |ui| {
                                    ui.horizontal(|ui| {
                                        let r = icon_button(ui, Icon::ChevronDown, "프로젝트 선택");
                                        if r.clicked() {
                                            toggle_menu(ctx, &mut w, MenuKind::Project, r.rect);
                                        }
                                        let r = icon_button(ui, Icon::ChevronRight, "연결된 메모");
                                        if r.clicked() {
                                            toggle_menu(ctx, &mut w, MenuKind::Linked, r.rect);
                                        }
                                    });
                                });
                            }
                        });
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE.fill(paper).inner_margin(
                            if mode == Mode::Sticker {
                                egui::Margin::symmetric(14, 2)
                            } else {
                                egui::Margin::symmetric(18, 4)
                            },
                        ))
                        .show(ctx, |ui| {
                            paper_style(ui, paper);
                            use crate::composer::{self, MemoHost};
                            let host = if mode == Mode::Sticker {
                                MemoHost::Sticker
                            } else {
                                MemoHost::Editor
                            };
                            let n = &mut self.data.notes[i];
                            let picked = composer::memo_tools(ui, n.starred, host, |ui| {
                                let mut draw = |ui: &mut egui::Ui| {
                                    composer::content(
                                        ui,
                                        &mut n.body,
                                        &mut n.document,
                                        ("memo_document", i),
                                    );
                                };
                                if mode == Mode::Sticker {
                                    draw(ui);
                                } else {
                                    egui::Frame::NONE
                                        .fill(Color32::from_white_alpha(70))
                                        .stroke(egui::Stroke::new(
                                            1.0_f32,
                                            Color32::from_black_alpha(30),
                                        ))
                                        .corner_radius(8.)
                                        .inner_margin(egui::Margin::symmetric(12, 8))
                                        .show(ui, |ui| {
                                            ui.set_min_size(ui.available_size());
                                            draw(ui);
                                        });
                                }
                            });
                            match picked {
                                Some(crate::composer::HostAction::OpenSticker) => w.sticker(),
                                Some(crate::composer::HostAction::StickerMenu) => {
                                    open_menu(ctx, &mut w)
                                }
                                Some(action) => {
                                    w.open &= action != crate::composer::HostAction::Trash;
                                    self.memo_action(ctx, i, action);
                                }
                                None => {}
                            }
                        });
                    self.consume_body_project(i);
                    // The editor window shows the title's field: there it can
                    // still be filled in while the text is written, and one
                    // that merely stands there is left alone.
                    let written = match mode {
                        Mode::Sticker => !focused || self.data.notes[i].body.contains('\n'),
                        _ => crate::ui::keyboard_left(ctx),
                    };
                    // Folded or closed, the caret may still be in the text.
                    let ends = w.is_folded() || !w.open;
                    let used = w.dock.is_none() || w.stay.out || focused || w.edge_busy;
                    if ends || (written && used) {
                        self.name_by_first_line(i);
                    }
                }
                if mode != Mode::Editor {
                    let edge_radius = if mode == Mode::Sticker { radius } else { 8 };
                    paint_sticker_edge(ctx, base, edge_radius);
                }
                if w.mode != mode || !w.open {
                    w.native.cancel();
                    w.help = false;
                    w.menu = None;
                    if w.mode == Mode::Swatch && self.desktop.unpin_minimized {
                        self.data.notes[i].topmost = false;
                    }
                    if self
                        .extra
                        .picker
                        .as_ref()
                        .is_some_and(|p| p.owner == ctx.viewport_id())
                    {
                        self.extra.picker = None;
                    }
                    if self.extra.scope_owner == ctx.viewport_id() {
                        self.extra.completion_scope = None;
                    }
                }
                if self.active != i {
                    self.active = i;
                    self.extra.edit_occurrence = w.occurrence;
                }
                self.picker_window(ctx);
                self.scope_dialog(ctx);
                // Only a confirmed completion in this sticker starts an effect.
                // A pending span choice, opening an old note or a list edit does not.
                let done = self.data.notes[i].done_on(w.occurrence);
                if !done || !w.open || !matches!(w.mode, Mode::Sticker | Mode::Title) {
                    w.reward = None;
                } else {
                    if !was_done
                        && self.prefs.completion_effect
                        && self.completed_stickers.contains(&i)
                    {
                        w.reward = Some(reward::Reward::new(
                            now,
                            self.studio.next_reward,
                            self.prefs.close_completed_sticker,
                            self.prefs.completion_length,
                        ));
                        self.studio.next_reward = self.studio.next_reward.wrapping_add(1);
                    }
                    if let Some(effect) = &w.reward {
                        if effect.finished(now) || !self.prefs.completion_effect {
                            if effect.close_after {
                                self.completed_stickers.push(i);
                            }
                            w.reward = None;
                        } else {
                            effect.draw(ctx, now);
                        }
                    }
                }
                self.sticker_menu_window(ctx, i, &mut w);
                let mut help = w.help;
                crate::ui::dialog(
                    ctx,
                    ("memo_help", i),
                    "메모 도움말",
                    [340., 300.],
                    true,
                    &mut help,
                    |ui| {
                        for line in [
                            "윗부분을 끌어 이동하고 가장자리로 크기를 조절해요.",
                            "접기: 제목 한 줄 → 색상 상자 · 상자를 누르면 복원",
                            "빈 곳을 우클릭하면 스티커 정렬 메뉴가 열려요.",
                            "이미지와 표는 Ctrl+V로 본문에 붙여 넣어요.",
                            "Esc를 두 번 누르면 창을 닫아요. 메모는 유지돼요.",
                        ] {
                            ui.label(format!("·  {line}"));
                        }
                        ui.add_space(8.);
                        crate::ui::hint(ui, format!("새 스티커 · {}", self.shortcut_label(2)));
                    },
                );
                w.help = help;
                if w.dock.is_some() || w.is_folded() {
                    w.edge_busy = w.reward.is_some()
                        || crate::float::shown_in(ctx)
                        || ctx.has_child_viewports()
                        || ctx.memory(|m| m.any_popup_open())
                        || (ctx.input(|v| v.focused) && ctx.wants_keyboard_input())
                        || ctx.input(|v| v.pointer.any_down())
                        || w.swatch_drag.is_some();
                }
            });
            // With 자동 숨기기 it stays one of its tab (`follow_member`).
            if w.dock.is_some()
                && !self.desktop.edge.auto()
                && (self.data.notes[i].topmost || !w.open || w.mode != Mode::Sticker)
            {
                w.leave_edge(false);
                root.request_repaint();
            }
            if self.active == i {
                w.occurrence = self.extra.edit_occurrence;
            }
            self.active = previous_active;
            self.extra.edit_occurrence = previous_occurrence;
            self.studio.windows.insert(i, w);
        }
        self.studio.building = None;
        if rested {
            // Once the pointer stops, every window is built once more.
            root.request_repaint_after(std::time::Duration::from_secs_f64(REST_MAX + 0.05));
        }
        self.editor = self
            .studio
            .windows
            .values()
            .any(|w| w.open && w.mode == Mode::Editor);
        self.sticky = self.studio.windows.values().any(|w| w.open);
    }
    /// Input, a menu or a drag in the window `ctx` draws: nothing it shows
    /// may be skipped this frame.
    fn window_busy(&self, ctx: &egui::Context) -> bool {
        let here = ctx.viewport_id();
        ctx.input(|v| {
            !v.events.is_empty()
                || !v.raw.dropped_files.is_empty()
                || !v.raw.hovered_files.is_empty()
                || v.pointer.hover_pos().is_some()
                || v.pointer.any_down()
                || v.viewport().close_requested()
        }) || crate::tutorial::active()
            // Its picture is one for another size.
            || ctx.data(|d| d.get_temp(egui::Id::new("eframe_stale").with(here))) == Some(true)
            // A dialog or menu it shows lives only as long as it is called:
            // left out of one frame, it would be closed and made anew.
            || ctx.has_child_viewports()
            || ctx.memory(|m| m.focused().is_some() || m.any_popup_open())
            || crate::float::shown_in(ctx)
            // A floating area (the picture toolbar, a toast) left out of one
            // frame fades in again: it keeps its window built.
            || floating_area_shown(ctx)
            || self.drag.is_some()
            || self.studio.drag.is_some()
            || self.studio.tab_drag.source.is_some()
            || self.extra.picker.as_ref().is_some_and(|p| p.owner == here)
            || (self.extra.scope_owner == here && self.extra.completion_scope.is_some())
    }
    /// The pointer is well inside an open memo window (so it is in front
    /// of the main window there; the main window had the pointer otherwise).
    fn pointer_inside_a_memo(&self, ctx: &egui::Context) -> bool {
        let Some((x, y)) = crate::system::cursor_pos() else {
            return false;
        };
        let p = Pos2::new(x as f32, y as f32);
        ctx.input(|v| {
            self.studio
                .windows
                .iter()
                .filter(|(_, w)| w.open)
                .any(|(&i, _)| {
                    v.raw.viewports.get(&viewport(i)).is_some_and(|info| {
                        match (info.outer_rect, info.native_pixels_per_point) {
                            (Some(r), Some(ppp)) => Rect::from_min_max(r.min * ppp, r.max * ppp)
                                .shrink(MAIN_REST_INSET * ppp)
                                .contains(p),
                            _ => false,
                        }
                    })
                })
        })
    }
    /// The facts [`may_rest`] decides on, for the main window this frame.
    pub(crate) fn main_quiet(&self, ctx: &egui::Context, changes: u64, now: f64) -> Quiet {
        let (drawn_at, drawn_changes) = self.studio.main_drawn.unwrap_or((f64::NEG_INFINITY, 0));
        Quiet {
            busy: self.window_busy(ctx),
            pointer_near: !self.pointer_inside_a_memo(ctx),
            held: Held::of(ctx),
            changed: changes != drawn_changes,
            since_drawn: now - drawn_at,
        }
    }
    /// Whether a window that is no memo's keeps its last picture this frame
    /// (see [`may_rest`]): then there is nothing to build. `drawn` tells when
    /// it was last built, and `lists::CHANGES` then.
    pub(crate) fn window_rests(
        &self,
        ctx: &egui::Context,
        drawn: Option<(f64, u64)>,
        changes: u64,
        now: f64,
    ) -> bool {
        let (drawn_at, drawn_changes) = drawn.unwrap_or((f64::NEG_INFINITY, 0));
        let rests = may_rest(Quiet {
            busy: self.window_busy(ctx) || ctx.input(|v| v.viewport().focused == Some(true)),
            pointer_near: pointer_near(ctx),
            held: Held::of(ctx),
            changed: changes != drawn_changes,
            since_drawn: now - drawn_at,
        });
        if rests {
            crate::ui::keep_picture(ctx);
        }
        rests
    }
    /// The facts [`may_rest`] decides on, for memo window `i` this frame.
    fn quiet(
        &self,
        ctx: &egui::Context,
        i: usize,
        w: &Window,
        key: (Mode, bool),
        changes: u64,
        now: f64,
    ) -> Quiet {
        let doc = &self.data.notes[i].document;
        let busy = self.window_busy(ctx)
            || ctx.input(|v| v.viewport().focused == Some(true))
            || w.menu.is_some()
            || w.reward.is_some()
            || w.help
            || w.focus
            || w.center
            || w.place.is_some()
            || w.edge_busy
            || w.swatch_drag.is_some()
            || w.drag_opacity
            || w.applied != Some(key)
            || !w.native.idle()
            || doc.requested_selection.is_some()
            || doc.requested_tab.is_some();
        Quiet {
            busy,
            pointer_near: pointer_near(ctx),
            held: Held::of(ctx),
            changed: changes != w.drawn_changes,
            since_drawn: now - w.drawn_at,
        }
    }
    fn memo_shortcuts(&mut self, ctx: &egui::Context, i: usize, w: &mut Window) {
        use crate::keys::{consume, Action};
        if ctx.input_mut(|v| consume(v, Action::Topmost)) {
            self.data.notes[i].topmost = !self.data.notes[i].topmost;
        }
        if ctx.input_mut(|v| consume(v, Action::CloseStickers)) {
            w.open = false;
            for other in self.studio.windows.values_mut() {
                other.open = false;
            }
        }
        let project = ctx.input_mut(|v| consume(v, Action::Project));
        let find = ctx.input_mut(|v| consume(v, Action::Find));
        let replace = ctx.input_mut(|v| consume(v, Action::Replace));
        // They are about this memo, and stay in its window.
        let open = matches!(w.mode, Mode::Sticker | Mode::Editor) && !self.data.notes[i].locked;
        if project && open {
            let screen = ctx.screen_rect();
            let corner = Pos2::new(screen.right() - 260., screen.bottom() - 34.);
            let at = Rect::from_min_size(corner.max(screen.min), Vec2::new(28., 28.));
            toggle_menu(ctx, w, MenuKind::Project, at);
        }
        if (find || replace) && open {
            Find::open(&mut w.find, &self.data.notes[i].document, replace);
        }
        // Leave Escape available for egui menu buttons, which close their own
        // menu state after this header handles the sticker shortcuts. The
        // cells of a table take it to end writing, and to be left: not while
        // the memo is folded or locked, and its text not shown.
        if ctx.input(|v| v.key_pressed(egui::Key::Escape) && v.modifiers.is_none())
            && !(open && self.data.notes[i].document.takes_escape())
        {
            if self.studio.tab_drag.source.is_some() {
                self.studio.tab_drag.clear();
                return;
            }
            // The find bar goes first; the memo stays.
            if let Some(bar) = &mut w.find {
                bar.escape();
                return;
            }
            if self
                .studio
                .drag
                .as_ref()
                .is_some_and(|d| d.note == i && d.carry.is_some())
            {
                self.studio.tab_drag.clear();
                let drag = self.studio.drag.take().unwrap();
                w.mode = drag.mode;
                w.place = Some(drag.origin);
                return;
            }
            if ctx.memory(|m| m.any_popup_open()) {
                ctx.memory_mut(|m| m.close_popup());
                return;
            }
            let now = ctx.input(|v| v.time);
            let old = self.desktop.last_escape.insert(ctx.viewport_id(), now);
            if old.is_some_and(|t| now - t < 0.8) {
                if self.data.notes[i].close_locked {
                    self.data.notes[i].document.status = CLOSE_LOCKED.into();
                } else {
                    w.open = false;
                }
            }
            w.help = false;
            w.menu = None;
            self.extra.picker = None;
        }
    }
    fn memo_header(
        &mut self,
        ui: &mut egui::Ui,
        i: usize,
        w: &mut Window,
        mode: Mode,
        engaged: bool,
        maximized: bool,
    ) {
        let context = ui.ctx().clone();
        let ctx = &context;
        ui.spacing_mut().item_spacing.x = 4.;
        ui.spacing_mut().button_padding = Vec2::new(6., 4.);
        ui.horizontal(|ui| {
            if mode == Mode::Sticker {
                if icon_button(ui, Icon::Plus, "새 스티커 메모").clicked() {
                    self.new_sticker();
                }
            } else {
                if icon_button(ui, Icon::Fold, "메모 접기").clicked() {
                    w.fold();
                }
                if icon_button(ui, Icon::Sticky, "스티커 노트로 전환").clicked() {
                    w.sticker();
                }
            }
            let gap = (ui.available_width() - header_controls(mode, engaged) as f32 * 32.).max(0.);
            let response = ui.add_sized(
                [gap, 28.],
                egui::Label::new(
                    RichText::new(if mode == Mode::Editor {
                        "메모 편집"
                    } else {
                        ""
                    })
                    .size(11.)
                    .color(MUTED),
                )
                .sense(Sense::click_and_drag()),
            );
            if response.drag_started()
                && mode == Mode::Sticker
                && self.studio.raw_date_drop != Some((i, ctx.input(|v| v.time)))
                && self.begin_sticker_drag(ctx, i, Mode::Sticker, false)
            {
                w.native.cancel();
            } else if response.drag_started() || response.drag_stopped() {
                w.native.start_drag(ctx);
            }
            if response.secondary_clicked() {
                open_menu(ctx, w);
            }
            // The header's gap is blank only in Sticker mode (Editor shows
            // "메모 편집" there), so this is the sticker's one unambiguous
            // empty area: double-clicking it toggles fullscreen, mirroring
            // the native title-bar gesture.
            if mode == Mode::Sticker && response.double_clicked() {
                w.native.cancel();
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
            }
            if engaged {
                let r = icon_button(ui, Icon::More, "더보기");
                if r.clicked() {
                    toggle_menu(ctx, w, MenuKind::More, r.rect);
                }
            }
            if engaged {
                let n = &self.data.notes[i];
                let tip = match n.date {
                    Some(d) if n.repeat.is_none() => format!("일정 · {}", d.format("%m.%d")),
                    Some(d) => format!("일정 · {} · {}", d.format("%m.%d"), n.repeat.describe(d)),
                    None => "일정 설정".into(),
                };
                let r = crate::icons::icon_button_drag(ui, Icon::Calendar, &tip).on_hover_text(
                    "클릭: 일정 설정 · 끌어서 캘린더의 날짜에 놓으면 그 날짜의 일정이 돼요",
                );
                self.drag_source(ui, &r, i, false);
                if r.clicked() {
                    self.open_schedule(i);
                } else if r.drag_started()
                    && mode == Mode::Sticker
                    && self.studio.raw_date_drop != Some((i, ctx.input(|v| v.time)))
                {
                    // Shown as the title-only sticker while it is carried; it
                    // comes back as the sticker, where it was.
                    if self.begin_sticker_drag(ctx, i, Mode::Sticker, true) {
                        w.native.cancel();
                        return;
                    }
                    w.mode = Mode::Title;
                    w.native.cancel();
                    w.native.start_drag(ctx);
                }
            }
            pin_button(ui, &mut self.data.notes[i].topmost);
            if mode == Mode::Sticker {
                let mut done = self.data.notes[i]
                    .done_on(self.extra.edit_occurrence.or(self.data.notes[i].date));
                let changed = ui
                    .add_sized([28., 28.], |ui: &mut egui::Ui| {
                        crate::ui::round_check(ui, &mut done, Some(INK.gamma_multiply(0.45)))
                    })
                    .on_hover_text("완료")
                    .changed();
                if changed {
                    self.done_at(
                        i,
                        self.extra.edit_occurrence.or(self.data.notes[i].date),
                        done,
                    );
                    self.extra.scope_owner = ctx.viewport_id();
                }
                if icon_button(ui, Icon::Fold, "제목 한 줄로 접기").clicked() {
                    w.fold();
                }
            }
            if engaged
                && mode == Mode::Editor
                && icon_button(
                    ui,
                    if maximized {
                        Icon::Restore
                    } else {
                        Icon::Maximize
                    },
                    if maximized {
                        "원래 크기로 복원"
                    } else {
                        "창 최대화"
                    },
                )
                .clicked()
            {
                w.native.cancel();
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
            }
            // Pin, done, fold and close stay on the idle sticker too.
            if engaged || mode == Mode::Sticker {
                if self.data.notes[i].close_locked {
                    // Locked from the right-click menu: only the menu closes it.
                    ui.scope(|ui| {
                        ui.disable();
                        icon_button(ui, Icon::Close, "창 닫기")
                            .on_disabled_hover_text(CLOSE_LOCKED);
                    });
                } else if icon_button(ui, Icon::Close, "창 닫기 · 메모는 유지").clicked() {
                    w.open = false;
                }
            }
        });
    }
}
/// Said when a close-locked memo window is asked to close by its X button,
/// Alt+F4 or a double Escape.
const CLOSE_LOCKED: &str = "닫기를 잠가 두었어요 · ⋯ 의 ‘이 메모 닫기’로 닫아요";
/// Whether a memo window's footer shows the format buttons above its tabs:
/// only the editor window does. A sticker's font, styles and opacity are in
/// on its panel ("더보기").
fn footer_tools(mode: Mode, engaged: bool) -> bool {
    engaged && mode == Mode::Editor
}
/// The id of the "글꼴" dialog's window (see [`crate::ui::dialog`]).
const FONT_DIALOG: &str = "font_dialog";
const FONT_DIALOG_SIZE: [f32; 2] = [520., 520.];
/// How many 28 px buttons (each with 4 px spacing before it) follow the gap
/// of a memo window's top bar, so they end exactly at its right edge. Keep in
/// step with [`App::memo_header`].
fn header_controls(mode: Mode, engaged: bool) -> usize {
    match (mode, engaged) {
        // More, schedule, always on top, done, fold, close.
        (Mode::Sticker, true) => 6,
        // Always on top, done, fold, close.
        (Mode::Sticker, false) => 4,
        // More, schedule, always on top, maximize, close.
        (_, true) => 5,
        // Always on top.
        (_, false) => 1,
    }
}
/// The project / linked-memo buttons on a sticker's tab row, and the space
/// between them and the window's right edge (the resize grip).
const CORNER_ICONS_W: f32 = 60.;
const CORNER_ICONS_GAP: f32 = 22.;
/// A shallow inner shadow keeps overlapping stickers readable without
/// reviving the large system shadow or adding transparent window margins.
fn paint_sticker_edge(ctx: &egui::Context, paper: Color32, radius: u8) {
    let rect = ctx.screen_rect();
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::new("sticker_edge"),
    ));
    let dark_paper = egui::Rgba::from(paper).intensity() < 0.18;
    for (inset, radius, opacity) in [(0., radius, 26), (1., radius.saturating_sub(1), 10)] {
        let color = if dark_paper {
            Color32::from_white_alpha(opacity)
        } else {
            Color32::from_black_alpha(opacity)
        };
        painter.rect_stroke(
            rect.shrink(inset),
            radius,
            egui::Stroke::new(1.0_f32, color),
            egui::StrokeKind::Inside,
        );
    }
}

/// Letters, hints and the caret on a memo of any color, in every theme.
pub(crate) fn paper_ink(ui: &mut egui::Ui, paper: Color32) {
    let v = ui.visuals_mut();
    v.override_text_color = Some(INK);
    v.text_cursor.stroke.color = INK;
    // Hints are halfway between the letters and this.
    v.widgets.noninteractive.weak_bg_fill = paper.to_opaque();
}

/// The look of what lies on a memo's paper, which is light in every theme.
pub(crate) fn paper_style(ui: &mut egui::Ui, paper: Color32) {
    paper_ink(ui, paper);
    let v = ui.visuals_mut();
    v.dark_mode = false;
    v.window_fill = Color32::from_rgb(255, 254, 250);
    v.panel_fill = paper;
    v.extreme_bg_color = paper;
    v.selection.bg_fill = Color32::from_rgb(250, 225, 180);
    v.widgets.inactive.bg_fill = paper;
    v.widgets.inactive.weak_bg_fill = Color32::from_white_alpha(65);
    v.widgets.hovered.weak_bg_fill = Color32::from_white_alpha(120);
    v.window_stroke = egui::Stroke::new(1.0_f32, Color32::from_gray(215));
}
fn pin_button(ui: &mut egui::Ui, value: &mut bool) {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(28.), Sense::click());
    if *value || response.hovered() {
        ui.painter().rect_filled(
            rect,
            6.,
            Color32::from_black_alpha(if *value { 20 } else { 8 }),
        );
    }
    crate::icons::paint_icon(
        ui.painter(),
        rect.shrink(5.),
        Icon::Pin,
        if *value {
            INK
        } else {
            INK.gamma_multiply(0.35)
        },
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, true, *value, "항상 위에")
    });
    let tip = format!(
        "항상 위에 · {}",
        crate::keys::combo(crate::keys::Action::Topmost)
    );
    if response.on_hover_text(tip).clicked() {
        *value = !*value;
    }
}
fn translucent(c: Color32, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (alpha * 255.).round() as u8)
}
/// Resize the color box from its right and bottom edges. The window origin
/// stays fixed, so pointer positions stay stable while the size follows.
fn swatch_resize(ctx: &egui::Context, ui: &egui::Ui, w: &mut Window) {
    let Some(inner) = ctx.input(|v| v.viewport().inner_rect) else {
        return;
    };
    let size = inner.size();
    let (pointer, down, pressed, shift) = ctx.input(|v| {
        (
            v.pointer.latest_pos(),
            v.pointer.primary_down(),
            v.pointer.primary_pressed(),
            v.modifiers.shift,
        )
    });
    let band = (size.min_elem() / 6.).clamp(2., 9.);
    let edge = |p: Pos2| (p.x >= size.x - band, p.y >= size.y - band);
    if let Some(p) = pointer {
        let (right, bottom) = edge(p);
        if w.swatch_drag.is_some() || right || bottom {
            ctx.set_cursor_icon(match (right, bottom) {
                (true, true) => egui::CursorIcon::ResizeNwSe,
                (true, false) => egui::CursorIcon::ResizeHorizontal,
                _ => egui::CursorIcon::ResizeVertical,
            });
        }
        if pressed && (right || bottom) {
            let axes = Vec2::new(f32::from(u8::from(right)), f32::from(u8::from(bottom)));
            w.swatch_drag = Some((size, p, axes));
        }
    }
    let Some((start, origin, axes)) = w.swatch_drag else {
        return;
    };
    if let Some(p) = pointer {
        let delta = (p - origin) * axes;
        let mut next = (start + delta).clamp(Vec2::splat(16.), Vec2::splat(640.));
        if shift {
            next = Vec2::splat(next.x.max(next.y));
        }
        if (next - size).length() > 0.5 {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(next));
        }
        w.swatch_size = next;
    }
    if !down {
        w.swatch_drag = None;
    }
    ui.ctx().request_repaint();
}
fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    Color32::from_rgb(
        (a.r() as f32 * (1. - t) + b.r() as f32 * t) as u8,
        (a.g() as f32 * (1. - t) + b.g() as f32 * t) as u8,
        (a.b() as f32 * (1. - t) + b.b() as f32 * t) as u8,
    )
}
/// A project's row, with a hash mark in its own color if it has one.
pub fn project_button(
    ui: &mut egui::Ui,
    name: &str,
    selected: bool,
    color: Option<Color32>,
) -> egui::Response {
    let tone = crate::ui::t(ui);
    let accent_color = crate::ui::accent(ui);
    let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.), Sense::click());
    if selected || r.hovered() {
        ui.painter().rect_filled(
            rect,
            6.,
            if selected {
                tone.accent_soft
            } else {
                tone.hover
            },
        );
    }
    ui.painter().text(
        egui::pos2(rect.left() + 17., rect.center().y),
        egui::Align2::CENTER_CENTER,
        "#",
        egui::FontId::proportional(14.),
        color.unwrap_or(if selected { accent_color } else { tone.faint }),
    );
    // One line, cut with "…": a long name never runs into the next row;
    // the whole name shows on hover.
    let galley = egui::WidgetText::from(egui::RichText::new(name).size(13.5).color(if selected {
        accent_color
    } else {
        tone.ink
    }))
    .into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        (rect.width() - 44.).max(10.),
        egui::TextStyle::Body,
    );
    let elided = galley.elided;
    ui.painter().galley(
        egui::pos2(rect.left() + 34., rect.center().y - galley.size().y / 2.),
        galley,
        tone.ink,
    );
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
    let r = if elided { r.on_hover_text(name) } else { r };
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}
#[cfg(test)]
mod tests {
    use super::*;
    /// One line written, and the button pressed with the caret still in it:
    /// the folded memo, its tab and the lists show that line, not "새 메모".
    #[test]
    fn a_line_just_written_names_the_memo_that_is_folded_or_closed() {
        // The buttons at the right of its top.
        for (x, folds) in [(344., true), (376., false)] {
            let mut a = App::sample(Local::now().date_naive());
            let i = a.new_sticker();
            let ctx = egui::Context::default();
            ctx.set_embed_viewports(false);
            let [press, release] = crate::picture::Camera::click(Pos2::new(x, 18.));
            for events in [
                vec![],
                vec![],
                vec![egui::Event::Text("우유 사기".into())],
                press,
                release,
                vec![],
            ] {
                egui::Context::set_immediate_viewport_renderer(move |ctx, window| {
                    let id = window.ids.this;
                    let mut input = egui::RawInput {
                        viewport_id: id,
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(400., 400.))),
                        ..Default::default()
                    };
                    input.viewports.entry(id).or_default().focused = Some(true);
                    if id == viewport(i) {
                        input.events = events.clone();
                    }
                    let mut draw = window.viewport_ui_cb;
                    let _ = ctx.run(input, |ctx| draw(ctx));
                });
                let _ = ctx.run(Default::default(), |ctx| {
                    a.studio.edge.main_blocked = true;
                    a.render_note_windows(ctx);
                });
            }
            assert_eq!(a.data.notes[i].body, "우유 사기");
            let w = &a.studio.windows[&i];
            assert_eq!((w.is_folded(), w.open), (folds, folds));
            assert_eq!(a.data.notes[i].title, "우유 사기");
        }
    }
    #[test]
    fn the_daily_memos_do_not_take_the_keyboard() {
        let today = daily_day(daily_now());
        let mut a = App::sample(today);
        a.desktop.daily_today = true;
        a.daily_today(&egui::Context::default());
        let open = a.studio.windows.values().filter(|w| w.open);
        assert!(open.clone().count() > 1);
        assert!(open.clone().all(|w| !w.focus), "nobody asked for them now");
    }
    #[test]
    fn a_long_project_name_stays_on_its_own_row() {
        let ctx = egui::Context::default();
        let long = "웹사이트 개편 — 디자인 시스템과 랜딩 페이지 전면 재작업";
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(186., 400.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::SidePanel::left("projects")
                    .exact_width(160.)
                    .show(ctx, |ui| {
                        project_button(ui, long, false, None);
                        project_button(ui, "분기 보고서", true, Some(Color32::RED));
                    });
            },
        );
        // (lines, cut, where) of each name.
        let rows: Vec<(usize, bool, egui::Rect)> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text != "#" => Some((
                    t.galley.rows.len(),
                    t.galley.elided,
                    t.visual_bounding_rect(),
                )),
                _ => None,
            })
            .collect();
        assert_eq!(rows.len(), 2, "{rows:?}");
        let (first, second) = (rows[0], rows[1]);
        assert_eq!((first.0, first.1), (1, true), "one line, cut with …");
        assert!(
            first.2.bottom() <= second.2.top(),
            "no overlap: {:?} {:?}",
            first.2,
            second.2
        );
        assert_eq!((second.0, second.1), (1, false), "a short name is whole");
    }
    #[test]
    fn only_a_floating_area_keeps_a_window_built() {
        let ctx = egui::Context::default();
        let run = |tools: bool| {
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| ui.label("본문"));
                if tools {
                    egui::Area::new(egui::Id::new("picture_tools"))
                        .show(ctx, |ui| ui.label("100%"));
                }
            });
        };
        run(false);
        assert!(!floating_area_shown(&ctx), "panels alone");
        run(true);
        assert!(floating_area_shown(&ctx), "the picture toolbar");
        run(false);
        run(false);
        assert!(!floating_area_shown(&ctx), "toolbar gone");
    }
    #[test]
    fn input_keeps_a_window_built() {
        let a = App::sample(Local::now().date_naive());
        let ctx = egui::Context::default();
        let busy = |events: Vec<egui::Event>| {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut busy = false;
            let _ = ctx.run(input, |ctx| busy = a.window_busy(ctx));
            busy
        };
        busy(vec![]);
        assert!(!busy(vec![]), "nothing happening");
        assert!(
            busy(vec![egui::Event::PointerMoved(egui::pos2(5., 5.))]),
            "the pointer moves in it"
        );
        assert!(
            busy(vec![egui::Event::PointerGone]),
            "the pointer leaves it"
        );
        assert!(!busy(vec![]));
        assert!(
            busy(vec![egui::Event::Text("가".into())]),
            "typing reaches it"
        );
        // It got another size, and shows a picture for the old one.
        assert!(!busy(vec![]));
        let stale = egui::Id::new("eframe_stale").with(egui::ViewportId::ROOT);
        ctx.data_mut(|d| d.insert_temp(stale, true));
        assert!(busy(vec![]));
        ctx.data_mut(|d| d.insert_temp(stale, false));
        assert!(!busy(vec![]));
    }
    #[test]
    fn a_window_rests_only_when_nothing_concerns_it() {
        let quiet = Quiet {
            since_drawn: 0.1,
            ..Quiet::default()
        };
        assert!(may_rest(quiet), "pointer elsewhere, nothing changed");
        for (what, q) in [
            (
                "its own input, menu or drag",
                Quiet {
                    busy: true,
                    ..quiet
                },
            ),
            (
                "pointer close by",
                Quiet {
                    pointer_near: true,
                    ..quiet
                },
            ),
            (
                "data changed",
                Quiet {
                    changed: true,
                    ..quiet
                },
            ),
            (
                "built too long ago",
                Quiet {
                    since_drawn: REST_MAX,
                    ..quiet
                },
            ),
            (
                "never built",
                Quiet {
                    since_drawn: f64::INFINITY,
                    ..quiet
                },
            ),
            (
                "clock went back",
                Quiet {
                    since_drawn: -1.,
                    ..quiet
                },
            ),
        ] {
            assert!(!may_rest(q), "{what}");
        }
        // Another window is held: nothing but what concerns this one counts.
        let held = Quiet {
            held: Held::Other,
            pointer_near: true,
            since_drawn: 3.,
            ..quiet
        };
        assert!(may_rest(held));
        assert!(!may_rest(Quiet {
            held: Held::This,
            pointer_near: false,
            ..held
        }));
        assert!(!may_rest(Quiet { busy: true, ..held }));
        assert!(!may_rest(Quiet {
            changed: true,
            ..held
        }));
        assert!(!may_rest(Quiet {
            since_drawn: f64::INFINITY,
            ..held
        }));
        let w = Window::new(Mode::Sticker);
        assert_eq!(
            w.drawn_at,
            f64::NEG_INFINITY,
            "a new window is built at once"
        );
        assert!(w.native.idle());
    }
    #[test]
    fn normal_fold_and_title_to_sticker_are_distinct() {
        let mut w = Window::new(Mode::Editor);
        w.fold();
        assert_eq!(w.mode, Mode::Title);
        w.fold();
        assert_eq!(w.mode, Mode::Swatch);
        w.fold();
        assert_eq!(w.mode, Mode::Editor);
        w.fold();
        w.sticker();
        assert_eq!(w.mode, Mode::Sticker);
        w.fold();
        assert_eq!(w.mode, Mode::Title);
        w.fold();
        assert_eq!(w.mode, Mode::Swatch);
        w.fold();
        assert_eq!(w.mode, Mode::Sticker);
    }
    #[test]
    fn explicit_editor_retains_sticker_restore_intent() {
        let mut w = Window::new(Mode::Sticker);
        w.skip_title = true;
        w.edit();
        assert_eq!(w.mode, Mode::Editor);
        w.fold();
        assert_eq!(w.mode, Mode::Swatch);
        w.fold();
        assert_eq!(w.mode, Mode::Sticker);
    }
    #[test]
    fn adding_stickers_keeps_existing_windows_and_notes_independent() {
        let mut a = App::sample(Local::now().date_naive());
        let old = a.data.notes.len();
        let first = a.new_sticker();
        let second = a.new_sticker();
        assert_ne!(viewport(first), viewport(second));
        a.data.notes[first].body = "첫 번째".into();
        a.data.notes[second].body = "두 번째".into();
        a.studio.windows.get_mut(&first).unwrap().fold();
        assert_eq!(a.studio.windows[&second].mode, Mode::Sticker);
        assert_eq!(a.data.notes.len(), old + 2);
        a.studio.windows.get_mut(&first).unwrap().open = false;
        assert_eq!(a.data.notes[first].body, "첫 번째");
        assert!(a.studio.windows[&second].open);
    }
    #[test]
    fn reopening_a_closed_viewport_reapplies_saved_size_without_resizing_live_windows() {
        let mut studio = Studio::default();
        studio.open(0, None);
        let w = studio.windows.get_mut(&0).unwrap();
        w.sticker();
        w.sticker_size = Vec2::new(410., 370.);
        w.applied = Some((Mode::Sticker, false));
        w.open = false;
        studio.open(0, None);
        let w = studio.windows.get_mut(&0).unwrap();
        w.sticker();
        assert!(w.applied.is_none());
        assert_eq!(w.size(), Vec2::new(410., 370.));
        w.applied = Some((Mode::Editor, false));
        studio.open(0, None);
        assert_eq!(studio.windows[&0].applied, Some((Mode::Editor, false)));
    }
    #[test]
    fn a_shortcut_given_twice_is_named() {
        let mut a = App::sample(Local::now().date_naive());
        for other in [0, 1] {
            a.shortcuts[2] = a.shortcuts[other].clone();
            a.apply_shortcuts();
            assert!(
                a.hotkey_status.contains("새 스티커 메모"),
                "{}",
                a.hotkey_status
            );
        }
    }
    #[test]
    fn ctrl_f_in_the_main_window_puts_the_cursor_in_the_search_box() {
        let mut a = App::sample(Local::now().date_naive());
        // Any page, settings open, sidebar folded to its icons.
        a.page = 5;
        a.settings = true;
        a.sidebar = crate::sidebar::Sidebar::new(0., 200.);
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::F,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::CTRL,
            }],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| a.main_shortcuts(ctx));
        assert!(a.focus_search && !a.settings);
        assert!(!a.sidebar.hidden(), "the search box is shown");
        assert_eq!(a.page, 5, "the page stays");
        // There is no global search shortcut any more.
        assert_eq!(a.shortcuts.len(), crate::shortcut_settings::GLOBAL.len());
        assert!(!crate::shortcut_settings::GLOBAL
            .iter()
            .any(|n| n.contains("검색")));
    }
    #[test]
    fn a_calendar_drag_memo_closed_blank_is_erased_and_a_written_one_stays() {
        let mut a = App::sample(Local::now().date_naive());
        let blank = a.new_sticker();
        let written = a.new_sticker();
        let plain = a.new_sticker();
        a.drafts = vec![blank, written];
        // Still open: nothing happens.
        a.drop_blank_drafts();
        assert_eq!(a.drafts, vec![blank, written]);
        a.data.notes[written].title = "회의".into();
        for i in [blank, written, plain] {
            a.studio.windows.get_mut(&i).unwrap().open = false;
        }
        let before = crate::lists::CHANGES.load(std::sync::atomic::Ordering::Relaxed);
        a.drop_blank_drafts();
        assert!(a.data.notes[blank].purged && a.data.notes[blank].deleted);
        assert!(
            crate::lists::CHANGES.load(std::sync::atomic::Ordering::Relaxed) > before,
            "cached lists drop the erased memo at once"
        );
        assert!(!a.studio.windows.contains_key(&blank));
        assert!(!a.data.notes[written].deleted, "a memo with a title stays");
        assert!(!a.data.notes[plain].deleted, "only calendar drag memos");
        assert!(a.drafts.is_empty());
        // Body text alone also keeps it.
        let body = a.new_sticker();
        a.drafts = vec![body];
        a.data.notes[body].body = "내용".into();
        a.studio.windows.get_mut(&body).unwrap().open = false;
        a.drop_blank_drafts();
        assert!(!a.data.notes[body].deleted);
    }
    #[test]
    fn a_new_memo_for_a_day_closed_blank_is_gone_from_every_list() {
        let today = Local::now().date_naive();
        let mut a = App::sample(today);
        // '+ 이 날짜에 스티커' (or the day's +) and '+ 새 일정'.
        let sticker = a.new_sticker_on(today);
        let schedule = a.new_schedule(today);
        assert_eq!(a.data.notes[sticker].date, Some(today));
        assert_eq!(a.data.notes[schedule].date, Some(today));
        assert_eq!(a.studio.windows[&schedule].mode, Mode::Editor);
        assert!(a.calendar_matches(&a.data.notes[sticker], today));
        for i in [sticker, schedule] {
            a.studio.windows.get_mut(&i).unwrap().open = false;
        }
        a.drop_blank_drafts();
        for i in [sticker, schedule] {
            let n = &a.data.notes[i];
            assert!(n.purged && n.deleted, "erased for good");
            assert!(!a.visible(i), "out of the calendar and the memo lists");
            assert!(!a.studio.windows.contains_key(&i));
        }
        assert!(
            !a.data.notes.iter().any(|n| n.deleted && !n.purged),
            "nothing goes to the trash"
        );
        assert!(a.drafts.is_empty());
        // Shown in a list's preview it can still be written there.
        let shown = a.new_schedule(today);
        a.studio.windows.get_mut(&shown).unwrap().open = false;
        a.catalog.selected = Some(shown);
        a.drop_blank_drafts();
        assert!(!a.data.notes[shown].purged);
        a.catalog.selected = Some(0);
        a.drop_blank_drafts();
        assert!(a.data.notes[shown].purged);
        // Written in, then closed: it stays, and later closes keep it.
        let kept = a.new_schedule(today);
        a.data.notes[kept].title = "회의".into();
        a.studio.windows.get_mut(&kept).unwrap().open = false;
        a.drop_blank_drafts();
        assert!(!a.data.notes[kept].deleted && a.drafts.is_empty());
    }
    #[test]
    fn closing_empty_bodies_preserves_tab_names_and_tab_trash() {
        let today = Local::now().date_naive();
        let mut a = App::sample(today);
        let renamed = a.new_sticker_on(today);
        a.data.notes[renamed].document.tabs[0].title = "회의 안건".into();
        let added = a.new_sticker_on(today);
        a.data.notes[added].document.add_tab();
        let trashed = a.new_sticker_on(today);
        let doc = &mut a.data.notes[trashed].document;
        doc.add_tab();
        doc.tabs[1].title = "다음 회의".into();
        doc.delete_tab(1);
        for i in [renamed, added, trashed] {
            a.studio.windows.get_mut(&i).unwrap().open = false;
        }
        a.drop_blank_drafts();
        for i in [renamed, added, trashed] {
            assert!(!a.data.notes[i].deleted);
        }
        assert_eq!(a.data.notes[trashed].document.trash[0].title, "다음 회의");
    }
    #[test]
    fn quitting_erases_a_new_memo_left_blank_and_keeps_its_written_neighbour() {
        let today = Local::now().date_naive();
        let mut a = App::sample(today);
        let blank = a.new_sticker_on(today);
        let written = a.new_sticker_on(today);
        a.data.notes[written].body = "내용".into();
        a.close_blank_drafts();
        assert!(a.data.notes[blank].purged);
        assert!(!a.data.notes[written].deleted);
        assert!(
            a.studio.windows[&written].open,
            "a written sticker still reopens after a restart"
        );
        assert_eq!(a.drafts, vec![written]);
    }
    #[test]
    fn choosing_the_page_behind_the_settings_leaves_the_settings() {
        let mut a = App::sample(Local::now().date_naive());
        a.page = 0;
        a.settings = true;
        a.open_page(0);
        assert!(
            !a.settings && a.page == 0,
            "내 작업실 again shows 내 작업실"
        );
        a.settings = true;
        a.open_page(4);
        assert!(!a.settings && a.page == 4);
    }
    #[test]
    fn unchecked_single_note_cannot_expose_stale_completion_time() {
        let mut a = App::sample(Local::now().date_naive());
        a.data.notes[0].completed = Some(Local::now().naive_local());
        a.data.notes[0].done = false;
        assert!(a.editor_completion().is_none());
        a.data.notes[0].done = true;
        assert!(a.editor_completion().is_some());
    }
}
#[cfg(test)]
mod occurrence_window_tests {
    use super::*;
    #[test]
    fn open_editor_follows_rescheduled_period_occurrence() {
        let start = NaiveDate::from_ymd_opt(2026, 11, 9).unwrap();
        let mut n = Note::new("기간", Some(start), 0);
        n.duration = 3;
        let selected = start + chrono::Duration::days(1);
        let mut w = Window::new(Mode::Editor);
        w.schedule_start = Some(start);
        w.occurrence = Some(selected);
        n.move_start(start + chrono::Duration::days(5));
        w.reconcile(&n);
        assert_eq!(w.occurrence, Some(selected + chrono::Duration::days(5)));
        n.duration = 1;
        w.reconcile(&n);
        assert_eq!(w.schedule_start, n.date);
    }
}
#[cfg(test)]
mod arrangement_tests {
    use super::*;
    #[test]
    fn future_deadlines_are_opened_and_completed_ones_are_excluded() {
        let day = Local::now().date_naive();
        let mut app = App::sample(day);
        app.data.notes[0].date = Some(day + chrono::Duration::days(20));
        app.data.notes[0].deadline = true;
        assert!(app.daily_due(day).contains(&0));
        app.data.notes[0].done = true;
        assert!(!app.daily_due(day).contains(&0));
    }
    #[test]
    fn completion_closes_only_when_enabled_and_rearranges_in_visual_order() {
        let mut app = App::sample(Local::now().date_naive());
        for i in 0..3 {
            app.open_sticker(i, None);
        }
        app.studio.windows.get_mut(&1).unwrap().last_pos = Some(Pos2::new(800., 300.));
        app.studio.windows.get_mut(&2).unwrap().last_pos = Some(Pos2::new(800., 100.));
        let ctx = egui::Context::default();
        app.prefs.close_completed_sticker = false;
        app.completed_stickers.push(0);
        app.finish_completed_stickers(&ctx);
        assert!(app.studio.windows[&0].open);
        app.prefs.close_completed_sticker = true;
        app.prefs.rearrange_completed_stickers = true;
        app.completed_stickers.push(0);
        app.finish_completed_stickers(&ctx);
        assert!(!app.studio.windows[&0].open);
        app.apply_arrangement(&ctx);
        assert_eq!(app.studio.windows[&1].mode, Mode::Title);
        assert_eq!(app.studio.windows[&2].mode, Mode::Title);
        assert!(app.studio.windows[&2].place.unwrap().y < app.studio.windows[&1].place.unwrap().y);
    }
    #[test]
    fn completion_layout_waits_for_the_last_effect_even_if_undone() {
        let mut app = App::sample(Local::now().date_naive());
        for i in 0..3 {
            app.open_sticker(i, None);
        }
        app.prefs.close_completed_sticker = true;
        app.prefs.rearrange_completed_stickers = true;
        let ctx = egui::Context::default();
        app.studio.windows.get_mut(&1).unwrap().reward = Some(reward::Reward::new(0., 1, true, 1));
        app.completed_stickers.extend([0, 1]);
        app.finish_completed_stickers(&ctx);
        assert!(!app.studio.windows[&0].open);
        assert!(app.studio.windows[&1].open);
        assert!(app.arrange.is_none());
        app.studio.windows.get_mut(&1).unwrap().reward = None;
        app.finish_completed_stickers(&ctx);
        app.apply_arrangement(&ctx);
        assert_eq!(app.studio.windows[&1].mode, Mode::Title);
        assert_eq!(app.studio.windows[&2].mode, Mode::Title);
    }
    #[test]
    fn daily_auto_open_keeps_undated_stickers_open() {
        let today = daily_day(daily_now());
        let mut app = App::sample(today);
        app.data.notes[0].date = None;
        app.open_sticker(0, None);
        app.desktop.daily_today = true;
        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            app.daily_today(ctx);
            app.apply_arrangement(ctx);
        });
        assert!(app.studio.windows[&0].open);
        assert_eq!(app.data.notes[0].date, None);
        app.desktop.daily_shown = Some(today - chrono::Duration::days(1));
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            app.daily_today(ctx);
            app.apply_arrangement(ctx);
        });
        assert!(app.studio.windows[&0].open);
        assert_eq!(app.data.notes[0].date, None);
    }

    #[test]
    fn daily_memos_roll_over_at_five_and_pick_open_past_and_today() {
        let at = |d: u32, h: u32, m: u32| {
            NaiveDate::from_ymd_opt(2026, 11, d)
                .unwrap()
                .and_hms_opt(h, m, 0)
                .unwrap()
        };
        let d = |day: u32| NaiveDate::from_ymd_opt(2026, 11, day).unwrap();
        assert_eq!(daily_day(at(12, 4, 59)), d(11));
        assert_eq!(daily_day(at(12, 5, 0)), d(12));
        let mut a = App::sample(d(11));
        let all = a.daily_due(d(12));
        // Sample memos of the 11th are still open; the 12th's memo is due.
        assert!(all.contains(&0) && all.contains(&2));
        a.done(0, true);
        assert!(!a.daily_due(d(12)).contains(&0));
        // Memos for later days are not shown early.
        assert!(!a.daily_due(d(11)).contains(&2));
    }
    #[test]
    fn right_layout_stacks_from_top_right_and_wraps_into_a_new_column() {
        let area = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000., 300.));
        let sizes = [
            Vec2::new(200., 120.),
            Vec2::new(150., 120.),
            Vec2::new(180., 120.),
        ];
        let p = plan(Layout::Right, area, &sizes);
        assert_eq!(p[0], Pos2::new(1000. - 14. - 200., 14.));
        assert_eq!(p[1], Pos2::new(1000. - 14. - 150., 14. + 120. + 8.));
        // The third does not fit vertically and starts a column to the left.
        assert_eq!(p[2].y, 14.);
        assert!(p[2].x + 180. <= p[0].x);
    }
    #[test]
    fn left_and_cascade_layouts_stay_inside_the_work_area() {
        let area = Rect::from_min_size(Pos2::new(-1280., 0.), Vec2::new(1280., 700.));
        let sizes = vec![Vec2::splat(48.); 20];
        for layout in [Layout::Left, Layout::Cascade] {
            for (pos, size) in plan(layout, area, &sizes).into_iter().zip(&sizes) {
                assert!(
                    area.contains_rect(Rect::from_min_size(pos, *size)),
                    "{layout:?} {pos:?}"
                );
            }
        }
    }
    #[test]
    fn folding_arrangement_changes_every_open_sticker_and_places_it() {
        let mut a = App::sample(Local::now().date_naive());
        let first = a.new_sticker();
        let second = a.new_sticker();
        a.arrange = Some(Arrange {
            left_out: 0,
            preserve_sticker_order: false,
            layout: Layout::Right,
            fold: Some(Mode::Swatch),
            screen: edge::Screen::sample(
                Rect::from_min_size(Pos2::ZERO, Vec2::new(1600., 900.)),
                1.,
            ),
        });
        a.apply_arrangement(&egui::Context::default());
        for i in [first, second] {
            let w = &a.studio.windows[&i];
            assert_eq!(w.mode, Mode::Swatch);
            assert!(w.place.is_some());
        }
        assert!(a.arrange.is_none());
    }
    #[test]
    fn the_top_bar_buttons_end_at_the_right_edge_down_to_the_smallest_sticker() {
        let mut a = App::sample(Local::now().date_naive());
        let ctx = egui::Context::default();
        // The editor window is at least 480 wide.
        for (width, mode, engaged) in [STICKER_MIN.x, 360., 600.]
            .into_iter()
            .flat_map(|x| [(x, Mode::Sticker, true), (x, Mode::Sticker, false)])
            .chain(
                [480., 700.]
                    .into_iter()
                    .flat_map(|x| [(x, Mode::Editor, true), (x, Mode::Editor, false)]),
            )
        {
            {
                let mut w = Window::new(mode);
                let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 300.));
                let mut ends = (0., 0.);
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ctx| {
                        // The sticker's top bar: 10 px margins.
                        egui::CentralPanel::default()
                            .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(10, 4)))
                            .show(ctx, |ui| {
                                let right = ui.max_rect().right();
                                let bar = ui
                                    .scope(|ui| a.memo_header(ui, 0, &mut w, mode, engaged, false))
                                    .response
                                    .rect;
                                ends = (bar.right(), right);
                            });
                    },
                );
                assert!(
                    (ends.0 - ends.1).abs() < 1.,
                    "{width} {mode:?} engaged {engaged}: {ends:?}"
                );
            }
        }
    }
    #[test]
    fn a_sticker_footer_has_no_format_buttons_and_the_editor_window_keeps_them() {
        assert!(!footer_tools(Mode::Sticker, true));
        assert!(!footer_tools(Mode::Sticker, false));
        assert!(footer_tools(Mode::Editor, true));
        assert!(!footer_tools(Mode::Editor, false));
        // The editor window is never narrower than this: one row.
        assert_eq!(crate::composer::footer_tools_height(480. - 18.), 28.);
    }
    #[test]
    fn a_close_locked_sticker_ignores_its_x_button() {
        for close_locked in [false, true] {
            let mut a = App::sample(Local::now().date_naive());
            a.data.notes[0].close_locked = close_locked;
            let mut w = Window::new(Mode::Sticker);
            let ctx = egui::Context::default();
            let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(360., 200.));
            // The close button ends the top bar (10 px margins, 28 px buttons).
            let x = Pos2::new(360. - 10. - 14., 4. + 14.);
            let button = |pressed| egui::Event::PointerButton {
                pos: x,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            for events in [
                vec![],
                vec![egui::Event::PointerMoved(x)],
                vec![button(true)],
                vec![button(false)],
            ] {
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default()
                            .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(10, 4)))
                            .show(ctx, |ui| {
                                a.memo_header(ui, 0, &mut w, Mode::Sticker, true, false);
                            });
                    },
                );
            }
            assert_eq!(w.open, close_locked, "close_locked {close_locked}");
        }
    }
    #[test]
    fn the_font_dialog_applies_on_enter_and_leaves_the_memo_on_escape() {
        let mut a = App::sample(Local::now().date_naive());
        let ctx = egui::Context::default();
        let key = |key| {
            vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }]
        };
        let run = |a: &mut App, events: Vec<egui::Event>, open: bool| {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200., 800.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    if open {
                        a.open_font_dialog(ctx, 0);
                    }
                    a.font_dialog_window(ctx);
                },
            );
        };
        let pick = |a: &mut App| {
            let d = a.studio.font_dialog.as_mut().expect("the dialog is open");
            assert_eq!(d.note, 0);
            d.choice.font_name = "굴림".into();
            d.choice.format.bold = true;
        };
        let before = a.data.notes[0].document.font_name.clone();
        assert_ne!(before, "굴림");
        run(&mut a, vec![], true);
        pick(&mut a);
        run(&mut a, vec![], false);
        assert!(a.studio.font_dialog.is_some(), "stays open until answered");
        run(&mut a, key(egui::Key::Escape), false);
        assert!(a.studio.font_dialog.is_none());
        assert_eq!(a.data.notes[0].document.font_name, before);
        assert!(!a.data.notes[0].document.format.bold);
        run(&mut a, vec![], true);
        pick(&mut a);
        run(&mut a, key(egui::Key::Enter), false);
        assert!(a.studio.font_dialog.is_none());
        assert_eq!(a.data.notes[0].document.font_name, "굴림");
        assert!(a.data.notes[0].document.format.bold);
    }
}

#[cfg(test)]
mod new_memo_placement_tests {
    use super::*;

    fn area() -> Rect {
        Rect::from_min_size(Pos2::new(1920., 0.), Vec2::new(1920., 1040.))
    }

    #[test]
    fn new_memos_stack_down_the_right_edge_then_start_a_column_to_the_left() {
        let size = Vec2::new(360., 360.);
        let mut open: Vec<Rect> = vec![];
        let mut at = vec![];
        for _ in 0..4 {
            let p = right_slot(area(), size, &open);
            at.push(p);
            open.push(Rect::from_min_size(p, size));
        }
        // The right edge of the monitor, below one another with a gap.
        assert_eq!(at[0], Pos2::new(1920. + 1920. - 14. - 360., 14.));
        assert_eq!(at[1].x, at[0].x);
        assert_eq!(at[1].y, at[0].y + 360. + 8.);
        // A third does not fit below (14 + 3 * 368 > 1040): a new column starts.
        assert!(at[2].x < at[0].x && at[2].y == 14.);
        assert_eq!(at[3].x, at[2].x);
        assert_eq!(at[3].y, at[2].y + 360. + 8.);
        for (i, a) in open.iter().enumerate() {
            for b in &open[i + 1..] {
                assert!(!a.intersects(*b), "windows must not overlap");
            }
        }
    }

    #[test]
    fn a_memo_moved_by_the_user_reopens_where_it_was_left() {
        let today = chrono::Local::now().date_naive();
        let mut a = App::sample(today);
        a.desktop.new_right = true;
        let i = a.new_sticker();
        // Shown once in its right-aligned place, dragged away, then closed.
        {
            let w = a.studio.windows.get_mut(&i).unwrap();
            w.center = false;
            w.last_pos = Some(Pos2::new(500., 300.));
            w.open = false;
        }
        a.open_sticker(i, None);
        let w = &a.studio.windows[&i];
        assert!(w.open && !w.center, "not placed again like a new memo");
        assert_eq!(w.place, Some(Pos2::new(500., 300.)));
        assert_eq!(w.mode, Mode::Sticker);
        // Reopening an open window does not move it.
        a.studio.windows.get_mut(&i).unwrap().place = None;
        a.open_sticker(i, None);
        assert_eq!(a.studio.windows[&i].place, None);
        // A memo never shown still takes a new-memo place.
        let j = a.new_sticker();
        let w = &a.studio.windows[&j];
        assert!(w.center && w.place.is_none());
    }

    #[test]
    fn a_memo_closed_in_the_middle_leaves_its_place_for_the_next_one() {
        let size = Vec2::new(360., 300.);
        let first = Rect::from_min_size(right_slot(area(), size, &[]), size);
        let third = Rect::from_min_size(Pos2::new(first.min.x, first.max.y + 8. + 308.), size);
        // The second one was closed: the next goes where it was.
        let p = right_slot(area(), size, &[first, third]);
        assert_eq!(p, Pos2::new(first.min.x, first.max.y + 8.));
    }

    #[test]
    fn windows_on_another_monitor_do_not_count() {
        let size = Vec2::new(360., 360.);
        let elsewhere = Rect::from_min_size(Pos2::new(1500., 14.), size);
        assert_eq!(
            right_slot(area(), size, &[elsewhere]),
            Pos2::new(1920. + 1920. - 14. - 360., 14.)
        );
    }

    #[test]
    fn new_stickers_use_the_size_from_the_settings_and_open_on_the_right_by_default() {
        let mut app = App::sample(Local::now().date_naive());
        assert!(app.desktop.new_right, "right alignment is on by default");
        assert_eq!(app.desktop.new_monitor, None);
        app.desktop.sticker_size = Vec2::new(500., 420.);
        let i = app.new_sticker();
        assert_eq!(app.studio.windows[&i].sticker_size, Vec2::new(500., 420.));
    }

    #[test]
    fn the_new_memo_settings_are_saved_and_restored() {
        let mut app = App::sample(Local::now().date_naive());
        app.desktop.new_monitor = Some(1);
        app.desktop.new_right = false;
        let rec = crate::storage::SettingsRec {
            new_monitor: app.desktop.new_monitor,
            new_right: app.desktop.new_right,
            ..Default::default()
        };
        let json = serde_json::to_string(&rec).unwrap();
        let back: crate::storage::SettingsRec = serde_json::from_str(&json).unwrap();
        assert_eq!((back.new_monitor, back.new_right), (Some(1), false));
        // Settings saved before these options existed: right alignment on.
        let old: crate::storage::SettingsRec = serde_json::from_str("{}").unwrap();
        assert!(old.new_right && old.new_monitor.is_none());
    }
}

#[cfg(test)]
mod size_window_tests {
    use super::*;

    fn frame(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) {
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200., 800.))),
                events,
                ..Default::default()
            },
            |ctx| app.size_probe_window(ctx),
        );
    }
    fn escape() -> Vec<egui::Event> {
        vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }]
    }

    #[test]
    fn closing_the_size_window_enters_its_size_in_the_settings() {
        let mut app = App::sample(Local::now().date_naive());
        let ctx = egui::Context::default();
        app.desktop.sticker_size = Vec2::splat(360.);
        app.desktop.size_probe = true;
        // Nothing happens while it is open and untouched.
        frame(&mut app, &ctx, vec![]);
        assert!(app.desktop.size_probe);
        assert_eq!(app.desktop.sticker_size, Vec2::splat(360.));
        // The user dragged it to this size; the last drawn size is kept.
        app.desktop.size_probe_last = Some(Vec2::new(612.4, 333.6));
        frame(&mut app, &ctx, escape());
        assert!(!app.desktop.size_probe, "it closes");
        assert_eq!(app.desktop.sticker_size, Vec2::new(612., 334.));
        // Sizes outside the limits of the sliders are brought inside them.
        app.desktop.size_probe = true;
        app.desktop.size_probe_last = Some(Vec2::new(1500., 100.));
        frame(&mut app, &ctx, escape());
        assert_eq!(app.desktop.sticker_size, Vec2::new(900., 220.));
    }

    #[test]
    fn closing_the_color_box_window_sets_the_size_folds_start_with() {
        let mut app = App::sample(Local::now().date_naive());
        let ctx = egui::Context::default();
        assert_eq!(app.desktop.swatch_size, Vec2::splat(SWATCH_SIZE));
        app.desktop.swatch_probe = true;
        let run = |app: &mut App, events| {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200., 800.))),
                    events,
                    ..Default::default()
                },
                |ctx| app.swatch_probe_window(ctx),
            );
        };
        run(&mut app, vec![]);
        assert!(app.desktop.swatch_probe, "stays open until closed");
        app.desktop.swatch_probe_last = Some(Vec2::new(80.4, 30.));
        run(&mut app, escape());
        assert!(!app.desktop.swatch_probe);
        assert_eq!(app.desktop.swatch_size, Vec2::new(80., 30.));
        // Out of range sizes come inside it.
        app.desktop.swatch_probe = true;
        app.desktop.swatch_probe_last = Some(Vec2::new(4., 900.));
        run(&mut app, escape());
        assert_eq!(app.desktop.swatch_size, Vec2::new(SWATCH_MIN, SWATCH_MAX));
        // A memo folded into the box takes that size, also after its box
        // was resized before.
        let mut w = Window::new(Mode::Title);
        w.swatch_default = Vec2::new(80., 30.);
        w.swatch_size = Vec2::splat(200.);
        w.fold();
        assert_eq!((w.mode, w.size()), (Mode::Swatch, Vec2::new(80., 30.)));
    }
    #[test]
    fn leaving_out_the_color_box_folds_only_to_the_title_line_and_back() {
        let mut w = Window::new(Mode::Sticker);
        w.skip_swatch = true;
        w.fold();
        assert_eq!(w.mode, Mode::Title);
        w.fold();
        assert_eq!(w.mode, Mode::Sticker);
        // Without it: the title line, the color box, then back.
        w.skip_swatch = false;
        w.fold();
        w.fold();
        assert_eq!(w.mode, Mode::Swatch);
        w.fold();
        assert_eq!(w.mode, Mode::Sticker);
    }
    #[test]
    fn the_fold_settings_are_saved_and_older_saves_keep_the_magnets_on() {
        use crate::storage::SettingsRec;
        let load = |rec: &SettingsRec| {
            let json = serde_json::to_string(rec).unwrap();
            let back: SettingsRec = serde_json::from_str(&json).unwrap();
            let mut d = crate::desktop::Desktop::default();
            back.write_desktop(&mut d);
            d
        };
        let old: SettingsRec = serde_json::from_str("{}").unwrap();
        let d = load(&old);
        assert!(d.magnet && !d.skip_swatch);
        assert_eq!(d.magnet_pt, crate::magnet::SNAP);
        assert_eq!(d.swatch_size, Vec2::splat(SWATCH_SIZE));
        let mut app = App::sample(Local::now().date_naive());
        app.desktop.skip_swatch = true;
        app.desktop.swatch_size = Vec2::new(70., 40.);
        app.desktop.magnet = false;
        app.desktop.magnet_pt = 20.;
        let mut rec = SettingsRec::default();
        rec.read_desktop(&app.desktop);
        let d = load(&rec);
        assert!(d.skip_swatch && !d.magnet);
        assert_eq!((d.swatch_size, d.magnet_pt), (Vec2::new(70., 40.), 20.));
        // Both steps skipped (a file edited by hand): the color box stays.
        rec.skip_title = true;
        let d = load(&rec);
        assert!(d.skip_title && !d.skip_swatch);
    }
    #[test]
    fn only_stickers_and_folded_memos_on_screen_come_to_the_front() {
        let mut app = App::sample(Local::now().date_naive());
        for (k, mode, open) in [
            (0, Mode::Sticker, true),
            (1, Mode::Title, true),
            (2, Mode::Swatch, true),
            (3, Mode::Editor, true),
            (4, Mode::Sticker, false),
            (5, Mode::Sticker, true),
        ] {
            let mut w = Window::new(mode);
            w.open = open;
            // The last one was never drawn: no window yet.
            w.hwnd = (k != 5).then_some(100 + k as isize);
            app.studio.windows.insert(k, w);
        }
        assert_eq!(app.memo_windows(), vec![100, 101, 102]);
        // On by default, also for saves made before it; it can be turned off.
        use crate::storage::SettingsRec;
        let mut d = crate::desktop::Desktop::default();
        assert!(d.memo_front);
        let old: SettingsRec = serde_json::from_str("{}").unwrap();
        old.write_desktop(&mut d);
        assert!(d.memo_front);
        d.memo_front = false;
        let mut rec = SettingsRec::default();
        rec.read_desktop(&d);
        let mut back = crate::desktop::Desktop::default();
        rec.write_desktop(&mut back);
        assert!(!back.memo_front);
    }
    #[test]
    fn new_memos_take_the_colors_in_turn_and_the_turn_is_saved() {
        use crate::storage::SettingsRec;
        let mut app = App::sample(Local::now().date_naive());
        let one = app.new_sticker();
        assert_eq!(app.data.notes[one].color, app.desktop.default_color);
        app.desktop.cycle_color = true;
        app.desktop.color_turn = PALETTE.len() - 2;
        let colors: Vec<Color32> = (0..3)
            .map(|_| {
                let i = app.new_sticker();
                app.data.notes[i].color
            })
            .collect();
        let n = PALETTE.len();
        assert_eq!(colors, vec![PALETTE[n - 2], PALETTE[n - 1], PALETTE[0]]);
        assert_eq!(app.desktop.next_new_color(), PALETTE[1]);
        let mut rec = SettingsRec::default();
        rec.read_desktop(&app.desktop);
        let back: SettingsRec =
            serde_json::from_str(&serde_json::to_string(&rec).unwrap()).unwrap();
        let mut d = crate::desktop::Desktop::default();
        back.write_desktop(&mut d);
        assert!(d.cycle_color);
        assert_eq!(d.color_turn, 1);
        // Saves made before it: one color as before.
        let old: SettingsRec = serde_json::from_str("{}").unwrap();
        old.write_desktop(&mut d);
        assert!(!d.cycle_color);
    }
    #[test]
    fn closing_the_title_width_window_sets_the_width_folds_start_with() {
        let mut app = App::sample(Local::now().date_naive());
        let ctx = egui::Context::default();
        assert_eq!(app.desktop.title_width, TITLE_WIDTH);
        app.desktop.title_probe = true;
        let run = |app: &mut App, events| {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200., 800.))),
                    events,
                    ..Default::default()
                },
                |ctx| app.title_probe_window(ctx),
            );
        };
        run(&mut app, vec![]);
        assert!(app.desktop.title_probe, "stays open until closed");
        app.desktop.title_probe_last = Some(241.6);
        run(&mut app, escape());
        assert!(!app.desktop.title_probe);
        assert_eq!(app.desktop.title_width, 242.);
        // Out of range widths come inside it.
        app.desktop.title_probe = true;
        app.desktop.title_probe_last = Some(40.);
        run(&mut app, escape());
        assert_eq!(app.desktop.title_width, TITLE_MIN);
        // A memo folded once takes that width, also after it was resized
        // as a title line before.
        let mut w = Window::new(Mode::Sticker);
        w.title_default = 242.;
        w.title_width = 700.;
        w.fold();
        assert_eq!((w.mode, w.size()), (Mode::Title, Vec2::new(242., 44.)));
        // Saved and restored with the settings; old saves get the default.
        let mut rec = crate::storage::SettingsRec::default();
        app.desktop.title_width = 242.;
        rec.read_desktop(&app.desktop);
        let back: crate::storage::SettingsRec =
            serde_json::from_str(&serde_json::to_string(&rec).unwrap()).unwrap();
        let mut d = crate::desktop::Desktop::default();
        back.write_desktop(&mut d);
        assert_eq!(d.title_width, 242.);
        let old: crate::storage::SettingsRec = serde_json::from_str("{}").unwrap();
        old.write_desktop(&mut d);
        assert_eq!(d.title_width, TITLE_WIDTH);
    }

    #[test]
    fn the_new_memo_group_shows_in_the_settings_with_the_size_button() {
        let mut app = App::sample(Local::now().date_naive());
        app.desktop.settings_tab = 2;
        let ctx = egui::Context::default();
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000., 1200.))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.ppt_settings(ui));
            },
        );
        let texts: Vec<String> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.clone()),
                _ => None,
            })
            .collect();
        for wanted in [
            "새 메모",
            "크기",
            "창으로 맞추기",
            "색",
            "오른쪽에 차례로 띄우기",
        ] {
            assert!(texts.iter().any(|t| t == wanted), "missing: {wanted}");
        }
    }

    #[test]
    fn each_settings_option_sits_with_what_it_changes() {
        let mut app = App::sample(Local::now().date_naive());
        let ctx = egui::Context::default();
        let mut texts_of = |tab: usize| -> Vec<String> {
            app.desktop.settings_tab = tab;
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000., 3000.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| app.ppt_settings(ui));
                },
            );
            output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t.galley.job.text.clone()),
                    _ => None,
                })
                .collect()
        };
        let sticker = [
            "작업표시줄에 표시",
            "완료하면 닫기",
            "매일 오늘 메모 띄우기",
        ];
        let calendar = "끌어 놓을 때 종류 묻기";
        let general = texts_of(0);
        assert!(general.iter().any(|t| t == "Windows 시작 시 자동 실행"));
        for moved in sticker.iter().chain([&calendar]) {
            assert!(
                !general.iter().any(|t| t == moved),
                "still in 일반: {moved}"
            );
        }
        let memo = texts_of(2);
        for wanted in sticker
            .iter()
            .chain(&["새 메모", "스티커", "접기", "글과 그림"])
        {
            assert!(
                memo.iter().any(|t| t == wanted),
                "missing in 메모: {wanted}"
            );
        }
        assert!(
            texts_of(3).iter().any(|t| t == calendar),
            "missing in 캘린더"
        );
    }
}
