//! The edge view shares membership, visibility and undo with 전체 메모.
//! Its expanded rows and scroll position are independent of the main view.
use super::{App, BatchAction};
use crate::icons::{self, Icon};
use crate::studio::{edge::Panel, FileIn};
use eframe::egui::{self, vec2, RichText};

enum Row {
    Folder(Option<usize>, usize, usize),
    Memo(usize, usize),
}

impl App {
    pub(crate) fn file_sticker(&mut self, note: usize, target: FileIn) {
        if !self.catalog_actionable(note) || self.data.notes[note].locked {
            self.toast = "이 메모는 이동할 수 없어요".into();
            return;
        }
        let action = match target {
            FileIn::Project(p)
                if self.in_project_dock(p) && self.catalog_valid_project(Some(p)) =>
            {
                // Dropping on the current project must keep its subfolder.
                if self.data.notes[note].project == Some(p) {
                    return;
                }
                BatchAction::Project(Some(p))
            }
            FileIn::Folder(folder) if self.catalog_valid_folder(folder) => {
                BatchAction::Folder(folder)
            }
            _ => return,
        };
        self.catalog_batch_action(vec![note], action);
    }

    pub(crate) fn edge_folders_window(&mut self, root: &egui::Context) {
        let panel = Panel::Folders;
        if !self.studio.folders_open || !self.panel_has_edge(panel) {
            return;
        }
        let new = self.studio.folders_made.look(root, true);
        let Some(spot) = self.place_panel(root, panel, new) else {
            return;
        };
        let builder = egui::ViewportBuilder::default()
            .with_title("OhMemoJang · 전체 메모 폴더")
            .with_icon(crate::app_icon::window())
            .with_inner_size(panel.sizes().0)
            .with_min_inner_size(spot.least)
            .with_taskbar(false)
            .with_decorations(false)
            .with_active(false)
            .with_window_level(egui::WindowLevel::AlwaysOnTop);
        let mut act = None;
        let mut close = false;
        root.show_viewport_immediate(panel.viewport(), builder, |ctx, _| {
            crate::float::was_open_in(ctx);
            self.theme(ctx);
            crate::win_style::shape(ctx, 1.);
            crate::win_style::resize_free_edges(ctx, 6., spot.fixed);
            crate::chrome::note_host(ctx);
            self.note_solid(ctx);
            close = self.panel_escaped(ctx, panel) || ctx.input(|i| i.viewport().close_requested());
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.strong("전체 메모 · 폴더");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.;
                        close |= icons::icon_button_sized(ui, Icon::Close, "숨기기", 32.).clicked();
                        if icons::icon_button_sized(ui, Icon::Settings, "화면 끝 숨기기 설정", 32.)
                            .clicked()
                        {
                            self.edge_settings_here(ctx, panel);
                        }
                        act = self.edge_buttons(ui, panel);
                    });
                });
                ui.separator();
                self.edge_folder_list(ui);
            });
            self.note_panel(ctx, panel, spot);
        });
        if close {
            self.put_panel_away(root, panel);
        } else if let Some(act) = act {
            self.panel_act(root, panel, act);
        }
    }

    fn edge_folder_list(&mut self, ui: &mut egui::Ui) {
        let key = ui.make_persistent_id("open_folder");
        let mut open = ui
            .data(|d| d.get_temp::<std::collections::HashSet<Option<usize>>>(key))
            .unwrap_or_default();
        let mut rows = Vec::new();
        #[cfg(feature = "catalog-revamp")]
        {
            let index = self.revamp_index();
            self.revamp_refresh_folder_colors(&index);
            let hidden = index.topology.effective(&self.catalog.hidden_folders);
            let folders = index
                .topology
                .preorder()
                .into_iter()
                .filter(|&(f, _)| !hidden[f])
                .map(|(f, depth)| (Some(f), depth));
            let mut visible_depth = 0;
            for (folder, depth) in folders.chain([(None, 0)]) {
                if depth > visible_depth {
                    continue;
                }
                visible_depth = depth + usize::from(open.contains(&folder));
                let members = index.groups.get(&super::index::Location::Folder(folder));
                let count =
                    members.map_or(0, |m| m.active.len() + m.completed.len() + m.wiki.len());
                rows.push(Row::Folder(folder, depth, count));
                if open.contains(&folder) {
                    if let Some(m) = members {
                        rows.extend(
                            m.active
                                .iter()
                                .chain(&m.completed)
                                .chain(&m.wiki)
                                .map(|&id| Row::Memo(id, depth + 1)),
                        );
                    }
                }
            }
        }
        #[cfg(not(feature = "catalog-revamp"))]
        {
            let index = self.catalog_folder_index();
            for folder in self
                .catalog_folder_targets()
                .into_iter()
                .map(Some)
                .chain([None])
            {
                let notes = index.get(&folder).map_or(&[][..], Vec::as_slice);
                rows.push(Row::Folder(folder, 0, notes.len()));
                if open.contains(&folder) {
                    rows.extend(notes.iter().map(|&id| Row::Memo(id, 1)));
                }
            }
        }
        if matches!(rows.first(), Some(Row::Folder(None, ..))) {
            crate::ui::hint(ui, "미분류를 우클릭해 새 폴더를 만들 수 있어요");
        }
        let height = 32.;
        let output = egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, height, rows.len() + 1, |ui, range| {
                self.filing_scroll(ui);
                for k in range.take_while(|&k| k < rows.len()) {
                    let (name, depth, icon, selected) = match rows[k] {
                        Row::Folder(f, depth, _) => (
                            f.map_or("미분류", |f| self.catalog.folders[f].title.as_str()),
                            depth,
                            Icon::Folder,
                            open.contains(&f),
                        ),
                        Row::Memo(i, depth) => {
                            (self.data.notes[i].name(), depth, Icon::Notes, false)
                        }
                    };
                    let (rect, response) = ui.allocate_exact_size(
                        vec2(ui.available_width(), height),
                        egui::Sense::click(),
                    );
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, name)
                    });
                    let tone = crate::ui::t(ui);
                    let painter = ui.painter();
                    if selected || response.hovered() {
                        painter.rect_filled(
                            rect,
                            5.,
                            if selected { tone.pressed } else { tone.hover },
                        );
                    }
                    let mut left = rect.left() + 8. + (depth as f32 * 14.).min(rect.width() * 0.4);
                    let mut right = rect.right() - 8.;
                    let middle = rect.center().y;
                    let glyph = |x, size, icon, color| {
                        let at = egui::Rect::from_center_size(
                            egui::pos2(x, middle),
                            egui::Vec2::splat(size),
                        );
                        icons::paint_icon(painter, at, icon, color);
                    };
                    let mut text = RichText::new(name);
                    if let Row::Folder(_, _, count) = rows[k] {
                        glyph(
                            left + 5.,
                            10.,
                            if selected {
                                Icon::ChevronDown
                            } else {
                                Icon::ChevronRight
                            },
                            tone.muted,
                        );
                        left += 16.;
                        let badge = painter.text(
                            egui::pos2(right, middle),
                            egui::Align2::RIGHT_CENTER,
                            count.to_string(),
                            egui::FontId::proportional(12.),
                            tone.muted,
                        );
                        right -= badge.width() + 8.;
                        #[cfg(feature = "catalog-revamp")]
                        if let Row::Folder(Some(id), ..) = rows[k] {
                            text = self.panel_title(false, id, text);
                        } else {
                            text = text.strong();
                        }
                        #[cfg(not(feature = "catalog-revamp"))]
                        {
                            text = text.strong();
                        }
                    }
                    let color = None;
                    #[cfg(feature = "catalog-revamp")]
                    let color = match rows[k] {
                        Row::Folder(Some(f), ..) => {
                            self.revamp_folder_color(f).map(super::style::rgb)
                        }
                        _ => color,
                    };
                    glyph(
                        left + 8.,
                        16.,
                        icon,
                        color.unwrap_or_else(|| {
                            if selected {
                                crate::ui::accent(ui)
                            } else {
                                tone.muted
                            }
                        }),
                    );
                    let room = egui::Rect::from_x_y_ranges(left + 22. ..=right, rect.y_range());
                    if crate::ui::one_line(ui, room, text) {
                        response.clone().on_hover_text(name);
                    }
                    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                    match rows[k] {
                        Row::Folder(folder, ..) => {
                            self.filing_row(ui, response.rect, FileIn::Folder(folder));
                            let mut header = response.clone();
                            header.id = header.id.with(("edge_folder", folder));
                            crate::float::context_menu(&header, 200., |ui| {
                                self.list_create_items(ui, super::Place::General(folder));
                                if let Some(id) = folder {
                                    ui.separator();
                                    self.panel_folder_rename(ui, id, false);
                                    #[cfg(feature = "catalog-revamp")]
                                    self.panel_style_item(ui, false, id);
                                }
                            });
                            if response.clicked() {
                                if !open.remove(&folder) {
                                    open.insert(folder);
                                }
                                ui.data_mut(|d| d.insert_temp(key, open.clone()));
                            }
                        }
                        Row::Memo(i, _) => {
                            self.memo_list_menu(
                                &response,
                                i,
                                self.completion_day(i, None),
                                super::List::Folders,
                            );
                            if response.clicked() {
                                self.open_note(i);
                            }
                        }
                    }
                }
            });

        let mut blank = output.inner_rect;
        blank.min.y += output.content_size.y - output.state.offset.y - height;
        if let Some(expand) = self.panel_blank_menu(ui, blank, false) {
            open.clear();
            if expand {
                open.insert(None);
                open.extend(
                    self.catalog
                        .folders
                        .iter()
                        .enumerate()
                        .filter(|(_, f)| !f.deleted)
                        .map(|(id, _)| Some(id)),
                );
            }
            ui.data_mut(|d| d.insert_temp(key, open));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blank_area_below_unfiled_opens_the_panel_menu() {
        let mut app = App::sample(chrono::Local::now().date_naive());
        app.catalog.folders.clear();
        let ctx = egui::Context::default();
        let pos = egui::pos2(110., 350.);
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Default::default(),
        };
        for events in [
            vec![],
            vec![egui::Event::PointerMoved(pos), button(true)],
            vec![button(false)],
        ] {
            let _ = ctx.run(
                egui::RawInput {
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        vec2(350., 600.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| app.edge_folder_list(ui));
                },
            );
        }
        assert!(crate::float::was_open_in(&ctx));
    }
}
