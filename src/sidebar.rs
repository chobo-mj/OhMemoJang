//! The menu at the left of the main window.
//!
//! One layout serves every width: the icons stand where they are, and the
//! names beside them come out from under the edge as it gets wider. The edge
//! follows the pointer; let go between icons and names, it slides to the
//! nearer of the two.
use crate::icons::{self, Icon};
use crate::prefs::{SIDEBAR_ICONS, SIDEBAR_MAX, SIDEBAR_PADDING, SIDEBAR_START};
use crate::*;
use egui::{pos2, Align2, CursorIcon, Event, FontId, PointerButton, Pos2, Rect, Response, Sense};

/// The way between two of its widths takes this long (seconds).
const SLIDE: f64 = 0.18;
/// How far from its edge it is taken hold of; and where the window can be
/// moved again (egui also gives a press to what is 5 points away).
const GRIP: f32 = 6.;
pub const BESIDE_EDGE: f32 = GRIP + 6.;
/// The side of an icon's place: all the room there is without names.
const ICON: f32 = SIDEBAR_ICONS - SIDEBAR_PADDING;
/// The least room everything is laid out for that comes with the names.
const NAMES: f32 = SIDEBAR_START - SIDEBAR_PADDING;
/// The height of an entry, the least it is squeezed to, and the space
/// below the pages.
const ROW: f32 = 33.;
const ROW_MIN: f32 = 18.;
const BELOW_PAGES: f32 = 18.;

#[derive(Clone, Debug, PartialEq)]
pub struct Sidebar {
    /// How wide it is drawn; 0 is hidden.
    width: f32,
    /// Where it comes to rest: 0, [`SIDEBAR_ICONS`], or wide enough for names.
    rest: f32,
    /// Its width with names, for the next time it has them.
    wide: f32,
    /// On the way to `rest`: from where, and since when, once a frame saw it.
    slide: Option<(f32, Option<f64>)>,
    /// Its edge is held by the pointer: where it rested before.
    drag: Option<f32>,
    /// It was opened for a search only, and goes back to this width after it.
    peek: Option<f32>,
    /// The most a window of this size gives it; its own width is kept.
    most: f32,
}

/// Where the edge goes when it is let go at `width`.
fn nearest(width: f32) -> f32 {
    if width < SIDEBAR_ICONS / 2. {
        0.
    } else if width < (SIDEBAR_ICONS + SIDEBAR_START) / 2. {
        SIDEBAR_ICONS
    } else {
        width.clamp(SIDEBAR_START, SIDEBAR_MAX)
    }
}

impl Sidebar {
    pub fn new(rest: f32, wide: f32) -> Self {
        Self {
            width: rest,
            rest,
            wide: if rest > SIDEBAR_ICONS { rest } else { wide },
            slide: None,
            drag: None,
            peek: None,
            most: SIDEBAR_MAX,
        }
    }
    /// A third of the window at most: the rest is for the page.
    fn fit(&mut self, window: f32) {
        self.most = (window * 0.3).clamp(SIDEBAR_START, SIDEBAR_MAX);
    }
    fn shown(&self) -> f32 {
        self.width.min(self.most)
    }
    fn has_names(&self) -> bool {
        self.rest > SIDEBAR_ICONS
    }
    pub fn hidden(&self) -> bool {
        self.rest <= 0.
    }
    /// Its width changes: every frame has to be drawn.
    pub fn moving(&self) -> bool {
        self.slide.is_some() || self.drag.is_some()
    }
    fn go(&mut self, rest: f32) {
        self.rest = rest;
        if self.has_names() {
            self.wide = rest;
        }
        self.slide = (self.width != rest).then_some((self.width, None));
        self.peek = None;
    }
    pub fn open(&mut self) {
        self.go(self.wide);
    }
    fn fold(&mut self) {
        self.go(SIDEBAR_ICONS);
    }
    /// The search box is wanted: with it the names, until the search is over.
    pub fn open_for_search(&mut self) {
        if !self.has_names() {
            let before = self.rest;
            self.open();
            self.peek = Some(before);
        }
    }
    fn search_over(&mut self) {
        if let Some(before) = self.peek {
            self.go(before);
        }
    }
    /// The widths to keep: at rest, and with names.
    pub fn kept(&self) -> (Option<f32>, f32) {
        let rest = self.peek.unwrap_or(self.rest);
        // Hidden is for now; the next time it is there again.
        (
            (rest > 0. && self.drag.is_none()).then_some(rest),
            self.wide,
        )
    }
    fn slide(&mut self, now: f64) {
        let Some((from, since)) = &mut self.slide else {
            return;
        };
        // The first frame already moves.
        let since = *since.get_or_insert(now - 1. / 60.);
        let t = ((now - since) / SLIDE).clamp(0., 1.) as f32;
        self.width = *from + (self.rest - *from) * (1. - (1. - t).powi(3));
        if t >= 1. {
            self.width = self.rest;
            self.slide = None;
        }
    }
    /// One frame of holding the edge.
    ///
    /// A release that never arrives (another window took the mouse or the
    /// focus, the pointer was lost) puts the edge back instead of leaving it
    /// stuck to the pointer, where the next click anywhere would move it.
    fn edge(&mut self, left: f32, events: &[Event], focused: bool, free: impl Fn(Pos2) -> bool) {
        for event in events {
            match event {
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    ..
                } => {
                    if self.drag.is_some() && !pressed {
                        self.drag = None;
                        self.go(nearest(self.width));
                    } else if *pressed && self.at_edge(left, *pos) && free(*pos) {
                        self.drag = Some(self.rest);
                        self.slide = None;
                    }
                }
                Event::PointerMoved(pos) if self.drag.is_some() => {
                    self.width = (pos.x - left).clamp(0., self.most);
                }
                Event::PointerGone | Event::WindowFocused(false) => self.let_go(),
                _ => {}
            }
        }
        if !focused {
            self.let_go();
        }
    }
    fn let_go(&mut self) {
        if let Some(from) = self.drag.take() {
            let peek = self.peek;
            self.go(from);
            self.peek = peek;
        }
    }
    fn at_edge(&self, left: f32, p: Pos2) -> bool {
        !self.hidden() && (p.x - left - self.shown()).abs() <= GRIP
    }
}

fn search_field() -> egui::Id {
    egui::Id::new(("search_field", "global_search"))
}

/// What a width shows.
#[derive(Clone, Copy)]
struct Shape {
    /// The room inside, for the icons at least.
    room: f32,
    /// How far it is from the icons (0) to the names (1).
    open: f32,
    /// How visible the names are, and what stands for them without.
    names: f32,
    icons: f32,
}
impl Shape {
    fn of(width: f32) -> Self {
        let room = (width - SIDEBAR_PADDING).max(ICON);
        let open = ((room - ICON) / (NAMES - ICON)).clamp(0., 1.);
        let part = |from: f32, to: f32| ((open - from) / (to - from)).clamp(0., 1.);
        Self {
            room,
            open,
            names: part(0.2, 0.9),
            icons: 1. - part(0., 0.35),
        }
    }
}

/// An entry of a menu: its icon, then its name.
pub struct Entry<'a> {
    pub icon: Icon,
    pub name: &'a str,
    pub selected: bool,
    pub badge: Option<String>,
    /// The one command among the pages.
    pub strong: bool,
    pub height: f32,
}
impl<'a> Entry<'a> {
    pub fn new(icon: Icon, name: &'a str, selected: bool) -> Self {
        Self {
            icon,
            name,
            selected,
            badge: None,
            strong: false,
            height: ROW,
        }
    }
    /// `names` tells how visible the name is (0 to 1).
    pub fn show(self, ui: &mut egui::Ui, width: f32, names: f32) -> Response {
        let tone = ui::t(ui);
        let paper = ui::paper(ui);
        let (selected, strong) = (self.selected, self.strong);
        let size = Vec2::new(width, self.height);
        let (rect, r) = ui.allocate_exact_size(size, Sense::click());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, self.name));
        if selected || r.hovered() || strong {
            let fill = match () {
                _ if paper && strong => tone.ink,
                _ if paper && selected => ui::MEMO_YELLOW,
                _ if selected || strong => tone.accent_soft,
                _ => tone.hover,
            };
            let rect = rect.shrink2(Vec2::new(0., 1.));
            ui.painter().rect_filled(rect, 8., fill);
        }
        if selected && !paper {
            let long = if ui::variant(ui) == 2 { 22. } else { 16. };
            let min = rect.left_top() + Vec2::new(0., 7. - (ROW - self.height) / 2.);
            let marker = Rect::from_min_size(min, Vec2::new(3., long));
            ui.painter().rect_filled(marker, 2., ui::accent(ui));
        }
        let highlight = if paper && strong {
            ui::MEMO_YELLOW
        } else if paper {
            tone.ink
        } else if ui.visuals().dark_mode {
            Color32::from_rgb(255, 164, 140)
        } else {
            ui::accent(ui)
        };
        let lit = selected || strong;
        let place = pos2(rect.left() + ICON / 2., rect.center().y);
        let ink = if lit { highlight } else { tone.muted };
        let place = Rect::from_center_size(place, Vec2::splat(17.));
        icons::paint_icon(ui.painter(), place, self.icon, ink);
        if names > 0. {
            let clip = rect.intersect(ui.clip_rect());
            let ink = if lit { highlight } else { tone.ink };
            ui.painter().with_clip_rect(clip).text(
                pos2(rect.left() + ICON, rect.center().y),
                Align2::LEFT_CENTER,
                self.name,
                FontId::proportional(13.5),
                ink.gamma_multiply(names),
            );
        }
        if let Some(text) = self.badge {
            // At the end of the row, or on the icon's shoulder.
            let end = pos2(rect.right() - 14., rect.center().y);
            let shoulder = pos2(rect.left() + ICON - 8., rect.top() + 9.);
            for (at, font, size, seen) in [
                (end, 11., Vec2::new(22., 20.), names),
                (shoulder, 9., Vec2::splat(14.), 1. - names * 2.),
            ] {
                if seen <= 0. {
                    continue;
                }
                let ink = highlight.gamma_multiply(seen);
                let font = FontId::proportional(font);
                let text = ui.painter().layout_no_wrap(text.clone(), font, ink);
                let wide = (text.size().x + size.x * 0.5).max(size.x);
                let pill = Rect::from_center_size(at, Vec2::new(wide, size.y));
                let fill = tone.accent_soft.gamma_multiply(seen);
                ui.painter().rect_filled(pill, 10., fill);
                ui.painter().galley(at - text.size() / 2., text, ink);
            }
        }
        let r = r.on_hover_cursor(CursorIcon::PointingHand);
        if names < 0.5 {
            r.on_hover_text(self.name)
        } else {
            r
        }
    }
}

impl App {
    /// The menu with its edge.
    pub(crate) fn sidebar_panel(&mut self, ctx: &egui::Context) {
        let left = ctx.screen_rect().left();
        self.sidebar.fit(ctx.screen_rect().width());
        // Only a free edge can be grabbed: not under a popup, menu or tip,
        // and not while a card or sticker is being dragged.
        let free = |pos: Pos2| {
            ctx.dragged_id().is_none()
                && ctx
                    .layer_id_at(pos)
                    .is_none_or(|l| l.order == egui::Order::Background)
        };
        let (events, focused, now) = ctx.input(|i| (i.events.clone(), i.focused, i.time));
        self.sidebar.edge(left, &events, focused, free);
        self.sidebar.slide(now);
        if self.sidebar.slide.is_some() {
            ctx.request_repaint();
        }
        let (rest, wide) = self.sidebar.kept();
        self.prefs.sidebar_width = rest.unwrap_or(self.prefs.sidebar_width);
        self.prefs.sidebar_wide = wide;
        // `free` reads the context: never inside `ctx.input` (its lock is
        // held there, and taking it again hangs the program).
        let hover = ctx.input(|i| i.pointer.hover_pos());
        if self.sidebar.drag.is_some()
            || hover.is_some_and(|p| self.sidebar.at_edge(left, p) && free(p))
        {
            ctx.set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        let width = self.sidebar.shown();
        if width < 1. {
            return;
        }
        let shape = Shape::of(width);
        egui::SidePanel::left("sidebar")
            .exact_width(width)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(self.app_tone().sidebar))
            .show(ctx, |ui| {
                let panel = ui.max_rect();
                // The window can be moved here as well.
                let room = Vec2::new((panel.width() - BESIDE_EDGE).max(0.), chrome::BAR);
                chrome::drag_area(ui, Rect::from_min_size(panel.min, room), true);
                let inside = Rect::from_min_size(
                    panel.min + Vec2::new(SIDEBAR_PADDING / 2., 14.),
                    Vec2::new(shape.room, panel.height() - 26.),
                );
                let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inside));
                self.sidebar_ui(&mut ui, shape);
            });
    }

    fn sidebar_ui(&mut self, ui: &mut egui::Ui, shape: Shape) {
        let Shape { room, names, .. } = shape;
        sidebar_head(ui, shape);
        ui.add_space(10.);
        // What stands at the right of a row comes with the names.
        let aside = 28. + ui.spacing().item_spacing.x;
        let row = room - aside * shape.open;
        self.sidebar_search(ui, shape, row);
        ui.add_space(8.);
        ui.horizontal(|ui| {
            let mut quick = Entry::new(Icon::PlusCircle, "빠른 메모", false);
            quick.strong = true;
            let quick = quick.show(ui, row, names);
            if quick.on_hover_text("새 스티커 메모").clicked() {
                self.new_sticker();
            }
            if names > 0. {
                ui.multiply_opacity(names);
                if icons::icon_button(ui, Icon::Sidebar, "메뉴 접기").clicked() {
                    self.sidebar.fold();
                }
            }
        });
        ui.add_space(6.);
        let today = Local::now().date_naive();
        let mut cache = std::mem::take(&mut self.lists);
        let key = lists::key((today, self.data.notes.len()));
        let today_count = *cache.get("today_count", key, || {
            self.data
                .notes
                .iter()
                .enumerate()
                .filter(|(i, n)| self.visible(*i) && n.occurs(today) && !n.done_on(Some(today)))
                .count()
        });
        self.lists = cache;
        // The footer stands at the bottom of the visible panel, whatever is
        // above it.
        let clip = ui.clip_rect();
        let floor = clip.bottom() - 48. - 36. * shape.icons;
        // In a low window (a laptop with large letters) the pages move
        // together, so that nothing lies on the footer.
        let gap = ui.spacing().item_spacing.y;
        let hidden = &self.prefs.hidden_pages;
        let pages = PAGES.iter().filter(|(p, ..)| !hidden.contains(p)).count() as f32;
        // The entry of the projects, or their heading and two of them.
        let projects = ROW + 60. * names;
        let free = floor - ui.cursor().top() - projects - pages * (ROW + gap);
        let below = BELOW_PAGES.min(free).max(4.);
        let pitch = (ROW + gap + (free - below).min(0.) / pages.max(1.)).max(ROW_MIN);
        ui.spacing_mut().item_spacing.y = (pitch - ROW).max(0.);
        for (page, name, icon) in PAGES {
            if self.prefs.hidden_pages.contains(&page) {
                continue;
            }
            let selected = page_shown(page, self.page) && !self.settings;
            let mut entry = Entry::new(icon, name, selected);
            entry.badge = (page == 2 && today_count > 0).then(|| today_count.to_string());
            entry.height = pitch.min(ROW);
            let r = entry.show(ui, room, names);
            if page == 6 {
                tutorial::mark(ui.ctx(), tutorial::Spot::NavUtilities, r.rect);
            }
            if page == 7 {
                tutorial::mark(ui.ctx(), tutorial::Spot::NavClipboard, r.rect);
            }
            if r.clicked() {
                self.open_page(page);
            }
        }
        ui.spacing_mut().item_spacing.y = gap;
        ui.add_space(below);
        // The projects by name, or one entry that lists them.
        let place = ui.available_rect_before_wrap();
        if names > 0. {
            let width = room.max(NAMES);
            let place = Rect::from_min_size(place.min, Vec2::new(width, place.height()));
            let mut ui = ui.new_child(egui::UiBuilder::new().id_salt("projects").max_rect(place));
            ui.multiply_opacity(names);
            self.sidebar_projects(&mut ui);
        }
        if shape.icons > 0. {
            let mut ui = ui.new_child(egui::UiBuilder::new().id_salt("project").max_rect(place));
            ui.multiply_opacity(shape.icons);
            self.project_menu(&mut ui);
        }
        let footer = |up: f32| {
            Rect::from_min_size(
                pos2(place.left(), clip.bottom() - 48. - up),
                Vec2::new(room, 36.),
            )
        };
        if shape.icons > 0. {
            let place = egui::UiBuilder::new()
                .id_salt("unfold")
                .max_rect(footer(36.));
            let mut ui = ui.new_child(place);
            ui.multiply_opacity(shape.icons);
            let unfold = Entry::new(Icon::Sidebar, "메뉴 펼치기", false);
            if unfold.show(&mut ui, ICON, 0.).clicked() {
                self.sidebar.open();
            }
        }
        let mut ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("sidebar_settings_footer")
                .max_rect(footer(0.)),
        );
        let settings = Entry::new(Icon::Settings, "설정", self.settings);
        if settings.show(&mut ui, room, names).clicked() {
            self.settings = !self.settings;
        }
        if names > 0. && !self.search_goes_on(ui.ctx()) {
            self.sidebar.search_over();
        }
    }

    /// The search box is in use, or a click in the menu that was opened for
    /// it is not done yet: folding would pull its target from under the
    /// pointer, and take a menu that hangs from it along.
    fn search_goes_on(&self, ctx: &egui::Context) -> bool {
        self.extra.search_mode
            || !self.search.is_empty()
            || self.extra.search_options
            || ctx.memory(|m| m.has_focus(search_field()))
            || ctx.input(|i| i.pointer.any_down())
            || float::shown_in(ctx)
            || ctx.has_child_viewports()
    }

    fn sidebar_search(&mut self, ui: &mut egui::Ui, shape: Shape, width: f32) {
        ui.horizontal(|ui| {
            let (rect, r) = ui.allocate_exact_size(Vec2::new(width, 30.), Sense::click());
            let edit = search_field();
            let focused = ui.memory(|m| m.has_focus(edit));
            let tone = ui::t(ui);
            let hovered = shape.names < 0.5 && r.hovered();
            let fill = if hovered { tone.hover } else { tone.field };
            ui.painter().rect_filled(rect, 7., fill);
            if focused {
                let line = egui::Stroke::new(1.0_f32, ui::accent(ui).gamma_multiply(0.7));
                let inside = egui::StrokeKind::Inside;
                ui.painter().rect_stroke(rect, 7., line, inside);
            }
            let icon = pos2(rect.left() + ICON / 2., rect.center().y);
            let icon = Rect::from_center_size(icon, Vec2::splat(15.));
            icons::paint_icon(ui.painter(), icon, Icon::Search, tone.muted);
            if shape.names <= 0. {
                let r = r.on_hover_cursor(CursorIcon::PointingHand);
                if r.on_hover_text("검색").clicked() {
                    self.sidebar.open_for_search();
                    self.focus_search = true;
                }
                return;
            }
            let text = Rect::from_min_max(
                pos2(rect.left() + ICON - 4., rect.top()),
                pos2(rect.right() - 6., rect.bottom()),
            );
            ui.multiply_opacity(shape.names);
            // In a child: what comes next goes beside the whole field, not
            // beside the text in it.
            let layout = egui::Layout::centered_and_justified(egui::Direction::TopDown);
            let mut field = ui.new_child(egui::UiBuilder::new().max_rect(text).layout(layout));
            // The letters of the menu are as large as they are.
            let letters = egui::TextStyle::Body.resolve(ui.style()).size.min(16.);
            field.set_clip_rect(rect.intersect(ui.clip_rect()));
            let typed = field.add(
                egui::TextEdit::singleline(&mut self.search)
                    .id(edit)
                    .frame(false)
                    .vertical_align(egui::Align::Center)
                    .font(egui::FontId::proportional(letters))
                    .hint_text("검색")
                    .desired_width(text.width()),
            );
            if std::mem::take(&mut self.focus_search) {
                typed.request_focus();
            }
            if typed.changed() {
                self.search_typed();
            }
            let on = self.extra.search_options;
            if icons::toggle_icon(ui, Icon::Filter, "상세 검색", on).clicked() {
                self.extra.search_options = !on;
            }
        });
    }

    fn sidebar_projects(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add_space(8.);
            ui::caption(ui, "프로젝트");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icons::small_icon(ui, Icon::Settings, "프로젝트 관리").clicked() {
                    self.extra.project_manager = true;
                }
                let notebook = "프로젝트 수첩 (따로 띄우기)";
                if icons::small_icon(ui, Icon::Detach, notebook).clicked() {
                    self.toggle_project_dock();
                }
            });
        });
        ui.add_space(2.);
        // egui keeps a scroll area at least 64 points high unless told
        // otherwise; in a short window that put the list under "설정".
        egui::ScrollArea::vertical()
            .id_salt("sidebar_projects")
            .max_height((ui.available_height() - 48.).max(0.))
            .min_scrolled_height(0.)
            .show(ui, |ui| self.project_rows(ui));
    }

    /// Without names there is no room for the projects: one entry lists them.
    fn project_menu(&mut self, ui: &mut egui::Ui) {
        let (rect, r) = ui.allocate_exact_size(Vec2::new(ICON, 33.), Sense::click());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "프로젝트"));
        let chosen = self.project_filter.is_some();
        let tone = ui::t(ui);
        if chosen || r.hovered() {
            let fill = if chosen { tone.accent_soft } else { tone.hover };
            let rect = rect.shrink2(Vec2::new(0., 1.));
            ui.painter().rect_filled(rect, 8., fill);
        }
        let ink = if chosen { ui::accent(ui) } else { tone.muted };
        let font = FontId::proportional(18.);
        let center = Align2::CENTER_CENTER;
        ui.painter().text(rect.center(), center, "#", font, ink);
        let popup = ui.id().with("project_menu");
        let r = r.on_hover_cursor(CursorIcon::PointingHand);
        if r.clicked() {
            ui.memory_mut(|m| m.toggle_popup(popup));
        }
        float::popup(ui, popup, &r, 214., |ui| {
            egui::ScrollArea::vertical()
                .max_height(360.)
                .show(ui, |ui| self.project_rows(ui));
            ui.separator();
            if icons::menu_item(ui, Icon::Detach, "프로젝트 수첩", None).clicked() {
                self.toggle_project_dock();
                ui.memory_mut(|m| m.toggle_popup(popup));
            }
            if icons::menu_item(ui, Icon::Settings, "프로젝트 관리", None).clicked() {
                self.extra.project_manager = true;
                ui.memory_mut(|m| m.toggle_popup(popup));
            }
        });
        r.on_hover_text("프로젝트");
    }

    fn project_rows(&mut self, ui: &mut egui::Ui) {
        let mut any = false;
        let mut chosen = None;
        let mut noted = None;
        let mut rename = None;
        let mut delete = None;
        for i in 0..self.data.projects.len() {
            let p = &self.data.projects[i];
            if self.extra.hidden_projects.contains(&i) || self.extra.deleted_projects.contains(&i) {
                continue;
            }
            any = true;
            let selected = self.project_filter == Some(i);
            let color = self.project_mark(i, ui::t(ui).sidebar);
            let r = studio::project_button(ui, p, selected, color);
            let r = tutorial::marked(r, tutorial::Spot::Projects);
            if r.clicked() {
                chosen = Some(i);
            }
            float::context_menu(&r, 200., |ui| {
                self.list_create_items(
                    ui,
                    catalog::Place::Project(catalog::ProjectBranch::Project(i), false),
                );
                ui.separator();
                if let Some(show) = self.project_dock_item(ui, i) {
                    noted = Some((i, show));
                }
                if icons::menu_item(ui, Icon::Edit, "이름 바꾸기", None).clicked() {
                    rename = Some(i);
                }
                ui.separator();
                if icons::menu_item(ui, Icon::Trash, "삭제", None).clicked() {
                    delete = Some(i);
                }
            });
        }
        if let Some(p) = chosen {
            self.choose_project(p);
        }
        if let Some((p, show)) = noted {
            self.put_in_project_dock(p, show);
        }
        if let Some(p) = rename {
            self.ask_project_name(p);
        }
        if let Some(p) = delete {
            self.ask_delete(catalog::Holder::Project(p));
        }
        if !any {
            ui.horizontal(|ui| {
                ui.add_space(8.);
                ui::hint(ui, "메모에서 프로젝트를 만들면 여기에 나와요");
            });
        }
    }
}

/// The banner, and the program's icon where there is no room for it. On the
/// way the icon goes where the banner has the same figure.
fn sidebar_head(ui: &mut egui::Ui, shape: Shape) {
    let width = shape.room.max(NAMES);
    let size = Vec2::new(width, width / ui::banner_ratio());
    let head = Rect::from_min_size(ui.cursor().min, size);
    ui.allocate_exact_size(Vec2::new(shape.room, size.y), Sense::hover());
    let there = (shape.open / 0.6).min(1.);
    ui::paint_banner(ui, head, there);
    if there >= 1. {
        return;
    }
    let id = egui::Id::new("sidebar_app_icon");
    let known = ui.data(|d| d.get_temp::<egui::TextureHandle>(id));
    let texture = known.unwrap_or_else(|| {
        let icon = app_icon::window();
        let size = [icon.width as usize, icon.height as usize];
        let image = egui::ColorImage::from_rgba_unmultiplied(size, &icon.rgba);
        let linear = egui::TextureOptions::LINEAR;
        let texture = ui.ctx().load_texture("sidebar_app_icon", image, linear);
        ui.data_mut(|d| d.insert_temp(id, texture.clone()));
        texture
    });
    let mix = |a: f32, b: f32| a + (b - a) * there;
    let place = Rect::from_center_size(
        pos2(
            head.left() + mix(ICON / 2., 34.),
            head.center().y + 2. * there,
        ),
        Vec2::splat(mix(40., 44.)),
    );
    let whole = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
    let tint = Color32::WHITE.gamma_multiply(1. - there * there);
    ui.painter().image(texture.id(), place, whole, tint);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sidebar starts as narrow as its labels allow: every menu label is
    /// drawn as text (not the icon-only sidebar) and ends inside the padding.
    #[test]
    fn the_sidebar_starts_narrow_with_every_label_whole() {
        let mut app = App::sample(Local::now().date_naive());
        assert_eq!(app.sidebar.width, SIDEBAR_START);
        let ctx = egui::Context::default();
        if let Ok(bytes) = std::fs::read("C:/Windows/Fonts/malgun.ttf") {
            let mut fonts = egui::FontDefinitions::default();
            fonts
                .font_data
                .insert("korean".into(), egui::FontData::from_owned(bytes).into());
            fonts
                .families
                .get_mut(&egui::FontFamily::Proportional)
                .unwrap()
                .insert(0, "korean".into());
            ctx.set_fonts(fonts);
        }
        let draw = |app: &mut App| {
            let mut input = egui::RawInput {
                viewport_id: main_viewport(),
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(1200., 900.),
                )),
                ..Default::default()
            };
            input.viewports.entry(main_viewport()).or_default();
            ctx.run(input, |ctx| {
                app.theme(ctx);
                app.main_ui(ctx);
            })
        };
        draw(&mut app);
        let output = draw(&mut app);
        let edge = SIDEBAR_START - SIDEBAR_PADDING / 2.;
        for label in PAGES
            .iter()
            .map(|&(_, name, _)| name)
            .chain(["빠른 메모", "설정"])
        {
            let rect = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.job.text == label => {
                        Some(t.visual_bounding_rect())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("‘{label}’ is drawn as text"));
            assert!(
                rect.right() <= edge + 0.5,
                "‘{label}’ ends at {} past {edge}",
                rect.right()
            );
        }
    }

    /// At the smallest window the program allows (980×640) the sidebar's
    /// project list ends above "설정": no project name is drawn under it.
    #[test]
    fn the_project_list_stays_above_settings_in_the_smallest_window() {
        let mut app = App::sample(Local::now().date_naive());
        let ctx = egui::Context::default();
        if let Ok(bytes) = std::fs::read("C:/Windows/Fonts/malgun.ttf") {
            let mut fonts = egui::FontDefinitions::default();
            fonts
                .font_data
                .insert("korean".into(), egui::FontData::from_owned(bytes).into());
            fonts
                .families
                .get_mut(&egui::FontFamily::Proportional)
                .unwrap()
                .insert(0, "korean".into());
            ctx.set_fonts(fonts);
        }
        let draw = |app: &mut App| {
            let mut input = egui::RawInput {
                viewport_id: main_viewport(),
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(980., 640.),
                )),
                ..Default::default()
            };
            input.viewports.entry(main_viewport()).or_default();
            ctx.run(input, |ctx| {
                app.theme(ctx);
                app.main_ui(ctx);
            })
        };
        draw(&mut app);
        let output = draw(&mut app);
        // The visible part of each sidebar text with this label.
        let seen = |label: &str| -> Vec<egui::Rect> {
            output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t)
                        if t.galley.job.text == label
                            && t.visual_bounding_rect().left() < app.sidebar.width =>
                    {
                        Some(s.clip_rect.intersect(t.visual_bounding_rect()))
                    }
                    _ => None,
                })
                .filter(|r| r.is_positive())
                .collect()
        };
        let settings = seen("설정");
        assert_eq!(settings.len(), 1, "‘설정’ once in the sidebar");
        let settings = settings[0];
        assert!(!app.data.projects.is_empty());
        for name in &app.data.projects {
            for r in seen(name) {
                assert!(
                    r.bottom() <= settings.top(),
                    "‘{name}’ shows at {r:?}, under ‘설정’ at {settings:?}"
                );
            }
        }
    }

    fn press(x: f32, down: bool) -> Event {
        Event::PointerButton {
            pos: pos2(x, 300.),
            button: PointerButton::Primary,
            pressed: down,
            modifiers: Default::default(),
        }
    }
    fn moved(x: f32) -> Event {
        Event::PointerMoved(pos2(x, 300.))
    }
    fn settle(s: &mut Sidebar) -> f32 {
        s.slide(100.);
        s.slide(101.);
        assert!(!s.moving());
        s.width
    }

    #[test]
    fn the_edge_follows_the_pointer_and_slides_to_the_nearer_rest() {
        let free = |_| true;
        let mut s = Sidebar::new(SIDEBAR_ICONS, 240.);
        s.edge(0., &[press(SIDEBAR_ICONS + 3., true)], true, free);
        assert!(s.moving());
        assert_eq!(s.kept(), (None, 240.), "nothing is kept on the way");
        // Every width in between is shown.
        for x in [70., 100., 130., 160.] {
            s.edge(0., &[moved(x)], true, free);
            assert_eq!(s.width, x);
        }
        s.edge(0., &[press(160., false)], true, free);
        assert_eq!(s.width, 160., "it does not jump");
        s.slide(5.);
        assert!(s.width > 160. && s.width < SIDEBAR_START);
        assert_eq!(settle(&mut s), SIDEBAR_START);
        assert_eq!(s.kept(), (Some(SIDEBAR_START), SIDEBAR_START));
        // Wider than its names need it stays where it is let go.
        s.edge(0., &[press(SIDEBAR_START, true), moved(300.)], true, free);
        s.edge(0., &[press(300., false)], true, free);
        assert_eq!((s.width, s.moving()), (300., false));
        // Nearer to the icons; and to nothing at all.
        s.edge(0., &[press(300., true), moved(90.)], true, free);
        s.edge(0., &[press(90., false)], true, free);
        assert_eq!(settle(&mut s), SIDEBAR_ICONS);
        assert_eq!(s.kept(), (Some(SIDEBAR_ICONS), 300.));
        s.edge(0., &[press(SIDEBAR_ICONS, true), moved(-20.)], true, free);
        assert_eq!(s.width, 0.);
        s.edge(0., &[press(-20., false)], true, free);
        assert!(s.hidden() && !s.moving());
        assert_eq!(s.kept(), (None, 300.), "the next time it is there again");
        // Hidden it has no edge: that is the window's own.
        s.edge(0., &[press(2., true)], true, free);
        assert!(!s.moving());
        s.open();
        assert_eq!(settle(&mut s), 300., "as wide as it was");
        // The widest.
        s.edge(0., &[press(300., true), moved(900.)], true, free);
        assert_eq!(s.width, SIDEBAR_MAX);
    }

    #[test]
    fn a_small_window_gives_it_less_and_a_large_one_its_own_width_again() {
        let free = |_| true;
        let mut s = Sidebar::new(350., 350.);
        s.fit(980.);
        assert_eq!((s.shown(), s.kept().0), (294., Some(350.)));
        s.fit(1440.);
        assert_eq!(s.shown(), 350.);
        // Its edge is held where it is seen.
        s.fit(980.);
        s.edge(0., &[press(294., true), moved(320.)], true, free);
        assert_eq!(s.shown(), 294.);
        s.edge(0., &[moved(250.), press(250., false)], true, free);
        assert_eq!((s.shown(), s.kept().0), (250., Some(250.)));
        // The names always have their room.
        s.fit(300.);
        assert_eq!(s.shown(), SIDEBAR_START);
    }

    #[test]
    fn a_release_that_never_comes_puts_the_edge_back() {
        let free = |_| true;
        for lost in [Event::WindowFocused(false), Event::PointerGone] {
            let mut s = Sidebar::new(236., 236.);
            s.edge(0., &[press(236., true), moved(80.)], true, free);
            s.edge(0., std::slice::from_ref(&lost), true, free);
            assert_eq!(settle(&mut s), 236., "{lost:?}");
            // A later click far left does nothing.
            s.edge(0., &[press(20., true), press(20., false)], true, free);
            assert_eq!((s.width, s.moving()), (236., false));
        }
        let mut s = Sidebar::new(236., 236.);
        s.edge(0., &[press(236., true), moved(70.)], true, free);
        s.edge(0., &[], false, free);
        assert_eq!(settle(&mut s), 236., "the window lost the focus");
    }

    #[test]
    fn the_edge_is_not_grabbed_under_a_popup_or_away_from_it() {
        let mut s = Sidebar::new(236., 236.);
        s.edge(0., &[press(238., true)], true, |_| false);
        assert!(!s.moving());
        s.edge(0., &[press(250., true)], true, |_| true);
        assert!(!s.moving());
    }

    #[test]
    fn opened_for_a_search_it_folds_again_after_it() {
        let mut s = Sidebar::new(SIDEBAR_ICONS, 240.);
        s.open_for_search();
        assert_eq!(settle(&mut s), 240.);
        assert_eq!(s.kept().0, Some(SIDEBAR_ICONS), "that is not its own width");
        s.search_over();
        assert_eq!(settle(&mut s), SIDEBAR_ICONS);
        // With names it stays, and so it does once the user took hold of it.
        let mut s = Sidebar::new(240., 240.);
        s.open_for_search();
        s.search_over();
        assert_eq!((s.width, s.moving()), (240., false));
        let mut s = Sidebar::new(SIDEBAR_ICONS, 240.);
        s.open_for_search();
        settle(&mut s);
        s.edge(0., &[press(240., true), moved(250.)], true, |_| true);
        s.edge(0., &[press(250., false)], true, |_| true);
        s.search_over();
        assert_eq!(settle(&mut s), 250.);
    }

    /// The icons stand still at every width, and the names come with it.
    #[test]
    fn nothing_jumps_between_the_icons_and_the_names() {
        let mut app = App::sample(Local::now().date_naive());
        let ctx = egui::Context::default();
        let mut last: Option<(Vec<Rect>, f32)> = None;
        let mut time = 0.;
        for width in (SIDEBAR_ICONS as usize..=SIDEBAR_START as usize).step_by(4) {
            app.sidebar = Sidebar::new(SIDEBAR_START, SIDEBAR_START);
            app.sidebar.width = width as f32;
            app.sidebar.drag = Some(SIDEBAR_START);
            let mut icons = vec![];
            let mut name = 0.;
            for _ in 0..2 {
                time += 0.1;
                let input = egui::RawInput {
                    time: Some(time),
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), Vec2::new(1000., 800.))),
                    ..Default::default()
                };
                let out = ctx.run(input, |ctx| {
                    app.theme(ctx);
                    app.sidebar_panel(ctx);
                });
                icons.clear();
                for s in &out.shapes {
                    // The strokes of an icon: small, and in the icons' column.
                    let r = s.shape.visual_bounding_rect();
                    let icon = matches!(s.shape, egui::Shape::Path(_) | egui::Shape::Circle(_));
                    if icon && r.width() < 20. && r.right() < 48. && r.top() > 120. {
                        icons.push(r);
                    }
                    if let egui::Shape::Text(t) = &s.shape {
                        if t.galley.job.text == "내 작업실" {
                            name =
                                t.galley.job.sections[0].format.color.a() as f32 * t.opacity_factor;
                        }
                    }
                }
            }
            icons.retain(|r| r.top() < 500.);
            if let Some((before, faint)) = &last {
                // The search field's row and the pages.
                let still = before.iter().filter(|r| icons.contains(r)).count();
                assert!(still >= 10, "{still} icons of {} at {width}", before.len());
                assert!(name >= *faint, "{name} after {faint} at {width}");
            }
            last = Some((icons, name));
        }
        assert_eq!(last.unwrap().1, 255.);
    }

    /// A laptop whose letters are enlarged leaves the window less height
    /// than its usual least one: no entry lies on another.
    #[test]
    fn nothing_lies_on_the_footer_in_a_low_window() {
        for height in [640., 566., 520., 480.] {
            for width in [SIDEBAR_ICONS, SIDEBAR_START, SIDEBAR_MAX] {
                if width == SIDEBAR_MAX && height < 566. {
                    continue;
                }
                let mut app = App::sample(Local::now().date_naive());
                app.sidebar = Sidebar::new(width, SIDEBAR_START);
                let ctx = egui::Context::default();
                let mut icons: Vec<Rect> = vec![];
                for _ in 0..2 {
                    let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(980., height));
                    let input = egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    };
                    let _ = ctx.run(input, |ctx| {
                        app.theme(ctx);
                        app.sidebar_panel(ctx);
                    });
                    // Every clickable place in the icons' column.
                    icons = ctx.viewport(|v| {
                        let all = v.prev_pass.widgets.layers().flat_map(|(_, w)| w.iter());
                        all.filter(|w| w.sense.senses_click() && w.interact_rect.left() < 14.)
                            .map(|w| w.interact_rect)
                            .filter(|r| r.is_positive() && r.top() > 100. && r.height() < 40.)
                            .collect()
                    });
                }
                icons.sort_by(|a, b| a.top().total_cmp(&b.top()));
                assert!(icons.len() >= 10, "{} at {width} x {height}", icons.len());
                for pair in icons.windows(2) {
                    let (a, b) = (pair[0], pair[1]);
                    assert!(
                        a.bottom() <= b.top() + 0.5,
                        "{a:?} and {b:?} at {width} x {height}"
                    );
                }
                assert!(icons.last().unwrap().bottom() <= height);
                if width > SIDEBAR_ICONS {
                    // Two projects besides the pages, search and settings.
                    assert!(icons.len() >= 12, "{} at {width} x {height}", icons.len());
                }
            }
        }
    }

    /// The menu's edge reaches a little into the bar that moves the window.
    #[test]
    fn dragging_the_edge_beside_the_window_bar_does_not_move_the_window() {
        for side in [-4., 4.] {
            drag_the_edge_beside_the_window_bar(side);
        }
    }
    fn drag_the_edge_beside_the_window_bar(side: f32) {
        let mut app = App::sample(Local::now().date_naive());
        let ctx = egui::Context::default();
        let mut commands = vec![];
        let mut pointer = |app: &mut App, x: f32, down: Option<bool>| {
            let pos = pos2(x, 20.);
            let mut events = vec![Event::PointerMoved(pos)];
            events.extend(down.map(|pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            }));
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200., 800.))),
                events,
                ..Default::default()
            };
            let out = ctx.run(input, |ctx| {
                app.theme(ctx);
                app.main_ui(ctx);
            });
            commands.extend(out.viewport_output.into_values().flat_map(|v| v.commands));
        };
        for _ in 0..2 {
            pointer(&mut app, 600., None);
        }
        let edge = SIDEBAR_START + side;
        pointer(&mut app, edge, Some(true));
        for x in [20., 40., 60.] {
            pointer(&mut app, edge + x, None);
        }
        pointer(&mut app, edge + 60., Some(false));
        assert!(app.sidebar.rest > SIDEBAR_START + 40.);
        let moves = |c: &egui::ViewportCommand| matches!(c, egui::ViewportCommand::StartDrag);
        assert!(!commands.iter().any(moves), "the window moves as well");
    }

    /// What the program does with a few frames of `events`.
    fn play(app: &mut App, cam: &mut crate::picture::Camera, frames: Vec<Vec<Event>>) {
        for events in frames {
            cam.frame(events, |ctx| {
                app.theme(ctx);
                app.main_ui(ctx);
            });
        }
    }
    /// A click as a hand makes it: held for some frames.
    fn slow_click(at: Pos2) -> Vec<Vec<Event>> {
        let [press, release] = crate::picture::Camera::click(at);
        vec![press, vec![], vec![], release]
    }

    #[test]
    fn a_click_in_the_menu_opened_for_a_search_reaches_what_it_was_for() {
        let start = || {
            let mut app = App::sample(Local::now().date_naive());
            app.sidebar = Sidebar::new(SIDEBAR_ICONS, SIDEBAR_START);
            let mut cam = crate::picture::Camera::new(Vec2::new(980., 700.));
            play(&mut app, &mut cam, vec![vec![]; 2]);
            play(&mut app, &mut cam, slow_click(pos2(29., 126.)));
            play(&mut app, &mut cam, vec![vec![]; 6]);
            assert_eq!(app.sidebar.width, SIDEBAR_START, "opened for the search");
            (app, cam)
        };
        // A page by its name; then the menu folds again.
        let (mut app, mut cam) = start();
        play(&mut app, &mut cam, slow_click(pos2(100., 295.)));
        assert_eq!(app.page, 5);
        play(&mut app, &mut cam, vec![vec![]; 8]);
        assert_eq!(app.sidebar.width, SIDEBAR_ICONS);
        // 상세 검색: the box stays as long as that window is there.
        let (mut app, mut cam) = start();
        play(&mut app, &mut cam, slow_click(pos2(160., 126.)));
        assert!(app.extra.search_options);
        play(&mut app, &mut cam, vec![vec![]; 8]);
        assert_eq!(app.sidebar.width, SIDEBAR_START);
        app.extra.search_options = false;
        play(&mut app, &mut cam, vec![vec![]; 8]);
        assert_eq!(app.sidebar.width, SIDEBAR_ICONS);
    }

    /// Pictures of the menu on its way from icons to names.
    #[test]
    #[ignore]
    fn sidebar_pictures() {
        use crate::picture::Camera;
        for (look, dark) in [(0, false), (1, false), (2, false), (0, true)] {
            let mut app = App::sample(NaiveDate::from_ymd_opt(2026, 12, 27).unwrap());
            (app.light_theme, app.dark) = (look, dark);
            let mut cam = Camera::new(Vec2::new(980., 700.));
            for width in [58., 75., 95., 115., 140., 186.] {
                app.sidebar = Sidebar::new(width, SIDEBAR_START);
                for _ in 0..3 {
                    cam.frame(vec![], |ctx| {
                        app.theme(ctx);
                        app.main_ui(ctx);
                    });
                }
                let name = if dark { "dark" } else { ["a", "b", "c"][look] };
                cam.save("", &format!("side_{name}_{width}"));
            }
        }
    }
}
