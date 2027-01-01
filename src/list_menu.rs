//! Commands shared by live memo rows. Capture the row's identity and location,
//! never the active editor or the selection in a different window.
use super::{App, Folder, ProjectBranch, ProjectFolder};
use crate::icons::{menu_item, Icon};
use chrono::NaiveDate;
use eframe::egui;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum List {
    Notes,
    Calendar(NaiveDate),
    Wiki,
    Notebook,
    Projects,
    Folders,
}

#[derive(Clone, Copy)]
pub(crate) enum Place {
    General(Option<usize>),
    Day(NaiveDate),
    Wiki(Option<usize>, Option<usize>),
    Project(ProjectBranch, bool), // also show new projects in the notebook
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Sticker,
    Editor,
    Edge,
    Star,
    Wiki,
    Schedule,
    Unschedule,
    Alarm,
    Lock,
    Trash,
    Purge,
}

pub(crate) struct NameDialog {
    place: Place,
    rename: Option<usize>,
    project: bool,
    text: String,
    focus: bool,
    memo: Option<usize>,
    move_memo: bool,
}

impl App {
    pub(crate) fn completed_projects_between(
        &self,
        from: NaiveDate,
        to: NaiveDate,
        hidden: bool,
    ) -> Vec<(usize, chrono::NaiveDateTime)> {
        #[cfg(not(feature = "catalog-revamp"))]
        {
            let _ = (from, to, hidden);
            vec![]
        }
        #[cfg(feature = "catalog-revamp")]
        {
            let mut rows: Vec<_> = self
                .catalog
                .nav
                .completed_projects
                .iter()
                .filter_map(|(&p, &t)| {
                    (p < self.data.projects.len()
                        && !self.extra.deleted_projects.contains(&p)
                        && (hidden || !self.extra.hidden_projects.contains(&p))
                        && (from..=to).contains(&t.date()))
                    .then_some((p, t))
                })
                .collect();
            rows.sort_by_key(|r| r.1);
            rows
        }
    }

    pub(crate) fn panel_dialog_open(&self) -> bool {
        #[cfg(feature = "catalog-revamp")]
        {
            self.catalog.panel_dialog
                && (self.catalog.revamp.style_dialog.is_some()
                    || self.catalog.revamp.status_dialog.is_some())
        }
        #[cfg(not(feature = "catalog-revamp"))]
        {
            false
        }
    }
    #[cfg(feature = "catalog-revamp")]
    pub(crate) fn panel_dialogs(&mut self, ctx: &egui::Context) {
        if self.catalog.panel_dialog {
            self.project_status_dialog(ctx);
            self.revamp_style_dialogs(ctx);
            self.catalog.panel_dialog = self.panel_dialog_open();
        }
    }

    pub(crate) fn panel_blank_menu(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        notebook: bool,
    ) -> Option<bool> {
        if !rect.is_positive() {
            return None;
        }
        let r = ui.interact(
            rect,
            ui.id().with(("panel_blank", notebook)),
            egui::Sense::click(),
        );
        let mut expand = None;
        crate::float::context_menu(&r, 200., |ui| {
            let place = if notebook {
                Place::Project(ProjectBranch::Unfiled, true)
            } else {
                Place::General(None)
            };
            self.list_create_items(ui, place);
            if menu_item(ui, Icon::Calendar, "새 일정", None).clicked() {
                self.new_schedule(chrono::Local::now().date_naive());
                ui.close_menu();
            }
            ui.separator();
            for (icon, title, on) in [
                (Icon::ChevronDown, "모두 펼치기", true),
                (Icon::ChevronRight, "모두 접기", false),
            ] {
                if menu_item(ui, icon, title, None).clicked() {
                    expand = Some(on);
                    ui.close_menu();
                }
            }
        });
        expand
    }

    pub(crate) fn panel_folder_rename(&mut self, ui: &mut egui::Ui, id: usize, notebook: bool) {
        if !menu_item(ui, Icon::Edit, "이름 바꾸기", None).clicked() {
            return;
        }
        let (place, text) = if notebook {
            let f = &self.catalog.project_folders[id];
            (
                Place::Project(
                    f.parent
                        .map(ProjectBranch::Folder)
                        .unwrap_or(ProjectBranch::Project(f.project)),
                    true,
                ),
                f.title.clone(),
            )
        } else {
            let f = &self.catalog.folders[id];
            (Place::General(f.parent), f.title.clone())
        };
        self.catalog.list_name = Some(NameDialog {
            place,
            text,
            rename: Some(id),
            project: false,
            focus: true,
            memo: None,
            move_memo: false,
        });
        crate::ui::raise(ui.ctx(), "list_name");
        ui.close_menu();
    }

    #[cfg(feature = "catalog-revamp")]
    pub(crate) fn panel_style_item(&mut self, ui: &mut egui::Ui, project: bool, id: usize) {
        if menu_item(ui, Icon::Palette, "색상 및 스타일…", None).clicked() {
            self.open_group_style(project, id);
            self.catalog.panel_dialog = self.catalog.revamp.style_dialog.is_some();
            crate::ui::raise(ui.ctx(), "catalog_style");
            ui.close_menu();
        }
    }
    #[cfg(feature = "catalog-revamp")]
    pub(crate) fn panel_title(
        &self,
        project: bool,
        id: usize,
        text: egui::RichText,
    ) -> egui::RichText {
        let styles = &self.catalog.styles;
        let style = if project {
            styles.projects.get(&id)
        } else {
            styles.folders.get(&id)
        };
        let size = style
            .and_then(|s| s.title_size)
            .unwrap_or(13.5)
            .clamp(9., 19.);
        let text = text.size(size);
        if style.and_then(|s| s.bold).unwrap_or(true) {
            text.strong()
        } else {
            text
        }
    }
    #[cfg(feature = "catalog-revamp")]
    #[cfg(test)]
    pub(crate) fn mark_project_done_for_test(&mut self, id: usize) {
        self.catalog
            .nav
            .set_status(id, super::nav::ProjectStatus::Done);
    }
    #[cfg(feature = "catalog-revamp")]
    pub(crate) fn dock_status_revision(&self) -> u64 {
        self.catalog.nav.revision
    }
    #[cfg(feature = "catalog-revamp")]
    pub(crate) fn dock_project_done(&self, p: usize) -> bool {
        self.catalog.nav.status(p) == super::nav::ProjectStatus::Done
    }

    #[cfg(feature = "catalog-revamp")]
    pub(crate) fn dock_status_title(&self, p: usize) -> &'static str {
        use super::nav::ProjectStatus;
        match self.catalog.nav.status(p) {
            ProjectStatus::Active => "진행중",
            s => s.title(),
        }
    }

    #[cfg(feature = "catalog-revamp")]
    pub(crate) fn dock_status_items(&mut self, ui: &mut egui::Ui, p: usize) {
        use super::nav::ProjectStatus;
        ui.separator();
        crate::ui::hint(ui, "칸반 상태");
        let current = self.catalog.nav.status(p);
        for status in [
            ProjectStatus::Active,
            ProjectStatus::Waiting,
            ProjectStatus::Hold,
            ProjectStatus::Done,
        ] {
            if menu_item(ui, Icon::Grid, status.title(), Some(current == status)).clicked() {
                if current != status {
                    self.revamp_set_status(p, status);
                    if self.catalog.revamp.status_dialog.is_some() {
                        self.catalog.panel_dialog = true;
                        crate::ui::raise(ui.ctx(), "catalog_project_done");
                    }
                }
                ui.close_menu();
            }
        }
        ui.separator();
    }
    pub(crate) fn toggle_sticker_star(&mut self, i: usize) {
        self.data.notes[i].starred ^= true;
        self.catalog_changed();
    }

    fn list_place(&self, i: usize, list: List) -> Place {
        match list {
            List::Calendar(day) => Place::Day(day),
            List::Wiki => Place::Wiki(self.data.notes[i].wiki_tab, self.data.notes[i].folder),
            List::Notes if self.data.notes[i].project.is_none() => Place::General(
                self.catalog
                    .assignments
                    .get(&i)
                    .copied()
                    .filter(|&f| !self.catalog_hidden_target(Some(f))),
            ),
            List::Notes | List::Notebook | List::Projects => {
                let loc = self.project_note_location(i);
                let branch = loc
                    .folder
                    .map(ProjectBranch::Folder)
                    .or_else(|| loc.project.map(ProjectBranch::Project))
                    .unwrap_or(ProjectBranch::Unfiled);
                Place::Project(branch, list == List::Notebook)
            }
            List::Folders => Place::General(self.catalog.assignments.get(&i).copied()),
        }
    }

    pub(crate) fn create_sticker_at(&mut self, place: Place) -> Option<usize> {
        let id = match place {
            Place::Day(day) => {
                if !self.stand_allows(crate::calendar_dock::StandFeature::NewMemo) {
                    return None;
                }
                self.new_sticker_on(day)
            }
            Place::Project(ProjectBranch::Unfiled, true) => {
                return self.create_sticker_at(Place::General(None))
            }
            Place::Project(branch, notebook) => {
                let id = self.new_memo_in(branch)?;
                self.catalog.project_expanded.insert(branch);
                if notebook {
                    self.project_dock.prefs.expanded.insert(branch);
                }
                self.data.notes[id].document.requested_selection = Some(0..0);
                self.open_sticker(id, None);
                id
            }
            Place::General(folder) => {
                if !self.catalog_valid_folder(folder) || self.catalog_hidden_target(folder) {
                    return None;
                }
                let id = self.new_sticker();
                self.drafts.push(id);
                if let Some(f) = folder {
                    self.catalog.assign_notes(&[id], folder);
                    self.catalog.folders[f].open = true;
                }
                id
            }
            Place::Wiki(tab, folder) => {
                let id = self.new_sticker();
                self.drafts.push(id);
                let n = &mut self.data.notes[id];
                n.wiki = true;
                n.wiki_tab = tab;
                n.folder = folder;
                if let Some(f) = folder {
                    self.extra.folder_open.insert(f);
                }
                id
            }
        };
        self.catalog_changed();
        Some(id)
    }

    pub(crate) fn list_create_items(&mut self, ui: &mut egui::Ui, place: Place) {
        self.creation_menu(ui, place, None);
    }

    fn creation_menu(&mut self, ui: &mut egui::Ui, place: Place, memo: Option<usize>) {
        use crate::calendar_dock::StandFeature;
        let day = if let Place::Day(day) = place {
            Some(day)
        } else {
            None
        };
        let can_create = day.is_none() || self.stand_allows(StandFeature::NewMemo);
        if let Some(d) = day {
            if can_create {
                crate::ui::hint(ui, d.format("%Y년 %-m월 %-d일").to_string());
            }
        }
        if can_create && menu_item(ui, Icon::StickyPlus, "새 스티커", None).clicked() {
            self.create_sticker_at(place);
            ui.close_menu();
        }
        if let Some(day) = day {
            if can_create && menu_item(ui, Icon::Calendar, "새 일정", None).clicked() {
                self.new_schedule(day);
                ui.close_menu();
            }
            if memo.is_none() {
                return;
            }
        }
        if let Place::Project(
            branch @ (ProjectBranch::Project(_) | ProjectBranch::Folder(_)),
            true,
        ) = place
        {
            if menu_item(ui, Icon::Plus, "새 메모", None).clicked() {
                self.new_dock_memo(branch);
                ui.close_menu();
            }
        }
        if matches!(place, Place::Wiki(..)) {
            return;
        }
        let notebook = matches!(place, Place::Project(_, true));
        let place = match place {
            Place::Day(_) | Place::Project(ProjectBranch::Unfiled, _) => Place::General(None),
            _ => place,
        };
        let nested = matches!(place, Place::General(Some(_)) | Place::Project(..));
        for (project, icon, label) in [
            (
                false,
                Icon::FolderPlus,
                if nested && memo.is_none() {
                    "새 하위 폴더"
                } else {
                    "새 폴더"
                },
            ),
            (true, Icon::Grid, "새 프로젝트"),
        ] {
            if menu_item(ui, icon, label, None).clicked() {
                self.catalog.list_name = Some(NameDialog {
                    rename: None,
                    place: if project && notebook {
                        Place::Project(ProjectBranch::Unfiled, true)
                    } else {
                        place
                    },
                    project,
                    text: String::new(),
                    focus: true,
                    memo: memo.filter(|&i| !self.data.notes[i].locked),
                    move_memo: false,
                });
                crate::ui::raise(ui.ctx(), "list_name");
                ui.close_menu();
            }
        }
    }

    pub(crate) fn list_name_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.catalog.list_name.take() else {
            return;
        };
        let mut open = true;
        let mut answer = None;
        let title = if d.rename.is_some() {
            "폴더 이름 바꾸기"
        } else if d.project {
            "새 프로젝트"
        } else {
            "새 폴더"
        };
        crate::ui::dialog(
            ctx,
            "list_name",
            title,
            [350., if d.memo.is_some() { 212. } else { 174. }],
            false,
            &mut open,
            |ui| {
                let target = match (d.project, d.place) {
                    (true, Place::Project(_, true)) => "수첩에도 표시".to_owned(),
                    (true, _) => "프로젝트 목록".to_owned(),
                    (_, Place::General(Some(f))) => self
                        .catalog
                        .folders
                        .get(f)
                        .map(|x| format!("{} 아래", x.title))
                        .unwrap_or_default(),
                    (_, Place::Project(ProjectBranch::Project(p), _)) => self
                        .data
                        .projects
                        .get(p)
                        .map(|x| format!("프로젝트 · {x} 아래"))
                        .unwrap_or_default(),
                    (_, Place::Project(ProjectBranch::Folder(f), _)) => self
                        .catalog
                        .project_folders
                        .get(f)
                        .map(|x| format!("프로젝트 폴더 · {} 아래", x.title))
                        .unwrap_or_default(),
                    _ => "전체 메모 · 최상위 폴더".into(),
                };
                ui.add(egui::Label::new(target).truncate());
                let input = ui.add(
                    egui::TextEdit::singleline(&mut d.text)
                        .hint_text("이름")
                        .desired_width(f32::INFINITY),
                );
                if std::mem::take(&mut d.focus) {
                    input.request_focus();
                }
                if let Some(i) = d.memo {
                    let name = self.data.notes.get(i).map_or("", |n| n.name());
                    ui.checkbox(
                        &mut d.move_memo,
                        if d.project {
                            "이 메모를 새 프로젝트로 이동"
                        } else {
                            "이 메모를 새 폴더로 이동"
                        },
                    )
                    .on_hover_text(name);
                }
                let error = self.group_name_error(&d);
                let valid = error.is_none();
                answer = crate::ui::dialog_footer(
                    ui,
                    if d.rename.is_some() {
                        "변경"
                    } else {
                        "만들기"
                    },
                    valid,
                    error.unwrap_or_default(),
                );
                if crate::ui::escape_pressed(ui) {
                    answer = Some(false);
                } else if valid
                    && input.lost_focus()
                    && ui.input(|v| v.key_pressed(egui::Key::Enter))
                {
                    answer = Some(true);
                }
            },
        );
        if open && answer == Some(true) {
            self.create_named_group(d);
        } else if open && answer.is_none() {
            self.catalog.list_name = Some(d);
        }
    }

    fn group_name_error(&self, d: &NameDialog) -> Option<&'static str> {
        let name = d.text.trim();
        if name.is_empty() {
            return Some("이름을 입력하세요");
        }
        // project_named also finds existing projects. A create dialog must
        // never silently move the selected memo into one of them.
        if d.project {
            return self
                .data
                .projects
                .iter()
                .enumerate()
                .any(|(p, title)| title == name && self.catalog_valid_project(Some(p)))
                .then_some("이미 있는 프로젝트예요");
        }
        let unavailable = Some("위치를 다시 선택하세요");
        let duplicate = match d.place {
            Place::General(parent) => {
                if !self.catalog_valid_folder(parent) || self.catalog_hidden_target(parent) {
                    return unavailable;
                }
                if let Some(i) = d.rename {
                    if !self.catalog_valid_folder(Some(i))
                        || self.catalog_hidden_target(Some(i))
                        || self.catalog.folders[i].parent != parent
                    {
                        return unavailable;
                    }
                }
                self.catalog.folders.iter().enumerate().any(|(i, f)| {
                    Some(i) != d.rename && !f.deleted && f.parent == parent && f.title == name
                })
            }
            Place::Project(branch, _) => {
                let Some(loc) = self
                    .project_branch_location(branch)
                    .filter(|p| p.project.is_some() && self.valid_project_location(*p))
                else {
                    return unavailable;
                };
                if let Some(i) = d.rename {
                    if !self.catalog.project_folders.get(i).is_some_and(|f| {
                        !f.deleted && Some(f.project) == loc.project && f.parent == loc.folder
                    }) {
                        return unavailable;
                    }
                }
                self.catalog
                    .project_folders
                    .iter()
                    .enumerate()
                    .any(|(i, f)| {
                        Some(i) != d.rename
                            && !f.deleted
                            && Some(f.project) == loc.project
                            && f.parent == loc.folder
                            && f.title == name
                    })
            }
            _ => return unavailable,
        };
        duplicate.then_some("같은 위치에 있는 폴더예요")
    }

    fn create_named_group(&mut self, d: NameDialog) {
        if self.group_name_error(&d).is_some() {
            return;
        }
        let title = d.text.trim();
        if let Some(i) = d.rename {
            match d.place {
                Place::General(_) => self.catalog.folders[i].title = title.to_owned(),
                Place::Project(..) => self.catalog.project_folders[i].title = title.to_owned(),
                _ => return,
            }
            self.catalog_changed();
            return;
        }
        let moving = d
            .memo
            .filter(|&i| d.move_memo && self.catalog_actionable(i) && !self.data.notes[i].locked);
        if d.project {
            if let Some(p) = self.project_named(title) {
                if let Some(i) = moving {
                    if self.data.notes[i].project != Some(p) {
                        self.catalog_batch_action(vec![i], super::BatchAction::Project(Some(p)));
                    }
                }
                if matches!(d.place, Place::Project(_, true)) {
                    self.choose_dock_project(p, true);
                }
                self.catalog
                    .project_expanded
                    .insert(ProjectBranch::Project(p));
            }
        } else {
            match d.place {
                Place::General(parent)
                    if self.catalog_valid_folder(parent) && !self.catalog_hidden_target(parent) =>
                {
                    if let Some(f) = parent {
                        self.catalog.folders[f].open = true;
                    }
                    self.catalog.folders.push(Folder {
                        title: title.into(),
                        parent,
                        open: true,
                        deleted: false,
                    });
                    self.catalog.folder_revision = self.catalog.folder_revision.wrapping_add(1);
                    if let Some(i) = moving {
                        self.catalog_batch_action(
                            vec![i],
                            super::BatchAction::Folder(Some(self.catalog.folders.len() - 1)),
                        );
                    }
                }
                Place::Project(branch, notebook) => {
                    let Some(loc) = self
                        .project_branch_location(branch)
                        .filter(|p| self.valid_project_location(*p))
                    else {
                        return;
                    };
                    let Some(project) = loc.project else { return };
                    self.catalog.project_folders.push(ProjectFolder {
                        project,
                        parent: loc.folder,
                        title: title.into(),
                        deleted: false,
                    });
                    self.catalog.project_expanded.insert(branch);
                    if let Some(i) = moving {
                        self.catalog_move_to_project(
                            &[i],
                            super::projects::ProjectLocation {
                                project: Some(project),
                                folder: Some(self.catalog.project_folders.len() - 1),
                            },
                        );
                    }
                    if notebook {
                        self.project_dock.prefs.expanded.insert(branch);
                    }
                }
                _ => return,
            }
        }
        self.catalog_changed();
    }

    /// A floating menu fits even when the row is in a narrow, topmost panel.
    pub(crate) fn memo_list_menu(
        &mut self,
        r: &egui::Response,
        i: usize,
        day: Option<NaiveDate>,
        list: List,
    ) {
        let mut action = None;
        // A virtualized row can be reused for another memo after a sort.
        let mut row = r.clone();
        row.id = row.id.with((r.ctx.viewport_id(), i, day));
        crate::float::context_menu(&row, 216., |ui| {
            action = self.memo_commands(ui, i, list, false);
        });
        if let Some(action) = action {
            self.list_action(&r.ctx, i, day, list, action);
        }
    }

    pub(crate) fn popup_memo_menu(
        &mut self,
        r: &egui::Response,
        i: usize,
        day: Option<NaiveDate>,
        list: List,
    ) -> bool {
        let mut close = false;
        // The overflow list already lives in its own popup. Keep focus in
        // that window while choosing an action.
        r.context_menu(|ui| {
            let height = (ui.ctx().screen_rect().height() - 28.).max(70.);
            egui::ScrollArea::vertical()
                .max_height(height)
                .show(ui, |ui| {
                    ui.set_width(196.);
                    if let Some(action) = self.memo_commands(ui, i, list, false) {
                        self.list_action(&r.ctx, i, day, list, action);
                        close = true;
                    }
                });
        });
        close
    }

    /// Keep view-specific items (move, pin, wiki folders, etc.) at the top level.
    pub(crate) fn memo_submenus(
        &mut self,
        ui: &mut egui::Ui,
        i: usize,
        day: Option<NaiveDate>,
        list: List,
    ) {
        let mut action = None;
        ui.menu_button("메모 작업", |ui| {
            action = self.memo_commands(ui, i, list, true);
        });
        ui.menu_button("새로 만들기", |ui| {
            self.creation_menu(ui, self.list_place(i, list), Some(i))
        });
        if let Some(action) = action {
            self.list_action(ui.ctx(), i, day, list, action);
        }
    }

    fn memo_commands(
        &mut self,
        ui: &mut egui::Ui,
        i: usize,
        list: List,
        embedded: bool,
    ) -> Option<Action> {
        use Action::*;
        let n = &self.data.notes[i];
        let mut result = None;
        let mut item = |ui: &mut egui::Ui, action, icon, name: &str| {
            if menu_item(ui, icon, name, None).clicked() {
                result = Some(action);
                ui.close_menu();
            }
        };
        if n.locked {
            item(ui, Lock, Icon::Lock, "잠금 해제");
            if !embedded {
                ui.separator();
                self.creation_menu(ui, self.list_place(i, list), Some(i));
            }
            return result;
        }
        item(ui, Sticker, Icon::Sticky, "스티커로 열기");
        if !embedded || !matches!(list, List::Projects | List::Folders) {
            item(ui, Editor, Icon::Maximize, "크게 열기");
        }
        if self.memo_in_tab(i) {
            item(ui, Edge, Icon::EdgeOut, "탭에서 꺼내기");
        } else if !self.desktop.edge.enabled {
            item(ui, Edge, Icon::EdgeIn, "가장자리로 숨기기 설정…");
        } else {
            ui.add_enabled_ui(!n.topmost, |ui| {
                item(ui, Edge, Icon::EdgeIn, "가장자리로 숨기기")
            })
            .response
            .on_disabled_hover_text("항상 위에 표시를 먼저 해제하세요");
        }
        ui.separator();
        item(
            ui,
            Star,
            Icon::Star,
            if n.starred {
                "중요 메모 해제"
            } else {
                "중요 메모 등록"
            },
        );
        item(
            ui,
            Wiki,
            Icon::Book,
            if n.wiki {
                "위키 해제"
            } else {
                "위키 등록"
            },
        );
        item(
            ui,
            Schedule,
            Icon::Calendar,
            if n.date.is_some() {
                "일정 수정"
            } else {
                "일정 등록"
            },
        );
        if matches!(list, List::Calendar(_)) && n.date.is_some() {
            item(ui, Unschedule, Icon::Unlink, "일정에서 빼기");
        }
        item(
            ui,
            Alarm,
            Icon::Alarm,
            if n.reminder.is_some() {
                "알람 수정"
            } else {
                "알람 등록"
            },
        );
        item(ui, Lock, Icon::Lock, "잠그기");
        ui.separator();
        if !embedded {
            self.creation_menu(ui, self.list_place(i, list), Some(i));
            ui.separator();
            item(ui, Trash, Icon::Trash, "휴지통으로 이동");
        }
        item(ui, Purge, Icon::Trash, "메모 영구 삭제…");
        result
    }

    fn list_action(
        &mut self,
        ctx: &egui::Context,
        i: usize,
        day: Option<NaiveDate>,
        list: List,
        action: Action,
    ) {
        use Action::*;
        let Some(n) = self.data.notes.get(i).filter(|n| !n.deleted && !n.purged) else {
            return;
        };
        if n.locked {
            if action == Lock {
                self.ask_unlock(i, crate::desktop::Unlocked::Here);
            }
            return;
        }
        if list == List::Notebook
            && (matches!(action, Sticker | Editor | Trash)
                || (action == Edge && self.desktop.edge.enabled))
        {
            self.close_dock_editor_for(i);
        }
        match action {
            Sticker => self.open_sticker(i, day),
            Editor => self.open_editor_on(i, day),
            Edge => self.toggle_list_edge(ctx, i, day),
            Star => self.toggle_sticker_star(i),
            Wiki => {
                if self.data.notes[i].wiki {
                    self.unwiki_note(i);
                } else {
                    self.data.notes[i].wiki = true;
                }
                self.catalog_changed();
            }
            Schedule => self.open_schedule(i),
            Unschedule => self.unschedule(i),
            Alarm => self.open_reminder(i),
            Lock => self.ask_lock(i),
            Trash => self.trash_note(i),
            Purge => self.request_purge(i),
        }
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore]
    fn usability_pictures() {
        let mut app = App::sample(chrono::Local::now().date_naive());
        app.desktop.edge.enabled = true;
        let i = app.blank_note();
        let mut camera = crate::picture::Camera::new(egui::vec2(360., 600.));
        let pos = egui::pos2(35., 20.);
        for k in 0..10 {
            let mut events = vec![egui::Event::PointerMoved(pos)];
            if k == 2 || k == 3 {
                events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Secondary,
                    pressed: k == 2,
                    modifiers: Default::default(),
                });
            }
            camera.frame(events, |ctx| {
                app.theme(ctx);
                egui::CentralPanel::default().show(ctx, |ui| {
                    let r = ui.button("회의 준비");
                    app.memo_list_menu(&r, i, None, List::Notebook);
                });
            });
        }
        camera.save("메모 메뉴", "list-actions");
    }

    #[test]
    fn menu_requires_unlock_and_confirmation_and_keeps_the_target() {
        let mut app = App::sample(chrono::Local::now().date_naive());
        app.active = 0;
        let ctx = egui::Context::default();
        let choose = |app: &mut App, act| app.list_action(&ctx, 1, None, List::Notes, act);
        app.data.notes[1].locked = true;
        choose(&mut app, Action::Purge);
        assert!(app.desktop.purge_target.is_none());
        choose(&mut app, Action::Lock);
        assert_eq!(app.desktop.lock_target.map(|t| t.0), Some(1));
        app.desktop.lock_target = None;
        app.data.notes[1].locked = false;
        app.data.notes[1].wiki = false;
        choose(&mut app, Action::Wiki);
        assert!(app.data.notes[1].wiki);
        choose(&mut app, Action::Wiki);
        assert!(!app.data.notes[1].wiki);
        choose(&mut app, Action::Alarm);
        assert_eq!(app.desktop.reminder_target, Some(1));
        app.desktop.reminder_target = None;
        choose(&mut app, Action::Schedule);
        assert!(app.desktop.schedule.is_some());
        app.desktop.schedule = None;
        choose(&mut app, Action::Purge);
        assert!(app.desktop.purge_target.is_some());
        assert!(!app.data.notes[1].purged && !app.data.notes[1].deleted);
    }

    #[test]
    fn new_sticker_and_subfolder_keep_the_exact_branch_even_when_selection_changes() {
        let mut app = App::sample(chrono::Local::now().date_naive());
        let base = Place::Project(ProjectBranch::Project(0), true);
        let make = |place, memo, move_memo| NameDialog {
            rename: None,
            place,
            project: false,
            text: "하위".into(),
            focus: false,
            memo,
            move_memo,
        };
        app.create_named_group(make(base, None, false));
        let f = app.catalog.project_folders.len() - 1;
        let branch = Place::Project(ProjectBranch::Folder(f), true);
        let id = app.create_sticker_at(branch).unwrap();
        assert!(app.sticker_seen(id));
        assert_eq!(app.data.notes[id].project, Some(0));
        assert_eq!(app.catalog.project_assignments.get(&id), Some(&f));
        app.catalog.selected = Some(1);
        app.create_named_group(make(branch, Some(id), true));
        let sub = app.catalog.project_folders.len() - 1;
        assert_eq!(app.catalog.project_folders[sub].parent, Some(f));
        assert_eq!(app.catalog.project_assignments.get(&id), Some(&sub));
        app.catalog_history(false);
        assert_eq!(app.catalog.project_assignments.get(&id), Some(&f));
        let mut new_project = make(branch, Some(id), true);
        new_project.text = "새 작업".into();
        new_project.project = true;
        app.create_named_group(new_project);
        let p = app.data.projects.len() - 1;
        assert_eq!(app.data.notes[id].project, Some(p));
        assert!(app.in_project_dock(p));
    }

    #[test]
    fn renaming_an_edge_folder_preserves_assignments_and_checks_siblings() {
        let mut app = App::sample(chrono::Local::now().date_naive());
        let i = app.new_sticker();
        let make = |text: &str, rename: Option<usize>| NameDialog {
            rename,
            place: Place::General(None),
            project: false,
            text: text.into(),
            focus: false,
            memo: Some(i),
            move_memo: rename.is_none(),
        };
        app.create_named_group(make("검토", None));
        let id = app.catalog.assignments[&i];
        app.create_named_group(make("새 이름", Some(id)));
        assert_eq!(app.catalog.assignments[&i], id);
        assert_eq!(app.catalog.folders[id].title, "새 이름");
        assert!(app.group_name_error(&make("새 이름", None)).is_some());
    }
    #[cfg(feature = "catalog-revamp")]
    #[test]
    fn completed_project_filters_do_not_change_its_journal() {
        use super::super::nav::ProjectStatus;
        let day = chrono::Local::now().date_naive();
        let mut app = App::sample(day);
        app.choose_dock_project(0, true);
        app.catalog.nav.set_status(0, ProjectStatus::Done);
        let day = app.catalog.nav.completed_projects[&0].date();
        assert_eq!(app.completed_projects_between(day, day, false).len(), 1);
        assert!(app
            .journal_markdown(day, day, false)
            .0
            .contains("## 완료한 프로젝트"));
        app.extra.hidden_projects.insert(0);
        assert!(app.completed_projects_between(day, day, false).is_empty());
        assert_eq!(app.completed_projects_between(day, day, true).len(), 1);
        app.catalog.nav.set_status(0, ProjectStatus::Hold);
        assert!(app.completed_projects_between(day, day, true).is_empty());
    }
    #[test]
    fn duplicate_names_never_move_the_selected_memo() {
        let mut app = App::sample(chrono::Local::now().date_naive());
        let i = app.new_sticker();
        let make = |text: String, project| NameDialog {
            rename: None,
            place: Place::General(None),
            project,
            text,
            focus: false,
            memo: Some(i),
            move_memo: true,
        };
        let original = app.data.notes[i].project;
        app.create_named_group(make(format!("  {} ", app.data.projects[0]), true));
        assert_eq!(app.data.notes[i].project, original);
        app.create_named_group(make("동일한 이름".into(), false));
        let count = app.catalog.folders.len();
        let target = app.catalog.assignments[&i];
        app.create_named_group(make(" 동일한 이름 ".into(), false));
        assert_eq!(app.catalog.folders.len(), count);
        assert_eq!(app.catalog.assignments[&i], target);
    }

    #[test]
    fn only_projects_created_from_the_notebook_are_added_to_it() {
        let mut app = App::sample(chrono::Local::now().date_naive());
        for notebook in [false, true] {
            let text = format!("프로젝트 {notebook}");
            let place = if notebook {
                Place::Project(ProjectBranch::Project(0), true)
            } else {
                Place::General(None)
            };
            let count = app.data.projects.len();
            app.create_named_group(NameDialog {
                rename: None,
                place,
                project: true,
                text: text.clone(),
                focus: false,
                memo: None,
                move_memo: false,
            });
            assert_eq!(app.data.projects[count], text);
            assert_eq!(app.in_project_dock(count), notebook);
        }
    }
}
