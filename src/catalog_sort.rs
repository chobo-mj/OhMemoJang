//! Per-group memo order (M5-2). A project, project folder, general folder
//! or user smart folder may order its own memos: by up to four keys, by
//! hand, or as its parent does. A group without a setting keeps the view's
//! order (M4). Orders never change memos, their places or their dates; a
//! hand-made order of a general folder is the existing folder order record
//! (`OrderScope::Folder`), the others live in the `m5` section.
use super::index::{bucket, Bucket, Location};
use super::*;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

/// At most this many keys in one automatic order.
pub(super) const MAX_KEYS: usize = 4;
/// A hand-made order keeps at most this many memos per group and this many
/// in all; beyond, only automatic orders (SPEC 2).
pub(super) const MANUAL_LIMIT: usize = 20_000;
pub(super) const MANUAL_TOTAL: usize = 100_000;

/// A group with its own memo order, by typed ID.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum SortScope {
    Project(usize),
    ProjectFolder(usize),
    Folder(usize),
    Smart(u64),
}

impl SortScope {
    pub(super) fn of_location(l: Location) -> Option<Self> {
        match l {
            Location::Folder(Some(f)) => Some(Self::Folder(f)),
            Location::Project(ProjectBranch::Project(p)) => Some(Self::Project(p)),
            Location::Project(ProjectBranch::Folder(f)) => Some(Self::ProjectFolder(f)),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum SortField {
    Title,
    Created,
    /// The schedule (day and time), M4 일정순 meaning.
    Schedule,
    Starred,
    /// Active, then completed, then wiki.
    State,
    /// When it was completed (not done or not recorded: last).
    Completed,
    /// Recorded activity times (M5-4).
    Modified,
    Accessed,
    Classified,
}

impl SortField {
    pub(super) const ALL: [Self; 9] = [
        Self::Title,
        Self::Created,
        Self::Schedule,
        Self::Starred,
        Self::State,
        Self::Completed,
        Self::Modified,
        Self::Accessed,
        Self::Classified,
    ];

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Title => "제목",
            Self::Created => "생성일",
            Self::Schedule => "일정·마감일",
            Self::Starred => "중요",
            Self::State => "상태",
            Self::Completed => "완료일",
            Self::Modified => "수정일",
            Self::Accessed => "접근일",
            Self::Classified => "분류 변경일",
        }
    }

    /// The names of the ascending and descending direction.
    pub(super) fn directions(self) -> (&'static str, &'static str) {
        match self {
            Self::Title => ("가나다·ABC 순", "역순"),
            Self::Schedule => ("가까운 날짜 먼저", "먼 날짜 먼저"),
            Self::Starred => ("중요 우선", "중요 아님 우선"),
            Self::State => ("미완료 우선", "완료 우선"),
            Self::Created
            | Self::Completed
            | Self::Modified
            | Self::Accessed
            | Self::Classified => ("오래된 순", "최신 순"),
        }
    }

    /// Recorded times; offered once they are recorded (M5-4).
    pub(super) fn activity(self) -> bool {
        matches!(self, Self::Modified | Self::Accessed | Self::Classified)
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub(super) struct SortKey {
    pub field: SortField,
    #[serde(default)]
    pub descending: bool,
}

/// How a group orders its memos. `View` (the default, never saved): the
/// view's order.
#[derive(Clone, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub(super) enum SortPolicy {
    #[default]
    View,
    /// As its parent group does (smart folders have none: the view).
    Inherit,
    Auto {
        keys: Vec<SortKey>,
    },
    Manual,
}

impl SortPolicy {
    /// 1 to 4 keys, each field once.
    pub(super) fn valid(&self) -> bool {
        match self {
            Self::Auto { keys } => {
                !keys.is_empty()
                    && keys.len() <= MAX_KEYS
                    && keys
                        .iter()
                        .enumerate()
                        .all(|(k, a)| keys[..k].iter().all(|b| b.field != a.field))
            }
            _ => true,
        }
    }

    /// A short line: "중요 우선 → 가까운 날짜 먼저".
    pub(super) fn summary(&self) -> String {
        match self {
            Self::View => "보기 기본값".into(),
            Self::Inherit => "상위 그룹과 같게".into(),
            Self::Manual => "수동".into(),
            Self::Auto { keys } => keys
                .iter()
                .map(|k| {
                    let (up, down) = k.field.directions();
                    format!(
                        "{} {}",
                        k.field.title(),
                        if k.descending { down } else { up }
                    )
                })
                .collect::<Vec<_>>()
                .join(" → "),
        }
    }
}

/// The order a group's memos come in, its setting resolved.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) enum Effective {
    /// The view's order (M4 `ranks`).
    View,
    Auto(Vec<SortKey>),
    /// By hand: the group's own record.
    Manual(SortScope),
}

/// A memo's value for one key. `Missing` comes last in both directions.
#[derive(Clone, Debug, Eq, PartialEq)]
enum Part {
    Num(i64),
    Text(String),
    Missing,
}

fn stamp(t: chrono::NaiveDateTime) -> i64 {
    t.and_utc().timestamp()
}

fn part(app: &App, id: usize, field: SortField) -> Part {
    let n = &app.data.notes[id];
    match field {
        SortField::Title => Part::Text(n.title.to_lowercase()),
        SortField::Created => Part::Num(stamp(n.created)),
        SortField::Schedule => n
            .date
            .map_or(Part::Missing, |d| Part::Num(stamp(d.and_time(n.when())))),
        SortField::Starred => Part::Num(i64::from(!n.starred)),
        SortField::State => Part::Num(match bucket(n) {
            Some(Bucket::Active) => 0,
            Some(Bucket::Completed) => 1,
            _ => 2,
        }),
        SortField::Completed => n
            .completed
            .filter(|_| n.done)
            .map_or(Part::Missing, |t| Part::Num(stamp(t))),
        SortField::Modified => super::query::activity_time(n, super::query::Activity::Modified)
            .map_or(Part::Missing, |t| Part::Num(stamp(t))),
        SortField::Accessed => super::query::activity_time(n, super::query::Activity::Accessed)
            .map_or(Part::Missing, |t| Part::Num(stamp(t))),
        SortField::Classified => super::query::activity_time(n, super::query::Activity::Classified)
            .map_or(Part::Missing, |t| Part::Num(stamp(t))),
    }
}

fn compare(a: &[Part], b: &[Part], keys: &[SortKey]) -> Ordering {
    for (k, key) in keys.iter().enumerate() {
        let o = match (&a[k], &b[k]) {
            (Part::Missing, Part::Missing) => Ordering::Equal,
            // Missing values last, whatever the direction.
            (Part::Missing, _) => return Ordering::Greater,
            (_, Part::Missing) => return Ordering::Less,
            (Part::Num(x), Part::Num(y)) => x.cmp(y),
            (Part::Text(x), Part::Text(y)) => x.cmp(y),
            _ => Ordering::Equal,
        };
        let o = if key.descending { o.reverse() } else { o };
        if o != Ordering::Equal {
            return o;
        }
    }
    Ordering::Equal
}

/// `ids` in the order of `keys`; ties by memo ID.
pub(super) fn sort_by_keys(app: &App, keys: &[SortKey], ids: &mut [usize]) {
    let mut rows: Vec<(Vec<Part>, usize)> = ids
        .iter()
        .map(|&id| (keys.iter().map(|k| part(app, id, k.field)).collect(), id))
        .collect();
    rows.sort_by(|a, b| compare(&a.0, &b.0, keys).then(a.1.cmp(&b.1)));
    for (slot, (_, id)) in ids.iter_mut().zip(rows) {
        *slot = id;
    }
}

/// `ids` in a hand-made order: recorded memos first in their place, the
/// others after them in the order they came in (new ones at the end).
pub(super) fn sort_by_hand(order: &[usize], ids: &mut [usize]) {
    let place: HashMap<usize, usize> = order.iter().enumerate().map(|(at, &id)| (id, at)).collect();
    // A stable sort keeps the incoming order among the unrecorded.
    ids.sort_by_key(|id| place.get(id).copied().unwrap_or(usize::MAX));
}

/// Move `moving` before or after `anchor` in `order` (the group's members
/// in their current order). Rows not moved keep their relative order.
pub(super) fn moved(
    order: &[usize],
    moving: &[usize],
    anchor: usize,
    after: bool,
) -> Option<Vec<usize>> {
    if moving.contains(&anchor) {
        return None;
    }
    let set: HashSet<usize> = moving.iter().copied().collect();
    let mut rest: Vec<usize> = order
        .iter()
        .copied()
        .filter(|id| !set.contains(id))
        .collect();
    let at = rest.iter().position(|&id| id == anchor)?;
    let at = at + usize::from(after);
    rest.splice(at..at, moving.iter().copied());
    Some(rest)
}

impl App {
    /// The group a group inherits its order from (none: the view).
    fn revamp_sort_parent(&self, scope: SortScope) -> Option<SortScope> {
        match scope {
            SortScope::Folder(f) => self
                .catalog
                .folders
                .get(f)
                .and_then(|x| x.parent)
                .filter(|&p| self.catalog.folders.get(p).is_some_and(|x| !x.deleted))
                .map(SortScope::Folder),
            SortScope::ProjectFolder(f) => {
                let all = &self.catalog.project_folders;
                all.get(f).map(|x| {
                    x.parent
                        .filter(|&p| p < f && all[p].project == x.project)
                        .map_or(SortScope::Project(x.project), SortScope::ProjectFolder)
                })
            }
            SortScope::Project(_) | SortScope::Smart(_) => None,
        }
    }

    /// The order a group's memos come in: its own setting, else as set up
    /// above it, else the view's. Keys on times not recorded yet are left
    /// out (M5-4).
    pub(super) fn revamp_effective_sort(&self, scope: SortScope) -> Effective {
        // No group has an order of its own: nothing to look up.
        if self.catalog.m5.sort.is_empty() {
            return Effective::View;
        }
        let activity = self.revamp_activity_recorded();
        let mut at = scope;
        for _ in 0..64 {
            match self.catalog.m5.policy(at) {
                SortPolicy::View => return Effective::View,
                SortPolicy::Manual => return Effective::Manual(scope),
                SortPolicy::Auto { keys } => {
                    let keys: Vec<SortKey> = keys
                        .into_iter()
                        .filter(|k| activity || !k.field.activity())
                        .collect();
                    return if keys.is_empty() {
                        Effective::View
                    } else {
                        Effective::Auto(keys)
                    };
                }
                SortPolicy::Inherit => match self.revamp_sort_parent(at) {
                    Some(parent) => at = parent,
                    None => return Effective::View,
                },
            }
        }
        Effective::View
    }

    /// Groups of the view whose memos have their own order, by location.
    pub(super) fn revamp_sorts(&self, tab: usize) -> HashMap<Location, Effective> {
        let mut out = HashMap::new();
        if self.catalog.m5.sort.is_empty() {
            return out;
        }
        let scopes: Vec<SortScope> = if tab == FOLDER_TAB {
            (0..self.catalog.folders.len())
                .filter(|&f| !self.catalog.folders[f].deleted)
                .map(SortScope::Folder)
                .collect()
        } else {
            (0..self.data.projects.len())
                .map(SortScope::Project)
                .chain((0..self.catalog.project_folders.len()).map(SortScope::ProjectFolder))
                .collect()
        };
        for scope in scopes {
            let effective = self.revamp_effective_sort(scope);
            if effective != Effective::View {
                let location = match scope {
                    SortScope::Folder(f) => Location::Folder(Some(f)),
                    SortScope::Project(p) => Location::Project(ProjectBranch::Project(p)),
                    SortScope::ProjectFolder(f) => Location::Project(ProjectBranch::Folder(f)),
                    SortScope::Smart(_) => continue,
                };
                out.insert(location, effective);
            }
        }
        out
    }

    /// Whether the orders in use read titles and importance/schedules
    /// (their fingerprints then join the projection key).
    pub(super) fn revamp_sort_reads(
        &self,
        sorts: &HashMap<Location, Effective>,
        scope: super::revamp::Scope,
    ) -> (bool, bool) {
        let mut reads = (false, false);
        let mut note = |e: &Effective| {
            if let Effective::Auto(keys) = e {
                for k in keys {
                    reads.0 |= k.field == SortField::Title;
                    reads.1 |= matches!(
                        k.field,
                        SortField::Schedule
                            | SortField::Starred
                            | SortField::Modified
                            | SortField::Accessed
                            | SortField::Classified
                            | SortField::Completed
                    );
                }
            }
        };
        sorts.values().for_each(&mut note);
        let tab = self.revamp_tab();
        for def in self.catalog.m5.smart_in(tab) {
            if self.catalog.nav.views[tab].fold_mine && scope != super::revamp::Scope::User(def.id)
            {
                continue;
            }
            note(&self.revamp_effective_sort(SortScope::Smart(def.id)));
        }
        reads
    }

    /// A hand-made order of a group: the folder order record for general
    /// folders, the `m5` section for the others.
    pub(super) fn revamp_hand_order(&self, scope: SortScope) -> Option<&[usize]> {
        match scope {
            SortScope::Folder(f) => self
                .catalog
                .manual_order
                .get(&OrderScope::Folder(Some(f)))
                .map(Vec::as_slice),
            other => self.catalog.m5.orders.get(&other).map(Vec::as_slice),
        }
    }

    /// `ids` (one group's memos, in the view's order) in the group's order.
    pub(super) fn revamp_apply_sort(&self, effective: &Effective, ids: &mut [usize]) {
        match effective {
            Effective::View => {}
            Effective::Auto(keys) => sort_by_keys(self, keys, ids),
            Effective::Manual(scope) => {
                if let Some(order) = self.revamp_hand_order(*scope) {
                    sort_by_hand(order, ids);
                }
            }
        }
    }
}

impl App {
    /// The memos of a group, whatever the view's filters: those it holds
    /// directly (a smart folder: its current result).
    pub(super) fn revamp_members(&self, scope: SortScope) -> Vec<usize> {
        let live = |id: usize| {
            self.data
                .notes
                .get(id)
                .is_some_and(|n| !n.purged && !n.deleted)
        };
        match scope {
            SortScope::Folder(f) => self
                .catalog
                .assignments
                .iter()
                .filter(|(_, &a)| a == f)
                .map(|(&id, _)| id)
                .filter(|&id| live(id))
                .collect(),
            SortScope::Project(p) => (0..self.data.notes.len())
                .filter(|&id| live(id) && self.data.notes[id].project == Some(p))
                .filter(|&id| self.project_note_location(id).folder.is_none())
                .collect(),
            SortScope::ProjectFolder(f) => (0..self.data.notes.len())
                .filter(|&id| live(id) && self.project_note_location(id).folder == Some(f))
                .collect(),
            SortScope::Smart(s) => {
                let tab = self.revamp_tab();
                let mut ids = self.catalog.revamp.mine_cache.result(tab, s);
                ids.sort_unstable();
                ids
            }
        }
    }

    /// A group's memos in the order it shows them by hand now: its record,
    /// then the others in the order the view shows them (new ones last).
    fn revamp_hand_now(&self, scope: SortScope) -> Vec<usize> {
        let members = self.revamp_members(scope);
        let shown: Vec<usize> = self
            .catalog
            .revamp
            .shown_order()
            .iter()
            .copied()
            .filter(|id| members.binary_search(id).is_ok())
            .collect();
        let mut rest: Vec<usize> = members
            .iter()
            .copied()
            .filter(|id| !shown.contains(id))
            .collect();
        // Those not on the screen as the view would show them.
        let nav = self.catalog.nav.views[self.revamp_tab()].sanitized();
        nav.sort_memos(&self.data.notes, &mut rest);
        self.revamp_apply_sort(&self.revamp_effective_sort(scope), &mut rest);
        let mut now: Vec<usize> = shown.into_iter().chain(rest).collect();
        if let Some(order) = self.revamp_hand_order(scope) {
            // Remembered places first, also of memos not in the group now
            // (a smart folder keeps them for when they match again).
            let mut kept: Vec<usize> = order
                .iter()
                .copied()
                .filter(|&id| {
                    self.data.notes.get(id).is_some_and(|n| !n.purged)
                        && (matches!(scope, SortScope::Smart(_))
                            || members.binary_search(&id).is_ok())
                })
                .collect();
            let seen: HashSet<usize> = kept.iter().copied().collect();
            kept.extend(now.into_iter().filter(|id| !seen.contains(id)));
            now = kept;
        }
        now
    }

    /// Memos dropped before or after `anchor` in a group ordered by hand
    /// (undoable). General folders use the existing folder order.
    pub(super) fn revamp_arrange(
        &mut self,
        scope: SortScope,
        anchor: usize,
        after: bool,
        ids: &[usize],
    ) {
        if let SortScope::Folder(f) = scope {
            self.catalog_reorder(OrderScope::Folder(Some(f)), anchor, after, ids);
            return;
        }
        if !matches!(self.revamp_effective_sort(scope), Effective::Manual(_))
            || !ids.iter().all(|&id| self.catalog_actionable(id))
        {
            return;
        }
        let now = self.revamp_hand_now(scope);
        if !ids.iter().all(|id| now.contains(id)) {
            self.toast = "다른 그룹의 메모는 이 순서에 넣을 수 없어요".into();
            return;
        }
        let Some(new) = moved(&now, ids, anchor, after) else {
            return;
        };
        let old = self.catalog.m5.orders.get(&scope).cloned();
        if old.as_deref() == Some(new.as_slice()) {
            return;
        }
        if new.len() > MANUAL_LIMIT {
            self.toast =
                format!("수동 순서는 그룹마다 메모 {MANUAL_LIMIT}개까지예요. 자동 정렬을 쓰세요");
            return;
        }
        self.catalog_apply_new(Edit::Arrange(scope, old, new));
    }

    /// Drop places before and after a memo row of a group ordered by hand.
    pub(super) fn revamp_arrange_drop(
        &mut self,
        ui: &egui::Ui,
        rect: egui::Rect,
        scope: SortScope,
        id: usize,
    ) {
        if let SortScope::Folder(f) = scope {
            self.catalog_order_drop(ui, rect, OrderScope::Folder(Some(f)), id);
            return;
        }
        let middle = rect.center().y;
        self.catalog_batch_drop(
            ui,
            egui::Rect::from_min_max(rect.min, egui::pos2(rect.right(), middle)),
            DropTarget::Arrange(scope, id, false),
        );
        self.catalog_batch_drop(
            ui,
            egui::Rect::from_min_max(egui::pos2(rect.left(), middle), rect.max),
            DropTarget::Arrange(scope, id, true),
        );
    }

    /// The group a memo row orders by hand: the list pane's group when it is
    /// ordered by hand, else (tree rows of real groups) the memo's own group.
    pub(super) fn revamp_row_arrange(&self, id: usize, tree_row: bool) -> Option<SortScope> {
        if let Some(scope) = self.catalog.revamp.arranging {
            return Some(scope);
        }
        if !tree_row || self.catalog.m5.sort.is_empty() {
            return None;
        }
        let scope = if self.revamp_tab() == FOLDER_TAB {
            // The shipping manual mode already gives every folder drops.
            if self.catalog.folder_manual {
                return None;
            }
            SortScope::Folder(*self.catalog.assignments.get(&id)?)
        } else {
            let place = self.project_note_location(id);
            match (place.project?, place.folder) {
                (_, Some(f)) => SortScope::ProjectFolder(f),
                (p, None) => SortScope::Project(p),
            }
        };
        matches!(self.revamp_effective_sort(scope), Effective::Manual(_)).then_some(scope)
    }

    /// The group the list pane shows, when it is ordered by hand.
    pub(super) fn revamp_list_arrange(&self) -> Option<SortScope> {
        let scope = match self.revamp_scope() {
            super::revamp::Scope::Group(node) => SortScope::of_location(node)?,
            super::revamp::Scope::User(id) => SortScope::Smart(id),
            super::revamp::Scope::Smart(_) => return None,
        };
        if let SortScope::Folder(_) = scope {
            if self.catalog.folder_manual {
                return None;
            }
        }
        matches!(self.revamp_effective_sort(scope), Effective::Manual(_)).then_some(scope)
    }

    /// The order of the group the view shows (for the toolbar and the
    /// path line): its scope and setting, when it has one of its own.
    pub(super) fn revamp_scope_sort(&self) -> Option<(SortScope, SortPolicy)> {
        let scope = match self.revamp_scope() {
            super::revamp::Scope::Group(node) => SortScope::of_location(node)?,
            super::revamp::Scope::User(id) => SortScope::Smart(id),
            super::revamp::Scope::Smart(_) => return None,
        };
        Some((scope, self.catalog.m5.policy(scope)))
    }

    /// A group's name for the sort dialog.
    fn revamp_scope_name(&self, scope: SortScope) -> String {
        match scope {
            SortScope::Folder(f) => self
                .catalog
                .folders
                .get(f)
                .map_or_else(String::new, |x| x.title.clone()),
            SortScope::Project(p) => self.data.projects.get(p).cloned().unwrap_or_default(),
            SortScope::ProjectFolder(f) => self
                .catalog
                .project_folders
                .get(f)
                .map_or_else(String::new, |x| x.title.clone()),
            SortScope::Smart(s) => self
                .catalog
                .m5
                .smart(s)
                .map_or_else(String::new, |d| d.name.clone()),
        }
    }

    /// The groups below a group (they may follow it).
    pub(super) fn revamp_scopes_below(&self, scope: SortScope) -> Vec<SortScope> {
        match scope {
            SortScope::Folder(f) => super::visibility::Topology::new(&self.catalog.folders)
                .subtree(f)
                .into_iter()
                .filter(|&d| d != f)
                .map(SortScope::Folder)
                .collect(),
            SortScope::Project(p) => (0..self.catalog.project_folders.len())
                .filter(|&f| {
                    let folder = &self.catalog.project_folders[f];
                    folder.project == p && !folder.deleted
                })
                .map(SortScope::ProjectFolder)
                .collect(),
            SortScope::ProjectFolder(f) => {
                let all = &self.catalog.project_folders;
                let mut set = vec![false; all.len()];
                if f < all.len() {
                    set[f] = true;
                }
                let mut out = Vec::new();
                for (id, x) in all.iter().enumerate() {
                    if let Some(p) = x.parent.filter(|&p| p < id) {
                        if set[p] && all[p].project == x.project && !x.deleted {
                            set[id] = true;
                            out.push(SortScope::ProjectFolder(id));
                        }
                    }
                }
                out
            }
            SortScope::Smart(_) => Vec::new(),
        }
    }

    /// Open the sort dialog of a group.
    pub(super) fn revamp_open_sort(&mut self, scope: SortScope) {
        let policy = self.catalog.m5.policy(scope);
        let keys = match &policy {
            SortPolicy::Auto { keys } => keys.clone(),
            _ => vec![SortKey {
                field: SortField::Starred,
                descending: false,
            }],
        };
        self.catalog.revamp.sort_dialog = Some(SortDialog {
            scope,
            mode: policy,
            keys,
            below: false,
        });
    }

    /// Save a group's order setting. A first hand-made order starts from
    /// what the group shows now; a later one comes back as it was left.
    pub(super) fn revamp_set_sort(&mut self, scope: SortScope, policy: SortPolicy, below: bool) {
        if self.catalog.m5.read_only() {
            self.toast = "저장된 보기 설정을 이 버전이 읽을 수 없어 바꿀 수 없어요".into();
            return;
        }
        if policy == SortPolicy::Manual && self.revamp_hand_order(scope).is_none() {
            let seed = self.revamp_hand_now(scope);
            match scope {
                SortScope::Folder(f) => {
                    self.catalog
                        .manual_order
                        .insert(OrderScope::Folder(Some(f)), seed);
                    self.catalog.order_revision = self.catalog.order_revision.wrapping_add(1);
                }
                other => {
                    if !self.catalog.m5.set_order(other, seed) {
                        self.toast = format!(
                            "수동 순서는 그룹마다 메모 {MANUAL_LIMIT}개까지예요. 자동 정렬을 쓰세요"
                        );
                        return;
                    }
                }
            }
        }
        if !self.catalog.m5.set_policy(scope, policy) {
            self.toast = "정렬 설정을 저장하지 못했어요".into();
            return;
        }
        if below {
            for s in self.revamp_scopes_below(scope) {
                self.catalog.m5.set_policy(s, SortPolicy::Inherit);
            }
        }
        self.saving.request();
    }

    /// The sort dialog of a group.
    pub(super) fn revamp_sort_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.catalog.revamp.sort_dialog.take() else {
            return;
        };
        let name = self.revamp_scope_name(dialog.scope);
        let has_parent = matches!(
            dialog.scope,
            SortScope::Folder(_) | SortScope::ProjectFolder(_)
        ) && self.revamp_sort_parent(dialog.scope).is_some();
        let below = self.revamp_scopes_below(dialog.scope).len();
        let activity = self.revamp_activity_recorded();
        let mut open = true;
        let mut done = None;
        ui::dialog(
            ctx,
            "catalog_sort_dialog",
            &format!("{name} › 정렬"),
            [520., 360.],
            true,
            &mut open,
            |ui| {
                if ui::escape_pressed(ui) {
                    done = Some(false);
                }
                done = dialog.ui(ui, has_parent, below, activity).or(done);
            },
        );
        match done {
            Some(true) => {
                let policy = dialog.policy();
                self.revamp_set_sort(dialog.scope, policy, dialog.below);
            }
            Some(false) => {}
            None if open => self.catalog.revamp.sort_dialog = Some(dialog),
            None => {}
        }
    }
}

#[cfg(test)]
impl App {
    /// Benchmarks: every group of the view orders its memos by four keys.
    pub(crate) fn bench_sorts(&mut self) {
        let keys = vec![
            SortKey {
                field: SortField::Starred,
                descending: false,
            },
            SortKey {
                field: SortField::Schedule,
                descending: false,
            },
            SortKey {
                field: SortField::Title,
                descending: true,
            },
            SortKey {
                field: SortField::Created,
                descending: true,
            },
        ];
        let scopes: Vec<SortScope> = if self.revamp_tab() == FOLDER_TAB {
            (0..self.catalog.folders.len())
                .map(SortScope::Folder)
                .collect()
        } else {
            (0..self.data.projects.len())
                .map(SortScope::Project)
                .collect()
        };
        for scope in scopes {
            self.catalog
                .m5
                .set_policy(scope, SortPolicy::Auto { keys: keys.clone() });
        }
    }
}

/// A group's order being chosen; nothing is saved until 적용.
pub(super) struct SortDialog {
    pub scope: SortScope,
    /// The mode chosen (`Auto` takes `keys`).
    pub mode: SortPolicy,
    pub keys: Vec<SortKey>,
    /// Groups below follow this one (they inherit).
    pub below: bool,
}

impl SortDialog {
    fn policy(&self) -> SortPolicy {
        match self.mode {
            SortPolicy::Auto { .. } => SortPolicy::Auto {
                keys: self.keys.clone(),
            },
            ref other => other.clone(),
        }
    }

    fn ui(
        &mut self,
        ui: &mut egui::Ui,
        has_parent: bool,
        below: usize,
        activity: bool,
    ) -> Option<bool> {
        let mut done = None;
        let auto = matches!(self.mode, SortPolicy::Auto { .. });
        ui.horizontal_wrapped(|ui| {
            if ui.radio(auto, "자동").clicked() {
                self.mode = SortPolicy::Auto { keys: Vec::new() };
            }
            if ui
                .radio(self.mode == SortPolicy::Manual, "수동")
                .on_hover_text("끌어서 놓은 순서를 지켜요. 처음에는 지금 보이는 순서에서 시작해요")
                .clicked()
            {
                self.mode = SortPolicy::Manual;
            }
            if has_parent
                && ui
                    .radio(self.mode == SortPolicy::Inherit, "상위 그룹과 같게")
                    .clicked()
            {
                self.mode = SortPolicy::Inherit;
            }
            if ui
                .radio(self.mode == SortPolicy::View, "보기 기본값")
                .on_hover_text("툴바 정렬 메뉴의 메모 정렬을 따라요")
                .clicked()
            {
                self.mode = SortPolicy::View;
            }
        });
        ui.separator();
        if matches!(self.mode, SortPolicy::Auto { .. }) {
            let mut remove = None;
            let mut swap = None;
            let n = self.keys.len();
            for k in 0..n {
                ui.push_id(("sort_key", k), |ui| {
                    ui.horizontal(|ui| {
                        ui.label(format!("{}", k + 1));
                        let used: Vec<SortField> = self
                            .keys
                            .iter()
                            .enumerate()
                            .filter(|(j, _)| *j != k)
                            .map(|(_, key)| key.field)
                            .collect();
                        let key = &mut self.keys[k];
                        egui::ComboBox::from_id_salt("field")
                            .width(130.)
                            .selected_text(key.field.title())
                            .show_ui(ui, |ui| {
                                for f in SortField::ALL {
                                    if used.contains(&f) || (f.activity() && !activity) {
                                        continue;
                                    }
                                    ui.selectable_value(&mut key.field, f, f.title());
                                }
                            });
                        let (up, down) = key.field.directions();
                        egui::ComboBox::from_id_salt("direction")
                            .width(140.)
                            .selected_text(if key.descending { down } else { up })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut key.descending, false, up);
                                ui.selectable_value(&mut key.descending, true, down);
                            });
                        if k > 0
                            && crate::icons::icon_button(ui, crate::icons::Icon::ChevronUp, "위로")
                                .clicked()
                        {
                            swap = Some((k, k - 1));
                        }
                        if k + 1 < n
                            && crate::icons::icon_button(
                                ui,
                                crate::icons::Icon::ChevronDown,
                                "아래로",
                            )
                            .clicked()
                        {
                            swap = Some((k, k + 1));
                        }
                        if crate::icons::icon_button(ui, crate::icons::Icon::Minus, "이 기준 빼기")
                            .clicked()
                        {
                            remove = Some(k);
                        }
                    });
                });
            }
            if let Some((a, b)) = swap {
                self.keys.swap(a, b);
            }
            if let Some(k) = remove {
                self.keys.remove(k);
            }
            if self.keys.len() < MAX_KEYS {
                ui.menu_button("＋ 기준 추가", |ui| {
                    for f in SortField::ALL {
                        if self.keys.iter().any(|k| k.field == f) || (f.activity() && !activity) {
                            continue;
                        }
                        if ui.button(f.title()).clicked() {
                            self.keys.push(SortKey {
                                field: f,
                                descending: false,
                            });
                            ui.close_menu();
                        }
                    }
                });
            }
            crate::ui::hint(ui, "같은 값이면 다음 기준, 끝까지 같으면 메모 번호 순. 날짜가 없는 메모는 방향과 상관없이 맨 뒤");
        } else if self.mode == SortPolicy::Manual {
            crate::ui::hint(ui, "메모를 끌어 그룹 안의 위아래로 놓으면 순서가 바뀌어요. 자동으로 돌아가도 이 순서는 기억해요");
        }
        if below > 0 {
            ui.checkbox(
                &mut self.below,
                format!("하위 그룹 {below}개도 이 설정을 따르게 하기"),
            );
        }
        ui.add_space(8.);
        let ok = self.policy().valid();
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let apply = ui
                .add_enabled_ui(ok, |ui| {
                    crate::icons::icon_button(
                        ui,
                        crate::icons::Icon::Check,
                        "적용 — 이 그룹의 정렬을 저장해요",
                    )
                })
                .inner
                .on_disabled_hover_text("기준을 하나 이상 고르세요");
            if apply.clicked() {
                done = Some(true);
            }
            if crate::icons::icon_button(ui, crate::icons::Icon::Close, "취소 — 바꾸지 않고 닫아요")
                .clicked()
            {
                done = Some(false);
            }
            if crate::icons::icon_button(
                ui,
                crate::icons::Icon::Restore2,
                "초기화 — 보기 기본값으로 (적용해야 저장)",
            )
            .clicked()
            {
                self.mode = SortPolicy::View;
                self.below = false;
            }
        });
        done
    }
}

#[cfg(test)]
mod tests {
    use super::super::appearance::tests::app;
    use super::super::m5::{SmartDef, IN_FOLDERS, IN_PROJECTS};
    use super::super::projects::ProjectLocation;
    use super::super::query::{Combine, Condition, QueryDef};
    use super::super::revamp::Row;
    use super::*;

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 20).unwrap()
    }

    fn key(field: SortField, descending: bool) -> SortKey {
        SortKey { field, descending }
    }

    fn auto(keys: Vec<SortKey>) -> SortPolicy {
        SortPolicy::Auto { keys }
    }

    /// Add memos titled `titles` to folder `f` (all made at the same time).
    fn add_memos(app: &mut App, f: Option<usize>, titles: &[&str]) -> Vec<usize> {
        let mut out = Vec::new();
        for t in titles {
            let id = app.data.notes.len();
            let mut n = app.data.notes[0].clone();
            n.title = (*t).into();
            n.project = None;
            n.starred = false;
            n.date = None;
            app.data.notes.push(n);
            if let Some(f) = f {
                app.catalog.assignments.insert(id, f);
            }
            out.push(id);
        }
        out
    }

    /// The selected group's memos in the three-pane list, in order.
    fn listed(app: &mut App, tab: usize) -> Vec<usize> {
        app.catalog.tab = tab;
        app.catalog.revamp.three[tab] = true;
        let (_, p) = app.revamp_projection(today());
        p.list
            .iter()
            .filter_map(|r| match *r {
                Row::Memo(id, ..) => Some(id),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn moving_keeps_the_relative_order_of_the_rest() {
        assert_eq!(
            moved(&[1, 2, 3, 4, 5], &[4, 2], 1, false),
            Some(vec![4, 2, 1, 3, 5])
        );
        assert_eq!(moved(&[1, 2, 3], &[1], 3, true), Some(vec![2, 3, 1]));
        assert_eq!(moved(&[1, 2, 3], &[2], 2, true), None);
        let mut ids = vec![9, 3, 1, 7];
        sort_by_hand(&[7, 1], &mut ids);
        assert_eq!(ids, [7, 1, 9, 3], "new ones after, in their order");
    }

    #[test]
    fn a_policy_takes_one_to_four_distinct_keys() {
        assert!(!auto(vec![]).valid());
        assert!(auto(vec![
            key(SortField::Starred, false),
            key(SortField::Created, true)
        ])
        .valid());
        assert!(!auto(vec![
            key(SortField::Title, false),
            key(SortField::Title, true)
        ])
        .valid());
        assert!(!auto(vec![
            key(SortField::Title, false),
            key(SortField::Created, false),
            key(SortField::State, false),
            key(SortField::Starred, false),
            key(SortField::Schedule, false)
        ])
        .valid());
    }

    #[test]
    fn o01_groups_keep_their_own_orders() {
        let mut app = app();
        let a = add_memos(&mut app, Some(0), &["다", "가", "나"]);
        let d = add_memos(&mut app, Some(4), &["z", "x", "y"]);
        app.catalog.m5.set_policy(
            SortScope::Folder(0),
            auto(vec![key(SortField::Title, false)]),
        );
        app.catalog.m5.set_policy(
            SortScope::Folder(4),
            auto(vec![key(SortField::Title, true)]),
        );
        app.catalog.folder_selected = Some(0);
        assert_eq!(listed(&mut app, FOLDER_TAB), [a[1], a[2], a[0], 0]);
        app.catalog.folder_selected = Some(4);
        assert_eq!(
            listed(&mut app, FOLDER_TAB),
            [4, d[0], d[2], d[1]],
            "descending: 메모 4 (한글) > z > y > x"
        );
        // Another folder and the view keep theirs.
        app.catalog.folder_selected = Some(3);
        assert_eq!(listed(&mut app, FOLDER_TAB), [3]);
        assert_eq!(app.catalog.nav.views[FOLDER_TAB].sort, 0);
    }

    #[test]
    fn o02_inheriting_overriding_resetting_and_the_groups_below() {
        let mut app = app();
        let title = auto(vec![key(SortField::Title, true)]);
        app.catalog
            .m5
            .set_policy(SortScope::Folder(0), title.clone());
        app.catalog
            .m5
            .set_policy(SortScope::Folder(1), SortPolicy::Inherit);
        let keys = |app: &App, f| app.revamp_effective_sort(SortScope::Folder(f));
        assert_eq!(
            keys(&app, 1),
            Effective::Auto(vec![key(SortField::Title, true)])
        );
        assert_eq!(keys(&app, 2), Effective::View, "B1 keeps the view");
        // Its own setting wins over the parent's.
        app.catalog.m5.set_policy(
            SortScope::Folder(1),
            auto(vec![key(SortField::Created, false)]),
        );
        assert_eq!(
            keys(&app, 1),
            Effective::Auto(vec![key(SortField::Created, false)])
        );
        // Applied below: B, B1 and C follow A.
        assert_eq!(app.revamp_scopes_below(SortScope::Folder(0)).len(), 3);
        app.revamp_set_sort(SortScope::Folder(0), title, true);
        for f in [1, 2, 3] {
            assert_eq!(
                keys(&app, f),
                Effective::Auto(vec![key(SortField::Title, true)])
            );
        }
        // Reset: back to the view down the line.
        app.revamp_set_sort(SortScope::Folder(0), SortPolicy::View, false);
        assert_eq!(keys(&app, 2), Effective::View);
        assert_eq!(
            app.catalog.m5.policy(SortScope::Folder(0)),
            SortPolicy::View
        );
    }

    #[test]
    fn o03_four_keys_break_ties_by_id_and_names_compare_without_case() {
        let mut app = app();
        let ids = add_memos(&mut app, Some(4), &["나", "Bcd", "가", "abc", "가"]);
        app.data.notes[ids[1]].starred = true;
        app.catalog.m5.set_policy(
            SortScope::Folder(4),
            auto(vec![
                key(SortField::Starred, false),
                key(SortField::Schedule, false),
                key(SortField::Title, false),
                key(SortField::State, false),
            ]),
        );
        app.catalog.folder_selected = Some(4);
        assert_eq!(
            listed(&mut app, FOLDER_TAB),
            [ids[1], 4, ids[3], ids[2], ids[4], ids[0]],
            "중요 first; then the dated 메모 4; then abc < 가 (tie by ID) < 나"
        );
    }

    #[test]
    fn o04_memos_without_a_date_go_last_both_ways() {
        let mut app = app();
        let ids = add_memos(&mut app, Some(4), &["a", "b", "c"]);
        app.data.notes[4].date = None;
        app.data.notes[ids[0]].date = Some(today());
        app.data.notes[ids[2]].date = Some(today() + chrono::Duration::days(3));
        app.catalog.folder_selected = Some(4);
        for descending in [false, true] {
            app.catalog.m5.set_policy(
                SortScope::Folder(4),
                auto(vec![key(SortField::Schedule, descending)]),
            );
            let order = listed(&mut app, FOLDER_TAB);
            let dated = if descending {
                [ids[2], ids[0]]
            } else {
                [ids[0], ids[2]]
            };
            assert_eq!(order[..2], dated);
            assert_eq!(order[2..], [4, ids[1]], "no date: last, by ID");
        }
    }

    #[test]
    fn o05_a_hand_order_comes_back_and_automatic_orders_take_no_drops() {
        let mut app = app();
        app.catalog.tab = PROJECT_TAB;
        let ids = add_memos(&mut app, None, &["b", "a"]);
        for &id in &ids {
            app.place_project_note(id, ProjectLocation::root(Some(0)));
        }
        app.catalog.project_branch = Some(ProjectBranch::Project(0));
        let scope = SortScope::Project(0);
        let before = listed(&mut app, PROJECT_TAB);
        app.revamp_set_sort(scope, SortPolicy::Manual, false);
        assert_eq!(
            listed(&mut app, PROJECT_TAB),
            before,
            "starts from what was shown"
        );
        assert_eq!(app.revamp_list_arrange(), Some(scope));
        app.revamp_arrange(scope, before[0], false, &[ids[1]]);
        let hand = listed(&mut app, PROJECT_TAB);
        assert_eq!(hand[0], ids[1]);
        // Automatic: no drops; back to by hand: the order returns.
        app.revamp_set_sort(scope, auto(vec![key(SortField::Title, false)]), false);
        assert_eq!(app.revamp_list_arrange(), None);
        assert_eq!(app.revamp_row_arrange(ids[0], true), None);
        assert_eq!(listed(&mut app, PROJECT_TAB)[0], ids[1], "a < b");
        app.revamp_set_sort(scope, SortPolicy::Manual, false);
        assert_eq!(listed(&mut app, PROJECT_TAB), hand);
        // The drop is undoable.
        app.catalog_history(false);
        assert_eq!(listed(&mut app, PROJECT_TAB), before);
    }

    #[test]
    fn o06_rows_hidden_by_a_filter_keep_their_place() {
        let mut app = app();
        app.catalog.tab = PROJECT_TAB;
        let ids = add_memos(&mut app, None, &["a", "b", "c"]);
        for &id in &ids {
            app.place_project_note(id, ProjectLocation::root(Some(1)));
        }
        app.catalog.project_branch = Some(ProjectBranch::Project(1));
        let scope = SortScope::Project(1);
        app.revamp_set_sort(scope, SortPolicy::Manual, false);
        let all = listed(&mut app, PROJECT_TAB);
        assert_eq!(all, [2, ids[0], ids[1], ids[2]]);
        // Only 중요 shown: b is hidden while c moves before a.
        for &id in &[2, ids[0], ids[2]] {
            app.data.notes[id].starred = true;
        }
        app.catalog.nav.views[PROJECT_TAB].starred = true;
        assert_eq!(listed(&mut app, PROJECT_TAB), [2, ids[0], ids[2]]);
        app.revamp_arrange(scope, ids[0], false, &[ids[2]]);
        app.catalog.nav.views[PROJECT_TAB].starred = false;
        assert_eq!(
            listed(&mut app, PROJECT_TAB),
            [2, ids[2], ids[0], ids[1]],
            "b stays right after a"
        );
    }

    fn smart(app: &mut App, conditions: Vec<Condition>) -> u64 {
        app.catalog
            .m5
            .add_smart(SmartDef {
                name: "스마트".into(),
                views: IN_FOLDERS | IN_PROJECTS,
                query: QueryDef {
                    combine: Combine::All,
                    conditions,
                },
                ..Default::default()
            })
            .unwrap()
    }

    #[test]
    fn o07_a_smart_folder_order_is_its_own() {
        let mut app = app();
        let both = vec![Condition::Folder {
            folder: Some(0),
            below: true,
        }];
        let a = smart(&mut app, both.clone());
        let b = smart(&mut app, both);
        let places: Vec<_> = (0..app.data.notes.len())
            .map(|id| app.catalog.assignments.get(&id).copied())
            .collect();
        app.revamp_select_mine(a);
        let before = listed(&mut app, FOLDER_TAB);
        assert_eq!(before, [0, 1, 2, 3]);
        app.revamp_set_sort(SortScope::Smart(a), SortPolicy::Manual, false);
        listed(&mut app, FOLDER_TAB);
        app.revamp_arrange(SortScope::Smart(a), 0, false, &[3]);
        assert_eq!(listed(&mut app, FOLDER_TAB), [3, 0, 1, 2]);
        app.revamp_select_mine(b);
        assert_eq!(listed(&mut app, FOLDER_TAB), before, "B keeps its order");
        let now: Vec<_> = (0..app.data.notes.len())
            .map(|id| app.catalog.assignments.get(&id).copied())
            .collect();
        assert_eq!(now, places, "no memo moved");
    }

    #[test]
    fn o08_new_matches_join_at_the_end_and_the_selection_order_follows() {
        let mut app = app();
        let id = smart(&mut app, vec![Condition::Starred { starred: true }]);
        for n in [0, 1, 2] {
            app.data.notes[n].starred = true;
        }
        app.revamp_select_mine(id);
        listed(&mut app, FOLDER_TAB);
        app.revamp_set_sort(SortScope::Smart(id), SortPolicy::Manual, false);
        listed(&mut app, FOLDER_TAB);
        app.revamp_arrange(SortScope::Smart(id), 0, false, &[2]);
        assert_eq!(listed(&mut app, FOLDER_TAB), [2, 0, 1]);
        // A new match joins at the end; one that stops matching leaves but
        // keeps its place for later.
        app.data.notes[4].starred = true;
        app.data.notes[0].starred = false;
        assert_eq!(listed(&mut app, FOLDER_TAB), [2, 1, 4]);
        app.data.notes[0].starred = true;
        assert_eq!(listed(&mut app, FOLDER_TAB), [2, 0, 1, 4]);
        // The selection (Shift ranges) follows the shown order.
        let (_, p) = app.revamp_projection(today());
        assert_eq!(p.order, [2, 0, 1, 4]);
        // Deleting the smart folder drops its order.
        app.revamp_delete_mine(id);
        assert!(!app.catalog.m5.orders.contains_key(&SortScope::Smart(id)));
    }

    #[test]
    fn dragging_a_memo_in_a_group_ordered_by_hand_moves_it_there() {
        use super::super::appearance::tests::texts;
        let mut app = app();
        app.catalog.tab = PROJECT_TAB;
        app.catalog.nav.views[PROJECT_TAB].layout = super::super::nav::LAYOUT_THREE;
        let ids = add_memos(&mut app, None, &["에이", "비"]);
        for &id in &ids {
            app.place_project_note(id, ProjectLocation::root(Some(1)));
        }
        app.catalog.project_branch = Some(ProjectBranch::Project(1));
        app.revamp_set_sort(SortScope::Project(1), SortPolicy::Manual, false);
        let ctx = egui::Context::default();
        let run = |app: &mut App, events: Vec<egui::Event>| {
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
        run(&mut app, vec![]);
        let out = run(&mut app, vec![]);
        // The list's row: the rightmost one left of the preview (whose
        // empty state lists dated memos too since M5.6).
        let preview = texts(&out)
            .into_iter()
            .find(|(t, _)| t == "미리보기")
            .map_or(f32::INFINITY, |(_, r)| r.left() - 30.);
        let at = |text: &str| {
            texts(&out)
                .into_iter()
                .filter(|(t, r)| t == text && r.left() < preview)
                .map(|(_, r)| r)
                .max_by(|a, b| a.left().total_cmp(&b.left()))
                .unwrap_or_else(|| panic!("no ‘{text}’"))
        };
        let from = at("비").center();
        let first = at("메모 2");
        let to = egui::pos2(first.center().x, first.top() + 2.);
        let press = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        run(
            &mut app,
            vec![egui::Event::PointerMoved(from), press(from, true)],
        );
        run(
            &mut app,
            vec![egui::Event::PointerMoved(from + Vec2::new(0., -10.))],
        );
        run(&mut app, vec![egui::Event::PointerMoved(to)]);
        run(&mut app, vec![press(to, false)]);
        run(&mut app, vec![]);
        assert_eq!(listed(&mut app, PROJECT_TAB), [ids[1], 2, ids[0]]);
        assert_eq!(
            app.data.notes[ids[1]].project,
            Some(1),
            "still in its project"
        );
    }

    #[test]
    fn policies_and_orders_survive_a_round_trip() {
        let mut app = app();
        app.catalog.m5.set_policy(
            SortScope::Project(1),
            auto(vec![key(SortField::Starred, false)]),
        );
        app.catalog
            .m5
            .set_order(SortScope::ProjectFolder(0), vec![3, 1]);
        let mut map = serde_json::Map::new();
        app.catalog.m5.write(&mut map);
        let back = super::super::m5::M5Store::read(&mut map);
        assert_eq!(back.sort, app.catalog.m5.sort);
        assert_eq!(back.orders, app.catalog.m5.orders);
        // A project merge: the target takes the source's order when it has none.
        app.catalog_project_merged(1, 0);
        assert!(app.catalog.m5.sort.contains_key(&SortScope::Project(0)));
    }
}
