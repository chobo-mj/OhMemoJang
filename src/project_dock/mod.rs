//! The project notebook (프로젝트 수첩): chosen projects with their memos in
//! a small window of its own, which can also stand on the desktop. All that
//! is kept of it is how it looks: the memos in it are the memos themselves.
use crate::catalog::style::{self, ProjectColors};
use crate::catalog::{ProjectBranch, TreeRow};
use crate::{egui, App, Color32, PALETTE};
use egui::{Pos2, Rect, Sense, Vec2};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

mod notebook;
#[cfg(test)]
mod tests;
mod window;
pub(crate) use window::viewport;

/// The color of its cover: that of its tab at the edge of the screen.
pub(crate) const COVER: Color32 = Color32::from_rgb(214, 160, 112);

/// Kept with the settings, under the names the company's own 2.x build gave
/// them: what that one saved is read as well.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Preferences {
    pub open: bool,
    /// A memo is written in right there; else it comes out as a sticker.
    pub inline_edit: bool,
    /// It stands on the desktop.
    pub pinned: bool,
    /// The projects in it.
    #[serde(deserialize_with = "crate::storage::lenient_list")]
    pub projects: BTreeSet<usize>,
    #[serde(deserialize_with = "crate::storage::lenient_list")]
    pub expanded: BTreeSet<ProjectBranch>,
    pub show_completed: bool,
    pub show_completed_projects: bool,
    /// Its place in 2.x: position and size in points of the main monitor.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place: Option<[f32; 4]>,
    /// Its place: pixels of the whole desktop, then its size in points.
    pub at: Option<[f32; 4]>,
    /// How much of it the open memo takes: below the list, and beside it.
    pub split: [f32; 2],
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            open: false,
            inline_edit: true,
            pinned: false,
            projects: Default::default(),
            expanded: Default::default(),
            show_completed: false,
            show_completed_projects: false,
            place: None,
            at: None,
            split: [0.6, 0.58],
        }
    }
}

#[derive(Default)]
pub(crate) struct Dock {
    pub prefs: Preferences,
    /// Its projects are being chosen, from the first tick to the button.
    choosing: bool,
    /// The memo that is open in it.
    selected: Option<usize>,
    /// The list moves to that memo.
    reveal: bool,
    /// The keyboard goes to the title of that memo.
    write_title: bool,
    /// The row clicked last, and when: a second click soon after is still
    /// meant for it, although the memo that opened now lies there.
    clicked: Option<(usize, f64)>,
    /// The find bar over the open memo.
    find: Option<crate::studio::Find>,
    /// It comes to the front.
    focus: bool,
    /// That window, once it stands on the desktop.
    standing: Option<isize>,
    /// When it was last built, and after which input.
    drawn: Option<(f64, u64)>,
    made: crate::studio::edge::Made,
    /// It goes back to where it was as an ordinary window.
    moves: bool,
}

impl Dock {
    /// The memo is open in the notebook.
    pub fn holds(&self, id: usize) -> bool {
        self.prefs.open && self.selected == Some(id)
    }

    /// The memo is open in it, and it has the keyboard.
    #[cfg(feature = "catalog-revamp")]
    pub fn written_in(&self, ctx: &egui::Context, id: usize) -> bool {
        self.holds(id) && ctx.input_for(window::viewport(), |i| i.focused)
    }

    /// Closes the memo if it is open there.
    pub fn let_go(&mut self, id: usize) {
        self.selected = self.selected.filter(|open| *open != id);
    }

    /// Project `source` was merged into `target`.
    pub fn merged(&mut self, source: usize, target: usize) {
        if self.prefs.projects.contains(&source) {
            self.set_project(source, false);
            self.set_project(target, true);
        }
    }

    fn set_project(&mut self, id: usize, show: bool) {
        let branch = ProjectBranch::Project(id);
        if show {
            if self.prefs.projects.insert(id) {
                self.prefs.expanded.insert(branch);
            }
        } else {
            self.prefs.projects.remove(&id);
            self.prefs.expanded.remove(&branch);
        }
    }
}

impl App {
    /// The projects that can be in it: not the hidden and the deleted ones.
    fn dock_projects(&self) -> Vec<usize> {
        let gone = |p: &usize| {
            self.extra.hidden_projects.contains(p) || self.extra.deleted_projects.contains(p)
        };
        (0..self.data.projects.len()).filter(|p| !gone(p)).collect()
    }

    /// The project is in the notebook.
    pub(crate) fn in_project_dock(&self, project: usize) -> bool {
        self.project_dock.prefs.projects.contains(&project)
    }

    fn dock_project_visible(&self, project: usize) -> bool {
        #[cfg(feature = "catalog-revamp")]
        if !self.project_dock.prefs.show_completed_projects && self.dock_project_done(project) {
            return false;
        }
        self.in_project_dock(project)
    }
    /// The memo may be seen and written in here. The list and the open memo
    /// both go by this.
    fn dock_note_available(&self, id: usize) -> bool {
        self.data.notes.get(id).is_some_and(|n| {
            !n.purged
                && self.visible(id)
                && !(n.locked && self.desktop.hide_locked)
                && n.project.is_some_and(|p| self.dock_project_visible(p))
        })
    }

    /// The color chosen for the project, or else one of the memo colors.
    fn dock_project_color(&self, project: usize) -> Color32 {
        let own = self.catalog.project_color(project);
        own.map_or(PALETTE[project % 8], style::rgb)
    }

    pub(crate) fn choose_dock_project(&mut self, project: usize, show: bool) {
        self.project_dock.set_project(project, show);
        self.reconcile_dock_editor();
        self.saving.request();
    }

    /// The line of a project's menu that puts it into the notebook or takes it
    /// out again. Returns what was asked for.
    pub(crate) fn project_dock_item(&self, ui: &mut egui::Ui, project: usize) -> Option<bool> {
        use crate::icons::{menu_item, Icon};
        let there = self.in_project_dock(project);
        let (icon, name) = if there {
            (Icon::EyeOff, "수첩에서 빼기")
        } else {
            (Icon::Detach, "수첩에 띄우기")
        };
        menu_item(ui, icon, name, None).clicked().then_some(!there)
    }

    /// Puts a project into the notebook and shows that, or takes it out.
    pub(crate) fn put_in_project_dock(&mut self, project: usize, show: bool) {
        self.choose_dock_project(project, show);
        if !show {
            return;
        }
        self.project_dock.choosing = false;
        if !self.project_dock.prefs.pinned {
            self.open_project_dock();
        } else {
            // It stands behind the other windows.
            self.toast = "바탕화면의 프로젝트 수첩에 넣었어요".into();
        }
    }

    /// The open memo is closed when it no longer belongs there: it was moved,
    /// hidden or deleted, or is done while done ones are not shown.
    fn reconcile_dock_editor(&mut self) {
        let dock = &self.project_dock;
        let Some(id) = dock.selected else {
            return;
        };
        let stays = dock.prefs.inline_edit
            && self.dock_note_available(id)
            && (dock.prefs.show_completed || !self.data.notes[id].done);
        if !stays {
            self.open_in_dock(None);
        }
    }

    /// Another memo is open there from now on, or none. The one before gets
    /// its first line for a title if it has none, like a sticker.
    fn open_in_dock(&mut self, id: Option<usize>) {
        let dock = &mut self.project_dock;
        if dock.selected == id {
            return;
        }
        dock.find = None;
        if let Some(before) = std::mem::replace(&mut dock.selected, id) {
            self.name_by_first_line(before);
        }
    }

    /// A memo was clicked: it opens right there, or as a sticker.
    fn select_dock_note(&mut self, id: usize) {
        if !self.dock_note_available(id) {
            return;
        }
        if !self.project_dock.prefs.inline_edit {
            self.take_out_dock_note(id);
            return;
        }
        self.open_in_dock(Some(id));
        self.project_dock.reveal = true;
        if self.data.notes[id].locked {
            self.ask_unlock(id, crate::desktop::Unlocked::Here);
        }
        #[cfg(feature = "catalog-revamp")]
        self.revamp_touch_access(id, chrono::Local::now().timestamp() as f64);
    }

    pub(crate) fn close_dock_editor_for(&mut self, id: usize) {
        if self.project_dock.selected == Some(id) {
            self.open_in_dock(None);
        }
    }

    /// The memo comes out as a sticker, and is no longer open in the notebook.
    fn take_out_dock_note(&mut self, id: usize) {
        self.close_dock_editor_for(id);
        self.open_sticker(id, self.completion_day(id, None));
    }

    /// A new memo in a project or a folder of it.
    pub(crate) fn new_dock_memo(&mut self, branch: ProjectBranch) {
        let Some(id) = self.new_memo_in(branch) else {
            return;
        };
        self.project_dock.prefs.expanded.insert(branch);
        if self.project_dock.prefs.inline_edit {
            self.select_dock_note(id);
            self.project_dock.write_title = true;
        } else {
            self.open_sticker(id, None);
        }
    }
}
