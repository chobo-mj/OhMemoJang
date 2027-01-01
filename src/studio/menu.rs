//! What a memo can do, on one panel: nothing in it opens a second menu, and
//! nothing in it leads away from the memo to the main window.
use super::*;

/// Which panel a memo shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MenuKind {
    /// "더보기", or a right click on the memo.
    More,
    /// The footer's project picker.
    Project,
    /// The footer's linked memos, in the sticker's own color.
    Linked,
}
/// A list that is unfolded on the panel; one at a time.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    Project,
    Same,
    Linked,
}
/// A panel shown in its own always-on-top window, so short stickers never
/// clip it.
#[derive(Clone, Copy, Debug)]
pub struct Menu {
    kind: MenuKind,
    /// What it hangs from, in pixels of the whole desktop.
    at: Rect,
    section: Option<Section>,
    seen_focus: bool,
    away_since: Option<f64>,
    /// Opened this frame: the click that opened it may still read as a press.
    fresh: bool,
}
impl Menu {
    pub fn new(kind: MenuKind, at: Rect) -> Self {
        Self {
            kind,
            at,
            section: None,
            seen_focus: false,
            away_since: None,
            fresh: true,
        }
    }
}

/// What a panel or popup window told when it was drawn.
pub(crate) struct Shown<R> {
    pub focused: bool,
    pub escape: bool,
    pub result: Option<R>,
}

/// Where a panel of `size` goes that hangs from `from` (all in pixels):
/// below it, or above it where there is more room, always on one monitor.
pub(crate) fn hang(from: Rect, above: bool, size: Vec2, work: Rect) -> Pos2 {
    let (under, over) = (from.bottom() + 2., from.top() - 2. - size.y);
    let fits_under = under + size.y <= work.bottom();
    let fits_over = over >= work.top();
    let y = if (above && fits_over) || (!fits_under && fits_over) {
        over
    } else {
        under
    };
    crate::native_window::fit_position(Pos2::new(from.left(), y), size, work)
}

/// One borderless always-on-top window `width` points wide and as high as
/// its content, hanging from `from` (pixels of the whole desktop).
pub(crate) fn menu_window<R>(
    ctx: &egui::Context,
    id: egui::ViewportId,
    from: Rect,
    above: bool,
    width: f32,
    paper: Option<Color32>,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> Shown<R> {
    // Its height is known once its content was laid out, and a list in it
    // takes its own only when there is room: until two frames agree it is not
    // shown, so it never appears at a wrong size.
    #[derive(Clone, Copy)]
    struct Laid {
        pass: u64,
        height: f32,
        put: (Pos2, Vec2),
        /// Frames it was laid out in without being shown; none once it was.
        hidden: Option<u8>,
    }
    const PATIENCE: u8 = 6;
    let key = egui::Id::new("menu_window").with(id);
    let pass = ctx.cumulative_pass_nr();
    let laid = ctx
        .data(|d| d.get_temp::<Laid>(key))
        .filter(|l| pass.saturating_sub(l.pass) < 4);
    let screen = crate::native_window::screen_at(from.center());
    let (scale, work) = screen
        .map(|s| (s.scale * ctx.zoom_factor(), s.work))
        .unwrap_or_else(|| {
            (
                ctx.pixels_per_point(),
                Rect::from_min_size(Pos2::ZERO, Vec2::new(1280., 800.)),
            )
        });
    // Higher than the screen: its content scrolls.
    let most = work.height() / scale - 16.;
    let size = Vec2::new(width, laid.map_or(120., |l| l.height).min(most));
    let put = (hang(from, above, size * scale, work), size);
    if laid.is_none_or(|l| l.put != put) {
        crate::native_window::put(ctx, id, put.0, Some(size));
    }
    let builder = egui::ViewportBuilder::default()
        .with_title("메모 메뉴")
        .with_decorations(false)
        .with_resizable(false)
        .with_taskbar(false)
        .with_window_level(egui::WindowLevel::AlwaysOnTop);
    let mut shown = Shown {
        focused: false,
        escape: false,
        result: None,
    };
    let mut height = size.y;
    let mut hidden = laid.map_or(Some(0), |l| l.hidden);
    let mut add = Some(add);
    #[cfg(windows)]
    let owner = crate::win_style::hwnd(ctx);
    ctx.show_viewport_immediate(id, builder, |ctx, _| {
        #[cfg(windows)]
        if let Some((menu, owner)) = crate::win_style::hwnd(ctx).zip(owner) {
            crate::win_style::keep_above_panel(menu, owner);
        }
        crate::ui::in_program_look(ctx, || {
            crate::tutorial::mark(ctx, crate::tutorial::Spot::Popup, ctx.screen_rect());
            shown.focused = ctx.input(|v| v.viewport().focused == Some(true));
            shown.escape = ctx.input(|v| v.key_pressed(egui::Key::Escape));
            crate::win_style::shape(ctx, 1.);
            // Windows rounds the corners and adds the shadow.
            let mut frame = egui::Frame::popup(&ctx.style())
                .shadow(egui::epaint::Shadow::NONE)
                .corner_radius(0.)
                .stroke(egui::Stroke::NONE)
                .inner_margin(egui::Margin::same(8));
            if let Some(paper) = paper {
                frame = frame.fill(paper);
            }
            egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
                if let Some(paper) = paper {
                    paper_style(ui, paper);
                }
                let v = &mut ui.style_mut().visuals.widgets;
                v.inactive.weak_bg_fill = Color32::TRANSPARENT;
                v.inactive.bg_fill = Color32::TRANSPARENT;
                ui.style_mut().spacing.button_padding = Vec2::new(10., 5.);
                ui.style_mut().spacing.item_spacing.y = 2.;
                let mut content = |ui: &mut egui::Ui| {
                    let r =
                        ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                            ui.set_width(width - 16.);
                            add.take().map(|f| f(ui))
                        });
                    if r.inner.is_none() {
                        crate::ui::second_layout(ui.ctx());
                        return;
                    }
                    shown.result = r.inner;
                    height = (r.response.rect.height() + 16.).ceil();
                };
                if laid.is_some_and(|l| l.height > most) {
                    egui::ScrollArea::vertical().show(ui, content);
                } else {
                    content(ui);
                }
            });
            let same = laid.is_some_and(|l| (l.height - height).abs() <= 0.5);
            hidden = hidden.filter(|n| !same && *n < PATIENCE).map(|n| n + 1);
            if hidden.is_some() {
                crate::ui::keep_picture(ctx);
            }
        });
    });
    if laid.is_none_or(|l| (l.height - height).abs() > 0.5) {
        ctx.request_repaint();
    }
    let laid = Laid {
        pass,
        height,
        put,
        hidden,
    };
    ctx.data_mut(|d| d.insert_temp(key, laid));
    shown
}

/// A square with an icon over a short name.
fn tile(ui: &mut egui::Ui, icon: Icon, name: &str, on: bool) -> egui::Response {
    let tone = crate::ui::t(ui);
    let accent = crate::ui::accent(ui);
    let (rect, r) = ui.allocate_exact_size(Vec2::new(TILE, 54.), Sense::click());
    let enabled = ui.is_enabled();
    r.widget_info(|| {
        if on {
            egui::WidgetInfo::selected(egui::WidgetType::Button, enabled, on, name)
        } else {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, name)
        }
    });
    if on || r.hovered() || r.has_focus() {
        let fill = if on { tone.accent_soft } else { tone.hover };
        ui.painter().rect_filled(rect, 8., fill);
    }
    let ink = if on { accent } else { tone.ink };
    crate::icons::paint_icon(
        ui.painter(),
        Rect::from_center_size(rect.center_top() + Vec2::new(0., 20.), Vec2::splat(20.)),
        icon,
        ink,
    );
    ui.painter().text(
        rect.center_bottom() - Vec2::new(0., 11.),
        egui::Align2::CENTER_CENTER,
        name,
        egui::FontId::proportional(11.5),
        ink,
    );
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}
const PANEL: f32 = 292.;
const TILE: f32 = 66.;

/// A row that unfolds a list below it.
fn fold_row(ui: &mut egui::Ui, icon: Icon, name: &str, value: &str, open: bool) -> egui::Response {
    let tone = crate::ui::t(ui);
    let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
    if open || r.hovered() || r.has_focus() {
        ui.painter().rect_filled(rect, 6., tone.hover);
    }
    let p = ui.painter();
    crate::icons::paint_icon(
        p,
        Rect::from_center_size(rect.left_center() + Vec2::new(16., 0.), Vec2::splat(16.)),
        icon,
        tone.muted,
    );
    let font = egui::FontId::proportional(13.);
    p.text(
        rect.left_center() + Vec2::new(34., 0.),
        egui::Align2::LEFT_CENTER,
        name,
        font.clone(),
        tone.ink,
    );
    p.text(
        rect.right_center() - Vec2::new(28., 0.),
        egui::Align2::RIGHT_CENTER,
        crate::shorten(value, 14),
        font,
        tone.muted,
    );
    crate::icons::paint_icon(
        p,
        Rect::from_center_size(rect.right_center() - Vec2::new(14., 0.), Vec2::splat(13.)),
        if open {
            Icon::ChevronUp
        } else {
            Icon::ChevronDown
        },
        tone.muted,
    );
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// How stickers can be put in order, as small pictures of the result.
#[derive(Clone, Copy, PartialEq)]
enum Tidy {
    Place(Layout),
    Fold(Mode),
}
fn tidy_button(ui: &mut egui::Ui, what: Tidy, name: &str) -> egui::Response {
    let tone = crate::ui::t(ui);
    let (rect, r) = ui.allocate_exact_size(Vec2::new(40., 32.), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
    if r.hovered() || r.has_focus() {
        ui.painter().rect_filled(rect, 6., tone.hover);
    }
    let p = ui.painter();
    let c = rect.center();
    let ink = if r.hovered() {
        crate::ui::accent(ui)
    } else {
        tone.ink.gamma_multiply(0.8)
    };
    let frame = Rect::from_center_size(c, Vec2::new(24., 18.));
    let block = |x: f32, y: f32, w: f32, h: f32| {
        p.rect_filled(
            Rect::from_min_size(frame.min + Vec2::new(x, y), Vec2::new(w, h)),
            1.,
            ink,
        );
    };
    let outline = || {
        p.rect_stroke(
            frame,
            2.5,
            egui::Stroke::new(1.1_f32, ink.gamma_multiply(0.7)),
            egui::StrokeKind::Middle,
        );
    };
    match what {
        Tidy::Place(Layout::Left) => {
            outline();
            block(3., 3.5, 7., 4.5);
            block(3., 10., 7., 4.5);
        }
        Tidy::Place(Layout::Right) => {
            outline();
            block(14., 3.5, 7., 4.5);
            block(14., 10., 7., 4.5);
        }
        Tidy::Place(Layout::Cascade) => {
            outline();
            block(3., 3., 8., 5.);
            block(7.5, 6.5, 8., 5.);
            block(12., 10., 8., 5.);
        }
        Tidy::Fold(Mode::Title) => {
            for k in 0..3 {
                block(2., 2. + 5.5 * k as f32, 20., 3.);
            }
        }
        Tidy::Fold(Mode::Swatch) => {
            for k in 0..3 {
                block(1. + 8. * k as f32, 6., 6., 6.);
            }
        }
        Tidy::Fold(_) => {
            block(1., 1., 10., 16.);
            block(13., 1., 10., 16.);
        }
    }
    r.on_hover_text(name)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Opens the panel at the pointer (a right click), or closes it.
pub(super) fn open_menu(ctx: &egui::Context, w: &mut Window) {
    if let Some(p) = ctx.input(|v| v.pointer.interact_pos()) {
        let at = Rect::from_min_size(crate::float::to_screen(ctx, p), Vec2::ZERO);
        w.menu = Some(Menu::new(MenuKind::More, at));
    }
}
/// Toggles `kind` hanging from `anchor` (a rect in the memo's points).
pub(super) fn toggle_menu(ctx: &egui::Context, w: &mut Window, kind: MenuKind, anchor: Rect) {
    // The press on the button has just closed it: it stays closed.
    let now = ctx.input(|v| v.time);
    let closed = w.menu_closed.take();
    if closed.is_some_and(|(k, at)| k == kind && now - at < 0.6)
        || w.menu.is_some_and(|m| m.kind == kind)
    {
        w.menu = None;
        return;
    }
    let at = Rect::from_min_max(
        crate::float::to_screen(ctx, anchor.min),
        crate::float::to_screen(ctx, anchor.max),
    );
    w.menu = Some(Menu::new(kind, at));
}

impl App {
    /// Shows the memo's panel as its own small window.
    pub(super) fn sticker_menu_window(&mut self, ctx: &egui::Context, i: usize, w: &mut Window) {
        let Some(mut m) = w.menu.take() else {
            return;
        };
        let now = ctx.input(|v| v.time);
        // A click back on the sticker itself dismisses the menu.
        if !std::mem::take(&mut m.fresh) && ctx.input(|v| v.pointer.any_pressed()) {
            w.menu_closed = Some((m.kind, now));
            return;
        }
        let paper = (m.kind == MenuKind::Linked).then_some(self.data.notes[i].color);
        let width = if m.kind == MenuKind::More {
            PANEL
        } else {
            232.
        };
        let above = m.kind != MenuKind::More;
        let mut section = m.section;
        let shown = menu_window(
            ctx,
            egui::ViewportId::from_hash_of(("sticker_menu", i)),
            m.at,
            above,
            width,
            paper,
            |ui| match m.kind {
                MenuKind::More => self.memo_panel(ui, i, w, &mut section),
                MenuKind::Project => self.project_items(ui, i),
                MenuKind::Linked => self.linked_items(ui, i),
            },
        );
        m.section = section;
        let mut done = shown.result == Some(true);
        if shown.focused {
            m.seen_focus = true;
            m.away_since = None;
        } else if m.seen_focus {
            let since = *m.away_since.get_or_insert(now);
            done |= now - since > 0.3;
            // Nothing else may wake the program for it.
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }
        if !(done || shown.escape) {
            w.menu = Some(m);
        } else if shown.focused && w.open && !self.dialog_waits() && !w.help {
            // The keyboard goes back to the memo.
            crate::float::return_focus(ctx);
        }
    }

    /// A dialog was just asked for: it takes the keyboard, not the memo.
    fn dialog_waits(&self) -> bool {
        let d = &self.desktop;
        d.schedule.is_some()
            || d.reminder_target.is_some()
            || d.lock_target.is_some()
            || d.purge_target.is_some()
            || d.settings_dialog.is_some()
            || self.studio.font_dialog.is_some()
            || self.extra.project_manager
    }

    /// Everything a memo can do. Returns true once the panel should close.
    pub(super) fn memo_panel(
        &mut self,
        ui: &mut egui::Ui,
        i: usize,
        w: &mut Window,
        section: &mut Option<Section>,
    ) -> bool {
        let ctx = ui.ctx().clone();
        let locked = self.data.notes[i].locked;
        let mut done = false;
        let folded = !matches!(w.mode, Mode::Sticker | Mode::Editor);
        if locked {
            if ui.button("🔓  잠금 해제").clicked() {
                self.ask_unlock(i, crate::desktop::Unlocked::Sticker);
                done = true;
            }
        } else {
            crate::desktop::color_choices(ui, &mut self.data.notes[i].color);
            ui.add_space(2.);
            let mut opacity = self.data.notes[i].document.opacity;
            if opacity_slider(ui, &mut opacity) {
                self.data.notes[i].document.opacity = opacity;
            }
            ui.add_space(4.);
            let wiki = self.data.notes[i].wiki;
            ui.spacing_mut().item_spacing = Vec2::new(4., 4.);
            ui.horizontal(|ui| {
                if tile(
                    ui,
                    Icon::Calendar,
                    "일정",
                    self.data.notes[i].date.is_some(),
                )
                .clicked()
                {
                    self.open_schedule(i);
                    done = true;
                }
                let alarm = self.data.notes[i].reminder.is_some();
                if tile(ui, Icon::Alarm, "알람", alarm).clicked() {
                    self.open_reminder(i);
                    done = true;
                }
                if tile(ui, Icon::Edit, "글꼴", false).clicked() {
                    self.open_font_dialog(&ctx, i);
                    done = true;
                }
                if folded {
                    if tile(ui, Icon::ExpandAll, "펼치기", false).clicked() {
                        w.sticker();
                        done = true;
                    }
                } else if w.mode == Mode::Sticker {
                    if tile(ui, Icon::Maximize, "크게", false)
                        .on_hover_text("메모 편집 창으로 열기")
                        .clicked()
                    {
                        w.edit();
                        done = true;
                    }
                } else if tile(ui, Icon::Sticky, "스티커로", false).clicked() {
                    w.sticker();
                    done = true;
                }
            });
            ui.horizontal(|ui| {
                if tile(ui, Icon::Copy, "복제", false).clicked() {
                    self.duplicate_note(i);
                    done = true;
                }
                if tile(ui, Icon::Book, "위키", wiki)
                    .on_hover_text("위키에 보관")
                    .clicked()
                {
                    if wiki {
                        self.unwiki_note(i);
                    } else {
                        self.data.notes[i].wiki = true;
                    }
                    crate::float::keep_open(ui);
                }
                if tile(ui, Icon::Lock, "잠금", false).clicked() {
                    self.ask_lock(i);
                    done = true;
                }
                if tile(ui, Icon::Trash, "삭제", false)
                    .on_hover_text("휴지통으로 보내요 · Shift를 누른 채 누르면 완전히 지워요")
                    .clicked()
                {
                    if ui.input(|v| v.modifiers.shift) {
                        // Asked first: this cannot be undone.
                        self.request_purge(i);
                    } else {
                        self.trash_note(i);
                        w.open = false;
                    }
                    done = true;
                }
            });
            ui.spacing_mut().item_spacing.y = 2.;
        }
        ui.separator();
        let mut toggle = |ui: &mut egui::Ui, s: Section, icon, name: &str, value: &str| {
            let open = *section == Some(s);
            if fold_row(ui, icon, name, value, open).clicked() {
                *section = (!open).then_some(s);
            }
            *section == Some(s)
        };
        let project = self.data.notes[i].project;
        let name = project
            .and_then(|p| self.data.projects.get(p))
            .map_or("없음".into(), |n| format!("# {n}"));
        if toggle(ui, Section::Project, Icon::Folder, "프로젝트", &name) {
            done |= self.manage_projects_row(ui);
            self.project_choices(ui, i);
        }
        let same = self.same_project(i);
        if !same.is_empty() {
            let n = same.len().to_string();
            if toggle(ui, Section::Same, Icon::Notes, "같은 프로젝트 메모", &n) {
                done |= self.memo_bars(ui, &same);
            }
        }
        let linked = self.linked_memos(i);
        if !linked.is_empty() {
            let n = linked.len().to_string();
            if toggle(ui, Section::Linked, Icon::SplitView, "연결된 메모", &n) {
                done |= self.memo_bars(ui, &linked);
            }
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.;
            for (what, name) in [
                (Tidy::Place(Layout::Left), "모두 왼쪽으로 정렬"),
                (Tidy::Place(Layout::Right), "모두 오른쪽으로 정렬"),
                (Tidy::Place(Layout::Cascade), "모두 계단식으로 정렬"),
                (Tidy::Fold(Mode::Sticker), "모두 펼치기"),
                (Tidy::Fold(Mode::Title), "모두 제목만"),
                (Tidy::Fold(Mode::Swatch), "모두 색상 상자로"),
            ] {
                if tidy_button(ui, what, name).clicked() {
                    self.tidy(&ctx, what, w);
                    done = true;
                }
            }
        });
        let screens = edge::screens().len();
        if screens > 1 {
            ui.horizontal(|ui| {
                crate::ui::hint(ui, "정렬할 모니터");
                let chosen = self.desktop.arrange_monitor;
                for k in std::iter::once(None).chain((0..screens).map(Some)) {
                    let name = k.map_or("자동".to_string(), |k| (k + 1).to_string());
                    if crate::ui::pill(ui, chosen == k, &name).clicked() {
                        self.desktop.arrange_monitor = k;
                    }
                }
            });
        }
        ui.separator();
        let hidable = w.mode == Mode::Sticker && !self.data.notes[i].topmost;
        if w.dock.is_some() || (self.desktop.edge.enabled && hidable) {
            let (name, hide) = if w.dock.is_some() {
                ("탭에서 꺼내기", false)
            } else {
                ("가장자리로 숨기기", true)
            };
            if ui.button(name).clicked() {
                if hide {
                    self.dock_on_arrange_monitor(w, &ctx);
                } else {
                    self.take_out_of_tab(w);
                }
                done = true;
            }
        }
        ui.horizontal(|ui| {
            // Where the memo itself has no button for it, or a locked one.
            if (folded || self.data.notes[i].close_locked) && ui.button("이 메모 닫기").clicked()
            {
                w.open = false;
                done = true;
            }
            if ui
                .button("모두 닫기")
                .on_hover_text(crate::keys::combo(crate::keys::Action::CloseStickers).to_string())
                .clicked()
            {
                w.open = false;
                for other in self.studio.windows.values_mut() {
                    other.open = false;
                }
                done = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, Icon::Settings, "메모 설정").clicked() {
                    self.settings_here(&ctx, crate::settings::MEMO);
                    done = true;
                }
                if icon_button(ui, Icon::Help, "도움말").clicked() {
                    w.help = true;
                    done = true;
                }
                let close_locked = self.data.notes[i].close_locked;
                if crate::icons::toggle_icon(
                    ui,
                    Icon::Lock,
                    "닫기 잠금 · 실수로 닫히지 않아요",
                    close_locked,
                )
                .clicked()
                {
                    self.data.notes[i].close_locked = !close_locked;
                }
                if self.data.notes[i].locked {
                    return;
                }
                let starred = self.data.notes[i].starred;
                let tip = if starred {
                    "중요 메모 해제"
                } else {
                    "중요 메모 등록"
                };
                if crate::icons::toggle_icon(ui, Icon::Star, tip, starred).clicked() {
                    self.toggle_sticker_star(i);
                }
            });
        });
        done
    }

    /// `w`: the memo it was asked for in, which is not among the others now.
    fn tidy(&mut self, ctx: &egui::Context, what: Tidy, w: &Window) {
        let Some(screen) = self.arrange_screen(ctx) else {
            return;
        };
        let (layout, fold) = match what {
            Tidy::Place(layout) => (layout, None),
            // Folded or unfolded, they take new places: on the side where
            // most of them are.
            Tidy::Fold(mode) => {
                let middle = screen.work.center().x;
                let open = self.studio.windows.values().filter(|o| o.open);
                let places = open.chain(std::iter::once(w)).filter_map(|o| o.last_pos);
                let (left, right): (Vec<Pos2>, Vec<Pos2>) = places.partition(|p| p.x < middle);
                let layout = if left.len() > right.len() {
                    Layout::Left
                } else {
                    Layout::Right
                };
                (layout, Some(mode))
            }
        };
        self.arrange = Some(Arrange {
            left_out: 0,
            preserve_sticker_order: false,
            layout,
            fold,
            screen,
        });
    }

    fn same_project(&self, i: usize) -> Vec<usize> {
        let Some(p) = self.data.notes[i].project else {
            return vec![];
        };
        let notes = self.data.notes.iter().enumerate();
        notes
            .filter(|(j, n)| *j != i && n.project == Some(p) && !n.done && self.visible(*j))
            .map(|(j, _)| j)
            .collect()
    }
    fn linked_memos(&self, i: usize) -> Vec<usize> {
        let notes = self.data.notes.iter().enumerate();
        notes
            .filter(|(j, n)| {
                *j != i
                    && (n.parents.contains(&i)
                        || self.data.notes[i].parents.contains(j)
                        || self.data.links.contains(&(i.min(*j), i.max(*j))))
                    && self.visible(*j)
            })
            .map(|(j, _)| j)
            .collect()
    }

    /// Memos as bars of their own color; a click opens one as a sticker.
    /// Returns whether one was opened.
    fn memo_bars(&mut self, ui: &mut egui::Ui, memos: &[usize]) -> bool {
        let mut open = None;
        let close = egui::ScrollArea::vertical()
            .id_salt("memo_bars")
            .max_height(224.)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.;
                for &j in memos {
                    let n = &self.data.notes[j];
                    let (rect, r) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 30.), Sense::click());
                    let fill = if r.hovered() {
                        mix(n.color, Color32::BLACK, 0.1)
                    } else {
                        n.color
                    };
                    let edge = Color32::from_black_alpha(if r.hovered() { 40 } else { 22 });
                    ui.painter().rect(
                        rect,
                        6.,
                        fill,
                        egui::Stroke::new(1.0_f32, edge),
                        egui::StrokeKind::Inside,
                    );
                    let title = if n.title.trim().is_empty() {
                        "새 메모"
                    } else {
                        &n.title
                    };
                    let text = if n.starred {
                        format!("★  {title}")
                    } else {
                        title.to_string()
                    };
                    ui.painter().with_clip_rect(rect.shrink(4.)).text(
                        Pos2::new(rect.left() + 12., rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        text,
                        egui::FontId::proportional(13.),
                        INK,
                    );
                    if self.popup_memo_menu(&r, j, None, crate::catalog::List::Notes) {
                        return true;
                    }
                    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        open = Some(j);
                    }
                }
                false
            })
            .inner;
        if let Some(j) = open {
            self.open_sticker(j, self.data.notes[j].date);
        }
        close || open.is_some()
    }

    /// Memos linked to `i`, for the footer's button.
    pub(crate) fn linked_items(&mut self, ui: &mut egui::Ui, i: usize) -> bool {
        let linked = self.linked_memos(i);
        ui.label(RichText::new("연결된 메모").strong().size(13.).color(INK));
        ui.add_space(4.);
        if linked.is_empty() {
            crate::ui::hint(ui, "아직 없어요 · 전체메모의 관계 보드에서 연결");
            ui.add_space(4.);
            return false;
        }
        self.memo_bars(ui, &linked)
    }

    /// Picks the memo's project, or makes a new one for it, with the way to
    /// all of them first. Returns true once the list is done with.
    pub(crate) fn project_items(&mut self, ui: &mut egui::Ui, i: usize) -> bool {
        let manage = self.manage_projects_row(ui);
        self.project_choices(ui, i) || manage
    }
    /// Opens the window of all projects, over the memo it was asked for in.
    fn manage_projects_row(&mut self, ui: &mut egui::Ui) -> bool {
        let row = crate::icons::menu_item(ui, Icon::Settings, "프로젝트 관리", None);
        ui.separator();
        if row.clicked() {
            self.extra.project_manager = true;
            // It may be open already, behind something.
            crate::ui::raise(ui.ctx(), "project_manager");
        }
        row.clicked()
    }
    fn project_choices(&mut self, ui: &mut egui::Ui, i: usize) -> bool {
        let mut picked = false;
        let current = self.data.notes[i].project;
        let mut choices = vec![(None, "없음".to_string())];
        for (p, name) in self.data.projects.iter().enumerate() {
            if !self.extra.hidden_projects.contains(&p) && !self.extra.deleted_projects.contains(&p)
            {
                choices.push((Some(p), format!("#  {name}")));
            }
        }
        egui::ScrollArea::vertical()
            .id_salt("project_choices")
            .max_height(224.)
            .show(ui, |ui| {
                for (p, label) in choices {
                    if ui.selectable_label(current == p, label).clicked() {
                        self.assign_project(i, p);
                        picked = true;
                    }
                }
            });
        let key = ui.make_persistent_id("new_project_name");
        let mut name = ui.data(|d| d.get_temp::<String>(key)).unwrap_or_default();
        let r = ui.add(
            egui::TextEdit::singleline(&mut name)
                .hint_text("＋ 새 프로젝트")
                .margin(egui::Margin::symmetric(10, 5))
                .desired_width(f32::INFINITY),
        );
        if r.lost_focus() && ui.input(|v| v.key_pressed(egui::Key::Enter)) {
            if let Some(p) = self.project_named(name.trim()) {
                self.assign_project(i, Some(p));
                picked = true;
            }
            name.clear();
        }
        ui.data_mut(|d| d.insert_temp(key, name));
        picked
    }
}

/// How translucent the memo is, on one line.
fn opacity_slider(ui: &mut egui::Ui, opacity: &mut f32) -> bool {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(22.), Sense::hover());
        crate::icons::paint_icon(
            ui.painter(),
            rect.shrink(3.),
            Icon::Opacity,
            crate::ui::t(ui).muted,
        );
        ui.spacing_mut().slider_width = ui.available_width() - 62.;
        let mut pct = (*opacity * 100.).round();
        let slider = egui::Slider::new(&mut pct, 20.0..=100.)
            .integer()
            .suffix("%");
        let changed = ui.add(slider).on_hover_text("투명도").changed();
        if changed {
            *opacity = pct / 100.;
        }
        changed
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Draws the panel of memo 0 with `events` and tells what it shows, by
    /// what a screen reader reads, and where.
    fn panel(
        a: &mut App,
        w: &mut Window,
        ctx: &egui::Context,
        section: &mut Option<Section>,
        events: Vec<egui::Event>,
    ) -> (bool, Vec<(String, Rect)>) {
        ctx.enable_accesskit();
        let mut done = false;
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(PANEL, 900.))),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    done |= a.memo_panel(ui, 0, w, section);
                });
            },
        );
        let nodes = out.platform_output.accesskit_update.unwrap().nodes;
        let named = nodes.into_iter().filter_map(|(_, n)| {
            let name = n.label().or(n.value()).filter(|l| !l.is_empty())?;
            let b = n.bounds()?;
            let at = Rect::from_min_max(
                Pos2::new(b.x0 as f32, b.y0 as f32),
                Pos2::new(b.x1 as f32, b.y1 as f32),
            );
            Some((name.to_owned(), at))
        });
        (done, named.collect())
    }
    fn has(shown: &[(String, Rect)], name: &str) -> bool {
        shown.iter().any(|(n, _)| n == name)
    }
    fn click(
        a: &mut App,
        w: &mut Window,
        ctx: &egui::Context,
        section: &mut Option<Section>,
        name: &str,
    ) -> bool {
        let (_, shown) = panel(a, w, ctx, section, vec![]);
        let at = shown
            .iter()
            .find(|(n, _)| n == name)
            .unwrap_or_else(|| panic!("{name} in {shown:?}"))
            .1
            .center();
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        panel(a, w, ctx, section, vec![egui::Event::PointerMoved(at)]);
        panel(a, w, ctx, section, vec![button(true)]);
        panel(a, w, ctx, section, vec![button(false)]).0
    }

    #[test]
    fn everything_a_memo_can_do_is_on_one_panel() {
        let mut a = App::sample(Local::now().date_naive());
        let ctx = egui::Context::default();
        let mut w = Window::new(Mode::Sticker);
        let (_, shown) = panel(&mut a, &mut w, &ctx, &mut None, vec![]);
        for name in [
            "일정",
            "알람",
            "글꼴",
            "크게",
            "복제",
            "위키",
            "잠금",
            "삭제",
            "프로젝트",
            "모두 닫기",
        ] {
            assert!(has(&shown, name), "{name} in {shown:?}");
        }
        // A folded memo unfolds, the big window folds back.
        w.mode = Mode::Swatch;
        let (_, shown) = panel(&mut a, &mut w, &ctx, &mut None, vec![]);
        assert!(has(&shown, "펼치기") && !has(&shown, "크게"));
        w.mode = Mode::Editor;
        let (_, shown) = panel(&mut a, &mut w, &ctx, &mut None, vec![]);
        assert!(has(&shown, "스티커로") && !has(&shown, "크게"));
    }

    #[test]
    fn the_footer_star_toggles_the_memo_without_closing_it() {
        let mut a = App::sample(Local::now().date_naive());
        a.data.notes[0].starred = false;
        let ctx = egui::Context::default();
        let mut w = Window::new(Mode::Sticker);
        for (name, value) in [("중요 메모 등록", true), ("중요 메모 해제", false)] {
            assert!(!click(&mut a, &mut w, &ctx, &mut None, name));
            assert_eq!(a.data.notes[0].starred, value);
        }
    }

    #[test]
    fn a_locked_memo_can_only_be_unlocked() {
        let mut a = App::sample(Local::now().date_naive());
        a.data.notes[0].locked = true;
        let ctx = egui::Context::default();
        let mut w = Window::new(Mode::Sticker);
        let (_, shown) = panel(&mut a, &mut w, &ctx, &mut None, vec![]);
        for name in ["일정", "알람", "글꼴", "복제", "위키", "삭제"] {
            assert!(!has(&shown, name), "{name}");
        }
        assert!(has(&shown, "🔓  잠금 해제") && has(&shown, "모두 닫기"));
    }

    #[test]
    fn a_picture_button_arranges_all_stickers_at_once() {
        let mut a = App::sample(Local::now().date_naive());
        let ctx = egui::Context::default();
        let mut w = Window::new(Mode::Sticker);
        assert!(click(&mut a, &mut w, &ctx, &mut None, "모두 왼쪽으로 정렬"));
        let arrange = a.arrange.take().expect("arranged");
        assert_eq!((arrange.layout, arrange.fold), (Layout::Left, None));
        assert!(click(&mut a, &mut w, &ctx, &mut None, "모두 색상 상자로"));
        assert_eq!(a.arrange.take().unwrap().fold, Some(Mode::Swatch));
    }

    #[test]
    fn a_new_project_is_made_and_given_to_the_memo_on_the_panel() {
        let mut a = App::sample(Local::now().date_naive());
        let ctx = egui::Context::default();
        let mut w = Window::new(Mode::Sticker);
        let mut section = None;
        assert!(!click(&mut a, &mut w, &ctx, &mut section, "프로젝트"));
        assert_eq!(section, Some(Section::Project), "it unfolds in place");
        let (_, shown) = panel(&mut a, &mut w, &ctx, &mut section, vec![]);
        assert!(has(&shown, "없음"));
        let before = a.data.projects.len();
        let field = shown
            .iter()
            .filter(|(n, _)| n.contains("새 프로젝트"))
            .map(|(_, r)| r.center())
            .next();
        // The field is the last row of the list.
        let at = field.unwrap_or_else(|| {
            let last = shown.iter().rfind(|(n, _)| n.starts_with("#  "));
            last.expect("projects").1.center() + Vec2::new(0., 32.)
        });
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let key = egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        for events in [
            vec![egui::Event::PointerMoved(at)],
            vec![button(true)],
            vec![button(false)],
            vec![egui::Event::Text("출시 준비".into())],
            vec![key],
        ] {
            panel(&mut a, &mut w, &ctx, &mut section, events);
        }
        assert_eq!(a.data.projects.len(), before + 1);
        let p = a.data.notes[0].project.expect("given to the memo");
        assert_eq!(a.data.projects[p], "출시 준비");
    }

    #[test]
    fn a_panel_hangs_below_its_button_and_never_leaves_the_monitor() {
        let work = Rect::from_min_size(Pos2::new(-1920., 0.), Vec2::new(1920., 1040.));
        let size = Vec2::new(300., 400.);
        let from = Rect::from_min_size(Pos2::new(-1000., 100.), Vec2::new(28., 28.));
        assert_eq!(hang(from, false, size, work), Pos2::new(-1000., 130.));
        // No room below: above. Near the right edge: moved in.
        let from = Rect::from_min_size(Pos2::new(-40., 900.), Vec2::new(28., 28.));
        assert_eq!(hang(from, false, size, work), Pos2::new(-300., 498.));
        // No room on either side: still all of it on the monitor.
        let tall = Vec2::new(300., 1000.);
        let r = Rect::from_min_size(hang(from, true, tall, work), tall);
        assert!(work.contains_rect(r), "{r:?}");
    }
}
