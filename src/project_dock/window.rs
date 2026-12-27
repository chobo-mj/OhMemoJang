//! The notebook's window: where it is, its bar, and standing on the desktop.
use super::*;
use crate::{chrome, icons, lists, native_window, win_style};
use egui::{UiBuilder, ViewportBuilder, ViewportCommand, ViewportId};

/// Its size the first time, and the least it can have, in points.
const SIZE: Vec2 = Vec2::new(390., 610.);
const LEAST: Vec2 = Vec2::new(320., 400.);

pub(super) fn viewport() -> ViewportId {
    ViewportId::from_hash_of("project_notebook")
}

/// What was pressed in the bar.
#[derive(Default)]
struct Pressed {
    stand: bool,
    close: bool,
}

impl Dock {
    /// Shows what was kept, also when another workspace is opened.
    pub fn restore(&mut self, mut prefs: Preferences) {
        self.leave_desktop();
        let old = prefs.place.take().map(|[x, y, w, h]| {
            let scale = crate::studio::edge::main_scale();
            [x * scale, y * scale, w, h]
        });
        prefs.at = prefs
            .at
            .or(old)
            .filter(|at| at.iter().all(|v| v.is_finite()));
        *self = Self {
            prefs,
            ..Self::default()
        };
    }

    fn leave_desktop(&mut self) {
        if let Some(hwnd) = self.standing.take() {
            win_style::leave_desktop(hwnd);
        }
    }

    /// Where the window opens: where it was, on a monitor that is there, or
    /// at the right edge of the one the user is working on.
    fn opens_at(&self, ctx: &egui::Context) -> (Option<Pos2>, Vec2) {
        let zoom = ctx.zoom_factor();
        let screen = |at: Option<Pos2>| match at {
            Some(at) => native_window::screen_at(at + Vec2::new(40., 12.)),
            None => native_window::work_screen(ctx),
        };
        let fit = |size: Vec2, at: Option<Pos2>| {
            let room = screen(at).map_or(size, |s| s.work.size() / (s.scale * zoom));
            size.max(LEAST).min(room)
        };
        if let Some([x, y, w, h]) = self.prefs.at {
            let at = Pos2::new(x, y);
            let size = fit(Vec2::new(w, h), Some(at));
            // One that stands on the desktop cannot be moved into sight.
            let whole = self.prefs.pinned;
            let at = native_window::seen_at(at, size * zoom, whole);
            return (Some(at), size);
        }
        let size = fit(SIZE, None);
        let at = screen(None).map(|s| {
            let margin = Vec2::new(24., 72.) * s.scale;
            let at = Pos2::new(
                s.work.right() - size.x * zoom * s.scale - margin.x,
                s.work.top() + margin.y,
            );
            native_window::fit_position(at, size * zoom * s.scale, s.work)
        });
        (at, size)
    }
}

impl App {
    /// Shows the notebook in front, as an ordinary window.
    pub(crate) fn open_project_dock(&mut self) {
        let dock = &mut self.project_dock;
        dock.prefs.pinned = false;
        dock.leave_desktop();
        dock.prefs.open = true;
        dock.focus = true;
        self.saving.request();
    }

    pub(super) fn close_project_dock(&mut self) {
        self.open_in_dock(None);
        let dock = &mut self.project_dock;
        dock.prefs.open = false;
        dock.shown = None;
        dock.choosing = false;
        dock.clicked = None;
        if self.extra.scope_owner == viewport() {
            // The question about one day is asked in this window.
            self.extra.completion_scope = None;
        }
        self.saving.request();
    }

    pub(crate) fn project_dock_window(&mut self, root: &egui::Context) {
        if !self.project_dock.prefs.open {
            return;
        }
        let id = viewport();
        // Not there in the last frame: it is a new window.
        let pass = root.cumulative_pass_nr_for(ViewportId::ROOT);
        let last = self.project_dock.shown.replace(pass);
        let opens = last.is_none_or(|last| pass > last + 1);
        if opens {
            self.project_dock.drawn = None;
            if let (Some(at), size) = self.project_dock.opens_at(root) {
                native_window::put(root, id, at, Some(size));
            }
        }
        let standing = cfg!(windows) && self.project_dock.prefs.pinned;
        let mut builder = ViewportBuilder::default()
            .with_title("OhMemoJang · 프로젝트 수첩")
            .with_icon(crate::app_icon::window())
            .with_inner_size(SIZE)
            .with_min_inner_size(LEAST)
            .with_decorations(false);
        if opens {
            // Only looked at when the window is made: it takes the keyboard
            // when it was asked for, not when it comes back with the program
            // or stands on the desktop from its first picture on.
            builder = builder.with_active(self.project_dock.focus && !standing);
        }
        let mut pressed = Pressed::default();
        root.show_viewport_immediate(id, builder, |ctx, _| {
            let now = ctx.input(|i| i.time);
            let changes = lists::CHANGES.load(std::sync::atomic::Ordering::Relaxed);
            let drawn = self.project_dock.drawn;
            if !self.project_dock.focus && self.window_rests(ctx, drawn, changes, now) {
                root.request_repaint_after(std::time::Duration::from_secs_f64(
                    crate::studio::REST_MAX + 0.05,
                ));
                return;
            }
            self.project_dock.drawn = Some((now, changes));
            crate::float::was_open_in(ctx);
            self.theme(ctx);
            if std::mem::take(&mut self.project_dock.focus) {
                ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(ViewportCommand::Focus);
            }
            win_style::shape(ctx, 1.);
            // Standing on the desktop it keeps its place and size.
            win_style::resize_edges(ctx, if standing { 0. } else { 6. });
            chrome::note_host(ctx);
            self.note_solid(ctx);
            self.drag_input(ctx);
            pressed.close = ctx.input(|i| i.viewport().close_requested());
            if !standing {
                self.note_dock_place(ctx);
            }
            let fill = ctx.style().visuals.panel_fill;
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(fill).inner_margin(egui::Margin {
                    left: 12,
                    right: 12,
                    top: 0,
                    bottom: 12,
                }))
                .show(ctx, |ui| {
                    let bar = self.dock_bar(ui, standing);
                    pressed.stand = bar.stand;
                    pressed.close |= bar.close;
                    self.dock_contents(ui);
                });
            // Completing one day of a longer schedule is asked about here,
            // where it was ticked.
            self.scope_dialog(ctx);
            if pressed.stand && !standing {
                self.project_dock.prefs.pinned = true;
                self.saving.request();
            }
            if self.project_dock.prefs.pinned {
                // Only its level changes. A window made anew stands again.
                let hwnd = win_style::hwnd(ctx);
                if let Some(h) = hwnd.filter(|h| self.project_dock.standing != Some(*h)) {
                    win_style::stand_on_desktop(h, true);
                    self.project_dock.standing = Some(h);
                    ctx.request_repaint();
                }
            }
        });
        if standing {
            if pressed.stand {
                self.project_dock.prefs.pinned = false;
                self.project_dock.leave_desktop();
                self.saving.request();
                root.request_repaint();
            }
        } else if pressed.close {
            self.close_project_dock();
        }
    }

    fn note_dock_place(&mut self, ctx: &egui::Context) {
        let (inner, normal) = ctx.input(|i| {
            let v = i.viewport();
            let normal = v.maximized != Some(true) && v.minimized != Some(true);
            (v.inner_rect, normal)
        });
        if let Some((r, inner)) = win_style::window_rect(ctx).zip(inner).filter(|_| normal) {
            self.project_dock.prefs.at = Some([r.min.x, r.min.y, inner.width(), inner.height()]);
        }
    }

    /// Its name, what is shown in it, and what becomes of the window; it is
    /// moved by the place in between.
    fn dock_bar(&mut self, ui: &mut egui::Ui, standing: bool) -> Pressed {
        let mut out = Pressed::default();
        let size = Vec2::new(ui.available_width(), chrome::BAR);
        let (bar, _) = ui.allocate_exact_size(size, Sense::hover());
        let screen = ui.ctx().screen_rect();
        if !standing {
            let whole = Rect::from_x_y_ranges(screen.x_range(), bar.y_range());
            chrome::drag_area(ui, whole, true);
        }
        notebook::title(ui, bar);
        let row = bar.shrink2(Vec2::new(0., 7.));
        ui.allocate_new_ui(UiBuilder::new().max_rect(row), |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                if !standing {
                    out.close =
                        icons::icon_button_sized(ui, icons::Icon::Close, "닫기", 32.).clicked();
                    if icons::icon_button_sized(ui, icons::Icon::Minus, "최소화", 32.).clicked()
                    {
                        ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true));
                    }
                }
                if cfg!(windows) {
                    let tip = if standing {
                        "바탕화면 고정 풀기"
                    } else {
                        "바탕화면에 고정"
                    };
                    out.stand =
                        icons::toggle_icon_sized(ui, icons::Icon::Stand, tip, standing, 32.)
                            .clicked();
                }
                let choose = icons::icon_button_sized(
                    ui,
                    icons::Icon::Settings,
                    "표시할 프로젝트 고르기",
                    32.,
                );
                let popup = ui.make_persistent_id("dock_options");
                if choose.clicked() {
                    ui.memory_mut(|m| m.toggle_popup(popup));
                }
                crate::float::popup(ui, popup, &choose, 250., |ui| self.dock_options(ui));
            });
        });
        out
    }
}
