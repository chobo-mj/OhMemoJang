use super::projects::ProjectLocation;
use super::*;

#[derive(
    Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, serde::Deserialize, serde::Serialize,
)]
pub(crate) enum OrderScope {
    All,
    Folder(Option<usize>),
}

#[derive(Clone, Copy)]
pub(super) enum DropTarget {
    Project(ProjectLocation),
    Order(OrderScope, usize, bool),
    /// Before (`false`) or after a memo of a group ordered by hand (M5-2):
    /// projects, project folders and smart folders.
    #[cfg(feature = "catalog-revamp")]
    Arrange(super::sort::SortScope, usize, bool),
}

pub(super) enum Edit {
    Folder(Vec<(usize, Option<usize>, Option<usize>)>),
    Project(Vec<(usize, ProjectLocation, ProjectLocation)>),
    Trash(Vec<usize>),
    Order(OrderScope, Vec<usize>, Vec<usize>),
    ProjectColor(Box<super::colors::Recolor>),
    /// New memos filed, with the colors (before, after) they took from it.
    Filed(Box<Edit>, Vec<(usize, Color32, Color32)>),
    /// Hide marks that changed, and the folder structure they were computed
    /// for (folder count, `visibility::structure_key`).
    #[cfg(feature = "catalog-revamp")]
    FolderVisibility(Vec<super::visibility::Change>, (usize, u64)),
    /// (memo ID, color before, color after) of an explicit project color
    /// apply.
    #[cfg(feature = "catalog-revamp")]
    NoteColors(Vec<(usize, Color32, Color32)>),
    /// A deleted project, or a folder of one.
    ProjectDelete(Box<super::delete::Deletion>),
    /// A confirmed folder deletion (M4.5 R01).
    #[cfg(feature = "catalog-revamp")]
    FolderDelete(Box<FolderDeletion>),
    /// A hand-made order of a project, project folder or smart folder
    /// (M5-2): the record before (none: there was none) and after.
    #[cfg(feature = "catalog-revamp")]
    Arrange(super::sort::SortScope, Option<Vec<usize>>, Vec<usize>),
    /// Suggestions applied (M5-3): both axes of every memo, one undo.
    #[cfg(feature = "catalog-revamp")]
    Classify(Vec<super::rules::Classify>),
    /// Memos completed or not (M5.6): (memo, before, after).
    #[cfg(feature = "catalog-revamp")]
    Complete(Vec<(usize, super::undo::DoneState, super::undo::DoneState)>),
}

/// What a folder deletion changed, to take it back.
#[cfg(feature = "catalog-revamp")]
pub(super) struct FolderDeletion {
    pub root: usize,
    /// Marked deleted: the folder, or its whole branch when the memos go too.
    pub folders: Vec<usize>,
    /// Memos kept: the folder's parent, the children moved up to it and the
    /// memos whose place in the folder was released.
    pub parent: Option<usize>,
    pub lifted: Vec<usize>,
    pub released: Vec<usize>,
    /// Memos sent to the bin with the folders.
    pub trashed: Vec<usize>,
    /// The folder's own hide mark and style, dropped with it (memos kept).
    pub hidden: bool,
    pub style: Option<super::style::GroupStyle>,
    pub with_notes: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Action {
    Folder(Option<usize>),
    Project(Option<usize>),
    Complete(bool),
    Trash,
}

impl App {
    pub(super) fn catalog_project_visibility_key(&self) -> u64 {
        let mut hidden: Vec<_> = self.extra.hidden_projects.iter().copied().collect();
        let mut deleted: Vec<_> = self.extra.deleted_projects.iter().copied().collect();
        hidden.sort_unstable();
        deleted.sort_unstable();
        crate::lists::key((hidden, deleted))
    }
    pub(super) fn catalog_batch_ids(&self) -> Vec<usize> {
        self.catalog
            .selection_order
            .iter()
            .copied()
            .filter(|id| self.catalog.selection.items.contains(id))
            .collect()
    }

    pub(super) fn catalog_batch_menu(&self, ui: &mut egui::Ui) -> Option<Action> {
        let mut action = None;
        if ui.button("휴지통으로 이동").clicked() {
            action = Some(Action::Trash);
        }
        if ui.button("완료").clicked() {
            action = Some(Action::Complete(true));
        }
        if ui.button("미완료").clicked() {
            action = Some(Action::Complete(false));
        }
        ui.menu_button("폴더 이동", |ui| {
            if ui.button("폴더 분류 해제").clicked() {
                action = Some(Action::Folder(None));
            }
            for id in self.catalog_folder_targets() {
                if ui.button(self.catalog_folder_path(id)).clicked() {
                    action = Some(Action::Folder(Some(id)));
                }
            }
        });
        ui.menu_button("프로젝트 지정", |ui| {
            if ui.button("미분류로 이동").clicked() {
                action = Some(Action::Project(None));
            }
            for (id, name) in self.data.projects.iter().enumerate() {
                if self.catalog_valid_project(Some(id)) && ui.button(name).clicked() {
                    action = Some(Action::Project(Some(id)));
                }
            }
        });
        if action.is_some() {
            ui.close_menu();
        }
        action
    }

    pub(super) fn catalog_folder_path(&self, id: usize) -> String {
        let mut names = Vec::new();
        let mut next = Some(id);
        while let Some(folder) = next.and_then(|id| self.catalog.folders.get(id)) {
            if names.len() >= self.catalog.folders.len() {
                break;
            }
            names.push(folder.title.as_str());
            next = folder.parent;
        }
        names.reverse();
        names.join(" / ")
    }

    pub(super) fn catalog_valid_folder(&self, id: Option<usize>) -> bool {
        id.is_none_or(|id| {
            self.catalog
                .folders
                .get(id)
                .is_some_and(|folder| !folder.deleted)
        })
    }

    /// Whether each general folder is hidden in the folder view (marked or
    /// below a marked folder). Nothing is hidden in the shipping build.
    #[cfg(feature = "catalog-revamp")]
    pub(super) fn catalog_hidden_mask(&self) -> Vec<bool> {
        super::visibility::Topology::new(&self.catalog.folders)
            .effective(&self.catalog.hidden_folders)
    }
    #[cfg(not(feature = "catalog-revamp"))]
    pub(super) fn catalog_hidden_mask(&self) -> Vec<bool> {
        vec![false; self.catalog.folders.len()]
    }

    /// Folders offered as the destination of a new move: live and shown.
    /// Undo still accepts any live folder.
    pub(super) fn catalog_folder_targets(&self) -> Vec<usize> {
        let hidden = self.catalog_hidden_mask();
        (0..self.catalog.folders.len())
            .filter(|&id| !self.catalog.folders[id].deleted && !hidden[id])
            .collect()
    }

    fn catalog_hidden_target(&self, id: Option<usize>) -> bool {
        id.is_some_and(|id| self.catalog_hidden_mask().get(id) == Some(&true))
    }

    pub(super) fn catalog_valid_project(&self, id: Option<usize>) -> bool {
        id.is_none_or(|id| {
            id < self.data.projects.len()
                && !self.extra.hidden_projects.contains(&id)
                && !self.extra.deleted_projects.contains(&id)
        })
    }

    pub(super) fn catalog_batch_action(&mut self, ids: Vec<usize>, action: Action) {
        if ids.is_empty() || !ids.iter().all(|&id| self.catalog_actionable(id)) {
            return;
        }
        let edit = match action {
            Action::Folder(target) if self.catalog_hidden_target(target) => {
                self.toast = "숨긴 폴더로는 옮길 수 없어요".into();
                return;
            }
            Action::Folder(target) if self.catalog_valid_folder(target) => {
                #[cfg(feature = "catalog-revamp")]
                if let Some(f) = target {
                    self.catalog.nav.note_target(super::nav::NodeKey::Folder(f));
                }
                Edit::Folder(
                    ids.into_iter()
                        .filter_map(|id| {
                            let old = self.catalog.assignments.get(&id).copied();
                            (old != target).then_some((id, old, target))
                        })
                        .collect(),
                )
            }
            Action::Project(target) => {
                self.catalog_move_to_project(&ids, ProjectLocation::root(target));
                return;
            }
            Action::Trash => Edit::Trash(ids),
            Action::Complete(value) => {
                if ids.iter().any(|&id| {
                    self.data.notes[id].duration > 1
                        && self.data.notes[id].date.is_some()
                        && !self.data.notes[id].deadline
                }) {
                    self.catalog.batch_completion = Some((ids, value));
                } else {
                    self.catalog_complete_ids(&ids, value, false);
                }
                return;
            }
            _ => return,
        };
        self.catalog_apply_new(edit);
    }

    fn catalog_complete_ids(&mut self, ids: &[usize], value: bool, future: bool) {
        if !ids.iter().all(|&id| self.catalog_actionable(id)) {
            self.toast = "메모 상태가 바뀌었어요. 대상을 다시 선택하세요".into();
            return;
        }
        // Undoable in the development views (M5.6).
        #[cfg(feature = "catalog-revamp")]
        let before: Vec<_> = ids
            .iter()
            .map(|&id| super::undo::done_state(&self.data.notes[id]))
            .collect();
        let now = Local::now();
        for &id in ids {
            // All days of a schedule, or the one a repeating memo is due.
            let n = &self.data.notes[id];
            let first = n.date.filter(|_| n.repeat.is_none());
            if let Some(day) = self.completion_day(id, first) {
                self.complete_span(id, day, value, future, now.naive_local());
            } else {
                self.done(id, value);
            }
        }
        self.toast = format!(
            "메모 {}개를 {} 처리했어요",
            ids.len(),
            if value { "완료" } else { "미완료" }
        );
        #[cfg(feature = "catalog-revamp")]
        {
            let changes: Vec<_> = ids
                .iter()
                .zip(before)
                .filter_map(|(&id, old)| {
                    let new = super::undo::done_state(&self.data.notes[id]);
                    (old != new).then_some((id, old, new))
                })
                .collect();
            if !changes.is_empty() {
                self.revamp_record(Edit::Complete(changes));
            }
        }
        self.catalog_changed();
    }

    pub(super) fn catalog_completion_dialog(&mut self, ctx: &egui::Context) {
        let Some((ids, value)) = self.catalog.batch_completion.as_ref() else {
            return;
        };
        let count = ids.len();
        let value = *value;
        let mut open = true;
        let mut choice = None;
        let mut cancel = false;
        // The development project and folder views: the range is a choice,
        // confirmed and cancelled with icons. All memos keeps its buttons.
        let icons = cfg!(feature = "catalog-revamp") && self.catalog.tab <= FOLDER_TAB;
        let range = egui::Id::new("catalog_batch_completion_range");
        ui::dialog(
            ctx,
            "catalog_batch_completion",
            "일괄 완료 범위",
            [440., 180.],
            true,
            &mut open,
            |ui| {
                ui.label(format!(
                    "메모 {count}개 중 기간 일정의 완료 범위를 선택하세요."
                ));
                if icons {
                    if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                        cancel = true;
                    }
                    let mut future = ui.data(|d| d.get_temp::<bool>(range)).unwrap_or(false);
                    ui.radio_value(&mut future, false, "기준 회차만");
                    ui.radio_value(&mut future, true, "기준 회차 이후 모두");
                    ui.data_mut(|d| d.insert_temp(range, future));
                    let verb = if value { "완료" } else { "미완료" };
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icons::icon_button(
                            ui,
                            icons::Icon::Check,
                            &format!("적용 — 메모 {count}개를 고른 범위로 {verb} 처리해요"),
                        )
                        .clicked()
                        {
                            choice = Some(future);
                        }
                        if icons::icon_button(ui, icons::Icon::Close, "취소 — 바꾸지 않고 닫아요")
                            .clicked()
                        {
                            cancel = true;
                        }
                    });
                    return;
                }
                ui.horizontal(|ui| {
                    if ui.button("기준 회차만").clicked() {
                        choice = Some(false);
                    }
                    if ui.button("기준 회차 이후 모두").clicked() {
                        choice = Some(true);
                    }
                    if ui.button("취소").clicked() {
                        cancel = true;
                    }
                });
            },
        );
        if let Some(future) = choice {
            if let Some((ids, _)) = self.catalog.batch_completion.take() {
                self.catalog_complete_ids(&ids, value, future);
            }
        } else if cancel || !open {
            self.catalog.batch_completion = None;
        }
        if self.catalog.batch_completion.is_none() {
            ctx.data_mut(|d| d.remove::<bool>(range));
        }
    }

    pub(super) fn catalog_actionable(&self, id: usize) -> bool {
        self.data
            .notes
            .get(id)
            .is_some_and(|note| !note.purged && self.visible(id))
    }

    pub(super) fn catalog_move_to_project(&mut self, ids: &[usize], target: ProjectLocation) {
        if !self.valid_project_location(target)
            || !ids.iter().all(|&id| self.catalog_actionable(id))
        {
            return;
        }
        #[cfg(feature = "catalog-revamp")]
        if let (Some(p), None) = (target.project, target.folder) {
            self.catalog
                .nav
                .note_target(super::nav::NodeKey::Project(p));
        }
        let changes = ids
            .iter()
            .filter_map(|&id| {
                let old = self.project_note_location(id);
                (old != target).then_some((id, old, target))
            })
            .collect();
        self.catalog_apply_new(Edit::Project(changes));
    }

    pub(super) fn catalog_ordered(&self, scope: OrderScope, ids: &mut [usize]) {
        if let Some(order) = self.catalog.manual_order.get(&scope) {
            let rank: HashMap<_, _> = order.iter().enumerate().map(|(at, id)| (*id, at)).collect();
            ids.sort_by_key(|id| rank.get(id).copied().unwrap_or(usize::MAX));
        }
    }

    pub(super) fn catalog_reorder(
        &mut self,
        scope: OrderScope,
        anchor: usize,
        after: bool,
        ids: &[usize],
    ) {
        if ids.contains(&anchor) || !ids.iter().all(|&id| self.catalog_actionable(id)) {
            return;
        }
        let mut original: Vec<_> = self
            .data
            .notes
            .iter()
            .enumerate()
            .filter(|(id, note)| {
                !note.purged
                    && match scope {
                        OrderScope::All => true,
                        OrderScope::Folder(folder) => {
                            self.catalog.assignments.get(id).copied() == folder
                        }
                    }
            })
            .map(|(id, _)| id)
            .collect();
        if scope == OrderScope::All {
            original.sort_by_key(|&id| (self.data.notes[id].created, id));
        }
        // Memos without a place of their own stand as the view shows them.
        #[cfg(feature = "catalog-revamp")]
        if let OrderScope::Folder(Some(_)) = scope {
            let nav = self.catalog.nav.views[FOLDER_TAB].sanitized();
            nav.sort_memos(&self.data.notes, &mut original);
        }
        self.catalog_ordered(scope, &mut original);
        let moving: HashSet<_> = ids.iter().copied().collect();
        let mut ordered: Vec<_> = original
            .iter()
            .copied()
            .filter(|id| !moving.contains(id))
            .collect();
        if original.len() - ordered.len() != moving.len() {
            return;
        }
        let Some(at) = ordered.iter().position(|&id| id == anchor) else {
            return;
        };
        ordered.splice(
            at + usize::from(after)..at + usize::from(after),
            ids.iter().copied(),
        );
        if original != ordered {
            let previous = self
                .catalog
                .manual_order
                .get(&scope)
                .cloned()
                .unwrap_or_default();
            self.catalog_apply_new(Edit::Order(scope, previous, ordered));
        }
    }

    pub(super) fn catalog_apply_new(&mut self, edit: Edit) {
        if self.catalog_apply_edit(&edit, true) {
            #[cfg(feature = "catalog-revamp")]
            {
                self.catalog.revamp.edits = self.catalog.revamp.edits.wrapping_add(1);
                // Its toast takes it back too (M5.6).
                self.revamp_offer(super::undo::ToastAction::Undo);
            }
            let edit = self.with_new_colors(edit);
            self.catalog.undo.push(edit);
            if self.catalog.undo.len() > 30 {
                self.catalog.undo.remove(0);
            }
            self.catalog.redo.clear();
        }
    }

    pub(crate) fn catalog_history(&mut self, forward: bool) {
        let edit = if forward {
            self.catalog.redo.pop()
        } else {
            self.catalog.undo.pop()
        };
        if let Some(edit) = edit {
            if self.catalog_apply_edit(&edit, forward) {
                #[cfg(feature = "catalog-revamp")]
                self.revamp_offer(if forward {
                    super::undo::ToastAction::Undo
                } else {
                    super::undo::ToastAction::Redo
                });
                if forward {
                    self.catalog.undo.push(edit);
                } else {
                    self.catalog.redo.push(edit);
                }
            } else {
                #[cfg(feature = "catalog-revamp")]
                if matches!(edit, Edit::FolderVisibility(..)) {
                    self.toast =
                        "폴더 구조나 숨김 상태가 바뀌어 숨김 작업을 되돌릴 수 없어요".into();
                    return;
                }
                self.toast = "메모나 대상 위치가 바뀌어 작업을 되돌릴 수 없어요".into();
            }
        }
    }

    fn catalog_apply_edit(&mut self, edit: &Edit, forward: bool) -> bool {
        fn endpoints<T>(forward: bool, old: T, new: T) -> (T, T) {
            if forward {
                (old, new)
            } else {
                (new, old)
            }
        }
        let (count, verb) = match edit {
            Edit::Folder(changes) => {
                if changes.is_empty()
                    || !changes.iter().all(|&(id, old, new)| {
                        let (from, to) = endpoints(forward, old, new);
                        self.catalog_actionable(id)
                            && self.catalog.assignments.get(&id).copied() == from
                            && self.catalog_valid_folder(to)
                    })
                {
                    return false;
                }
                for &(id, old, new) in changes {
                    let (_, to) = endpoints(forward, old, new);
                    self.catalog.assign_notes(&[id], to);
                }
                // Undo may return memos into a folder hidden since: allowed,
                // and said, since they disappear from the folder view.
                let hidden = self.catalog_hidden_mask();
                let into_hidden = changes.iter().any(|&(_, old, new)| {
                    endpoints(forward, old, new)
                        .1
                        .is_some_and(|f| hidden.get(f) == Some(&true))
                });
                (
                    changes.len(),
                    if into_hidden {
                        "폴더 위치 변경 · 숨긴 폴더로 돌아감"
                    } else {
                        "폴더 위치 변경"
                    },
                )
            }
            Edit::Project(changes) => {
                if changes.is_empty()
                    || !changes.iter().all(|&(id, old, new)| {
                        let (from, to) = endpoints(forward, old, new);
                        self.catalog_actionable(id)
                            && self.project_note_location(id) == from
                            && self.valid_project_location(to)
                    })
                {
                    return false;
                }
                for &(id, old, new) in changes {
                    self.place_project_note(id, endpoints(forward, old, new).1);
                }
                (changes.len(), "프로젝트 위치 변경")
            }
            Edit::Trash(ids) => {
                if !ids.iter().all(|&id| {
                    self.data
                        .notes
                        .get(id)
                        .is_some_and(|note| !note.purged && note.deleted != forward)
                }) {
                    return false;
                }
                for &id in ids {
                    if forward {
                        self.trash_note(id);
                    } else {
                        self.restore_note(id);
                    }
                }
                (
                    ids.len(),
                    if forward {
                        "휴지통 이동"
                    } else {
                        "휴지통 이동 취소"
                    },
                )
            }
            Edit::Order(scope, old, new) => {
                let (from, to) = if forward { (old, new) } else { (new, old) };
                if self
                    .catalog
                    .manual_order
                    .get(scope)
                    .map(Vec::as_slice)
                    .unwrap_or_default()
                    != from
                    || matches!(scope, OrderScope::Folder(id) if !self.catalog_valid_folder(*id))
                {
                    return false;
                }
                self.catalog.manual_order.insert(*scope, to.clone());
                self.catalog.order_revision = self.catalog.order_revision.wrapping_add(1);
                (0, "메모 순서 변경")
            }
            Edit::Filed(edit, colors) => {
                let done = self.catalog_apply_edit(edit, forward);
                for &(id, old, new) in colors.iter().filter(|_| done) {
                    let (from, to) = endpoints(forward, old, new);
                    self.give_color(id, from, to);
                }
                return done;
            }
            Edit::ProjectColor(change) => return self.apply_project_color(change, forward),
            Edit::ProjectDelete(deletion) => {
                return self.apply_project_deletion(deletion, forward);
            }
            #[cfg(feature = "catalog-revamp")]
            Edit::FolderVisibility(changes, structure) => {
                return self.revamp_apply_visibility(changes, *structure, forward);
            }
            #[cfg(feature = "catalog-revamp")]
            Edit::Arrange(scope, old, new) => {
                let (from, to) = if forward {
                    (old.as_deref(), Some(new.as_slice()))
                } else {
                    (Some(new.as_slice()), old.as_deref())
                };
                if self.catalog.m5.orders.get(scope).map(Vec::as_slice) != from {
                    return false;
                }
                let done = match to {
                    Some(ids) => self.catalog.m5.set_order(*scope, ids.to_vec()),
                    None => {
                        self.catalog.m5.orders.remove(scope);
                        self.catalog.m5.revision = self.catalog.m5.revision.wrapping_add(1);
                        true
                    }
                };
                if !done {
                    return false;
                }
                (0, "메모 순서 변경")
            }
            #[cfg(feature = "catalog-revamp")]
            Edit::Classify(changes) => {
                if !self.revamp_apply_classify(changes, forward) {
                    return false;
                }
                (
                    changes.len(),
                    if forward {
                        "자동분류"
                    } else {
                        "자동분류 취소"
                    },
                )
            }
            #[cfg(feature = "catalog-revamp")]
            Edit::FolderDelete(deletion) => {
                if !self.revamp_apply_folder_delete(deletion, forward) {
                    return false;
                }
                // Memos released from (or returned to) the folder were filed.
                self.revamp_stamp_membership(deletion.released.iter().copied());
                let name = self.catalog.folders[deletion.root].title.clone();
                let released = deletion.released.iter();
                let kept = released.filter(|&&i| !self.data.notes[i].deleted).count();
                self.toast = match (forward, deletion.trashed.len(), kept) {
                    (false, ..) => format!("‘{name}’ 폴더를 되돌렸어요"),
                    (true, 0, 0) => format!("‘{name}’ 폴더를 삭제했어요"),
                    (true, 0, n) => {
                        format!("‘{name}’ 폴더를 삭제했어요 · 메모 {n}개는 미분류에 있어요")
                    }
                    (true, n, _) => {
                        format!("‘{name}’ 폴더와 메모 {n}개를 휴지통으로 옮겼어요")
                    }
                };
                self.catalog_changed();
                return true;
            }
            #[cfg(feature = "catalog-revamp")]
            Edit::Complete(changes) => {
                if changes.is_empty()
                    || !changes.iter().all(|(id, old, new)| {
                        self.data.notes.get(*id).is_some_and(|n| {
                            !n.purged
                                && super::undo::done_state(n) == *endpoints(forward, old, new).0
                        })
                    })
                {
                    return false;
                }
                for (id, old, new) in changes {
                    let (done, completed, days) = endpoints(forward, old, new).1.clone();
                    let note = &mut self.data.notes[*id];
                    note.done = done;
                    note.completed = completed;
                    note.occurrence_completed = days;
                }
                (
                    changes.len(),
                    if forward {
                        "완료 상태 변경"
                    } else {
                        "완료 상태 되돌림"
                    },
                )
            }
            #[cfg(feature = "catalog-revamp")]
            Edit::NoteColors(changes) => {
                if changes.is_empty()
                    || !changes.iter().all(|&(id, old, new)| {
                        self.catalog_actionable(id)
                            && self.data.notes[id].color == endpoints(forward, old, new).0
                    })
                {
                    return false;
                }
                for &(id, old, new) in changes {
                    self.data.notes[id].color = endpoints(forward, old, new).1;
                }
                (changes.len(), "메모 색 변경")
            }
        };
        // M5-4: memos filed elsewhere (also by undo and redo).
        #[cfg(feature = "catalog-revamp")]
        {
            let moved: Vec<usize> = match edit {
                Edit::Folder(changes) => changes.iter().map(|c| c.0).collect(),
                Edit::Project(changes) => changes.iter().map(|c| c.0).collect(),
                Edit::Classify(changes) => changes.iter().map(|c| c.id).collect(),
                _ => Vec::new(),
            };
            self.revamp_stamp_membership(moved);
            // Taken out of its place, or a rule's move taken back: the
            // rules do not put it there again.
            let settled: Vec<(usize, [bool; 2])> = match edit {
                Edit::Folder(changes) => (changes.iter())
                    .filter(|&&(_, old, new)| endpoints(forward, old, new).1.is_none())
                    .map(|c| (c.0, [true, false]))
                    .collect(),
                Edit::Project(changes) => (changes.iter())
                    .filter(|&&(_, old, new)| endpoints(forward, old, new).1.project.is_none())
                    .map(|c| (c.0, [false, true]))
                    .collect(),
                Edit::Classify(changes) if !forward => (changes.iter())
                    .map(|c| (c.id, [c.folder.is_some(), c.place.is_some()]))
                    .collect(),
                _ => Vec::new(),
            };
            self.revamp_settle(settled);
        }
        self.toast = if count == 0 {
            verb.into()
        } else {
            format!("메모 {count}개 · {verb}")
        };
        self.catalog_changed();
        true
    }

    pub(super) fn catalog_changed(&mut self) {
        crate::lists::CHANGES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.saving.request();
    }

    /// A folder and the live folders below it, as the deletion with memos
    /// marks them.
    #[cfg(feature = "catalog-revamp")]
    fn catalog_folder_branch(&self, f: usize) -> Vec<usize> {
        let mut branch = vec![f];
        let mut at = 0;
        while at < branch.len() {
            let parent = branch[at];
            for (c, folder) in self.catalog.folders.iter().enumerate() {
                if !folder.deleted && folder.parent == Some(parent) && !branch.contains(&c) {
                    branch.push(c);
                }
            }
            at += 1;
        }
        branch
    }

    /// Delete a folder after its confirmation, undoably: with its memos
    /// (to the bin, with the folders below) or keeping them (they become
    /// unfiled, the folders below move up).
    #[cfg(feature = "catalog-revamp")]
    pub(super) fn revamp_delete_folder(&mut self, f: usize, with_notes: bool) {
        let Some(folder) = self.catalog.folders.get(f).filter(|x| !x.deleted) else {
            return;
        };
        let parent = folder.parent;
        let notes = &self.data.notes;
        let deletion = if with_notes {
            let folders = self.catalog_folder_branch(f);
            let trashed = self
                .catalog
                .assignments
                .iter()
                .filter(|(_, a)| folders.contains(a))
                .map(|(&i, _)| i)
                .filter(|&i| notes.get(i).is_some_and(|n| !n.deleted && !n.purged))
                .collect();
            FolderDeletion {
                root: f,
                folders,
                parent,
                lifted: Vec::new(),
                released: Vec::new(),
                trashed,
                hidden: false,
                style: None,
                with_notes,
            }
        } else {
            FolderDeletion {
                root: f,
                folders: vec![f],
                parent,
                lifted: (0..self.catalog.folders.len())
                    .filter(|&c| self.catalog.folders[c].parent == Some(f))
                    .collect(),
                released: self
                    .catalog
                    .assignments
                    .iter()
                    .filter(|(_, &a)| a == f)
                    .map(|(&i, _)| i)
                    .collect(),
                trashed: Vec::new(),
                hidden: self.catalog.hidden_folders.contains(&f),
                style: self.catalog.styles.folders.get(&f).cloned(),
                with_notes,
            }
        };
        self.catalog_apply_new(Edit::FolderDelete(Box::new(deletion)));
    }

    /// Delete (`forward`) or bring back a folder as recorded. Refused when
    /// the folders, their children or memos changed since.
    #[cfg(feature = "catalog-revamp")]
    fn revamp_apply_folder_delete(&mut self, d: &FolderDeletion, forward: bool) -> bool {
        let folders = &self.catalog.folders;
        let exists = |f: &usize| folders.get(*f).is_some_and(|x| x.deleted != forward);
        if !d.folders.iter().all(exists) {
            return false;
        }
        let notes = &self.data.notes;
        let assignments = &self.catalog.assignments;
        let ready = if d.with_notes {
            let mut branch = d.folders.clone();
            branch.sort_unstable();
            let mut now = if forward {
                self.catalog_folder_branch(d.root)
            } else {
                branch.clone()
            };
            now.sort_unstable();
            now == branch
                && d.trashed.iter().all(|&i| {
                    notes
                        .get(i)
                        .is_some_and(|n| !n.purged && n.deleted != forward)
                })
        } else if forward {
            // Exactly the recorded children and memos are in the folder.
            let sorted = |mut v: Vec<usize>| {
                v.sort_unstable();
                v
            };
            let children: Vec<usize> = (0..folders.len())
                .filter(|&c| folders[c].parent == Some(d.root))
                .collect();
            let members: Vec<usize> = assignments
                .iter()
                .filter(|(_, &a)| a == d.root)
                .map(|(&i, _)| i)
                .collect();
            sorted(children) == sorted(d.lifted.clone())
                && sorted(members) == sorted(d.released.clone())
        } else {
            // The children are still where the deletion put them and the
            // memos still unfiled.
            d.lifted
                .iter()
                .all(|&c| folders.get(c).is_some_and(|x| x.parent == d.parent))
                && d.released
                    .iter()
                    .all(|&i| notes.get(i).is_some() && !assignments.contains_key(&i))
        };
        if !ready {
            return false;
        }
        if forward {
            // The existing deletions: the branch and its members were just
            // checked to be the recorded ones.
            if d.with_notes {
                self.trash_catalog_folder_with_notes(d.root);
                self.catalog.folder_revision = self.catalog.folder_revision.wrapping_add(1);
            } else {
                self.catalog.remove_folder(d.root);
            }
        } else {
            for &b in &d.folders {
                self.catalog.folders[b].deleted = false;
            }
            if d.with_notes {
                for &i in &d.trashed {
                    self.restore_note(i);
                }
            } else {
                for &c in &d.lifted {
                    self.catalog.folders[c].parent = Some(d.root);
                }
                for &i in &d.released {
                    self.catalog.assignments.insert(i, d.root);
                }
                if d.hidden {
                    self.catalog.hidden_folders.insert(d.root);
                }
                if let Some(style) = &d.style {
                    self.catalog.styles.folders.insert(d.root, style.clone());
                    self.catalog.styles.revision = self.catalog.styles.revision.wrapping_add(1);
                }
            }
            self.catalog.folder_revision = self.catalog.folder_revision.wrapping_add(1);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        App::sample(NaiveDate::from_ymd_opt(2026, 11, 23).unwrap())
    }

    #[test]
    fn dropping_several_memos_moves_only_folder_and_can_be_undone() {
        let mut app = app();
        let first_project = app.data.notes[0].project;
        let first_date = app.data.notes[0].date;
        let folder = app.catalog.create_folder();
        app.catalog_batch_action(vec![1, 0], Action::Folder(Some(folder)));
        assert_eq!(app.catalog.assignments.get(&0), Some(&folder));
        assert_eq!(app.catalog.assignments.get(&1), Some(&folder));
        assert_eq!(app.data.notes[0].project, first_project);
        assert_eq!(app.data.notes[0].date, first_date);
        app.catalog_history(false);
        assert!(app.catalog.assignments.is_empty());
        app.catalog_history(true);
        assert_eq!(app.catalog.assignments.get(&1), Some(&folder));
    }

    #[test]
    fn manual_reorder_keeps_hidden_rows_and_group_order() {
        let mut app = app();
        app.catalog
            .manual_order
            .insert(OrderScope::All, vec![0, 1, 2, 3]);
        let note = Note::new("추가 메모", None, 3);
        while app.data.notes.len() < 4 {
            app.data.notes.push(note.clone());
        }
        app.catalog_reorder(OrderScope::All, 0, false, &[3, 2]);
        assert_eq!(
            &app.catalog.manual_order[&OrderScope::All][..4],
            &[3, 2, 0, 1]
        );
        app.catalog_history(false);
        assert_eq!(&app.catalog.manual_order[&OrderScope::All], &[0, 1, 2, 3]);
    }

    #[test]
    fn project_reassignment_preserves_folder_and_invalidates_stale_undo() {
        let mut app = app();
        let folder = app.catalog.create_folder();
        let project = app.data.projects.len();
        app.data.projects.push("새 프로젝트".into());
        app.catalog.assign_notes(&[0, 1], Some(folder));
        app.catalog_batch_action(vec![0, 1], Action::Project(Some(project)));
        assert_eq!(app.data.notes[0].project, Some(project));
        assert_eq!(app.data.notes[1].project, Some(project));
        assert_eq!(app.catalog.assignments.get(&0), Some(&folder));
        app.data.notes[0].project = None;
        app.catalog_history(false);
        assert_eq!(app.data.notes[1].project, Some(project));
    }

    #[test]
    fn trash_reuses_retention_and_restore() {
        let mut app = app();
        app.catalog_batch_action(vec![0, 1], Action::Trash);
        assert!(app.data.notes[1].deleted);
        assert!(app.desktop.deleted_at.contains_key(&0));
        app.catalog_history(false);
        assert!(!app.data.notes[1].deleted);
        assert!(!app.desktop.deleted_at.contains_key(&0));
    }
}
