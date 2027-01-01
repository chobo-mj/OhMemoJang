//! What the notebook shows below its bar: the projects chosen for it with
//! their folders and memos, and the memo that is open.
use super::*;
use crate::composer;
use crate::icons::{self, Icon};
use crate::studio::edge::Panel;
use crate::ui::one_line;
use crate::{lists, ui as look, INK};
use chrono::{Local, NaiveDate};
use egui::{Align, FontId, Layout, RichText, Stroke, StrokeKind, TextEdit, UiBuilder};
use std::rc::Rc;

/// Height of a row of the list.
const ROW: f32 = 30.;
/// How far a row stands in from the one it belongs to.
const STEP: f32 = 16.;
/// Between the list and the open memo.
const GAP: f32 = 12.;
/// From this width on the open memo is beside the list, not below it.
const WIDE: f32 = 600.;

/// The mascot with the notebook, once for each size it is shown in.
fn mascot(ui: &egui::Ui, rect: Rect, large: bool) {
    let (name, bytes): (_, &[u8]) = if large {
        (
            "dock_mascot_large",
            include_bytes!("../../assets/project_dock/memo-empty.png"),
        )
    } else {
        (
            "dock_mascot",
            include_bytes!("../../assets/project_dock/memo-tab.png"),
        )
    };
    let texture = lists::texture(ui.ctx(), egui::Id::new(name), || {
        let picture = image::load_from_memory(bytes).ok()?.into_rgba8();
        let size = [picture.width() as usize, picture.height() as usize];
        Some(egui::ColorImage::from_rgba_unmultiplied(
            size,
            picture.as_raw(),
        ))
    });
    if let Some(texture) = texture {
        let whole = Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.));
        ui.painter()
            .image(texture.id(), rect, whole, Color32::WHITE);
    }
}

/// The notebook's name at the left end of its bar.
pub(super) fn title(ui: &egui::Ui, bar: Rect, buttons: usize) {
    let at = Pos2::new(bar.left() + 17., bar.center().y);
    mascot(ui, Rect::from_center_size(at, Vec2::splat(30.)), false);
    let left = at.x + 23.;
    // The buttons are at the right end.
    let room = Rect::from_min_max(
        Pos2::new(left, bar.top()),
        Pos2::new(bar.right() - 34. * buttons as f32 - 2., bar.bottom()),
    );
    let ink = look::t(ui).ink;
    let text = |name: &str| RichText::new(name).size(15.5).strong().color(ink);
    let long = egui::WidgetText::from(text("프로젝트 수첩"));
    let whole = Some(egui::TextWrapMode::Extend);
    let long = long.into_galley(ui, whole, f32::INFINITY, egui::TextStyle::Body);
    let name = if long.size().x <= room.width() {
        "프로젝트 수첩"
    } else {
        "수첩"
    };
    one_line(ui, room, text(name));
}

/// A project's color as a bookmark, `left` its left edge.
fn bookmark(ui: &egui::Ui, left: f32, middle: f32, color: Color32) {
    let (w, h) = (10., 15.);
    let (top, bottom) = (middle - h / 2., middle + h / 2.);
    let half = |a: f32, b: f32, tip: f32| {
        let points = vec![
            Pos2::new(a, top),
            Pos2::new(b, top),
            Pos2::new(b, if tip == b { bottom - 4. } else { bottom }),
            Pos2::new(a, if tip == a { bottom - 4. } else { bottom }),
        ];
        egui::Shape::convex_polygon(points, color, Stroke::NONE)
    };
    // Two halves: the notch at its lower end makes the whole not convex.
    let middle = left + w / 2.;
    ui.painter().add(half(left, middle, middle));
    ui.painter().add(half(middle, left + w, middle));
    // Light colors are seen on a light window as well.
    let edge = [
        Pos2::new(left, top),
        Pos2::new(left + w, top),
        Pos2::new(left + w, bottom),
        Pos2::new(middle, bottom - 4.),
        Pos2::new(left, bottom),
    ];
    let line = Stroke::new(1_f32, INK.gamma_multiply(0.28));
    ui.painter()
        .add(egui::Shape::closed_line(edge.to_vec(), line));
}

/// A button of `size` in the middle of `at`, on top of a row.
fn put<R>(
    ui: &mut egui::Ui,
    at: Pos2,
    size: f32,
    id: impl std::hash::Hash,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let rect = Rect::from_center_size(at, Vec2::splat(size));
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).id_salt(id));
    add(&mut child)
}

/// When a memo is due, in as few letters as possible.
pub(super) fn day_text(day: NaiveDate, today: NaiveDate) -> String {
    match (day - today).num_days() {
        0 => "오늘".into(),
        1 => "내일".into(),
        -1 => "어제".into(),
        // The year only where it could be taken for another one.
        -180..=300 => day.format("%-m/%-d").to_string(),
        _ => day.format("%Y/%-m/%-d").to_string(),
    }
}

/// The list, the border between and the open memo in `full`. The memo takes
/// `share` of it, but neither gets too small to be of use.
pub(super) fn panes(full: Rect, beside: bool, share: f32) -> (Rect, Rect, Rect) {
    let (length, least_list, least_memo): (f32, f32, f32) = if beside {
        (full.width(), 220., 300.)
    } else {
        (full.height(), 92., 190.)
    };
    let most = (length - GAP - least_list).max(length * 0.4);
    let memo = (length * share).clamp(least_memo.min(most), most);
    let list = length - GAP - memo;
    if beside {
        let (a, b) = (full.left() + list, full.left() + list + GAP);
        (
            Rect::from_x_y_ranges(full.left()..=a, full.y_range()),
            Rect::from_x_y_ranges(a..=b, full.y_range()),
            Rect::from_x_y_ranges(b..=full.right(), full.y_range()),
        )
    } else {
        let (a, b) = (full.top() + list, full.top() + list + GAP);
        (
            Rect::from_x_y_ranges(full.x_range(), full.top()..=a),
            Rect::from_x_y_ranges(full.x_range(), a..=b),
            Rect::from_x_y_ranges(full.x_range(), b..=full.bottom()),
        )
    }
}

impl App {
    pub(super) fn dock_contents(&mut self, ui: &mut egui::Ui) {
        self.reconcile_dock_editor();
        let any = self.dock_projects();
        let any = any.iter().any(|p| self.in_project_dock(*p));
        // The first tick does not end the choice: there may be more of them.
        self.project_dock.choosing |= !any;
        if self.project_dock.choosing {
            self.dock_welcome(ui, any);
            return;
        }
        #[cfg(feature = "catalog-revamp")]
        {
            let count = self
                .dock_projects()
                .into_iter()
                .filter(|&p| self.in_project_dock(p) && self.dock_project_done(p))
                .count();
            if count > 0 {
                let label = format!("완료 프로젝트 보기 ({count})");
                if ui
                    .checkbox(&mut self.project_dock.prefs.show_completed_projects, label)
                    .changed()
                {
                    self.reconcile_dock_editor();
                    self.saving.request();
                }
            }
        }
        let full = ui.available_rect_before_wrap();
        if self.project_dock.selected.is_none() {
            self.dock_list(ui, full);
            return;
        }
        let beside = full.width() >= WIDE;
        let share = self.project_dock.prefs.split[usize::from(beside)];
        let (list, border, memo) = panes(full, beside, share);
        self.dock_list(ui, list);
        self.dock_border(ui, full, border, beside, memo);
        // Maybe another one than before: the list may just have been clicked.
        // Leaving it out until the next frame would show as a blink.
        if let Some(id) = self.project_dock.selected {
            let mut page = ui.new_child(UiBuilder::new().max_rect(memo).id_salt("dock_memo"));
            page.set_clip_rect(memo.intersect(ui.clip_rect()));
            self.dock_memo(&mut page, id);
        }
        self.dock_second_click(ui, memo.union(border));
    }

    /// The memo that a click on its row opened may lie over that row by the
    /// time of the second click of a double click: that one still takes it
    /// out as a sticker, and never reaches the memo.
    fn dock_second_click(&mut self, ui: &mut egui::Ui, page: Rect) {
        let Some((id, at)) = self.project_dock.clicked else {
            return;
        };
        let soon = ui.ctx().options(|o| o.input_options.max_double_click_delay) + 0.05;
        let (now, double) = ui.input(|i| {
            let primary = egui::PointerButton::Primary;
            (i.time, i.pointer.button_double_clicked(primary))
        });
        if double {
            self.project_dock.clicked = None;
            self.take_out_dock_note(id);
        } else if now - at > soon {
            self.project_dock.clicked = None;
        } else {
            ui.interact(page, ui.id().with("dock_shield"), Sense::click_and_drag());
            let left = std::time::Duration::from_secs_f64(soon - (now - at) + 0.01);
            ui.ctx().request_repaint_after(left);
        }
    }

    /// Nothing chosen yet: the projects to choose from, and a button once
    /// there is `any`.
    fn dock_welcome(&mut self, ui: &mut egui::Ui, any: bool) {
        let output = egui::ScrollArea::vertical()
            .id_salt("dock_welcome")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space((ui.available_height() * 0.08).clamp(6., 48.));
                ui.vertical_centered(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(76.), Sense::hover());
                    mascot(ui, rect, true);
                    ui.add_space(8.);
                    ui.label(
                        RichText::new("어떤 프로젝트를 펼쳐둘까요?")
                            .size(16.)
                            .strong(),
                    );
                });
                ui.add_space(12.);
                let side = ((ui.available_width() - 300.) / 2.).max(0.);
                egui::Frame::NONE
                    .outer_margin(egui::Margin::symmetric(side as i8, 0))
                    .show(ui, |ui| self.dock_choices(ui));
                ui.add_space(14.);
                ui.vertical_centered(|ui| {
                    let go = |ui: &mut egui::Ui| look::primary(ui, "펼치기");
                    if ui.add_enabled_ui(any, go).inner.clicked() {
                        self.project_dock.choosing = false;
                    }
                });
            });
        self.dock_blank_menu(
            ui,
            output.inner_rect,
            output.content_size.y - output.state.offset.y,
        );
    }

    /// The projects, each to be put into the notebook or taken out, and a
    /// line for a new one.
    fn dock_choices(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 2.;
        for p in self.dock_projects() {
            let on = self.in_project_dock(p);
            let color = self.dock_project_color(p);
            if choice(ui, p, color, &self.data.projects[p], on) {
                self.choose_dock_project(p, !on);
            }
        }
        ui.add_space(4.);
        let key = ui.make_persistent_id("dock_new_project");
        let mut name = ui.data(|d| d.get_temp::<String>(key)).unwrap_or_default();
        let line = ui.add(
            TextEdit::singleline(&mut name)
                .hint_text("＋ 새 프로젝트")
                .margin(egui::Margin::symmetric(10, 5))
                .desired_width(f32::INFINITY),
        );
        if line.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            if let Some(p) = self.project_named(&name) {
                self.choose_dock_project(p, true);
            }
            name.clear();
        }
        ui.data_mut(|d| d.insert_temp(key, name));
    }

    /// What the gear in the bar opens.
    pub(super) fn dock_options(&mut self, ui: &mut egui::Ui) {
        look::caption(ui, "표시할 프로젝트");
        egui::ScrollArea::vertical()
            .id_salt("dock_choices")
            .max_height(300.)
            .show(ui, |ui| self.dock_choices(ui));
        look::divider(ui);
        let prefs = &mut self.project_dock.prefs;
        let done = look::toggle_row(ui, &mut prefs.show_completed, "완료한 메모도 보기", "");
        let mut stickers = !prefs.inline_edit;
        let how = look::toggle_row(
            ui,
            &mut stickers,
            "메모를 항상 스티커로 열기",
            "끄면 수첩 안에서 보고 고쳐요",
        );
        prefs.inline_edit = !stickers;
        if done.changed() || how.changed() {
            self.reconcile_dock_editor();
            self.saving.request();
        }
        if self.panel_has_edge(Panel::Notebook)
            && ui
                .add(egui::Button::new("화면 끝 숨기기 설정").frame(false))
                .clicked()
        {
            ui.memory_mut(|m| m.close_popup());
            self.edge_settings_here(ui.ctx(), Panel::Notebook);
        }
    }

    pub(super) fn dock_rows(&mut self, today: NaiveDate) -> Rc<Vec<TreeRow>> {
        let mut cache = std::mem::take(&mut self.lists);
        let prefs = &self.project_dock.prefs;
        let key = lists::key((
            today,
            self.data.notes.len(),
            self.desktop.hide_locked,
            prefs.show_completed,
            prefs.show_completed_projects,
            #[cfg(feature = "catalog-revamp")]
            self.dock_status_revision(),
        ));
        let rows = cache.get("dock_rows", key, || {
            let prefs = &self.project_dock.prefs;
            self.project_rows_for(
                |branch| prefs.expanded.contains(&branch),
                |p| p.is_some_and(|p| self.dock_project_visible(p)),
                |id, n| (prefs.show_completed || !n.done) && self.dock_note_available(id),
                // What is due comes first, then the newest.
                |id| {
                    let n = &self.data.notes[id];
                    let due = n.due_day(today).unwrap_or(NaiveDate::MAX);
                    (n.done, due, std::cmp::Reverse(id))
                },
            )
        });
        self.lists = cache;
        rows
    }

    fn dock_list(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let today = Local::now().date_naive();
        let rows = self.dock_rows(today);
        let mut list = ui.new_child(UiBuilder::new().max_rect(rect).id_salt("dock_list"));
        list.set_clip_rect(rect.intersect(ui.clip_rect()));
        list.spacing_mut().item_spacing.y = 2.;
        let mut area = egui::ScrollArea::vertical()
            .id_salt("dock_rows")
            .auto_shrink([false, false]);
        if std::mem::take(&mut self.project_dock.reveal) {
            let open = self.project_dock.selected;
            let row = rows
                .iter()
                .position(|r| matches!(r, TreeRow::Memo(id, _) if Some(*id) == open));
            let key = list.make_persistent_id("dock_rows");
            let from = egui::scroll_area::State::load(ui.ctx(), key).map_or(0., |s| s.offset.y);
            if let Some(to) = row.and_then(|k| reveal(k, from, rect.height())) {
                area = area.vertical_scroll_offset(to);
            }
        }
        let output = area.show_rows(&mut list, ROW, rows.len() + 1, |ui, range| {
            self.filing_scroll(ui);
            for row in rows[range.start..range.end.min(rows.len())].iter() {
                match *row {
                    TreeRow::Branch(branch, depth, (done, all)) => {
                        self.dock_group(ui, branch, depth, (done, all))
                    }
                    TreeRow::Memo(id, depth) => self.dock_row(ui, id, depth, today),
                }
            }
        });
        self.dock_blank_menu(
            &mut list,
            output.inner_rect,
            output.content_size.y - output.state.offset.y - ROW,
        );
    }
    fn dock_blank_menu(&mut self, ui: &mut egui::Ui, mut blank: Rect, height: f32) {
        blank.min.y += height;
        if let Some(expand) = self.panel_blank_menu(ui, blank, true) {
            self.expand_dock_all(expand);
        }
    }
    fn expand_dock_all(&mut self, expand: bool) {
        let prefs = &mut self.project_dock.prefs;
        prefs.expanded.clear();
        if expand {
            prefs
                .expanded
                .extend(prefs.projects.iter().copied().map(ProjectBranch::Project));
            prefs.expanded.extend(
                self.catalog
                    .project_folders
                    .iter()
                    .enumerate()
                    .filter(|(_, f)| !f.deleted && prefs.projects.contains(&f.project))
                    .map(|(f, _)| ProjectBranch::Folder(f)),
            );
        }
        self.saving.request();
    }

    /// A project or a folder of one: a click folds and unfolds it.
    fn dock_group(
        &mut self,
        ui: &mut egui::Ui,
        branch: ProjectBranch,
        depth: usize,
        (done, all): (usize, usize),
    ) {
        let (name, color) = match branch {
            ProjectBranch::Project(p) => (
                self.data.projects[p].clone(),
                Some(self.dock_project_color(p)),
            ),
            ProjectBranch::Folder(f) => (self.catalog.project_folders[f].title.clone(), None),
            ProjectBranch::Unfiled => return,
        };
        let unfolded = self.project_dock.prefs.expanded.contains(&branch);
        let tone = look::t(ui);
        let (rect, r) = row(ui, ("dock_group", branch), false);
        if let ProjectBranch::Project(p) = branch {
            if self.panel_has_edge(Panel::Notebook) {
                self.filing_row(ui, rect, crate::studio::FileIn::Project(p));
            }
        }
        r.widget_info(|| {
            let role = egui::WidgetType::CollapsingHeader;
            egui::WidgetInfo::selected(role, true, unfolded, &name)
        });
        let middle = rect.center().y;
        let mut x = rect.left() + 6. + STEP * depth.min(6) as f32;
        let arrow = if unfolded {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        let at = Rect::from_center_size(Pos2::new(x + 6., middle), Vec2::splat(10.));
        icons::paint_icon(ui.painter(), at, arrow, tone.muted);
        x += 18.;
        if let Some(color) = color {
            bookmark(ui, x, middle, color);
            x += 17.;
        } else {
            let at = Rect::from_center_size(Pos2::new(x + 7., middle), Vec2::splat(14.));
            icons::paint_icon(ui.painter(), at, Icon::Folder, tone.muted);
            x += 20.;
        }
        let plus = Pos2::new(rect.right() - 15., middle);
        let add = put(ui, plus, 22., ("dock_add", branch), |ui| {
            icons::small_icon(ui, Icon::Plus, "새 메모").clicked()
        });
        let mut right = rect.right() - 30.;
        if color.is_some() {
            let count = ui.painter().layout_no_wrap(
                format!("[{done}/{all}]"),
                FontId::proportional(12.),
                tone.muted,
            );
            right -= count.size().x + 4.;
            let at = Pos2::new(right, middle - count.size().y / 2.);
            ui.painter().galley(at, count, tone.muted);
        }
        let mut text = RichText::new(&name).size(13.5).color(tone.ink);
        if let ProjectBranch::Project(p) = branch {
            #[cfg(feature = "catalog-revamp")]
            {
                text = self.panel_title(true, p, text);
                let status = format!("[{}]", self.dock_status_title(p));
                let label = ui.painter().layout_no_wrap(
                    status,
                    FontId::proportional(12.),
                    if self.dock_project_done(p) {
                        tone.muted
                    } else {
                        look::accent(ui)
                    },
                );
                let width = label.size().x;
                if right - x > width + 28. {
                    ui.painter().galley(
                        Pos2::new(x, middle - label.size().y / 2.),
                        label,
                        tone.ink,
                    );
                    x += width + 5.;
                }
            }
            #[cfg(not(feature = "catalog-revamp"))]
            {
                let _ = p;
                text = text.strong();
            }
        }
        let room = Rect::from_x_y_ranges(x..=right - 6., rect.y_range());
        let cut = one_line(ui, room, text);
        let r = if cut { r.on_hover_text(&name) } else { r };
        let (mut out, mut rename, mut delete) = (false, false, false);
        crate::float::context_menu(&r, 180., |ui| {
            self.list_create_items(ui, crate::catalog::Place::Project(branch, true));
            if let ProjectBranch::Project(p) = branch {
                #[cfg(feature = "catalog-revamp")]
                {
                    self.dock_status_items(ui, p);
                    self.panel_style_item(ui, true, p);
                }
                #[cfg(not(feature = "catalog-revamp"))]
                let _ = p;
                out = icons::menu_item(ui, Icon::EyeOff, "수첩에서 빼기", None).clicked();
                rename = icons::menu_item(ui, Icon::Edit, "이름 바꾸기", None).clicked();
            } else if let ProjectBranch::Folder(f) = branch {
                self.panel_folder_rename(ui, f, true);
            }
            ui.separator();
            delete = icons::menu_item(ui, Icon::Trash, "삭제", None).clicked();
        });
        if let Some(holder) = crate::catalog::Holder::in_project(branch).filter(|_| delete) {
            self.ask_delete(holder);
            return;
        }
        match branch {
            _ if add => self.new_dock_memo(branch),
            ProjectBranch::Project(p) if out => self.choose_dock_project(p, false),
            ProjectBranch::Project(p) if rename => self.ask_project_name(p),
            _ if r.clicked() => {
                let expanded = &mut self.project_dock.prefs.expanded;
                if !expanded.remove(&branch) {
                    expanded.insert(branch);
                }
                self.saving.request();
            }
            _ => {}
        }
    }

    fn dock_row(&mut self, ui: &mut egui::Ui, id: usize, depth: usize, today: NaiveDate) {
        let day = self.completion_day(id, None);
        let on = self.project_dock.selected == Some(id);
        let tone = look::t(ui);
        let (rect, r) = row(ui, ("dock_row", id), on);
        let n = &self.data.notes[id];
        let mut done = n.done_on(day);
        let named = !n.title.trim().is_empty();
        let name = if named {
            n.title.trim()
        } else {
            "제목 없음"
        };
        r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, name));
        let middle = rect.center().y;
        let x = rect.left() + 6. + STEP * depth.min(6) as f32;
        // What is known of it, at the right end.
        let mut right = rect.right() - 9.;
        let late = n.overdue(today).is_some();
        let faint = if late {
            ui.visuals().error_fg_color
        } else {
            tone.faint
        };
        let when = if done {
            None
        } else if n.deadline && n.repeat.is_none() {
            Some(n.dday(today))
        } else {
            n.due_day(today).map(|d| day_text(d, today))
        };
        let steps = crate::catalog::project_check_progress(n).map(|(a, b)| format!("{a}/{b}"));
        if n.locked {
            let at = Rect::from_center_size(Pos2::new(right - 6., middle), Vec2::splat(12.));
            icons::paint_icon(ui.painter(), at, Icon::Lock, tone.faint);
            right -= 18.;
        }
        for (text, color) in [(when, faint), (steps, tone.faint)] {
            let Some(text) = text else { continue };
            let font = FontId::proportional(11.5);
            let galley = ui.painter().layout_no_wrap(text, font, color);
            let at = Pos2::new(right - galley.size().x, middle - galley.size().y / 2.);
            right = at.x - 8.;
            ui.painter().galley(at, galley, color);
        }
        let mut title = RichText::new(if n.starred {
            format!("★ {name}")
        } else {
            name.to_owned()
        })
        .size(13.5);
        title = if done {
            title.strikethrough().color(tone.faint)
        } else if on {
            title.color(look::accent(ui))
        } else if named {
            title.color(tone.ink)
        } else {
            title.color(tone.muted)
        };
        let room = Rect::from_x_y_ranges(x + 26.0..=right, rect.y_range());
        let cut = one_line(ui, room, title);
        let r = if cut { r.on_hover_text(name) } else { r };
        let ticked = put(
            ui,
            Pos2::new(x + 10., middle),
            20.,
            ("dock_done", id),
            |ui| look::round_check(ui, &mut done, None).changed(),
        );
        self.drag_source_on(ui, &r, id, day);
        self.memo_list_menu(&r, id, day, crate::catalog::List::Notebook);
        if ticked {
            self.tick_dock_note(ui.ctx(), id, day, done);
        } else if r.clicked() {
            self.project_dock.clicked = Some((id, ui.input(|i| i.time)));
            self.select_dock_note(id);
        }
    }

    fn tick_dock_note(
        &mut self,
        ctx: &egui::Context,
        id: usize,
        day: Option<NaiveDate>,
        done: bool,
    ) {
        #[cfg(feature = "catalog-revamp")]
        self.revamp_done_recorded(id, day, done);
        #[cfg(not(feature = "catalog-revamp"))]
        self.done_at(id, day, done);
        self.extra.scope_owner = ctx.viewport_id();
    }

    /// The border between the list and the open memo moves with the pointer.
    fn dock_border(&mut self, ui: &mut egui::Ui, full: Rect, at: Rect, beside: bool, memo: Rect) {
        let r = ui.interact(at, ui.id().with("dock_border"), Sense::click_and_drag());
        let r = r.on_hover_cursor(if beside {
            egui::CursorIcon::ResizeHorizontal
        } else {
            egui::CursorIcon::ResizeVertical
        });
        let line = if r.hovered() || r.dragged() {
            Stroke::new(2_f32, look::accent(ui).gamma_multiply(0.6))
        } else {
            Stroke::new(2_f32, look::t(ui).line_strong)
        };
        // A short grip in the middle of it.
        let half = if beside {
            Vec2::new(0., 14.)
        } else {
            Vec2::new(14., 0.)
        };
        let middle = at.center();
        ui.painter()
            .line_segment([middle - half, middle + half], line);
        let split = &mut self.project_dock.prefs.split[usize::from(beside)];
        if r.double_clicked() {
            *split = Preferences::default().split[usize::from(beside)];
        } else if r.dragged() {
            let (size, length, by) = if beside {
                (memo.width(), full.width(), r.drag_delta().x)
            } else {
                (memo.height(), full.height(), r.drag_delta().y)
            };
            *split = ((size - by) / length.max(1.)).clamp(0.1, 0.9);
        }
        if r.drag_stopped() || r.double_clicked() {
            self.saving.request();
        }
    }

    /// The memo itself, on its own paper.
    fn dock_memo(&mut self, ui: &mut egui::Ui, id: usize) {
        let paper = self.data.notes[id].color;
        let full = ui.available_rect_before_wrap();
        let edge = Stroke::new(1_f32, look::t(ui).line);
        ui.painter()
            .rect(full, 12., paper, edge, StrokeKind::Inside);
        // The text is as far from the edges as in a sticker.
        let inner =
            Rect::from_min_max(full.min + Vec2::new(14., 7.), full.max - Vec2::new(14., 6.));
        let mut page = ui.new_child(
            UiBuilder::new()
                .max_rect(inner)
                .id_salt(id)
                .layout(Layout::top_down(Align::Min)),
        );
        let ui = &mut page;
        crate::studio::paper_style(ui, paper);
        let day = self.completion_day(id, None);
        let mut done = self.data.notes[id].done_on(day);
        let locked = self.data.notes[id].locked;
        let write = std::mem::take(&mut self.project_dock.write_title);
        let mut act = None;
        let mut picked = None;
        let mut titled = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            if look::round_check(ui, &mut done, Some(crate::INK.gamma_multiply(0.45)))
                .on_hover_text("완료")
                .changed()
            {
                act = Some(0);
            }
            let n = &mut self.data.notes[id];
            let icons = if inner.width() >= 300. { 4. } else { 3. };
            let width = (ui.available_width() - 30. * icons).max(40.);
            if locked {
                // As much as the field takes with its margins.
                let size = Vec2::new(width + 8., 26.);
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                // Where the text of a field is.
                let rect = rect.with_min_x(rect.left() + 4.);
                one_line(ui, rect, RichText::new(&n.title).size(16.).color(INK));
            } else {
                let font = FontId::new(16., crate::desktop::family(ui, &n.document.font_name));
                let field = ui.make_persistent_id("title");
                composer::leave_title(ui, field, &mut n.document);
                let title = ui.add(
                    TextEdit::singleline(&mut n.title)
                        .id(field)
                        .lock_focus(true)
                        .font(font)
                        .frame(false)
                        .desired_width(width)
                        .hint_text("제목"),
                );
                if write {
                    title.request_focus();
                }
                titled = title.changed();
            }
            // The text's own menu has the alarm as well.
            if icons > 3. && icons::icon_button_sized(ui, Icon::Alarm, "알람", 26.).clicked() {
                act = Some(3);
            }
            if icons::icon_button_sized(ui, Icon::Calendar, "일정", 26.).clicked() {
                act = Some(4);
            }
            if icons::icon_button_sized(ui, Icon::Sticky, "스티커로 꺼내기", 26.).clicked() {
                act = Some(1);
            }
            if icons::icon_button_sized(ui, Icon::Close, "접기", 26.).clicked() {
                act = Some(2);
            }
        });
        if titled {
            self.title_edited(id);
        }
        if locked {
            ui.vertical_centered(|ui| {
                ui.add_space((ui.available_height() * 0.3 - 20.).clamp(4., 60.));
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(22.), Sense::hover());
                icons::paint_icon(ui.painter(), rect, Icon::Lock, INK.gamma_multiply(0.7));
                ui.add_space(8.);
                if ui.button("잠금 해제").clicked() {
                    self.ask_unlock(id, crate::desktop::Unlocked::Here);
                }
            });
        } else {
            ui.add_space(1.);
            look::divider(ui);
            ui.add_space(2.);
            picked = self.dock_text(ui, id, paper);
            let project = self.data.notes[id].project;
            self.consume_body_project(id);
            let filed = self.data.notes[id].project;
            if let Some(p) = filed.filter(|_| filed != project) {
                // Filed by "#name" at the start of its text: it stays open
                // and is seen where it went.
                self.project_dock.set_project(p, true);
                self.project_dock.reveal = true;
            }
            // As in a sticker: once the first line is written, here (it may
            // be open in another window as well).
            if self.data.notes[id].body.contains('\n') || look::keyboard_left(ui.ctx()) {
                self.name_by_first_line(id);
            }
        }
        match picked {
            Some(composer::HostAction::TakeOut) => act = Some(1),
            Some(action) => self.memo_action(ui.ctx(), id, action),
            None => {}
        }
        match act {
            Some(0) => self.tick_dock_note(ui.ctx(), id, day, done),
            Some(1) => self.take_out_dock_note(id),
            Some(2) => self.open_in_dock(None),
            Some(3) => self.open_reminder(id),
            Some(4) => self.open_schedule(id),
            _ => {}
        }
    }
}

impl App {
    /// The text of the open memo with its tabs below it: everything in it is
    /// done as in a sticker, with the same menu, find bar and tools beside
    /// what is selected. Only the row of tools for letters is left out.
    fn dock_text(
        &mut self,
        ui: &mut egui::Ui,
        id: usize,
        paper: Color32,
    ) -> Option<composer::HostAction> {
        use crate::keys::{consume, Action};
        let ctx = ui.ctx().clone();
        let mut find = std::mem::take(&mut self.project_dock.find);
        let (search, replace) =
            ctx.input_mut(|v| (consume(v, Action::Find), consume(v, Action::Replace)));
        if search || replace {
            crate::studio::Find::open(&mut find, &self.data.notes[id].document, replace);
        }
        let escape = ctx.input(|v| v.key_pressed(egui::Key::Escape) && v.modifiers.is_none());
        if let Some(bar) = find.as_mut().filter(|_| escape) {
            if !self.data.notes[id].document.takes_escape() {
                bar.escape();
            }
        }
        self.memo_find(&ctx, Some(ui), id, &mut find, paper);
        self.project_dock.find = find;
        let n = &mut self.data.notes[id];
        n.document.toolbar_visible = false;
        composer::memo_tools(ui, n.starred, composer::MemoHost::Notebook, |ui| {
            composer::show_with(ui, &mut n.body, &mut n.document, ("project-dock", id), 0.);
        })
    }
}

/// The place of a row with what it does when the pointer is on it.
fn row(ui: &mut egui::Ui, id: impl std::hash::Hash, on: bool) -> (Rect, egui::Response) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW), Sense::hover());
    let r = ui.interact(rect, ui.id().with(id), Sense::click_and_drag());
    let tone = look::t(ui);
    if on {
        ui.painter().rect_filled(rect, 7., tone.accent_soft);
    } else if ui.rect_contains_pointer(rect) {
        ui.painter().rect_filled(rect, 7., tone.hover);
    }
    if r.has_focus() {
        let ring = Stroke::new(1_f32, ui.visuals().selection.stroke.color);
        ui.painter()
            .rect_stroke(rect.shrink(0.5), 7., ring, StrokeKind::Inside);
    }
    (rect, r)
}

/// How far the list scrolls so that row `k` is seen, if it is not.
pub(super) fn reveal(k: usize, from: f32, height: f32) -> Option<f32> {
    let top = k as f32 * (ROW + 2.);
    if top < from {
        Some(top)
    } else if top + ROW > from + height {
        Some(top + ROW - height)
    } else {
        None
    }
}

/// A project with a tick: it is in the notebook, or not.
fn choice(ui: &mut egui::Ui, id: usize, color: Color32, name: &str, on: bool) -> bool {
    let (rect, r) = row(ui, ("dock_choice", id), false);
    r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, on, name));
    let middle = rect.center().y;
    bookmark(ui, rect.left() + 9., middle, color);
    let room = Rect::from_x_y_ranges(rect.left() + 28.0..=rect.right() - 34., rect.y_range());
    let cut = one_line(
        ui,
        room,
        RichText::new(name).size(13.5).color(look::t(ui).ink),
    );
    let mut ticked = on;
    let at = Pos2::new(rect.right() - 17., middle);
    let changed = put(ui, at, 20., ("dock_tick", id), |ui| {
        look::round_check(ui, &mut ticked, None).changed()
    });
    let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
    let r = if cut { r.on_hover_text(name) } else { r };
    r.clicked() || changed
}
