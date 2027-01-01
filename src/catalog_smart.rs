//! User smart folders (M5-1): saved queries shown as virtual groups under
//! the M4 smart groups ("내 스마트 폴더"), their cached results, the editor,
//! and the commands of their rows. The memos stay where they are: a smart
//! folder is never a drop target, and making, changing or deleting one
//! changes no memo, folder or project.
use super::index::{Index, Location};
use super::m5::{self, SmartDef, IN_FOLDERS, IN_PROJECTS};
use super::nav::NavPrefs;
use super::query::{
    self, Attachment, Combine, Condition, DateRange, Field, Problem, QueryDef, ScheduleMatch,
    StateMatch,
};
use super::revamp::Scope;
use super::*;
use crate::icons::{self, Icon};
use std::rc::Rc;

/// Glyphs a smart folder can wear (the existing vector icons).
pub(super) const ICONS: [Icon; 12] = [
    Icon::Filter,
    Icon::Star,
    Icon::Flag,
    Icon::Alarm,
    Icon::Calendar,
    Icon::Today,
    Icon::Book,
    Icon::Folder,
    Icon::Grid,
    Icon::History,
    Icon::Pin,
    Icon::Notes,
];

pub(super) fn icon_of(def: &SmartDef) -> Icon {
    ICONS
        .get(usize::from(def.icon))
        .copied()
        .unwrap_or(Icon::Filter)
}

/// The preview of the editor waits this long after a change (seconds).
const PREVIEW_DELAY: f64 = 0.15;
/// Attachments are read again at most this often while memos change.
const CONTENTS_EVERY: std::time::Duration = std::time::Duration::from_secs(1);

/// A user smart folder as the projection uses it.
#[derive(Clone, Debug)]
pub(super) struct Mine {
    pub id: u64,
    /// Its memos (any order; the view sorts them), `None` when its query
    /// has a problem (대상 없음 …): it lists nothing then.
    pub ids: Option<Rc<Vec<usize>>>,
    /// What the result was worked out for (0: not worked out, folded).
    pub key: u64,
}

/// A result with the dependency key it was worked out for.
type Entry = (u64, Option<Rc<Vec<usize>>>);

/// Results by (view, smart folder) with the dependency key they are for.
#[derive(Default)]
pub(super) struct MineCache {
    entries: HashMap<(usize, u64), Entry>,
    /// Attachments: (note revision, when read, epoch).
    contents: Option<(u64, std::time::Instant, u64)>,
    /// Queries evaluated (tests and benchmarks).
    pub(super) evaluations: u64,
}

impl MineCache {
    /// The last result of a smart folder in a view (empty: none).
    pub(super) fn result(&self, tab: usize, id: u64) -> Vec<usize> {
        self.entries
            .get(&(tab, id))
            .and_then(|(_, ids)| ids.as_ref())
            .map_or_else(Vec::new, |ids| ids.to_vec())
    }

    /// The epoch of memo contents for attachment conditions: moves on when
    /// memos changed, at most once a second (the editor borrows memos for
    /// writing every frame; reading every body each frame is not done).
    fn contents_epoch(&mut self, revision: u64) -> u64 {
        let now = std::time::Instant::now();
        match self.contents {
            Some((at, when, epoch))
                if at != revision && now.duration_since(when) >= CONTENTS_EVERY =>
            {
                self.contents = Some((revision, now, epoch + 1));
                epoch + 1
            }
            Some((_, _, epoch)) => epoch,
            None => {
                self.contents = Some((revision, now, 0));
                0
            }
        }
    }
}

/// What a query result depends on beyond the query itself.
pub(super) struct MineInputs<'a> {
    pub tab: usize,
    pub index: &'a Index,
    pub epoch: u64,
    pub today: NaiveDate,
    pub open: &'a [usize],
    pub titles: Option<u64>,
    pub schedules: Option<u64>,
    pub activity: Option<u64>,
}

/// The memos a smart folder may list in the view: those of the view's
/// groups, without the folder view's hidden folders.
fn candidates(app: &App, index: &Index, tab: usize) -> Vec<usize> {
    let folder_view = tab == FOLDER_TAB;
    let hidden = if folder_view {
        index.topology.effective(&app.catalog.hidden_folders)
    } else {
        Vec::new()
    };
    let mut ids: Vec<usize> = index
        .groups
        .iter()
        .filter(|(node, _)| {
            matches!(node, Location::Folder(_)) == folder_view
                && !matches!(node, Location::Folder(Some(f)) if hidden.get(*f) == Some(&true))
        })
        .flat_map(|(_, m)| m.active.iter().chain(&m.completed).chain(&m.wiki).copied())
        .collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

impl App {
    /// Whether recorded activity times are there to read (M5-4: they are
    /// recorded from now on; older memos have none, which conditions on
    /// them treat as unknown).
    pub(super) fn revamp_activity_recorded(&self) -> bool {
        true
    }

    /// The user smart folders of the view with their memos. A result is
    /// worked out only while its section is open or it is selected, and
    /// again only when something it reads changed (`MineInputs`, the
    /// folder view's hidden folders, the query).
    /// What the user smart folders worked out now read besides the index
    /// (the projection then keeps those fingerprints too).
    pub(super) fn revamp_mine_reads(
        &self,
        tab: usize,
        nav: &NavPrefs,
        scope: Scope,
    ) -> query::Reads {
        let mut all = query::Reads::default();
        for def in self.catalog.m5.smart_in(tab) {
            if !nav.fold_mine || scope == Scope::User(def.id) {
                let r = def.query.reads();
                all.schedules |= r.schedules;
                all.open |= r.open;
                all.titles |= r.titles;
                all.contents |= r.contents;
                all.activity |= r.activity;
            }
        }
        all
    }

    pub(super) fn revamp_mine(
        &self,
        cache: &mut MineCache,
        nav: &NavPrefs,
        scope: Scope,
        inputs: &MineInputs,
    ) -> Vec<Mine> {
        let tab = inputs.tab;
        let defs = self.catalog.m5.smart_in(tab);
        let mut out = Vec::with_capacity(defs.len());
        let mut pool: Option<Vec<usize>> = None;
        let activity = self.revamp_activity_recorded();
        for def in defs {
            let needed = !nav.fold_mine || scope == Scope::User(def.id);
            if !needed {
                out.push(Mine {
                    id: def.id,
                    ids: None,
                    key: 0,
                });
                continue;
            }
            let reads = def.query.reads();
            let key = crate::lists::key((
                (def.id, &def.query),
                (inputs.epoch, inputs.today, tab),
                (tab == FOLDER_TAB).then_some(&self.catalog.hidden_folders),
                reads.schedules.then_some(inputs.schedules),
                reads.titles.then_some(inputs.titles),
                reads.open.then_some(inputs.open),
                reads
                    .contents
                    .then(|| cache.contents_epoch(self.data.notes.revision())),
                reads.activity.then_some(inputs.activity),
                activity,
            ))
            .max(1);
            let ids = match cache.entries.get(&(tab, def.id)) {
                Some((k, ids)) if *k == key => ids.clone(),
                _ => {
                    let pool = pool.get_or_insert_with(|| candidates(self, inputs.index, tab));
                    cache.evaluations += 1;
                    let ids = query::select(
                        self,
                        &def.query,
                        inputs.today,
                        inputs.open,
                        activity,
                        pool.iter().copied(),
                    )
                    .map(Rc::new);
                    cache.entries.insert((tab, def.id), (key, ids.clone()));
                    ids
                }
            };
            out.push(Mine {
                id: def.id,
                ids,
                key,
            });
        }
        // Results of deleted smart folders go.
        let live: HashSet<u64> = self.catalog.m5.smart.iter().map(|d| d.id).collect();
        cache.entries.retain(|(_, id), _| live.contains(id));
        out
    }

    /// A general folder's path "A / B" (cycles cut).
    fn revamp_folder_path_name(&self, f: usize) -> String {
        let folders = &self.catalog.folders;
        let Some(first) = folders.get(f) else {
            return format!("폴더 #{f}");
        };
        let mut parts = vec![first.title.clone()];
        let mut seen = HashSet::from([f]);
        let mut at = f;
        while let Some(p) = folders[at]
            .parent
            .filter(|&p| p < folders.len() && seen.insert(p))
        {
            parts.push(folders[p].title.clone());
            at = p;
        }
        parts.reverse();
        parts.join(" / ")
    }

    /// A project folder's path "프로젝트 › A › B".
    fn revamp_project_folder_name(&self, f: usize) -> String {
        let all = &self.catalog.project_folders;
        let Some(first) = all.get(f) else {
            return "선택하세요".into();
        };
        let mut parts = vec![first.title.clone()];
        let mut at = f;
        while let Some(p) = all[at]
            .parent
            .filter(|&p| p < at && all[p].project == all[at].project)
        {
            parts.push(all[p].title.clone());
            at = p;
        }
        parts.push(
            self.data
                .projects
                .get(first.project)
                .cloned()
                .unwrap_or_default(),
        );
        parts.reverse();
        parts.join(" › ")
    }

    /// A readable line of a query: "모두 충족: 메모 상태 미완료(활성) · …".
    /// Looks up only the groups it names (drawn while hovering).
    pub(super) fn revamp_query_summary(&self, query: &QueryDef) -> String {
        let project = |p: usize| {
            self.data
                .projects
                .get(p)
                .cloned()
                .unwrap_or_else(|| format!("프로젝트 #{p}"))
        };
        let below = |name: String, below: bool| {
            if below {
                format!("{name} (하위 포함)")
            } else {
                name
            }
        };
        let parts: Vec<String> = query
            .conditions
            .iter()
            .map(|c| {
                let value = match c {
                    Condition::Project { project: p } => {
                        p.map_or_else(|| "미지정".to_string(), project)
                    }
                    Condition::Folder { folder, below: b } => folder.map_or_else(
                        || "미지정".to_string(),
                        |f| below(self.revamp_folder_path_name(f), *b),
                    ),
                    Condition::ProjectFolder { folder, below: b } => {
                        below(self.revamp_project_folder_name(*folder), *b)
                    }
                    Condition::State { state } => state.title().to_string(),
                    Condition::Wiki { wiki } => (if *wiki { "위키" } else { "일반" }).into(),
                    Condition::Created { range }
                    | Condition::Modified { range }
                    | Condition::Accessed { range }
                    | Condition::Classified { range } => range.title(),
                    Condition::Schedule { schedule } => schedule.title(),
                    Condition::Starred { starred } => {
                        (if *starred { "중요" } else { "중요 아님" }).into()
                    }
                    Condition::Sticker { open } => (if *open {
                        "열려 있음"
                    } else {
                        "닫혀 있음"
                    })
                    .into(),
                    Condition::Title { text } => format!("‘{}’ 포함", text.trim()),
                    Condition::Attachment { kind } => kind.title().to_string(),
                };
                format!("{} {value}", c.field().title())
            })
            .collect();
        let combine = match query.combine {
            Combine::All => "모두 충족",
            Combine::Any => "하나 이상 충족",
        };
        format!("{combine}: {}", parts.join(" · "))
    }

    /// Select a user smart folder (and clear a selected smart group).
    pub(super) fn revamp_select_mine(&mut self, id: u64) {
        let tab = self.revamp_tab();
        self.catalog.revamp.smart[tab] = None;
        self.catalog.revamp.mine[tab] = Some(id);
        self.catalog.revamp.peek = false;
    }

    /// Only exact, compatible AND constraints are safe creation defaults.
    /// A subtree does not identify a particular folder. Never mark done,
    /// create a schedule or convert the new memo to a wiki automatically.
    pub(super) fn revamp_smart_defaults(
        &self,
    ) -> Option<(Option<usize>, super::projects::ProjectLocation, bool)> {
        use super::projects::ProjectLocation;
        use super::query::{Combine, Condition};
        let tab = self.revamp_tab();
        let Some(id) = self.catalog.revamp.mine[tab] else {
            return (self.catalog.revamp.smart[tab] == Some(super::nav::Smart::Starred))
                .then_some((None, ProjectLocation::root(None), true));
        };
        let def = self.catalog.m5.smart(id)?;
        let q = &def.query;
        if !def.shows_in(tab) || q.combine != Combine::All || !q.problems(self, true).is_empty() {
            return None;
        }
        fn agree<T: Copy + Eq>(slot: &mut Option<T>, value: T) -> Option<()> {
            if slot.is_some_and(|v| v != value) {
                return None;
            }
            *slot = Some(value);
            Some(())
        }
        let (mut folder, mut project, mut inner, mut starred) = (None, None, None, None);
        for condition in &q.conditions {
            match *condition {
                Condition::Folder {
                    folder: f,
                    below: false,
                } => agree(&mut folder, f)?,
                Condition::Project { project: p } => agree(&mut project, p)?,
                Condition::ProjectFolder {
                    folder: f,
                    below: false,
                } => {
                    agree(
                        &mut project,
                        Some(self.catalog.project_folders.get(f)?.project),
                    )?;
                    agree(&mut inner, f)?;
                }
                Condition::Starred { starred: s } => agree(&mut starred, s)?,
                _ => {}
            }
        }
        let folder = folder.flatten();
        let place = ProjectLocation {
            project: project.flatten(),
            folder: inner,
        };
        if folder.is_some_and(|f| !self.revamp_rule_folder_ok(f))
            || (place.project.is_some() && !self.revamp_rule_place_ok(place))
        {
            return None;
        }
        Some((folder, place, starred.unwrap_or(false)))
    }

    pub(super) fn revamp_new_smart_memo(&mut self) -> Option<usize> {
        let (folder, place, starred) = self.revamp_smart_defaults()?;
        let id = self.revamp_create_project_memo(place);
        if let Some(f) = folder {
            self.catalog.assign_notes(&[id], Some(f));
        }
        self.data.notes[id].starred = starred;
        self.catalog.selected = Some(id);
        self.catalog.selected_day = None;
        self.catalog.revamp.scroll_to = Some(super::revamp::ScrollTo::Memo(id));
        self.saving.request();
        Some(id)
    }

    /// Open the editor for a new smart folder of the current view.
    pub(super) fn revamp_new_mine(&mut self) {
        if !self.catalog.m5.can_add() {
            self.toast = if self.catalog.m5.read_only() {
                "저장된 보기 설정을 이 버전이 읽을 수 없어 바꿀 수 없어요".into()
            } else {
                format!("스마트 폴더는 {}개까지 만들 수 있어요", m5::SMART_LIMIT)
            };
            return;
        }
        let tab = self.revamp_tab();
        let count = self.catalog.m5.smart.len() + 1;
        let draft = SmartDef {
            name: format!("스마트 폴더 {count}"),
            views: if tab == FOLDER_TAB {
                IN_FOLDERS
            } else {
                IN_PROJECTS
            },
            query: QueryDef {
                combine: Combine::All,
                conditions: vec![Field::State.condition()],
            },
            ..Default::default()
        };
        self.catalog.revamp.mine_editor = Some(Editor::new(None, draft));
    }

    pub(super) fn revamp_edit_mine(&mut self, id: u64) {
        if let Some(def) = self.catalog.m5.smart(id) {
            self.catalog.revamp.mine_editor = Some(Editor::new(Some(id), def.clone()));
        }
    }

    /// A command of a smart folder row's menu.
    pub(super) fn revamp_mine_act(&mut self, id: u64, act: MineAct) {
        let tab = self.revamp_tab();
        let store = &mut self.catalog.m5;
        match act {
            MineAct::Edit => self.revamp_edit_mine(id),
            MineAct::Sort => self.revamp_open_sort(super::sort::SortScope::Smart(id)),
            MineAct::Duplicate => match store.duplicate_smart(id) {
                Some(_) => {
                    self.toast = "스마트 폴더를 복제했어요".into();
                    self.saving.request();
                }
                None => {
                    self.toast = format!("스마트 폴더는 {}개까지 만들 수 있어요", m5::SMART_LIMIT)
                }
            },
            MineAct::Favorite => {
                store.toggle_favorite(id);
                self.saving.request();
            }
            MineAct::Up | MineAct::Down => {
                store.move_smart(id, tab, act == MineAct::Up);
                self.saving.request();
            }
            MineAct::Delete => self.catalog.revamp.mine_delete = Some(id),
        }
    }

    /// Delete a smart folder (after its confirmation). Memos, folders and
    /// projects stay as they are.
    pub(super) fn revamp_delete_mine(&mut self, id: u64) {
        let kept = self.catalog.m5.keep_smart(id);
        if let Some(def) = self.catalog.m5.remove_smart(id) {
            for scope in &mut self.catalog.revamp.mine {
                if *scope == Some(id) {
                    *scope = None;
                }
            }
            self.toast = format!(
                "‘{}’ 스마트 폴더를 삭제했어요 · 메모는 그대로예요",
                def.name
            );
            if let Some(kept) = kept {
                let undo = super::undo::ViewUndo::Mine(Box::new(kept));
                self.revamp_offer(super::undo::ToastAction::View(Box::new(undo)));
            }
            self.saving.request();
        }
    }

    /// The editor and the delete confirmation of smart folders.
    pub(super) fn revamp_mine_dialogs(&mut self, ctx: &egui::Context, index: &Index) {
        if let Some(id) = self.catalog.revamp.mine_delete.take() {
            if let Some(name) = self.catalog.m5.smart(id).map(|d| d.name.clone()) {
                let mut open = true;
                let mut choice = None;
                ui::dialog(
                    ctx,
                    "catalog_mine_delete",
                    "스마트 폴더 삭제",
                    [400., 120.],
                    true,
                    &mut open,
                    |ui| {
                        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
                        {
                            choice = Some(false);
                        }
                        let name = RichText::new(format!("‘{name}’")).strong();
                        ui.add(egui::Label::new(name).truncate());
                        ui::hint(ui, "메모는 그대로 남아요");
                        let (delete, cancel) = ui::dialog_buttons(ui, "삭제", "취소");
                        if delete || cancel {
                            choice = Some(delete);
                        }
                    },
                );
                match choice {
                    Some(true) => self.revamp_delete_mine(id),
                    Some(false) => {}
                    None if open => self.catalog.revamp.mine_delete = Some(id),
                    None => {}
                }
            }
        }
        let Some(mut editor) = self.catalog.revamp.mine_editor.take() else {
            return;
        };
        let now = ctx.input(|i| i.time);
        let tab = self.revamp_tab();
        let today = Local::now().date_naive();
        if editor.preview_due(now) {
            let open: Vec<usize> = self.studio.open_windows();
            let activity = self.revamp_activity_recorded();
            let pool = candidates(self, index, tab);
            self.catalog.revamp.mine_cache.evaluations += 1;
            let mut ids = query::select(self, &editor.draft.query, today, &open, activity, pool);
            if let Some(ids) = &mut ids {
                ids.sort_by(|&a, &b| {
                    self.data.notes[b]
                        .created
                        .cmp(&self.data.notes[a].created)
                        .then(a.cmp(&b))
                });
            }
            // Keep the sorted IDs, not a copy of every matching title.
            editor.preview = Some((editor.generation, ids));
            editor.preview_page = 0;
        } else if editor
            .preview
            .as_ref()
            .is_none_or(|p| p.0 != editor.generation)
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }
        let mut open = true;
        let mut done = None;
        let choices = Choices::of(self);
        let activity = self.revamp_activity_recorded();
        editor.missing = missing(&editor.draft.query.problems(self, activity));
        ui::dialog(
            ctx,
            "catalog_mine_editor",
            if editor.id.is_some() {
                "스마트 폴더 편집"
            } else {
                "새 스마트 폴더"
            },
            [600., 560.],
            true,
            &mut open,
            |ui| {
                if ui::escape_pressed(ui) {
                    done = Some(false);
                }
                done = editor
                    .ui(ui, &choices, activity, now, &self.data.notes)
                    .or(done);
            },
        );
        match done {
            Some(true) => self.revamp_save_mine(editor),
            Some(false) => {}
            None if open => self.catalog.revamp.mine_editor = Some(editor),
            None => {}
        }
    }

    /// Save the editor's smart folder, checked once more.
    fn revamp_save_mine(&mut self, editor: Editor) {
        let mut def = editor.draft;
        def.name = m5::shorten_name(&def.name);
        let activity = self.revamp_activity_recorded();
        if def.name.is_empty() || def.views == 0 || !def.query.problems(self, activity).is_empty() {
            self.toast = "스마트 폴더를 저장하지 못했어요: 조건을 확인하세요".into();
            self.catalog.revamp.mine_editor = Some(Editor {
                draft: def,
                ..editor
            });
            return;
        }
        for c in &mut def.query.conditions {
            if let Condition::Title { text } = c {
                *text = text.trim().to_string();
            }
        }
        let tab = self.revamp_tab();
        let saved = match editor.id {
            Some(id) => {
                def.id = id;
                self.catalog.m5.update_smart(def).then_some(id)
            }
            None => self.catalog.m5.add_smart(def),
        };
        match saved {
            Some(id) => {
                self.catalog.nav.views[tab].fold_mine = false;
                if self.catalog.m5.smart(id).is_some_and(|d| d.shows_in(tab)) {
                    self.revamp_select_mine(id);
                }
                self.toast = if editor.id.is_some() {
                    "스마트 폴더를 고쳤어요".into()
                } else {
                    "스마트 폴더를 만들었어요".into()
                };
                self.saving.request();
            }
            None => {
                self.toast = "스마트 폴더를 저장하지 못했어요".into();
            }
        }
    }
}

#[cfg(test)]
impl App {
    /// Benchmarks: `count` smart folders of the folder view, each with
    /// `conditions` conditions (mixed fields), the section open.
    pub(crate) fn bench_mine(&mut self, count: usize, conditions: usize) {
        let pool = [
            Condition::State {
                state: StateMatch::Active,
            },
            Condition::Created {
                range: DateRange::Last { days: 30 },
            },
            Condition::Title {
                text: "메모 1".into(),
            },
            Condition::Starred { starred: false },
            Condition::Schedule {
                schedule: ScheduleMatch::Dated,
            },
            Condition::Wiki { wiki: false },
            Condition::Project { project: None },
            Condition::Sticker { open: false },
        ];
        for k in 0..count {
            let conditions = (0..conditions.clamp(1, query::MAX_CONDITIONS))
                .map(|c| pool[(c + k) % pool.len()].clone())
                .collect();
            self.catalog.m5.add_smart(SmartDef {
                name: format!("벤치 {k}"),
                views: IN_FOLDERS | IN_PROJECTS,
                query: QueryDef {
                    combine: if k % 2 == 0 {
                        Combine::All
                    } else {
                        Combine::Any
                    },
                    conditions,
                },
                ..Default::default()
            });
        }
        for view in &mut self.catalog.nav.views {
            view.fold_mine = false;
        }
    }

    /// Benchmarks: select the `k`th smart folder (or none).
    pub(crate) fn bench_select_mine(&mut self, k: Option<usize>) {
        let tab = self.revamp_tab();
        self.catalog.revamp.mine[tab] = k.and_then(|k| self.catalog.m5.smart.get(k)).map(|d| d.id);
    }

    /// Benchmarks: queries evaluated so far.
    pub(crate) fn bench_mine_evaluations(&self) -> u64 {
        self.catalog.revamp.mine_cache.evaluations
    }

    /// Benchmarks: forget every smart folder result (a cold start).
    pub(crate) fn bench_mine_cold(&mut self) {
        self.catalog.revamp.mine_cache.entries.clear();
    }
}

/// Commands of a smart folder row.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum MineAct {
    Edit,
    /// Its memo order (M5-2).
    Sort,
    Duplicate,
    Favorite,
    Up,
    Down,
    Delete,
}

/// The menu of a smart folder row.
pub(super) fn mine_menu(ui: &mut egui::Ui, favorite: bool, editable: bool) -> Option<MineAct> {
    let mut act = None;
    ui.add_enabled_ui(editable, |ui| {
        for (a, icon, label) in [
            (MineAct::Edit, Icon::Edit, "조건 편집"),
            (MineAct::Sort, Icon::Sort, "메모 정렬…"),
            (MineAct::Duplicate, Icon::Copy, "복제"),
            (
                MineAct::Favorite,
                Icon::Star,
                if favorite {
                    "즐겨찾기 해제"
                } else {
                    "즐겨찾기 (맨 위에)"
                },
            ),
            (MineAct::Up, Icon::ChevronUp, "위로 이동"),
            (MineAct::Down, Icon::ChevronDown, "아래로 이동"),
            (MineAct::Delete, Icon::Trash, "삭제…"),
        ] {
            if icons::menu_item(ui, icon, label, None).clicked() {
                act = Some(a);
                ui.close_menu();
            }
        }
    });
    act
}

/// Folders, projects and project folders the editor offers, by typed ID.
pub(super) struct Choices {
    pub(super) projects: Vec<(usize, String)>,
    pub(super) folders: Vec<(usize, String)>,
    pub(super) project_folders: Vec<(usize, String)>,
    /// Names of every folder / project / project folder, for references.
    folder_names: Vec<String>,
    project_names: Vec<String>,
    project_folder_names: Vec<String>,
}

impl Choices {
    pub(super) fn of(app: &App) -> Self {
        let folders = &app.catalog.folders;
        let path = |mut f: usize| {
            let mut parts = vec![folders[f].title.clone()];
            let mut seen = HashSet::from([f]);
            while let Some(p) = folders[f]
                .parent
                .filter(|&p| p < folders.len() && seen.insert(p))
            {
                parts.push(folders[p].title.clone());
                f = p;
            }
            parts.reverse();
            parts.join(" / ")
        };
        let hidden = |f: usize| app.catalog.hidden_folders.contains(&f);
        let pf = &app.catalog.project_folders;
        let pf_path = |mut f: usize| {
            let mut parts = vec![pf[f].title.clone()];
            while let Some(p) = pf[f]
                .parent
                .filter(|&p| p < f && pf[p].project == pf[f].project)
            {
                parts.push(pf[p].title.clone());
                f = p;
            }
            let project = app
                .data
                .projects
                .get(pf[f].project)
                .cloned()
                .unwrap_or_default();
            parts.push(project);
            parts.reverse();
            parts.join(" › ")
        };
        let live_project = |p: usize| {
            p < app.data.projects.len()
                && !app.extra.deleted_projects.contains(&p)
                && !app.extra.hidden_projects.contains(&p)
        };
        Self {
            projects: (0..app.data.projects.len())
                .filter(|&p| live_project(p))
                .map(|p| (p, app.data.projects[p].clone()))
                .collect(),
            folders: (0..folders.len())
                .filter(|&f| !folders[f].deleted)
                .map(|f| {
                    let name = path(f);
                    (
                        f,
                        if hidden(f) {
                            format!("{name} (숨김)")
                        } else {
                            name
                        },
                    )
                })
                .collect(),
            project_folders: (0..pf.len())
                .filter(|&f| !pf[f].deleted && live_project(pf[f].project))
                .map(|f| (f, pf_path(f)))
                .collect(),
            folder_names: (0..folders.len()).map(path).collect(),
            project_names: app.data.projects.clone(),
            project_folder_names: (0..pf.len()).map(pf_path).collect(),
        }
    }

    pub(super) fn folder(&self, f: usize) -> String {
        self.folder_names
            .get(f)
            .cloned()
            .unwrap_or_else(|| format!("폴더 #{f}"))
    }

    pub(super) fn project(&self, p: usize) -> String {
        self.project_names
            .get(p)
            .cloned()
            .unwrap_or_else(|| format!("프로젝트 #{p}"))
    }

    pub(super) fn project_folder(&self, f: usize) -> String {
        self.project_folder_names
            .get(f)
            .cloned()
            .unwrap_or_else(|| "선택하세요".into())
    }
}

/// Day ranges offered for dates: (title, range; `None` = typed range).
fn date_choices(activity: bool) -> Vec<(&'static str, Option<DateRange>)> {
    let mut list = vec![
        ("오늘", Some(DateRange::Today)),
        ("최근 7일 (오늘 포함)", Some(DateRange::Last { days: 7 })),
        ("최근 30일 (오늘 포함)", Some(DateRange::Last { days: 30 })),
        ("최근 90일 (오늘 포함)", Some(DateRange::Last { days: 90 })),
        ("이번 주 (월~일)", Some(DateRange::ThisWeek)),
        ("기간 직접 입력", None),
    ];
    if activity {
        list.push(("미기록", Some(DateRange::Missing)));
    }
    list
}

fn preview_rows(ui: &mut egui::Ui, ids: &[usize], notes: &[Note], page: &mut usize) {
    const ROWS: usize = 5;
    let pages = ids.len().div_ceil(ROWS);
    ui.horizontal(|ui| {
        ui.strong(format!("일치 {}개", ids.len()));
        if pages > 1 {
            if ui
                .add_enabled(*page > 0, egui::Button::new("이전"))
                .clicked()
            {
                *page -= 1;
            }
            ui.label(format!("{} / {pages}", *page + 1));
            if ui
                .add_enabled(*page + 1 < pages, egui::Button::new("다음"))
                .clicked()
            {
                *page += 1;
            }
        }
    });
    for &id in ids.iter().skip(*page * ROWS).take(ROWS) {
        let Some(n) = notes.get(id) else { continue };
        let title = if n.title.trim().is_empty() {
            "제목 없음"
        } else {
            &n.title
        };
        let text = RichText::new(format!("· {title}"))
            .small()
            .color(ui::t(ui).muted);
        ui.add(egui::Label::new(text).truncate())
            .on_hover_text(title);
    }
}

/// A smart folder being made or changed: nothing is saved until 적용.
pub(super) struct Editor {
    /// The folder being changed (`None`: a new one).
    pub id: Option<u64>,
    pub draft: SmartDef,
    /// Bumped by every change of the query.
    generation: u64,
    /// When the query last changed (context time; `None`: at once).
    changed_at: Option<f64>,
    /// Query generation and matches, or `None` for an invalid query.
    preview: Option<(u64, Option<Vec<usize>>)>,
    preview_page: usize,
    /// Typed day texts of range conditions, by condition (from, to).
    days: Vec<(String, String)>,
    focus: bool,
    /// The fields offered (classification rules take fewer).
    pub(super) allowed: fn(Field) -> bool,
    /// The examples menu (smart folders).
    pub(super) examples: bool,
    /// Nothing was entered yet: no complaints about what is missing.
    pub(super) fresh: bool,
    /// Conditions whose folder or project is gone.
    pub(super) missing: Vec<usize>,
}

impl Editor {
    pub(super) fn new(id: Option<u64>, draft: SmartDef) -> Self {
        let days = draft.query.conditions.iter().map(range_texts).collect();
        Self {
            id,
            draft,
            generation: 0,
            changed_at: None,
            preview: None,
            preview_page: 0,
            days,
            focus: true,
            allowed: |_| true,
            examples: true,
            fresh: false,
            missing: vec![],
        }
    }

    fn changed(&mut self, now: f64) {
        self.generation += 1;
        self.fresh = false;
        self.changed_at = Some(now);
    }

    /// The query changed outside `ui` (a rule's editor).
    pub(super) fn touch(&mut self, now: f64) {
        self.changed(now);
    }

    /// The preview is out of date and the query has rested long enough.
    fn preview_due(&self, now: f64) -> bool {
        self.preview.as_ref().is_none_or(|p| p.0 != self.generation)
            && self.changed_at.is_none_or(|at| now - at >= PREVIEW_DELAY)
    }

    /// What is wrong with the conditions.
    fn problems(&self, activity: bool) -> Vec<Problem> {
        let mut all = self.draft.query.problems_with(activity);
        for n in &self.missing {
            if !all.contains(&Problem::Missing(*n)) {
                all.push(Problem::Missing(*n));
            }
        }
        all
    }

    /// Draw the editor; `Some(true)`: apply, `Some(false)`: cancel.
    fn ui(
        &mut self,
        ui: &mut egui::Ui,
        choices: &Choices,
        activity: bool,
        now: f64,
        notes: &[Note],
    ) -> Option<bool> {
        let name_ok = !self.draft.name.trim().is_empty();
        let ok = self.problems(activity).is_empty() && name_ok && self.draft.views != 0;
        let why = if !name_ok {
            "이름을 적어 주세요"
        } else if self.draft.views == 0 {
            "표시할 곳을 하나 이상 고르세요"
        } else {
            "빨간 글씨의 조건을 고쳐 주세요"
        };
        let done = ui::dialog_footer(ui, "저장", ok, why);
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.set_width(ui.available_width() - 10.);
                self.body(ui, choices, activity, now, notes);
            });
        done
    }

    /// A color to choose, or none.
    fn color(&mut self, ui: &mut egui::Ui, color: Option<super::style::Rgb>) {
        let on = self.draft.color == color;
        let Some(rgb) = color else {
            if icons::toggle_icon(ui, Icon::Minus, "색 없음 (테마 기본)", on).clicked() {
                self.draft.color = None;
            }
            return;
        };
        let (rect, r) = ui.allocate_exact_size(Vec2::splat(20.), Sense::click());
        let fill = super::style::rgb(rgb);
        ui.painter().rect_filled(rect.shrink(2.), 4., fill);
        if on {
            let line = egui::Stroke::new(2.0_f32, ui::accent(ui));
            let inside = egui::StrokeKind::Inside;
            ui.painter().rect_stroke(rect, 4., line, inside);
        }
        if r.on_hover_text("이 색").clicked() {
            self.draft.color = color;
        }
    }

    fn body(
        &mut self,
        ui: &mut egui::Ui,
        choices: &Choices,
        activity: bool,
        now: f64,
        notes: &[Note],
    ) {
        let mut changed = false;
        egui::Grid::new("mine_head")
            .num_columns(2)
            .spacing([10., 6.])
            .show(ui, |ui| {
                ui.label("이름");
                let r = ui.add(
                    egui::TextEdit::singleline(&mut self.draft.name)
                        .char_limit(m5::NAME_MAX)
                        .desired_width(320.),
                );
                if std::mem::take(&mut self.focus) {
                    r.request_focus();
                }
                ui.end_row();
                ui.label("아이콘");
                ui.horizontal(|ui| {
                    for (k, icon) in ICONS.iter().enumerate() {
                        let on = usize::from(self.draft.icon) == k;
                        if icons::toggle_icon(ui, *icon, "이 아이콘", on).clicked() {
                            self.draft.icon = k as u8;
                        }
                    }
                });
                ui.end_row();
                ui.label("색");
                // Rows of its own: a grid does not see that a line wrapped, and
                // the next one would lie on the second row of colors.
                let colors = super::style::PALETTE.map(Some);
                let colors: Vec<_> = std::iter::once(None).chain(colors).collect();
                ui.vertical(|ui| {
                    for row in colors.chunks(14) {
                        ui.horizontal(|ui| row.iter().for_each(|&color| self.color(ui, color)));
                    }
                });
                ui.end_row();
                ui.label("표시 위치");
                ui.horizontal(|ui| {
                    let mut folders = self.draft.views & IN_FOLDERS != 0;
                    let mut projects = self.draft.views & IN_PROJECTS != 0;
                    ui.checkbox(&mut folders, "폴더");
                    ui.checkbox(&mut projects, "프로젝트");
                    self.draft.views = (if folders { IN_FOLDERS } else { 0 })
                        | (if projects { IN_PROJECTS } else { 0 });
                });
                ui.end_row();
                ui.label("결합");
                ui.horizontal(|ui| {
                    let before = self.draft.query.combine;
                    ui.radio_value(
                        &mut self.draft.query.combine,
                        Combine::All,
                        "모두 충족 (AND)",
                    );
                    ui.radio_value(
                        &mut self.draft.query.combine,
                        Combine::Any,
                        "하나 이상 충족 (OR)",
                    );
                    changed |= before != self.draft.query.combine;
                });
                ui.end_row();
            });
        changed |= self.conditions_ui(ui, choices, activity);
        ui.separator();
        match &self.preview {
            Some((generation, results)) if *generation == self.generation => match results {
                Some(ids) => preview_rows(ui, ids, notes, &mut self.preview_page),
                None => {
                    ui::hint(ui, "조건을 고쳐야 결과를 볼 수 있어요");
                }
            },
            _ => {
                ui::hint(ui, "결과를 세는 중…");
            }
        }
        if changed {
            self.changed(now);
        }
    }

    /// The query's conditions: their rows with problems, adding (the fields
    /// `allowed`), examples, clearing, and the contradiction notice.
    /// Returns whether the query changed.
    pub(super) fn conditions_ui(
        &mut self,
        ui: &mut egui::Ui,
        choices: &Choices,
        activity: bool,
    ) -> bool {
        let mut changed = false;
        ui.separator();
        let problems = self.problems(activity);
        let mut remove = None;
        egui::ScrollArea::vertical()
            .max_height(220.)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for n in 0..self.draft.query.conditions.len() {
                    ui.push_id(("condition", n), |ui| {
                        ui.horizontal(|ui| {
                            changed |= self.field_ui(ui, n, activity);
                            changed |= self.value_ui(ui, n, choices, activity);
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if icons::icon_button(ui, Icon::Minus, "이 조건 빼기").clicked()
                                    {
                                        remove = Some(n);
                                    }
                                },
                            );
                        });
                        let shown = |p: &&Problem| !self.fresh && p.condition() == Some(n);
                        for p in problems.iter().filter(shown) {
                            ui.colored_label(ui.visuals().error_fg_color, p.message());
                        }
                    });
                }
            });
        if let Some(n) = remove {
            self.draft.query.conditions.remove(n);
            self.days.remove(n);
            changed = true;
        }
        ui.horizontal(|ui| {
            let full = self.draft.query.conditions.len() >= query::MAX_CONDITIONS;
            ui.add_enabled_ui(!full, |ui| {
                ui.menu_button("＋ 조건 추가", |ui| {
                    for field in Field::ALL {
                        if (field.activity() && !activity) || !(self.allowed)(field) {
                            continue;
                        }
                        if ui.button(field.title()).clicked() {
                            let c = field.condition();
                            self.days.push(range_texts(&c));
                            self.draft.query.conditions.push(c);
                            changed = true;
                            ui.close_menu();
                        }
                    }
                })
                .response
                .on_disabled_hover_text("조건은 8개까지예요");
            });
            if self.examples {
                ui.menu_button("예시에서 가져오기", |ui| {
                    for (name, query) in examples(activity) {
                        if ui.button(name).clicked() {
                            self.draft.name = name.to_string();
                            self.days = query.conditions.iter().map(range_texts).collect();
                            self.draft.query = query;
                            changed = true;
                            ui.close_menu();
                        }
                    }
                });
            }
            if !self.draft.query.conditions.is_empty()
                && icons::icon_button(ui, Icon::Restore2, "조건 모두 지우기").clicked()
            {
                self.draft.query.conditions.clear();
                self.days.clear();
                changed = true;
            }
        });
        for p in problems.iter().filter(|p| p.condition().is_none()) {
            ui.colored_label(ui.visuals().error_fg_color, p.message());
        }
        if let Some(why) = self.draft.query.contradiction() {
            ui::hint(ui, why);
        }
        changed
    }

    /// The field of condition `n`; changing it starts a new condition.
    fn field_ui(&mut self, ui: &mut egui::Ui, n: usize, activity: bool) -> bool {
        let current = self.draft.query.conditions[n].field();
        let mut chosen = current;
        egui::ComboBox::from_id_salt("field")
            .width(130.)
            .truncate()
            .selected_text(current.title())
            .show_ui(ui, |ui| {
                for field in Field::ALL {
                    if ((field.activity() && !activity) || !(self.allowed)(field))
                        && field != current
                    {
                        continue;
                    }
                    ui.selectable_value(&mut chosen, field, field.title());
                }
            });
        if chosen != current {
            let c = chosen.condition();
            self.days[n] = range_texts(&c);
            self.draft.query.conditions[n] = c;
            return true;
        }
        false
    }

    /// The value of condition `n`.
    fn value_ui(&mut self, ui: &mut egui::Ui, n: usize, choices: &Choices, activity: bool) -> bool {
        let before = self.draft.query.conditions[n].clone();
        let days = &mut self.days[n];
        match &mut self.draft.query.conditions[n] {
            Condition::Project { project } => {
                let text =
                    project.map_or_else(|| "프로젝트 미지정".to_string(), |p| choices.project(p));
                egui::ComboBox::from_id_salt("project")
                    .width(220.)
                    .truncate()
                    .selected_text(text)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(project, None, "프로젝트 미지정");
                        for (p, name) in &choices.projects {
                            ui.selectable_value(project, Some(*p), name);
                        }
                    });
            }
            Condition::Folder { folder, below } => {
                let text = folder.map_or_else(|| "폴더 미지정".to_string(), |f| choices.folder(f));
                egui::ComboBox::from_id_salt("folder")
                    .width(220.)
                    .truncate()
                    .selected_text(text)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(folder, None, "폴더 미지정 (미분류)");
                        for (f, name) in &choices.folders {
                            ui.selectable_value(folder, Some(*f), name);
                        }
                    });
                if folder.is_some() {
                    ui.checkbox(below, "하위 포함");
                }
            }
            Condition::ProjectFolder { folder, below } => {
                egui::ComboBox::from_id_salt("project_folder")
                    .width(220.)
                    .truncate()
                    .selected_text(choices.project_folder(*folder))
                    .show_ui(ui, |ui| {
                        for (f, name) in &choices.project_folders {
                            ui.selectable_value(folder, *f, name);
                        }
                    });
                ui.checkbox(below, "하위 포함");
            }
            Condition::State { state } => {
                egui::ComboBox::from_id_salt("state")
                    .width(200.)
                    .truncate()
                    .selected_text(state.title())
                    .show_ui(ui, |ui| {
                        for s in StateMatch::ALL {
                            ui.selectable_value(state, s, s.title());
                        }
                    });
            }
            Condition::Wiki { wiki } => {
                egui::ComboBox::from_id_salt("wiki")
                    .width(160.)
                    .truncate()
                    .selected_text(if *wiki {
                        "위키"
                    } else {
                        "일반 (위키 아님)"
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(wiki, true, "위키");
                        ui.selectable_value(wiki, false, "일반 (위키 아님)");
                    });
            }
            Condition::Created { range }
            | Condition::Modified { range }
            | Condition::Accessed { range }
            | Condition::Classified { range } => {
                let missing_ok = activity && !matches!(before, Condition::Created { .. });
                date_range_ui(ui, range, days, missing_ok);
            }
            Condition::Schedule { schedule } => {
                let typed = matches!(schedule, ScheduleMatch::Between { .. });
                egui::ComboBox::from_id_salt("schedule")
                    .width(160.)
                    .truncate()
                    .selected_text(if typed {
                        "기간 직접 입력".to_string()
                    } else {
                        schedule.title()
                    })
                    .show_ui(ui, |ui| {
                        for s in [
                            ScheduleMatch::Today,
                            ScheduleMatch::ThisWeek,
                            ScheduleMatch::Overdue,
                            ScheduleMatch::Dated,
                            ScheduleMatch::Undated,
                        ] {
                            ui.selectable_value(schedule, s, s.title());
                        }
                        if ui.selectable_label(typed, "기간 직접 입력").clicked() && !typed {
                            let today = Local::now().date_naive();
                            *schedule = ScheduleMatch::Between {
                                from: today,
                                to: today + chrono::Duration::days(6),
                            };
                            *days = (
                                today.to_string(),
                                (today + chrono::Duration::days(6)).to_string(),
                            );
                        }
                    });
                if let ScheduleMatch::Between { from, to } = schedule {
                    day_fields(ui, days, from, to);
                }
            }
            Condition::Starred { starred } => {
                egui::ComboBox::from_id_salt("starred")
                    .width(140.)
                    .truncate()
                    .selected_text(if *starred { "중요" } else { "중요 아님" })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(starred, true, "중요");
                        ui.selectable_value(starred, false, "중요 아님");
                    });
            }
            Condition::Sticker { open } => {
                egui::ComboBox::from_id_salt("sticker")
                    .width(180.)
                    .truncate()
                    .selected_text(if *open {
                        "열려 있음"
                    } else {
                        "닫혀 있음"
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(open, true, "열려 있음");
                        ui.selectable_value(open, false, "닫혀 있음");
                    });
            }
            Condition::Title { text } => {
                ui.add(
                    egui::TextEdit::singleline(text)
                        .char_limit(query::TITLE_MAX)
                        .hint_text("제목에 들어간 글자 (대소문자 무시)")
                        .desired_width(240.),
                );
            }
            Condition::Attachment { kind } => {
                egui::ComboBox::from_id_salt("attachment")
                    .width(140.)
                    .truncate()
                    .selected_text(kind.title())
                    .show_ui(ui, |ui| {
                        for k in Attachment::ALL {
                            ui.selectable_value(kind, k, k.title());
                        }
                    })
                    .response
                    .on_hover_text("잠긴 메모는 첨부 여부를 보지 않아 결과에 들지 않아요");
            }
        }
        self.draft.query.conditions[n] != before
    }
}

/// The typed day texts of a condition with a range.
fn range_texts(c: &Condition) -> (String, String) {
    match c {
        Condition::Created { range }
        | Condition::Modified { range }
        | Condition::Accessed { range }
        | Condition::Classified { range } => match range {
            DateRange::Between { from, to } => (from.to_string(), to.to_string()),
            _ => Default::default(),
        },
        Condition::Schedule {
            schedule: ScheduleMatch::Between { from, to },
        } => (from.to_string(), to.to_string()),
        _ => Default::default(),
    }
}

fn date_range_ui(
    ui: &mut egui::Ui,
    range: &mut DateRange,
    days: &mut (String, String),
    missing: bool,
) {
    let typed = matches!(range, DateRange::Between { .. });
    let choices = date_choices(missing);
    let title = if typed {
        "기간 직접 입력"
    } else {
        choices
            .iter()
            .find(|(_, r)| *r == Some(*range))
            .map_or("기간", |(t, _)| *t)
    };
    egui::ComboBox::from_id_salt("range")
        .width(170.)
        .truncate()
        .selected_text(title)
        .show_ui(ui, |ui| {
            for (t, r) in choices {
                match r {
                    Some(r) => {
                        ui.selectable_value(range, r, t);
                    }
                    None => {
                        if ui.selectable_label(typed, t).clicked() && !typed {
                            let today = Local::now().date_naive();
                            let from = today - chrono::Duration::days(6);
                            *range = DateRange::Between { from, to: today };
                            *days = (from.to_string(), today.to_string());
                        }
                    }
                }
            }
        });
    if let DateRange::Between { from, to } = range {
        day_fields(ui, days, from, to);
    }
}

/// Two typed days (YYYY-MM-DD); a day that does not read keeps the last.
fn day_fields(
    ui: &mut egui::Ui,
    days: &mut (String, String),
    from: &mut NaiveDate,
    to: &mut NaiveDate,
) {
    // Only a whole date counts: "2026-12-2" on the way to another day does not.
    let read = |text: &str| {
        let text = text.trim();
        let day = NaiveDate::parse_from_str(text, "%Y-%m-%d").ok();
        day.filter(|_| text.len() == 10)
    };
    for (text, day) in [(&mut days.0, from), (&mut days.1, to)] {
        let ok = read(text).is_some();
        let r = ui.add(
            egui::TextEdit::singleline(text)
                .desired_width(92.)
                .hint_text("YYYY-MM-DD")
                .text_color_opt((!ok).then(|| ui.visuals().error_fg_color)),
        );
        match read(text) {
            Some(d) if r.changed() => *day = d,
            // What cannot be read goes back to the day in use once the user
            // leaves the field.
            None if !r.has_focus() => *text = day.to_string(),
            _ => {}
        }
    }
}

/// The examples of SPEC 1.3 (nothing is made until the user saves).
pub(super) fn examples(activity: bool) -> Vec<(&'static str, QueryDef)> {
    let all = |conditions: Vec<Condition>| QueryDef {
        combine: Combine::All,
        conditions,
    };
    let active = Condition::State {
        state: StateMatch::Active,
    };
    let mut list = vec![
        (
            "긴급 업무",
            all(vec![
                active.clone(),
                Condition::Schedule {
                    schedule: ScheduleMatch::Overdue,
                },
            ]),
        ),
        (
            "이번 주 업무",
            all(vec![
                active.clone(),
                Condition::Schedule {
                    schedule: ScheduleMatch::ThisWeek,
                },
            ]),
        ),
        (
            "정리할 메모",
            all(vec![
                active.clone(),
                Condition::Folder {
                    folder: None,
                    below: false,
                },
            ]),
        ),
        (
            "프로젝트 정리",
            all(vec![active.clone(), Condition::Project { project: None }]),
        ),
        (
            "평가 진행",
            all(vec![
                active.clone(),
                Condition::Title {
                    text: "평가".into(),
                },
            ]),
        ),
        (
            "실험 데이터",
            all(vec![Condition::Attachment {
                kind: Attachment::Table,
            }]),
        ),
        (
            "최근 위키",
            all(vec![
                Condition::State {
                    state: StateMatch::Wiki,
                },
                Condition::Created {
                    range: DateRange::Last { days: 30 },
                },
            ]),
        ),
        (
            "핵심 업무",
            all(vec![active, Condition::Starred { starred: true }]),
        ),
    ];
    if activity {
        list.push((
            "최근 수정 자료",
            all(vec![Condition::Modified {
                range: DateRange::Last { days: 7 },
            }]),
        ));
    }
    list
}

/// The conditions that lead to something that is gone.
pub(super) fn missing(problems: &[Problem]) -> Vec<usize> {
    let gone = |p: &Problem| match p {
        Problem::Missing(n) => Some(*n),
        _ => None,
    };
    problems.iter().filter_map(gone).collect()
}

impl QueryDef {
    /// `problems` without the folder and project checks the editor shows
    /// in its menus (any choice it offers exists); used while drawing.
    fn problems_with(&self, activity: bool) -> Vec<Problem> {
        let mut out = Vec::new();
        if self.conditions.is_empty() {
            out.push(Problem::Empty);
        }
        if self.conditions.len() > query::MAX_CONDITIONS {
            out.push(Problem::TooMany);
        }
        for (n, c) in self.conditions.iter().enumerate() {
            match c {
                Condition::Title { text } => {
                    let len = text.trim().chars().count();
                    if len == 0 || len > query::TITLE_MAX {
                        out.push(Problem::Text(n));
                    }
                }
                Condition::ProjectFolder { folder, .. } if *folder == usize::MAX => {
                    out.push(Problem::Missing(n));
                }
                Condition::Created { range }
                | Condition::Modified { range }
                | Condition::Accessed { range }
                | Condition::Classified { range } => {
                    if matches!(range, DateRange::Between { from, to } if from > to) {
                        out.push(Problem::Range(n));
                    }
                    if c.field().activity() && !activity {
                        out.push(Problem::Unavailable(n));
                    }
                }
                Condition::Schedule {
                    schedule: ScheduleMatch::Between { from, to },
                } if from > to || (*to - *from).num_days() >= query::SCHEDULE_SPAN => {
                    out.push(Problem::Range(n));
                }
                _ => {}
            }
        }
        out
    }
}

/// The memos of a smart folder that the view shows (its filters, status
/// filter and search applied), in the view's order.
pub(super) fn shown(ids: &[usize], keep: impl Fn(usize) -> bool, rank: &[u32]) -> Vec<usize> {
    let mut out: Vec<usize> = ids.iter().copied().filter(|&id| keep(id)).collect();
    out.sort_unstable_by_key(|&id| rank.get(id).copied().unwrap_or(u32::MAX));
    out
}

#[cfg(test)]
mod tests {
    use super::super::appearance::tests::{app, texts};
    use super::super::revamp::{MineCount, Row};
    use super::*;

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 20).unwrap()
    }

    fn all(conditions: Vec<Condition>) -> QueryDef {
        QueryDef {
            combine: Combine::All,
            conditions,
        }
    }

    fn any(conditions: Vec<Condition>) -> QueryDef {
        QueryDef {
            combine: Combine::Any,
            conditions,
        }
    }

    fn add(app: &mut App, views: u8, query: QueryDef) -> u64 {
        app.catalog
            .m5
            .add_smart(SmartDef {
                name: "스마트".into(),
                views,
                query,
                ..Default::default()
            })
            .expect("room")
    }

    /// The memos of a smart folder in the view (its base result).
    fn result(app: &mut App, tab: usize, id: u64) -> Option<Vec<usize>> {
        app.catalog.tab = tab;
        let (_, p) = app.revamp_projection(today());
        p.rows.iter().find_map(|r| match *r {
            Row::Mine(m, count) if m == id => Some(count),
            _ => None,
        })?;
        let list = app
            .catalog
            .revamp
            .mine_cache
            .entries
            .get(&(tab, id))
            .and_then(|(_, ids)| ids.clone())?;
        let mut ids = (*list).clone();
        ids.sort_unstable();
        Some(ids)
    }

    fn count(app: &mut App, tab: usize, id: u64) -> MineCount {
        app.catalog.tab = tab;
        let (_, p) = app.revamp_projection(today());
        p.rows
            .iter()
            .find_map(|r| match *r {
                Row::Mine(m, count) if m == id => Some(count),
                _ => None,
            })
            .expect("the smart folder row")
    }

    type MemoState = (
        bool,
        bool,
        Option<usize>,
        Option<usize>,
        Option<NaiveDate>,
        bool,
    );

    fn memo_state(app: &App) -> Vec<MemoState> {
        app.data
            .notes
            .iter()
            .enumerate()
            .map(|(id, n)| {
                (
                    n.done,
                    n.wiki,
                    n.project,
                    app.catalog.assignments.get(&id).copied(),
                    n.date,
                    n.deleted,
                )
            })
            .collect()
    }

    const ACTIVE: Condition = Condition::State {
        state: StateMatch::Active,
    };

    #[test]
    fn s01_a_smart_folder_lists_its_memos_and_changes_nothing() {
        let mut app = app();
        let before = memo_state(&app);
        let id = add(
            &mut app,
            IN_FOLDERS,
            all(vec![ACTIVE, Condition::Project { project: Some(0) }]),
        );
        assert_eq!(result(&mut app, FOLDER_TAB, id), Some(vec![0, 1]));
        // Selected with three panes: the list is its memos.
        app.revamp_select_mine(id);
        app.catalog.revamp.three[FOLDER_TAB] = true;
        let (_, p) = app.revamp_projection(today());
        assert_eq!(p.order, [0, 1]);
        assert_eq!(memo_state(&app), before, "no memo or place changed");
        // Not shown in the project view (folder view only).
        app.catalog.tab = PROJECT_TAB;
        let (_, p) = app.revamp_projection(today());
        assert!(!p.rows.iter().any(|r| matches!(r, Row::Mine(..))));
    }

    #[test]
    fn s02_all_and_any_give_the_intersection_and_the_union() {
        let mut app = app();
        let both = vec![
            Condition::Project { project: Some(0) },
            Condition::Folder {
                folder: Some(3),
                below: false,
            },
        ];
        let and = add(&mut app, IN_FOLDERS, all(both.clone()));
        let or = add(&mut app, IN_FOLDERS, any(both));
        assert_eq!(result(&mut app, FOLDER_TAB, and), Some(vec![]));
        assert_eq!(result(&mut app, FOLDER_TAB, or), Some(vec![0, 1, 3]));
    }

    #[test]
    fn s03_states_follow_the_m4_buckets() {
        let mut app = app();
        app.data.notes[5].wiki = true;
        app.data.notes[5].done = true;
        app.data.notes[4].done = true;
        let wiki = add(
            &mut app,
            IN_FOLDERS,
            all(vec![Condition::State {
                state: StateMatch::Wiki,
            }]),
        );
        let done = add(
            &mut app,
            IN_FOLDERS,
            all(vec![Condition::State {
                state: StateMatch::Completed,
            }]),
        );
        let unfiled_active = add(
            &mut app,
            IN_FOLDERS,
            all(vec![
                ACTIVE,
                Condition::Folder {
                    folder: None,
                    below: false,
                },
            ]),
        );
        assert_eq!(
            result(&mut app, FOLDER_TAB, wiki),
            Some(vec![5]),
            "wiki first"
        );
        assert_eq!(result(&mut app, FOLDER_TAB, done), Some(vec![4]));
        assert_eq!(
            result(&mut app, FOLDER_TAB, unfiled_active),
            Some(vec![]),
            "the unfiled memo is a wiki memo"
        );
        let contradiction = all(vec![
            Condition::State {
                state: StateMatch::Completed,
            },
            Condition::Wiki { wiki: true },
        ]);
        assert!(contradiction.contradiction().is_some());
    }

    #[test]
    fn s04_hidden_folders_hide_their_memos_in_the_folder_view_only() {
        let mut app = app();
        app.data.notes[1].starred = true;
        app.data.notes[4].starred = true;
        let id = add(
            &mut app,
            IN_FOLDERS | m5::IN_PROJECTS,
            all(vec![Condition::Starred { starred: true }]),
        );
        app.revamp_hide_folders(&[4]);
        assert_eq!(result(&mut app, FOLDER_TAB, id), Some(vec![1]));
        assert_eq!(result(&mut app, PROJECT_TAB, id), Some(vec![1, 4]));
    }

    #[test]
    fn s05_hidden_projects_stay_hidden_in_both_views() {
        let mut app = app();
        let id = add(
            &mut app,
            IN_FOLDERS | m5::IN_PROJECTS,
            all(vec![Condition::Project { project: Some(1) }]),
        );
        assert_eq!(result(&mut app, FOLDER_TAB, id), Some(vec![2]));
        app.extra.hidden_projects.insert(1);
        assert_eq!(result(&mut app, FOLDER_TAB, id), Some(vec![]));
        assert_eq!(result(&mut app, PROJECT_TAB, id), Some(vec![]));
    }

    #[test]
    fn s06_locked_memos_never_match_on_their_contents() {
        let mut app = app();
        for n in [0, 1] {
            app.data.notes[n].has_image = true;
        }
        app.data.notes[0].locked = true;
        let image = Condition::Attachment {
            kind: Attachment::Image,
        };
        let title = Condition::Title {
            text: "메모 0".into(),
        };
        let only = add(&mut app, IN_FOLDERS, all(vec![image.clone()]));
        let both = add(
            &mut app,
            IN_FOLDERS,
            all(vec![image.clone(), title.clone()]),
        );
        let either = add(&mut app, IN_FOLDERS, any(vec![image, title]));
        assert_eq!(result(&mut app, FOLDER_TAB, only), Some(vec![1]));
        assert_eq!(result(&mut app, FOLDER_TAB, both), Some(vec![]));
        assert_eq!(
            result(&mut app, FOLDER_TAB, either),
            Some(vec![0, 1]),
            "its public title still counts"
        );
    }

    #[test]
    fn relocking_invalidates_cached_attachment_matches_immediately() {
        let mut app = app();
        app.data.notes[0].has_image = true;
        let id = add(
            &mut app,
            IN_FOLDERS,
            all(vec![Condition::Attachment {
                kind: Attachment::Image,
            }]),
        );
        assert_eq!(result(&mut app, FOLDER_TAB, id), Some(vec![0]));
        app.data.notes[0].locked = true;
        assert_eq!(result(&mut app, FOLDER_TAB, id), Some(vec![]));
        app.data.notes[0].locked = false;
        assert_eq!(result(&mut app, FOLDER_TAB, id), Some(vec![0]));
    }

    #[test]
    fn s07_folders_projects_and_project_folders_are_told_apart() {
        let mut app = app();
        app.catalog.folders[1].title = "알파".into();
        let folder = add(
            &mut app,
            IN_FOLDERS,
            all(vec![Condition::Folder {
                folder: Some(1),
                below: true,
            }]),
        );
        let project = add(
            &mut app,
            IN_FOLDERS,
            all(vec![Condition::Project { project: Some(1) }]),
        );
        let inner = add(
            &mut app,
            IN_FOLDERS,
            all(vec![Condition::ProjectFolder {
                folder: 0,
                below: false,
            }]),
        );
        assert_eq!(result(&mut app, FOLDER_TAB, folder), Some(vec![1, 2]));
        assert_eq!(result(&mut app, FOLDER_TAB, project), Some(vec![2]));
        assert_eq!(result(&mut app, FOLDER_TAB, inner), Some(vec![1]));
    }

    #[test]
    fn s08_missing_references_stop_the_query_until_they_are_back() {
        let mut app = app();
        let id = add(
            &mut app,
            IN_FOLDERS,
            all(vec![Condition::Folder {
                folder: Some(3),
                below: false,
            }]),
        );
        assert_eq!(count(&mut app, FOLDER_TAB, id).base, Some(1));
        app.catalog.folders[3].deleted = true;
        assert_eq!(count(&mut app, FOLDER_TAB, id).base, None, "대상 없음");
        assert_eq!(
            app.catalog
                .m5
                .smart(id)
                .unwrap()
                .query
                .problems(&app, false),
            [Problem::Missing(0)]
        );
        // Back from the bin: valid again, nothing remapped.
        app.catalog.folders[3].deleted = false;
        assert_eq!(count(&mut app, FOLDER_TAB, id).base, Some(1));
        // A merged project: the condition follows it.
        let p = add(
            &mut app,
            IN_FOLDERS,
            all(vec![Condition::Project { project: Some(1) }]),
        );
        app.catalog_project_merged(1, 0);
        assert_eq!(
            app.catalog.m5.smart(p).unwrap().query.conditions,
            [Condition::Project { project: Some(0) }]
        );
    }

    fn run(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) -> egui::FullOutput {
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
    }

    fn escape() -> Vec<egui::Event> {
        vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]
    }

    #[test]
    fn preview_reaches_the_last_match_and_returns_to_the_first() {
        let notes: Vec<_> = (0..11)
            .map(|i| Note::new(&format!("항목 {i}"), None, i))
            .collect();
        let ids = (0..11).collect::<Vec<_>>();
        let ctx = egui::Context::default();
        let mut page = 0;
        let mut draw = |events| {
            let out = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .show(ctx, |ui| preview_rows(ui, &ids, &notes, &mut page));
                },
            );
            crate::date_line::tests::texts(&out)
        };
        let mut texts = draw(vec![]);
        for (button, expected) in [("다음", 5), ("다음", 10), ("이전", 5), ("이전", 0)] {
            let pos = texts.iter().find(|t| t.0 == button).unwrap().1.center();
            let click = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            draw(vec![egui::Event::PointerMoved(pos), click(true)]);
            draw(vec![click(false)]);
            texts = draw(vec![]);
            assert!(texts.iter().any(|t| t.0 == format!("· 항목 {expected}")));
        }
    }

    #[test]
    fn s09_the_editor_changes_nothing_until_a_valid_query_is_applied() {
        let mut app = app();
        let id = add(&mut app, IN_FOLDERS, all(vec![ACTIVE]));
        let saved = app.catalog.m5.smart(id).cloned();
        let ctx = egui::Context::default();
        // Changed in the editor, then Esc: the saved one stays.
        app.revamp_edit_mine(id);
        app.catalog.revamp.mine_editor.as_mut().unwrap().draft.name = "바뀜".into();
        run(&mut app, &ctx, vec![]);
        run(&mut app, &ctx, escape());
        run(&mut app, &ctx, vec![]);
        assert!(app.catalog.revamp.mine_editor.is_none(), "Esc closes");
        assert_eq!(app.catalog.m5.smart(id).cloned(), saved);
        // No condition, nine conditions: refused, the editor stays open.
        for conditions in [Vec::new(), vec![ACTIVE; 9]] {
            let mut editor = Editor::new(Some(id), saved.clone().unwrap());
            editor.draft.query.conditions = conditions;
            app.revamp_save_mine(editor);
            assert!(app.catalog.revamp.mine_editor.take().is_some(), "kept open");
            assert_eq!(app.catalog.m5.smart(id).cloned(), saved);
        }
        // A valid change is saved under the same ID.
        let mut editor = Editor::new(Some(id), saved.clone().unwrap());
        editor.draft.name = "새 이름".into();
        app.revamp_save_mine(editor);
        assert_eq!(app.catalog.m5.smart(id).unwrap().name, "새 이름");
        assert_eq!(app.catalog.m5.smart.len(), 1);
    }

    #[test]
    fn s10_days_weeks_and_ranges_follow_local_days() {
        let mut app = app();
        // Sunday 2026-12-20: this week is Monday 12-14 to Sunday 12-20.
        let days = [0, 6, 7, 3, 1, 2];
        for (n, back) in days.into_iter().enumerate() {
            app.data.notes[n].created = (today() - chrono::Duration::days(back))
                .and_hms_opt(23, 59, 0)
                .unwrap();
        }
        let created = |range| all(vec![Condition::Created { range }]);
        let today_id = add(&mut app, IN_FOLDERS, created(DateRange::Today));
        let last7 = add(&mut app, IN_FOLDERS, created(DateRange::Last { days: 7 }));
        let week = add(&mut app, IN_FOLDERS, created(DateRange::ThisWeek));
        let range = add(
            &mut app,
            IN_FOLDERS,
            created(DateRange::Between {
                from: today() - chrono::Duration::days(3),
                to: today() - chrono::Duration::days(1),
            }),
        );
        assert_eq!(result(&mut app, FOLDER_TAB, today_id), Some(vec![0]));
        assert_eq!(
            result(&mut app, FOLDER_TAB, last7),
            Some(vec![0, 1, 3, 4, 5]),
            "today and the six days before"
        );
        assert_eq!(
            result(&mut app, FOLDER_TAB, week),
            Some(vec![0, 1, 3, 4, 5])
        );
        assert_eq!(result(&mut app, FOLDER_TAB, range), Some(vec![3, 4, 5]));
        // The next day: worked out again.
        let before = app.catalog.revamp.mine_cache.evaluations;
        app.catalog.tab = FOLDER_TAB;
        app.revamp_projection(today() + chrono::Duration::days(1));
        assert!(app.catalog.revamp.mine_cache.evaluations > before);
    }

    #[test]
    fn s11_copies_favorites_moves_and_deletion_keep_memos_and_ids() {
        let mut app = app();
        let before = memo_state(&app);
        let a = add(&mut app, IN_FOLDERS, all(vec![ACTIVE]));
        let b = add(
            &mut app,
            IN_FOLDERS,
            all(vec![Condition::Starred { starred: true }]),
        );
        app.revamp_mine_act(a, MineAct::Duplicate);
        let copy = app.catalog.m5.smart[1].id;
        assert!(copy > b, "IDs only grow");
        assert_eq!(app.catalog.m5.smart[1].name, "스마트 사본");
        app.revamp_mine_act(b, MineAct::Favorite);
        let order: Vec<u64> = app
            .catalog
            .m5
            .smart_in(FOLDER_TAB)
            .iter()
            .map(|d| d.id)
            .collect();
        assert_eq!(order, [b, a, copy], "favorites first");
        app.revamp_mine_act(copy, MineAct::Up);
        assert_eq!(app.catalog.m5.smart[0].id, copy);
        // Deleting asks, then forgets the selection; memos stay.
        app.revamp_select_mine(a);
        app.revamp_mine_act(a, MineAct::Delete);
        assert_eq!(app.catalog.revamp.mine_delete, Some(a));
        let defs = app.catalog.m5.smart.clone();
        app.revamp_delete_mine(a);
        assert!(app.catalog.m5.smart(a).is_none());
        // Its message has it back, where it was.
        app.catalog_toast_press();
        assert_eq!(app.catalog.m5.smart, defs);
        // So have the messages of a preset and of a rule.
        let nav = app.catalog.nav.views[FOLDER_TAB].clone();
        let preset = super::super::nav::Preset::capture("보기".into(), FOLDER_TAB, &nav, None);
        assert!(app.catalog.nav.add_preset(preset));
        app.revamp_nav_act(super::super::render::NavAct::DeletePreset(0));
        assert!(app.catalog.nav.presets.is_empty());
        app.catalog_toast_press();
        assert_eq!(app.catalog.nav.presets[0].name, "보기");
        app.revamp_delete_mine(a);
        assert_eq!(app.catalog.revamp.mine[FOLDER_TAB], None);
        let next = add(&mut app, IN_FOLDERS, all(vec![ACTIVE]));
        assert!(next > copy, "a deleted ID is not reused");
        assert_eq!(memo_state(&app), before);
        // Saved and read back the same.
        let mut map = serde_json::Map::new();
        app.catalog.m5.write(&mut map);
        let back = m5::M5Store::read(&mut map);
        assert_eq!(back.smart, app.catalog.m5.smart);
        assert!(map.is_empty(), "the section was taken");
    }

    #[test]
    fn s12_results_are_worked_out_when_needed_and_reused() {
        let mut app = app();
        let template = app.data.notes[0].clone();
        for k in 0..2000 {
            let mut n = template.clone();
            n.title = format!("추가 {k}");
            n.starred = k % 3 == 0;
            app.data.notes.push(n);
        }
        let mut titled = Vec::new();
        for k in 0..50 {
            let query = if k % 2 == 0 {
                all(vec![Condition::Title {
                    text: format!("추가 {k}"),
                }])
            } else {
                all(vec![Condition::Starred { starred: true }])
            };
            let id = add(&mut app, IN_FOLDERS, query);
            if k % 2 == 0 {
                titled.push(id);
            }
        }
        let evaluations = |app: &App| app.catalog.revamp.mine_cache.evaluations;
        app.catalog.tab = FOLDER_TAB;
        app.catalog.nav.views[FOLDER_TAB].fold_mine = true;
        app.revamp_projection(today());
        assert_eq!(evaluations(&app), 0, "folded: nothing worked out");
        app.catalog.nav.views[FOLDER_TAB].fold_mine = false;
        app.revamp_projection(today());
        assert_eq!(evaluations(&app), 50);
        app.revamp_projection(today());
        assert_eq!(evaluations(&app), 50, "reused");
        // A title change: only the title queries again.
        app.data.notes[0].title = "추가 4".into();
        app.revamp_projection(today());
        assert_eq!(evaluations(&app), 50 + titled.len() as u64);
        // A star: only the importance queries again.
        app.data.notes[11].starred = !app.data.notes[11].starred;
        app.revamp_projection(today());
        assert_eq!(evaluations(&app), 50 + 50);
        let found = result(&mut app, FOLDER_TAB, titled[2]).expect("valid");
        let expected: Vec<usize> = (0..app.data.notes.len())
            .filter(|&i| app.data.notes[i].title.contains("추가 4"))
            .collect();
        assert!(found.contains(&0), "the renamed memo is found");
        assert_eq!(found, expected, "no stale result");
    }

    #[test]
    fn the_plus_on_the_smart_section_opens_the_editor_and_saving_selects() {
        let mut app = app();
        app.catalog.nav.views[FOLDER_TAB].layout = super::super::nav::LAYOUT_THREE;
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        run(&mut app, &ctx, vec![]);
        let out = run(&mut app, &ctx, vec![]);
        // The ＋ at the end of the 스마트 그룹 header.
        let plus = out
            .platform_output
            .accesskit_update
            .as_ref()
            .expect("accesskit")
            .nodes
            .iter()
            .find(|(_, n)| {
                n.role() == egui::accesskit::Role::Button
                    && n.label().is_some_and(|l| l.starts_with("새 스마트 폴더"))
            })
            .and_then(|(_, n)| n.bounds())
            .map(|b| egui::pos2(((b.x0 + b.x1) / 2.) as f32, ((b.y0 + b.y1) / 2.) as f32))
            .expect("the ＋ button");
        let button = |pressed| egui::Event::PointerButton {
            pos: plus,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        run(
            &mut app,
            &ctx,
            vec![egui::Event::PointerMoved(plus), button(true)],
        );
        run(&mut app, &ctx, vec![button(false)]);
        let editor = app.catalog.revamp.mine_editor.as_mut().expect("the editor");
        editor.draft.query = all(vec![Condition::Starred { starred: true }]);
        app.data.notes[3].starred = true;
        let editor = app.catalog.revamp.mine_editor.take().unwrap();
        app.revamp_save_mine(editor);
        let id = app.catalog.m5.smart[0].id;
        assert_eq!(app.catalog.revamp.mine[FOLDER_TAB], Some(id), "selected");
        run(&mut app, &ctx, vec![]);
        let out = run(&mut app, &ctx, vec![]);
        assert!(texts(&out).iter().any(|(t, _)| t == "스마트 폴더 1"));
        assert!(texts(&out).iter().any(|(t, _)| t == "내 스마트 폴더"));
        assert_eq!(app.catalog.selection_order, [3]);
    }
}
