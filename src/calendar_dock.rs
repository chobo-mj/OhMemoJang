//! The detached calendar window, the color box it minimizes to, and the
//! standing calendar that sits on the desktop like wallpaper.
use crate::studio::edge::{Act, Made, Panel};
use crate::*;
use egui::{Pos2, Rect, Sense, Stroke};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DockState {
    Hidden,
    Window,
    Box,
}

/// An easy-on-the-eyes look for the detached calendar.
pub struct CalTheme {
    pub name: &'static str,
    pub dark: bool,
    pub bg: Color32,
    pub card: Color32,
    pub line: Color32,
    pub ink: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub select: Color32,
    pub today: Color32,
    pub sun: Color32,
    pub sat: Color32,
}

/// What a month of seven days and the list of a day need beside each other,
/// with the handle between them.
const BESIDE: f32 = 280. + 12. + 220.;

/// The part of the width the day's list has beside the days, until it is
/// pulled.
const USUAL_SPLIT: f32 = 1. / 3.;
/// Index 0 follows the app's own look.
pub const THEMES: [CalTheme; 3] = [
    CalTheme {
        name: "종이",
        dark: false,
        bg: Color32::from_rgb(244, 239, 228),
        card: Color32::from_rgb(251, 248, 241),
        line: Color32::from_rgb(226, 217, 199),
        ink: Color32::from_rgb(72, 64, 54),
        muted: Color32::from_rgb(128, 118, 104),
        faint: Color32::from_rgb(170, 160, 145),
        select: Color32::from_rgb(240, 228, 206),
        today: Color32::from_rgb(190, 118, 82),
        sun: Color32::from_rgb(184, 98, 80),
        sat: Color32::from_rgb(86, 116, 156),
    },
    CalTheme {
        name: "세이지",
        dark: false,
        bg: Color32::from_rgb(230, 237, 229),
        card: Color32::from_rgb(242, 246, 241),
        line: Color32::from_rgb(205, 217, 205),
        ink: Color32::from_rgb(50, 68, 56),
        muted: Color32::from_rgb(104, 122, 108),
        faint: Color32::from_rgb(146, 162, 150),
        select: Color32::from_rgb(216, 229, 216),
        today: Color32::from_rgb(86, 136, 104),
        sun: Color32::from_rgb(172, 98, 88),
        sat: Color32::from_rgb(78, 114, 148),
    },
    CalTheme {
        name: "나이트",
        dark: true,
        bg: Color32::from_rgb(33, 37, 45),
        card: Color32::from_rgb(40, 45, 54),
        line: Color32::from_rgb(57, 63, 75),
        ink: Color32::from_rgb(212, 218, 226),
        muted: Color32::from_rgb(150, 158, 172),
        faint: Color32::from_rgb(112, 120, 134),
        select: Color32::from_rgb(52, 60, 74),
        today: Color32::from_rgb(226, 156, 92),
        sun: Color32::from_rgb(222, 128, 116),
        sat: Color32::from_rgb(128, 168, 218),
    },
];

impl CalTheme {
    /// The same colors for what is not the calendar itself: buttons, menus.
    fn palette(&self) -> ui::Palette {
        let mix = |a, b, t| ui::lerp_color(a, b, t);
        let base = if self.dark {
            ui::Palette::dark(false)
        } else {
            ui::Palette::light(1)
        };
        ui::Palette {
            tone: ui::Tone {
                bg: self.bg,
                sidebar: self.card,
                field: mix(self.card, self.line, 0.35),
                hover: self.select,
                pressed: mix(self.select, self.line, 0.6),
                line: self.line,
                line_strong: mix(self.line, self.faint, 0.35),
                ink: self.ink,
                muted: self.muted,
                faint: self.faint,
                accent_soft: self.select,
            },
            accent: self.today,
            blue: self.sat,
            red: self.sun,
            faint_bg: self.card,
            ..base
        }
    }
}

/// The calendar window while it stands on the desktop.
struct Standing {
    hwnd: isize,
}

/// What was pressed on the calendar window's bar.
struct Toolbar {
    stand: bool,
    minimize: bool,
    close: bool,
    edge: Option<Act>,
    /// Where the standing button is.
    button: Rect,
}
impl Default for Toolbar {
    fn default() -> Self {
        Self {
            stand: false,
            minimize: false,
            close: false,
            edge: None,
            button: Rect::NOTHING,
        }
    }
}

/// What the standing calendar can let through (설정 › 캘린더 › 스탠딩 캘린더).
#[derive(Clone, Copy, Debug)]
pub enum StandFeature {
    /// A date's + button: a new memo on that day.
    NewMemo,
    /// Dragging over dates: a schedule of several days.
    Range,
    /// A sticker dropped on a date becomes a schedule.
    Drop,
    /// Clicking or right-clicking a memo's band.
    Band,
    Move,
}

pub struct Dock {
    /// Display only. The internal integration supplies the last successful refresh.
    pub roster_mode: usize,
    pub roster_updated: Option<chrono::NaiveDateTime>,
    pub state: DockState,
    /// Where the calendar window opens: in pixels of the whole desktop, and
    /// its size in points.
    open_at: Option<(Pos2, Vec2)>,
    window_at: Option<(Pos2, Vec2)>,
    /// Where the box appears the next time it is shown.
    box_spawn: Option<Pos2>,
    box_at: Option<Pos2>,
    pub box_size: f32,
    pub box_color: Color32,
    box_resize: Option<(f32, Pos2)>,
    /// Native window moves of the box (also after very fast drags).
    box_native: crate::native_window::State,
    box_menu: Option<(Pos2, bool)>,
    /// 0 follows the app; 1.. picks `THEMES[theme - 1]`.
    pub theme: usize,
    /// True while the calendar grid is drawn inside the calendar window.
    pub painting: bool,
    standing: Option<Standing>,
    focus_requested: bool,
    /// True: the detached window shows the grid and the day's memos side by
    /// side instead of stacked.
    pub horizontal: bool,
    /// They are now: the window has room for it.
    pub beside: bool,
    /// Fraction of the horizontal layout's width given to the day-detail
    /// pane on the right. Kept as a fraction (not pixels) so the split stays
    /// proportional as the window is resized.
    split_frac: f32,
    /// It stood on the desktop at the last quit, and does so again as soon as
    /// its window is there.
    stand_on_start: bool,
    made: Made,
}

impl Dock {
    /// The calendar is standing on the desktop.
    pub fn standing_active(&self) -> bool {
        self.standing.is_some()
    }
    /// Stay a window: a stand still waiting from the last run is dropped.
    pub fn stay_window(&mut self) {
        self.stand_on_start = false;
    }
    /// It stands on the desktop, or does so with its next picture.
    pub fn stands(&self) -> bool {
        self.standing.is_some() || self.stand_on_start
    }
    pub fn stand_soon(&mut self) {
        self.stand_on_start = true;
    }
    /// Not standing any more, while its window goes: it is not brought to the
    /// front for that.
    pub fn leave_desktop_quietly(&mut self) {
        self.stand_on_start = false;
        if let Some(s) = self.standing.take() {
            crate::win_style::forget_desktop(s.hwnd);
        }
    }
    /// Its place as an ordinary window, in pixels, and its size in points.
    pub fn ordinary(&self) -> Option<(Pos2, Vec2)> {
        self.window_at.or(self.open_at)
    }
    pub fn set_place(&mut self, at: Pos2, size: Vec2) {
        self.window_at = Some((at, size));
        self.open_at = self.window_at;
    }
    /// It goes back there with the next frame.
    pub fn goes_home(&mut self) {
        self.open_at = self.ordinary();
    }
    pub fn take_keys(&mut self) {
        self.focus_requested = true;
    }
    /// Its window goes; it comes back where it was.
    pub fn hide(&mut self) {
        self.goes_home();
        self.state = DockState::Hidden;
        self.focus_requested = false;
    }
}

impl Default for Dock {
    fn default() -> Self {
        Self {
            state: DockState::Hidden,
            open_at: None,
            window_at: None,
            box_spawn: None,
            box_at: None,
            box_size: 56.,
            box_color: PALETTE[6],
            box_resize: None,
            box_native: Default::default(),
            box_menu: None,
            theme: 0,
            roster_mode: 0,
            roster_updated: None,
            painting: false,
            standing: None,
            focus_requested: false,
            horizontal: false,
            beside: false,
            split_frac: USUAL_SPLIT,
            stand_on_start: false,
            made: Default::default(),
        }
    }
}

impl Dock {
    /// The theme the calendar grid uses right now, if not the app's own.
    pub fn active(&self) -> Option<&'static CalTheme> {
        if self.painting && self.theme > 0 {
            THEMES.get(self.theme - 1)
        } else {
            None
        }
    }
    /// Where the calendar was, for the next start.
    pub fn write_place(&self, s: &mut crate::storage::SettingsRec) {
        s.cal_state = match self.state {
            DockState::Hidden => 0,
            DockState::Window => 1,
            DockState::Box => 2,
        };
        let at = if self.state == DockState::Box {
            self.open_at.or(self.window_at)
        } else {
            self.window_at.or(self.open_at)
        };
        s.cal_px = at.map(|(p, v)| [p.x, p.y, v.x, v.y]);
        s.cal_box_px = self.box_at.map(|p| [p.x, p.y]);
        s.cal_horizontal = self.horizontal;
        s.cal_split = self.split_frac;
        s.cal_standing =
            self.state == DockState::Window && (self.standing.is_some() || self.stand_on_start);
    }
    /// The calendar comes back the way it was at the last quit.
    pub fn read_place(&mut self, s: &crate::storage::SettingsRec) {
        // before 3.0 places were saved in points of the monitor they were on;
        // taken for the main monitor's.
        let main = crate::studio::edge::main_scale();
        let old = |v: f32| v * main;
        let [x, y, w, h] = s.cal_px.unwrap_or({
            let [x, y, w, h] = s.cal_window;
            [old(x), old(y), w, h]
        });
        if w >= 200. && h >= 200. && x.is_finite() && y.is_finite() {
            let at = (Pos2::new(x, y), Vec2::new(w, h));
            self.window_at = Some(at);
            self.open_at = Some(at);
        }
        self.horizontal = s.cal_horizontal;
        if s.cal_split > 0. {
            self.split_frac = s.cal_split.clamp(0.15, 0.75);
        }
        let at = s.cal_box_px.or(s.cal_box_at.map(|p| p.map(old)));
        if let Some([x, y]) = at.filter(|p| p.iter().all(|v| v.is_finite())) {
            self.box_at = Some(Pos2::new(x, y));
        }
        self.state = match s.cal_state {
            1 => DockState::Window,
            2 => {
                self.box_spawn = self.box_at.or(self.window_at.map(|(p, _)| p));
                DockState::Box
            }
            _ => DockState::Hidden,
        };
        self.stand_on_start = s.cal_standing && self.state == DockState::Window;
    }
    /// Minimize the calendar window into its color box.
    fn minimize_to_box(&mut self) {
        self.open_at = self.window_at;
        self.box_spawn = self.box_at.or(self.window_at.map(|(p, _)| p));
        self.state = DockState::Box;
    }
}

fn luminance(c: Color32) -> f32 {
    (0.299 * f32::from(c.r()) + 0.587 * f32::from(c.g()) + 0.114 * f32::from(c.b())) / 255.
}

impl App {
    /// Whether `f` works on the standing calendar: only when turned on in
    /// settings, as chosen there. Everywhere else always.
    pub fn stand_feature_on(&self, f: StandFeature) -> bool {
        if !self.cal.standing_active() {
            return true;
        }
        let p = &self.prefs;
        p.stand_input
            && match f {
                StandFeature::NewMemo => p.stand_new_memo,
                StandFeature::Range => p.stand_range,
                StandFeature::Drop => p.stand_drop,
                StandFeature::Band => p.stand_band,
                StandFeature::Move => p.stand_move,
            }
    }
    /// [`Self::stand_feature_on`] for what is being drawn: only the
    /// calendar window's own grid is the standing calendar.
    pub fn stand_allows(&self, f: StandFeature) -> bool {
        !self.cal.painting || self.stand_feature_on(f)
    }
    /// Show the calendar window (from the main window or the shortcut).
    pub fn show_calendar(&mut self) {
        if self.panel_comes_out(Panel::Calendar) {
            self.cal.take_keys();
            return;
        }
        self.restore_standing();
        self.cal.state = DockState::Window;
        self.cal.focus_requested = true;
    }
    /// The same, and at an edge the second time hides it again.
    pub fn toggle_calendar(&mut self) {
        if !self.panel_hides_again(Panel::Calendar) {
            self.show_calendar();
        }
    }
    /// Its keys, pressed in whatever program: as its button, and once more
    /// while it is the window being used they close it.
    pub(crate) fn calendar_key(&mut self, ctx: &egui::Context) {
        let window = egui::ViewportId::from_hash_of("calendar");
        let used = self.cal.state == DockState::Window
            && self.cal.standing.is_none()
            && !self.panel_has_edge(Panel::Calendar)
            && ctx.input_for(window, |i| i.focused);
        if used {
            self.close_calendar();
        } else {
            self.toggle_calendar();
        }
    }
    /// It opens again where it was, at the size it had.
    fn close_calendar(&mut self) {
        self.cal.open_at = self.cal.window_at;
        self.cal.state = DockState::Hidden;
    }
    pub fn calendar_dock(&mut self, ctx: &egui::Context) {
        if self.cal.state != DockState::Window {
            self.drop_questions(egui::ViewportId::from_hash_of("calendar"));
        }
        match self.cal.state {
            DockState::Window => self.calendar_window(ctx),
            DockState::Box => self.calendar_box(ctx),
            DockState::Hidden => {}
        }
    }
    fn calendar_window(&mut self, ctx: &egui::Context) {
        // From its first picture on, if it did so at the last quit: it never
        // shows in front of the others, and does not take the keyboard.
        let start = self.cal.standing.is_none() && self.cal.stand_on_start;
        let standing = self.cal.standing.is_some() || start;
        let id = egui::ViewportId::from_hash_of("calendar");
        let at_edge = self.panel_has_edge(Panel::Calendar);
        let new = self.cal.made.look(ctx, at_edge);
        let edge = self.place_panel(ctx, Panel::Calendar, new);
        let mut builder = egui::ViewportBuilder::default()
            .with_title("OhMemoJang · 캘린더")
            // The taskbar shows the program's icon, not eframe's.
            .with_icon(crate::app_icon::window())
            .with_inner_size(Panel::Calendar.sizes().0)
            .with_min_inner_size(edge.map_or(Panel::Calendar.sizes().1, |e| e.least))
            .with_taskbar(self.cal.made.taskbar())
            .with_window_level(if edge.is_some() {
                egui::WindowLevel::AlwaysOnTop
            } else {
                egui::WindowLevel::Normal
            })
            .with_decorations(false);
        if new && (self.cal.open_at.is_some() || start || edge.is_some()) {
            // Only looked at when the window is made: one that comes back
            // with the program does not take the keyboard.
            builder = builder.with_active(self.cal.focus_requested && !start);
        }
        if let Some((at, size)) = self.cal.open_at.take_if(|_| edge.is_none()) {
            // On a monitor that is there, whichever it was on.
            let at = crate::native_window::seen_at(at, size * ctx.zoom_factor(), false);
            crate::native_window::put(ctx, id, at, Some(size));
        }
        let mut pressed = Toolbar::default();
        let mut close = false;
        ctx.show_viewport_immediate(id, builder, |ctx, _| {
            let theme = self.cal.theme.checked_sub(1).and_then(|t| THEMES.get(t));
            if let Some(theme) = theme {
                self.look().apply_with(ctx, theme.palette());
            } else {
                // Follow all aspects of the selected workspace design,
                // including the calendar layout, when no override is set.
                self.theme(ctx);
            }
            if !standing && std::mem::take(&mut self.cal.focus_requested) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                crate::float::focus(ctx);
            }
            crate::win_style::shape(ctx, 1.);
            // While it stands on the desktop it keeps its place and size.
            let (width, fixed) = (if standing { 0. } else { 6. }, edge.map_or(0, |e| e.fixed));
            crate::win_style::resize_free_edges(ctx, width, fixed);
            if edge.is_none() && !standing {
                self.cal.made.show_in_taskbar(ctx);
            }
            // The mark of a menu lasts until it is taken.
            crate::float::was_open_in(ctx);
            let escaped = edge.is_some() && self.panel_escaped(ctx, Panel::Calendar);
            crate::chrome::note_host(ctx);
            self.note_solid(ctx);
            self.drag_input(ctx);
            close = escaped || ctx.input(|i| i.viewport().close_requested());
            let (inner, normal) = ctx.input(|i| {
                let v = i.viewport();
                (
                    v.inner_rect,
                    v.maximized != Some(true) && v.minimized != Some(true),
                )
            });
            if normal && edge.is_none() {
                if let Some((r, i)) = crate::win_style::window_rect(ctx).zip(inner) {
                    self.cal.window_at = Some((r.min, i.size()));
                }
            }
            let fill = theme.map_or(ctx.style().visuals.panel_fill, |t| t.bg);
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(fill).inner_margin(egui::Margin {
                    left: 20,
                    right: 20,
                    top: 0,
                    bottom: 14,
                }))
                .show(ctx, |ui| {
                    // In a narrow window the day's schedule goes below by
                    // itself, as in the main window.
                    self.cal.beside = self.cal.horizontal && ui.available_width() >= BESIDE;
                    pressed = self.calendar_toolbar(ui, edge.is_some());
                    crate::tutorial::mark(ui.ctx(), crate::tutorial::Spot::Stand, pressed.button);
                    ui.add_space(2.);
                    if standing && !self.prefs.stand_input {
                        // Only to be looked at: this lies over all of it and
                        // takes the clicks and the wheel.
                        let rect = ui.available_rect_before_wrap().expand2(Vec2::new(20., 14.));
                        egui::Area::new(egui::Id::new("calendar_view_only"))
                            .order(egui::Order::Foreground)
                            .fixed_pos(rect.min)
                            .constrain(false)
                            .show(ui.ctx(), |ui| {
                                ui.allocate_response(rect.size(), Sense::click_and_drag())
                            });
                    }
                    self.cal.painting = true;
                    if self.cal.beside {
                        self.calendar_horizontal(ui);
                    } else {
                        let area = egui::ScrollArea::vertical().drag_to_scroll(false);
                        crate::ui::scroll_beside(ui, area, |ui| self.calendar(ui));
                    }
                    pressed.stand |= self.calendar_view_menu(ui);
                    self.cal.painting = false;
                });
            // Completing one day of a longer schedule is asked about here,
            // where it was ticked.
            self.scope_dialog(ctx);
            if let Some(edge) = edge {
                self.note_panel(ctx, Panel::Calendar, edge);
            } else if start || (pressed.stand && !standing) {
                // It keeps its place; only its level changes.
                if let Some(hwnd) = crate::win_style::hwnd(ctx) {
                    crate::win_style::stand_on_desktop(hwnd, false);
                    self.cal.standing = Some(Standing { hwnd });
                    self.cal.stand_on_start = false;
                    ctx.request_repaint();
                }
            }
        });
        if edge.is_some() {
            if close || pressed.close || pressed.minimize {
                self.put_panel_away(ctx, Panel::Calendar);
            } else if pressed.stand {
                self.panel_from_edge_to_desktop(ctx, Panel::Calendar);
            } else if let Some(act) = pressed.edge {
                self.panel_act(ctx, Panel::Calendar, act);
            }
            return;
        }
        if standing && pressed.stand {
            self.restore_standing();
            ctx.request_repaint();
        }
        if self.cal.standing.is_some() {
            return;
        }
        if let Some(act) = pressed.edge {
            self.panel_act(ctx, Panel::Calendar, act);
        } else if pressed.minimize {
            self.cal.minimize_to_box();
        } else if close || pressed.close {
            self.close_calendar();
        }
    }
    /// The grid on the left and the selected day's memos on the right,
    /// separated by a draggable splitter. `self.cal.split_frac` is a
    /// fraction of the available width, not a pixel count, so dragging the
    /// window itself keeps both panes' proportions rather than clipping one.
    fn calendar_horizontal(&mut self, ui: &mut egui::Ui) {
        let rect = ui.available_rect_before_wrap();
        let height = rect.height();
        let total = rect.width();
        let handle_w = 12.;
        let min_right = 220.0_f32.min((total - handle_w) * 0.5);
        let max_right = (total - handle_w - 320.).max(min_right);
        let right_w = (total * self.cal.split_frac).clamp(min_right, max_right);
        let left_w = (total - handle_w - right_w).max(240.);

        let left_rect = Rect::from_min_size(rect.min, Vec2::new(left_w, height));
        let handle = Rect::from_min_max(
            egui::pos2(left_rect.right(), rect.top()),
            egui::pos2(left_rect.right() + handle_w, rect.bottom()),
        );
        let right_rect = Rect::from_min_size(
            egui::pos2(handle.right(), rect.top()),
            Vec2::new(total - left_w - handle_w, height),
        );

        let mut left = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("cal_grid_pane")
                .max_rect(left_rect)
                .layout(egui::Layout::top_down(egui::Align::LEFT)),
        );
        left.set_clip_rect(ui.clip_rect().intersect(left_rect));
        egui::ScrollArea::vertical()
            .id_salt("cal_grid_scroll")
            .drag_to_scroll(false)
            .show(&mut left, |ui| self.calendar_grid(ui));

        let id = ui.id().with("cal_horizontal_splitter");
        let drag = crate::ui::pane_handle(ui, handle, id, "드래그해서 일정 목록 너비 조절");
        if drag.double_clicked() {
            self.cal.split_frac = USUAL_SPLIT;
        } else if drag.dragged() {
            let new_right = (right_w - drag.drag_delta().x).clamp(min_right, max_right);
            self.cal.split_frac = (new_right / total).clamp(0.15, 0.75);
        }

        let mut right = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("cal_detail_pane")
                .max_rect(right_rect)
                .layout(egui::Layout::top_down(egui::Align::LEFT)),
        );
        right.set_clip_rect(ui.clip_rect().intersect(right_rect));
        egui::ScrollArea::vertical()
            .id_salt("cal_detail_scroll")
            .show(&mut right, |ui| self.calendar_day_detail(ui));

        ui.allocate_rect(rect, Sense::hover());
    }
    /// At quit: the calendar is saved as standing, to stand again at the
    /// next start.
    pub fn release_standing(&mut self) {
        if self.cal.standing.take().is_some() && self.cal.state == DockState::Window {
            self.cal.stand_on_start = true;
        }
    }
    /// The standing calendar becomes an ordinary window again.
    pub(crate) fn restore_standing(&mut self) {
        self.cal.stand_on_start = false;
        if let Some(s) = self.cal.standing.take() {
            crate::win_style::leave_desktop(s.hwnd);
        }
    }
    /// A cell or the selected day's list supplies the date. The detached
    /// calendar also has view options, even outside a day. Return a pin request.
    pub(crate) fn calendar_view_menu(&mut self, ui: &egui::Ui) -> bool {
        let ctx = ui.ctx();
        let viewport = ctx.viewport_id();
        let id = egui::Id::new(("calendar_view_menu", viewport));
        let views = self.cal.painting && !self.cal.standing_active();
        let can_create = self.stand_allows(StandFeature::NewMemo);
        if !views && !can_create {
            crate::float::close(ctx, id);
            return false;
        }
        let (secondary, pointer) =
            ctx.input(|i| (i.pointer.secondary_clicked(), i.pointer.interact_pos()));
        // Bands, rows and vacations claim their click before the background.
        if secondary && !crate::float::right_click_claimed(ctx) {
            if let Some(p) = pointer {
                let day = self
                    .day_at(ctx, viewport, p)
                    .filter(|_| can_create && ui.rect_contains_pointer(ui.max_rect()));
                if day.is_some() || views {
                    // Do not change the selected day or move a two-week grid
                    // while the user is still deciding what to do.
                    ctx.data_mut(|d| d.insert_temp(id, day));
                    crate::float::open_at(ctx, id, p, 204.);
                }
            }
        }
        let (mut separate, mut settings, mut edge) = (false, false, false);
        let at_edge = self.panel_has_edge(Panel::Calendar);
        crate::float::menu(ctx, id, |ui| {
            if let Some(day) = ctx.data(|d| d.get_temp::<Option<NaiveDate>>(id)).flatten() {
                self.list_create_items(ui, crate::catalog::Place::Day(day));
                if views {
                    ui.separator();
                }
            }
            if !views {
                return;
            }
            ui.label(RichText::new("보기 단위").size(12.).color(ui::t(ui).muted));
            for (k, label) in ["한 달", "1주", "2주"].into_iter().enumerate() {
                let on = self.prefs.cal_weeks == k;
                let text = if on {
                    RichText::new(format!("✓  {label}")).color(crate::ui::accent(ui))
                } else {
                    RichText::new(format!("     {label}"))
                };
                if ui.add(egui::Button::new(text).frame(false)).clicked() {
                    self.prefs.cal_weeks = k;
                }
            }
            ui.separator();
            if ui
                .add(egui::Button::new("바탕화면에 고정").frame(false))
                .clicked()
            {
                separate = true;
            }
            let entry = egui::Button::new("캘린더 설정").frame(false);
            settings = ui.add(entry).clicked();
            if at_edge {
                let entry = egui::Button::new("화면 끝 숨기기 설정").frame(false);
                edge = ui.add(entry).clicked();
            }
        });
        if edge {
            self.edge_settings_here(ctx, Panel::Calendar);
        }
        if settings {
            self.settings_here(ctx, crate::settings::CALENDAR);
        }
        separate
    }
    /// The bar of the calendar window: what it looks like at the left, what
    /// becomes of it at the right, and the place to move it by in between.
    fn calendar_toolbar(&mut self, ui: &mut egui::Ui, at_edge: bool) -> Toolbar {
        let mut out = Toolbar::default();
        let standing = self.cal.standing.is_some();
        let (bar, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 46.), Sense::hover());
        let screen = ui.ctx().screen_rect();
        if !standing {
            let whole = Rect::from_min_max(
                Pos2::new(screen.left(), bar.top()),
                Pos2::new(screen.right(), bar.bottom()),
            );
            if at_edge {
                out.edge = self.panel_bar(ui, whole);
            } else {
                crate::chrome::drag_area(ui, whole, true);
            }
        }
        let row = bar.shrink2(Vec2::new(0., 7.));
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(row), |ui| {
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                if standing {
                    return;
                }
                let tone = ui::t(ui);
                let follow = ui.visuals().panel_fill;
                ui.spacing_mut().item_spacing.x = 2.;
                for k in 0..=THEMES.len() {
                    let (color, name) = match k {
                        0 => (follow, "기본"),
                        _ => (THEMES[k - 1].bg, THEMES[k - 1].name),
                    };
                    let (rect, r) = ui.allocate_exact_size(Vec2::splat(24.), Sense::click());
                    let on = self.cal.theme == k;
                    let ring = if on {
                        crate::ui::accent(ui)
                    } else {
                        tone.line_strong
                    };
                    ui.painter().circle_filled(rect.center(), 7., color);
                    ui.painter().circle_stroke(
                        rect.center(),
                        8.,
                        Stroke::new(if on { 2.0_f32 } else { 1.0 }, ring),
                    );
                    if r.on_hover_text(format!("테마 · {name}"))
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        self.cal.theme = k;
                    }
                }
            });
        });
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(row), |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !standing {
                    let (close, minimize) = if at_edge {
                        ("숨기기", "숨기기")
                    } else {
                        ("닫기", "작은 캘린더 상자로 접기")
                    };
                    out.close =
                        icons::icon_button_sized(ui, icons::Icon::Close, close, 32.).clicked();
                    out.minimize =
                        icons::icon_button_sized(ui, icons::Icon::Minus, minimize, 32.).clicked();
                    let side = self.cal.horizontal;
                    if icons::toggle_icon_sized(
                        ui,
                        icons::Icon::SplitView,
                        if row.width() >= BESIDE {
                            "달력과 메모를 나란히"
                        } else {
                            "달력과 메모를 나란히 · 창을 넓히면 보여요"
                        },
                        side,
                        32.,
                    )
                    .clicked()
                    {
                        self.cal.horizontal = !side;
                    }
                }
                let r = icons::toggle_icon_sized(
                    ui,
                    icons::Icon::Stand,
                    if standing {
                        "바탕화면 고정 풀기"
                    } else {
                        "바탕화면에 고정 (스탠딩 캘린더)"
                    },
                    standing,
                    32.,
                );
                out.button = r.rect;
                out.stand = r.clicked();
                if !standing {
                    let act = self.edge_buttons(ui, Panel::Calendar);
                    out.edge = act.or(out.edge);
                }
            });
        });
        out
    }
    fn calendar_box(&mut self, ctx: &egui::Context) {
        let size = Vec2::splat(self.cal.box_size);
        let id = egui::ViewportId::from_hash_of("calendar_box");
        let builder = egui::ViewportBuilder::default()
            .with_title("OhMemoJang · 캘린더 상자")
            .with_decorations(false)
            .with_resizable(false)
            .with_taskbar(false)
            .with_transparent(true);
        if let Some(at) = self.cal.box_spawn.take() {
            let at = crate::native_window::seen_at(at, size * ctx.zoom_factor(), true);
            crate::native_window::put(ctx, id, at, Some(size));
        }
        let mut open = false;
        let mut menu_at = None;
        ctx.show_viewport_immediate(id, builder, |ctx, _| {
            self.theme(ctx);
            crate::win_style::shape(ctx, 1.);
            if let Some(r) = crate::win_style::window_rect(ctx) {
                self.cal.box_at = Some(r.min);
            }
            self.cal
                .box_native
                .input(ctx, false, false, false, size, size, 7.);
            let color = self.cal.box_color;
            let radius = 10;
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(color).corner_radius(radius))
                .show(ctx, |ui| {
                    let rect = ui.max_rect();
                    let resizing = self.box_resize(ctx, rect.size());
                    let ink = if luminance(color) > 0.55 {
                        INK
                    } else {
                        Color32::WHITE
                    };
                    let icon = rect.size().min_elem() * 0.56;
                    icons::paint_icon(
                        ui.painter(),
                        Rect::from_center_size(rect.center(), Vec2::splat(icon)),
                        icons::Icon::Today,
                        ink,
                    );
                    let r = ui
                        .interact(
                            rect.shrink(6.),
                            ui.id().with("box"),
                            Sense::click_and_drag(),
                        )
                        .on_hover_text("캘린더 열기")
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if (r.drag_started() || r.drag_stopped()) && !resizing {
                        self.cal.box_native.start_drag(ctx);
                    }
                    if r.clicked() {
                        open = true;
                    }
                    if r.secondary_clicked() {
                        menu_at = r
                            .interact_pointer_pos()
                            .map(|p| crate::float::to_screen(ctx, p));
                    }
                });
        });
        if let Some(p) = menu_at {
            self.cal.box_menu = Some((p, false));
        }
        self.calendar_box_menu(ctx);
        if open {
            self.cal.box_menu = None;
            self.open_from_box();
        }
    }
    fn open_from_box(&mut self) {
        self.cal.box_spawn = self.cal.box_at;
        self.cal.state = DockState::Window;
    }
    /// Resize the box from its right or bottom edge. Returns true while resizing.
    fn box_resize(&mut self, ctx: &egui::Context, size: Vec2) -> bool {
        let (pointer, down, pressed) = ctx.input(|v| {
            (
                v.pointer.latest_pos(),
                v.pointer.primary_down(),
                v.pointer.primary_pressed(),
            )
        });
        let band = 8.;
        if let Some(p) = pointer {
            let edge = p.x >= size.x - band || p.y >= size.y - band;
            if edge || self.cal.box_resize.is_some() {
                ctx.set_cursor_icon(egui::CursorIcon::ResizeNwSe);
            }
            if pressed && edge {
                self.cal.box_resize = Some((self.cal.box_size, p));
            }
            if let Some((start, origin)) = self.cal.box_resize {
                let delta = (p - origin).max_elem();
                let next = (start + delta).clamp(32., 200.);
                if (next - self.cal.box_size).abs() > 0.5 {
                    self.cal.box_size = next;
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::splat(next)));
                }
            }
        }
        if !down {
            self.cal.box_resize = None;
        }
        self.cal.box_resize.is_some()
    }
    fn calendar_box_menu(&mut self, ctx: &egui::Context) {
        let Some((at, mut seen)) = self.cal.box_menu else {
            return;
        };
        let mut done = false;
        let mut close_all = false;
        let mut open = false;
        let shown = crate::studio::menu_window(
            ctx,
            egui::ViewportId::from_hash_of("calendar_box_menu"),
            Rect::from_min_size(at, Vec2::ZERO),
            false,
            220.,
            None,
            |ui: &mut egui::Ui| {
                ui.label(RichText::new("상자 색").size(12.).color(ui::t(ui).muted));
                ui.horizontal_wrapped(|ui| {
                    for c in PALETTE {
                        let (rect, r) = ui.allocate_exact_size(Vec2::splat(22.), Sense::click());
                        ui.painter().circle_filled(rect.center(), 9., c);
                        if c == self.cal.box_color {
                            ui.painter().circle_stroke(
                                rect.center(),
                                10.5,
                                Stroke::new(2.0_f32, crate::ui::accent(ui)),
                            );
                        }
                        if r.clicked() {
                            self.cal.box_color = c;
                        }
                    }
                });
                ui.separator();
                if ui.button("캘린더 열기").clicked() {
                    open = true;
                    done = true;
                }
                if ui.button("캘린더 상자 닫기").clicked() {
                    close_all = true;
                    done = true;
                }
            },
        );
        seen |= shown.focused;
        if shown.escape || (seen && !shown.focused) {
            done = true;
        }
        self.cal.box_menu = (!done).then_some((at, seen));
        if open {
            self.open_from_box();
        }
        if close_all {
            self.cal.state = DockState::Hidden;
        }
    }
}

#[cfg(test)]
mod standing_tests {
    use super::*;

    #[test]
    fn the_standing_button_works_while_standing_and_the_shortcut_brings_it_back() {
        let mut app = App::sample(chrono::NaiveDate::from_ymd_opt(2026, 11, 17).unwrap());
        app.cal.standing = Some(Standing { hwnd: 0 });
        let ctx = egui::Context::default();
        let mut button = Rect::NOTHING;
        let mut clicked = false;
        let mut frame = |events: Vec<egui::Event>| {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(860., 760.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let pressed = app.calendar_toolbar(ui, false);
                        (clicked, button) = (pressed.stand, pressed.button);
                    });
                },
            );
            (clicked, button)
        };
        let (_, rect) = frame(vec![]);
        let pos = rect.center();
        frame(vec![egui::Event::PointerMoved(pos)]);
        frame(vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        }]);
        let (clicked, _) = frame(vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        }]);
        assert!(clicked, "standing mode must not discard the toolbar click");
        app.show_calendar();
        assert!(app.cal.standing.is_none());
        assert_eq!(app.cal.state, DockState::Window);
    }

    #[test]
    fn nothing_dropped_on_a_calendar_that_only_stands_there_becomes_a_schedule() {
        let day = chrono::NaiveDate::from_ymd_opt(2026, 11, 17).unwrap();
        let mut app = App::sample(day);
        app.prefs.stand_input = false;
        let cell = Rect::from_min_max(Pos2::new(200., 10.), Pos2::new(300., 100.));
        app.cal_cells.insert(
            egui::ViewportId::from_hash_of("calendar"),
            (0., vec![(cell, day)]),
        );
        assert_eq!(
            app.schedule_target_at(cell.center(), 0.2),
            Some((day, true)),
            "the detached calendar takes drops"
        );
        app.cal.standing = Some(Standing { hwnd: 0 });
        assert_eq!(app.schedule_target_at(cell.center(), 0.2), None);
    }

    #[test]
    fn a_calendar_standing_at_quit_is_saved_as_standing() {
        let mut app = App::sample(chrono::NaiveDate::from_ymd_opt(2026, 11, 20).unwrap());
        app.cal.state = DockState::Window;
        app.cal.standing = Some(Standing { hwnd: 0 });
        app.release_standing();
        assert!(app.cal.standing.is_none());
        let mut s = crate::storage::SettingsRec::default();
        app.cal.write_place(&mut s);
        assert!(s.cal_standing, "stands again at the next start");
        // A calendar that did not stand is not saved as standing.
        let mut plain = App::sample(chrono::NaiveDate::from_ymd_opt(2026, 11, 20).unwrap());
        plain.cal.state = DockState::Window;
        plain.release_standing();
        let mut s = crate::storage::SettingsRec::default();
        plain.cal.write_place(&mut s);
        assert!(!s.cal_standing);
    }

    #[test]
    fn moving_a_band_previews_its_position_and_preserves_its_span() {
        for standing in [false, true] {
            let start = chrono::NaiveDate::from_ymd_opt(2026, 11, 9).unwrap();
            let mut app = App::sample(start);
            app.data.notes.iter_mut().for_each(|n| n.clear_schedule());
            let i = app.new_sticker_on(start);
            let color = Color32::from_rgb(73, 151, 193);
            app.data.notes[i].color = color;
            app.data.notes[i].title = "Shift this schedule".into();
            app.data.notes[i].duration = 3;
            if standing {
                app.cal.standing = Some(Standing { hwnd: 0 });
                app.cal.painting = true;
                app.prefs.stand_input = true;
                app.prefs.stand_band = false;
                app.prefs.stand_drop = false;
            }

            let ctx = egui::Context::default();
            let frame = |app: &mut App, time, events| {
                ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000., 800.))),
                        time: Some(time),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        app.drag_input(ctx);
                        egui::CentralPanel::default().show(ctx, |ui| app.calendar_grid(ui));
                    },
                )
            };
            let painted_band = |out: egui::FullOutput| {
                out.shapes.into_iter().find_map(|item| match item.shape {
                    egui::Shape::Rect(shape) if shape.fill == color => Some(shape.rect),
                    _ => None,
                })
            };
            let original = painted_band(frame(&mut app, 0., vec![])).unwrap();
            let point = |day| {
                let (_, cells) = &app.cal_cells[&egui::ViewportId::ROOT];
                let cell = cells.iter().find(|(_, date)| *date == day).unwrap().0;
                Pos2::new(cell.center().x, cell.top() + 42.)
            };
            let grabbed = start.succ_opt().unwrap();
            let dropped = start + chrono::Duration::days(8);
            let from = point(grabbed);
            let to = point(dropped);
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: egui::Modifiers::NONE,
            };
            frame(&mut app, 0.05, vec![egui::Event::PointerMoved(from)]);
            frame(&mut app, 0.1, vec![button(from, true)]);
            let preview = painted_band(frame(&mut app, 0.2, vec![egui::Event::PointerMoved(to)]))
                .expect("the moving band is visible before release");
            assert!((preview.min - original.min - (to - from)).length() < 0.01);
            assert_eq!(app.data.notes[i].date, Some(start));
            frame(&mut app, 0.3, vec![button(to, false)]);
            assert_eq!(app.data.notes[i].date, dropped.pred_opt());
            assert_eq!(app.data.notes[i].duration, 3);
        }
    }

    /// The calendar on the desktop never has the keyboard: the word of a
    /// vacation is asked for in a small window there. The rest is as anywhere.
    #[test]
    fn a_vacation_on_the_desktop_is_named_and_pulled_longer() {
        use crate::date_line::tests::grid_frame;
        use egui::{Event, PointerButton};
        let day = chrono::NaiveDate::from_ymd_opt(2026, 12, 16).unwrap();
        let mut app = App::sample(day);
        app.data.notes = vec![].into();
        app.toggle_vacation(day);
        app.cal.standing = Some(Standing { hwnd: 0 });
        app.cal.painting = true;
        let ctx = egui::Context::default();
        let hand = |app: &mut App, events| grid_frame(app, &ctx, Vec2::new(900., 760.), events);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let list = |app: &App| {
            let list = &app.extra.vacations.list;
            list.iter()
                .map(|v| (v.first, v.last, v.name.clone()))
                .collect::<Vec<_>>()
        };
        let dialog = egui::Context::default();
        let ask = |app: &mut App, events| {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let out = dialog.run(input, |ctx| app.desktop_dialogs(ctx));
            crate::date_line::tests::texts(&out)
        };
        for (keep, name) in [(false, "휴가"), (true, "제주도")] {
            hand(&mut app, vec![]);
            let texts = hand(&mut app, vec![]);
            let word = texts.iter().find(|t| t.0 == "휴가").unwrap().1.center();
            hand(&mut app, vec![Event::PointerMoved(word)]);
            hand(&mut app, vec![button(word, true)]);
            hand(&mut app, vec![button(word, false)]);
            for _ in 0..3 {
                ask(&mut app, vec![]);
            }
            // The word is selected: it is written over.
            let texts = ask(&mut app, vec![Event::Text("제주도".into())]);
            assert!(texts.iter().any(|t| t.0 == "휴가 이름"));
            if keep {
                let enter = Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Default::default(),
                };
                ask(&mut app, vec![enter]);
            } else {
                let cancel = texts.iter().find(|t| t.0 == "취소").unwrap();
                for events in crate::picture::Camera::click(cancel.1.center()) {
                    ask(&mut app, events);
                }
            }
            assert_eq!(list(&app), [(day, day, name.to_owned())]);
            assert!(ask(&mut app, vec![]).is_empty(), "it is closed");
        }

        // Its window can be open already, while another one has the keyboard.
        let texts = hand(&mut app, vec![]);
        let word = texts.iter().find(|t| t.0 == "제주도").unwrap().1.center();
        for first in [true, false] {
            hand(
                &mut app,
                vec![Event::PointerMoved(word), button(word, true)],
            );
            hand(&mut app, vec![button(word, false)]);
            let raised = [(); 4].map(|_| {
                let out = dialog.run(Default::default(), |ctx| app.desktop_dialogs(ctx));
                let mut all = out.viewport_output.values().flat_map(|v| &v.commands);
                all.any(|c| *c == egui::ViewportCommand::Focus)
            });
            assert!(raised.contains(&true), "opened first: {first}");
            assert!(!raised[3], "once is enough");
        }
        // All of it is in sight, also with the largest letters.
        for letters in [8., 10., 13., 16.] {
            app.desktop.font_size = letters;
            let ctx = egui::Context::default();
            ctx.set_fonts(crate::program_fonts());
            let windows = crate::ui::tests::windows_with_texts(&ctx, |ctx| {
                app.look().set_for_program(ctx);
                app.desktop_dialogs(ctx);
            });
            let [(size, texts)] = &windows[..] else {
                panic!("one window");
            };
            let last = texts.iter().map(|t| t.1.bottom()).fold(0., f32::max);
            assert!(last < size.y - 12., "{last} of {size:?} at {letters}");
        }
        app.desktop.font_size = 10.;
        app.extra.vacations.rest();

        let cell = |app: &App, day| {
            let cells = &app.cal_cells.values().next().unwrap().1;
            cells.iter().find(|c| c.1 == day).unwrap().0
        };
        let later = day + chrono::Duration::days(2);
        let from = cell(&app, day).right_top() + Vec2::new(-4., 15.);
        let to = cell(&app, later).center_top() + Vec2::new(0., 15.);
        hand(&mut app, vec![Event::PointerMoved(from)]);
        hand(&mut app, vec![button(from, true)]);
        hand(&mut app, vec![Event::PointerMoved(to)]);
        hand(&mut app, vec![]);
        hand(&mut app, vec![button(to, false)]);
        assert_eq!(list(&app), [(day, later, "제주도".to_owned())]);
    }

    /// Going on in the calendar keeps the word that is being written in the
    /// window, as it does with one that is written in its place.
    #[test]
    fn a_word_being_written_is_kept_when_one_goes_on_in_the_calendar() {
        use crate::date_line::tests::grid_frame;
        use egui::Event;
        let day = |d| chrono::NaiveDate::from_ymd_opt(2026, 12, d).unwrap();
        for dragged in [false, true] {
            let mut app = App::sample(day(16));
            app.data.notes = vec![].into();
            app.toggle_vacation(day(8));
            app.toggle_vacation(day(16));
            app.cal.standing = Some(Standing { hwnd: 0 });
            app.cal.painting = true;
            let (ctx, dialog) = (egui::Context::default(), egui::Context::default());
            let hand = |app: &mut App, events| grid_frame(app, &ctx, Vec2::new(900., 760.), events);
            let ask = |app: &mut App, events| {
                let input = egui::RawInput {
                    events,
                    ..Default::default()
                };
                let _ = dialog.run(input, |ctx| app.desktop_dialogs(ctx));
            };
            hand(&mut app, vec![]);
            let texts = hand(&mut app, vec![]);
            let words = texts.iter().filter(|t| t.0 == "휴가");
            let words: Vec<Pos2> = words.map(|t| t.1.center()).collect();
            let click = |app: &mut App, at| {
                for events in crate::picture::Camera::click(at) {
                    hand(app, events);
                }
            };
            click(&mut app, words[0]);
            for _ in 0..3 {
                ask(&mut app, vec![]);
            }
            ask(&mut app, vec![Event::Text("제주도".into())]);
            if dragged {
                let from = words[0] + Vec2::new(20., 0.);
                let to = from + Vec2::new(250., 0.);
                let [press, _] = crate::picture::Camera::click(from);
                let [carry, release] = crate::picture::Camera::click(to);
                hand(&mut app, press);
                hand(&mut app, carry[..1].to_vec());
                hand(&mut app, vec![]);
                hand(&mut app, release);
            } else {
                click(&mut app, words[1]);
            }
            let list = &app.extra.vacations.list;
            assert_eq!(list[0].name, "제주도", "{list:?}");
            assert_eq!(list[0].first, day(if dragged { 10 } else { 8 }));
            assert_eq!((list[1].first, &*list[1].name), (day(16), "휴가"));
        }
    }

    /// The calendar's window can be light in a dark program: schedules were
    /// dark letters on dark bands there.
    #[test]
    fn schedules_can_be_read_in_every_look_of_the_calendar() {
        fn walk(shape: &egui::Shape, under: &mut Color32, read: &mut Vec<(Color32, Color32)>) {
            match shape {
                egui::Shape::Vec(all) => all.iter().for_each(|s| walk(s, under, read)),
                egui::Shape::Rect(r) if r.fill != Color32::TRANSPARENT => *under = r.fill,
                egui::Shape::Text(t) if t.galley.job.text == "보고서" => {
                    read.push((*under, t.galley.job.sections[0].format.color));
                }
                _ => {}
            }
        }
        let day = chrono::NaiveDate::from_ymd_opt(2026, 12, 16).unwrap();
        let light =
            |c: Color32| (2 * i32::from(c.r()) + 5 * i32::from(c.g()) + i32::from(c.b())) / 8;
        for (dark, theme) in (0..=THEMES.len()).flat_map(|t| [(false, t), (true, t)]) {
            let mut app = App::sample(day);
            app.dark = dark;
            (app.cal.theme, app.cal.painting) = (theme, true);
            let i = app.data.notes.len();
            // The day itself is full.
            app.data.notes.push(Note::new("보고서", day.succ_opt(), i));
            let ctx = egui::Context::default();
            let out = ctx.run(Default::default(), |ctx| {
                match app.cal.active() {
                    Some(own) => app.look().apply_with(ctx, own.palette()),
                    None => app.theme(ctx),
                }
                egui::CentralPanel::default().show(ctx, |ui| app.calendar_grid(ui));
            });
            let (mut under, mut read) = (Color32::TRANSPARENT, vec![]);
            out.shapes
                .iter()
                .for_each(|s| walk(&s.shape, &mut under, &mut read));
            assert!(!read.is_empty());
            for (band, ink) in read {
                let apart = (light(band) - light(ink)).abs();
                assert!(
                    apart > 110,
                    "{ink:?} on {band:?}: dark {dark}, theme {theme}"
                );
            }
        }
    }

    /// With the day's list beside the month, Saturday was outside of a
    /// window narrower than 552 points, and nothing told so.
    #[test]
    fn the_whole_week_is_in_sight_at_every_width() {
        if !has_korean_font() {
            return;
        }
        let day = chrono::NaiveDate::from_ymd_opt(2026, 12, 16).unwrap();
        let mut beside = vec![];
        for width in (480..=720).step_by(8) {
            let mut app = App::sample(day);
            app.day = day;
            app.cal.state = DockState::Window;
            app.cal.horizontal = true;
            let ctx = egui::Context::default();
            ctx.set_fonts(crate::program_fonts());
            let size = Vec2::new(width as f32, 600.);
            let texts = crate::ui::tests::window_with_texts(&ctx, size, |ctx| {
                app.theme(ctx);
                app.calendar_dock(ctx);
            });
            let find = |s: &str| texts.iter().find(|t| t.0 == s).unwrap().1;
            let saturday = find("토");
            assert!(saturday.right() < width as f32 - 20., "{width}");
            let Some((_, list)) = texts.iter().find(|t| t.0 == "12월 16일 수") else {
                // Below the month, which fills the window: to be scrolled to,
                // and not cut off at the edge.
                beside.push(false);
                continue;
            };
            let below = list.top() > saturday.bottom();
            assert!(below || saturday.right() < list.left(), "{width}");
            assert!(!list.intersects(find("+ 스티커")), "{width}");
            beside.push(!below);
        }
        // Wide enough for both it is beside the month, as he wants it.
        assert!(beside.is_sorted() && !beside[0] && beside[9..].iter().all(|&b| b));
    }

    /// The row with the month is as long as its letters are large: what the
    /// calendar shows goes below it before it lies on "오늘".
    #[test]
    fn the_row_of_the_month_has_room_for_large_letters() {
        let day = chrono::NaiveDate::from_ymd_opt(2026, 12, 16).unwrap();
        for (look, letters) in (0..3).flat_map(|l| [10., 13., 16.].map(|s| (l, s))) {
            for width in (480..=640).step_by(16) {
                let mut app = App::sample(day);
                app.light_theme = look;
                app.desktop.font_size = letters;
                app.cal.state = DockState::Window;
                let ctx = egui::Context::default();
                ctx.set_fonts(crate::program_fonts());
                let size = Vec2::new(width as f32, 600.);
                let texts = crate::ui::tests::window_with_texts(&ctx, size, |ctx| {
                    app.theme(ctx);
                    app.calendar_dock(ctx);
                });
                let find = |s: &str| texts.iter().find(|t| t.0 == s).unwrap().1;
                let (today, first) = (find("오늘"), find("작성일"));
                let below = first.top() > today.bottom();
                let room = first.left() - today.right();
                assert!(below || room > 16., "{room} at {width}, {look}, {letters}");
                assert!(below || letters < 16. || width > 500, "{width}, {look}");
            }
        }
    }

    #[test]
    fn calendar_creation_uses_the_clicked_cell_or_band_in_both_windows() {
        use crate::{dragging::Destination, program_tests::Program, studio::Mode};
        let calendar = egui::ViewportId::from_hash_of("calendar");
        let start = NaiveDate::from_ymd_opt(2026, 12, 7).unwrap();
        for owner in [main_viewport(), calendar] {
            let mut app = App::sample(start);
            app.day = start.with_day(20).unwrap();
            app.month = start.with_day(1).unwrap();
            app.studio.windows.clear();
            let mut n = crate::Note::new("검토 기간", Some(start), 0);
            n.untimed = true;
            n.duration = 4;
            app.data.notes = vec![n].into();
            if owner == calendar {
                app.show_calendar();
            } else {
                app.open_page(5);
            }
            let mut p = Program::new(app);
            p.settle(0.5);
            p.resize(owner, Vec2::new(1200., 900.));
            p.settle(0.3);
            // Both the third day of a band and the previous month's last day
            // must survive the pointer travelling over to a separate menu.
            for band in [true, false] {
                let day = if band {
                    start + chrono::Duration::days(2)
                } else {
                    start.with_day(1).unwrap().pred_opt().unwrap()
                };
                let cell = p
                    .app
                    .targets
                    .iter()
                    .find(|t| {
                        t.viewport == owner && matches!(t.kind, Destination::Date(d) if d == day)
                    })
                    .unwrap()
                    .rect;
                let mut pos = cell.center();
                if band {
                    pos.y = p.text(owner, "검토 기간").expect("band").y;
                }
                let count = p.app.data.notes.len();
                p.right_click(owner, pos);
                let menu = p
                    .windows()
                    .into_iter()
                    .find(|w| w.1 == "메모 메뉴")
                    .expect("date menu")
                    .0;
                assert_eq!(p.text(menu, "스티커로 열기").is_some(), band);
                if !band {
                    assert_eq!(p.text(menu, "캘린더 설정").is_some(), owner == calendar);
                }
                let at = p.text(menu, "새 스티커").expect("create a sticker");
                p.click(menu, at);
                assert_eq!(p.app.data.notes.len(), count + 1);
                assert_eq!(p.app.data.notes[count].date, Some(day));
                assert_eq!(p.app.studio.windows[&count].mode, Mode::Sticker);
                assert_eq!(p.app.data.notes[0].date, Some(start));
                assert_eq!(p.app.data.notes[0].duration, 4);
            }
        }
    }

    #[test]
    fn standing_calendar_respects_new_memo_permission_for_the_date_menu() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 7).unwrap();
        let calendar = egui::ViewportId::from_hash_of("calendar");
        let mut app = App::sample(day);
        app.day = day.with_day(20).unwrap();
        app.month = day.with_day(1).unwrap();
        app.show_calendar();
        app.cal.standing = Some(Standing { hwnd: 0 });
        let mut p = crate::program_tests::Program::new(app);
        p.settle(0.4);
        let cell = p
            .app
            .targets
            .iter()
            .find(|t| {
                t.viewport == calendar && matches!(t.kind,dragging::Destination::Date(d) if d==day)
            })
            .unwrap()
            .rect;
        for (input, new_memo) in [(false, true), (true, false), (true, true)] {
            p.app.prefs.stand_input = input;
            p.app.prefs.stand_new_memo = new_memo;
            p.right_click(calendar, cell.center_bottom() - Vec2::new(0., 4.));
            let menu = p.windows().into_iter().find(|w| w.1 == "메모 메뉴");
            assert_eq!(menu.is_some(), input && new_memo);
            if let Some((menu, ..)) = menu {
                assert!(p.text(menu, "캘린더 설정").is_none());
                let at = p.text(menu, "새 일정").unwrap();
                let id = p.app.data.notes.len();
                p.click(menu, at);
                assert_eq!(p.app.data.notes[id].date, Some(day));
                assert_eq!(p.app.studio.windows[&id].mode, crate::studio::Mode::Editor);
            }
        }
    }

    #[test]
    fn calendar_menu_yields_focus_to_the_requested_memo() {
        use crate::studio::Mode;
        use egui::ViewportId;
        let day = chrono::NaiveDate::from_ymd_opt(2026, 11, 10).unwrap();
        let mut app = App::sample(day);
        app.day = day.succ_opt().unwrap();
        app.month = day.with_day(1).unwrap();
        app.studio.windows.clear();
        let mut note = crate::Note::new("약속", Some(day), 0);
        note.untimed = true;
        app.data.notes = vec![note].into();
        app.show_calendar();
        let mut p = crate::program_tests::Program::new(app);
        let calendar = ViewportId::from_hash_of("calendar");
        p.settle(0.5);
        p.resize(calendar, Vec2::new(920., 720.));
        p.settle(0.3);
        for (label, mode) in [
            ("스티커로 열기", Mode::Sticker),
            ("크게 열기", Mode::Editor),
        ] {
            p.give_keys(Some(calendar));
            let pos = p.text(calendar, "약속").expect("scheduled band");
            p.right_click(calendar, pos);
            let menu = p
                .windows()
                .into_iter()
                .find(|w| w.1 == "메모 메뉴")
                .unwrap()
                .0;
            let at = p.text(menu, label).expect("open command");
            let before = p.asked().len();
            p.click(menu, at);
            let asked = p.asked();
            let focus = asked[before..]
                .iter()
                .filter(|s| s.ends_with(": Focus"))
                .collect::<Vec<_>>();
            assert_eq!(focus.len(), 1, "{focus:?}");
            assert_eq!(p.keys(), Some(crate::studio::viewport(0)));
            assert_eq!(p.app.studio.windows[&0].mode, mode);
        }
    }

    /// The options of the calendar, 내 기념일 among them, open over its own
    /// window: nobody has to leave it for the main one.
    #[test]
    fn the_settings_of_the_calendar_open_over_its_window() {
        use crate::picture::Camera;
        let day = chrono::NaiveDate::from_ymd_opt(2026, 12, 16).unwrap();
        let mut app = App::sample(day);
        app.cal.read_place(&crate::storage::SettingsRec {
            cal_state: 1,
            cal_px: Some([0., 0., 480., 420.]),
            ..Default::default()
        });
        let mut cam = Camera::new(Vec2::splat(20.));
        let mut run = |cam: &mut Camera, window: &str, events| {
            cam.send(window, events);
            cam.frame(vec![], |ctx| {
                app.theme(ctx);
                app.calendar_dock(ctx);
            });
            app.desktop.settings_dialog
        };
        let (calendar, menu) = ("OhMemoJang · 캘린더", "메모 메뉴");
        for _ in 0..2 {
            run(&mut cam, calendar, vec![]);
        }
        let blank = cam.find(calendar, "15").unwrap() + Vec2::new(30., 30.);
        for mut events in Camera::click(blank) {
            for e in &mut events {
                if let egui::Event::PointerButton { button, .. } = e {
                    *button = egui::PointerButton::Secondary;
                }
            }
            run(&mut cam, calendar, events);
        }
        for _ in 0..4 {
            run(&mut cam, calendar, vec![]);
        }
        let entry = cam.find(menu, "캘린더 설정").expect("in the menu");
        let mut opened = None;
        for events in Camera::click(entry) {
            opened = run(&mut cam, menu, events);
        }
        assert_eq!(opened, Some(crate::settings::CALENDAR));
    }

    /// The pointer on a vacation of the calendar on the desktop, and the
    /// window in which its word is written.
    #[test]
    #[ignore]
    fn vacation_on_the_desktop_pictures() {
        use crate::picture::Camera;
        const CALENDAR: &str = "OhMemoJang · 캘린더";
        for dark in [false, true] {
            let day = chrono::NaiveDate::from_ymd_opt(2026, 12, 16).unwrap();
            let mut app = App::sample(day);
            app.dark = dark;
            app.toggle_vacation(day);
            app.toggle_vacation(day + chrono::Duration::days(1));
            app.cal.read_place(&crate::storage::SettingsRec {
                cal_state: 1,
                cal_px: Some([0., 0., 860., 720.]),
                ..Default::default()
            });
            app.cal.standing = Some(Standing { hwnd: 0 });
            let mut cam = Camera::new(Vec2::splat(100.));
            let run = |app: &mut App, cam: &mut Camera, events| {
                cam.send(CALENDAR, events);
                cam.frame(vec![], |ctx| {
                    app.theme(ctx);
                    app.calendar_dock(ctx);
                    app.desktop_dialogs(ctx);
                });
            };
            for _ in 0..3 {
                run(&mut app, &mut cam, vec![]);
            }
            let cells = &app.cal_cells.values().next().unwrap().1;
            let cell = cells.iter().find(|c| c.1 == day).unwrap().0;
            // It is known in pixels, two of them to a point here.
            let word = cell.min / 2. + Vec2::new(40., 20.);
            for _ in 0..3 {
                run(&mut app, &mut cam, vec![egui::Event::PointerMoved(word)]);
            }
            let name = |n: &str| format!("desk_{n}{}", if dark { "_dark" } else { "" });
            cam.save(CALENDAR, &name("vacation"));
            for events in Camera::click(word) {
                run(&mut app, &mut cam, events);
            }
            for _ in 0..3 {
                run(&mut app, &mut cam, vec![]);
            }
            cam.save("휴가 이름", &name("vacation_word"));
        }
    }

    #[test]
    fn the_standing_calendar_lets_through_only_what_is_turned_on() {
        let mut app = App::sample(chrono::NaiveDate::from_ymd_opt(2026, 11, 20).unwrap());
        let all = [
            StandFeature::NewMemo,
            StandFeature::Range,
            StandFeature::Drop,
            StandFeature::Band,
            StandFeature::Move,
        ];
        // Not standing: everything works.
        assert!(all.iter().all(|&f| app.stand_feature_on(f)));
        app.cal.standing = Some(Standing { hwnd: 0 });
        // On by default, and each option can be left out.
        assert!(all.iter().all(|&f| app.stand_feature_on(f)));
        // Turned off: only something to look at.
        app.prefs.stand_input = false;
        assert!(all.iter().all(|&f| !app.stand_feature_on(f)));
        app.prefs.stand_input = true;
        app.prefs.stand_drop = false;
        assert!(!app.stand_feature_on(StandFeature::Drop));
        assert!(app.stand_feature_on(StandFeature::Band));
        // Only the calendar window's grid is the standing calendar.
        app.prefs.stand_input = false;
        app.cal.painting = false;
        assert!(
            app.stand_allows(StandFeature::NewMemo),
            "the main window's calendar"
        );
        app.cal.painting = true;
        assert!(!app.stand_allows(StandFeature::NewMemo));
        // A sticker dropped on it is a schedule only when chosen.
        let day = chrono::NaiveDate::from_ymd_opt(2026, 11, 20).unwrap();
        let cell = Rect::from_min_max(Pos2::new(200., 10.), Pos2::new(300., 100.));
        app.cal_cells.insert(
            egui::ViewportId::from_hash_of("calendar"),
            (0., vec![(cell, day)]),
        );
        assert_eq!(app.schedule_target_at(cell.center(), 0.2), None);
        assert!(app.sticker_preview_at(cell.center(), 0.2).is_none());
        app.prefs.stand_input = true;
        app.prefs.stand_drop = true;
        assert_eq!(
            app.schedule_target_at(cell.center(), 0.2),
            Some((day, true))
        );
        assert_eq!(
            app.sticker_preview_at(cell.center(), 0.2).unwrap().date,
            day
        );
        app.prefs.stand_drop = false;
        assert!(app.sticker_preview_at(cell.center(), 0.2).is_none());
    }
}
