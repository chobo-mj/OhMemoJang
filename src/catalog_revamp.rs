use super::index::{Age, Bucket, Index, IndexCache, Location, Members};
use super::*;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum GroupKey {
    Status(Location, Bucket),
    Date(Location, Age),
}

#[derive(Default)]
pub(super) struct Options {
    // Date groups are optional; the default is a recent-first active inbox.
    pub(super) dates: bool,
    pub(super) oldest: bool,
    pub(super) completed: bool,
    pub(super) wiki: bool,
    open_status: HashSet<GroupKey>,
    closed_status: HashSet<GroupKey>,
    closed_dates: HashSet<GroupKey>,
}

impl Options {
    fn open(&self, key: GroupKey) -> bool {
        match key {
            GroupKey::Status(_, bucket) => {
                let all = match bucket {
                    Bucket::Completed => self.completed,
                    Bucket::Wiki => self.wiki,
                    Bucket::Active => false,
                };
                self.open_status.contains(&key) || (all && !self.closed_status.contains(&key))
            }
            GroupKey::Date(..) => !self.closed_dates.contains(&key),
        }
    }

    fn toggle(&mut self, key: GroupKey) {
        let open = self.open(key);
        match key {
            GroupKey::Status(..) => {
                if open {
                    self.open_status.remove(&key);
                    self.closed_status.insert(key);
                } else {
                    self.closed_status.remove(&key);
                    self.open_status.insert(key);
                }
            }
            GroupKey::Date(..) => {
                if open {
                    self.closed_dates.insert(key);
                } else {
                    self.closed_dates.remove(&key);
                }
            }
        }
    }

    pub(super) fn toggle_all(&mut self, bucket: Bucket) {
        let value = match bucket {
            Bucket::Completed => &mut self.completed,
            Bucket::Wiki => &mut self.wiki,
            Bucket::Active => return,
        };
        *value = !*value;
        self.open_status
            .retain(|key| !matches!(key, GroupKey::Status(_, b) if *b == bucket));
        self.closed_status
            .retain(|key| !matches!(key, GroupKey::Status(_, b) if *b == bucket));
    }
}

#[derive(Clone, Copy, Debug)]
enum Row {
    Branch(Location, usize, (usize, usize)),
    Group(GroupKey, usize, usize),
    Memo(usize, usize),
    Empty(usize),
    RootDrop,
}

#[derive(Default)]
struct Projection {
    rows: Vec<Row>,
    order: Vec<usize>,
    inbox_start: usize,
    /// Folder view: which general folders are hidden, and how many.
    hidden_mask: Vec<bool>,
    hidden_count: usize,
}

impl Projection {
    fn memos(&mut self, ids: &[usize], depth: usize) {
        self.rows.extend(ids.iter().map(|&id| Row::Memo(id, depth)));
        self.order.extend_from_slice(ids);
    }

    fn subgroup(&mut self, options: &Options, key: GroupKey, ids: &[usize], depth: usize) {
        if ids.is_empty() {
            return;
        }
        self.rows.push(Row::Group(key, depth, ids.len()));
        if options.open(key) {
            self.memos(ids, depth + 1);
        }
    }

    fn build(
        app: &App,
        index: &Index,
        options: &Options,
        folder_unfiled_open: bool,
        hidden_folders: &BTreeSet<usize>,
        today: NaiveDate,
    ) -> Self {
        let folder_view = app.catalog.tab == FOLDER_TAB;
        let roots = if folder_view {
            &index.folder_roots
        } else {
            &index.project_roots
        };
        let mut stack: Vec<_> = roots.iter().rev().map(|&node| (node, 0)).collect();
        let empty = Members::default();
        let mut projection = Self::default();
        if folder_view {
            projection.rows.push(Row::RootDrop);
            projection.hidden_mask = index.topology.effective(hidden_folders);
            projection.hidden_count = projection.hidden_mask.iter().filter(|&&h| h).count();
        }
        while let Some((node, depth)) = stack.pop() {
            if matches!(node, Location::Folder(Some(id)) if hidden_folders.contains(&id)) {
                // Hidden membership is still a real membership. The subtree is
                // skipped only here, leaving both the index and the other axis intact.
                continue;
            }
            let members = index.groups.get(&node).unwrap_or(&empty);
            let counts = match node {
                Location::Project(ProjectBranch::Project(id)) => {
                    index.project_counts.get(&id).copied().unwrap_or_default()
                }
                _ => (0, members.active.len()),
            };
            if node == Location::Folder(None) {
                projection.inbox_start = projection.rows.len();
            }
            projection.rows.push(Row::Branch(node, depth, counts));
            let open = match node {
                Location::Folder(Some(id)) => app.catalog.folders[id].open,
                Location::Folder(None) => folder_unfiled_open,
                Location::Project(branch) => app.catalog.project_expanded.contains(&branch),
            };
            if open {
                if node.unfiled() {
                    let mut ids = members.active.clone();
                    if !folder_view || !app.catalog.folder_manual {
                        ids.sort_by(|&a, &b| {
                            let a_date = app.data.notes[a].created;
                            let b_date = app.data.notes[b].created;
                            (if options.oldest {
                                a_date.cmp(&b_date)
                            } else {
                                b_date.cmp(&a_date)
                            })
                            .then(a.cmp(&b))
                        });
                    }
                    if ids.is_empty() {
                        projection.rows.push(Row::Empty(depth + 1));
                    } else if options.dates {
                        let mut ages = [Age::Today, Age::Week, Age::Month, Age::Older, Age::Future];
                        if options.oldest {
                            ages[..4].reverse();
                        }
                        for age in ages {
                            let group: Vec<_> = ids
                                .iter()
                                .copied()
                                .filter(|&id| {
                                    Age::of(app.data.notes[id].created.date(), today) == age
                                })
                                .collect();
                            projection.subgroup(
                                options,
                                GroupKey::Date(node, age),
                                &group,
                                depth + 1,
                            );
                        }
                    } else {
                        projection.memos(&ids, depth + 1);
                    }
                } else {
                    projection.memos(&members.active, depth + 1);
                }
            }
            // Unfiled status sections are independent of the active inbox.
            if open || node.unfiled() {
                for bucket in [Bucket::Completed, Bucket::Wiki] {
                    projection.subgroup(
                        options,
                        GroupKey::Status(node, bucket),
                        members.ids(bucket),
                        depth + usize::from(!node.unfiled()),
                    );
                }
            }
            if open {
                if let Some(children) = index.children.get(&node) {
                    stack.extend(children.iter().rev().map(|&child| (child, depth + 1)));
                }
            }
        }
        projection
    }
}

pub(super) struct ViewState {
    index: IndexCache,
    options: [Options; 2],
    folder_unfiled_open: bool,
    project_initialized: bool,
    projection: Option<(u64, Rc<Projection>)>,
    /// The hidden-folder dialog while it is open (folder view only).
    pub(super) hidden_dialog: Option<super::hidden::Dialog>,
    /// This frame's fonts, density and color display of the current view.
    pub(super) look: Rc<super::render::Look>,
    /// Inherited folder colors by folder ID, keyed by index epoch and style
    /// revision.
    pub(super) folder_colors: Option<(u64, Rc<Vec<Option<super::style::Rgb>>>)>,
    pub(super) style_dialog: Option<super::appearance::StyleDialog>,
    pub(super) color_apply: Option<super::appearance::ColorApply>,
    /// The view the settings page edits (`PROJECT_TAB` or `FOLDER_TAB`).
    pub(super) settings_view: usize,
    /// While the project or folder view is being drawn (its preview then
    /// shows icon actions; the agenda's preview keeps text).
    pub(super) drawing: bool,
    #[cfg(test)]
    pub(super) hidden_button: Option<egui::Rect>,
}

impl ViewState {
    pub(super) fn options_of(&self, tab: usize) -> &Options {
        &self.options[tab.min(1)]
    }

    pub(super) fn options_of_mut(&mut self, tab: usize) -> &mut Options {
        &mut self.options[tab.min(1)]
    }

    pub(super) fn index_epoch(&self) -> u64 {
        self.index.epoch
    }
}

impl Default for ViewState {
    fn default() -> Self {
        Self {
            index: IndexCache::default(),
            options: Default::default(),
            folder_unfiled_open: true,
            project_initialized: false,
            projection: None,
            hidden_dialog: None,
            look: Rc::default(),
            folder_colors: None,
            style_dialog: None,
            color_apply: None,
            settings_view: FOLDER_TAB,
            drawing: false,
            #[cfg(test)]
            hidden_button: None,
        }
    }
}

impl App {
    #[cfg(test)]
    pub(super) fn expand_revamp_wiki(&mut self) {
        self.catalog.revamp.options[self.catalog.tab].wiki = true;
    }

    /// What the current tab shows: general folder rows, memos in display
    /// order, the hidden folder count, and the index. Prunes the selection
    /// as a frame would.
    #[cfg(test)]
    pub(super) fn revamp_shown(
        &mut self,
        today: NaiveDate,
    ) -> (Vec<usize>, Vec<usize>, usize, Rc<Index>) {
        let (index, projection) = self.revamp_projection(today);
        self.revamp_retain_visible(&projection);
        let folders = projection
            .rows
            .iter()
            .filter_map(|row| match *row {
                Row::Branch(Location::Folder(Some(id)), ..) => Some(id),
                _ => None,
            })
            .collect();
        (
            folders,
            projection.order.clone(),
            projection.hidden_count,
            index,
        )
    }

    pub(super) fn clear_revamp_transients(&mut self) {
        self.catalog.revamp = ViewState::default();
        self.catalog.selected = None;
        self.catalog.selected_day = None;
        self.catalog.folder_selected = None;
        self.catalog.rename = None;
        self.catalog.rename_focus = false;
        self.catalog.find_selection = None;
        self.catalog.results_open = false;
        self.catalog.results.clear();
        self.catalog.results_selected.clear();
        self.catalog.selection_order.clear();
        self.catalog.drag_sources.clear();
        self.catalog.drag_targets.clear();
        self.catalog.batch_targets.clear();
        self.catalog.hover_folder = None;
        self.catalog.folder_drop_list = false;
    }

    fn revamp_projection(&mut self, today: NaiveDate) -> (Rc<Index>, Rc<Projection>) {
        let mut state = std::mem::take(&mut self.catalog.revamp);
        let old_epoch = state.index.epoch;
        let index = state.index.get(self);
        if old_epoch != state.index.epoch {
            self.catalog.dragging = None;
            self.catalog.hover_folder = None;
        }
        let options = &state.options[self.catalog.tab];
        // HashSets contain typed keys but iteration order is unspecified. Sort
        // their fingerprints so an unchanged set has a stable cache key.
        let set_key = |set: &HashSet<GroupKey>| {
            let mut keys: Vec<_> = set.iter().map(crate::lists::key).collect();
            keys.sort_unstable();
            keys
        };
        let key = crate::lists::key((
            state.index.epoch,
            self.catalog.tab,
            today,
            state.folder_unfiled_open,
            self.catalog
                .folders
                .iter()
                .map(|f| f.open)
                .collect::<Vec<_>>(),
            {
                let mut keys: Vec<_> = self
                    .catalog
                    .project_expanded
                    .iter()
                    .map(crate::lists::key)
                    .collect();
                keys.sort_unstable();
                keys
            },
            (
                options.dates,
                options.oldest,
                options.completed,
                options.wiki,
            ),
            set_key(&options.open_status),
            set_key(&options.closed_status),
            set_key(&options.closed_dates),
            // Ordered set: an unchanged set has the same key.
            &self.catalog.hidden_folders,
        ));
        let projection =
            if let Some((_, projection)) = state.projection.as_ref().filter(|(k, _)| *k == key) {
                projection.clone()
            } else {
                let projection = Rc::new(Projection::build(
                    self,
                    &index,
                    options,
                    state.folder_unfiled_open,
                    &self.catalog.hidden_folders,
                    today,
                ));
                state.projection = Some((key, projection.clone()));
                projection
            };
        self.catalog.revamp = state;
        (index, projection)
    }

    fn revamp_retain_visible(&mut self, projection: &Projection) {
        if self
            .catalog
            .selected
            .is_some_and(|id| !projection.order.contains(&id))
        {
            self.catalog.selected = None;
            self.catalog.selected_day = None;
            self.catalog.find_selection = None;
        }
        if self.catalog.selection_order != projection.order {
            self.catalog.selection.retain_visible(&projection.order);
            if let Some((FolderDrag::Notes(ids), _)) = &self.catalog.dragging {
                let visible: HashSet<_> = projection.order.iter().copied().collect();
                if ids.iter().any(|id| !visible.contains(id)) {
                    self.catalog.dragging = None;
                    self.catalog.hover_folder = None;
                }
            }
        }
    }

    pub(super) fn catalog_revamp_ui(&mut self, ui: &mut egui::Ui) {
        self.catalog.revamp.drawing = true;
        self.catalog_revamp_view(ui);
        self.catalog.revamp.drawing = false;
    }

    fn catalog_revamp_view(&mut self, ui: &mut egui::Ui) {
        // Results from the all-memos search belong to its own view.
        self.catalog.results_open = false;
        let folder_view = self.catalog.tab == FOLDER_TAB;
        self.catalog.revamp.look = Rc::new(self.revamp_resolve_look(ui, self.catalog.tab));
        if folder_view {
            if self.catalog.folder_selected.is_some_and(|id| {
                self.catalog
                    .folders
                    .get(id)
                    .is_none_or(|folder| folder.deleted)
            }) {
                self.catalog.folder_selected = None;
                self.catalog.rename = None;
            }
        } else {
            // The dialog belongs to the folder view.
            self.catalog.revamp.hidden_dialog = None;
            if !self.catalog.revamp.project_initialized {
                self.catalog.project_expanded.insert(ProjectBranch::Unfiled);
                self.catalog.revamp.project_initialized = true;
            }
            if self.catalog.project_branch.is_some_and(|branch| {
                self.project_branch_location(branch)
                    .is_none_or(|loc| !self.valid_project_location(loc))
            }) {
                self.catalog.project_branch = None;
                self.catalog.project_folder_rename = None;
            }
        }
        let options = self.catalog.revamp.options_of(self.catalog.tab);
        let old_options = (
            options.dates,
            options.oldest,
            options.completed,
            options.wiki,
        );
        let previous_folder = self.catalog.folder_selected;
        self.revamp_toolbar(ui);
        if previous_folder != self.catalog.folder_selected {
            self.catalog.selection.clear();
        }
        let options = self.catalog.revamp.options_of(self.catalog.tab);
        if old_options
            != (
                options.dates,
                options.oldest,
                options.completed,
                options.wiki,
            )
        {
            self.catalog.dragging = None;
        }
        let today = Local::now().date_naive();
        let (index, projection) = self.revamp_projection(today);
        if folder_view {
            // A folder hidden by an undo, a restore or another window.
            let hidden = |f: usize| projection.hidden_mask.get(f) == Some(&true);
            if self.catalog.folder_selected.is_some_and(hidden)
                || self.catalog.rename.is_some_and(hidden)
            {
                self.revamp_visibility_changed();
            }
        }
        self.revamp_retain_visible(&projection);
        self.revamp_refresh_folder_colors(&index);
        self.catalog_selection_bar_with(ui, projection.order.clone(), false);
        let preview_fields = self.catalog.selected.and_then(|id| {
            self.data
                .notes
                .get(id)
                .map(|n| (id, n.project, index::bucket(n)))
        });
        if index.invalid_references > 0 {
            ui::hint(
                ui,
                format!(
                    "유효하지 않은 분류 참조 {}건 · 화면에 임시 위치로 표시",
                    index.invalid_references
                ),
            );
        }
        if folder_view {
            let height = panel_height(ui);
            ui.columns(2, |cols| {
                // Keep the existing independent folder and inbox scroll areas.
                // A large expanded folder tree cannot push the inbox offscreen.
                let left_top = cols[0].cursor().min.y;
                let (folders, inbox) = projection.rows.split_at(projection.inbox_start);
                let live = self.catalog.folders.iter().filter(|f| !f.deleted).count();
                self.revamp_folder_heading(
                    &mut cols[0],
                    live.saturating_sub(projection.hidden_count),
                    projection.hidden_count,
                );
                self.revamp_tree(
                    &mut cols[0],
                    (height * 0.42 - 36.).max(70.),
                    "folders",
                    folders,
                );
                cols[0].separator();
                let remaining = height - (cols[0].cursor().min.y - left_top);
                self.revamp_tree(&mut cols[0], remaining.max(70.), "inbox", inbox);
                self.catalog_preview(&mut cols[1], height);
            });
        } else {
            self.catalog_project_panes(ui, |app, tree, height| {
                app.revamp_tree(tree, height, "projects", &projection.rows);
            });
        }
        if folder_view {
            self.revamp_hidden_dialog(ui.ctx(), &index);
        }
        self.revamp_style_dialogs(ui.ctx());
        // Refresh after input, including mutations made by the preview or a
        // row context menu, before the shared drag handler consumes a release.
        let preview_changed = preview_fields.is_some_and(|(id, project, bucket)| {
            self.data
                .notes
                .get(id)
                .is_none_or(|note| note.project != project || index::bucket(note) != bucket)
        });
        if preview_changed || ui.input(|input| !input.events.is_empty()) {
            let (_, current) = self.revamp_projection(today);
            if !Rc::ptr_eq(&projection, &current) {
                self.revamp_retain_visible(&current);
                self.catalog.selection_order = current.order.clone();
                self.catalog.drag_sources.clear();
                self.catalog.drag_targets.clear();
                self.catalog.batch_targets.clear();
                ui.ctx().request_repaint();
            }
        }
    }

    fn revamp_tree(&mut self, ui: &mut egui::Ui, height: f32, id: &str, rows: &[Row]) {
        let look = self.catalog.revamp.look.clone();
        let row_height = look.row;
        ui.scope(|ui| {
            // show_rows steps by row height plus item spacing: the gap.
            ui.spacing_mut().item_spacing.y = look.gap;
            egui::ScrollArea::vertical()
                .id_salt(("catalog_revamp_tree", id))
                .max_height(height.max(0.))
                .auto_shrink([false, false])
                .show_rows(ui, row_height, rows.len(), |ui, range| {
                    self.catalog_drag_scroll(ui);
                    let first = range.start;
                    for (at, row) in rows[range].iter().enumerate() {
                        let response = ui.allocate_ui_with_layout(
                            Vec2::new(ui.available_width(), row_height),
                            egui::Layout::top_down(egui::Align::LEFT),
                            |ui| {
                                ui.set_height(row_height);
                                self.revamp_row(ui, *row, row_height)
                            },
                        );
                        if look.view.dividers
                            && first + at > 0
                            && matches!(row, Row::Branch(_, 0, _))
                        {
                            let y = response.response.rect.top() - look.gap / 2.;
                            ui.painter().hline(
                                response.response.rect.x_range(),
                                y,
                                Stroke::new(1.0_f32, ui::t(ui).line),
                            );
                        }
                    }
                });
        });
    }

    /// Depth indentation, never more than half the row.
    pub(super) fn revamp_indent(&self, ui: &egui::Ui, depth: usize) -> f32 {
        (depth as f32 * self.catalog.revamp.look.indent).min(ui.available_width() * 0.5)
    }

    fn revamp_row(&mut self, ui: &mut egui::Ui, row: Row, height: f32) {
        match row {
            Row::Branch(Location::Project(branch), depth, count) => {
                self.project_tree_branch(ui, branch, depth, count);
            }
            Row::Memo(id, depth) if self.catalog.tab == PROJECT_TAB => {
                self.project_tree_memo(ui, id, depth);
            }
            Row::Branch(Location::Folder(Some(id)), depth, (_, count)) => {
                if !self.catalog.folders[id].deleted {
                    ui.push_id(("folder", id), |ui| {
                        ui.horizontal(|ui| {
                            ui.add_space(self.revamp_indent(ui, depth));
                            self.catalog_folder_header(ui, id, count);
                        });
                    });
                }
            }
            Row::Branch(Location::Folder(None), _, (_, count)) => {
                let look = self.catalog.revamp.look.clone();
                let (r, _) = self.revamp_group_row(
                    ui,
                    ui.id().with("unfiled"),
                    false,
                    Some(self.catalog.revamp.folder_unfiled_open),
                    icons::Icon::Notes,
                    "미분류 메모",
                    (look.view.counts && count > 0).then(|| count.to_string()),
                    &look.group,
                );
                if r.clicked() {
                    self.catalog.revamp.folder_unfiled_open =
                        !self.catalog.revamp.folder_unfiled_open;
                    self.catalog.folder_selected = None;
                }
                self.catalog_folder_drop(ui, &r, None);
            }
            Row::Group(key, depth, count) => {
                let (title, icon) = match key {
                    GroupKey::Status(node, Bucket::Completed) => (
                        if node.unfiled() {
                            "완료 (분류 없음)"
                        } else {
                            "완료"
                        },
                        icons::Icon::Check,
                    ),
                    GroupKey::Status(node, Bucket::Wiki) => (
                        if node.unfiled() {
                            "위키 (분류 없음)"
                        } else {
                            "위키"
                        },
                        icons::Icon::Book,
                    ),
                    GroupKey::Date(_, age) => (age.title(), icons::Icon::Calendar),
                    _ => return,
                };
                let look = self.catalog.revamp.look.clone();
                let open = self.catalog.revamp.options[self.catalog.tab].open(key);
                let clicked = ui
                    .horizontal(|ui| {
                        ui.add_space(self.revamp_indent(ui, depth));
                        let (r, _) = self.revamp_group_row(
                            ui,
                            ui.id().with(key),
                            false,
                            Some(open),
                            icon,
                            title,
                            (look.view.counts && count > 0).then(|| count.to_string()),
                            &look.group,
                        );
                        r.clicked()
                    })
                    .inner;
                if clicked {
                    self.catalog.revamp.options[self.catalog.tab].toggle(key);
                }
            }
            Row::Memo(id, depth) => {
                ui.push_id(("memo", id), |ui| {
                    ui.horizontal(|ui| {
                        ui.add_space(self.revamp_indent(ui, depth));
                        self.catalog_folder_note(ui, id);
                    });
                });
            }
            Row::Empty(depth) => {
                ui.horizontal(|ui| {
                    ui.add_space(self.revamp_indent(ui, depth));
                    ui.label("분류할 메모가 없습니다");
                });
            }
            Row::RootDrop => {
                let r = ui.add_sized(
                    [ui.available_width(), height],
                    egui::Label::new("여기로 끌면 최상위 폴더가 됩니다").sense(Sense::hover()),
                );
                self.catalog_folder_drop(ui, &r, None);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 20).unwrap()
    }

    fn app(count: usize) -> App {
        let mut app = App::sample(today());
        app.data.notes = (0..count)
            .map(|id| {
                let mut note = Note::new(&format!("note {id}"), Some(today()), id);
                note.created = today().and_hms_opt(12, 0, 0).unwrap();
                note
            })
            .collect::<Vec<_>>()
            .into();
        app.catalog.tab = FOLDER_TAB;
        app
    }

    fn inbox() -> Location {
        Location::Folder(None)
    }

    fn ids(app: &mut App, node: Location, state: Bucket) -> Vec<usize> {
        app.revamp_projection(today())
            .0
            .groups
            .get(&node)
            .map(|group| group.ids(state).to_vec())
            .unwrap_or_default()
    }

    #[test]
    fn c01_c04_completion_and_wiki_move_between_exclusive_groups() {
        let mut app = app(2);
        assert_eq!(ids(&mut app, inbox(), Bucket::Active), [0, 1]);
        app.done_at(0, None, true);
        assert_eq!(ids(&mut app, inbox(), Bucket::Active), [1]);
        assert_eq!(ids(&mut app, inbox(), Bucket::Completed), [0]);
        let (_, projection) = app.revamp_projection(today());
        assert!(!projection.order.contains(&0));
        app.catalog.selected = Some(0);
        app.catalog.selected_day = Some(today());
        app.catalog.selection.active = true;
        app.catalog.selection.items.insert(0);
        app.catalog.dragging = Some((FolderDrag::Notes(vec![0]), egui::Pos2::ZERO));
        app.revamp_retain_visible(&projection);
        assert!(app.catalog.selected.is_none());
        assert!(app.catalog.selected_day.is_none());
        assert!(app.catalog.selection.items.is_empty());
        assert!(app.catalog.dragging.is_none());

        app.done_at(0, None, false);
        assert_eq!(ids(&mut app, inbox(), Bucket::Active), [0, 1]);
        app.data.notes[0].wiki = true;
        assert_eq!(ids(&mut app, inbox(), Bucket::Wiki), [0]);
        app.done_at(0, None, true);
        assert!(ids(&mut app, inbox(), Bucket::Completed).is_empty());
        app.data.notes[0].project = Some(0);
        let index = app.revamp_projection(today()).0;
        assert!(!index.project_counts.contains_key(&0));
        app.unwiki_note(0);
        assert_eq!(ids(&mut app, inbox(), Bucket::Completed), [0]);
        app.done_at(0, None, false);
        assert_eq!(ids(&mut app, inbox(), Bucket::Active), [0, 1]);
    }

    #[test]
    fn c05_c06_independent_namespaces_and_hidden_projection() {
        let mut app = app(3);
        let f = app.catalog.create_folder();
        app.catalog.rename = None;
        app.catalog.project_folders.push(ProjectFolder {
            project: 0,
            parent: None,
            title: "project folder".into(),
        });
        app.data.notes[0].project = Some(0);
        app.catalog.assign_notes(&[1, 2], Some(f));
        app.data.notes[2].project = Some(0);
        app.data.notes[2].wiki = true;
        app.data.notes[2].folder = Some(f);
        app.catalog.project_assignments.insert(2, 0);
        let p_inbox = Location::Project(ProjectBranch::Unfiled);
        assert_eq!(ids(&mut app, inbox(), Bucket::Active), [0]);
        assert_eq!(ids(&mut app, p_inbox, Bucket::Active), [1]);
        assert_eq!(ids(&mut app, Location::Folder(Some(f)), Bucket::Wiki), [2]);
        assert_eq!(
            ids(
                &mut app,
                Location::Project(ProjectBranch::Folder(0)),
                Bucket::Wiki
            ),
            [2]
        );
        let before = app.snapshot(&std::env::temp_dir());
        let index = app.revamp_projection(today()).0;
        let hidden = Projection::build(
            &app,
            &index,
            &Options::default(),
            true,
            &BTreeSet::from([f]),
            today(),
        );
        assert_eq!(hidden.order, [0]);
        assert_eq!(app.data.notes[2].folder, Some(f));
        assert!(before == app.snapshot(&std::env::temp_dir()));

        app.catalog_batch_action(vec![1], BatchAction::Folder(None));
        assert_eq!(ids(&mut app, inbox(), Bucket::Active), [0, 1]);
        assert_eq!(ids(&mut app, p_inbox, Bucket::Active), [1]);
    }

    #[test]
    fn c07_partial_completion_uses_whole_note_state() {
        let mut app = app(1);
        app.data.notes[0].duration = 3;
        let first = today();
        let now = first.and_hms_opt(13, 0, 0).unwrap();
        app.complete_span(0, first, true, false, now);
        assert!(app.data.notes[0].done_on(Some(first)));
        assert_eq!(ids(&mut app, inbox(), Bucket::Active), [0]);
        app.complete_span(0, first, true, true, now);
        assert_eq!(ids(&mut app, inbox(), Bucket::Completed), [0]);
        app.complete_span(0, first, false, false, now);
        assert_eq!(ids(&mut app, inbox(), Bucket::Active), [0]);
    }

    #[test]
    fn c08_trash_restore_and_purge_keep_exclusive_classification() {
        let mut app = app(3);
        app.data.notes[1].done = true;
        app.data.notes[2].wiki = true;
        for (id, state) in [Bucket::Active, Bucket::Completed, Bucket::Wiki]
            .into_iter()
            .enumerate()
        {
            app.trash_note(id);
            assert!(ids(&mut app, inbox(), state).is_empty());
            app.restore_note(id);
            assert_eq!(ids(&mut app, inbox(), state), [id]);
            app.trash_note(id);
            app.purge_note(id);
            assert!(ids(&mut app, inbox(), state).is_empty());
        }
    }

    #[test]
    fn c09_invalid_references_and_cycles_are_read_only_fallbacks() {
        let mut app = app(6);
        let a = app.catalog.create_folder();
        let b = app.catalog.create_folder();
        app.catalog.rename = None;
        app.catalog.folders[a].parent = Some(b);
        app.catalog.folders[b].parent = Some(a);
        app.catalog.assignments.extend([(0, a), (1, b), (2, 200)]);
        app.data.notes[2].project = Some(200);
        app.data.notes[3].project = Some(0);
        app.extra.hidden_projects.insert(0);
        app.data.notes[4].project = Some(1);
        app.catalog.project_assignments.insert(4, 300);
        app.data.notes[5].purged = true; // even if deleted is false
        let snapshot = app.snapshot(&std::env::temp_dir());
        let (index, projection) = app.revamp_projection(today());
        assert_eq!(projection.order.len(), 4);
        assert!(projection.order.iter().all(|id| [0, 1, 2, 4].contains(id)));
        assert_eq!(index.groups[&inbox()].active, [2, 4]);
        assert_eq!(
            index.groups[&Location::Project(ProjectBranch::Unfiled)].active,
            [0, 1, 2]
        );
        assert_eq!(
            index.groups[&Location::Project(ProjectBranch::Project(1))].active,
            [4]
        );
        assert!(index.invalid_references >= 3);
        assert!(snapshot == app.snapshot(&std::env::temp_dir()));
        assert_eq!(app.catalog.folders[a].parent, Some(b));
        app.extra.deleted_projects.insert(1);
        assert!(!app.revamp_projection(today()).1.order.contains(&4));
    }

    #[test]
    fn c10_date_boundaries_sort_and_midnight_refresh() {
        let mut app = app(7);
        for (id, days) in [0, 1, 7, 8, 30, 31, -1].into_iter().enumerate() {
            app.data.notes[id].created -= chrono::Duration::days(days);
        }
        app.catalog.revamp.options[FOLDER_TAB].dates = true;
        let (index, first) = app.revamp_projection(today());
        let groups = |projection: &Projection| {
            projection
                .rows
                .iter()
                .filter_map(|row| {
                    if let Row::Group(GroupKey::Date(_, age), _, count) = *row {
                        Some((age, count))
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            groups(&first),
            [
                (Age::Today, 1),
                (Age::Week, 2),
                (Age::Month, 2),
                (Age::Older, 1),
                (Age::Future, 1)
            ]
        );
        assert_eq!(first.order, [0, 1, 2, 3, 4, 5, 6]);
        let (same_index, next) = app.revamp_projection(today().succ_opt().unwrap());
        assert!(Rc::ptr_eq(&index, &same_index));
        assert!(!Rc::ptr_eq(&first, &next));
        assert_eq!(
            groups(&next),
            [
                (Age::Today, 1),
                (Age::Week, 2),
                (Age::Month, 2),
                (Age::Older, 2)
            ]
        );
        assert_eq!(next.order.len(), 7);
        let options = &mut app.catalog.revamp.options[FOLDER_TAB];
        options.dates = false;
        options.oldest = true;
        assert_eq!(
            app.revamp_projection(today()).1.order,
            [5, 4, 3, 2, 1, 0, 6]
        );
        app.catalog.revamp.options[FOLDER_TAB].oldest = false;
        assert_eq!(
            app.revamp_projection(today()).1.order,
            [6, 0, 1, 2, 3, 4, 5]
        );
    }

    #[test]
    fn mixed_twenty_thousand_notes_and_preview_cache() {
        let mut app = app(20_000);
        for id in 0..1000 {
            app.catalog.folders.push(Folder {
                title: id.to_string(),
                parent: (id % 20 != 0).then(|| id - 1),
                open: true,
                deleted: false,
            });
        }
        app.data.projects = (0..200).map(|id| id.to_string()).collect();
        for (id, note) in app.data.notes.iter_mut().enumerate() {
            note.project = (id % 3 != 0).then_some(id % 200);
            note.wiki = id % 7 == 0;
            note.done = id % 5 == 0;
            note.deleted = id % 13 == 0;
            note.purged = id % 17 == 0;
            if id < 10000 {
                app.catalog.assignments.insert(id, id % 1000);
            }
        }
        app.expand_benchmark_projects();
        let (index, first) = app.revamp_projection(today());
        for tab in [FOLDER_TAB, PROJECT_TAB] {
            app.catalog.tab = tab;
            let active = app.revamp_projection(today()).1;
            assert!(active
                .order
                .iter()
                .all(|&id| super::index::bucket(&app.data.notes[id]) == Some(Bucket::Active)));
            app.catalog.revamp.options[tab].completed = true;
            app.catalog.revamp.options[tab].wiki = true;
            let all = app.revamp_projection(today()).1;
            let expected = app
                .data
                .notes
                .iter()
                .filter(|n| !n.deleted && !n.purged)
                .count();
            assert_eq!(all.order.len(), expected);
            assert_eq!(
                all.order.iter().copied().collect::<HashSet<_>>().len(),
                expected
            );
        }
        app.catalog.tab = FOLDER_TAB;
        app.data.notes[1].title.push('!');
        let (same_index, _) = app.revamp_projection(today());
        assert!(Rc::ptr_eq(&index, &same_index));
        app.catalog.revamp.options[FOLDER_TAB] = Options::default();
        assert_eq!(app.revamp_projection(today()).1.order, first.order);
        app.data.notes[1].done = true;
        let (updated, projection) = app.revamp_projection(today());
        assert!(!Rc::ptr_eq(&index, &updated));
        assert!(!projection.order.contains(&1));
    }

    #[test]
    fn status_header_is_interactive_without_becoming_a_drop_target() {
        let mut app = app(3);
        app.data.notes[1].done = true;
        app.data.notes[2].wiki = true;
        let ctx = egui::Context::default();
        let draw = |app: &mut App, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        Vec2::new(1200., 800.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| app.catalog_ui(ui));
                },
            )
        };
        for tab in [FOLDER_TAB, PROJECT_TAB] {
            app.catalog.tab = tab;
            draw(&mut app, vec![]);
            let out = draw(&mut app, vec![]);
            assert_eq!(app.catalog.selection_order, [0]);
            let pos = out
                .shapes
                .iter()
                .find_map(|shape| {
                    if let egui::Shape::Text(text) = &shape.shape {
                        if text.galley.job.text == "완료 (분류 없음)" {
                            return Some(text.pos + text.galley.size() / 2.);
                        }
                    }
                    None
                })
                .expect("completed section is visible");
            assert!(!app
                .catalog
                .drag_targets
                .iter()
                .any(|(rect, _)| rect.contains(pos)));
            assert!(!app
                .catalog
                .batch_targets
                .iter()
                .any(|(rect, _)| rect.contains(pos)));
            draw(
                &mut app,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: Default::default(),
                    },
                ],
            );
            draw(
                &mut app,
                vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Default::default(),
                }],
            );
            draw(&mut app, vec![]);
            assert_eq!(app.catalog.selection_order, [0, 1]);
            assert!(app.data.notes[1].done);
            assert!(app.data.notes[2].wiki);
        }
    }
}
