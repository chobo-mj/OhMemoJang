//! The toast's button (M5.6). Every undoable command's toast offers
//! 되돌리기 (and an undo's toast 다시 실행), so the mouse can take back what
//! Ctrl+Z can. View changes with no undo of their own — 모두 접기/펼치기, a
//! view preset, a project status — are put back from their toast while it
//! shows. Completing memos (the toolbar, a memo's check) becomes undoable.

use super::batch::Edit;
use super::nav::{NavPrefs, ProjectStatus, Smart};
use super::projects::ProjectBranch;
use super::revamp::Options;
use super::*;
use chrono::NaiveDateTime;

/// A memo's completion: done, when, and its completed days.
pub(super) type DoneState = (
    bool,
    Option<NaiveDateTime>,
    BTreeMap<NaiveDate, NaiveDateTime>,
);

pub(super) fn done_state(note: &Note) -> DoneState {
    (note.done, note.completed, note.occurrence_completed.clone())
}

/// What a toast's button does.
pub(super) enum ToastAction {
    Undo,
    Redo,
    View(Box<ViewUndo>),
}

/// A view change as it was before, to put back.
pub(super) enum ViewUndo {
    /// 모두 접기/펼치기 of a view: its open groups and sections.
    Expansion {
        tab: usize,
        folders: Vec<bool>,
        projects: HashSet<ProjectBranch>,
        statuses: Vec<u8>,
        completed: bool,
        wiki: bool,
        options: Box<Options>,
    },
    /// A preset: the view's settings and look.
    Preset {
        tab: usize,
        nav: Box<NavPrefs>,
        style: Box<style::ViewStyle>,
    },
    /// A project's status.
    Status {
        project: usize,
        status: ProjectStatus,
        completed: Option<chrono::NaiveDateTime>,
    },
    /// The smart groups listed, and the one open in each view.
    Smart {
        groups: u32,
        open: [Option<Smart>; 2],
    },
    /// A view preset that was deleted, and its place.
    PresetGone(usize, Box<super::nav::Preset>),
    /// A rule that was deleted, and its place.
    RuleGone(usize, Box<super::rules::RuleDef>),
    /// A smart folder of the user that was deleted.
    Mine(Box<super::m5::KeptSmart>),
}

impl App {
    /// The toast now shown gets a button.
    pub(super) fn revamp_offer(&mut self, action: ToastAction) {
        self.catalog.revamp.toast_action = Some((self.toast.clone(), action));
    }

    /// The name of the current toast's button, if it has one.
    pub(crate) fn catalog_toast_button(&self) -> Option<&'static str> {
        let (text, action) = self.catalog.revamp.toast_action.as_ref()?;
        (!self.toast.is_empty() && *text == self.toast).then_some(match action {
            ToastAction::Redo => "다시 실행",
            _ => "되돌리기",
        })
    }

    /// Carry out the current toast's button.
    pub(crate) fn catalog_toast_press(&mut self) {
        let Some((text, action)) = self.catalog.revamp.toast_action.take() else {
            return;
        };
        if text != self.toast {
            return;
        }
        match action {
            ToastAction::Undo => self.catalog_history(false),
            ToastAction::Redo => self.catalog_history(true),
            ToastAction::View(undo) => self.revamp_view_undo(*undo),
        }
    }

    /// Record a command already carried out (its edit as undo would see
    /// it), as `catalog_apply_new` does for the ones it carries out.
    pub(super) fn revamp_record(&mut self, edit: Edit) {
        self.catalog.undo.push(edit);
        if self.catalog.undo.len() > 30 {
            self.catalog.undo.remove(0);
        }
        self.catalog.redo.clear();
        self.catalog.revamp.edits = self.catalog.revamp.edits.wrapping_add(1);
        self.revamp_offer(ToastAction::Undo);
        self.catalog_changed();
    }

    /// Complete (or not) one memo from its check, undoably. A period memo
    /// asks which days first: that answer is not recorded.
    pub(crate) fn revamp_done_recorded(&mut self, id: usize, day: Option<NaiveDate>, value: bool) {
        let before = done_state(&self.data.notes[id]);
        self.done_at(id, day, value);
        let after = done_state(&self.data.notes[id]);
        if before == after {
            return;
        }
        let title = self.data.notes[id].title.trim().to_string();
        self.toast = format!(
            "‘{}’ {}",
            if title.is_empty() {
                "제목 없음"
            } else {
                &title
            },
            if after.0 { "완료" } else { "완료 해제" }
        );
        self.revamp_record(Edit::Complete(vec![(id, before, after)]));
    }

    /// 모두 접기/펼치기 with a toast that can put the groups back.
    pub(super) fn revamp_expand_all_undoable(&mut self, open: bool) {
        if self.revamp_searching() {
            self.toast = "검색 중에는 결과 경로가 자동으로 펼쳐져요".into();
            return;
        }
        let tab = self.revamp_tab();
        let nav = &self.catalog.nav.views[tab];
        let undo = ViewUndo::Expansion {
            tab,
            folders: self.catalog.folders.iter().map(|f| f.open).collect(),
            projects: self.catalog.project_expanded.clone(),
            statuses: nav.fold_status.clone(),
            completed: nav.completed,
            wiki: nav.wiki,
            options: Box::new(self.catalog.revamp.options[tab].clone()),
        };
        self.revamp_expand_all(open);
        self.toast = if open {
            "모든 그룹을 펼쳤어요"
        } else {
            "모든 그룹을 접었어요"
        }
        .into();
        self.revamp_offer(ToastAction::View(Box::new(undo)));
    }

    /// What a preset will change, to offer back after it is applied.
    pub(super) fn revamp_preset_undo(&self) -> ToastAction {
        let tab = self.revamp_tab();
        ToastAction::View(Box::new(ViewUndo::Preset {
            tab,
            nav: Box::new(self.catalog.nav.views[tab].clone()),
            style: Box::new(self.catalog.styles.views[tab].clone()),
        }))
    }

    fn revamp_view_undo(&mut self, undo: ViewUndo) {
        let read_only = self.catalog.view_read_only();
        match undo {
            ViewUndo::Expansion {
                tab,
                folders,
                projects,
                statuses,
                completed,
                wiki,
                options,
            } => {
                for (folder, open) in self.catalog.folders.iter_mut().zip(folders) {
                    folder.open = open;
                }
                self.catalog.project_expanded = projects;
                if !read_only {
                    let nav = &mut self.catalog.nav.views[tab];
                    nav.fold_status = statuses;
                    nav.completed = completed;
                    nav.wiki = wiki;
                    self.catalog.nav.revision = self.catalog.nav.revision.wrapping_add(1);
                }
                self.catalog.revamp.options[tab] = *options;
                self.saving.request();
            }
            ViewUndo::Preset { tab, nav, style } => {
                if !read_only {
                    self.catalog.nav.views[tab] = *nav;
                    self.catalog.nav.revision = self.catalog.nav.revision.wrapping_add(1);
                    self.catalog.set_view_style(tab, *style);
                }
            }
            ViewUndo::PresetGone(at, preset) => {
                if !read_only {
                    let presets = &mut self.catalog.nav.presets;
                    presets.insert(at.min(presets.len()), *preset);
                    self.catalog.nav.revision = self.catalog.nav.revision.wrapping_add(1);
                    self.saving.request();
                }
            }
            ViewUndo::RuleGone(at, rule) => {
                if self.catalog.m5.put_rule_back(at, *rule) {
                    self.saving.request();
                }
            }
            ViewUndo::Mine(kept) => {
                if self.catalog.m5.put_smart_back(*kept) {
                    self.saving.request();
                }
            }
            ViewUndo::Smart { groups, open } => {
                if self.catalog.m5.show_smart(groups) {
                    for (now, was) in self.catalog.revamp.smart.iter_mut().zip(open) {
                        *now = now.or(was);
                    }
                    self.saving.request();
                }
            }
            ViewUndo::Status {
                project,
                status,
                completed,
            } => {
                if self.catalog_valid_project(Some(project)) && !read_only {
                    self.catalog.nav.set_status(project, status);
                    self.catalog.nav.completed_projects.remove(&project);
                    if let Some(time) = completed {
                        self.catalog.nav.completed_projects.insert(project, time);
                    }
                    self.saving.request();
                }
            }
        }
        self.catalog.dragging = None;
        self.toast = "되돌렸어요".into();
    }
}

#[cfg(test)]
mod tests {
    use super::super::appearance::tests::app;
    use super::super::batch::Action as BatchAction;
    use super::super::panes::tests::{button, click, memo_state, named, run, text_at};
    use super::*;
    use egui::accesskit::Role;

    /// One frame of the catalog with the app's toast over it.
    fn frame(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) -> egui::FullOutput {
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
                app.message_window(ctx);
            },
        )
    }

    #[test]
    fn u01_a_moves_toast_undoes_it_and_the_undos_toast_redoes_it() {
        let mut app = app();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let memos = memo_state(&app);
        app.catalog_batch_action(vec![5], BatchAction::Folder(Some(1)));
        assert_eq!(app.catalog_toast_button(), Some("되돌리기"));
        frame(&mut app, &ctx, vec![]);
        let out = frame(&mut app, &ctx, vec![]);
        let at = button(&out, "되돌리기").center();
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(
            &mut app,
            &ctx,
            vec![egui::Event::PointerMoved(at), press(true)],
        );
        frame(&mut app, &ctx, vec![press(false)]);
        assert_eq!(memo_state(&app), memos, "the toast's button undid the move");
        assert_eq!(app.catalog_toast_button(), Some("다시 실행"));
        app.catalog_toast_press();
        assert_eq!(app.catalog.assignments.get(&5), Some(&1), "and redid it");
        // Another toast takes the button away.
        app.toast = "다른 알림".into();
        assert_eq!(app.catalog_toast_button(), None);
        app.catalog_toast_press();
        assert_eq!(app.catalog.assignments.get(&5), Some(&1));
    }

    #[test]
    fn u02_completing_from_a_check_or_the_toolbar_can_be_undone() {
        let mut app = app();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let before = done_state(&app.data.notes[5]);
        // The memo's check in the folder view.
        run(&mut app, &ctx, 1200., vec![]);
        let out = run(&mut app, &ctx, 1200., vec![]);
        let y = text_at(&out, "메모 5").y;
        let check = named(&out)
            .into_iter()
            .find(|(role, label, r)| {
                *role == Role::CheckBox && label == "완료" && (r.center().y - y).abs() < 8.
            })
            .expect("memo 5's check")
            .2;
        click(&mut app, &ctx, 1200., check.center());
        assert!(app.data.notes[5].done, "{}", app.toast);
        assert!(app.toast.contains("‘메모 5’ 완료"), "{}", app.toast);
        app.catalog_toast_press();
        assert_eq!(done_state(&app.data.notes[5]), before, "undone");
        // Two memos from the toolbar, one undo.
        let both = (
            done_state(&app.data.notes[4]),
            done_state(&app.data.notes[5]),
        );
        app.catalog_batch_action(vec![4, 5], BatchAction::Complete(true));
        assert!(app.data.notes[4].done && app.data.notes[5].done);
        app.catalog_history(false);
        assert_eq!(
            (
                done_state(&app.data.notes[4]),
                done_state(&app.data.notes[5])
            ),
            both
        );
        // Changed since: the undo refuses rather than half undoing.
        app.catalog_history(true);
        app.data.notes[4].done = false;
        app.catalog_history(false);
        assert!(app.data.notes[5].done, "nothing undone");
        assert!(app.toast.contains("되돌릴 수 없어요"), "{}", app.toast);
    }

    #[test]
    fn u03_collapse_all_a_preset_and_a_status_come_back_from_their_toast() {
        let mut app = app();
        // The project view: some branches open, the completed groups on.
        app.catalog.tab = PROJECT_TAB;
        app.catalog
            .project_expanded
            .extend([ProjectBranch::Project(0), ProjectBranch::Unfiled]);
        app.catalog.nav.views[PROJECT_TAB].completed = true;
        let open = app.catalog.project_expanded.clone();
        app.revamp_expand_all_undoable(false);
        assert!(app.catalog.project_expanded.is_empty());
        assert!(!app.catalog.nav.views[PROJECT_TAB].completed);
        assert_eq!(app.catalog_toast_button(), Some("되돌리기"));
        app.catalog_toast_press();
        assert_eq!(app.catalog.project_expanded, open);
        assert!(app.catalog.nav.views[PROJECT_TAB].completed);
        // The folder view keeps each folder's own state.
        app.catalog.tab = FOLDER_TAB;
        app.catalog.folders[0].open = true;
        app.catalog.folders[1].open = false;
        app.revamp_expand_all_undoable(true);
        assert!(app.catalog.folders.iter().all(|f| f.open));
        app.catalog_toast_press();
        assert!(app.catalog.folders[0].open && !app.catalog.folders[1].open);
        // A preset changes filters, sorting and density; its toast puts
        // them back.
        let nav = app.catalog.nav.views[FOLDER_TAB].clone();
        let look = app.catalog.styles.views[FOLDER_TAB].clone();
        app.revamp_nav_act(super::super::render::NavAct::Builtin(1));
        assert_ne!(app.catalog.nav.views[FOLDER_TAB], nav);
        app.catalog_toast_press();
        assert_eq!(app.catalog.nav.views[FOLDER_TAB], nav);
        assert_eq!(app.catalog.styles.views[FOLDER_TAB], look);
        // A project archived by mistake.
        app.revamp_set_status(0, ProjectStatus::Archived);
        assert_eq!(app.catalog.nav.status(0), ProjectStatus::Archived);
        app.catalog_toast_press();
        assert_eq!(app.catalog.nav.status(0), ProjectStatus::Active);
        assert_eq!(app.toast, "되돌렸어요");
        assert_eq!(app.catalog_toast_button(), None, "once");
    }
}
