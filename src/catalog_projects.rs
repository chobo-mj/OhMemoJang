use super::*;

#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
pub(crate) struct ProjectFolder {
    pub project: usize,
    pub parent: Option<usize>,
    pub title: String,
    /// Its place stays: memos and settings know folders by their number.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
}

/// Saved with the project notebook: which branches are unfolded there.
#[derive(
    Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, serde::Deserialize, serde::Serialize,
)]
pub(crate) enum ProjectBranch {
    Project(usize),
    Folder(usize),
    Unfiled,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct ProjectLocation {
    pub project: Option<usize>,
    pub folder: Option<usize>,
}

impl ProjectLocation {
    pub(super) fn root(project: Option<usize>) -> Self {
        Self {
            project,
            folder: None,
        }
    }
}

/// What a project branch row counts.
#[cfg(feature = "catalog-revamp")]
pub(super) type BranchCount = super::revamp::Stats;
#[cfg(not(feature = "catalog-revamp"))]
pub(super) type BranchCount = (usize, usize);

/// The count of a project row: done/total, and with detailed statistics
/// the completion rate and overdue memos. An empty project shows "—".
#[cfg(feature = "catalog-revamp")]
pub(super) fn project_count_text(
    count: &super::revamp::Stats,
    progress: bool,
    details: bool,
) -> Option<String> {
    if !progress {
        return None;
    }
    if count.total == 0 {
        return Some("—".into());
    }
    let mut text = format!("{}/{}", count.done, count.total);
    if details {
        text.push_str(&format!(" · {}%", count.done * 100 / count.total));
        if count.overdue > 0 {
            text.push_str(&format!(" · 기한 초과 {}", count.overdue));
        }
    }
    Some(text)
}

/// A row of a tree of projects, with its depth.
#[derive(Clone, Copy, Debug)]
pub(crate) enum TreeRow {
    /// For a project also how many of its memos are done, and all of them.
    Branch(ProjectBranch, usize, (usize, usize)),
    Memo(usize, usize),
}

impl App {
    pub(super) fn project_branch_location(&self, branch: ProjectBranch) -> Option<ProjectLocation> {
        match branch {
            ProjectBranch::Project(id) => Some(ProjectLocation::root(Some(id))),
            ProjectBranch::Unfiled => Some(ProjectLocation::root(None)),
            ProjectBranch::Folder(id) => Some(ProjectLocation {
                project: Some(self.catalog.project_folders.get(id)?.project),
                folder: Some(id),
            }),
        }
    }

    pub(super) fn valid_project_location(&self, location: ProjectLocation) -> bool {
        self.catalog_valid_project(location.project)
            && location.folder.is_none_or(|id| {
                self.catalog
                    .project_folders
                    .get(id)
                    .is_some_and(|f| !f.deleted && Some(f.project) == location.project)
            })
    }

    pub(super) fn project_note_location(&self, id: usize) -> ProjectLocation {
        let project = self.data.notes[id].project;
        let folder = self
            .catalog
            .project_assignments
            .get(&id)
            .copied()
            .filter(|&f| {
                self.catalog
                    .project_folders
                    .get(f)
                    .is_some_and(|folder| !folder.deleted && Some(folder.project) == project)
            });
        ProjectLocation { project, folder }
    }

    pub(super) fn place_project_note(&mut self, id: usize, location: ProjectLocation) {
        self.data.notes[id].project = location.project;
        if let Some(folder) = location.folder {
            self.catalog.project_assignments.insert(id, folder);
        } else {
            self.catalog.project_assignments.remove(&id);
        }
    }

    /// Files a memo in a project (or in none) from wherever it was chosen: a
    /// sticker, `#name` in its text, the board. It leaves the folder it had
    /// inside its old project.
    pub(crate) fn assign_project(&mut self, id: usize, project: Option<usize>) {
        if self.data.notes[id].project == project {
            return;
        }
        self.place_project_note(id, ProjectLocation::root(project));
        self.take_project_color(id);
        #[cfg(feature = "catalog-revamp")]
        {
            self.revamp_stamp_membership([id]);
            if project.is_none() {
                self.revamp_settle([(id, [false, true])]);
            }
        }
    }

    /// A new, empty memo in a project or a folder of it, shown nowhere yet.
    /// It goes again if nothing is written in it.
    pub(crate) fn new_memo_in(&mut self, branch: ProjectBranch) -> Option<usize> {
        let place = self
            .project_branch_location(branch)
            .filter(|place| self.valid_project_location(*place))?;
        let id = self.blank_note();
        self.place_project_note(id, place);
        self.take_project_color(id);
        self.drafts.push(id);
        Some(id)
    }

    /// The project of this name, or a new one. Hidden and deleted projects do
    /// not count: a memo filed there could not be found again.
    pub(crate) fn project_named(&mut self, name: &str) -> Option<usize> {
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        let known = self.data.projects.iter().enumerate().find(|(p, title)| {
            title.as_str() == name
                && !self.extra.deleted_projects.contains(p)
                && !self.extra.hidden_projects.contains(p)
        });
        Some(known.map(|(p, _)| p).unwrap_or_else(|| {
            self.data.projects.push(name.to_owned());
            self.data.projects.len() - 1
        }))
    }

    pub(super) fn create_project_folder(&mut self, target: ProjectLocation) {
        if !self.valid_project_location(target) {
            return;
        }
        let Some(project) = target.project else {
            return;
        };
        let id = self.catalog.project_folders.len();
        self.catalog.project_folders.push(ProjectFolder {
            project,
            parent: target.folder,
            title: "새 폴더".into(),
            deleted: false,
        });
        self.catalog.project_expanded.insert(
            target
                .folder
                .map_or(ProjectBranch::Project(project), ProjectBranch::Folder),
        );
        self.catalog.project_branch = Some(ProjectBranch::Folder(id));
        self.rename_project_folder(id);
        self.saving.request();
    }

    pub(super) fn rename_project_folder(&mut self, id: usize) {
        self.catalog.project_folder_rename =
            Some((id, self.catalog.project_folders[id].title.clone(), true));
    }

    #[cfg(any(not(feature = "catalog-revamp"), test))]
    fn project_tree_rows(&self) -> Vec<TreeRow> {
        let done = self.catalog.project_show_completed;
        self.project_rows_for(
            |branch| self.catalog.project_expanded.contains(&branch),
            |_| true,
            |_, n| done || !n.done,
            |id| id,
        )
    }

    /// The tree of the projects that `include` takes, down to where it is
    /// `expanded`: the memos that `show` takes, by `rank`, then the folders.
    pub(crate) fn project_rows_for<K: Ord>(
        &self,
        expanded: impl Fn(ProjectBranch) -> bool,
        include: impl Fn(Option<usize>) -> bool,
        show: impl Fn(usize, &Note) -> bool,
        rank: impl Fn(usize) -> K,
    ) -> Vec<TreeRow> {
        let mut memos = HashMap::<ProjectBranch, Vec<usize>>::new();
        let mut children = HashMap::<ProjectBranch, Vec<ProjectBranch>>::new();
        let mut counts = HashMap::<ProjectBranch, (usize, usize)>::new();
        for (id, folder) in self.catalog.project_folders.iter().enumerate() {
            if folder.deleted {
                continue;
            }
            let parent = folder
                .parent
                .filter(|&p| p < id && self.catalog.project_folders[p].project == folder.project);
            let branch = parent.map_or(
                ProjectBranch::Project(folder.project),
                ProjectBranch::Folder,
            );
            children
                .entry(branch)
                .or_default()
                .push(ProjectBranch::Folder(id));
        }
        for (id, note) in self
            .data
            .notes
            .iter()
            .enumerate()
            .filter(|(id, n)| include(n.project) && self.visible(*id) && !n.purged)
        {
            let location = self.project_note_location(id);
            let root = location
                .project
                .map_or(ProjectBranch::Unfiled, ProjectBranch::Project);
            let count = counts.entry(root).or_default();
            count.0 += usize::from(note.done);
            count.1 += 1;
            if show(id, note) {
                memos
                    .entry(location.folder.map_or(root, ProjectBranch::Folder))
                    .or_default()
                    .push(id);
            }
        }
        let roots = (0..self.data.projects.len())
            .filter(|&id| self.catalog_valid_project(Some(id)) && include(Some(id)))
            .map(ProjectBranch::Project)
            .chain(include(None).then_some(ProjectBranch::Unfiled));
        let mut stack: Vec<_> = roots.map(|branch| (branch, 0)).collect();
        stack.reverse();
        let mut rows = Vec::new();
        while let Some((branch, depth)) = stack.pop() {
            rows.push(TreeRow::Branch(
                branch,
                depth,
                counts.get(&branch).copied().unwrap_or_default(),
            ));
            if expanded(branch) {
                if let Some(ids) = memos.get_mut(&branch) {
                    ids.sort_by_cached_key(|&id| rank(id));
                    rows.extend(ids.iter().map(|&id| TreeRow::Memo(id, depth + 1)));
                }
                if let Some(folders) = children.get(&branch) {
                    stack.extend(folders.iter().rev().map(|&branch| (branch, depth + 1)));
                }
            }
        }
        rows
    }

    #[cfg(not(feature = "catalog-revamp"))]
    pub(super) fn catalog_project_controls(&mut self, ui: &mut egui::Ui, legacy: bool) {
        let target = self
            .catalog
            .project_branch
            .and_then(|branch| self.project_branch_location(branch))
            .filter(|&location| self.valid_project_location(location));
        ui.horizontal_wrapped(|ui| {
            if ui.button("+ 새 메모").clicked() {
                let id = self.add_note(None);
                let location = target.unwrap_or(ProjectLocation::root(None));
                self.place_project_note(id, location);
                self.take_project_color(id);
                let root = location
                    .project
                    .map_or(ProjectBranch::Unfiled, ProjectBranch::Project);
                self.catalog.project_expanded.insert(root);
                if let Some(folder) = location.folder {
                    self.catalog
                        .project_expanded
                        .insert(ProjectBranch::Folder(folder));
                }
                self.catalog.selected = Some(id);
                self.catalog.selected_day = None;
            }
            if ui
                .add_enabled(
                    target.is_some_and(|loc| loc.project.is_some()),
                    egui::Button::new("+ 새 폴더"),
                )
                .clicked()
            {
                if let Some(target) = target {
                    self.create_project_folder(target);
                }
            }
            if ui.button("프로젝트 관리").clicked() {
                self.desktop.project_popup = true;
            }
            if legacy {
                ui.toggle_value(&mut self.catalog.project_show_completed, "완료 메모 보기");
            }
        });
    }

    #[cfg(not(feature = "catalog-revamp"))]
    pub(super) fn catalog_projects(&mut self, ui: &mut egui::Ui) {
        self.catalog_project_controls(ui, true);
        if self.catalog.selected.is_some_and(|id| {
            self.data.notes.get(id).is_none_or(|n| {
                !self.visible(id) || n.purged || (n.done && !self.catalog.project_show_completed)
            })
        }) {
            self.catalog.selected = None;
            self.catalog.selected_day = None;
        }
        let rows = self.project_tree_rows();
        self.catalog_selection_bar(
            ui,
            rows.iter()
                .filter_map(|row| match row {
                    TreeRow::Memo(id, _) => Some(*id),
                    _ => None,
                })
                .collect(),
        );

        self.catalog_project_panes(ui, |app, tree, height| {
            egui::ScrollArea::vertical()
                .id_salt("catalog_project_items")
                .max_height(height.max(0.))
                .auto_shrink([false, false])
                .show_rows(tree, 30., rows.len(), |ui, range| {
                    app.catalog_drag_scroll(ui);
                    for row in &rows[range] {
                        match *row {
                            TreeRow::Branch(branch, depth, count) => {
                                app.project_tree_branch(ui, branch, depth, count)
                            }
                            TreeRow::Memo(id, depth) => app.project_tree_memo(ui, id, depth),
                        }
                    }
                });
        });
    }

    #[cfg(not(feature = "catalog-revamp"))]
    pub(super) fn catalog_project_panes(
        &mut self,
        ui: &mut egui::Ui,
        draw_tree: impl FnOnce(&mut Self, &mut egui::Ui, f32),
    ) {
        let height = panel_height(ui);
        let full =
            egui::Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), height));
        ui.allocate_rect(full, Sense::hover());
        let gap = 12.;
        let min = (full.width() * 0.32).clamp(100., 220.);
        let max = (full.width() - gap - min).max(min);
        let stored = self.catalog.project_preview_width;
        let preview_width = if stored > 0. {
            stored
        } else {
            full.width() * 0.62
        }
        .clamp(min, max);
        let split = full.right() - preview_width;
        let handle = egui::Rect::from_min_max(
            egui::pos2(split - gap, full.top()),
            egui::pos2(split, full.bottom()),
        );
        let response = ui
            .interact(
                handle,
                ui.id().with("project_splitter"),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
            .on_hover_text("드래그해서 메모 영역 너비 조절 · 더블클릭하면 기본값");
        ui.painter().vline(
            handle.center().x,
            handle.y_range(),
            Stroke::new(
                1.0_f32,
                if response.hovered() || response.dragged() {
                    ui::accent(ui)
                } else {
                    ui::t(ui).line
                },
            ),
        );
        if response.dragged() {
            self.catalog.project_preview_width =
                (preview_width - response.drag_delta().x).clamp(min, max);
        }
        if response.double_clicked() {
            self.catalog.project_preview_width = 0.;
        }
        let tree_rect =
            egui::Rect::from_min_max(full.min, egui::pos2(handle.left(), full.bottom()));
        let memo_rect = egui::Rect::from_min_max(egui::pos2(split, full.top()), full.max);
        let tone = ui::t(ui);
        ui.painter().rect(
            tree_rect,
            6.,
            ui.visuals().faint_bg_color,
            Stroke::new(1_f32, tone.line),
            egui::StrokeKind::Inside,
        );
        let inner = tree_rect.shrink(8.);
        let header = egui::Rect::from_min_size(inner.min, Vec2::new(inner.width(), 28.));
        ui.painter().rect_filled(header, 3., tone.sidebar);
        ui.painter().text(
            header.left_center() + Vec2::new(8., 0.),
            egui::Align2::LEFT_CENTER,
            "프로젝트 구조",
            egui::TextStyle::Button.resolve(ui.style()),
            tone.ink,
        );
        let tree_content = egui::Rect::from_min_max(inner.min + Vec2::new(0., 34.), inner.max);
        let mut tree = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("project_tree")
                .max_rect(tree_content),
        );
        tree.set_clip_rect(tree_content.intersect(ui.clip_rect()));
        draw_tree(self, &mut tree, tree_content.height());
        let mut memo = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("project_preview")
                .max_rect(memo_rect),
        );
        memo.set_clip_rect(memo_rect.intersect(ui.clip_rect()));
        self.catalog_preview(&mut memo, height);
    }

    pub(super) fn project_tree_branch(
        &mut self,
        ui: &mut egui::Ui,
        branch: ProjectBranch,
        depth: usize,
        count: BranchCount,
    ) {
        #[cfg(not(feature = "catalog-revamp"))]
        let (done, total) = count;
        let Some(location) = self.project_branch_location(branch) else {
            return;
        };
        ui.push_id(branch, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(self.project_indent(ui, depth));
                if let ProjectBranch::Folder(id) = branch {
                    if self.project_tree_rename_input(ui, id) {
                        return;
                    }
                }
                let open = self.catalog.project_expanded.contains(&branch);
                #[cfg(feature = "catalog-revamp")]
                let (response, toggled) = {
                    let look = self.catalog.revamp.look.clone();
                    let details = self.catalog.nav.views[PROJECT_TAB].details;
                    let (name, text, own) = match branch {
                        ProjectBranch::Project(id) => (
                            self.data.projects[id].as_str(),
                            project_count_text(&count, look.view.progress, details),
                            self.catalog.styles.projects.get(&id),
                        ),
                        ProjectBranch::Unfiled => (
                            "미분류 메모",
                            (look.view.counts && count.count > 0).then(|| count.count.to_string()),
                            None,
                        ),
                        ProjectBranch::Folder(id) => (
                            self.catalog.project_folders[id].title.as_str(),
                            (look.view.counts && count.count > 0).then(|| {
                                if details && count.subtree != count.count {
                                    format!("{} · 하위 {}", count.count, count.subtree)
                                } else {
                                    count.count.to_string()
                                }
                            }),
                            None,
                        ),
                    };
                    let group = look.group_for(self.revamp_branch_color(branch), own);
                    let selected = self.catalog.project_branch == Some(branch)
                        && self.catalog.revamp.smart[PROJECT_TAB].is_none()
                        && self.catalog.revamp.mine[PROJECT_TAB].is_none();
                    let unfiled = branch == ProjectBranch::Unfiled;
                    let out = self.revamp_group_row_reserving(
                        ui,
                        ui.id().with("branch"),
                        selected,
                        (!self.revamp_searching()).then_some(open),
                        crate::icons::Icon::Folder,
                        name,
                        text,
                        &group,
                        if unfiled { 26. } else { 0. },
                    );
                    // Classification suggestions for the unfiled memos (M5-3).
                    if unfiled && self.revamp_suggest_icon(ui, out.0.rect) {
                        self.revamp_open_suggestions();
                    }
                    if details && count.total > 0 {
                        // Progress: a thin bar along the row's bottom edge.
                        let rect = out.0.rect;
                        let bar = egui::Rect::from_min_size(
                            egui::pos2(rect.left() + 26., rect.bottom() - 3.),
                            Vec2::new((rect.width() - 36.).max(0.), 2.),
                        );
                        let tone = ui::t(ui);
                        ui.painter().rect_filled(bar, 1., tone.line);
                        let done = bar.width() * count.done as f32 / count.total as f32;
                        ui.painter().rect_filled(
                            egui::Rect::from_min_size(bar.min, Vec2::new(done, bar.height())),
                            1.,
                            ui::accent(ui),
                        );
                    }
                    if let ProjectBranch::Project(id) = branch {
                        let status = self.catalog.nav.status(id);
                        let note = self
                            .catalog
                            .nav
                            .group_note(super::nav::NodeKey::Project(id))
                            .map(|n| n.text.clone())
                            .filter(|t| !t.trim().is_empty());
                        let mut tip = format!(
                            "{} · 상태 {} · 완료 {}/{}{}",
                            self.data.projects[id],
                            status.title(),
                            count.done,
                            count.total,
                            if count.overdue > 0 {
                                format!(" · 기한 초과 {}", count.overdue)
                            } else {
                                String::new()
                            }
                        );
                        if let Some(note) = note {
                            tip.push('\n');
                            tip.push_str(&note);
                        }
                        (out.0.on_hover_text(tip), out.1)
                    } else {
                        out
                    }
                };
                #[cfg(not(feature = "catalog-revamp"))]
                let title = match branch {
                    ProjectBranch::Project(id) => {
                        format!("{}  {done}/{total}", self.data.projects[id])
                    }
                    ProjectBranch::Unfiled => format!("미분류 메모  {done}/{total}"),
                    ProjectBranch::Folder(id) => self.catalog.project_folders[id].title.clone(),
                };
                #[cfg(not(feature = "catalog-revamp"))]
                let (response, toggled) = ui::tree_row(
                    ui,
                    ui.id().with("branch"),
                    self.catalog.project_branch == Some(branch),
                    Some(open),
                    crate::icons::Icon::Folder,
                    &title,
                    0,
                );
                if response.double_clicked() && !toggled {
                    self.rename_branch(branch);
                } else if response.clicked() {
                    // The chevron opens and closes; the name selects (and
                    // opens a closed branch in the tree with memos).
                    #[cfg(feature = "catalog-revamp")]
                    {
                        if toggled {
                            if open {
                                self.catalog.project_expanded.remove(&branch);
                            } else {
                                self.catalog.project_expanded.insert(branch);
                            }
                        } else {
                            self.catalog.project_branch = Some(branch);
                            self.catalog.revamp.smart[PROJECT_TAB] = None;
                            self.catalog.revamp.mine[PROJECT_TAB] = None;
                            if !open
                                && !self.revamp_searching()
                                && !self.catalog.revamp.three[PROJECT_TAB]
                            {
                                self.catalog.project_expanded.insert(branch);
                            }
                        }
                    }
                    #[cfg(not(feature = "catalog-revamp"))]
                    {
                        self.catalog.project_branch = Some(branch);
                        if open {
                            self.catalog.project_expanded.remove(&branch);
                        } else {
                            self.catalog.project_expanded.insert(branch);
                        }
                    }
                }
                #[cfg(feature = "catalog-revamp")]
                self.revamp_branch_hover(ui, &response, branch, open || self.revamp_searching());
                if location.project.is_some() {
                    #[cfg(feature = "catalog-revamp")]
                    let mut group_act = None;
                    let mut delete = false;
                    response.context_menu(|ui| {
                        #[cfg(feature = "catalog-revamp")]
                        {
                            if let Some(act) =
                                self.revamp_group_menu(ui, super::index::Location::Project(branch))
                            {
                                group_act = Some(act);
                            }
                            ui.separator();
                        }
                        if menu_cmd(ui, crate::icons::Icon::FolderPlus, "새 하위 폴더").clicked()
                        {
                            self.create_project_folder(location);
                            ui.close_menu();
                        }
                        if menu_cmd(ui, crate::icons::Icon::Edit, "이름 바꾸기").clicked() {
                            self.rename_branch(branch);
                            ui.close_menu();
                        }
                        ui.separator();
                        if menu_cmd(ui, crate::icons::Icon::Trash, "삭제").clicked() {
                            delete = true;
                            ui.close_menu();
                        }
                    });
                    if let Some(holder) = Holder::in_project(branch).filter(|_| delete) {
                        self.ask_delete(holder);
                    }
                    #[cfg(feature = "catalog-revamp")]
                    if let Some(act) = group_act {
                        self.revamp_group_act(
                            ui.ctx(),
                            super::index::Location::Project(branch),
                            act,
                        );
                    }
                }
                self.catalog_batch_drop(ui, response.rect, DropTarget::Project(location));
            });
        });
    }

    fn project_indent(&self, ui: &egui::Ui, depth: usize) -> f32 {
        #[cfg(feature = "catalog-revamp")]
        return self.revamp_indent(ui, depth);
        #[cfg(not(feature = "catalog-revamp"))]
        (depth as f32 * 16.).min(ui.available_width() * 0.5)
    }

    /// A folder gets its new name in its row, a project in a small dialog.
    pub(super) fn rename_branch(&mut self, branch: ProjectBranch) {
        match branch {
            ProjectBranch::Project(p) => self.ask_project_name(p),
            ProjectBranch::Folder(f) => self.rename_project_folder(f),
            ProjectBranch::Unfiled => {}
        }
    }

    fn project_tree_rename_input(&mut self, ui: &mut egui::Ui, id: usize) -> bool {
        #[cfg(feature = "catalog-revamp")]
        let height = self.catalog.revamp.look.row;
        #[cfg(not(feature = "catalog-revamp"))]
        let height = 30.;
        let Some((_, name, request_focus)) = self
            .catalog
            .project_folder_rename
            .as_mut()
            .filter(|(editing, _, _)| *editing == id)
        else {
            return false;
        };
        let field = egui::TextEdit::singleline(name)
            .vertical_align(egui::Align::Center)
            .hint_text("폴더 이름")
            .desired_width(ui.available_width())
            .min_size(Vec2::new(0., height))
            .show(ui);
        let response = field.response.clone();
        let just_opened = std::mem::take(request_focus);
        if just_opened {
            // Written over, not behind it.
            ui::select_all(ui, field, name);
        }
        let cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
        if cancel
            || (!just_opened
                && (response.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Enter))))
        {
            if !cancel && !name.trim().is_empty() {
                self.catalog.project_folders[id].title = name.trim().into();
                self.saving.request();
            }
            self.catalog.project_folder_rename = None;
        }
        true
    }

    pub(super) fn project_tree_memo(&mut self, ui: &mut egui::Ui, id: usize, depth: usize) {
        let note = &self.data.notes[id];
        let (mut done, day) = (note.done, note.date);
        let selecting = self.catalog_selecting();
        let selected = if selecting {
            self.catalog.selection.items.contains(&id)
        } else {
            self.catalog.selected == Some(id)
        };
        // A memo without a title says so instead of leaving a blank row.
        #[cfg(feature = "catalog-revamp")]
        let untitled = note.title.trim().is_empty();
        #[cfg(feature = "catalog-revamp")]
        let mut title = RichText::new(if untitled {
            "제목 없음"
        } else {
            &note.title
        });
        #[cfg(not(feature = "catalog-revamp"))]
        let mut title = RichText::new(&note.title);
        #[cfg(feature = "catalog-revamp")]
        let height = {
            let look = &self.catalog.revamp.look;
            title = title.font(look.memo.title.clone());
            if look.memo.faux_bold {
                // No bold face of this font: the strong text color instead.
                title = title.strong();
            }
            if let Some(color) = look.memo.color.filter(|_| !done && !selected) {
                title = title.color(color);
            }
            if untitled && !done && !selected {
                title = title.color(MUTED);
            }
            look.row
        };
        #[cfg(not(feature = "catalog-revamp"))]
        let height = 30.;
        if done {
            title = title.strikethrough().color(MUTED);
        } else if selected {
            title = title.color(ui::accent(ui));
        }
        let progress = project_check_progress(note);
        ui.push_id(("project_memo", id), |ui| {
            // Or a row higher than this has its check above the middle.
            ui.spacing_mut().interact_size.y = height;
            ui.horizontal(|ui| {
                ui.add_space(self.project_indent(ui, depth));
                if self
                    .catalog
                    .selection
                    .checkbox(ui, id, &self.catalog.selection_order)
                {
                    ui.memory_mut(|m| m.request_focus(catalog_list_focus()));
                }
                if ui
                    .add_enabled(!selecting, |ui: &mut egui::Ui| {
                        ui::round_check(ui, &mut done, None)
                    })
                    .on_hover_text("메모 완료 상태")
                    .changed()
                {
                    // Undoable from its toast (M5.6).
                    #[cfg(feature = "catalog-revamp")]
                    self.revamp_done_recorded(id, None, done);
                    #[cfg(not(feature = "catalog-revamp"))]
                    self.done_at(id, None, done);
                }
                let counter_width = if progress.is_some() { 48. } else { 0. };
                // Listed away from its group: where it belongs (M5.6).
                #[cfg(feature = "catalog-revamp")]
                let origin = self.catalog.revamp.row_origin.then(|| {
                    let (short, path) = self.revamp_memo_origin(id);
                    let galley =
                        ui.painter()
                            .layout_no_wrap(short, egui::FontId::proportional(11.5), MUTED);
                    (galley, path)
                });
                // In a narrow list the title comes first.
                #[cfg(feature = "catalog-revamp")]
                let origin = origin.filter(|(galley, _)| {
                    let rest = ui.available_width() - counter_width - galley.size().x;
                    rest >= super::TITLE_MIN
                });
                #[cfg(feature = "catalog-revamp")]
                let counter_width = counter_width
                    + origin
                        .as_ref()
                        .map_or(0., |(galley, _)| galley.size().x + 10.);
                // The whole row answers clicks; the title starts at its left
                // (a sized label would center a short title).
                #[cfg(feature = "catalog-revamp")]
                let r = {
                    let size = Vec2::new((ui.available_width() - counter_width).max(1.), height);
                    let (rect, r) = ui.allocate_exact_size(size, Sense::click_and_drag());
                    let text = title.text().to_owned();
                    let galley = egui::WidgetText::from(title).into_galley(
                        ui,
                        Some(egui::TextWrapMode::Truncate),
                        rect.width(),
                        egui::TextStyle::Body,
                    );
                    let elided = galley.elided;
                    if ui.is_rect_visible(rect) {
                        // Chosen as in the folder view.
                        let tone = ui::t(ui);
                        let whole = rect.with_min_x(rect.left() - 5.);
                        if selected {
                            ui.painter().rect_filled(whole, 7., tone.accent_soft);
                        } else if r.hovered() {
                            ui.painter().rect_filled(whole, 7., tone.hover);
                        }
                        ui.painter().galley(
                            egui::pos2(rect.left(), rect.center().y - galley.size().y / 2.),
                            galley,
                            ui.visuals().text_color(),
                        );
                    }
                    r.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &text)
                    });
                    if elided {
                        r.on_hover_text(text)
                    } else {
                        r
                    }
                };
                #[cfg(not(feature = "catalog-revamp"))]
                let r = ui.add_sized(
                    [(ui.available_width() - counter_width).max(1.), height],
                    egui::Label::new(title)
                        .truncate()
                        .sense(Sense::click_and_drag()),
                );
                #[cfg(not(feature = "catalog-revamp"))]
                if selected {
                    ui.painter().rect_stroke(
                        r.rect,
                        4.,
                        Stroke::new(1.0_f32, ui::t(ui).line),
                        egui::StrokeKind::Inside,
                    );
                }
                #[cfg(feature = "catalog-revamp")]
                if let Some((galley, path)) = origin {
                    let (rect, place) = ui.allocate_exact_size(
                        Vec2::new(galley.size().x + 4., height),
                        Sense::hover(),
                    );
                    ui.painter().galley(
                        egui::pos2(rect.left() + 2., rect.center().y - galley.size().y / 2.),
                        galley,
                        MUTED,
                    );
                    place.on_hover_text(format!("소속: {path}"));
                }
                if let Some((checked, total)) = progress {
                    ui.label(
                        RichText::new(format!("{checked}/{total}"))
                            .small()
                            .color(MUTED),
                    )
                    .on_hover_text("메모 안의 체크박스 진행률");
                }
                self.catalog_note_response(ui, &r, id, day, false);
                if !self.catalog_selecting() {
                    if r.clicked() {
                        let loc = self.project_note_location(id);
                        #[cfg(feature = "catalog-revamp")]
                        let loc = if self.valid_project_location(loc) {
                            loc
                        } else {
                            ProjectLocation::root(None)
                        };
                        self.catalog.project_branch = Some(
                            loc.folder.map_or(
                                loc.project
                                    .map_or(ProjectBranch::Unfiled, ProjectBranch::Project),
                                ProjectBranch::Folder,
                            ),
                        );
                    }
                    #[cfg(feature = "catalog-revamp")]
                    let mut pin = None;
                    r.context_menu(|ui| {
                        if menu_cmd(ui, crate::icons::Icon::Detach, "크게 열기").clicked() {
                            self.open_note(id);
                            ui.close_menu();
                        }
                        #[cfg(feature = "catalog-revamp")]
                        self.revamp_origin_menu(ui, id);
                        // Any folder or project, found by typing (M5.6).
                        #[cfg(feature = "catalog-revamp")]
                        if crate::icons::menu_item(
                            ui,
                            crate::icons::Icon::MoveFolder,
                            "이동… (M)",
                            None,
                        )
                        .clicked()
                        {
                            self.revamp_open_picker(vec![id]);
                            ui.close_menu();
                        }
                        #[cfg(feature = "catalog-revamp")]
                        {
                            let loc = self.project_note_location(id);
                            let branch = loc
                                .folder
                                .map_or(loc.project.map(ProjectBranch::Project), |f| {
                                    Some(ProjectBranch::Folder(f))
                                });
                            if let Some(branch) =
                                branch.filter(|_| self.valid_project_location(loc))
                            {
                                let key = super::nav::NodeKey::of_branch(branch);
                                let pinned =
                                    self.catalog.nav.group_note(key).and_then(|n| n.pinned)
                                        == Some(id);
                                if crate::icons::menu_item(
                                    ui,
                                    crate::icons::Icon::Pin,
                                    if pinned {
                                        "대표 메모 해제"
                                    } else {
                                        "대표 메모로 지정"
                                    },
                                    Some(pinned),
                                )
                                .clicked()
                                {
                                    pin = Some(super::index::Location::Project(branch));
                                    ui.close_menu();
                                }
                                if menu_cmd(ui, crate::icons::Icon::Unlink, "프로젝트 분류 해제")
                                    .on_hover_text(
                                        "프로젝트에서만 빼고 미분류로 옮겨요 (실행 취소 가능)",
                                    )
                                    .clicked()
                                {
                                    self.catalog_batch_action(vec![id], BatchAction::Project(None));
                                    ui.close_menu();
                                }
                            }
                        }
                        if menu_cmd(ui, crate::icons::Icon::Trash, "휴지통으로 이동").clicked()
                        {
                            self.catalog_batch_action(vec![id], BatchAction::Trash);
                            ui.close_menu();
                        }
                    });
                    #[cfg(feature = "catalog-revamp")]
                    if let Some(node) = pin {
                        self.revamp_toggle_pin(node, id);
                    }
                }
            });
        });
    }

    /// Memos dragged over a closed project branch for half a second open it.
    #[cfg(feature = "catalog-revamp")]
    fn revamp_branch_hover(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        branch: ProjectBranch,
        open: bool,
    ) {
        let over = matches!(&self.catalog.dragging, Some((FolderDrag::Notes(_), origin))
            if ui.input(|i| i.pointer.hover_pos().is_some_and(|pos| origin.distance(pos) >= 4.
                && response.rect.intersect(ui.clip_rect()).contains(pos))));
        if over && !open {
            let now = ui.input(|i| i.time);
            match self.catalog.revamp.hover_branch {
                Some((hovered, since)) if hovered == branch && now - since >= 0.5 => {
                    self.catalog.project_expanded.insert(branch);
                    self.catalog.revamp.hover_branch = None;
                    ui.ctx().request_repaint();
                }
                Some((hovered, _)) if hovered == branch => {}
                _ => {
                    self.catalog.revamp.hover_branch = Some((branch, now));
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(500));
                }
            }
        } else if self
            .catalog
            .revamp
            .hover_branch
            .is_some_and(|(hovered, _)| hovered == branch)
        {
            self.catalog.revamp.hover_branch = None;
        }
    }
}

/// How many of the boxes in a memo's text are ticked, and all of them.
pub(crate) fn project_check_progress(note: &Note) -> Option<(usize, usize)> {
    if note.locked {
        return None;
    }
    let (checked, total) = std::iter::once(note.body.as_str())
        .chain(
            note.document
                .tabs
                .iter()
                .skip(1)
                .map(|tab| tab.body.as_str()),
        )
        .filter_map(crate::model::check_progress)
        .fold((0, 0), |(checked, total), (d, n)| (checked + d, total + n));
    (total > 0).then_some((checked, total))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        App::sample(NaiveDate::from_ymd_opt(2026, 11, 24).unwrap())
    }

    #[test]
    fn project_tree_reveals_nested_memos_and_hides_completed_until_enabled() {
        let mut a = app();
        let root = ProjectBranch::Project(0);
        let loc = ProjectLocation::root(Some(0));
        a.place_project_note(0, loc);
        a.create_project_folder(loc);
        assert!(a.catalog.project_expanded.contains(&root));
        let folder = a.project_branch_location(ProjectBranch::Folder(0)).unwrap();
        a.create_project_folder(folder);
        let child = a.project_branch_location(ProjectBranch::Folder(1)).unwrap();
        a.catalog.project_folders[1].title = "하위 업무".into();
        a.catalog.project_expanded.insert(ProjectBranch::Folder(1));
        a.place_project_note(1, child);
        a.data.notes[0].done = true;
        a.data.notes[1].done = false;
        let visible = a.project_tree_rows();
        assert!(visible.iter().any(|row| matches!(row, TreeRow::Memo(1, 3))));
        assert!(!visible.iter().any(|row| matches!(row, TreeRow::Memo(0, _))));
        a.catalog.project_show_completed = true;
        assert!(a
            .project_tree_rows()
            .iter()
            .any(|row| matches!(row, TreeRow::Memo(0, 1))));
        a.catalog.project_expanded.remove(&ProjectBranch::Folder(0));
        assert!(!a
            .project_tree_rows()
            .iter()
            .any(|row| matches!(row, TreeRow::Memo(1, _))));
    }

    #[test]
    fn project_folders_roundtrip_and_batch_undo_restores_previous_folder() {
        let mut a = app();
        let root = ProjectLocation::root(Some(0));
        a.create_project_folder(root);
        let loc = a.project_branch_location(ProjectBranch::Folder(0)).unwrap();
        a.place_project_note(0, loc);
        a.catalog_move_to_project(&[0], root);
        assert_eq!(a.project_note_location(0), root);
        a.catalog_history(false);
        assert_eq!(a.project_note_location(0), loc);
        let generic_folder = a.catalog.create_folder();
        a.catalog.assign_notes(&[0], Some(generic_folder));
        let path = std::env::temp_dir().join("ohmemojang-project-folders-record");
        let persisted = a.snapshot(&path);
        let mut restored = app();
        restored.restore(&persisted);
        assert_eq!(restored.project_note_location(0), loc);
        assert_eq!(restored.catalog.assignments.get(&0), Some(&generic_folder));
        assert_eq!(restored.catalog.project_folders, a.catalog.project_folders);
    }

    #[test]
    fn checklist_totals_include_active_body_tabs_and_respect_locked_memos() {
        let mut note = Note::new("체크 메모", None, 0);
        note.body = "☑ 검토\n☐ 대기".into();
        note.document.add_tab();
        note.document.tabs[1].body = "☑ 제출".into();
        assert_eq!(project_check_progress(&note), Some((2, 3)));
        note.locked = true;
        assert_eq!(project_check_progress(&note), None);
    }
}
