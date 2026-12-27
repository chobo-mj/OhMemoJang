//! Keys of the project and folder views as in a file explorer (M5.6),
//! while the list holds the keyboard (or nothing does):
//!
//! - ← from a memo goes up to its group; on a group it folds it, or goes
//!   up to the parent when it is folded already. → unfolds, then goes into
//!   the first group below, or the first memo.
//! - Shift+↑/↓ select a range from the previewed memo (selecting starts by
//!   itself); while selecting, ↑/↓ move the cursor and Space takes the memo
//!   in or out.
//! - Delete sends the previewed memo, or the selected ones, to the bin
//!   (undoable); F2 renames the selected group.

use super::batch::Action as BatchAction;
use super::index::Location;
use super::projects::ProjectBranch;
use super::revamp::{Projection, Row, ScrollTo};
use super::*;

impl App {
    /// The view's keys beyond ↑/↓ (those are `revamp_arrow_keys`).
    pub(super) fn revamp_view_keys(&mut self, ctx: &egui::Context, projection: &Projection) {
        let list = catalog_list_focus();
        let focused = ctx.memory(|m| m.focused());
        if self.catalog_modal_open()
            || self.catalog.dragging.is_some()
            || ctx.memory(|m| m.any_popup_open())
            || !focused.is_none_or(|id| id == list)
        {
            return;
        }
        if focused == Some(list) {
            // The arrows belong to the list: egui must not move the focus.
            ctx.memory_mut(|m| {
                m.set_focus_lock_filter(
                    list,
                    egui::EventFilter {
                        tab: false,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: false,
                    },
                )
            });
        }
        let none = egui::Modifiers::NONE;
        let shift = egui::Modifiers::SHIFT;
        let order = &projection.order;
        let (shift_down, shift_up) = ctx.input_mut(|i| {
            (
                i.consume_key(shift, egui::Key::ArrowDown),
                i.consume_key(shift, egui::Key::ArrowUp),
            )
        });
        if shift_down || shift_up {
            self.revamp_range_key(order, shift_down);
        }
        if self.catalog_selecting() {
            let (down, up, space) = ctx.input_mut(|i| {
                (
                    i.consume_key(none, egui::Key::ArrowDown),
                    i.consume_key(none, egui::Key::ArrowUp),
                    i.consume_key(none, egui::Key::Space),
                )
            });
            if down || up {
                if let Some(id) = Self::step(order, self.catalog.selected, down) {
                    self.revamp_cursor(id);
                }
            }
            if space {
                if let Some(id) = self.catalog.selected.filter(|id| order.contains(id)) {
                    self.catalog
                        .selection
                        .click(id, order, egui::Modifiers::CTRL);
                }
            }
        }
        if !self.revamp_cards_shown() {
            let (left, right) = ctx.input_mut(|i| {
                (
                    i.consume_key(none, egui::Key::ArrowLeft),
                    i.consume_key(none, egui::Key::ArrowRight),
                )
            });
            if left {
                self.revamp_left_key();
            } else if right {
                self.revamp_right_key(projection);
            }
        }
        // A picture picked in the preview, say, is not the memo.
        let in_preview = self.catalog.preview_last && focused.is_none();
        if !in_preview && ctx.input_mut(|i| i.consume_key(none, egui::Key::Delete)) {
            let ids = self.revamp_move_ids();
            if self.catalog.group_last && !self.catalog_selecting() {
                self.revamp_delete_group_key();
            } else if ids.is_empty() {
                self.toast = "휴지통으로 보낼 메모를 먼저 고르세요".into();
            } else {
                self.catalog_batch_action(ids, BatchAction::Trash);
            }
        }
        if ctx.input_mut(|i| i.consume_key(none, egui::Key::F2)) {
            self.revamp_rename_key();
        }
    }

    /// Delete with a group picked last: asks what becomes of its memos.
    fn revamp_delete_group_key(&mut self) {
        match self.revamp_key_group() {
            Some(Location::Folder(Some(folder))) => {
                self.catalog.revamp.delete_dialog = Some(super::panes::DeleteDialog {
                    folder,
                    with_notes: false,
                    focused: false,
                });
            }
            Some(Location::Project(ProjectBranch::Project(p))) => {
                self.extra.delete_project = Some(p);
            }
            _ => self.toast = "지울 메모를 먼저 고르세요".into(),
        }
    }

    /// The memo after (or before) `from` in `order`; the first one when
    /// `from` is not listed.
    fn step(order: &[usize], from: Option<usize>, down: bool) -> Option<usize> {
        let at = from.and_then(|id| order.iter().position(|&x| x == id));
        let next = match at {
            None => 0,
            Some(i) if down => (i + 1).min(order.len().checked_sub(1)?),
            Some(i) => i.saturating_sub(1),
        };
        order.get(next).copied()
    }

    /// The keyboard's memo: previewed and brought into view.
    fn revamp_cursor(&mut self, id: usize) {
        self.catalog.selected = Some(id);
        self.catalog.selected_day = self.data.notes[id].date;
        self.catalog.revamp.scroll_to = Some(ScrollTo::Memo(id));
    }

    /// Shift+↑/↓: select from the anchor (the previewed memo when
    /// selecting starts) to the next memo.
    fn revamp_range_key(&mut self, order: &[usize], down: bool) {
        let Some(target) = Self::step(order, self.catalog.selected, down) else {
            return;
        };
        if !self.catalog.selection.active {
            let start = self
                .catalog
                .selected
                .filter(|id| order.contains(id))
                .unwrap_or(target);
            self.catalog
                .selection
                .click(start, order, egui::Modifiers::CTRL);
        }
        self.catalog
            .selection
            .click(target, order, egui::Modifiers::SHIFT);
        self.revamp_cursor(target);
    }

    /// The selected real group of the view.
    fn revamp_key_group(&self) -> Option<Location> {
        let tab = self.revamp_tab();
        if self.catalog.revamp.smart[tab].is_some() || self.catalog.revamp.mine[tab].is_some() {
            return None;
        }
        if tab == FOLDER_TAB {
            self.catalog
                .folder_selected
                .filter(|&f| self.catalog.folders.get(f).is_some_and(|x| !x.deleted))
                .map(|f| Location::Folder(Some(f)))
        } else {
            self.catalog
                .project_branch
                .filter(|b| matches!(b, ProjectBranch::Project(_) | ProjectBranch::Folder(_)))
                .map(Location::Project)
        }
    }

    fn revamp_group_open(&self, node: Location) -> bool {
        match node {
            Location::Folder(Some(f)) => self.catalog.folders.get(f).is_some_and(|x| x.open),
            Location::Project(branch) => self.catalog.project_expanded.contains(&branch),
            Location::Folder(None) => false,
        }
    }

    fn revamp_set_group_open(&mut self, node: Location, open: bool) {
        match node {
            Location::Folder(Some(f)) => {
                if let Some(folder) = self.catalog.folders.get_mut(f) {
                    folder.open = open;
                    self.saving.request();
                }
            }
            Location::Project(branch) => {
                if open {
                    self.catalog.project_expanded.insert(branch);
                } else {
                    self.catalog.project_expanded.remove(&branch);
                }
            }
            Location::Folder(None) => {}
        }
    }

    /// The group above a group (none for a top folder or a project).
    fn revamp_group_parent(&self, node: Location) -> Option<Location> {
        match node {
            Location::Folder(Some(f)) => self
                .catalog
                .folders
                .get(f)?
                .parent
                .filter(|&p| self.catalog.folders.get(p).is_some_and(|x| !x.deleted))
                .map(|p| Location::Folder(Some(p))),
            Location::Project(ProjectBranch::Folder(f)) => {
                let folder = self.catalog.project_folders.get(f)?;
                let parent = folder.parent.filter(|&p| {
                    p < f
                        && self
                            .catalog
                            .project_folders
                            .get(p)
                            .is_some_and(|x| x.project == folder.project)
                });
                Some(Location::Project(parent.map_or(
                    ProjectBranch::Project(folder.project),
                    ProjectBranch::Folder,
                )))
            }
            _ => None,
        }
    }

    /// The group a memo is in, in the view (none: unfiled).
    fn revamp_memo_group(&self, id: usize) -> Option<Location> {
        if self.revamp_tab() == FOLDER_TAB {
            self.catalog
                .assignments
                .get(&id)
                .copied()
                .filter(|&f| self.catalog.folders.get(f).is_some_and(|x| !x.deleted))
                .map(|f| Location::Folder(Some(f)))
        } else {
            let place = self.project_note_location(id);
            match (place.project, place.folder) {
                (_, Some(f)) => Some(Location::Project(ProjectBranch::Folder(f))),
                (Some(p), None) => Some(Location::Project(ProjectBranch::Project(p))),
                (None, _) => None,
            }
        }
    }

    /// ←: from a memo up to its group; a group folds, then goes up.
    fn revamp_left_key(&mut self) {
        if let Some(id) = self.catalog.selected {
            if let Some(group) = self.revamp_memo_group(id) {
                self.revamp_select(group, true);
                self.catalog.selected = None;
                self.catalog.selected_day = None;
            }
            return;
        }
        let Some(group) = self.revamp_key_group() else {
            return;
        };
        if !self.revamp_searching() && self.revamp_group_open(group) {
            self.revamp_set_group_open(group, false);
        } else if let Some(parent) = self.revamp_group_parent(group) {
            self.revamp_select(parent, true);
        }
    }

    /// →: a folded group unfolds; an open one leads to its first group
    /// below, else its first memo.
    fn revamp_right_key(&mut self, projection: &Projection) {
        let Some(group) = self.revamp_key_group() else {
            return;
        };
        if !self.revamp_searching() && !self.revamp_group_open(group) {
            self.revamp_set_group_open(group, true);
            return;
        }
        let Some(at) = projection.selected_row else {
            return;
        };
        let depth = match projection.rows.get(at) {
            Some(Row::Branch(_, depth, _)) => *depth,
            _ => return,
        };
        // Its rows run until one as shallow as itself: a group below
        // first, else a memo.
        let mut memo = None;
        for row in &projection.rows[at + 1..] {
            match *row {
                Row::Branch(child, d, _) if d > depth => {
                    self.revamp_select(child, true);
                    return;
                }
                Row::Memo(id, d, _) if d > depth => {
                    memo = memo.or(Some(id));
                }
                Row::Group(_, d, _) | Row::Empty(d, _) if d > depth => {}
                _ => break,
            }
        }
        if let Some(id) = memo {
            self.revamp_cursor(id);
            return;
        }
        // Three panes: the memos are in the list.
        if projection.rows.iter().all(|r| !matches!(r, Row::Memo(..))) {
            if let Some(&id) = projection.order.first() {
                self.revamp_cursor(id);
            }
        }
    }

    /// F2: rename the selected folder or project folder. A project is
    /// renamed in the project manager, which opens.
    fn revamp_rename_key(&mut self) {
        match self.revamp_key_group() {
            Some(Location::Folder(Some(f))) => {
                self.catalog.rename = Some(f);
                self.catalog.rename_focus = true;
            }
            Some(Location::Project(ProjectBranch::Folder(f))) => self.rename_project_folder(f),
            Some(Location::Project(ProjectBranch::Project(_))) => {
                self.extra.project_manager = true;
                self.toast = "프로젝트 이름은 프로젝트 관리에서 바꿉니다".into();
            }
            _ => self.toast = "이름을 바꿀 그룹을 먼저 고르세요".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::appearance::tests::app;
    use super::super::panes::tests::{click, memo_state, run, text_at};
    use super::*;

    fn press(key: egui::Key, modifiers: egui::Modifiers) -> Vec<egui::Event> {
        vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }]
    }

    fn started(app: &mut App) -> egui::Context {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        run(app, &ctx, 1200., vec![]);
        ctx
    }

    #[test]
    fn search_navigation_does_not_change_saved_expansion() {
        let mut app = app();
        for f in &mut app.catalog.folders {
            f.open = false;
        }
        app.catalog.revamp.query[FOLDER_TAB] = "메모 2".into();
        app.revamp_select(Location::Folder(Some(2)), true);
        app.revamp_left_key();
        app.revamp_expand_all_undoable(true);
        assert!(app.catalog.folders.iter().all(|f| !f.open));
        app.catalog.tab = PROJECT_TAB;
        app.catalog.project_expanded.clear();
        app.catalog.revamp.query[PROJECT_TAB] = "메모".into();
        app.revamp_select(Location::Project(ProjectBranch::Folder(0)), true);
        app.revamp_expand_below(Location::Project(ProjectBranch::Project(0)), true);
        assert!(app.catalog.project_expanded.is_empty());
        app.catalog.revamp.query[PROJECT_TAB].clear();
        app.revamp_select(Location::Project(ProjectBranch::Folder(0)), true);
        assert!(app
            .catalog
            .project_expanded
            .contains(&ProjectBranch::Project(0)));
    }

    #[test]
    fn k01_left_and_right_fold_unfold_and_walk_the_folders() {
        let mut app = app();
        for f in &mut app.catalog.folders {
            f.open = true;
        }
        let ctx = started(&mut app);
        let out = run(&mut app, &ctx, 1200., vec![]);
        // Memo 2 is in B1 (A / B / B1): ← goes up to B1.
        click(&mut app, &ctx, 1200., text_at(&out, "메모 2"));
        let none = egui::Modifiers::NONE;
        run(&mut app, &ctx, 1200., press(egui::Key::ArrowLeft, none));
        assert_eq!(app.catalog.folder_selected, Some(2));
        assert_eq!(app.catalog.selected, None);
        // B1 is open: ← folds it; ← again goes up to B, then folds B.
        run(&mut app, &ctx, 1200., press(egui::Key::ArrowLeft, none));
        assert!(!app.catalog.folders[2].open);
        run(&mut app, &ctx, 1200., press(egui::Key::ArrowLeft, none));
        assert_eq!(app.catalog.folder_selected, Some(1));
        run(&mut app, &ctx, 1200., press(egui::Key::ArrowLeft, none));
        assert!(!app.catalog.folders[1].open);
        // → unfolds B, then goes into its first folder (B1), then B1's
        // first memo once B1 is open.
        run(&mut app, &ctx, 1200., press(egui::Key::ArrowRight, none));
        assert!(app.catalog.folders[1].open);
        run(&mut app, &ctx, 1200., press(egui::Key::ArrowRight, none));
        assert_eq!(app.catalog.folder_selected, Some(2));
        run(&mut app, &ctx, 1200., press(egui::Key::ArrowRight, none));
        assert!(app.catalog.folders[2].open);
        run(&mut app, &ctx, 1200., press(egui::Key::ArrowRight, none));
        assert_eq!(app.catalog.selected, Some(2), "B1's memo");
    }

    #[test]
    fn k02_shift_arrows_select_a_range_space_toggles_and_delete_bins_them() {
        let mut app = app();
        let ctx = started(&mut app);
        let out = run(&mut app, &ctx, 1200., vec![]);
        let memos = memo_state(&app);
        let order = app.catalog.revamp.shown_order().to_vec();
        assert!(order.len() >= 3, "{order:?}");
        click(
            &mut app,
            &ctx,
            1200.,
            text_at(&out, &format!("메모 {}", order[0])),
        );
        let shift = egui::Modifiers::SHIFT;
        run(&mut app, &ctx, 1200., press(egui::Key::ArrowDown, shift));
        run(&mut app, &ctx, 1200., press(egui::Key::ArrowDown, shift));
        assert!(app.catalog_selecting(), "selecting starts by itself");
        let mut picked: Vec<usize> = app.catalog.selection.items.iter().copied().collect();
        picked.sort_unstable();
        let mut first: Vec<usize> = order[..3].to_vec();
        first.sort_unstable();
        assert_eq!(picked, first);
        // Shift+↑ shrinks it; ↑ moves the cursor, Space takes one out.
        run(&mut app, &ctx, 1200., press(egui::Key::ArrowUp, shift));
        assert_eq!(app.catalog.selection.items.len(), 2);
        run(
            &mut app,
            &ctx,
            1200.,
            press(egui::Key::ArrowUp, egui::Modifiers::NONE),
        );
        assert_eq!(app.catalog.selected, Some(order[0]));
        run(
            &mut app,
            &ctx,
            1200.,
            press(egui::Key::Space, egui::Modifiers::NONE),
        );
        assert_eq!(
            app.catalog
                .selection
                .items
                .iter()
                .copied()
                .collect::<Vec<_>>(),
            [order[1]]
        );
        // Delete bins the selection; one undo brings it back.
        run(
            &mut app,
            &ctx,
            1200.,
            press(egui::Key::Delete, egui::Modifiers::NONE),
        );
        assert!(app.data.notes[order[1]].deleted);
        assert!(!app.data.notes[order[0]].deleted);
        app.catalog_history(false);
        assert_eq!(memo_state(&app), memos);
    }

    #[test]
    fn k03_delete_bins_the_previewed_memo_and_f2_renames_the_group() {
        let mut app = app();
        let ctx = started(&mut app);
        let out = run(&mut app, &ctx, 1200., vec![]);
        click(&mut app, &ctx, 1200., text_at(&out, "메모 5"));
        run(
            &mut app,
            &ctx,
            1200.,
            press(egui::Key::Delete, egui::Modifiers::NONE),
        );
        assert!(app.data.notes[5].deleted, "binned");
        assert_eq!(app.catalog_toast_button(), Some("되돌리기"));
        app.catalog_toast_press();
        assert!(!app.data.notes[5].deleted);
        // F2 renames the selected folder…
        app.catalog.folder_selected = Some(3);
        app.catalog.selected = None;
        run(
            &mut app,
            &ctx,
            1200.,
            press(egui::Key::F2, egui::Modifiers::NONE),
        );
        assert_eq!(app.catalog.rename, Some(3));
        app.catalog.rename = None;
        // …a project folder in the project view; a project opens the
        // project manager.
        app.catalog.tab = PROJECT_TAB;
        app.catalog.project_branch = Some(ProjectBranch::Folder(0));
        run(&mut app, &ctx, 1200., vec![]);
        run(
            &mut app,
            &ctx,
            1200.,
            press(egui::Key::F2, egui::Modifiers::NONE),
        );
        assert_eq!(
            app.catalog.project_folder_rename.as_ref().map(|r| r.0),
            Some(0)
        );
        app.catalog.project_folder_rename = None;
        app.catalog.project_branch = Some(ProjectBranch::Project(0));
        run(
            &mut app,
            &ctx,
            1200.,
            press(egui::Key::F2, egui::Modifiers::NONE),
        );
        assert!(app.extra.project_manager);
    }
}
