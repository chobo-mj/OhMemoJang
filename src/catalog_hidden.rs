//! Hiding general folders in the folder view: commands, undo, clean-up of
//! what was shown, and the dialog that manages hidden folders. Only the
//! marks in `Catalog::hidden_folders` change; folders, their `open` state,
//! assignments, memos and other views are left alone.
use super::index::{Index, Location};
use super::visibility::{self, Change, Topology};
use super::*;
use crate::icons::Icon;

#[derive(Clone, Copy, Default, Debug, Eq, PartialEq)]
pub(super) enum DialogTab {
    /// Hidden folders, ticked to show again.
    #[default]
    Reveal,
    /// Shown folders, ticked to hide.
    Hide,
}

impl DialogTab {
    fn slot(self) -> usize {
        match self {
            Self::Reveal => 0,
            Self::Hide => 1,
        }
    }
}

/// What is ticked and typed in the dialog. Nothing is saved before a
/// command; closing drops it.
#[derive(Default)]
pub(super) struct Dialog {
    pub tab: DialogTab,
    pub query: String,
    /// Ticked folder IDs per tab, kept while the search changes.
    pub checked: [BTreeSet<usize>; 2],
    pub include_descendants: bool,
    confirm_all: bool,
    notice: Option<String>,
}

#[derive(Debug, PartialEq)]
pub(super) enum Command {
    Hide(Vec<usize>),
    Reveal(Vec<usize>, bool),
    RevealAll,
    Cancel,
}

/// One folder in the dialog: names and counts only, never memo text.
#[derive(Debug)]
pub(super) struct DialogRow {
    pub id: usize,
    pub path: String,
    pub count: usize,
    pub explicit: bool,
}

/// Folders of `tab` in display order: the hidden ones (also those hidden
/// through a parent) or the shown ones.
pub(super) fn dialog_rows(
    folders: &[Folder],
    top: &Topology,
    explicit: &BTreeSet<usize>,
    hidden: &[bool],
    index: &Index,
    tab: DialogTab,
) -> Vec<DialogRow> {
    top.preorder()
        .into_iter()
        .filter(|&(f, _)| hidden[f] == (tab == DialogTab::Reveal))
        .map(|(f, _)| DialogRow {
            id: f,
            path: top.path(folders, f),
            count: index
                .groups
                .get(&Location::Folder(Some(f)))
                .map_or(0, |m| m.active.len() + m.completed.len() + m.wiki.len()),
            explicit: explicit.contains(&f),
        })
        .collect()
}

/// Same names for the same ID; different folders with one name differ by path.
pub(super) fn matches(row: &DialogRow, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty() || row.path.to_lowercase().contains(&query)
}

fn apply_marks(explicit: &BTreeSet<usize>, changes: &[Change]) -> BTreeSet<usize> {
    let mut next = explicit.clone();
    for &(id, _, new) in changes {
        if new {
            next.insert(id);
        } else {
            next.remove(&id);
        }
    }
    next
}

struct View<'a> {
    top: &'a Topology,
    explicit: &'a BTreeSet<usize>,
    hidden: &'a [bool],
    rows: &'a [DialogRow],
    hidden_count: usize,
    read_only: bool,
}

impl Dialog {
    fn ui(&mut self, ui: &mut egui::Ui, view: &View) -> Option<Command> {
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            return Some(Command::Cancel);
        }
        let mut command = None;
        let tab = self.tab;
        ui.horizontal(|ui| {
            ui.selectable_value(
                &mut self.tab,
                DialogTab::Reveal,
                format!("숨긴 폴더 {}", view.hidden_count),
            );
            ui.selectable_value(&mut self.tab, DialogTab::Hide, "숨길 폴더 고르기");
        });
        if self.tab != tab {
            self.confirm_all = false;
            return None;
        }
        if view.read_only {
            ui::hint(
                ui,
                "이 버전이 읽을 수 없는 폴더 보기 설정이 저장되어 있어 숨김을 바꿀 수 없습니다. 저장된 설정은 그대로 보존됩니다.",
            );
        }
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 34.).max(120.);
            ui::search_field(
                ui,
                &mut self.query,
                "catalog_hidden_search",
                "폴더명 또는 경로",
                width,
            );
            if !self.query.is_empty()
                && icons::icon_button(ui, Icon::Close, "검색 지우기").clicked()
            {
                self.query.clear();
            }
        });
        let shown: Vec<&DialogRow> = view
            .rows
            .iter()
            .filter(|row| matches(row, &self.query))
            .collect();
        let checked = &mut self.checked[self.tab.slot()];
        let ticked_shown = shown.iter().filter(|r| checked.contains(&r.id)).count();
        let mut all = !shown.is_empty() && ticked_shown == shown.len();
        let partial = ticked_shown > 0 && !all;
        let label = if self.query.trim().is_empty() {
            format!("전체 {}개 선택", shown.len())
        } else {
            format!("검색 결과 {}개 모두 선택", shown.len())
        };
        if ui
            .add_enabled(
                !shown.is_empty(),
                egui::Checkbox::new(&mut all, label).indeterminate(partial),
            )
            .changed()
        {
            for row in &shown {
                if all {
                    checked.insert(row.id);
                } else {
                    checked.remove(&row.id);
                }
            }
        }
        // Rows that come along with the ticked ones.
        let mut along = BTreeSet::new();
        for &id in checked.iter() {
            match self.tab {
                DialogTab::Reveal => along.extend(
                    view.top
                        .ancestors(id)
                        .into_iter()
                        .filter(|&a| view.hidden[a] && !checked.contains(&a)),
                ),
                DialogTab::Hide => along.extend(
                    view.top
                        .subtree(id)
                        .into_iter()
                        .filter(|d| !checked.contains(d)),
                ),
            }
        }
        let list_height = (ui.available_height() - 150.).clamp(140., 420.);
        egui::ScrollArea::vertical()
            .id_salt(("catalog_hidden_list", self.tab.slot()))
            .max_height(list_height)
            .auto_shrink([false, true])
            .show_rows(ui, 26., shown.len().max(1), |ui, range| {
                if shown.is_empty() {
                    ui::hint(
                        ui,
                        match (self.tab, self.query.trim().is_empty()) {
                            (_, false) => "검색 결과가 없습니다",
                            (DialogTab::Reveal, true) => "숨긴 폴더가 없습니다",
                            (DialogTab::Hide, true) => "숨길 수 있는 폴더가 없습니다",
                        },
                    );
                    return;
                }
                for row in &shown[range] {
                    let tag = match (checked.contains(&row.id), self.tab) {
                        (true, _) => "선택",
                        (false, DialogTab::Reveal) if along.contains(&row.id) => {
                            "부모 경로 · 함께 표시"
                        }
                        (false, DialogTab::Hide) if along.contains(&row.id) => "하위 · 함께 숨김",
                        (false, DialogTab::Reveal) if row.explicit => "직접 숨김",
                        (false, DialogTab::Reveal) => "상위 폴더 숨김",
                        (false, DialogTab::Hide) => "",
                    };
                    ui.allocate_ui_with_layout(
                        Vec2::new(ui.available_width(), 26.),
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                            ui.add_sized(
                                [104., 22.],
                                egui::Label::new(RichText::new(tag).small().color(ui::t(ui).muted)),
                            );
                            ui.add_sized(
                                [44., 22.],
                                egui::Label::new(
                                    RichText::new(format!("{}개", row.count))
                                        .small()
                                        .color(ui::t(ui).faint),
                                ),
                            );
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    let mut on = checked.contains(&row.id);
                                    if ui
                                        .checkbox(&mut on, row.path.as_str())
                                        .on_hover_text(row.path.as_str())
                                        .changed()
                                    {
                                        if on {
                                            checked.insert(row.id);
                                        } else {
                                            checked.remove(&row.id);
                                        }
                                    }
                                },
                            );
                        },
                    );
                }
            });
        ui.separator();
        if self.tab == DialogTab::Reveal {
            ui.checkbox(
                &mut self.include_descendants,
                "선택한 폴더의 하위 폴더도 나타내기",
            );
        }
        let ids: Vec<usize> = checked.iter().copied().collect();
        // Counted after this frame's clicks (ticking can change it above).
        let in_results: HashSet<usize> = shown.iter().map(|row| row.id).collect();
        let outside = ids.iter().filter(|id| !in_results.contains(id)).count();
        for line in self.summary(view, &ids, &along, outside) {
            ui::hint(ui, line);
        }
        if let Some(notice) = &self.notice {
            ui::hint(ui, notice.as_str());
        }
        ui.add_space(6.);
        if self.confirm_all {
            ui.label(format!(
                "숨긴 폴더 {}개를 모두 나타낼까요? 폴더와 메모는 바뀌지 않으며 ‘실행 취소’로 되돌릴 수 있습니다.",
                view.hidden_count
            ));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icons::icon_button(ui, Icon::Close, "전체 나타내기 취소").clicked() {
                    self.confirm_all = false;
                }
                if icons::icon_button(ui, Icon::Check, "숨긴 폴더 모두 나타내기 확인").clicked()
                {
                    command = Some(Command::RevealAll);
                }
            });
            return command;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if icons::icon_button(ui, Icon::Close, "취소 — 바꾸지 않고 닫기").clicked() {
                command = Some(Command::Cancel);
            }
            let verb = match self.tab {
                DialogTab::Reveal => "나타내기",
                DialogTab::Hide => "숨기기",
            };
            let apply = ui
                .add_enabled_ui(!ids.is_empty() && !view.read_only, |ui| {
                    icons::icon_button(
                        ui,
                        Icon::Check,
                        &format!("선택한 {}개 폴더 {verb}", ids.len()),
                    )
                })
                .inner
                .on_disabled_hover_text(if view.read_only {
                    "숨김을 바꿀 수 없는 상태입니다"
                } else {
                    "선택한 폴더가 없습니다"
                });
            if apply.clicked() {
                command = Some(match self.tab {
                    DialogTab::Reveal => Command::Reveal(ids.clone(), self.include_descendants),
                    DialogTab::Hide => Command::Hide(ids.clone()),
                });
            }
            if self.tab == DialogTab::Reveal
                && ui
                    .add_enabled_ui(view.hidden_count > 0 && !view.read_only, |ui| {
                        icons::icon_button(
                            ui,
                            Icon::EyeAll,
                            &format!("숨긴 폴더 {}개 모두 나타내기", view.hidden_count),
                        )
                    })
                    .inner
                    .clicked()
            {
                self.confirm_all = true;
            }
        });
        command
    }

    fn summary(
        &self,
        view: &View,
        ids: &[usize],
        along: &BTreeSet<usize>,
        outside: usize,
    ) -> Vec<String> {
        let mut lines = Vec::new();
        if ids.is_empty() {
            return lines;
        }
        match self.tab {
            DialogTab::Reveal => {
                let changes =
                    visibility::reveal(view.top, view.explicit, ids, self.include_descendants);
                let after = view.top.effective(&apply_marks(view.explicit, &changes));
                let chosen: BTreeSet<_> = ids.iter().copied().collect();
                let below_shown = (0..after.len())
                    .filter(|&f| view.hidden[f] && !after[f])
                    .filter(|f| !chosen.contains(f) && !along.contains(f))
                    .count();
                let below_kept: BTreeSet<_> = ids
                    .iter()
                    .flat_map(|&id| view.top.subtree(id))
                    .filter(|&d| after[d] && !chosen.contains(&d))
                    .collect();
                lines.push(if along.is_empty() {
                    format!("선택 {}개", ids.len())
                } else {
                    format!(
                        "선택 {}개 · 부모 경로 {}개가 함께 표시됩니다.",
                        ids.len(),
                        along.len()
                    )
                });
                if !along.is_empty() {
                    lines.push("부모 폴더의 직접 소속 메모도 보입니다.".into());
                }
                if below_shown > 0 {
                    lines.push(format!("하위 폴더 {below_shown}개도 함께 표시됩니다."));
                }
                if !below_kept.is_empty() {
                    lines.push(format!(
                        "선택한 폴더 아래의 {}개는 계속 숨겨집니다.",
                        below_kept.len()
                    ));
                }
            }
            DialogTab::Hide => {
                let changes = visibility::hide(view.top, view.explicit, ids);
                let after = view.top.effective(&apply_marks(view.explicit, &changes));
                let newly = (0..after.len())
                    .filter(|&f| after[f] && !view.hidden[f])
                    .count();
                lines.push(format!(
                    "선택 {}개 · 하위 포함 {newly}개가 이 보기에서 숨겨집니다. 폴더와 메모는 삭제되지 않습니다.",
                    ids.len()
                ));
            }
        }
        if outside > 0 {
            lines.push(format!("검색 결과 밖에서 선택한 {outside}개 포함"));
        }
        lines
    }
}

impl App {
    pub(super) fn revamp_hidden_dialog_open(&self) -> bool {
        self.catalog.revamp.hidden_dialog.is_some()
    }

    pub(super) fn revamp_open_hidden_dialog(&mut self, hidden_count: usize) {
        self.catalog.dragging = None;
        self.catalog.hover_folder = None;
        self.catalog.revamp.hidden_dialog = Some(Dialog {
            tab: if hidden_count > 0 {
                DialogTab::Reveal
            } else {
                DialogTab::Hide
            },
            ..Default::default()
        });
    }

    /// Hidden live folders below `f` (not `f`), for the delete warnings.
    pub(super) fn revamp_hidden_below(&self, f: usize) -> usize {
        let top = Topology::new(&self.catalog.folders);
        let hidden = top.effective(&self.catalog.hidden_folders);
        top.subtree(f)
            .into_iter()
            .skip(1)
            .filter(|&d| hidden[d])
            .count()
    }

    pub(super) fn revamp_hide_folders(&mut self, ids: &[usize]) {
        let top = Topology::new(&self.catalog.folders);
        let changes = visibility::hide(&top, &self.catalog.hidden_folders, ids);
        self.revamp_commit_visibility(changes);
    }

    pub(super) fn revamp_reveal_folders(&mut self, ids: &[usize], include_descendants: bool) {
        let top = Topology::new(&self.catalog.folders);
        let changes =
            visibility::reveal(&top, &self.catalog.hidden_folders, ids, include_descendants);
        self.revamp_commit_visibility(changes);
    }

    pub(super) fn revamp_reveal_all(&mut self) {
        let top = Topology::new(&self.catalog.folders);
        let changes = visibility::reveal_all(&top, &self.catalog.hidden_folders);
        self.revamp_commit_visibility(changes);
    }

    /// One undoable command for the changed marks, checked against the
    /// folder structure it was computed for.
    fn revamp_commit_visibility(&mut self, changes: Vec<Change>) {
        if self.catalog.view_read_only() {
            self.toast =
                "저장된 폴더 보기 설정을 이 버전이 읽을 수 없어 숨김을 바꿀 수 없습니다".into();
            return;
        }
        if changes.is_empty() {
            self.toast = "바뀐 숨김 상태가 없습니다".into();
            return;
        }
        let len = self.catalog.folders.len();
        if let Some(key) = visibility::structure_key(&self.catalog.folders, len) {
            self.catalog_apply_new(Edit::FolderVisibility(changes, (len, key)));
        }
    }

    /// Apply (or undo) marks. Refused, with nothing changed, if a folder
    /// moved, was deleted or restored, or a mark differs from what the
    /// command expects.
    pub(super) fn revamp_apply_visibility(
        &mut self,
        changes: &[Change],
        (len, key): (usize, u64),
        forward: bool,
    ) -> bool {
        let step = |&(id, old, new): &Change| {
            if forward {
                (id, old, new)
            } else {
                (id, new, old)
            }
        };
        if changes.is_empty()
            || self.catalog.view_read_only()
            || visibility::structure_key(&self.catalog.folders, len) != Some(key)
            || !changes
                .iter()
                .map(step)
                .all(|(id, from, _)| self.catalog.hidden_folders.contains(&id) == from)
        {
            return false;
        }
        let before = self.catalog_hidden_mask();
        for (id, _, to) in changes.iter().map(step) {
            if to {
                self.catalog.hidden_folders.insert(id);
            } else {
                self.catalog.hidden_folders.remove(&id);
            }
        }
        let after = self.catalog_hidden_mask();
        let count = |became_hidden: bool| {
            before
                .iter()
                .zip(&after)
                .filter(|&(&b, &a)| a == became_hidden && b != a)
                .count()
        };
        let (hidden, shown) = (count(true), count(false));
        self.toast = match (hidden, shown) {
            (0, 0) => "폴더 숨김 표시를 정리했습니다".into(),
            (h, 0) => {
                format!("폴더 {h}개를 숨겼습니다 · 삭제가 아니며 ‘실행 취소’로 되돌릴 수 있습니다")
            }
            (0, s) => format!("폴더 {s}개를 다시 표시했습니다"),
            (h, s) => format!("폴더 {s}개 표시 · {h}개 숨김"),
        };
        self.revamp_visibility_changed();
        self.catalog_changed();
        true
    }

    /// After marks changed: nothing hidden may stay selected, renamed,
    /// hovered or dragged. Selected memos and the preview are checked
    /// against the next projection (`revamp_retain_visible`).
    pub(super) fn revamp_visibility_changed(&mut self) {
        self.catalog.dragging = None;
        self.catalog.hover_folder = None;
        self.catalog.drag_sources.clear();
        self.catalog.drag_targets.clear();
        self.catalog.batch_targets.clear();
        let top = Topology::new(&self.catalog.folders);
        let hidden = top.effective(&self.catalog.hidden_folders);
        let is_hidden = |f: usize| hidden.get(f) == Some(&true);
        if let Some(f) = self.catalog.folder_selected.filter(|&f| is_hidden(f)) {
            // The nearest shown folder above, else the top level.
            self.catalog.folder_selected = top.ancestors(f).into_iter().find(|&a| !is_hidden(a));
            self.catalog.selection.clear();
        }
        if self.catalog.rename.is_some_and(is_hidden) {
            self.catalog.rename = None;
            self.catalog.rename_focus = false;
        }
    }

    /// A drop is checked again on release: neither the dragged folder nor
    /// the target may have been hidden since the press.
    pub(super) fn revamp_drop_allowed(
        &mut self,
        source: &FolderDrag,
        target: Option<usize>,
    ) -> bool {
        let hidden = self.catalog_hidden_mask();
        let is_hidden = |f: usize| hidden.get(f) == Some(&true);
        let blocked = target.is_some_and(is_hidden)
            || matches!(source, FolderDrag::Folder(f) if is_hidden(*f));
        if blocked {
            self.toast = "숨긴 폴더는 옮기거나 대상으로 쓸 수 없습니다".into();
        }
        !blocked
    }

    /// The folder list heading with the hidden-folder button. The button
    /// stays even when every folder is hidden.
    pub(super) fn revamp_folder_heading(
        &mut self,
        ui: &mut egui::Ui,
        shown: usize,
        hidden_count: usize,
    ) {
        ui.horizontal(|ui| {
            ui::section_header(ui, Icon::Folder, "폴더", Some(shown));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if hidden_count > 0 {
                    ui.label(
                        RichText::new(hidden_count.to_string())
                            .size(12.)
                            .color(ui::t(ui).muted),
                    );
                }
                let tooltip = if self.catalog.view_read_only() {
                    "숨긴 폴더 관리 — 저장된 설정을 읽을 수 없어 보기만 가능합니다".to_string()
                } else {
                    format!("숨긴 폴더 관리 — {hidden_count}개 숨김")
                };
                let r = icons::icon_button(ui, Icon::Eye, &tooltip);
                #[cfg(test)]
                {
                    self.catalog.revamp.hidden_button = Some(r.rect);
                }
                if r.clicked() {
                    self.revamp_open_hidden_dialog(hidden_count);
                }
            });
        });
        if shown == 0 && hidden_count > 0 {
            ui::hint(
                ui,
                "모든 폴더가 숨겨져 있습니다 · 눈 아이콘에서 다시 표시할 수 있습니다",
            );
        }
    }

    /// The hidden-folder dialog, drawn while it is open in the folder view.
    pub(super) fn revamp_hidden_dialog(&mut self, ctx: &egui::Context, index: &Index) {
        let Some(mut dialog) = self.catalog.revamp.hidden_dialog.take() else {
            return;
        };
        let top = Topology::new(&self.catalog.folders);
        let explicit = &self.catalog.hidden_folders;
        let hidden = top.effective(explicit);
        // Another window, an undo or a deletion may have changed folders
        // since they were ticked: keep only choices that still apply.
        let mut dropped = 0;
        for (tab, checked) in [DialogTab::Reveal, DialogTab::Hide]
            .into_iter()
            .zip(dialog.checked.iter_mut())
        {
            let before = checked.len();
            checked.retain(|&id| top.live(id) && hidden[id] == (tab == DialogTab::Reveal));
            dropped += before - checked.len();
        }
        if dropped > 0 {
            dialog.notice = Some(format!(
                "폴더 상태가 바뀌어 선택 {dropped}개를 해제했습니다"
            ));
        }
        let rows = dialog_rows(
            &self.catalog.folders,
            &top,
            explicit,
            &hidden,
            index,
            dialog.tab,
        );
        let view = View {
            top: &top,
            explicit,
            hidden: &hidden,
            rows: &rows,
            hidden_count: hidden.iter().filter(|&&h| h).count(),
            read_only: self.catalog.view_read_only(),
        };
        let mut open = true;
        let command = ui::dialog(
            ctx,
            "catalog_hidden_folders",
            "숨긴 폴더 관리",
            [560., 600.],
            true,
            &mut open,
            |ui| dialog.ui(ui, &view),
        )
        .flatten()
        .or((!open).then_some(Command::Cancel));
        match command {
            None => self.catalog.revamp.hidden_dialog = Some(dialog),
            Some(command) => self.revamp_hidden_command(command),
        }
    }

    /// Carry out a dialog command against the folders as they are now.
    pub(super) fn revamp_hidden_command(&mut self, command: Command) {
        self.catalog.revamp.hidden_dialog = None;
        match command {
            Command::Cancel => {}
            Command::Hide(ids) => self.revamp_hide_folders(&ids),
            Command::Reveal(ids, below) => self.revamp_reveal_folders(&ids, below),
            Command::RevealAll => self.revamp_reveal_all(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trash_groups::Group;

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 20).unwrap()
    }

    fn folder(title: &str, parent: Option<usize>) -> Folder {
        Folder {
            title: title.into(),
            parent,
            open: true,
            deleted: false,
        }
    }

    /// A/{B/{B1},C}, D. Memo n is in folder n (0..=4); memo 5 is not filed.
    fn app() -> App {
        let mut app = App::sample(today());
        app.data.notes = (0..6)
            .map(|id| {
                let mut note = Note::new(&format!("note {id}"), Some(today()), id);
                note.created = today().and_hms_opt(12, 0, 0).unwrap();
                note
            })
            .collect::<Vec<_>>()
            .into();
        app.catalog.folders = vec![
            folder("A", None),
            folder("B", Some(0)),
            folder("B1", Some(1)),
            folder("C", Some(0)),
            folder("D", None),
        ];
        for id in 0..5 {
            app.catalog.assignments.insert(id, id);
        }
        app.catalog.tab = FOLDER_TAB;
        app
    }

    fn shown(app: &mut App) -> (Vec<usize>, Vec<usize>, usize) {
        let (folders, order, hidden, _) = app.revamp_shown(today());
        (folders, order, hidden)
    }

    fn marks(app: &App) -> Vec<usize> {
        app.catalog.hidden_folders.iter().copied().collect()
    }

    fn draw(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) {
        let _ = ctx.run(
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
        );
    }

    fn click(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        }
    }

    #[test]
    fn h01_hiding_a_parent_hides_its_subtree_only_in_the_folder_view() {
        let mut app = app();
        let dir = std::env::temp_dir();
        let before = app.snapshot(&dir);
        assert_eq!(
            shown(&mut app),
            (vec![0, 1, 2, 3, 4], vec![0, 1, 2, 3, 4, 5], 0)
        );
        app.revamp_hide_folders(&[0]);
        assert_eq!(marks(&app), [0, 1, 2, 3]);
        assert_eq!(shown(&mut app), (vec![4], vec![4, 5], 4));
        // Memos of hidden folders are still filed: not in the unfiled inbox.
        let (_, _, _, index) = app.revamp_shown(today());
        assert_eq!(index.groups[&Location::Folder(None)].active, [5]);
        let after = app.snapshot(&dir);
        assert!(after.notes == before.notes);
        assert_eq!(after.catalog_assignments, before.catalog_assignments);
        assert!(after.catalog_folders == before.catalog_folders);
        assert!(app.toast.contains("숨겼습니다"), "{}", app.toast);
        app.catalog.tab = PROJECT_TAB;
        app.expand_benchmark_projects();
        let (_, order, _) = shown(&mut app);
        assert!((0..6).all(|id| order.contains(&id)), "{order:?}");
    }

    #[test]
    fn h02_h03_revealing_one_folder_keeps_siblings_and_children_hidden() {
        let mut app = app();
        app.revamp_hide_folders(&[0]);
        app.revamp_reveal_folders(&[1], false);
        assert_eq!(marks(&app), [2, 3]);
        let (folders, order, hidden) = shown(&mut app);
        assert_eq!(folders, [0, 1, 4]);
        assert_eq!(order, [0, 1, 4, 5], "A and B with their own memos");
        assert_eq!(hidden, 2);

        app.catalog_history(false);
        assert_eq!(marks(&app), [0, 1, 2, 3]);
        app.revamp_reveal_folders(&[1], true);
        let (folders, order, _) = shown(&mut app);
        assert_eq!(folders, [0, 1, 2, 4]);
        assert!(order.contains(&2) && !order.contains(&3));
        // A alone: its children stay hidden.
        app.catalog_history(false);
        app.revamp_reveal_folders(&[0], false);
        assert_eq!(shown(&mut app).0, [0, 4]);
    }

    #[test]
    fn h04_folders_with_the_same_name_differ_by_path_and_id() {
        let mut app = app();
        app.catalog.folders = vec![
            folder("X", None),
            folder("B", Some(0)),
            folder("Y", None),
            folder("B", Some(2)),
        ];
        app.catalog.assignments.retain(|_, f| *f < 4);
        app.revamp_hide_folders(&[0, 2]);
        let (_, _, _, index) = app.revamp_shown(today());
        let top = Topology::new(&app.catalog.folders);
        let hidden = top.effective(&app.catalog.hidden_folders);
        let rows = dialog_rows(
            &app.catalog.folders,
            &top,
            &app.catalog.hidden_folders,
            &hidden,
            &index,
            DialogTab::Reveal,
        );
        let found: Vec<_> = rows
            .iter()
            .filter(|row| matches(row, " b "))
            .map(|row| (row.id, row.path.as_str()))
            .collect();
        assert_eq!(found, [(1, "X / B"), (3, "Y / B")]);
        assert_eq!(rows.iter().find(|r| r.id == 3).unwrap().count, 1);
        app.revamp_hidden_command(Command::Reveal(vec![3], false));
        assert_eq!(shown(&mut app).0, [2, 3]);
        assert_eq!(marks(&app), [0, 1]);
    }

    #[test]
    fn h05_with_every_folder_hidden_the_manager_stays_reachable() {
        let mut app = app();
        app.revamp_hide_folders(&[0, 4]);
        assert_eq!(shown(&mut app), (vec![], vec![5], 5));
        let ctx = egui::Context::default();
        draw(&mut app, &ctx, vec![]);
        draw(&mut app, &ctx, vec![]);
        let button = app.catalog.revamp.hidden_button.expect("manager button");
        let pos = button.center();
        draw(
            &mut app,
            &ctx,
            vec![egui::Event::PointerMoved(pos), click(pos, true)],
        );
        draw(&mut app, &ctx, vec![click(pos, false)]);
        let dialog = app.catalog.revamp.hidden_dialog.as_ref().expect("opened");
        assert_eq!(dialog.tab, DialogTab::Reveal);
        draw(&mut app, &ctx, vec![]);
        assert!(app.catalog.revamp.hidden_dialog.is_some(), "stays open");
        app.revamp_hidden_command(Command::RevealAll);
        assert!(marks(&app).is_empty());
        assert!(app.catalog.revamp.hidden_dialog.is_none());
        assert_eq!(shown(&mut app).0, [0, 1, 2, 3, 4]);
        // Nothing hidden: the dialog opens on the hide tab.
        app.revamp_open_hidden_dialog(0);
        assert_eq!(
            app.catalog.revamp.hidden_dialog.as_ref().unwrap().tab,
            DialogTab::Hide
        );
    }

    #[test]
    fn h06_escape_cancel_or_nothing_ticked_changes_nothing() {
        let mut app = app();
        app.revamp_hide_folders(&[1]);
        let dir = std::env::temp_dir();
        let before = app.snapshot(&dir);
        let undo = app.catalog.undo.len();
        let ctx = egui::Context::default();
        app.revamp_open_hidden_dialog(2);
        app.catalog.revamp.hidden_dialog.as_mut().unwrap().checked[0].insert(1);
        draw(&mut app, &ctx, vec![]);
        assert!(app.catalog_modal_open());
        draw(
            &mut app,
            &ctx,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }],
        );
        assert!(app.catalog.revamp.hidden_dialog.is_none());
        assert_eq!(marks(&app), [1, 2]);
        app.revamp_open_hidden_dialog(2);
        app.revamp_hidden_command(Command::Cancel);
        app.revamp_hidden_command(Command::Reveal(vec![], true));
        app.revamp_hidden_command(Command::Hide(vec![]));
        assert_eq!(app.toast, "바뀐 숨김 상태가 없습니다");
        assert_eq!(app.catalog.undo.len(), undo);
        assert!(app.snapshot(&dir) == before);
    }

    fn text_center(out: &egui::FullOutput, text: &str) -> Option<egui::Pos2> {
        out.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(t) if t.galley.job.text == text => Some(t.pos + t.galley.size() / 2.),
            _ => None,
        })
    }

    #[test]
    fn h04_h06_ticking_rows_in_the_dialog_with_clicks_and_searching() {
        let mut app = app();
        app.revamp_hide_folders(&[0]);
        app.revamp_open_hidden_dialog(4);
        let ctx = egui::Context::default();
        let run = |app: &mut App, events| {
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
        for _ in 0..3 {
            run(&mut app, vec![]);
        }
        let out = run(&mut app, vec![]);
        let pos = text_center(&out, "A / B").expect("row of B in the dialog");
        for (ticked, expected) in [(true, BTreeSet::from([1])), (false, BTreeSet::new())] {
            run(
                &mut app,
                vec![egui::Event::PointerMoved(pos), click(pos, true)],
            );
            run(&mut app, vec![click(pos, false)]);
            let dialog = app.catalog.revamp.hidden_dialog.as_ref().unwrap();
            assert_eq!(dialog.checked[0], expected, "ticked {ticked}");
        }
        // A ticked row stays ticked while a search hides it.
        let dialog = app.catalog.revamp.hidden_dialog.as_mut().unwrap();
        dialog.checked[0].insert(1);
        dialog.query = "B1".into();
        let out = run(&mut app, vec![]);
        assert!(text_center(&out, "A / B").is_none());
        assert!(text_center(&out, "A / B / B1").is_some());
        assert!(text_center(&out, "검색 결과 밖에서 선택한 1개 포함").is_some());
        assert_eq!(marks(&app), [0, 1, 2, 3], "nothing applied yet");
    }

    #[test]
    fn h07_hiding_clears_selection_preview_drag_and_stale_targets() {
        let mut app = app();
        app.catalog.folder_selected = Some(2);
        app.catalog.selected = Some(2);
        app.catalog.selection.active = true;
        app.catalog.selection.items.extend([1, 2, 4]);
        app.catalog.rename = Some(1);
        app.catalog.hover_folder = Some((1, 0.));
        app.catalog.dragging = Some((FolderDrag::Notes(vec![2]), egui::Pos2::ZERO));
        shown(&mut app);
        app.revamp_hide_folders(&[1]);
        assert_eq!(app.catalog.folder_selected, Some(0), "nearest shown parent");
        assert!(app.catalog.rename.is_none());
        assert!(app.catalog.hover_folder.is_none());
        assert!(app.catalog.dragging.is_none());
        shown(&mut app);
        assert!(app.catalog.selected.is_none());
        assert!(!app.catalog.selection.items.contains(&1));
        assert!(!app.catalog.selection.items.contains(&2));

        assert_eq!(app.catalog_folder_targets(), [0, 3, 4]);
        assert!(!app.revamp_drop_allowed(&FolderDrag::Notes(vec![5]), Some(1)));
        assert!(!app.revamp_drop_allowed(&FolderDrag::Folder(2), Some(4)));
        assert!(app.revamp_drop_allowed(&FolderDrag::Folder(3), Some(4)));
        app.catalog_batch_action(vec![5], BatchAction::Folder(Some(2)));
        assert_eq!(app.catalog.assignments.get(&5), None);
        assert_eq!(app.toast, "숨긴 폴더로는 옮길 수 없습니다");
    }

    #[test]
    fn h07_the_row_hide_icon_hides_with_a_real_click() {
        let mut app = app();
        let ctx = egui::Context::default();
        draw(&mut app, &ctx, vec![]);
        draw(&mut app, &ctx, vec![]);
        let row = app
            .catalog
            .drag_targets
            .iter()
            .find_map(|&(rect, f)| (f == Some(1)).then_some(rect))
            .expect("folder B row");
        draw(
            &mut app,
            &ctx,
            vec![egui::Event::PointerMoved(row.center())],
        );
        let icon = egui::pos2(row.right() - 16., row.center().y);
        draw(
            &mut app,
            &ctx,
            vec![egui::Event::PointerMoved(icon), click(icon, true)],
        );
        draw(&mut app, &ctx, vec![click(icon, false)]);
        draw(&mut app, &ctx, vec![]);
        assert_eq!(marks(&app), [1, 2], "{}", app.toast);
        assert!(app.catalog.dragging.is_none());
        assert!(!app.catalog.drag_targets.iter().any(|&(_, f)| f == Some(1)));
        assert_eq!(app.catalog.folders[1].parent, Some(0));
    }

    #[test]
    fn h09_undo_and_redo_restore_exactly_the_changed_marks() {
        let mut app = app();
        app.revamp_hide_folders(&[1]);
        app.revamp_hide_folders(&[3]);
        assert_eq!(marks(&app), [1, 2, 3]);
        app.catalog_history(false);
        assert_eq!(marks(&app), [1, 2]);
        app.catalog_history(false);
        assert!(marks(&app).is_empty());
        assert!(app.toast.contains("다시 표시"), "{}", app.toast);
        app.catalog_history(true);
        assert_eq!(marks(&app), [1, 2]);
        // Marks that existed before stay when the later command is undone.
        app.revamp_hide_folders(&[0]);
        app.catalog_history(false);
        assert_eq!(marks(&app), [1, 2]);
        for _ in 0..40 {
            app.revamp_hide_folders(&[4]);
            app.revamp_reveal_all();
        }
        assert_eq!(app.catalog.undo.len(), 30);
        assert!(app.catalog.redo.is_empty());
    }

    #[test]
    fn h10_structure_changes_refuse_stale_undo_and_keep_restorable_marks() {
        let mut app = app();
        app.revamp_hide_folders(&[1]);
        app.catalog.folders[1].title = "renamed".into();
        app.catalog.folders[0].open = false;
        app.catalog_history(false);
        assert!(marks(&app).is_empty(), "rename or folding keeps undo");
        app.catalog_history(true);
        assert_eq!(marks(&app), [1, 2]);

        assert!(app.catalog.move_folder(3, Some(4)));
        let undo = app.catalog.undo.len();
        app.catalog_history(false);
        assert_eq!(marks(&app), [1, 2], "refused, nothing changed");
        assert_eq!(app.catalog.undo.len(), undo - 1);
        assert!(app.toast.contains("숨김 작업을 되돌릴 수 없습니다"));

        // Delete A with its memos while B is hidden: B keeps its mark and
        // is hidden again once the group comes back.
        app.trash_catalog_folder_with_notes(0);
        assert!(app.catalog.folders[1].deleted);
        assert_eq!(marks(&app), [1, 2]);
        assert_eq!(shown(&mut app).2, 0);
        app.restore_group(Group::Folder(0));
        assert!(!app.catalog.folders[1].deleted);
        let (folders, _, hidden) = shown(&mut app);
        assert_eq!(hidden, 2);
        assert!(!folders.contains(&1) && !folders.contains(&2));

        // "Delete folder, keep memos" cannot be restored: its own mark goes,
        // its child keeps one and stays hidden under the new parent.
        app.catalog.remove_folder(1);
        assert_eq!(marks(&app), [2]);
        assert_eq!(app.catalog.folders[2].parent, Some(0));
        assert_eq!(shown(&mut app).0, [0, 4, 3], "C was moved under D above");
    }

    #[test]
    fn h11_stale_choices_invalid_ids_and_cycles_are_handled() {
        let mut app = app();
        app.revamp_hide_folders(&[0]);
        app.revamp_open_hidden_dialog(4);
        app.catalog.revamp.hidden_dialog.as_mut().unwrap().checked[0].extend([1, 2]);
        // Another window shows B meanwhile.
        app.revamp_reveal_folders(&[1], false);
        let ctx = egui::Context::default();
        draw(&mut app, &ctx, vec![]);
        let dialog = app.catalog.revamp.hidden_dialog.as_ref().unwrap();
        assert_eq!(dialog.checked[0], BTreeSet::from([2]));
        assert!(dialog.notice.as_deref().unwrap().contains("1개"));
        let marks_before = marks(&app);
        app.revamp_hidden_command(Command::Reveal(vec![99, 1, 4], false));
        assert_eq!(marks(&app), marks_before, "only invalid or shown IDs");
        app.revamp_hidden_command(Command::Hide(vec![99]));
        assert_eq!(marks(&app), marks_before);

        let mut app = self::app();
        app.catalog.folders[0].parent = Some(2); // A -> B1 -> B -> A
        app.revamp_hide_folders(&[1]);
        let (folders, _, hidden) = shown(&mut app);
        assert_eq!(hidden + folders.len(), 5);
        app.revamp_reveal_folders(&[2], true);
        assert_eq!(app.catalog.folders[0].parent, Some(2), "parents untouched");
        assert!(shown(&mut app).0.contains(&2));
    }

    #[test]
    fn h12_hidden_folders_stay_in_every_other_view() {
        let mut app = app();
        app.data.notes[1].project = Some(0);
        app.data.notes[2].wiki = true;
        let windows = app.studio.windows.len();
        app.revamp_hide_folders(&[0]);
        assert!((0..6).all(|id| app.visible(id)));
        let all = app.catalog_filtered_ids();
        assert!((0..6).all(|id| all.contains(&id)), "{all:?}");
        assert_eq!(app.data.notes[2].folder, None, "wiki folder untouched");
        assert!(app.data.notes[2].wiki);
        assert_eq!(app.studio.windows.len(), windows);
        app.catalog.tab = PROJECT_TAB;
        app.expand_benchmark_projects();
        app.revamp_shown(today());
        let (_, _, _, index) = app.revamp_shown(today());
        let project = &index.groups[&Location::Project(super::ProjectBranch::Project(0))];
        assert_eq!(project.active, [1]);
    }
}
