//! Panes and navigation of the development project and folder views (M4).
//!
//! Two panes (tree and preview), three panes (groups, memo list, preview)
//! or the tree alone. Every border between panes — and, in the folder view,
//! between the folder tree and the unfiled memos — can be dragged; sizes
//! are remembered on this PC (`prefs.main_widths.catalog`) and a double
//! click returns a border to its default. A slim path line replaces the old
//! headings so the lists keep the room. Also here: the section rows
//! (favorites, recent groups, smart groups, project statuses), group
//! commands, the project-completion and group-note dialogs, and what each
//! view remembers between runs.
use super::index::{Bucket, Index, Location};
use super::nav::{self, NodeKey, ProjectStatus, Smart};
use super::render::NavAct;
use super::revamp::{memo_places, GroupKey, MineCount, Projection, Row, Scope, ScrollTo, Section};
use super::visibility::Topology;
use super::*;
use crate::icons::{self, Icon};
use crate::prefs::CatalogPanes;
use egui::{pos2, Rect};

pub(super) const TREE_MIN: f32 = 160.;
pub(super) const LIST_MIN: f32 = 180.;
pub(super) const PREVIEW_MIN: f32 = 260.;
/// The grab width of a border between panes.
pub(super) const GAP: f32 = 8.;
/// The path line above a list.
pub(super) const HEADER: f32 = 24.;

/// A chip of a header line for a filter in use (M5.6): its name, its ✕
/// button's name, and the change the ✕ makes.
pub(super) struct Chip {
    pub text: String,
    pub tip: String,
    pub change: NavAct,
}

/// What a chip adds to its name's width: padding, the ✕ and the gaps.
const CHIP_EXTRA: f32 = 34.;
/// The folder tree and the unfiled memos keep at least this height.
const SHELF_MIN: f32 = 60.;
const FOLDER_SHARE: f32 = 0.42;

/// A border between panes.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) enum Split {
    Tree,
    Groups,
    List,
    /// Project cards and the preview (M5-5).
    Cards,
}

/// Project cards keep at least one narrow card.
pub(super) const CARDS_MIN: f32 = 220.;
const CARDS_SHARE: f32 = 0.64;

/// The card layout (M5-5): the cards and, when it fits, the preview.
pub(super) fn card_geometry(full: Rect, panes: &CatalogPanes) -> Geometry {
    let w = full.width();
    let mut g = Geometry::default();
    if w >= CARDS_MIN + GAP + PREVIEW_MIN {
        let stored = if panes.cards > 0. {
            panes.cards
        } else {
            (w * CARDS_SHARE).round()
        };
        let cards = stored.clamp(CARDS_MIN, w - GAP - PREVIEW_MIN);
        let x0 = full.left();
        let column =
            |x0: f32, x1: f32| Rect::from_min_max(pos2(x0, full.top()), pos2(x1, full.bottom()));
        g.tree = Some(column(x0, x0 + cards));
        g.borders
            .push((Split::Cards, column(x0 + cards, x0 + cards + GAP)));
        g.preview = Some(column(x0 + cards + GAP, full.right()));
        g.tree_width = cards;
    } else {
        g.tree = Some(full);
        g.tree_width = w;
        g.folded = true;
    }
    g
}

/// Where the panes go in a view `full` wide.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Geometry {
    pub tree: Option<Rect>,
    pub list: Option<Rect>,
    pub preview: Option<Rect>,
    pub borders: Vec<(Split, Rect)>,
    /// The preview did not fit, or the layout leaves it out.
    pub folded: bool,
    pub tree_width: f32,
    pub groups_width: f32,
    pub list_width: f32,
}

/// Pane rectangles for a layout (`nav::LAYOUTS`). A stored width of `0.`
/// is the default share; every width is kept between its minimum and what
/// leaves the other panes theirs. Too narrow for the preview, the preview
/// folds; too narrow for three panes, the tree alone.
pub(super) fn geometry(full: Rect, layout: u8, panes: &CatalogPanes, tab: usize) -> Geometry {
    let tab = tab.min(1);
    let w = full.width();
    let column =
        |x0: f32, x1: f32| Rect::from_min_max(pos2(x0, full.top()), pos2(x1, full.bottom()));
    let stored = |v: f32, share: f32| if v > 0. { v } else { (w * share).round() };
    let mut g = Geometry::default();
    if layout == nav::LAYOUT_TREE {
        g.tree = Some(full);
        g.tree_width = w;
        g.folded = true;
    } else if layout == nav::LAYOUT_THREE && w >= TREE_MIN + LIST_MIN + GAP {
        let preview = w >= TREE_MIN + LIST_MIN + PREVIEW_MIN + 2. * GAP;
        let rest = if preview { GAP + PREVIEW_MIN } else { 0. };
        let groups = stored(panes.groups[tab], 0.22)
            .clamp(TREE_MIN, (w - GAP - LIST_MIN - rest).max(TREE_MIN));
        let list_max = (w - groups - GAP - rest).max(LIST_MIN);
        let list = if preview {
            stored(panes.list[tab], 0.30).clamp(LIST_MIN, list_max)
        } else {
            list_max
        };
        let x0 = full.left();
        g.tree = Some(column(x0, x0 + groups));
        g.borders
            .push((Split::Groups, column(x0 + groups, x0 + groups + GAP)));
        let l0 = x0 + groups + GAP;
        g.list = Some(column(l0, l0 + list));
        if preview {
            g.borders
                .push((Split::List, column(l0 + list, l0 + list + GAP)));
            g.preview = Some(column(l0 + list + GAP, full.right()));
        } else {
            g.folded = true;
        }
        g.groups_width = groups;
        g.list_width = list;
    } else if layout == nav::LAYOUT_TWO && w >= TREE_MIN + GAP + PREVIEW_MIN {
        let tree = stored(panes.tree[tab], 0.38).clamp(TREE_MIN, w - GAP - PREVIEW_MIN);
        let x0 = full.left();
        g.tree = Some(column(x0, x0 + tree));
        g.borders
            .push((Split::Tree, column(x0 + tree, x0 + tree + GAP)));
        g.preview = Some(column(x0 + tree + GAP, full.right()));
        g.tree_width = tree;
    } else {
        g.tree = Some(full);
        g.tree_width = w;
        g.folded = true;
    }
    g
}

/// A border dragged by `dx`: the new stored width, kept so that every
/// pane keeps its minimum in a view `w` wide.
pub(super) fn dragged(split: Split, g: &Geometry, w: f32, dx: f32) -> f32 {
    let preview = if g.preview.is_some() {
        GAP + PREVIEW_MIN
    } else {
        0.
    };
    match split {
        Split::Tree => (g.tree_width + dx).clamp(TREE_MIN, (w - GAP - PREVIEW_MIN).max(TREE_MIN)),
        Split::Groups => {
            let others = if g.preview.is_some() {
                g.list_width
            } else {
                LIST_MIN
            };
            (g.groups_width + dx).clamp(TREE_MIN, (w - GAP - others - preview).max(TREE_MIN))
        }
        Split::List => (g.list_width + dx).clamp(
            LIST_MIN,
            (w - 2. * GAP - g.groups_width - PREVIEW_MIN).max(LIST_MIN),
        ),
        Split::Cards => {
            (g.tree_width + dx).clamp(CARDS_MIN, (w - GAP - PREVIEW_MIN).max(CARDS_MIN))
        }
    }
}

/// The folder tree's height of `height` (above the unfiled memos).
pub(super) fn shelf(height: f32, share: f32) -> f32 {
    let share = if share > 0. { share } else { FOLDER_SHARE };
    let room = (height - GAP).max(0.);
    (room * share).clamp(SHELF_MIN.min(room / 2.), (room - SHELF_MIN).max(room / 2.))
}

/// The project-completion warning: memos of the project are not done.
pub(super) struct StatusDialog {
    pub project: usize,
    pub open_memos: usize,
}

/// A folder deletion waiting for its confirmation (M4.5 R01).
pub(super) struct DeleteDialog {
    pub folder: usize,
    /// The memos go to the bin with the folders (else they become unfiled).
    pub with_notes: bool,
    /// The cancel button took the focus (on the first frame).
    pub focused: bool,
}

/// The description and representative memo of a group, being edited.
pub(super) struct NoteDialog {
    pub key: NodeKey,
    pub text: String,
    pub pinned: Option<usize>,
    /// The memos it may pin: (ID, title), active ones first.
    pub members: Vec<(usize, String)>,
}

/// What the views remember of their state, compared before and after a
/// frame: only what the user changes in a frame is written to the record,
/// so drawing alone never changes saved data.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct NavLive {
    pub(super) selected: Option<NodeKey>,
    smart: Option<u8>,
    mine: Option<u64>,
    expanded: Vec<NodeKey>,
    unfiled_open: bool,
}

/// A command of a group's context menu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum GroupAct {
    Favorite,
    Note,
    CopyPath,
    Duplicate,
    Below(bool),
    Status(ProjectStatus),
    /// The group's memo order (M5-2).
    Sort,
    /// A project goes into the notebook, or out of it.
    Dock(bool),
    /// A project's color and look.
    Style,
}

/// Where a path segment leads.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Crumb {
    Root,
    Group(Location),
    Here,
}

impl App {
    /// Search shows every matching path expanded without editing the saved tree.
    pub(super) fn revamp_searching(&self) -> bool {
        !self.catalog.revamp.query[self.revamp_tab()]
            .trim()
            .is_empty()
    }

    pub(super) fn revamp_tab(&self) -> usize {
        self.catalog.tab.min(FOLDER_TAB)
    }

    pub(super) fn revamp_nav_live(&self, tab: usize) -> NavLive {
        let smart = self.catalog.revamp.smart[tab].map(Smart::code);
        let mine = self.catalog.revamp.mine[tab];
        if tab == FOLDER_TAB {
            NavLive {
                selected: self.catalog.folder_selected.map(NodeKey::Folder),
                smart,
                mine,
                expanded: Vec::new(),
                unfiled_open: self.catalog.revamp.folder_unfiled_open,
            }
        } else {
            let mut expanded: Vec<NodeKey> = self
                .catalog
                .project_expanded
                .iter()
                .filter(|b| **b != ProjectBranch::Unfiled)
                .map(|&b| NodeKey::of_branch(b))
                .collect();
            expanded.sort_unstable();
            NavLive {
                selected: self.catalog.project_branch.map(NodeKey::of_branch),
                smart,
                mine,
                expanded,
                unfiled_open: self
                    .catalog
                    .project_expanded
                    .contains(&ProjectBranch::Unfiled),
            }
        }
    }

    /// Keep what the user changed in this frame; a newly selected group goes
    /// first in the recent list.
    pub(super) fn revamp_store_nav(&mut self, tab: usize, before: &NavLive, after: NavLive) {
        let view = &mut self.catalog.nav.views[tab];
        view.selected = after.selected;
        view.smart_scope = after.smart;
        view.mine_scope = after.mine;
        view.expanded = after.expanded;
        view.unfiled_open = after.unfiled_open;
        if after.selected != before.selected {
            if let Some(key) = after.selected {
                self.catalog.nav.touch_recent(tab, key);
            }
        }
    }

    /// The first frame of a view after a load or reset: what it remembers
    /// is added to the state (a selection made meanwhile stays).
    pub(super) fn revamp_apply_nav(&mut self, tab: usize) {
        if self.catalog.revamp.applied[tab] {
            return;
        }
        self.catalog.revamp.applied[tab] = true;
        let view = self.catalog.nav.views[tab].sanitized();
        if self.catalog.selected.is_none() {
            if let Some(id) = view.last_memo.filter(|&id| self.catalog_actionable(id)) {
                self.catalog.selected = Some(id);
                self.catalog.revamp.auto_selected = Some(id);
                self.catalog.revamp.scroll_to = Some(ScrollTo::Memo(id));
            }
        }
        if self.catalog.revamp.smart[tab].is_none() {
            self.catalog.revamp.smart[tab] = view.smart_scope();
        }
        if self.catalog.revamp.mine[tab].is_none() {
            self.catalog.revamp.mine[tab] = view.mine_scope;
        }
        if tab == FOLDER_TAB {
            self.catalog.revamp.folder_unfiled_open = view.unfiled_open;
            if self.catalog.folder_selected.is_none() {
                self.catalog.folder_selected = match view.selected {
                    Some(NodeKey::Folder(f))
                        if self.catalog.folders.get(f).is_some_and(|f| !f.deleted) =>
                    {
                        Some(f)
                    }
                    _ => None,
                };
            }
        } else {
            self.catalog
                .project_expanded
                .extend(view.expanded.iter().filter_map(|k| k.branch()));
            if view.unfiled_open {
                self.catalog.project_expanded.insert(ProjectBranch::Unfiled);
            }
            if self.catalog.project_branch.is_none() {
                self.catalog.project_branch =
                    view.selected.and_then(NodeKey::branch).filter(|&b| {
                        self.project_branch_location(b)
                            .is_some_and(|l| self.valid_project_location(l))
                    });
            }
        }
    }

    /// Change what a view remembers (sorting, filters, layout, sections).
    pub(super) fn revamp_nav_mut(&mut self) -> &mut nav::NavPrefs {
        let tab = self.revamp_tab();
        self.catalog.nav.revision = self.catalog.nav.revision.wrapping_add(1);
        &mut self.catalog.nav.views[tab]
    }

    /// Select a group (and clear a selected smart group). `reveal`: open
    /// the groups above it and scroll it into view.
    pub(super) fn revamp_select(&mut self, node: Location, reveal: bool) {
        let tab = self.revamp_tab();
        self.catalog.revamp.smart[tab] = None;
        self.catalog.revamp.mine[tab] = None;
        self.catalog.revamp.peek = false;
        let expand = reveal && !self.revamp_searching();
        match node {
            Location::Folder(f) => {
                if self.catalog.folder_selected != f {
                    self.catalog.selection.clear();
                }
                self.catalog.folder_selected = f;
                if let Some(f) = f.filter(|_| expand) {
                    for a in Topology::new(&self.catalog.folders).ancestors(f) {
                        self.catalog.folders[a].open = true;
                    }
                }
            }
            Location::Project(branch) => {
                self.catalog.project_branch = Some(branch);
                if expand {
                    for above in self.revamp_branch_ancestors(branch) {
                        self.catalog.project_expanded.insert(above);
                    }
                }
            }
        }
        if reveal {
            self.catalog.revamp.scroll_to = Some(ScrollTo::Group);
        }
    }

    /// The branches above a project branch, nearest first.
    fn revamp_branch_ancestors(&self, branch: ProjectBranch) -> Vec<ProjectBranch> {
        let ProjectBranch::Folder(mut f) = branch else {
            return Vec::new();
        };
        let folders = &self.catalog.project_folders;
        let mut out = Vec::new();
        let Some(project) = folders.get(f).map(|x| x.project) else {
            return out;
        };
        while let Some(parent) = folders
            .get(f)
            .and_then(|x| x.parent)
            .filter(|&p| p < f && folders[p].project == project)
        {
            out.push(ProjectBranch::Folder(parent));
            f = parent;
        }
        out.push(ProjectBranch::Project(project));
        out
    }

    pub(super) fn revamp_select_smart(&mut self, smart: Smart) {
        let tab = self.revamp_tab();
        self.catalog.revamp.mine[tab] = None;
        self.catalog.revamp.smart[tab] = Some(smart);
        self.catalog.revamp.peek = false;
    }

    /// Open or close every group of the view (folders: their saved open
    /// state; projects: the branches). Closing the project view folds
    /// everything: the unfiled memos, the completed and wiki sections and
    /// the smart groups' lists as well.
    pub(super) fn revamp_expand_all(&mut self, open: bool) {
        if self.revamp_cards_shown() {
            self.revamp_nav_mut().fold_status = if open {
                vec![]
            } else {
                ProjectStatus::ALL.iter().map(|s| s.code()).collect()
            };
            self.saving.request();
            return;
        }
        if self.catalog.tab == FOLDER_TAB {
            for folder in self.catalog.folders.iter_mut().filter(|f| !f.deleted) {
                folder.open = open;
            }
            self.saving.request();
        } else if open {
            let branches: Vec<ProjectBranch> = (0..self.data.projects.len())
                .filter(|&p| self.catalog_valid_project(Some(p)))
                .map(ProjectBranch::Project)
                .chain(
                    (0..self.catalog.project_folders.len())
                        .filter(|&f| {
                            self.catalog_valid_project(Some(
                                self.catalog.project_folders[f].project,
                            ))
                        })
                        .map(ProjectBranch::Folder),
                )
                .chain([ProjectBranch::Unfiled])
                .collect();
            self.catalog.project_expanded.extend(branches);
        } else {
            self.catalog.project_expanded.clear();
            let view = &self.catalog.nav.views[PROJECT_TAB];
            if (view.completed || view.wiki) && !self.catalog.view_read_only() {
                let nav = self.revamp_nav_mut();
                nav.completed = false;
                nav.wiki = false;
            }
            let options = &mut self.catalog.revamp.options[PROJECT_TAB];
            options.reset_bucket(Bucket::Completed);
            options.reset_bucket(Bucket::Wiki);
            options.close_smart();
        }
    }

    /// Open or close a group and every group below it.
    pub(super) fn revamp_expand_below(&mut self, node: Location, open: bool) {
        if self.revamp_searching() {
            self.toast = "검색 중에는 결과 경로가 자동으로 펼쳐져요".into();
            return;
        }
        match node {
            Location::Folder(Some(f)) => {
                for d in Topology::new(&self.catalog.folders).subtree(f) {
                    self.catalog.folders[d].open = open;
                }
                self.saving.request();
            }
            Location::Project(branch) => {
                let mut below = vec![branch];
                let folders = &self.catalog.project_folders;
                for (id, folder) in folders.iter().enumerate() {
                    let parent = folder
                        .parent
                        .filter(|&p| p < id && folders[p].project == folder.project)
                        .map_or(
                            ProjectBranch::Project(folder.project),
                            ProjectBranch::Folder,
                        );
                    if below.contains(&parent) {
                        below.push(ProjectBranch::Folder(id));
                    }
                }
                for b in below {
                    if open {
                        self.catalog.project_expanded.insert(b);
                    } else {
                        self.catalog.project_expanded.remove(&b);
                    }
                }
            }
            Location::Folder(None) => {}
        }
    }

    /// The display name of a group key.
    pub(super) fn revamp_key_name(&self, key: NodeKey) -> String {
        match key {
            NodeKey::Folder(f) => self
                .catalog
                .folders
                .get(f)
                .map_or_else(String::new, |f| f.title.clone()),
            NodeKey::Project(p) => self.data.projects.get(p).cloned().unwrap_or_default(),
            NodeKey::ProjectFolder(f) => self
                .catalog
                .project_folders
                .get(f)
                .map_or_else(String::new, |f| f.title.clone()),
            NodeKey::Unfiled => "미분류 메모".into(),
        }
    }

    /// A folder's name being changed (M4.5 R05): typed into a copy, so Esc
    /// leaves the name as it was and an empty name is refused.
    pub(super) fn revamp_folder_rename(&mut self, ui: &mut egui::Ui, f: usize) -> egui::Response {
        if self
            .catalog
            .revamp
            .rename_text
            .as_ref()
            .is_none_or(|(id, _)| *id != f)
        {
            self.catalog.revamp.rename_text = Some((f, self.catalog.folders[f].title.clone()));
        }
        let (escape, enter) = ui.input(|i| {
            (
                i.key_pressed(egui::Key::Escape),
                i.key_pressed(egui::Key::Enter),
            )
        });
        let mut done = None;
        let response = ui
            .horizontal(|ui| {
                let Some((_, text)) = self.catalog.revamp.rename_text.as_mut() else {
                    return;
                };
                let r = ui.add(
                    egui::TextEdit::singleline(text)
                        .desired_width((ui.available_width() - 10.).max(80.)),
                );
                if self.catalog.rename_focus {
                    r.request_focus();
                    self.catalog.rename_focus = false;
                }
                let active = r.has_focus() || r.lost_focus();
                if escape && active {
                    done = Some(false);
                } else if r.lost_focus() || (enter && r.has_focus()) {
                    done = Some(true);
                }
            })
            .response;
        if let Some(keep) = done {
            let typed = self.catalog.revamp.rename_text.take().map(|(_, t)| t);
            self.catalog.rename = None;
            let name = typed.as_deref().map(str::trim).unwrap_or_default();
            if keep && name.is_empty() {
                self.toast = "폴더 이름은 비울 수 없어요 · 이름을 그대로 둬요".into();
            } else if keep && name != self.catalog.folders[f].title {
                self.catalog.folders[f].title = name.to_string();
                self.saving.request();
            }
        }
        response
    }

    /// Where a memo belongs in the view (M5.6): its group's own name, cut
    /// short, and the whole path.
    pub(super) fn revamp_memo_origin(&self, id: usize) -> (String, String) {
        let path = if self.revamp_tab() == FOLDER_TAB {
            match self
                .catalog
                .assignments
                .get(&id)
                .copied()
                .filter(|&f| self.catalog.folders.get(f).is_some_and(|x| !x.deleted))
            {
                Some(f) => self.catalog_folder_path(f),
                None => "미분류".to_string(),
            }
        } else {
            let place = self.project_note_location(id);
            match (place.project, place.folder) {
                (_, Some(f)) => self.revamp_path(Location::Project(ProjectBranch::Folder(f))),
                (Some(p), None) => self.data.projects.get(p).cloned().unwrap_or_default(),
                (None, _) => "미분류".to_string(),
            }
        };
        let leaf = path.rsplit(" / ").next().unwrap_or(&path);
        let short = if leaf.chars().count() > 14 {
            format!("{}…", leaf.chars().take(13).collect::<String>())
        } else {
            leaf.to_string()
        };
        (short, path)
    }

    /// "A / B / C" of a group.
    pub(super) fn revamp_path(&self, node: Location) -> String {
        match node {
            Location::Folder(Some(f)) => self.catalog_folder_path(f),
            Location::Project(branch @ ProjectBranch::Folder(_)) => {
                let mut names: Vec<String> = self
                    .revamp_branch_ancestors(branch)
                    .into_iter()
                    .rev()
                    .map(|b| self.revamp_key_name(NodeKey::of_branch(b)))
                    .collect();
                names.push(self.revamp_key_name(NodeKey::of_branch(branch)));
                names.join(" / ")
            }
            other => self.revamp_key_name(NodeKey::of_location(other)),
        }
    }

    fn revamp_crumbs(&self) -> Vec<(String, Crumb)> {
        let tab = self.revamp_tab();
        let root = if tab == FOLDER_TAB {
            "폴더"
        } else {
            "프로젝트 구조"
        };
        let mut out = vec![(root.to_string(), Crumb::Root)];
        match self.revamp_scope() {
            Scope::Smart(smart) => {
                out.push(("스마트 그룹".into(), Crumb::Root));
                out.push((smart.title().into(), Crumb::Here));
            }
            Scope::User(id) => {
                out.push(("내 스마트 폴더".into(), Crumb::Root));
                let name = self
                    .catalog
                    .m5
                    .smart(id)
                    .map_or_else(String::new, |d| d.name.clone());
                out.push((name, Crumb::Here));
            }
            Scope::Group(Location::Folder(Some(f))) => {
                let top = Topology::new(&self.catalog.folders);
                for a in top.ancestors(f).into_iter().rev() {
                    out.push((
                        self.revamp_key_name(NodeKey::Folder(a)),
                        Crumb::Group(Location::Folder(Some(a))),
                    ));
                }
                out.push((self.revamp_key_name(NodeKey::Folder(f)), Crumb::Here));
            }
            Scope::Group(Location::Folder(None)) => {
                if self.catalog.revamp.three[FOLDER_TAB] {
                    out.push(("미분류 메모".into(), Crumb::Here));
                }
            }
            Scope::Group(Location::Project(branch)) => {
                if self.catalog.project_branch.is_some() {
                    for above in self.revamp_branch_ancestors(branch).into_iter().rev() {
                        out.push((
                            self.revamp_key_name(NodeKey::of_branch(above)),
                            Crumb::Group(Location::Project(above)),
                        ));
                    }
                    out.push((
                        self.revamp_key_name(NodeKey::of_branch(branch)),
                        Crumb::Here,
                    ));
                }
            }
        }
        out
    }

    /// The slim line above a list: the path of what it shows, a count, and
    /// small icons (copy the path, open the folded preview).
    fn revamp_path_line(&mut self, ui: &mut egui::Ui, count: Option<usize>, folded: bool) {
        let tone = ui::t(ui);
        let rect = Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), HEADER));
        ui.allocate_rect(rect, Sense::hover());
        let scope = self.revamp_scope();
        let real = matches!(
            scope,
            Scope::Group(Location::Folder(Some(_)))
                | Scope::Group(Location::Project(
                    ProjectBranch::Project(_) | ProjectBranch::Folder(_)
                ))
        );
        let peek = folded && self.catalog.selected.is_some();
        // The group's own memo order shows as a selected sort icon (M5-2).
        let own_sort = self
            .revamp_scope_sort()
            .filter(|(_, p)| *p != super::sort::SortPolicy::View);
        let icons_width =
            24. * (usize::from(real) + usize::from(peek) + usize::from(own_sort.is_some())) as f32;
        // The filters in use, before the icons (M5.6): never more than
        // about half the line, the path keeps the rest.
        let (chips, chips_width) =
            self.revamp_chip_plan(ui, (rect.width() * 0.5 - icons_width).max(0.));
        let right = Rect::from_min_max(
            pos2(rect.right() - icons_width - chips_width, rect.top()),
            rect.max,
        );
        let mut tools = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(right)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        tools.spacing_mut().item_spacing.x = 2.;
        let mut act = None;
        if let Some((sort_scope, policy)) = own_sort {
            if icons::toggle_icon(
                &mut tools,
                Icon::Sort,
                &format!("이 그룹의 메모 정렬: {} — 누르면 바꿔요", policy.summary()),
                true,
            )
            .clicked()
            {
                self.revamp_open_sort(sort_scope);
            }
        }
        if real {
            let Scope::Group(node) = scope else {
                unreachable!()
            };
            let path = self.revamp_path(node);
            if icons::small_icon(&mut tools, Icon::Copy, &format!("경로 복사 — {path}")).clicked()
            {
                act = Some(GroupAct::CopyPath);
            }
        }
        if peek
            && icons::small_icon(&mut tools, Icon::Notes, "미리보기 열기 — 선택한 메모").clicked()
        {
            self.catalog.revamp.peek = true;
        }
        let chip = Self::revamp_draw_chips(&mut tools, &chips);
        let left = Rect::from_min_max(rect.min, pos2(right.left() - 4., rect.bottom()));
        let mut crumbs = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(left)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        crumbs.set_clip_rect(left.intersect(ui.clip_rect()));
        crumbs.spacing_mut().item_spacing.x = 2.;
        // Opened from a card (M5-5): back to the cards where they were.
        if self.catalog.tab == PROJECT_TAB
            && self.catalog.revamp.card_return
            && icons::small_icon(&mut crumbs, Icon::ChevronLeft, "카드로 돌아가기").clicked()
        {
            self.revamp_back_to_cards();
        }
        let all = self.revamp_crumbs();
        let last = all.len() - 1;
        let mut go = None;
        let description = match scope {
            Scope::Group(node) => self
                .catalog
                .nav
                .group_note(NodeKey::of_location(node))
                .map(|n| n.text.clone())
                .filter(|t| !t.trim().is_empty()),
            Scope::Smart(smart) => Some(smart.rule().into()),
            Scope::User(id) => self
                .catalog
                .m5
                .smart(id)
                .map(|d| self.revamp_query_summary(&d.query)),
        };
        for (at, (label, target)) in all.into_iter().enumerate() {
            if at > 0 {
                let (r, _) = crumbs.allocate_exact_size(Vec2::new(10., HEADER), Sense::hover());
                icons::paint_icon(
                    crumbs.painter(),
                    Rect::from_center_size(r.center(), Vec2::splat(10.)),
                    Icon::ChevronRight,
                    tone.faint,
                );
            }
            let text = RichText::new(&label).size(12.5).color(if at == last {
                tone.ink
            } else {
                tone.muted
            });
            let mut r = crumbs.add(egui::Label::new(text).sense(Sense::click()).truncate());
            if at == last {
                if let Some(d) = &description {
                    r = r.on_hover_text(d);
                }
            } else {
                r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
            }
            if r.clicked() && target != Crumb::Here {
                go = Some(target);
            }
        }
        if let Some(count) = count {
            crumbs.label(
                RichText::new(format!("  {count}"))
                    .size(11.5)
                    .color(tone.faint),
            );
        }
        match go {
            Some(Crumb::Root) => {
                let tab = self.revamp_tab();
                self.catalog.revamp.smart[tab] = None;
                self.catalog.revamp.mine[tab] = None;
                if tab == FOLDER_TAB {
                    self.catalog.folder_selected = None;
                } else {
                    self.catalog.project_branch = None;
                }
                self.catalog.selection.clear();
            }
            Some(Crumb::Group(node)) => self.revamp_select(node, true),
            _ => {}
        }
        if let (Some(a), Scope::Group(node)) = (act, scope) {
            self.revamp_group_act(ui.ctx(), node, a);
        }
        if let Some(change) = chip {
            self.revamp_nav_act(change);
        }
    }

    /// The filters in use, by name, with the change that turns each off.
    pub(super) fn revamp_active_filters(&self) -> Vec<(String, NavAct)> {
        use super::nav::{KINDS, PERIODS, SCHEDULES, STATUS_FILTERS};
        let nav = self.catalog.nav.views[self.revamp_tab()].sanitized();
        let mut out = Vec::new();
        if nav.status != 0 {
            out.push((
                STATUS_FILTERS[nav.status as usize].to_string(),
                NavAct::Status(0),
            ));
        }
        if nav.period != 0 {
            out.push((PERIODS[nav.period as usize].to_string(), NavAct::Period(0)));
        }
        if nav.kind != 0 {
            out.push((KINDS[nav.kind as usize].to_string(), NavAct::Kind(0)));
        }
        if nav.schedule != 0 {
            out.push((
                SCHEDULES[nav.schedule as usize].to_string(),
                NavAct::Schedule(0),
            ));
        }
        if nav.both_unfiled {
            out.push(("미지정만".into(), NavAct::BothUnfiled));
        }
        if nav.starred {
            out.push(("중요만".to_string(), NavAct::Starred));
        }
        out
    }

    /// The chips a header line shows for the filters in use within `room`:
    /// one per filter, or a single one for all of them when they do not
    /// fit (none when even that does not). (name, button name, change), and
    /// their width.
    pub(super) fn revamp_chip_plan(&self, ui: &egui::Ui, room: f32) -> (Vec<Chip>, f32) {
        let filters = self.revamp_active_filters();
        if filters.is_empty() {
            return (Vec::new(), 0.);
        }
        let width = |text: &str| {
            ui.painter()
                .layout_no_wrap(
                    text.to_string(),
                    egui::FontId::proportional(11.5),
                    Color32::WHITE,
                )
                .size()
                .x
                + CHIP_EXTRA
        };
        let total: f32 = filters.iter().map(|(t, _)| width(t)).sum();
        if total <= room {
            return (
                filters
                    .into_iter()
                    .map(|(t, change)| Chip {
                        tip: format!("필터 끄기 — {t}"),
                        text: t,
                        change,
                    })
                    .collect(),
                total,
            );
        }
        let text = format!("필터 {}개", filters.len());
        let w = width(&text);
        if w > room {
            return (Vec::new(), 0.);
        }
        let names: Vec<&str> = filters.iter().map(|(t, _)| t.as_str()).collect();
        (
            vec![Chip {
                tip: format!("필터 모두 끄기 — {}", names.join(" · ")),
                text,
                change: NavAct::ClearFilters,
            }],
            w,
        )
    }

    /// Draw planned chips in a right-to-left line (they read left to
    /// right); each is the filter's name and a ✕ that turns it off.
    pub(super) fn revamp_draw_chips(ui: &mut egui::Ui, chips: &[Chip]) -> Option<NavAct> {
        let tone = ui::t(ui);
        let mut change = None;
        for chip in chips.iter().rev() {
            let back = ui.painter().add(egui::Shape::Noop);
            let close = icons::small_icon(ui, Icon::Close, &chip.tip);
            let label = ui.add(
                egui::Label::new(RichText::new(&chip.text).size(11.5).color(tone.ink))
                    .selectable(false),
            );
            let rect = close.rect.union(label.rect);
            ui.painter().set(
                back,
                egui::Shape::rect_filled(
                    Rect::from_min_max(
                        pos2(rect.left() - 6., rect.center().y - 10.),
                        pos2(rect.right(), rect.center().y + 10.),
                    ),
                    10.,
                    tone.accent_soft,
                ),
            );
            ui.add_space(4.);
            if close.clicked() {
                change = Some(chip.change);
            }
        }
        change
    }

    /// The panes of the current view.
    pub(super) fn revamp_panes(&mut self, ui: &mut egui::Ui, projection: &Projection) {
        let tab = self.revamp_tab();
        let height = panel_height(ui);
        let full = Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), height));
        ui.allocate_rect(full, Sense::hover());
        let layout = if self.catalog.revamp.three[tab] {
            nav::LAYOUT_THREE
        } else {
            match self.catalog.nav.views[tab].sanitized().layout {
                nav::LAYOUT_THREE => nav::LAYOUT_TWO,
                // Cards are the project view's (M5-5).
                nav::LAYOUT_CARDS if tab != PROJECT_TAB => nav::LAYOUT_TWO,
                other => other,
            }
        };
        let cards = layout == nav::LAYOUT_CARDS;
        let geo = if cards {
            card_geometry(full, &self.catalog.panes)
        } else {
            geometry(full, layout, &self.catalog.panes, tab)
        };
        if geo.folded && self.catalog.revamp.peek && self.catalog.selected.is_some() {
            // The preview over the list while it does not fit beside it.
            let mut pane = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("catalog_peek")
                    .max_rect(full),
            );
            pane.set_clip_rect(full.intersect(ui.clip_rect()));
            if icons::small_icon(&mut pane, Icon::ChevronLeft, "목록으로 돌아가기").clicked()
            {
                self.catalog.revamp.peek = false;
            }
            let rest = full.bottom() - pane.cursor().min.y;
            self.catalog_preview(&mut pane, rest);
            return;
        }
        self.catalog.revamp.peek = false;
        let scroll = self.catalog.revamp.scroll_to.take();
        if let Some(rect) = geo.tree {
            if cards {
                self.revamp_card_area(ui, rect, geo.folded, scroll);
            } else {
                self.revamp_tree_pane(ui, rect, projection, geo.list.is_none(), geo.folded, scroll);
            }
        }
        if let Some(rect) = geo.list {
            let mut pane = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("catalog_list_pane")
                    .max_rect(rect),
            );
            pane.set_clip_rect(rect.intersect(ui.clip_rect()));
            let count = projection
                .list
                .iter()
                .filter(|r| matches!(r, Row::Memo(..)))
                .count();
            self.revamp_path_line(&mut pane, Some(count), geo.folded);
            let rest = rect.bottom() - pane.cursor().min.y;
            let at = scroll.and_then(|s| match s {
                ScrollTo::Memo(id) => projection
                    .list
                    .iter()
                    .position(|r| matches!(r, Row::Memo(m, ..) if *m == id)),
                ScrollTo::Group => None,
            });
            // A group ordered by hand takes drops between its list rows.
            self.catalog.revamp.arranging = self.revamp_list_arrange();
            self.revamp_tree(&mut pane, rest, "list", &projection.list, at, usize::MAX);
            self.catalog.revamp.arranging = None;
        }
        if let Some(rect) = geo.preview {
            let mut memo = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("project_preview")
                    .max_rect(rect),
            );
            memo.set_clip_rect(rect.intersect(ui.clip_rect()));
            self.catalog_preview(&mut memo, rect.height());
        }
        for (split, rect) in &geo.borders {
            self.revamp_border(ui, *split, *rect, &geo, full.width());
        }
    }

    fn revamp_tree_pane(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        projection: &Projection,
        header: bool,
        folded: bool,
        scroll: Option<ScrollTo>,
    ) {
        let folder_view = self.catalog.tab == FOLDER_TAB;
        let three = self.catalog.revamp.three[self.revamp_tab()];
        let mut pane = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("catalog_tree_pane")
                .max_rect(rect),
        );
        pane.set_clip_rect(rect.intersect(ui.clip_rect()));
        if header {
            self.revamp_path_line(&mut pane, None, folded);
        }
        if folder_view && projection.shown_folders == 0 && projection.hidden_count > 0 {
            ui::hint(
                &mut pane,
                "모든 폴더가 숨겨져 있어요 · 눈 아이콘에서 다시 표시할 수 있어요",
            );
        }
        let wanted = scroll.and_then(|scroll| match scroll {
            ScrollTo::Group => projection.selected_row,
            ScrollTo::Memo(id) => {
                let places = || memo_places(&projection.rows, projection.sections_end);
                let here = self.catalog.revamp.memo_place;
                places()
                    .find(|&(_, m, place)| m == id && place == here)
                    .or_else(|| places().find(|&(_, m, _)| m == id))
                    .map(|(at, ..)| at)
            }
        });
        let find = |rows: &[Row], offset: usize| -> Option<usize> {
            wanted?.checked_sub(offset).filter(|&at| at < rows.len())
        };
        let remaining = (rect.bottom() - pane.cursor().min.y).max(0.);
        if folder_view && !three {
            // Folders above and the unfiled memos below scroll apart; the
            // border between them can be dragged.
            let (folders, inbox) = projection.rows.split_at(projection.inbox_start);
            let top = shelf(remaining, self.catalog.panes.folder_share);
            let at = find(folders, 0);
            self.revamp_tree(
                &mut pane,
                top,
                "folders",
                folders,
                at,
                projection.sections_end,
            );
            let (border, r) = pane.allocate_exact_size(
                Vec2::new(pane.available_width(), GAP),
                Sense::click_and_drag(),
            );
            let r = r
                .on_hover_cursor(egui::CursorIcon::ResizeVertical)
                .on_hover_text("드래그해서 폴더와 미분류 메모의 높이 조절 · 더블클릭하면 기본값");
            r.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Other, true, "폴더와 미분류 경계")
            });
            let tone = ui::t(&pane);
            pane.painter().hline(
                border.x_range(),
                border.center().y,
                Stroke::new(
                    1.0_f32,
                    if r.hovered() || r.dragged() {
                        ui::accent(&pane)
                    } else {
                        tone.line
                    },
                ),
            );
            if r.double_clicked() {
                self.catalog.panes.folder_share = 0.;
            } else if r.dragged() && remaining > GAP {
                let new = (top + r.drag_delta().y) / (remaining - GAP);
                self.catalog.panes.folder_share = new.clamp(0.05, 0.95);
            }
            let rest = (rect.bottom() - pane.cursor().min.y).max(0.);
            let at = find(inbox, projection.inbox_start);
            self.revamp_tree(&mut pane, rest, "inbox", inbox, at, 0);
        } else {
            let at = find(&projection.rows, 0);
            let id = if folder_view { "folders" } else { "projects" };
            self.revamp_tree(
                &mut pane,
                remaining,
                id,
                &projection.rows,
                at,
                projection.sections_end,
            );
        }
    }

    /// A draggable border between panes.
    fn revamp_border(
        &mut self,
        ui: &mut egui::Ui,
        split: Split,
        rect: Rect,
        geo: &Geometry,
        w: f32,
    ) {
        let tab = self.revamp_tab();
        let r = ui
            .interact(
                rect,
                ui.id().with(("catalog_border", split)),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
            .on_hover_text("드래그해서 너비 조절 · 더블클릭하면 기본 너비");
        r.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Other, true, "구획 너비 조절")
        });
        let tone = ui::t(ui);
        ui.painter().vline(
            rect.center().x,
            rect.y_range(),
            Stroke::new(
                1.0_f32,
                if r.hovered() || r.dragged() {
                    ui::accent(ui)
                } else {
                    tone.line
                },
            ),
        );
        let slot = match split {
            Split::Tree => &mut self.catalog.panes.tree[tab],
            Split::Groups => &mut self.catalog.panes.groups[tab],
            Split::List => &mut self.catalog.panes.list[tab],
            Split::Cards => &mut self.catalog.panes.cards,
        };
        if r.double_clicked() {
            *slot = 0.;
        } else if r.dragged() {
            *slot = dragged(split, geo, w, r.drag_delta().x);
        }
    }

    /// Up and down keys walk the memos of the list with the preview.
    pub(super) fn revamp_arrow_keys(&mut self, ui: &egui::Ui, projection: &Projection) {
        if projection.order.is_empty() || self.catalog_selecting() || self.catalog_modal_open() {
            return;
        }
        let ctx = ui.ctx();
        if !ctx.memory(|m| m.has_focus(catalog_list_focus())) || ctx.memory(|m| m.any_popup_open())
        {
            return;
        }
        // Up and down belong to the list: egui would otherwise move the
        // keyboard focus to a neighbouring widget at the end of the frame.
        ctx.memory_mut(|m| {
            m.set_focus_lock_filter(
                catalog_list_focus(),
                egui::EventFilter {
                    tab: false,
                    // ← and → fold and unfold groups (M5.6).
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: false,
                },
            )
        });
        let down = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown));
        let up =
            !down && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp));
        if !(up || down) {
            return;
        }
        // From row to row as they are seen: a memo of a smart folder can be
        // in its own group as well, and the walk goes on where it was picked.
        let mut order: Vec<_> = memo_places(&projection.rows, projection.sections_end)
            .map(|(_, id, place)| (id, place))
            .collect();
        if order.is_empty() {
            order = projection.order.iter().map(|&id| (id, None)).collect();
        }
        let here = self.catalog.revamp.memo_place;
        let at = self.catalog.selected.and_then(|id| {
            order
                .iter()
                .position(|&x| x == (id, here))
                .or_else(|| order.iter().position(|&(x, _)| x == id))
        });
        let next = match at {
            None => 0,
            Some(i) if down => (i + 1).min(order.len() - 1),
            Some(i) => i.saturating_sub(1),
        };
        let (id, place) = order[next];
        self.catalog.selected = Some(id);
        self.catalog.revamp.memo_place = place;
        self.catalog.selected_day = self.data.notes[id].date;
        self.catalog.revamp.scroll_to = Some(ScrollTo::Memo(id));
    }

    /// The pin before a representative memo.
    pub(super) fn revamp_pin_mark(&self, ui: &mut egui::Ui) {
        let (rect, r) = ui.allocate_exact_size(Vec2::splat(16.), Sense::hover());
        icons::paint_icon(ui.painter(), rect.shrink(1.), Icon::Pin, ui::accent(ui));
        r.on_hover_text("대표 메모 — 그룹의 맨 위에 고정돼요");
    }

    pub(super) fn revamp_section_row(&mut self, ui: &mut egui::Ui, section: Section, count: usize) {
        let tab = self.revamp_tab();
        let nav = &self.catalog.nav.views[tab];
        let folded = match section {
            Section::Favorites => nav.fold_favorites,
            Section::Recent => nav.fold_recent,
            Section::Smart => nav.fold_smart,
            Section::Mine => nav.fold_mine,
        };
        let look = self.catalog.revamp.look.clone();
        // The smart sections end in a ＋ that makes a smart folder (M5-1),
        // the program's own also in a gear that says which are listed.
        let plus = matches!(section, Section::Smart | Section::Mine);
        let gear = section == Section::Smart;
        let (r, _) = self.revamp_group_row_reserving(
            ui,
            ui.id().with(("section", section)),
            false,
            Some(!folded),
            section.icon(),
            section.title(),
            (look.view.counts && count > 0 && section != Section::Mine).then(|| count.to_string()),
            &look.group,
            match (gear, plus) {
                (true, _) => 48.,
                (_, true) => 26.,
                _ => 0.,
            },
        );
        let mut listed = None;
        if gear {
            let at = Rect::from_center_size(
                pos2(r.rect.right() - 35., r.rect.center().y),
                Vec2::splat(22.),
            );
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(at));
            let shown = self.catalog.m5.smart_shown();
            icons::small_menu(&mut child, Icon::Settings, "표시할 항목 고르기", |ui| {
                listed = Self::revamp_smart_list(ui, shown);
            });
        }
        let mut hide_smart = false;
        let mut new_mine = false;
        if plus {
            let at = Rect::from_center_size(
                pos2(r.rect.right() - 13., r.rect.center().y),
                Vec2::splat(22.),
            );
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(at));
            if icons::small_icon(
                &mut child,
                Icon::Plus,
                "새 스마트 폴더 — 조건으로 메모를 모아 보는 가상 폴더 (메모는 옮기지 않음)",
            )
            .clicked()
            {
                new_mine = true;
            }
        }
        r.context_menu(|ui| {
            if plus && icons::menu_item(ui, Icon::Plus, "새 스마트 폴더…", None).clicked() {
                new_mine = true;
                ui.close_menu();
            }
            if section == Section::Smart
                && icons::menu_item(ui, Icon::EyeOff, "스마트 그룹 감추기", None)
                    .on_hover_text("보기 메뉴에서 다시 보이게 할 수 있어요")
                    .clicked()
            {
                hide_smart = true;
                ui.close_menu();
            }
        });
        if r.clicked() {
            let nav = self.revamp_nav_mut();
            let fold = match section {
                Section::Favorites => &mut nav.fold_favorites,
                Section::Recent => &mut nav.fold_recent,
                Section::Smart => &mut nav.fold_smart,
                Section::Mine => &mut nav.fold_mine,
            };
            *fold = !*fold;
        }
        if let Some(kind) = listed {
            self.revamp_list_smart(kind);
        }
        if hide_smart {
            self.revamp_nav_mut().smart = false;
        }
        if new_mine {
            self.revamp_new_mine();
        }
    }

    /// Every smart group with a box to list it or not; the one pressed. The
    /// list stays open for the next.
    fn revamp_smart_list(ui: &mut egui::Ui, shown: u32) -> Option<Smart> {
        let mut pressed = None;
        ui.set_max_width(200.);
        ui.spacing_mut().item_spacing.y = 1.;
        let all = Smart::ALL.into_iter().filter(|s| s.listed());
        for kind in all {
            if Some(kind) == Smart::RECENT.first().copied() {
                ui.separator();
            }
            if icons::check_item(ui, kind.icon(), kind.title(), shown & kind.bit() != 0)
                .on_hover_text(kind.rule())
                .clicked()
            {
                pressed = Some(kind);
            }
        }
        pressed
    }

    /// List a smart group, or no longer. The one that is open closes with
    /// it: its group before shows again.
    pub(super) fn revamp_list_smart(&mut self, kind: Smart) -> bool {
        let shown = self.catalog.m5.smart_shown() ^ kind.bit();
        if !self.catalog.m5.show_smart(shown) {
            self.toast = "저장된 보기 설정을 이 버전이 읽을 수 없어 바꿀 수 없어요".into();
            return false;
        }
        if shown & kind.bit() == 0 {
            for open in &mut self.catalog.revamp.smart {
                *open = open.filter(|&s| s != kind);
            }
        }
        self.saving.request();
        true
    }

    /// 이 항목 숨기기, with a way back in its message.
    fn revamp_hide_smart(&mut self, kind: Smart) {
        let was = super::undo::ViewUndo::Smart {
            groups: self.catalog.m5.smart_shown(),
            open: self.catalog.revamp.smart,
        };
        if self.revamp_list_smart(kind) {
            self.toast = format!("‘{}’ 항목을 숨겼어요", kind.title());
            self.revamp_offer(super::undo::ToastAction::View(Box::new(was)));
        }
    }

    /// A user smart folder: its glyph and color, name (★ first when it is a
    /// favorite), and the count of its query (with what the view's filters
    /// leave, when they leave less). Never a drop target.
    pub(super) fn revamp_mine_row(&mut self, ui: &mut egui::Ui, id: u64, count: MineCount) {
        let tab = self.revamp_tab();
        let Some(def) = self.catalog.m5.smart(id).cloned() else {
            return;
        };
        let three = self.catalog.revamp.three[tab];
        let nav = self.catalog.nav.views[tab].sanitized();
        let key = GroupKey::Mine(id);
        let open = self.catalog.revamp.options[tab].open(key, &nav);
        let selected = self.catalog.revamp.mine[tab] == Some(id);
        let look = self.catalog.revamp.look.clone();
        let editable = !self.catalog.m5.read_only();
        let mut act = None;
        ui.horizontal(|ui| {
            ui.add_space(self.revamp_indent(ui, 1));
            let text = match count.base {
                None => Some("—".to_string()),
                Some(n) if look.view.counts => Some(if count.shown != n {
                    format!("{}/{n}", count.shown)
                } else {
                    n.to_string()
                }),
                Some(_) => None,
            };
            let title = if def.favorite {
                format!("★ {}", def.name)
            } else {
                def.name.clone()
            };
            let (r, toggled) = self.revamp_group_row(
                ui,
                ui.id().with(("mine", id)),
                selected,
                (!three && count.base.is_some()).then_some(open),
                super::smart::icon_of(&def),
                &title,
                text,
                &look.group_for(def.color, None),
            );
            // Worked out only while hovering (names of the groups it uses).
            let r = r.on_hover_ui(|ui| {
                let summary = self.revamp_query_summary(&def.query);
                ui.label(match count.base {
                    None => format!("대상 없음 — 조건을 고쳐야 해요\n{summary}"),
                    Some(n) if count.shown != n => format!(
                        "{summary}\n조건에 맞는 메모 {n}개 · 현재 표시 {}개 (추가 필터·검색)",
                        count.shown
                    ),
                    Some(n) => format!("{summary}\n조건에 맞는 메모 {n}개"),
                });
            });
            if r.clicked() {
                if three || count.base.is_none() {
                    self.revamp_select_mine(id);
                } else {
                    if !toggled {
                        self.revamp_select_mine(id);
                    }
                    if toggled || !open {
                        self.catalog.revamp.options[tab].toggle(key, &nav);
                    }
                }
            }
            if r.double_clicked() && editable {
                act = Some(super::smart::MineAct::Edit);
            }
            r.context_menu(|ui| {
                if let Some(a) = super::smart::mine_menu(ui, def.favorite, editable) {
                    act = Some(a);
                }
            });
        });
        if let Some(act) = act {
            self.revamp_mine_act(id, act);
        }
    }

    pub(super) fn revamp_shortcut_row(
        &mut self,
        ui: &mut egui::Ui,
        section: Section,
        key: NodeKey,
    ) {
        let tab = self.revamp_tab();
        let Some(node) = key.location(tab) else {
            return;
        };
        let look = self.catalog.revamp.look.clone();
        let name = self.revamp_key_name(key);
        let path = self.revamp_path(node);
        let selected = self.revamp_scope() == Scope::Group(node);
        let color = match node {
            Location::Folder(Some(f)) => self.revamp_folder_color(f),
            Location::Project(branch) => self.revamp_branch_color(branch),
            _ => None,
        };
        let icon = if tab == FOLDER_TAB {
            Icon::Folder
        } else {
            Icon::Grid
        };
        let mut remove = false;
        ui.horizontal(|ui| {
            ui.add_space(self.revamp_indent(ui, 1));
            let (r, _) = self.revamp_group_row(
                ui,
                ui.id().with(("shortcut", section, key)),
                selected,
                None,
                icon,
                &name,
                None,
                &look.group_for(color, None),
            );
            let r = r.on_hover_text(format!("{path} — 누르면 이 그룹으로 이동해요"));
            if r.clicked() {
                self.revamp_select(node, true);
            }
            r.context_menu(|ui| {
                let (icon, label) = match section {
                    Section::Favorites => (Icon::Star, "즐겨찾기 해제"),
                    _ => (Icon::Close, "최근 목록에서 지우기"),
                };
                if icons::menu_item(ui, icon, label, None).clicked() {
                    remove = true;
                    ui.close_menu();
                }
            });
            // A shortcut is also a drop target for the group it stands for.
            match node {
                Location::Folder(Some(f)) => self.catalog_folder_drop(ui, &r, Some(f)),
                Location::Project(branch) => {
                    if let Some(location) = self
                        .project_branch_location(branch)
                        .filter(|&l| self.valid_project_location(l))
                    {
                        self.catalog_batch_drop(ui, r.rect, DropTarget::Project(location));
                    }
                }
                _ => {}
            }
        });
        if remove {
            match section {
                Section::Favorites => {
                    self.catalog.nav.toggle_favorite(tab, key);
                }
                _ => {
                    self.revamp_nav_mut().recent.retain(|&k| k != key);
                }
            }
            self.saving.request();
        }
    }

    pub(super) fn revamp_smart_row(&mut self, ui: &mut egui::Ui, smart: Smart, count: usize) {
        let tab = self.revamp_tab();
        let three = self.catalog.revamp.three[tab];
        let nav = self.catalog.nav.views[tab].sanitized();
        let key = GroupKey::Smart(smart);
        let open = self.catalog.revamp.options[tab].open(key, &nav);
        let selected = self.catalog.revamp.smart[tab] == Some(smart);
        let look = self.catalog.revamp.look.clone();
        ui.horizontal(|ui| {
            ui.add_space(self.revamp_indent(ui, 1));
            let (r, toggled) = self.revamp_group_row(
                ui,
                ui.id().with(("smart", smart.code())),
                selected,
                (!three).then_some(open),
                smart.icon(),
                smart.title(),
                (look.view.counts && count > 0).then(|| count.to_string()),
                &look.group,
            );
            let r = r.on_hover_text(smart.rule());
            if r.clicked() {
                if three {
                    self.revamp_select_smart(smart);
                } else {
                    if !toggled {
                        self.revamp_select_smart(smart);
                    }
                    if toggled || !open {
                        self.catalog.revamp.options[tab].toggle(key, &nav);
                    }
                }
            }
            // One that only shows while it is open has nothing to hide.
            if self.catalog.m5.smart_shown() & smart.bit() != 0 {
                r.context_menu(|ui| {
                    if icons::menu_item(ui, Icon::EyeOff, "이 항목 숨기기", None).clicked() {
                        self.revamp_hide_smart(smart);
                        ui.close_menu();
                    }
                });
            }
        });
    }

    pub(super) fn revamp_status_row(
        &mut self,
        ui: &mut egui::Ui,
        status: ProjectStatus,
        count: usize,
    ) {
        let tab = self.revamp_tab();
        let folded = self.catalog.nav.views[tab]
            .fold_status
            .contains(&status.code());
        let look = self.catalog.revamp.look.clone();
        let (r, _) = self.revamp_group_row(
            ui,
            ui.id().with(("status", status.code())),
            false,
            Some(!folded),
            Icon::Flag,
            status.title(),
            (look.view.counts && count > 0).then(|| count.to_string()),
            &look.group,
        );
        if r.on_hover_text(format!("프로젝트 상태 ‘{}’", status.title()))
            .clicked()
        {
            let nav = self.revamp_nav_mut();
            if let Some(at) = nav.fold_status.iter().position(|&c| c == status.code()) {
                nav.fold_status.remove(at);
            } else {
                nav.fold_status.push(status.code());
            }
        }
    }

    /// The navigation commands of a group's context menu (favorite, status,
    /// description, path, structure copy, open or close below).
    pub(super) fn revamp_group_menu(&self, ui: &mut egui::Ui, node: Location) -> Option<GroupAct> {
        let tab = self.revamp_tab();
        let key = NodeKey::of_location(node);
        let mut act = None;
        if key != NodeKey::Unfiled {
            let favorite = self.catalog.nav.is_favorite(tab, key);
            if icons::menu_item(
                ui,
                Icon::Star,
                if favorite {
                    "즐겨찾기 해제"
                } else {
                    "즐겨찾기에 추가"
                },
                Some(favorite),
            )
            .clicked()
            {
                act = Some(GroupAct::Favorite);
            }
        }
        if let Location::Project(ProjectBranch::Project(p)) = node {
            act = act.or(self.project_dock_item(ui, p).map(GroupAct::Dock));
            if icons::menu_item(ui, Icon::Palette, "색상 및 스타일", None).clicked() {
                act = Some(GroupAct::Style);
            }
            let current = self.catalog.nav.status(p);
            ui.menu_button("프로젝트 상태", |ui| {
                for status in ProjectStatus::ALL {
                    if icons::menu_item(ui, Icon::Flag, status.title(), Some(status == current))
                        .clicked()
                    {
                        act = Some(GroupAct::Status(status));
                        ui.close_menu();
                    }
                }
            });
        }
        if key != NodeKey::Unfiled
            && icons::menu_item(ui, Icon::Pin, "설명 및 대표 메모", None).clicked()
        {
            act = Some(GroupAct::Note);
        }
        if key != NodeKey::Unfiled && icons::menu_item(ui, Icon::Copy, "경로 복사", None).clicked()
        {
            act = Some(GroupAct::CopyPath);
        }
        if let Some(scope) = super::sort::SortScope::of_location(node) {
            let policy = self.catalog.m5.policy(scope);
            let own = policy != super::sort::SortPolicy::View;
            if icons::menu_item(ui, Icon::Sort, "메모 정렬…", Some(own))
                .on_hover_text(format!(
                    "이 그룹만의 메모 순서 — 지금: {}",
                    policy.summary()
                ))
                .clicked()
            {
                act = Some(GroupAct::Sort);
            }
        }
        if matches!(node, Location::Folder(Some(_)))
            && icons::menu_item(ui, Icon::FolderPlus, "폴더 구조 복제", None)
                .on_hover_text(
                    "하위 폴더 구조와 이름, 색만 새 폴더로 복제해요. 메모는 복제하지 않아요",
                )
                .clicked()
        {
            act = Some(GroupAct::Duplicate);
        }
        if icons::menu_item(ui, Icon::ExpandAll, "하위 모두 펼치기", None).clicked() {
            act = Some(GroupAct::Below(true));
        }
        if icons::menu_item(ui, Icon::CollapseAll, "하위 모두 접기", None).clicked() {
            act = Some(GroupAct::Below(false));
        }
        if act.is_some() {
            ui.close_menu();
        }
        act
    }

    pub(super) fn revamp_group_act(&mut self, ctx: &egui::Context, node: Location, act: GroupAct) {
        let key = NodeKey::of_location(node);
        match act {
            GroupAct::Favorite => self.revamp_toggle_favorite(key),
            GroupAct::Status(status) => {
                if let Location::Project(ProjectBranch::Project(p)) = node {
                    self.revamp_set_status(p, status);
                }
            }
            GroupAct::Note => self.revamp_open_note(key),
            GroupAct::Dock(show) => {
                if let Location::Project(ProjectBranch::Project(p)) = node {
                    self.put_in_project_dock(p, show);
                }
            }
            GroupAct::Style => {
                if let Location::Project(branch) = node {
                    self.catalog.project_branch = Some(branch);
                    self.revamp_open_style_dialog();
                }
            }
            GroupAct::Sort => {
                if let Some(scope) = super::sort::SortScope::of_location(node) {
                    self.revamp_open_sort(scope);
                }
            }
            GroupAct::CopyPath => {
                let path = self.revamp_path(node);
                ctx.copy_text(path.clone());
                self.toast = format!("경로를 복사했어요 · {path}");
            }
            GroupAct::Duplicate => {
                if let Location::Folder(Some(f)) = node {
                    let before = self.catalog.folders.len();
                    if let Some(copy) = self.catalog.duplicate_folder(f) {
                        // Empty copies stay shown this session (M4.5 R07).
                        self.catalog
                            .revamp
                            .fresh_folders
                            .extend(before..self.catalog.folders.len());
                        self.revamp_select(Location::Folder(Some(copy)), true);
                        self.toast = "폴더 구조를 복제했어요 · 메모는 복제하지 않았어요".into();
                        self.saving.request();
                    }
                }
            }
            GroupAct::Below(open) => self.revamp_expand_below(node, open),
        }
    }

    pub(super) fn revamp_toggle_favorite(&mut self, key: NodeKey) {
        if self.catalog.view_read_only() {
            self.toast = "저장된 보기 설정을 이 버전이 읽을 수 없어 바꿀 수 없어요".into();
            return;
        }
        let tab = self.revamp_tab();
        let name = self.revamp_key_name(key);
        self.toast = if self.catalog.nav.toggle_favorite(tab, key) {
            format!("‘{name}’을(를) 즐겨찾기에 추가했어요")
        } else {
            format!("‘{name}’을(를) 즐겨찾기에서 뺐어요")
        };
        self.saving.request();
    }

    /// Active memos of a project, as the project view counts them.
    fn revamp_open_memos(&self, project: usize) -> usize {
        self.data
            .notes
            .iter()
            .enumerate()
            .filter(|(id, n)| {
                n.project == Some(project)
                    && self.visible(*id)
                    && index::bucket(n) == Some(Bucket::Active)
            })
            .count()
    }

    /// Change a project's status. 완료 with memos still open asks first;
    /// memos are never changed.
    pub(super) fn revamp_set_status(&mut self, project: usize, status: ProjectStatus) {
        if self.catalog.view_read_only() {
            self.toast = "저장된 보기 설정을 이 버전이 읽을 수 없어 바꿀 수 없어요".into();
            return;
        }
        if status == ProjectStatus::Done && self.catalog.nav.status(project) != status {
            let open_memos = self.revamp_open_memos(project);
            if open_memos > 0 {
                self.catalog.revamp.status_dialog = Some(StatusDialog {
                    project,
                    open_memos,
                });
                return;
            }
        }
        self.revamp_apply_status(project, status);
    }

    fn revamp_apply_status(&mut self, project: usize, status: ProjectStatus) {
        if !self.catalog_valid_project(Some(project)) {
            self.toast = "프로젝트가 바뀌어 상태를 바꾸지 않았어요".into();
            return;
        }
        let old = self.catalog.nav.set_status(project, status);
        let name = self.data.projects[project].clone();
        self.toast = format!("‘{name}’ 프로젝트 상태 · {}", status.title());
        if old != status {
            // Taken back from the toast (M5.6).
            self.revamp_offer(super::undo::ToastAction::View(Box::new(
                super::undo::ViewUndo::Status {
                    project,
                    status: old,
                },
            )));
        }
        self.saving.request();
    }

    fn revamp_open_note(&mut self, key: NodeKey) {
        if self.catalog.view_read_only() {
            self.toast = "저장된 보기 설정을 이 버전이 읽을 수 없어 바꿀 수 없어요".into();
            return;
        }
        let tab = self.revamp_tab();
        let Some(node) = key.location(tab) else {
            return;
        };
        let note = self
            .catalog
            .nav
            .group_note(key)
            .cloned()
            .unwrap_or_default();
        let index = self.revamp_index();
        let mut members: Vec<(usize, String)> = Vec::new();
        if let Some(group) = index.groups.get(&node) {
            for bucket in [Bucket::Active, Bucket::Completed, Bucket::Wiki] {
                members.extend(
                    group
                        .ids(bucket)
                        .iter()
                        .map(|&id| (id, self.data.notes[id].title.clone())),
                );
            }
        }
        self.catalog.revamp.note_dialog = Some(NoteDialog {
            key,
            text: note.text,
            pinned: note.pinned,
            members,
        });
    }

    /// The memo of the row to (un)pin in its group.
    pub(super) fn revamp_toggle_pin(&mut self, node: Location, id: usize) {
        if self.catalog.view_read_only() {
            return;
        }
        let key = NodeKey::of_location(node);
        if key == NodeKey::Unfiled {
            return;
        }
        let mut note = self
            .catalog
            .nav
            .group_note(key)
            .cloned()
            .unwrap_or_default();
        note.pinned = if note.pinned == Some(id) {
            None
        } else {
            Some(id)
        };
        self.toast = if note.pinned.is_some() {
            "대표 메모로 정했어요 · 그룹의 맨 위에 보여요".into()
        } else {
            "대표 메모를 해제했어요".into()
        };
        self.catalog.nav.set_group_note(key, note);
        self.saving.request();
    }

    /// New memo of the folder view: in the selected folder when one is
    /// selected and shown, otherwise unfiled (a smart group never forces a
    /// state on it).
    pub(super) fn revamp_new_folder_memo(&mut self) -> usize {
        if let Some(id) = self.revamp_new_smart_memo() {
            return id;
        }
        let hidden = self.catalog_hidden_mask();
        let target = self
            .catalog
            .folder_selected
            .filter(|&f| {
                self.catalog.folders.get(f).is_some_and(|f| !f.deleted)
                    && hidden.get(f) != Some(&true)
            })
            .filter(|_| {
                self.catalog.revamp.smart[FOLDER_TAB].is_none()
                    && self.catalog.revamp.mine[FOLDER_TAB].is_none()
            });
        let id = self.add_note(None);
        if let Some(f) = target {
            self.catalog.assign_notes(&[id], Some(f));
            self.catalog.folders[f].open = true;
        } else {
            self.catalog.revamp.folder_unfiled_open = true;
        }
        self.catalog.selected = Some(id);
        self.catalog.selected_day = None;
        self.catalog.revamp.scroll_to = Some(ScrollTo::Memo(id));
        self.saving.request();
        id
    }

    /// The project-completion warning and the group-note dialog.
    pub(super) fn revamp_nav_dialogs(&mut self, ctx: &egui::Context, index: &Index) {
        if let Some(dialog) = self.catalog.revamp.status_dialog.take() {
            let name = self
                .data
                .projects
                .get(dialog.project)
                .cloned()
                .unwrap_or_default();
            let mut open = true;
            let mut choice = None;
            ui::dialog(
                ctx,
                "catalog_project_done",
                "프로젝트 완료",
                [440., 210.],
                true,
                &mut open,
                |ui| {
                    ui.label(RichText::new(format!("‘{name}’을(를) 완료로 바꿔요")).strong());
                    ui.add_space(6.);
                    ui.label(format!(
                        "아직 완료하지 않은 메모 {}개가 있어요. 프로젝트 상태만 ‘완료’로 바꾸고 메모는 그대로 둬요.",
                        dialog.open_memos
                    ));
                    ui.add_space(10.);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icons::icon_button(
                            ui,
                            Icon::Check,
                            "적용 — 프로젝트 상태를 완료로 바꿔요 (메모는 바꾸지 않음)",
                        )
                        .clicked()
                        {
                            choice = Some(true);
                        }
                        if icons::icon_button(ui, Icon::Close, "취소 — 바꾸지 않고 닫아요")
                            .clicked()
                        {
                            choice = Some(false);
                        }
                    });
                },
            );
            match choice {
                Some(true) => self.revamp_apply_status(dialog.project, ProjectStatus::Done),
                Some(false) => {}
                None if open => self.catalog.revamp.status_dialog = Some(dialog),
                None => {}
            }
        }
        if let Some(mut dialog) = self.catalog.revamp.note_dialog.take() {
            let mut open = true;
            let mut done = None;
            let title = self.revamp_key_name(dialog.key);
            ui::dialog(
                ctx,
                "catalog_group_note",
                "설명 및 대표 메모",
                [480., 380.],
                true,
                &mut open,
                |ui| {
                    ui.label(RichText::new(&title).strong());
                    ui.add_space(6.);
                    ui.label("설명");
                    ui.add(
                        egui::TextEdit::multiline(&mut dialog.text)
                            .char_limit(300)
                            .desired_rows(3)
                            .desired_width(f32::INFINITY)
                            .hint_text("짧은 설명 (경로 줄에서 마우스를 올리면 보여요)"),
                    );
                    ui.add_space(8.);
                    ui.label("대표 메모 — 그룹의 맨 위에 고정");
                    let current = dialog
                        .pinned
                        .and_then(|id| dialog.members.iter().find(|(m, _)| *m == id))
                        .map_or_else(|| "없음".to_string(), |(_, t)| shorten(t, 40));
                    egui::ComboBox::from_id_salt("catalog_group_pin")
                        .width(ui.available_width().min(360.))
                        .selected_text(current)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut dialog.pinned, None, "없음");
                            for (id, title) in &dialog.members {
                                ui.selectable_value(
                                    &mut dialog.pinned,
                                    Some(*id),
                                    shorten(title, 40),
                                );
                            }
                        });
                    ui.add_space(12.);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icons::icon_button(ui, Icon::Check, "적용 — 설명과 대표 메모를 저장해요")
                            .clicked()
                        {
                            done = Some(true);
                        }
                        if icons::icon_button(ui, Icon::Close, "취소 — 바꾸지 않고 닫아요")
                            .clicked()
                        {
                            done = Some(false);
                        }
                        if icons::icon_button(
                            ui,
                            Icon::Restore2,
                            "지우기 — 설명과 대표 메모를 비워요 (적용해야 저장)",
                        )
                        .clicked()
                        {
                            dialog.text.clear();
                            dialog.pinned = None;
                        }
                    });
                },
            );
            match done {
                Some(true) => {
                    let mut note = self
                        .catalog
                        .nav
                        .group_note(dialog.key)
                        .cloned()
                        .unwrap_or_default();
                    note.text = dialog.text.trim().to_string();
                    note.pinned = dialog.pinned;
                    if self.catalog.view_read_only() {
                        self.toast =
                            "저장된 보기 설정을 이 버전이 읽을 수 없어 바꿀 수 없어요".into();
                    } else {
                        self.catalog.nav.set_group_note(dialog.key, note);
                        self.toast = "설명과 대표 메모를 저장했어요".into();
                        self.saving.request();
                    }
                }
                Some(false) => {}
                None if open => self.catalog.revamp.note_dialog = Some(dialog),
                None => {}
            }
        }
        self.revamp_delete_dialog(ctx);
        self.revamp_mine_dialogs(ctx, index);
        self.revamp_sort_dialog(ctx);
        self.revamp_rule_dialogs(ctx);
    }

    /// What a folder deletion takes: (folders below, memos of the folder,
    /// memos of the whole branch), live ones only.
    fn revamp_delete_counts(&self, f: usize) -> (usize, usize, usize) {
        let below = Topology::new(&self.catalog.folders).subtree(f);
        let live = |i: &usize| {
            self.data
                .notes
                .get(*i)
                .is_some_and(|n| !n.deleted && !n.purged)
        };
        let direct = self
            .catalog
            .assignments
            .iter()
            .filter(|(i, &a)| a == f && live(i))
            .count();
        let all = self
            .catalog
            .assignments
            .iter()
            .filter(|(i, a)| below.contains(a) && live(i))
            .count();
        (below.len().saturating_sub(1), direct, all)
    }

    /// The confirmation of a folder deletion: what goes where, and cancel
    /// focused so Enter or Esc keep everything (M4.5 R01).
    fn revamp_delete_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.catalog.revamp.delete_dialog.take() else {
            return;
        };
        let f = dialog.folder;
        if self.catalog.folders.get(f).is_none_or(|x| x.deleted) {
            return;
        }
        let name = self.catalog.folders[f].title.clone();
        let (below, direct, all) = self.revamp_delete_counts(f);
        let hidden_below = self.revamp_hidden_below(f);
        let with_notes = dialog.with_notes;
        let mut open = true;
        let mut choice = None;
        ui::dialog(
            ctx,
            "catalog_folder_delete",
            if with_notes {
                "폴더와 메모 삭제"
            } else {
                "폴더 삭제"
            },
            [460., 230.],
            true,
            &mut open,
            |ui| {
                if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                    choice = Some(false);
                }
                ui.label(RichText::new(format!("‘{name}’ 폴더를 삭제해요")).strong());
                ui.add_space(6.);
                if with_notes {
                    ui.label(format!(
                        "하위 폴더 {below}개도 함께 삭제되고, 메모 {all}개는 휴지통으로 옮겨져요. 휴지통에서 메모를 복원하면 폴더도 돌아와요."
                    ));
                    if hidden_below > 0 {
                        ui::hint(
                            ui,
                            format!("숨긴 하위 폴더 {hidden_below}개와 그 메모도 포함돼요"),
                        );
                    }
                } else {
                    ui.label(format!(
                        "메모 {direct}개는 지우지 않고 폴더 분류만 해제되어 미분류로 남아요. 하위 폴더 {below}개는 한 단계 위로 올라가요."
                    ));
                    if hidden_below > 0 {
                        ui::hint(
                            ui,
                            format!("숨긴 하위 폴더 {hidden_below}개는 계속 숨겨져요"),
                        );
                    }
                }
                ui::hint(ui, "삭제한 뒤 Ctrl+Z(실행 취소)로 되돌릴 수 있어요");
                ui.add_space(10.);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let delete = icons::icon_button(
                        ui,
                        Icon::Trash,
                        if with_notes {
                            "삭제 — 폴더와 메모를 휴지통으로 옮겨요"
                        } else {
                            "삭제 — 폴더만 지우고 메모는 미분류로 남겨요"
                        },
                    );
                    if delete.clicked() {
                        choice = Some(true);
                    }
                    let cancel = icons::icon_button(ui, Icon::Close, "취소 — 삭제하지 않고 닫아요");
                    if !std::mem::replace(&mut dialog.focused, true) {
                        cancel.request_focus();
                    }
                    if cancel.clicked() {
                        choice = Some(false);
                    }
                });
            },
        );
        match choice {
            Some(true) => self.revamp_delete_folder(f, with_notes),
            Some(false) => {}
            None if open => self.catalog.revamp.delete_dialog = Some(dialog),
            None => {}
        }
    }

    /// Project `source` was merged into `target` (renamed to its name):
    /// its view data follows (the target keeps its own), and nothing keeps
    /// pointing at the source.
    pub(crate) fn catalog_project_merged(&mut self, source: usize, target: usize) {
        self.catalog.nav.merge_project(source, target);
        self.catalog.m5.merge_project(source, target);
        if self.catalog.styles.projects.contains_key(&source) {
            if let Some(style) = self.catalog.styles.projects.remove(&source) {
                self.catalog.styles.projects.entry(target).or_insert(style);
            }
            self.catalog.styles.revision = self.catalog.styles.revision.wrapping_add(1);
        }
        let swap = |b: ProjectBranch| match b {
            ProjectBranch::Project(p) if p == source => ProjectBranch::Project(target),
            other => other,
        };
        self.catalog.project_expanded = self.catalog.project_expanded.drain().map(swap).collect();
        self.catalog.project_branch = self.catalog.project_branch.map(swap);
    }
}

impl App {
    /// Benchmarks: a layout, detailed statistics and a search for the
    /// current view.
    #[cfg(test)]
    pub(crate) fn bench_view(&mut self, layout: u8, details: bool, query: &str) {
        let tab = self.revamp_tab();
        let view = &mut self.catalog.nav.views[tab];
        view.layout = layout;
        view.details = details;
        self.catalog.revamp.query[tab] = query.into();
    }

    /// Benchmarks (M6): the first `count` memos of the view selected (all
    /// of them with `usize::MAX`; none with 0, which ends selecting).
    #[cfg(test)]
    pub(crate) fn bench_select(&mut self, count: usize) {
        if count == 0 {
            self.catalog.selection.clear();
            return;
        }
        let order = self.catalog.revamp.shown_order().to_vec();
        self.catalog.selection.active = true;
        self.catalog.selection.items = order.iter().copied().take(count).collect();
    }

    /// Benchmarks (M6): the move dialog for memo 1 with `query` typed
    /// (`None` closes it).
    #[cfg(test)]
    pub(crate) fn bench_picker(&mut self, query: Option<&str>) {
        match query {
            None => self.catalog.revamp.picker = None,
            Some(q) => {
                if self.catalog.revamp.picker.is_none() {
                    self.revamp_open_picker(vec![1]);
                }
                if let Some(p) = self.catalog.revamp.picker.as_mut() {
                    p.query = q.into();
                }
            }
        }
    }

    /// Benchmarks: the smart group section opened or folded.
    #[cfg(test)]
    pub(crate) fn bench_smart(&mut self, open: bool) {
        let tab = self.revamp_tab();
        self.catalog.nav.views[tab].fold_smart = !open;
    }

    /// Benchmarks: (index builds, projection builds) so far.
    #[cfg(test)]
    pub(crate) fn bench_counters(&self) -> (u64, u64) {
        (
            self.catalog.revamp.index_epoch(),
            self.catalog.revamp.projection_builds,
        )
    }

    /// Benchmarks: work out the current view's projection (no drawing).
    #[cfg(test)]
    pub(crate) fn bench_projection(&mut self) {
        self.revamp_projection(Local::now().date_naive());
    }

    /// Benchmarks: the 중요 filter of the current view.
    #[cfg(test)]
    pub(crate) fn bench_starred(&mut self, on: bool) {
        let tab = self.revamp_tab();
        self.catalog.nav.views[tab].starred = on;
    }

    /// Benchmarks: every project status in use.
    #[cfg(test)]
    pub(crate) fn bench_statuses(&mut self) {
        for p in 0..self.data.projects.len() {
            self.catalog
                .nav
                .set_status(p, ProjectStatus::ALL[p % ProjectStatus::ALL.len()]);
        }
        self.catalog.nav.views[PROJECT_TAB].fold_status.clear();
    }
}

impl Catalog {
    /// A copy of the live folder `f` and the live folders below it: titles,
    /// hierarchy, open state and their own styles; new IDs, no memos and no
    /// hide marks. Returns the copy's ID.
    pub(crate) fn duplicate_folder(&mut self, f: usize) -> Option<usize> {
        let top = Topology::new(&self.folders);
        if !top.live(f) {
            return None;
        }
        let mut new_id = HashMap::new();
        let hidden = top.effective(&self.hidden_folders);
        for old in top.subtree(f) {
            if hidden[old] {
                continue;
            }
            let id = self.folders.len();
            let source = &self.folders[old];
            let (title, parent) = if old == f {
                (format!("{} 사본", source.title), top.parent(f))
            } else {
                (
                    source.title.clone(),
                    top.parent(old).and_then(|p| new_id.get(&p).copied()),
                )
            };
            let open = source.open;
            self.folders.push(Folder {
                title,
                parent,
                open,
                deleted: false,
            });
            if let Some(style) = self.styles.folders.get(&old).cloned() {
                self.styles.folders.insert(id, style);
                self.styles.revision = self.styles.revision.wrapping_add(1);
            }
            new_id.insert(old, id);
        }
        new_id.get(&f).copied()
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    fn panes() -> CatalogPanes {
        CatalogPanes::default()
    }

    fn full(w: f32) -> Rect {
        Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(w, 600.))
    }

    #[test]
    fn panes_keep_their_minimums_and_fold_the_preview_when_narrow() {
        for tab in [PROJECT_TAB, FOLDER_TAB] {
            let two = geometry(full(1000.), nav::LAYOUT_TWO, &panes(), tab);
            assert_eq!(two.tree.unwrap().width(), 380.);
            assert_eq!(two.preview.unwrap().width(), 1000. - 380. - GAP);
            assert!(!two.folded);
            let narrow = geometry(full(400.), nav::LAYOUT_TWO, &panes(), tab);
            assert!(narrow.folded && narrow.preview.is_none());
            assert_eq!(narrow.tree.unwrap().width(), 400.);
            let three = geometry(full(1200.), nav::LAYOUT_THREE, &panes(), tab);
            let (g, l, p) = (
                three.tree.unwrap().width(),
                three.list.unwrap().width(),
                three.preview.unwrap().width(),
            );
            assert!(g >= TREE_MIN && l >= LIST_MIN && p >= PREVIEW_MIN);
            assert!((g + l + p + 2. * GAP - 1200.).abs() < 0.5);
            let middle = geometry(full(500.), nav::LAYOUT_THREE, &panes(), tab);
            assert!(middle.folded && middle.preview.is_none() && middle.list.is_some());
            assert!(middle.list.unwrap().width() >= LIST_MIN);
            let tiny = geometry(full(300.), nav::LAYOUT_THREE, &panes(), tab);
            assert!(tiny.list.is_none() && tiny.folded);
            let tree = geometry(full(1200.), nav::LAYOUT_TREE, &panes(), tab);
            assert!(tree.folded && tree.preview.is_none());
        }
    }

    #[test]
    fn stored_widths_are_clamped_and_dragging_keeps_every_pane() {
        let mut stored = panes();
        stored.tree = [5000., 90.];
        let g = geometry(full(1000.), nav::LAYOUT_TWO, &stored, PROJECT_TAB);
        assert_eq!(g.tree.unwrap().width(), 1000. - GAP - PREVIEW_MIN);
        let g = geometry(full(1000.), nav::LAYOUT_TWO, &stored, FOLDER_TAB);
        assert_eq!(g.tree.unwrap().width(), TREE_MIN);
        assert_eq!(dragged(Split::Tree, &g, 1000., -500.), TREE_MIN);
        assert_eq!(
            dragged(Split::Tree, &g, 1000., 5000.),
            1000. - GAP - PREVIEW_MIN
        );
        let g3 = geometry(full(1200.), nav::LAYOUT_THREE, &panes(), FOLDER_TAB);
        let groups = dragged(Split::Groups, &g3, 1200., 4000.);
        assert!(groups + g3.list_width + PREVIEW_MIN + 2. * GAP <= 1200. + 0.5);
        let list = dragged(Split::List, &g3, 1200., 4000.);
        assert!(g3.groups_width + list + PREVIEW_MIN + 2. * GAP <= 1200. + 0.5);
        assert_eq!(dragged(Split::List, &g3, 1200., -4000.), LIST_MIN);
        assert_eq!(
            CatalogPanes {
                tree: [f32::NAN, -3.],
                folder_share: 7.,
                ..panes()
            }
            .sanitized(),
            panes()
        );
        let top = shelf(500., 0.);
        assert!((top - (500. - GAP) * FOLDER_SHARE).abs() < 0.5);
        assert!(shelf(500., 0.99) <= 500. - GAP - SHELF_MIN + 0.5);
        assert!(shelf(500., 0.01) >= SHELF_MIN - 0.5);
    }

    use super::super::appearance::tests::{app, texts};
    use super::super::projects::ProjectLocation;
    use super::super::revamp::HostView;
    use egui::accesskit::Role;

    pub(crate) fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 20).unwrap()
    }

    /// (label, rectangle) of every accessible node.
    pub(crate) fn named(out: &egui::FullOutput) -> Vec<(Role, String, Rect)> {
        let update = out
            .platform_output
            .accesskit_update
            .as_ref()
            .expect("accesskit is on");
        update
            .nodes
            .iter()
            .map(|(_, node)| {
                let b = node.bounds().unwrap_or_default();
                (
                    node.role(),
                    node.label().unwrap_or_default().to_string(),
                    Rect::from_min_max(
                        pos2(b.x0 as f32, b.y0 as f32),
                        pos2(b.x1 as f32, b.y1 as f32),
                    ),
                )
            })
            .collect()
    }

    pub(crate) fn button(out: &egui::FullOutput, start: &str) -> Rect {
        named(out)
            .into_iter()
            .find(|(role, label, _)| *role == Role::Button && label.starts_with(start))
            .map(|(_, _, r)| r)
            .unwrap_or_else(|| panic!("no button ‘{start}’"))
    }

    pub(crate) fn text_at(out: &egui::FullOutput, text: &str) -> egui::Pos2 {
        texts(out)
            .into_iter()
            .find(|(t, _)| t == text)
            .map(|(_, r)| r.center())
            .unwrap_or_else(|| panic!("no text ‘{text}’"))
    }

    pub(crate) fn run(
        app: &mut App,
        ctx: &egui::Context,
        width: f32,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(width, 800.),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.catalog_ui(ui));
            },
        )
    }

    pub(crate) fn click(app: &mut App, ctx: &egui::Context, width: f32, at: egui::Pos2) {
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        run(
            app,
            ctx,
            width,
            vec![egui::Event::PointerMoved(at), button(true)],
        );
        run(app, ctx, width, vec![button(false)]);
        run(app, ctx, width, vec![]);
    }

    /// What M4 commands must never change: every memo's state and both
    /// memberships.
    pub(crate) type MemoState = (
        bool,
        bool,
        Option<usize>,
        Color32,
        Option<usize>,
        Option<NaiveDate>,
    );

    pub(crate) fn memo_state(app: &App) -> Vec<MemoState> {
        app.data
            .notes
            .iter()
            .enumerate()
            .map(|(id, n)| {
                (
                    n.done,
                    n.wiki,
                    n.project,
                    n.color,
                    app.catalog.assignments.get(&id).copied(),
                    n.date,
                )
            })
            .collect()
    }

    fn branch_stats(projection: &Projection, p: usize) -> super::super::revamp::Stats {
        projection
            .rows
            .iter()
            .find_map(|row| match *row {
                Row::Branch(Location::Project(ProjectBranch::Project(id)), _, stats) if id == p => {
                    Some(stats)
                }
                _ => None,
            })
            .expect("the project row")
    }

    #[test]
    fn new_memos_land_in_the_selected_group_and_never_in_a_smart_one() {
        let mut app = app();
        app.catalog.folder_selected = Some(4);
        let id = app.revamp_new_folder_memo();
        assert_eq!(app.catalog.assignments.get(&id), Some(&4));
        assert_eq!(app.catalog.selected, Some(id));
        app.catalog.revamp.smart[FOLDER_TAB] = Some(Smart::Today);
        let id = app.revamp_new_folder_memo();
        assert_eq!(app.catalog.assignments.get(&id), None, "unfiled");
        app.revamp_hide_folders(&[4]);
        app.catalog.revamp.smart[FOLDER_TAB] = None;
        app.catalog.folder_selected = Some(4);
        let id = app.revamp_new_folder_memo();
        assert_eq!(
            app.catalog.assignments.get(&id),
            None,
            "never into a hidden folder"
        );
        app.catalog.tab = PROJECT_TAB;
        app.catalog.project_branch = Some(ProjectBranch::Project(1));
        let id = app.revamp_new_project_memo();
        assert_eq!(app.data.notes[id].project, Some(1));
        app.catalog.revamp.smart[PROJECT_TAB] = Some(Smart::Starred);
        let id = app.revamp_new_project_memo();
        assert_eq!(app.data.notes[id].project, None, "unfiled");
    }

    #[test]
    fn representative_memos_lead_their_group_and_are_released_when_they_leave() {
        let mut app = app();
        let extra = app.data.notes.len();
        let mut n = Note::new("나중 메모", Some(today()), extra);
        n.created = today().and_hms_opt(8, 0, 0).unwrap();
        app.data.notes.push(n);
        app.catalog.assignments.insert(extra, 0);
        let in_a = |app: &mut App| -> Vec<(usize, bool)> {
            app.revamp_projection(today())
                .1
                .rows
                .iter()
                .filter_map(|r| match *r {
                    Row::Memo(id, _, pinned) if app.catalog.assignments.get(&id) == Some(&0) => {
                        Some((id, pinned))
                    }
                    _ => None,
                })
                .collect()
        };
        assert_eq!(in_a(&mut app), [(0, false), (extra, false)], "newest first");
        app.revamp_toggle_pin(Location::Folder(Some(0)), extra);
        assert_eq!(in_a(&mut app), [(extra, true), (0, false)], "pinned first");
        assert_eq!(
            app.catalog
                .nav
                .group_note(NodeKey::Folder(0))
                .and_then(|n| n.pinned),
            Some(extra)
        );
        // Moved elsewhere: released at the next projection.
        app.catalog_batch_action(vec![extra], BatchAction::Folder(Some(4)));
        app.revamp_projection(today());
        assert!(app.catalog.nav.group_note(NodeKey::Folder(0)).is_none());
        // A memo of a hidden project keeps its mark.
        app.catalog.tab = PROJECT_TAB;
        app.revamp_toggle_pin(Location::Project(ProjectBranch::Project(1)), 2);
        app.extra.hidden_projects.insert(1);
        app.revamp_projection(today());
        assert_eq!(
            app.catalog
                .nav
                .group_note(NodeKey::Project(1))
                .and_then(|n| n.pinned),
            Some(2)
        );
        app.revamp_toggle_pin(Location::Project(ProjectBranch::Project(1)), 2);
        assert!(
            app.catalog.nav.group_note(NodeKey::Project(1)).is_none(),
            "unpinned"
        );
    }

    #[test]
    fn m7_pin_survives_trash_until_purged() {
        let mut a = app();
        let pinned = |a: &App| {
            a.catalog
                .nav
                .group_note(NodeKey::Folder(0))
                .and_then(|n| n.pinned)
        };
        a.revamp_toggle_pin(Location::Folder(Some(0)), 0);
        for deleted in [true, false] {
            a.data.notes[0].deleted = deleted;
            a.revamp_projection(today());
            assert_eq!(pinned(&a), Some(0));
        }
        a.data.notes[0].purged = true;
        a.revamp_projection(today());
        assert_eq!(pinned(&a), None);
    }
    #[test]
    fn duplicating_a_folder_copies_its_structure_and_styles_but_no_memos() {
        let mut app = app();
        app.catalog.set_group_style(
            false,
            1,
            style::GroupStyle {
                color: Some(style::PALETTE[5]),
                ..Default::default()
            },
        );
        app.revamp_hide_folders(&[3]);
        let memos = memo_state(&app);
        let folders = app.catalog.folders.len();
        let copy = app.catalog.duplicate_folder(0).expect("a copy");
        assert_eq!(copy, folders);
        assert_eq!(
            app.catalog.folders.len(),
            folders + 3,
            "hidden branch skipped"
        );
        let added: Vec<_> = app.catalog.folders[folders..]
            .iter()
            .map(|f| (f.title.as_str(), f.parent))
            .collect();
        assert_eq!(
            added,
            [("A 사본", None), ("B", Some(copy)), ("B1", Some(copy + 1)),]
        );
        assert_eq!(
            app.catalog
                .styles
                .folders
                .get(&(copy + 1))
                .and_then(|s| s.color),
            Some(style::PALETTE[5])
        );
        assert!(
            !app.catalog.hidden_folders.contains(&(copy + 3)),
            "no hide marks"
        );
        assert_eq!(memo_state(&app), memos, "no memo copied or moved");
        assert_eq!(
            app.revamp_path(Location::Folder(Some(copy + 2))),
            "A 사본 / B / B1"
        );
        assert_eq!(
            app.revamp_path(Location::Project(ProjectBranch::Folder(0))),
            "알파 / 알파 하위"
        );
        assert!(app.catalog.duplicate_folder(999).is_none());
    }

    #[test]
    fn arrow_keys_walk_the_list_with_the_preview() {
        let mut app = app();
        let ctx = egui::Context::default();
        run(&mut app, &ctx, 1200., vec![]);
        let order = app.catalog.selection_order.clone();
        assert!(order.len() >= 3);
        ctx.memory_mut(|m| m.request_focus(catalog_list_focus()));
        run(&mut app, &ctx, 1200., vec![]);
        let key = |key| {
            vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }]
        };
        run(&mut app, &ctx, 1200., key(egui::Key::ArrowDown));
        assert_eq!(app.catalog.selected, Some(order[0]));
        run(&mut app, &ctx, 1200., key(egui::Key::ArrowDown));
        run(&mut app, &ctx, 1200., key(egui::Key::ArrowDown));
        assert_eq!(app.catalog.selected, Some(order[2]));
        run(&mut app, &ctx, 1200., key(egui::Key::ArrowUp));
        assert_eq!(app.catalog.selected, Some(order[1]));
        // While selecting several the keys are the selection's: since
        // M5.6 (M4.5 U16) ↓ moves its cursor (shown by the preview) and
        // never changes what is selected; Space and Shift do that.
        app.catalog.selection.active = true;
        app.catalog.selection.items.insert(order[0]);
        run(&mut app, &ctx, 1200., key(egui::Key::ArrowDown));
        assert_eq!(app.catalog.selected, Some(order[2]));
        assert_eq!(
            app.catalog.selection.items,
            HashSet::from([order[0]]),
            "the selection stays"
        );
    }

    #[test]
    fn w01_completing_a_project_with_open_memos_asks_and_never_changes_memos() {
        let mut app = app();
        app.catalog.tab = PROJECT_TAB;
        let memos = memo_state(&app);
        app.revamp_set_status(0, ProjectStatus::Hold);
        assert_eq!(
            app.catalog.nav.status(0),
            ProjectStatus::Hold,
            "no question for 보류"
        );
        app.revamp_set_status(0, ProjectStatus::Done);
        let dialog = app
            .catalog
            .revamp
            .status_dialog
            .as_ref()
            .expect("asked first");
        assert_eq!((dialog.project, dialog.open_memos), (0, 2));
        assert_eq!(app.catalog.nav.status(0), ProjectStatus::Hold);
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        run(&mut app, &ctx, 1200., vec![]);
        let out = run(&mut app, &ctx, 1200., vec![]);
        assert!(texts(&out)
            .iter()
            .any(|(t, _)| t.contains("완료하지 않은 메모 2개")));
        let cancel = button(&out, "취소 — 바꾸지 않고 닫아요").center();
        click(&mut app, &ctx, 1200., cancel);
        assert!(app.catalog.revamp.status_dialog.is_none());
        assert_eq!(
            app.catalog.nav.status(0),
            ProjectStatus::Hold,
            "cancel keeps"
        );
        app.revamp_set_status(0, ProjectStatus::Done);
        let out = run(&mut app, &ctx, 1200., vec![]);
        let ok = button(&out, "적용 — 프로젝트 상태를 완료로").center();
        click(&mut app, &ctx, 1200., ok);
        assert_eq!(app.catalog.nav.status(0), ProjectStatus::Done);
        assert_eq!(memo_state(&app), memos, "memos are never completed for it");
        // A project whose memos are all done needs no question.
        app.done_at(2, None, true);
        app.revamp_set_status(1, ProjectStatus::Done);
        assert!(app.catalog.revamp.status_dialog.is_none());
        assert_eq!(app.catalog.nav.status(1), ProjectStatus::Done);
        // Statuses group the projects; 보관 starts folded.
        app.revamp_set_status(1, ProjectStatus::Archived);
        let (_, projection) = app.revamp_projection(today());
        let headers: Vec<_> = projection
            .rows
            .iter()
            .filter_map(|r| match *r {
                Row::Status(s, n) => Some((s, n)),
                _ => None,
            })
            .collect();
        assert_eq!(
            headers,
            [(ProjectStatus::Done, 1), (ProjectStatus::Archived, 1)]
        );
        assert!(
            !projection.rows.iter().any(|r| matches!(
                r,
                Row::Branch(Location::Project(ProjectBranch::Project(1)), ..)
            )),
            "the archived project is folded"
        );
    }

    #[test]
    fn w02_project_statistics_count_whole_memos_and_leave_wiki_out() {
        let mut app = App::sample(today());
        app.data.projects = vec!["알파".into(), "빈 프로젝트".into()];
        app.extra.hidden_projects.clear();
        app.extra.deleted_projects.clear();
        app.catalog.project_folders.clear();
        app.data.notes = (0..10)
            .map(|id| {
                let mut n = Note::new(&format!("메모 {id}"), None, id);
                n.created = today().and_hms_opt(9, 0, 0).unwrap();
                n.project = Some(0);
                n
            })
            .collect::<Vec<_>>()
            .into();
        // Active 0..3, completed 3..5, wiki 5..9 (8 is also done), 9 trashed.
        for id in 3..5 {
            app.data.notes[id].done = true;
        }
        for id in 5..9 {
            app.data.notes[id].wiki = true;
        }
        app.data.notes[8].done = true;
        app.data.notes[9].deleted = true;
        app.data.notes[0].date = Some(today() - chrono::Duration::days(2));
        app.data.notes[3].date = Some(today() - chrono::Duration::days(2));
        app.catalog.tab = PROJECT_TAB;
        let (_, projection) = app.revamp_projection(today());
        let stats = branch_stats(&projection, 0);
        assert_eq!(
            (stats.done, stats.total, stats.wiki, stats.overdue),
            (2, 5, 4, 1),
            "2 of 5 done, wiki apart, one late memo (a late completed one is not)"
        );
        assert_eq!(
            super::super::projects::project_count_text(&stats, true, true).as_deref(),
            Some("2/5 · 40% · 기한 초과 1")
        );
        assert_eq!(
            super::super::projects::project_count_text(&stats, true, false).as_deref(),
            Some("2/5")
        );
        let empty = branch_stats(&projection, 1);
        assert_eq!(
            super::super::projects::project_count_text(&empty, true, true).as_deref(),
            Some("—")
        );
        // Filters change what rows count, never the project's progress.
        app.catalog.nav.views[PROJECT_TAB].starred = true;
        let (_, filtered) = app.revamp_projection(today());
        let again = branch_stats(&filtered, 0);
        assert_eq!((again.done, again.total, again.count), (2, 5, 0));
    }

    #[test]
    fn w03_selection_follows_the_logical_order_and_never_completes() {
        let mut app = app();
        app.done_at(1, None, true);
        let (_, projection) = app.revamp_projection(today());
        let order = projection.order.clone();
        assert!(
            !order.contains(&1),
            "a folded completed memo is not in the list"
        );
        let before = memo_state(&app);
        let selection = &mut app.catalog.selection;
        selection.click(order[0], &order, egui::Modifiers::CTRL);
        selection.click(order[2], &order, egui::Modifiers::SHIFT);
        assert_eq!(
            selection.items,
            order[0..=2].iter().copied().collect::<HashSet<_>>()
        );
        assert_eq!(memo_state(&app), before);
        // Ctrl+A on the list: what is listed, nothing folded.
        let ctx = egui::Context::default();
        app.catalog.selection.clear();
        run(&mut app, &ctx, 1200., vec![]);
        ctx.memory_mut(|m| m.request_focus(catalog_list_focus()));
        run(&mut app, &ctx, 1200., vec![]);
        run(
            &mut app,
            &ctx,
            1200.,
            vec![egui::Event::Key {
                key: egui::Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::CTRL,
            }],
        );
        assert!(app.catalog.selection.active);
        assert_eq!(
            app.catalog.selection.items,
            order.iter().copied().collect::<HashSet<_>>()
        );
        assert_eq!(memo_state(&app), before);
        // While selecting, the completion checks are off (W03 / SPEC 4).
        assert!(!app.catalog.selection.items.contains(&1));
    }

    #[test]
    fn w04_folder_and_project_moves_undo_and_redo_independently() {
        let mut app = app();
        let links = app.data.links.clone();
        let dates: Vec<_> = app.data.notes.iter().map(|n| (n.date, n.created)).collect();
        app.catalog_batch_action(vec![5, 3], BatchAction::Folder(Some(4)));
        app.catalog_batch_action(vec![5, 3], BatchAction::Project(Some(1)));
        assert_eq!(app.catalog.assignments.get(&5), Some(&4));
        assert_eq!(app.data.notes[5].project, Some(1));
        assert_eq!(
            app.catalog.nav.targets,
            [NodeKey::Project(1), NodeKey::Folder(4)],
            "recent destinations"
        );
        app.catalog_history(false);
        assert_eq!(app.data.notes[5].project, None, "the project move undone");
        assert_eq!(app.catalog.assignments.get(&5), Some(&4), "the folder kept");
        app.catalog_history(false);
        assert_eq!(app.catalog.assignments.get(&5), None);
        assert_eq!(
            app.catalog.assignments.get(&3),
            Some(&3),
            "back where it was"
        );
        app.catalog_history(true);
        app.catalog_history(true);
        assert_eq!(app.catalog.assignments.get(&3), Some(&4));
        assert_eq!(app.data.notes[3].project, Some(1));
        assert_eq!(app.data.links, links);
        assert_eq!(
            app.data
                .notes
                .iter()
                .map(|n| (n.date, n.created))
                .collect::<Vec<_>>(),
            dates
        );
        // Unfiling from a memo row goes through the same undoable path.
        app.catalog_batch_action(vec![3], BatchAction::Folder(None));
        assert_eq!(app.catalog.assignments.get(&3), None);
        app.catalog_history(false);
        assert_eq!(app.catalog.assignments.get(&3), Some(&4));
    }

    #[test]
    fn w05_search_sort_hiding_and_manual_order_only_touch_what_shows() {
        let mut app = app();
        for (title, folder) in [("회의 기록", 0), ("회의 준비", 3), ("자료", 0)] {
            let id = app.data.notes.len();
            let mut n = Note::new(title, Some(today()), id);
            n.created = today().and_hms_opt(12, 0, 0).unwrap();
            app.data.notes.push(n);
            app.catalog.assignments.insert(id, folder);
        }
        app.revamp_hide_folders(&[3]);
        app.catalog.revamp.query[FOLDER_TAB] = "회의".into();
        let (_, projection) = app.revamp_projection(today());
        assert_eq!(projection.order, [6], "C is hidden; only titles that match");
        // A folder found by name shows its own memos.
        app.catalog.revamp.query[FOLDER_TAB] = "b1".into();
        let (folders, order, _, _) = app.revamp_shown(today());
        assert_eq!(folders, [0, 1, 2], "the match and its parents");
        assert_eq!(order, [2]);
        app.catalog.revamp.query[FOLDER_TAB].clear();
        // Names sort the memos of every group; ties by ID.
        app.catalog.nav.views[FOLDER_TAB].sort = 2;
        let (_, projection) = app.revamp_projection(today());
        let in_a: Vec<_> = projection
            .order
            .iter()
            .copied()
            .filter(|id| app.catalog.assignments.get(id) == Some(&0))
            .collect();
        assert_eq!(in_a, [0, 8, 6], "메모 0, 자료, 회의 기록");
        // The manual order wins while it is on, and a reorder of the shown
        // memos keeps the others where they were.
        app.catalog.folder_manual = true;
        app.catalog_reorder(OrderScope::Folder(Some(0)), 0, false, &[8]);
        let manual = app.catalog.manual_order[&OrderScope::Folder(Some(0))].clone();
        assert_eq!(manual, [8, 0, 6]);
        let (_, projection) = app.revamp_projection(today());
        let in_a: Vec<_> = projection
            .order
            .iter()
            .copied()
            .filter(|id| app.catalog.assignments.get(id) == Some(&0))
            .collect();
        assert_eq!(in_a, [8, 0, 6]);
        assert_eq!(app.catalog.assignments.get(&7), Some(&3), "hidden, unmoved");
    }

    #[test]
    fn w06_favorites_recent_expansion_and_empty_folders_survive_a_restart() {
        let mut app = app();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        run(&mut app, &ctx, 1200., vec![]);
        let out = run(&mut app, &ctx, 1200., vec![]);
        let b = text_at(&out, "B");
        click(&mut app, &ctx, 1200., b);
        assert_eq!(app.catalog.folder_selected, Some(1));
        assert_eq!(
            app.catalog.nav.views[FOLDER_TAB].recent,
            [NodeKey::Folder(1)]
        );
        let out = run(&mut app, &ctx, 1200., vec![]);
        // Used less often: by name, behind "더 보기".
        let more = |app: &mut App, name: &str| {
            let out = run(app, &ctx, 1200., vec![]);
            click(app, &ctx, 1200., button(&out, "더 보기").center());
            let out = run(app, &ctx, 1200., vec![]);
            click(app, &ctx, 1200., button(&out, name).center());
        };
        assert!(texts(&out).iter().all(|(t, _)| t != "즐겨찾기"));
        more(&mut app, "즐겨찾기");
        assert!(app.catalog.nav.is_favorite(FOLDER_TAB, NodeKey::Folder(1)));
        let out = run(&mut app, &ctx, 1200., vec![]);
        assert!(texts(&out).iter().any(|(t, _)| t == "즐겨찾기"));
        more(&mut app, "모두 접기");
        assert!(app.catalog.folders.iter().all(|f| !f.open));
        app.revamp_nav_act(super::super::render::NavAct::Empty);
        // The project view: expand everything with the toolbar.
        app.catalog.tab = PROJECT_TAB;
        run(&mut app, &ctx, 1200., vec![]);
        more(&mut app, "모두 펼치기");
        assert!(app
            .catalog
            .project_expanded
            .contains(&ProjectBranch::Folder(0)));
        // Saved and opened again.
        let dir = std::env::temp_dir();
        let json = serde_json::to_vec(&app.snapshot(&dir)).unwrap();
        let saved: crate::storage::Saved = serde_json::from_slice(&json).unwrap();
        let mut again = App::sample(today());
        again.restore(&saved);
        let ctx = egui::Context::default();
        for tab in [FOLDER_TAB, PROJECT_TAB] {
            again.catalog.tab = tab;
            run(&mut again, &ctx, 1200., vec![]);
        }
        assert_eq!(again.catalog.folder_selected, Some(1));
        assert!(again
            .catalog
            .nav
            .is_favorite(FOLDER_TAB, NodeKey::Folder(1)));
        assert_eq!(
            again.catalog.nav.views[FOLDER_TAB].recent,
            [NodeKey::Folder(1)]
        );
        assert!(!again.catalog.nav.views[FOLDER_TAB].show_empty);
        assert!(again.catalog.folders.iter().all(|f| !f.open));
        assert!(again.catalog.project_expanded.is_superset(&HashSet::from([
            ProjectBranch::Project(0),
            ProjectBranch::Folder(0)
        ])));
        // A deleted favorite leaves the list shown; its key stays for undo.
        again.catalog.remove_folder(1);
        again.catalog.tab = FOLDER_TAB;
        let (_, projection) = again.revamp_projection(today());
        assert!(!projection
            .rows
            .iter()
            .any(|r| matches!(r, Row::Shortcut(Section::Favorites, _))));
    }

    #[test]
    fn w07_three_panes_resize_fold_when_narrow_and_remember_widths() {
        let mut app = app();
        app.catalog.nav.views[FOLDER_TAB].layout = nav::LAYOUT_THREE;
        app.catalog.folder_selected = Some(0);
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        run(&mut app, &ctx, 1200., vec![]);
        let out = run(&mut app, &ctx, 1200., vec![]);
        assert!(app.catalog.revamp.three[FOLDER_TAB]);
        assert_eq!(app.catalog.selection_order, [0], "the list shows A's memos");
        let borders: Vec<Rect> = named(&out)
            .into_iter()
            .filter(|(_, label, _)| label == "구획 너비 조절")
            .map(|(_, _, r)| r)
            .collect();
        assert_eq!(borders.len(), 2, "groups | list | preview");
        let first = borders
            .iter()
            .min_by(|a, b| a.left().total_cmp(&b.left()))
            .copied()
            .unwrap();
        let from = first.center();
        let to = from + Vec2::new(60., 0.);
        let press = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        run(
            &mut app,
            &ctx,
            1200.,
            vec![egui::Event::PointerMoved(from), press(from, true)],
        );
        run(
            &mut app,
            &ctx,
            1200.,
            vec![egui::Event::PointerMoved(from + Vec2::new(20., 0.))],
        );
        run(&mut app, &ctx, 1200., vec![egui::Event::PointerMoved(to)]);
        run(&mut app, &ctx, 1200., vec![press(to, false)]);
        let groups = app.catalog.panes.groups[FOLDER_TAB];
        assert!(
            (groups - (first.left() - 8. + 60.)).abs() < 12.,
            "dragged to about +60: {groups} from {}",
            first.left()
        );
        // Remembered on this PC.
        let mut prefs = crate::prefs::Prefs::default();
        prefs.main_widths.catalog = app.catalog.panes;
        assert_eq!(
            crate::prefs::Prefs::from_text(&prefs.to_text())
                .main_widths
                .catalog,
            app.catalog.panes
        );
        // 420 pt: groups and list stay, the preview folds.
        run(&mut app, &ctx, 420., vec![]);
        let out = run(&mut app, &ctx, 420., vec![]);
        assert!(app.catalog.revamp.three[FOLDER_TAB]);
        assert_eq!(
            named(&out)
                .iter()
                .filter(|(_, l, _)| l == "구획 너비 조절")
                .count(),
            1
        );
        // Too narrow for three panes: the tree with memos, nothing lost.
        run(&mut app, &ctx, 300., vec![]);
        run(&mut app, &ctx, 300., vec![]);
        assert!(!app.catalog.revamp.three[FOLDER_TAB]);
        assert!(
            app.catalog.selection_order.contains(&0) && app.catalog.selection_order.contains(&5)
        );
        // The two-pane view's folder | unfiled border moves too.
        app.catalog.nav.views[FOLDER_TAB].layout = nav::LAYOUT_TWO;
        run(&mut app, &ctx, 1200., vec![]);
        let out = run(&mut app, &ctx, 1200., vec![]);
        let shelf = named(&out)
            .into_iter()
            .find(|(_, label, _)| label == "폴더와 미분류 경계")
            .map(|(_, _, r)| r)
            .expect("the folder | unfiled border");
        let from = shelf.center();
        let to = from + Vec2::new(0., 80.);
        run(
            &mut app,
            &ctx,
            1200.,
            vec![egui::Event::PointerMoved(from), press(from, true)],
        );
        run(
            &mut app,
            &ctx,
            1200.,
            vec![egui::Event::PointerMoved(from + Vec2::new(0., 30.))],
        );
        run(&mut app, &ctx, 1200., vec![egui::Event::PointerMoved(to)]);
        run(&mut app, &ctx, 1200., vec![press(to, false)]);
        assert!(app.catalog.panes.folder_share > FOLDER_SHARE);
    }

    #[test]
    fn w08_smart_groups_and_presets_only_change_what_shows() {
        let mut app = app();
        app.data.notes[3].starred = true;
        app.data.notes[4].date = Some(today() - chrono::Duration::days(1));
        app.data.notes[2].wiki = true;
        let before = memo_state(&app);
        app.catalog.nav.views[FOLDER_TAB].layout = nav::LAYOUT_THREE;
        app.catalog.revamp.three[FOLDER_TAB] = true;
        for (smart, expected) in [
            (Smart::Starred, vec![3]),
            (Smart::Overdue, vec![4]),
            (Smart::Wiki, vec![2]),
            (Smart::Unscheduled, vec![]),
        ] {
            app.catalog.revamp.smart[FOLDER_TAB] = Some(smart);
            let (_, projection) = app.revamp_projection(today());
            assert_eq!(projection.order, expected, "{smart:?}");
        }
        // Hidden folders keep their memos out of the folder view's groups.
        app.revamp_hide_folders(&[3]);
        app.catalog.revamp.smart[FOLDER_TAB] = Some(Smart::Starred);
        assert!(app.revamp_projection(today()).1.order.is_empty());
        app.catalog.revamp.smart[FOLDER_TAB] = None;
        for k in 0..nav::BUILTIN.len() {
            app.revamp_nav_act(super::super::render::NavAct::Builtin(k));
            app.revamp_projection(today());
        }
        app.catalog.revamp.preset_name = "내 정리".into();
        app.revamp_nav_act(super::super::render::NavAct::Status(1));
        app.revamp_nav_act(super::super::render::NavAct::SavePreset);
        assert_eq!(app.catalog.nav.presets.len(), 1);
        app.revamp_nav_act(super::super::render::NavAct::Builtin(4));
        assert_eq!(app.catalog.nav.views[FOLDER_TAB].status, 0);
        app.revamp_nav_act(super::super::render::NavAct::Preset(0));
        assert_eq!(
            app.catalog.nav.views[FOLDER_TAB].status, 1,
            "the preset again"
        );
        app.revamp_nav_act(super::super::render::NavAct::DeletePreset(0));
        assert!(app.catalog.nav.presets.is_empty());
        assert_eq!(memo_state(&app), before, "no memo moved, copied or changed");
    }

    #[test]
    fn w09_locked_memos_are_found_by_title_only_and_never_show_their_body() {
        let mut app = app();
        app.data.notes[0].title = "잠금 메모".into();
        app.data.notes[0].body = "비밀 내용".into();
        app.data.notes[0].locked = true;
        app.catalog.revamp.query[FOLDER_TAB] = "비밀".into();
        assert!(!app.revamp_projection(today()).1.order.contains(&0));
        app.catalog.revamp.query[FOLDER_TAB] = "잠금".into();
        assert_eq!(app.revamp_projection(today()).1.order, [0]);
        app.catalog.selected = Some(0);
        let ctx = egui::Context::default();
        run(&mut app, &ctx, 1200., vec![]);
        let out = run(&mut app, &ctx, 1200., vec![]);
        let shown = texts(&out);
        assert!(shown.iter().any(|(t, _)| t == "잠긴 메모예요"));
        assert!(!shown.iter().any(|(t, _)| t.contains("비밀")));
    }

    #[test]
    fn w10_merging_projects_moves_view_data_to_the_target_and_cleans_stale_keys() {
        let mut app = app();
        app.catalog.tab = PROJECT_TAB;
        app.catalog.nav.set_status(1, ProjectStatus::Hold);
        app.catalog
            .nav
            .toggle_favorite(PROJECT_TAB, NodeKey::Project(1));
        app.catalog
            .styles
            .project_colors
            .insert(1, style::PALETTE[3]);
        app.catalog.project_branch = Some(ProjectBranch::Project(1));
        app.catalog
            .project_expanded
            .insert(ProjectBranch::Project(1));
        app.rename_project(1, "알파");
        assert_eq!(app.data.notes[2].project, Some(0));
        assert_eq!(
            app.catalog.nav.status(0),
            ProjectStatus::Hold,
            "the target had none"
        );
        assert_eq!(
            app.catalog.nav.views[PROJECT_TAB].favorites,
            [NodeKey::Project(0)]
        );
        assert_eq!(
            app.catalog.styles.project_colors.get(&0),
            Some(&style::PALETTE[3])
        );
        assert!(!app.catalog.styles.project_colors.contains_key(&1));
        assert_eq!(app.catalog.project_branch, Some(ProjectBranch::Project(0)));
        assert!(app
            .catalog
            .project_expanded
            .contains(&ProjectBranch::Project(0)));
        // The target keeps what it has.
        app.data.projects.push("감마".into());
        app.catalog.nav.set_status(2, ProjectStatus::Waiting);
        app.catalog
            .styles
            .project_colors
            .insert(2, style::PALETTE[9]);
        app.rename_project(2, "알파");
        assert_eq!(app.catalog.nav.status(0), ProjectStatus::Hold);
        assert_eq!(
            app.catalog.styles.project_colors.get(&0),
            Some(&style::PALETTE[3])
        );
        let (_, projection) = app.revamp_projection(today());
        assert!(!projection.rows.iter().any(|r| matches!(
            r,
            Row::Branch(Location::Project(ProjectBranch::Project(1 | 2)), ..)
        )));
    }

    #[test]
    fn w11_resets_and_restores_never_mix_view_data_between_workspaces() {
        let mut a = app();
        a.catalog
            .nav
            .toggle_favorite(FOLDER_TAB, NodeKey::Folder(4));
        a.catalog.nav.set_status(0, ProjectStatus::Waiting);
        a.catalog.revamp.query[FOLDER_TAB] = "메모".into();
        a.catalog.revamp.smart[FOLDER_TAB] = Some(Smart::Today);
        a.clear_catalog_transients();
        assert!(a.catalog.revamp.query[FOLDER_TAB].is_empty());
        assert_eq!(a.catalog.revamp.smart[FOLDER_TAB], None);
        assert!(
            a.catalog.nav.is_favorite(FOLDER_TAB, NodeKey::Folder(4)),
            "data stays"
        );
        let mut b = app();
        b.catalog
            .nav
            .toggle_favorite(FOLDER_TAB, NodeKey::Folder(2));
        let dir = std::env::temp_dir();
        let saved_b = b.snapshot(&dir);
        a.restore(&saved_b);
        assert!(!a.catalog.nav.is_favorite(FOLDER_TAB, NodeKey::Folder(4)));
        assert!(a.catalog.nav.is_favorite(FOLDER_TAB, NodeKey::Folder(2)));
        assert_eq!(a.catalog.nav.status(0), ProjectStatus::Active);
        assert_eq!(a.catalog.view_record(), b.catalog.view_record());
        // A default workspace writes no view record at all.
        let mut fresh = App::sample(today());
        let json = serde_json::to_string(&fresh.snapshot(&dir)).unwrap();
        assert!(!json.contains("catalog_view_v1"));
    }

    #[test]
    fn w12_two_hosts_share_data_but_not_selection_expansion_or_search() {
        let mut app = app();
        app.catalog.tab = PROJECT_TAB;
        let index = app.revamp_index();
        let nav = nav::NavPrefs::default();
        let options = super::super::revamp::Options::default();
        let main_open = HashSet::from([ProjectBranch::Project(0)]);
        let detached_open = HashSet::new();
        let build = |app: &App, index: &Index, host: &HostView| {
            Projection::build(app, index, &nav, &options, host, &BTreeSet::new(), today())
        };
        let none = BTreeSet::new();
        let main = HostView {
            tab: PROJECT_TAB,
            scope: Scope::Group(Location::Project(ProjectBranch::Project(0))),
            expanded: &main_open,
            unfiled_open: false,
            query: "",
            three: true,
            dragging_folder: false,
            keep: None,
            fresh: &none,
            open: &[],
            ranks: None,
            mine: &[],
            sorts: None,
            found: None,
        };
        let detached = HostView {
            tab: PROJECT_TAB,
            scope: Scope::Smart(Smart::Today),
            expanded: &detached_open,
            unfiled_open: false,
            query: "메모 3",
            three: false,
            dragging_folder: false,
            keep: None,
            fresh: &none,
            open: &[],
            ranks: None,
            mine: &[],
            sorts: None,
            found: None,
        };
        assert_eq!(build(&app, &index, &main).order, [0]);
        assert_eq!(build(&app, &index, &detached).order, [3], "its own search");
        // One command on the shared data; both hosts show it next frame.
        app.catalog_move_to_project(&[3], ProjectLocation::root(Some(0)));
        let index = app.revamp_index();
        let main_rows = build(&app, &index, &main);
        assert_eq!(main_rows.order, [0, 3]);
        let detached_rows = build(&app, &index, &detached);
        assert_eq!(detached_rows.order, [3]);
        assert!(
            detached_rows.rows.iter().any(|r| matches!(
                r,
                Row::Branch(Location::Project(ProjectBranch::Project(0)), ..)
            )),
            "found under its new project in the other host"
        );
        assert_eq!(main.expanded, &main_open, "host states are untouched");
        assert!(detached.expanded.is_empty());
    }

    // ── M4.6: requested changes and the M4.5 P1 fixes ──────────────────

    pub(crate) fn key(key: egui::Key) -> Vec<egui::Event> {
        vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]
    }

    fn memo_rows(projection: &Projection) -> Vec<usize> {
        projection
            .rows
            .iter()
            .filter_map(|r| match *r {
                Row::Memo(id, ..) => Some(id),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn collapse_all_in_the_project_view_folds_the_unfiled_memos_and_the_wiki_too() {
        let mut app = app();
        app.catalog.tab = PROJECT_TAB;
        app.data.notes[5].wiki = true;
        app.catalog
            .project_expanded
            .extend([ProjectBranch::Unfiled, ProjectBranch::Project(0)]);
        app.catalog.nav.views[PROJECT_TAB].wiki = true;
        app.catalog.revamp.options[PROJECT_TAB]
            .toggle(GroupKey::Smart(Smart::Today), &nav::NavPrefs::default());
        let before = memo_rows(&app.revamp_projection(today()).1);
        for id in [0, 3, 4, 5] {
            assert!(before.contains(&id), "memo {id} shown before");
        }
        app.revamp_expand_all(false);
        let after = memo_rows(&app.revamp_projection(today()).1);
        assert!(after.is_empty(), "nothing open: {after:?}");
        assert!(app.catalog.project_expanded.is_empty());
        assert!(!app.catalog.nav.views[PROJECT_TAB].wiki);
        // 모두 펼치기 opens the groups again (the wiki section stays folded).
        app.revamp_expand_all(true);
        let opened = memo_rows(&app.revamp_projection(today()).1);
        assert!(opened.contains(&0) && opened.contains(&3) && !opened.contains(&5));
    }

    #[test]
    fn unfiled_memos_come_by_date_by_default() {
        let app = app();
        assert!(app.catalog.nav.views[FOLDER_TAB].dates);
        assert!(app.catalog.nav.views[PROJECT_TAB].dates);
        assert!(nav::NavPrefs::default().dates);
    }

    #[test]
    fn classifying_the_previewed_memo_previews_the_next_one() {
        let mut app = app();
        app.catalog.assignments.remove(&3);
        app.catalog.assignments.remove(&4);
        for folder in &mut app.catalog.folders {
            folder.open = false;
        }
        let (_, order, ..) = app.revamp_shown(today());
        assert_eq!(order, [3, 4, 5], "the unfiled memos");
        app.catalog.selected = Some(4);
        app.revamp_shown(today());
        // Filed into a folder: the next memo takes the preview.
        app.catalog_batch_action(vec![4], BatchAction::Folder(Some(4)));
        app.revamp_shown(today());
        assert_eq!(app.catalog.selected, Some(5));
        // Completed, and the last one: the memo before it.
        app.catalog_batch_action(vec![5], BatchAction::Complete(true));
        app.revamp_shown(today());
        assert_eq!(app.catalog.selected, Some(3));
        // Trashed: none left in the list, the preview closes.
        app.catalog_batch_action(vec![3], BatchAction::Trash);
        app.revamp_shown(today());
        assert_eq!(app.catalog.selected, None);
        // A collapse (nothing about the memo changed): since M5.6 (M4.5
        // R06) the memo is still being read, so the preview stays.
        app.catalog_history(false);
        app.catalog.selected = Some(3);
        app.revamp_shown(today());
        app.catalog.revamp.folder_unfiled_open = false;
        app.revamp_shown(today());
        assert_eq!(app.catalog.selected, Some(3));
    }

    #[test]
    fn trashing_a_folder_memo_from_its_row_menu_can_be_undone() {
        let mut app = app();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        app.catalog.folders[0].open = true;
        let out = run(&mut app, &ctx, 1200., vec![]);
        let row = text_at(&out, "메모 0");
        let secondary = |pressed| egui::Event::PointerButton {
            pos: row,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Default::default(),
        };
        run(
            &mut app,
            &ctx,
            1200.,
            vec![egui::Event::PointerMoved(row), secondary(true)],
        );
        run(&mut app, &ctx, 1200., vec![secondary(false)]);
        let out = run(&mut app, &ctx, 1200., vec![]);
        click(
            &mut app,
            &ctx,
            1200.,
            button(&out, "휴지통으로 이동").center(),
        );
        assert!(app.data.notes[0].deleted, "trashed from the row menu");
        app.catalog_history(false);
        assert!(!app.data.notes[0].deleted, "Ctrl+Z brings it back");
    }

    #[test]
    fn deleting_a_folder_asks_first_and_can_be_undone() {
        let mut app = app();
        let memos = memo_state(&app);
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let ask = |app: &mut App, with_notes| {
            app.catalog.revamp.delete_dialog = Some(DeleteDialog {
                folder: 1,
                with_notes,
                focused: false,
            });
        };
        // Enter goes to the focused cancel; Esc cancels too.
        for cancel in [egui::Key::Enter, egui::Key::Escape] {
            ask(&mut app, true);
            run(&mut app, &ctx, 1200., vec![]);
            let out = run(&mut app, &ctx, 1200., vec![]);
            assert!(texts(&out)
                .iter()
                .any(|(t, _)| t.contains("‘B’ 폴더를 삭제해요")));
            run(&mut app, &ctx, 1200., key(cancel));
            run(&mut app, &ctx, 1200., vec![]);
            assert!(
                app.catalog.revamp.delete_dialog.is_none(),
                "{cancel:?} closes"
            );
            assert!(
                !app.catalog.folders[1].deleted,
                "{cancel:?} keeps the folder"
            );
            assert_eq!(memo_state(&app), memos);
        }
        // Confirmed, memos kept: they become unfiled and B1 moves up to A.
        ask(&mut app, false);
        run(&mut app, &ctx, 1200., vec![]);
        let out = run(&mut app, &ctx, 1200., vec![]);
        click(&mut app, &ctx, 1200., button(&out, "삭제 — ").center());
        assert!(app.catalog.folders[1].deleted);
        assert_eq!(app.catalog.assignments.get(&1), None);
        assert_eq!(app.catalog.folders[2].parent, Some(0));
        // Undo brings the folder, its child and its memo back; redo again.
        app.catalog_history(false);
        assert!(!app.catalog.folders[1].deleted);
        assert_eq!(app.catalog.folders[2].parent, Some(1));
        assert_eq!(memo_state(&app), memos);
        app.catalog_history(true);
        assert!(app.catalog.folders[1].deleted);
        app.catalog_history(false);
        // With the memos: the branch and its memos go to the bin.
        app.revamp_delete_folder(1, true);
        assert!(app.catalog.folders[1].deleted && app.catalog.folders[2].deleted);
        assert!(app.data.notes[1].deleted && app.data.notes[2].deleted);
        app.catalog_history(false);
        assert!(!app.catalog.folders[1].deleted && !app.catalog.folders[2].deleted);
        assert!(!app.data.notes[1].deleted && !app.data.notes[2].deleted);
        assert_eq!(memo_state(&app), memos);
        // Its hide mark and style come back with it.
        app.revamp_hide_folders(&[3]);
        app.catalog.set_group_style(
            false,
            3,
            style::GroupStyle {
                color: Some(style::PALETTE[2]),
                ..Default::default()
            },
        );
        app.revamp_delete_folder(3, false);
        assert!(!app.catalog.hidden_folders.contains(&3));
        app.catalog_history(false);
        assert!(app.catalog.hidden_folders.contains(&3));
        assert!(app.catalog.styles.folders.contains_key(&3));
        // A stale undo is refused: the released memo was filed elsewhere.
        app.catalog_history(true);
        app.catalog.assignments.insert(3, 4);
        app.catalog_history(false);
        assert!(app.catalog.folders[3].deleted, "refused, nothing half done");
    }

    #[test]
    fn navigation_alone_waits_for_a_real_write_the_exit_or_a_minute() {
        let dir = std::env::temp_dir().join(format!("ohmemojang-m46-nav-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut app = app();
        app.prefs.data_path = dir.display().to_string();
        app.autosave(0., true);
        let saved = |dir: &std::path::Path| {
            crate::storage::read(dir)
                .unwrap()
                .unwrap()
                .catalog_view_v1
                .and_then(|v| v.get("folder_nav")?.get("selected").cloned())
                .and_then(|v| serde_json::from_value::<NodeKey>(v).ok())
        };
        let navigate = |app: &mut App, f: usize| {
            app.catalog.nav.views[FOLDER_TAB].selected = Some(NodeKey::Folder(f));
            app.catalog.nav.touch_recent(FOLDER_TAB, NodeKey::Folder(f));
            app.saving.request();
        };
        navigate(&mut app, 3);
        app.autosave(10., false);
        assert_eq!(saved(&dir), None, "navigation alone does not write");
        // It rides along with a real change.
        app.data.notes[5].title = "바뀐 제목".into();
        app.saving.request();
        app.autosave(20., false);
        assert_eq!(saved(&dir), Some(NodeKey::Folder(3)));
        navigate(&mut app, 4);
        app.autosave(30., false);
        assert_eq!(saved(&dir), Some(NodeKey::Folder(3)), "not within a minute");
        app.saving.request();
        app.autosave(85., false);
        assert_eq!(saved(&dir), Some(NodeKey::Folder(4)), "a minute later");
        navigate(&mut app, 0);
        app.autosave(90., true);
        assert_eq!(saved(&dir), Some(NodeKey::Folder(0)), "on exit");
        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn m56_r05_renaming_a_folder_cancels_with_escape_and_refuses_an_empty_name() {
        let mut app = app();
        let ctx = egui::Context::default();
        let rename = |app: &mut App| {
            app.catalog.rename = Some(0);
            app.catalog.rename_focus = true;
            run(app, &ctx, 1200., vec![]);
            run(app, &ctx, 1200., vec![]);
        };
        // Typed, then Esc: the name is as it was.
        rename(&mut app);
        run(
            &mut app,
            &ctx,
            1200.,
            vec![egui::Event::Text("바뀜".into())],
        );
        assert_eq!(
            app.catalog.folders[0].title, "A",
            "nothing before it is confirmed"
        );
        run(&mut app, &ctx, 1200., key(egui::Key::Escape));
        assert_eq!(app.catalog.rename, None);
        assert_eq!(app.catalog.folders[0].title, "A");
        // Emptied, then Enter: refused.
        rename(&mut app);
        run(&mut app, &ctx, 1200., key(egui::Key::Backspace));
        run(&mut app, &ctx, 1200., key(egui::Key::Enter));
        assert_eq!(app.catalog.rename, None);
        assert_eq!(app.catalog.folders[0].title, "A");
        assert!(app.toast.contains("비울 수 없어요"), "{}", app.toast);
        // A name, trimmed.
        rename(&mut app);
        run(
            &mut app,
            &ctx,
            1200.,
            vec![egui::Event::Text(" 자료 ".into())],
        );
        run(&mut app, &ctx, 1200., key(egui::Key::Enter));
        let title = &app.catalog.folders[0].title;
        assert!(
            title.contains("자료") && title.contains('A') && title.trim() == title,
            "typed and trimmed: {title:?}"
        );
    }

    #[test]
    fn m56_r06_folding_the_group_keeps_the_memo_being_read() {
        let mut app = app();
        for f in &mut app.catalog.folders {
            f.open = true;
        }
        app.catalog.selected = Some(2);
        app.revamp_shown(today());
        // B (above B1, memo 2's folder) folds: memo 2 is still read.
        app.catalog.folders[1].open = false;
        let (_, order, ..) = app.revamp_shown(today());
        assert!(!order.contains(&2));
        assert_eq!(app.catalog.selected, Some(2), "still in the preview");
        // Nor does a filter close it; hiding its folder does.
        app.catalog.folders[1].open = true;
        app.revamp_shown(today());
        app.catalog.nav.views[FOLDER_TAB].status = 2;
        app.revamp_shown(today());
        assert_eq!(app.catalog.selected, Some(2));
        app.catalog.hidden_folders.insert(2);
        app.revamp_shown(today());
        assert_eq!(app.catalog.selected, None);
        // The project view: 알파 folded with memo 1 (알파 / 알파 하위).
        app.catalog.nav.views[FOLDER_TAB].status = 0;
        app.catalog.tab = PROJECT_TAB;
        app.catalog
            .project_expanded
            .extend([ProjectBranch::Project(0), ProjectBranch::Folder(0)]);
        app.catalog.selected = Some(1);
        app.revamp_shown(today());
        assert_eq!(app.catalog.selected, Some(1));
        app.catalog
            .project_expanded
            .remove(&ProjectBranch::Project(0));
        app.revamp_shown(today());
        assert_eq!(app.catalog.selected, Some(1), "folded away, still read");
    }

    #[test]
    fn m56_r07_a_new_folder_stays_while_empty_folders_hide() {
        let mut app = app();
        app.catalog.nav.views[FOLDER_TAB].show_empty = false;
        let old = app.catalog.create_folder();
        app.catalog.rename = None;
        app.revamp_act(super::super::render::Act::Tool(
            super::super::render::Tool::NewFolder,
        ));
        let new = app.catalog.folders.len() - 1;
        app.catalog.rename = None;
        let (folders, ..) = app.revamp_shown(today());
        assert!(
            folders.contains(&new),
            "made here this session: shown while empty"
        );
        assert!(!folders.contains(&old), "another empty folder still hides");
    }

    /// Every row of a memo in the list: (title, place), as drawn.
    fn drawn_memos(out: &egui::FullOutput) -> Vec<(usize, egui::Pos2)> {
        let mut all = vec![];
        for s in &out.shapes {
            if let egui::Shape::Text(t) = &s.shape {
                let r = t.galley.mesh_bounds.translate(t.pos.to_vec2());
                let id = t.galley.job.text.strip_prefix("메모 ");
                let id = id.and_then(|id| id.parse().ok());
                if let Some(id) = id.filter(|_| s.clip_rect.contains_rect(r) && r.left() < 500.) {
                    all.push((id, r.center()));
                }
            }
        }
        all
    }

    fn smart_rows(app: &mut App) -> Vec<Smart> {
        let rows = &app.revamp_projection(today()).1.rows;
        let kinds = rows.iter().filter_map(|r| match r {
            Row::Smart(kind, _) => Some(*kind),
            _ => None,
        });
        kinds.collect()
    }

    /// A few smart groups to begin with; the list on the heading and the
    /// menu of an entry say which there are, and it is kept.
    #[test]
    fn the_smart_groups_listed_are_the_users_choice() {
        let mut app = app();
        for n in app.data.notes.iter_mut() {
            n.starred = true;
        }
        app.catalog.nav.views[FOLDER_TAB].fold_smart = false;
        // All six are for today, important, and made today (not listed).
        assert_eq!(smart_rows(&mut app), [Smart::DueToday, Smart::Starred]);
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        run(&mut app, &ctx, 1200., vec![]);
        let out = run(&mut app, &ctx, 1200., vec![]);
        click(
            &mut app,
            &ctx,
            1200.,
            button(&out, "표시할 항목 고르기").center(),
        );
        let boxes = |out: &egui::FullOutput| {
            let all = named(out).into_iter();
            all.filter(|(role, ..)| *role == Role::CheckBox)
                .collect::<Vec<_>>()
        };
        let out = run(&mut app, &ctx, 1200., vec![]);
        let all = boxes(&out);
        let at = |name: &str| all.iter().find(|(_, l, _)| l == name).unwrap().2.center();
        for kind in Smart::ALL.iter().filter(|s| s.listed()) {
            at(kind.title());
        }
        // At once, and the list stays for the next one.
        click(&mut app, &ctx, 1200., at("오늘 만든 메모"));
        let three = [Smart::Today, Smart::DueToday, Smart::Starred];
        assert_eq!(smart_rows(&mut app), three);
        click(&mut app, &ctx, 1200., at("오늘 일정"));
        assert_eq!(smart_rows(&mut app), [Smart::Today, Smart::Starred]);
        // The open one is hidden: its view closes with it, and comes back.
        run(&mut app, &ctx, 1200., key(egui::Key::Escape));
        app.revamp_select_smart(Smart::Starred);
        app.revamp_hide_smart(Smart::Starred);
        assert_eq!(smart_rows(&mut app), [Smart::Today]);
        assert_eq!(
            app.revamp_scope(),
            Scope::Group(Location::Folder(app.catalog.folder_selected))
        );
        assert_eq!(app.catalog_toast_button(), Some("되돌리기"));
        app.catalog_toast_press();
        assert_eq!(app.revamp_scope(), Scope::Smart(Smart::Starred));
        // One that is not listed still shows while it is open (the summary
        // line, the way back).
        app.revamp_list_smart(Smart::Starred);
        app.revamp_select_smart(Smart::Starred);
        assert_eq!(smart_rows(&mut app), [Smart::Starred, Smart::Today]);
        // Kept with the workspace, and by an older version's fields.
        let mut saved = serde_json::Map::new();
        app.catalog.m5.write(&mut saved);
        let read = super::super::m5::M5Store::read(&mut saved);
        assert_eq!(read.smart_shown(), app.catalog.m5.smart_shown());
        // None at all: the heading stays, with its list.
        app.catalog.m5.show_smart(0);
        app.catalog.revamp.smart = [None; 2];
        assert!(smart_rows(&mut app).is_empty());
        let rows = app.revamp_projection(today()).1.rows.clone();
        let heading = |r: &Row| matches!(r, Row::Section(Section::Smart, 0));
        assert!(rows.iter().any(heading));
    }

    /// Whoever chose his 최근 작업 groups before keeps them.
    #[test]
    fn an_earlier_choice_of_recent_groups_is_kept() {
        let mut app = app();
        assert_eq!(app.catalog.m5.smart_shown(), Smart::bits(&Smart::FIRST));
        app.catalog.m5.set_recent(|r| r.shown = 0b0000_1001);
        let shown = app.catalog.m5.smart_shown();
        let has = |s: Smart| shown & s.bit() != 0;
        assert!(has(Smart::RecentOpened) && has(Smart::RecentCompleted));
        assert!(!has(Smart::RecentModified) && has(Smart::Starred));
    }

    /// The arrow keys go on in the list the memo was picked in, not from
    /// the first place it is seen in.
    #[test]
    fn arrow_keys_stay_in_the_smart_folder_or_in_the_group() {
        let mut app = app();
        for n in app.data.notes.iter_mut() {
            n.starred = n.title != "메모 1";
        }
        let nav = &mut app.catalog.nav.views[FOLDER_TAB];
        nav.fold_smart = false;
        nav.layout = nav::LAYOUT_TREE;
        app.catalog.panes.folder_share = 0.8;
        let nav = app.catalog.nav.views[FOLDER_TAB].clone();
        app.catalog.revamp.options[FOLDER_TAB].toggle(GroupKey::Smart(Smart::Starred), &nav);
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        run(&mut app, &ctx, 1200., vec![]);
        for (at, next) in [(0, 2), (1, 1)] {
            let out = run(&mut app, &ctx, 1200., vec![]);
            let rows = drawn_memos(&out);
            let zero: Vec<_> = rows.iter().filter(|(id, _)| *id == 0).collect();
            assert_eq!(zero.len(), 2, "{rows:?}");
            click(&mut app, &ctx, 1200., zero[at].1);
            assert_eq!(app.catalog.selected, Some(0));
            run(&mut app, &ctx, 1200., key(egui::Key::ArrowDown));
            assert_eq!(app.catalog.selected, Some(next), "after row {at}");
            run(&mut app, &ctx, 1200., key(egui::Key::ArrowUp));
            assert_eq!(app.catalog.selected, Some(0));
            run(&mut app, &ctx, 1200., vec![]);
        }
    }

    /// A memo in a smart folder is there twice when its own group is open
    /// as well: a click takes it in both places, and the smart folder stays.
    #[test]
    fn a_click_selects_a_memo_inside_every_smart_folder() {
        for tab in [FOLDER_TAB, PROJECT_TAB] {
            for (layout, width) in [(0, 1300.), (1, 1300.), (2, 1300.), (0, 520.)] {
                for smart in Smart::ALL {
                    let mut app = app();
                    app.catalog.tab = tab;
                    app.catalog.m5.recent = super::super::activity::Recent::all();
                    let now = Local::now().naive_local();
                    let day = now.date();
                    for (i, n) in app.data.notes.iter_mut().enumerate() {
                        n.created = now;
                        n.starred = true;
                        n.date = match smart {
                            Smart::Unscheduled => None,
                            Smart::Overdue => Some(day - chrono::Duration::days(3)),
                            _ => Some(day),
                        };
                        n.done = matches!(smart, Smart::Completed | Smart::RecentCompleted);
                        n.completed = n.done.then_some(now);
                        n.wiki = smart == Smart::Wiki;
                        n.last_accessed_at = Some(now - chrono::Duration::minutes(i as i64));
                        n.content_modified_at = (smart != Smart::Unrecorded).then_some(now);
                        n.membership_changed_at = Some(now);
                        if matches!(smart, Smart::Neglected | Smart::Stale) {
                            n.content_modified_at = Some(now - chrono::Duration::days(200));
                            n.created = now - chrono::Duration::days(200);
                        }
                    }
                    let nav = &mut app.catalog.nav.views[tab];
                    nav.fold_smart = false;
                    nav.layout = layout;
                    (nav.wiki, nav.completed) = (true, true);
                    nav.expanded = (0..2).map(NodeKey::Project).collect();
                    nav.expanded.push(NodeKey::ProjectFolder(0));
                    app.revamp_select_smart(smart);
                    let nav = app.catalog.nav.views[tab].clone();
                    if !app.catalog.revamp.options[tab].open(GroupKey::Smart(smart), &nav) {
                        app.catalog.revamp.options[tab].toggle(GroupKey::Smart(smart), &nav);
                    }
                    let ctx = egui::Context::default();
                    ctx.enable_accesskit();
                    run(&mut app, &ctx, width, vec![]);
                    let out = run(&mut app, &ctx, width, vec![]);
                    let rows = drawn_memos(&out);
                    if smart != Smart::Stickers {
                        assert!(!rows.is_empty(), "{smart:?} {tab} {layout}");
                    }
                    for at in 0..rows.len() {
                        // Selecting may move rows (최근 열어본): look again.
                        app.catalog.selected = None;
                        app.catalog.revamp.peek = false;
                        run(&mut app, &ctx, width, vec![]);
                        let out = run(&mut app, &ctx, width, vec![]);
                        let Some(&(id, pos)) = drawn_memos(&out).get(at) else {
                            continue;
                        };
                        click(&mut app, &ctx, width, pos);
                        let case = format!("{smart:?} tab {tab} layout {layout} row {at}");
                        assert_eq!(app.catalog.selected, Some(id), "{case}");
                        assert_eq!(app.catalog.revamp.smart[tab], Some(smart), "{case}");
                    }
                }
            }
        }
    }
}
