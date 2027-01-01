//! Navigation of the development project and folder views (M4).
//!
//! What each view remembers between runs — layout, sorting, filters, the
//! selected group, expanded project branches, favorites and recent groups —
//! with project statuses, group descriptions and representative memos, user
//! presets and recent move destinations. The sections live in
//! `Saved::catalog_view_v1` beside the hidden folders and the styles and are
//! read one by one: a section that does not read is written back as it was
//! while its defaults are used, and fields a later version added are kept.
//! Nothing here changes memos, folders or their assignments.
use super::index::{Bucket, Location};
use super::projects::ProjectBranch;
use super::*;
use crate::icons::Icon;
use serde::{de::DeserializeOwned, Deserialize, Deserializer, Serialize};

type Map = serde_json::Map<String, serde_json::Value>;

/// A group of either view by its typed ID: folder, project and project
/// folder IDs overlap, so a bare number never names a group.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum NodeKey {
    Folder(usize),
    Project(usize),
    ProjectFolder(usize),
    /// The view's own unfiled group.
    Unfiled,
}

impl NodeKey {
    pub(super) fn of_branch(branch: ProjectBranch) -> Self {
        match branch {
            ProjectBranch::Project(id) => Self::Project(id),
            ProjectBranch::Folder(id) => Self::ProjectFolder(id),
            ProjectBranch::Unfiled => Self::Unfiled,
        }
    }

    pub(super) fn branch(self) -> Option<ProjectBranch> {
        match self {
            Self::Project(id) => Some(ProjectBranch::Project(id)),
            Self::ProjectFolder(id) => Some(ProjectBranch::Folder(id)),
            Self::Unfiled => Some(ProjectBranch::Unfiled),
            Self::Folder(_) => None,
        }
    }

    pub(super) fn of_location(location: Location) -> Self {
        match location {
            Location::Folder(Some(id)) => Self::Folder(id),
            Location::Folder(None) => Self::Unfiled,
            Location::Project(branch) => Self::of_branch(branch),
        }
    }

    /// The group in the view `tab`, if the key belongs to that view.
    pub(super) fn location(self, tab: usize) -> Option<Location> {
        match (self, tab == FOLDER_TAB) {
            (Self::Folder(id), true) => Some(Location::Folder(Some(id))),
            (Self::Unfiled, true) => Some(Location::Folder(None)),
            (Self::Folder(_), false) => None,
            (_, true) => None,
            (key, false) => key.branch().map(Location::Project),
        }
    }

    /// Whether the key is in the ID range of its kind. Deleted folders stay
    /// in range: they come back from the recycle bin.
    fn in_range(self, counts: Counts) -> bool {
        match self {
            Self::Folder(id) => id < counts.folders,
            Self::Project(id) => id < counts.projects,
            Self::ProjectFolder(id) => id < counts.project_folders,
            Self::Unfiled => true,
        }
    }

    fn of_view(self, tab: usize) -> bool {
        self.location(tab).is_some()
    }
}

/// How many folders, projects and project folders there are, for dropping
/// saved keys a new group would otherwise inherit.
#[derive(Clone, Copy, Default)]
pub(super) struct Counts {
    pub folders: usize,
    pub projects: usize,
    pub project_folders: usize,
}

/// A memo whose schedule ended before today and is not done. Repeating
/// memos have no end, so they are never overdue here; a 이날까지 업무 ends on
/// its deadline day.
pub(super) fn overdue(note: &Note, today: NaiveDate) -> bool {
    note.overdue(today).is_some()
}

/// Virtual groups: the same memos found by a rule, never moved or copied.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) enum Smart {
    Today,
    Week,
    DueToday,
    Overdue,
    Stale,
    Unscheduled,
    Starred,
    Stickers,
    Wiki,
    Completed,
    /// 최근 작업 (M5-4): recorded activity times.
    RecentOpened,
    RecentModified,
    RecentClassified,
    RecentCompleted,
    Neglected,
    Unrecorded,
    /// 업무 요약 (M5-7): every active memo of the view, and those in no
    /// folder (project). Reached from the summary only.
    Active,
    Unfiled,
}

impl Smart {
    /// Listed in the smart group section (the summary's scopes are not;
    /// they show while selected).
    pub(super) fn listed(self) -> bool {
        !matches!(self, Self::Active | Self::Unfiled)
    }

    /// Those shown until somebody chooses for himself.
    pub(super) const FIRST: [Self; 7] = [
        Self::DueToday,
        Self::Overdue,
        Self::Unscheduled,
        Self::Starred,
        Self::Stickers,
        Self::RecentModified,
        Self::Completed,
    ];

    /// The groups of a set, as bits.
    pub(super) fn bits(kinds: &[Self]) -> u32 {
        kinds.iter().map(|s| s.bit()).sum()
    }

    pub(super) fn bit(self) -> u32 {
        1 << self.code()
    }

    /// The 최근 작업 groups, in `activity::Recent::shown` bit order.
    pub(super) const RECENT: [Self; 6] = [
        Self::RecentOpened,
        Self::RecentModified,
        Self::RecentClassified,
        Self::RecentCompleted,
        Self::Neglected,
        Self::Unrecorded,
    ];

    /// Its place among the 최근 작업 groups.
    pub(super) fn recent(self) -> Option<usize> {
        Self::RECENT.iter().position(|&s| s == self)
    }

    pub(super) const ALL: [Self; 18] = [
        Self::Today,
        Self::Week,
        Self::DueToday,
        Self::Overdue,
        Self::Stale,
        Self::Unscheduled,
        Self::Starred,
        Self::Stickers,
        Self::Wiki,
        Self::Completed,
        Self::RecentOpened,
        Self::RecentModified,
        Self::RecentClassified,
        Self::RecentCompleted,
        Self::Neglected,
        Self::Unrecorded,
        Self::Active,
        Self::Unfiled,
    ];

    pub(super) fn code(self) -> u8 {
        Self::ALL.iter().position(|&s| s == self).unwrap_or(0) as u8
    }

    pub(super) fn from_code(code: u8) -> Option<Self> {
        Self::ALL.get(code as usize).copied()
    }

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Today => "오늘 만든 메모",
            Self::Week => "최근 7일 만든 메모",
            Self::DueToday => "오늘 일정",
            Self::Overdue => "기한 초과",
            Self::Stale => "오래된 미완료",
            Self::Unscheduled => "일정 없음",
            Self::Starred => "중요",
            Self::Stickers => "열린 스티커",
            Self::Wiki => "위키",
            Self::Completed => "완료",
            Self::RecentOpened => "최근 열어본",
            Self::RecentModified => "최근 수정한",
            Self::RecentClassified => "최근 분류한",
            Self::RecentCompleted => "최근 완료한",
            Self::Neglected => "오래 방치된",
            Self::Unrecorded => "수정일 미기록",
            Self::Active => "미완료 전체",
            Self::Unfiled => "미분류 미완료",
        }
    }

    /// What the group collects, for its tooltip.
    pub(super) fn rule(self) -> &'static str {
        match self {
            Self::Today => "오늘 만든 미완료 메모",
            Self::Week => "오늘 포함 최근 7일간 만든 미완료 메모",
            Self::DueToday => "오늘 일정이 있는 미완료 메모",
            Self::Overdue => "일정이나 기한이 지났는데 완료하지 않은 메모 (반복 일정 제외)",
            Self::Stale => "만든 지 31일 이상 지난 미완료 메모",
            Self::Unscheduled => "일정이 없는 미완료 메모",
            Self::Starred => "중요 표시한 미완료 메모",
            Self::Stickers => "지금 스티커나 편집창으로 열려 있는 메모",
            Self::Wiki => "위키 메모 (완료 여부와 무관)",
            Self::Completed => "완료한 메모 (위키 제외)",
            Self::RecentOpened => {
                "직접 열거나 고른 메모, 최근 것부터 (같은 메모는 30초 안이면 한 번으로 기록)"
            }
            Self::RecentModified => {
                "제목·본문·표·이미지·서식을 바꾼 메모, 최근 것부터 (기간은 보기 메뉴)"
            }
            Self::RecentClassified => "폴더나 프로젝트 위치를 바꾼 메모, 최근 것부터",
            Self::RecentCompleted => "완료한 메모(위키 제외), 최근 완료부터",
            Self::Neglected => "내용을 바꾼 지 오래된 미완료 메모 (수정 시각이 기록된 메모만)",
            Self::Unrecorded => {
                "수정 시각이 아직 기록되지 않은 메모 (만든 순서, 수정일로 보지 않음)"
            }
            Self::Active => "이 보기에 보이는 미완료 메모 전체 (업무 요약)",
            Self::Unfiled => {
                "이 보기에서 폴더(프로젝트 보기는 프로젝트)가 없는 미완료 메모 (업무 요약)"
            }
        }
    }

    pub(super) fn icon(self) -> Icon {
        match self {
            Self::Today => Icon::Today,
            Self::Week => Icon::Calendar,
            Self::DueToday => Icon::Upcoming,
            Self::Overdue => Icon::Alarm,
            Self::Stale => Icon::History,
            Self::Unscheduled => Icon::Minus,
            Self::Starred => Icon::Star,
            Self::Stickers => Icon::Sticky,
            Self::Wiki => Icon::Book,
            Self::Completed => Icon::CircleCheck,
            Self::RecentOpened => Icon::History,
            Self::RecentModified => Icon::Edit,
            Self::RecentClassified => Icon::MoveFolder,
            Self::RecentCompleted => Icon::Check,
            Self::Neglected => Icon::Alarm,
            Self::Unrecorded => Icon::Minus,
            Self::Active => Icon::Circle,
            Self::Unfiled => Icon::Notes,
        }
    }

    /// Whether a memo of `bucket` belongs. The work groups take active memos
    /// only (wiki and completed memos have their own groups, wiki first);
    /// 열린 스티커 takes any memo with an open window.
    #[cfg(test)]
    pub(super) fn holds(self, note: &Note, bucket: Bucket, today: NaiveDate, open: bool) -> bool {
        kinds(note, bucket, today, open, super::activity::Recent::all()) & (1 << self.code()) != 0
    }
}

/// Every smart group a memo belongs to, as bits by `Smart::code`, worked
/// out once (the rules of `Smart::holds`).
pub(super) fn kinds(
    note: &Note,
    bucket: Bucket,
    today: NaiveDate,
    open: bool,
    recent: super::activity::Recent,
) -> u32 {
    let bit = |s: Smart, on: bool| u32::from(on) << s.code();
    let mut out = bit(Smart::Stickers, open)
        | bit(Smart::Wiki, bucket == Bucket::Wiki)
        | bit(Smart::Completed, bucket == Bucket::Completed);
    // 최근 작업 (M5-4): only the groups shown, from recorded times only.
    let within = |at: Option<chrono::NaiveDateTime>, days: u16| {
        at.is_some_and(|t| (0..i64::from(days)).contains(&(today - t.date()).num_days()))
    };
    let shown = |s: Smart| s.recent().is_some_and(|k| recent.shows(k));
    out |= bit(
        Smart::RecentOpened,
        shown(Smart::RecentOpened) && note.last_accessed_at.is_some(),
    ) | bit(
        Smart::RecentModified,
        shown(Smart::RecentModified) && within(note.content_modified_at, recent.days),
    ) | bit(
        Smart::RecentClassified,
        shown(Smart::RecentClassified) && within(note.membership_changed_at, recent.days),
    ) | bit(
        Smart::RecentCompleted,
        shown(Smart::RecentCompleted)
            && bucket == Bucket::Completed
            && within(note.completed, recent.days),
    ) | bit(
        Smart::Neglected,
        shown(Smart::Neglected)
            && bucket == Bucket::Active
            && note
                .content_modified_at
                .is_some_and(|t| (today - t.date()).num_days() > i64::from(recent.stale)),
    ) | bit(
        Smart::Unrecorded,
        shown(Smart::Unrecorded) && note.content_modified_at.is_none(),
    );
    if bucket == Bucket::Active {
        let age = (today - note.created.date()).num_days();
        out |= bit(Smart::Active, true)
            | bit(Smart::Today, age == 0)
            | bit(Smart::Week, (0..7).contains(&age))
            | bit(Smart::Stale, age >= 31)
            | bit(Smart::Unscheduled, note.date.is_none())
            | bit(Smart::Starred, note.starred)
            | bit(Smart::Overdue, overdue(note, today))
            | bit(Smart::DueToday, note.date.is_some() && note.occurs(today));
    }
    out
}

/// The status of a project, apart from the existing project hiding.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub(super) enum ProjectStatus {
    #[default]
    Active,
    Waiting,
    Hold,
    Done,
    Archived,
}

impl ProjectStatus {
    pub(super) const ALL: [Self; 5] = [
        Self::Active,
        Self::Waiting,
        Self::Hold,
        Self::Done,
        Self::Archived,
    ];

    pub(super) fn code(self) -> u8 {
        self as u8
    }

    /// A code this version does not know is drawn as 진행 중 (and kept).
    pub(super) fn from_code(code: u8) -> Self {
        Self::ALL.get(code as usize).copied().unwrap_or_default()
    }

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Active => "진행 중",
            Self::Waiting => "대기",
            Self::Hold => "보류",
            Self::Done => "완료",
            Self::Archived => "보관",
        }
    }
}

pub(super) const LAYOUTS: [&str; 4] = [
    "2분할 — 트리와 미리보기",
    "3분할 — 그룹, 메모 목록, 미리보기",
    "트리만 — 미리보기 접기",
    "카드 — 프로젝트 카드와 미리보기",
];
pub(super) const LAYOUT_TWO: u8 = 0;
pub(super) const LAYOUT_THREE: u8 = 1;
pub(super) const LAYOUT_TREE: u8 = 2;
/// Project cards (M5-5; the project view only — the folder view draws it
/// as two panes).
pub(super) const LAYOUT_CARDS: u8 = 3;
pub(super) const SORTS: [&str; 4] = ["최근순", "오래된순", "이름순", "일정순"];
pub(super) const GROUP_SORTS: [&str; 4] = ["만든 순서", "이름순", "메모 많은 순", "진행률 낮은 순"];
pub(super) const STATUS_FILTERS: [&str; 4] = ["전체 상태", "미완료만", "완료만", "위키만"];
pub(super) const PERIODS: [&str; 4] = ["전체 기간", "오늘 만든 메모", "최근 7일", "최근 30일"];
pub(super) const KINDS: [&str; 3] = ["모든 메모", "스티커로 열리지 않은 메모", "열린 스티커"];
pub(super) const SCHEDULES: [&str; 4] = ["일정 전체", "일정 있음", "일정 없음", "기한 초과"];
pub(super) const SEARCH_SCOPES: [&str; 3] =
    ["현재 보기 전체", "선택한 그룹과 하위", "선택한 그룹만"];

fn lenient_keys<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<NodeKey>, D::Error> {
    let values = Vec::<serde_json::Value>::deserialize(d)?;
    Ok(values
        .into_iter()
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect())
}

fn lenient_key<'de, D: Deserializer<'de>>(d: D) -> Result<Option<NodeKey>, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(d)?;
    Ok(value.and_then(|v| serde_json::from_value(v).ok()))
}

/// What one view (project or folder) remembers. Codes a later version
/// added are kept as saved and drawn as the default (`sanitized`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct NavPrefs {
    pub last_tab: usize,
    pub last_memo: Option<usize>,
    pub body_search: bool,
    pub descendants: bool,
    pub skip_archive: bool,
    pub labels: bool,
    pub both_unfiled: bool,
    pub kanban: bool,

    /// `LAYOUTS` index.
    pub layout: u8,
    /// `SORTS` index (memos in every group).
    pub sort: u8,
    /// `GROUP_SORTS` index (folders, projects and project folders).
    pub group_sort: u8,
    /// `STATUS_FILTERS` index.
    pub status: u8,
    pub period: u8,
    pub kind: u8,
    pub schedule: u8,
    /// Only memos marked 중요.
    pub starred: bool,
    /// Unfiled memos grouped by creation date.
    pub dates: bool,
    /// Completed and wiki sections opened everywhere.
    pub completed: bool,
    pub wiki: bool,
    /// Detailed statistics: progress bars, rates, overdue counts.
    pub details: bool,
    /// Folders without memos to show.
    pub show_empty: bool,
    /// The smart group section.
    pub smart: bool,
    pub search_scope: u8,
    pub fold_favorites: bool,
    pub fold_recent: bool,
    pub fold_smart: bool,
    /// Project status groups folded (codes; 보관 by default).
    pub fold_status: Vec<u8>,
    /// The selected group.
    #[serde(deserialize_with = "lenient_key")]
    pub selected: Option<NodeKey>,
    /// A selected smart group (code), shown instead of the selected group.
    pub smart_scope: Option<u8>,
    /// A selected user smart folder (M5), shown instead of the selected
    /// group.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mine_scope: Option<u64>,
    /// The user smart folder section folded.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub fold_mine: bool,
    /// Project view: expanded branches.
    #[serde(deserialize_with = "lenient_keys")]
    pub expanded: Vec<NodeKey>,
    pub unfiled_open: bool,
    #[serde(deserialize_with = "lenient_keys")]
    pub favorites: Vec<NodeKey>,
    /// Most recently selected groups first, at most `RECENT`.
    #[serde(deserialize_with = "lenient_keys")]
    pub recent: Vec<NodeKey>,
    /// The defaults the record was written with (`DEFAULTS`); a record
    /// without it is older and gets what changed since (`upgrade`).
    #[serde(default)]
    pub defaults: u8,
    #[serde(flatten)]
    pub other: Map,
}

/// Version of the view defaults. 1: 미분류 날짜별 on.
pub(super) const DEFAULTS: u8 = 1;

pub(super) const RECENT: usize = 10;
pub(super) const TARGETS: usize = 8;
pub(super) const PRESET_LIMIT: usize = 20;

impl Default for NavPrefs {
    fn default() -> Self {
        Self {
            last_tab: 0,
            last_memo: None,
            body_search: false,
            descendants: false,
            skip_archive: false,
            labels: false,
            both_unfiled: false,
            kanban: false,
            layout: 0,
            sort: 0,
            group_sort: 0,
            status: 0,
            period: 0,
            kind: 0,
            schedule: 0,
            starred: false,
            // Unfiled memos come grouped by creation date (today, this week…).
            dates: true,
            completed: false,
            wiki: false,
            details: false,
            show_empty: true,
            smart: true,
            search_scope: 0,
            // Sections that fill up by themselves start folded: the tree
            // keeps the room (one header row each).
            fold_favorites: false,
            fold_recent: true,
            fold_smart: true,
            fold_status: vec![ProjectStatus::Archived.code()],
            selected: None,
            smart_scope: None,
            mine_scope: None,
            fold_mine: false,
            expanded: Vec::new(),
            unfiled_open: true,
            favorites: Vec::new(),
            recent: Vec::new(),
            defaults: DEFAULTS,
            other: Map::new(),
        }
    }
}

impl NavPrefs {
    /// A record written with older defaults takes the ones changed since:
    /// 미분류 날짜별 became the default (its old default, off, was saved
    /// along with every other choice).
    pub(super) fn upgrade(&mut self) {
        if self.defaults < 1 {
            self.dates = true;
        }
        self.defaults = self.defaults.max(DEFAULTS);
    }

    /// The view without what navigation alone changes: the selection, the
    /// expanded branches, the recent groups and the folded sections.
    fn settled(&self) -> Self {
        let d = Self::default();
        Self {
            last_tab: 0,
            last_memo: None,
            selected: d.selected,
            smart_scope: d.smart_scope,
            mine_scope: d.mine_scope,
            fold_mine: d.fold_mine,
            expanded: d.expanded,
            unfiled_open: d.unfiled_open,
            recent: d.recent,
            fold_favorites: d.fold_favorites,
            fold_recent: d.fold_recent,
            fold_smart: d.fold_smart,
            fold_status: d.fold_status,
            ..self.clone()
        }
    }

    /// Codes in range; an unknown code is the default.
    pub(super) fn sanitized(&self) -> Self {
        let mut s = self.clone();
        let fit = |v: &mut u8, n: usize| {
            if *v as usize >= n {
                *v = 0;
            }
        };
        fit(&mut s.layout, LAYOUTS.len());
        fit(&mut s.sort, SORTS.len());
        fit(&mut s.group_sort, GROUP_SORTS.len());
        fit(&mut s.status, STATUS_FILTERS.len());
        fit(&mut s.period, PERIODS.len());
        fit(&mut s.kind, KINDS.len());
        fit(&mut s.schedule, SCHEDULES.len());
        fit(&mut s.search_scope, SEARCH_SCOPES.len());
        s.smart_scope = s.smart_scope.filter(|&c| Smart::from_code(c).is_some());
        s
    }

    /// Any of the period, kind, schedule, importance or status filters.
    pub(super) fn filtering(&self) -> bool {
        self.both_unfiled
            || self.period != 0
            || self.kind != 0
            || self.schedule != 0
            || self.starred
            || self.status != 0
    }

    /// Whether a memo passes the period, kind, schedule and importance
    /// filters. Which buckets show is the status filter's (`only`).
    pub(super) fn passes(&self, note: &Note, today: NaiveDate, open: bool) -> bool {
        let age = (today - note.created.date()).num_days();
        (match self.period {
            1 => age == 0,
            2 => (0..7).contains(&age),
            3 => (0..30).contains(&age),
            _ => true,
        }) && (match self.kind {
            1 => !open,
            2 => open,
            _ => true,
        }) && (match self.schedule {
            1 => note.date.is_some(),
            2 => note.date.is_none(),
            3 => overdue(note, today),
            _ => true,
        }) && (!self.starred || note.starred)
    }

    /// The one bucket a status filter lists (inline, without sections).
    pub(super) fn only(&self) -> Option<Bucket> {
        match self.status {
            1 => Some(Bucket::Active),
            2 => Some(Bucket::Completed),
            3 => Some(Bucket::Wiki),
            _ => None,
        }
    }

    pub(super) fn smart_scope(&self) -> Option<Smart> {
        self.smart_scope.and_then(Smart::from_code)
    }

    /// Memos in the chosen order; ties by ID.
    pub(super) fn sort_memos(&self, notes: &crate::model::Notes, ids: &mut [usize]) {
        match self.sort {
            1 => ids.sort_by_key(|&id| (notes[id].created, id)),
            2 => ids.sort_by_cached_key(|&id| (notes[id].title.to_lowercase(), id)),
            3 => ids.sort_by_key(|&id| {
                let n = &notes[id];
                (n.date.unwrap_or(NaiveDate::MAX), n.when(), id)
            }),
            _ => ids.sort_by(|&a, &b| notes[b].created.cmp(&notes[a].created).then(a.cmp(&b))),
        }
    }

    fn clean(&mut self, tab: usize, counts: Counts) {
        let keep = |key: &NodeKey| key.of_view(tab) && key.in_range(counts);
        let unique = |keys: &mut Vec<NodeKey>| {
            let mut seen = BTreeSet::new();
            keys.retain(|key| seen.insert(*key));
        };
        for keys in [&mut self.favorites, &mut self.recent, &mut self.expanded] {
            keys.retain(keep);
            unique(keys);
        }
        self.favorites.retain(|k| *k != NodeKey::Unfiled);
        self.recent.retain(|k| *k != NodeKey::Unfiled);
        self.recent.truncate(RECENT);
        self.expanded
            .retain(|k| matches!(k, NodeKey::Project(_) | NodeKey::ProjectFolder(_)));
        self.selected = self.selected.filter(keep);
    }
}

/// A short description of a group and its representative memo.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct GroupNote {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// A memo of the group shown first; ignored while it is not a member.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pinned: Option<usize>,
    #[serde(flatten)]
    pub other: Map,
}

impl GroupNote {
    pub(super) fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.pinned.is_none() && self.other.is_empty()
    }
}

/// A named set of filters, sorting and density chosen by the user.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Preset {
    pub name: String,
    /// The view it belongs to (`PROJECT_TAB` or `FOLDER_TAB`).
    pub view: usize,
    pub layout: u8,
    pub sort: u8,
    pub group_sort: u8,
    pub status: u8,
    pub period: u8,
    pub kind: u8,
    pub schedule: u8,
    pub starred: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub both_unfiled: bool,
    pub dates: bool,
    pub details: bool,
    /// A density preset (`style::PRESETS` index) applied with it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub density: Option<u8>,
    #[serde(flatten)]
    pub other: Map,
}

impl Default for Preset {
    fn default() -> Self {
        Self::capture(String::new(), FOLDER_TAB, &NavPrefs::default(), None)
    }
}

impl Preset {
    pub(super) fn capture(name: String, view: usize, nav: &NavPrefs, density: Option<u8>) -> Self {
        Self {
            name,
            view,
            layout: nav.layout,
            sort: nav.sort,
            group_sort: nav.group_sort,
            status: nav.status,
            period: nav.period,
            kind: nav.kind,
            schedule: nav.schedule,
            starred: nav.starred,
            both_unfiled: nav.both_unfiled,
            dates: nav.dates,
            details: nav.details,
            density,
            other: Map::new(),
        }
    }

    pub(super) fn apply(&self, nav: &mut NavPrefs) {
        nav.layout = self.layout;
        nav.sort = self.sort;
        nav.group_sort = self.group_sort;
        nav.status = self.status;
        nav.period = self.period;
        nav.kind = self.kind;
        nav.schedule = self.schedule;
        nav.starred = self.starred;
        nav.both_unfiled = self.both_unfiled;
        nav.dates = self.dates;
        nav.details = self.details;
    }
}

/// The built-in presets (SPEC 4): name, what it does, and the change.
pub(super) const BUILTIN: [(&str, &str); 5] = [
    ("업무 집중", "미완료 메모만 일정순으로"),
    ("메모 정리", "모든 상태를 오래된순, 미분류는 날짜별로"),
    ("프로젝트 점검", "세부 통계와 진행률 낮은 순, 메모는 일정순"),
    ("위키", "위키 메모만 이름순으로"),
    ("전체", "필터와 정렬을 처음 상태로"),
];

pub(super) fn apply_builtin(k: usize, nav: &mut NavPrefs) {
    let clear = |nav: &mut NavPrefs| {
        nav.status = 0;
        nav.period = 0;
        nav.kind = 0;
        nav.schedule = 0;
        nav.starred = false;
        nav.both_unfiled = false;
        nav.dates = NavPrefs::default().dates;
    };
    match k {
        0 => {
            clear(nav);
            nav.status = 1;
            nav.sort = 3;
        }
        1 => {
            clear(nav);
            nav.sort = 1;
            nav.dates = true;
        }
        2 => {
            clear(nav);
            nav.details = true;
            nav.group_sort = 3;
            nav.sort = 3;
        }
        3 => {
            clear(nav);
            nav.status = 3;
            nav.sort = 2;
        }
        _ => {
            clear(nav);
            nav.sort = 0;
            nav.group_sort = 0;
            nav.details = false;
        }
    }
}

/// Keys of the sections in the saved view record.
pub(super) const NAV_KEYS: [&str; 2] = ["project_nav", "folder_nav"];
const COMPLETED_PROJECTS: &str = "project_completed";
pub(super) const STATUSES: &str = "project_status";
pub(super) const GROUP_NOTES: &str = "group_notes";
pub(super) const PRESETS: &str = "view_presets";
pub(super) const RECENT_TARGETS: &str = "recent_targets";

/// All navigation sections of a workspace. `views` is indexed by catalog
/// tab (`PROJECT_TAB`, `FOLDER_TAB`).
#[derive(Default)]
pub(crate) struct NavStore {
    pub(super) views: [NavPrefs; 2],
    /// Project status codes by project ID (absent: 진행 중).
    pub(super) statuses: BTreeMap<usize, u8>,
    pub(super) completed_projects: BTreeMap<usize, chrono::NaiveDateTime>,
    pub(super) notes: BTreeMap<NodeKey, GroupNote>,
    pub(super) presets: Vec<Preset>,
    /// Recent move destinations, newest first (folders and projects).
    pub(super) targets: Vec<NodeKey>,
    /// Entries of the list sections this version could not read: written
    /// back as they are.
    raw_notes: Vec<serde_json::Value>,
    raw_presets: Vec<serde_json::Value>,
    /// Bumped by every change.
    pub(super) revision: u64,
}

fn take<T: DeserializeOwned>(extra: &mut Map, key: &str) -> Option<T> {
    let value = serde_json::from_value(extra.get(key)?.clone()).ok()?;
    extra.remove(key);
    Some(value)
}

/// A list section read entry by entry: the entries that read, and the raw
/// ones that do not. `None` (and the section left in `extra`) when it is not
/// a list at all.
fn take_list<T: DeserializeOwned>(
    extra: &mut Map,
    key: &str,
) -> Option<(Vec<T>, Vec<serde_json::Value>)> {
    let serde_json::Value::Array(items) = extra.get(key)? else {
        return None;
    };
    let mut good = Vec::new();
    let mut raw = Vec::new();
    for item in items {
        match serde_json::from_value(item.clone()) {
            Ok(value) => good.push(value),
            Err(_) => raw.push(item.clone()),
        }
    }
    extra.remove(key);
    Some((good, raw))
}

impl NavStore {
    pub(crate) fn is_default(&self) -> bool {
        self.views.iter().all(|v| *v == NavPrefs::default()) && self.rest_default()
    }

    /// Like `is_default`, leaving out what navigation alone changes.
    pub(crate) fn is_settled_default(&self) -> bool {
        self.views
            .iter()
            .all(|v| v.settled() == NavPrefs::default())
            && self.rest_default()
    }

    fn rest_default(&self) -> bool {
        self.statuses.is_empty()
            && self.notes.is_empty()
            && self.presets.is_empty()
            && self.targets.is_empty()
            && self.raw_notes.is_empty()
            && self.raw_presets.is_empty()
    }

    fn bump(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    /// Read the sections out of `extra`. Keys beyond the folder, project or
    /// project folder lists are dropped (a new group would otherwise inherit
    /// them); those of deleted folders stay for the recycle bin.
    pub(crate) fn read(extra: &mut Map, counts: Counts) -> Self {
        let mut store = Self::default();
        for (tab, key) in NAV_KEYS.iter().enumerate() {
            if let Some(mut view) = take::<NavPrefs>(extra, key) {
                view.clean(tab, counts);
                view.upgrade();
                store.views[tab] = view;
            }
        }
        if let Some(list) = take::<Vec<(usize, u8)>>(extra, STATUSES) {
            store.statuses = list
                .into_iter()
                .filter(|&(id, code)| id < counts.projects && code != 0)
                .collect();
        }
        if let Some(list) = take::<Vec<(usize, chrono::NaiveDateTime)>>(extra, COMPLETED_PROJECTS) {
            store.completed_projects = list
                .into_iter()
                .filter(|(p, _)| store.status(*p) == ProjectStatus::Done)
                .collect();
        }
        if let Some((notes, raw)) = take_list::<(NodeKey, GroupNote)>(extra, GROUP_NOTES) {
            store.notes = notes
                .into_iter()
                .filter(|(key, note)| {
                    *key != NodeKey::Unfiled && key.in_range(counts) && !note.is_empty()
                })
                .collect();
            store.raw_notes = raw;
        }
        if let Some((presets, raw)) = take_list::<Preset>(extra, PRESETS) {
            store.presets = presets
                .into_iter()
                .filter(|p| !p.name.trim().is_empty() && p.view <= FOLDER_TAB)
                .take(PRESET_LIMIT)
                .collect();
            store.raw_presets = raw;
        }
        if let Some(list) = take::<Vec<serde_json::Value>>(extra, RECENT_TARGETS) {
            let mut seen = BTreeSet::new();
            store.targets = list
                .into_iter()
                .filter_map(|v| serde_json::from_value::<NodeKey>(v).ok())
                .filter(|k| {
                    matches!(k, NodeKey::Folder(_) | NodeKey::Project(_)) && k.in_range(counts)
                })
                .filter(|k| seen.insert(*k))
                .take(TARGETS)
                .collect();
        }
        store
    }

    /// Write the sections that differ from the defaults into `map`.
    pub(crate) fn write(&self, map: &mut Map) {
        self.write_as(map, false);
    }

    /// `write` without what navigation alone changes (`NavPrefs::settled`):
    /// saving compares this, so clicking through groups does not rewrite
    /// the workspace by itself (M4.5 R04).
    pub(crate) fn write_settled(&self, map: &mut Map) {
        self.write_as(map, true);
    }

    fn write_as(&self, map: &mut Map, settled: bool) {
        for (tab, key) in NAV_KEYS.iter().enumerate() {
            let view = if settled {
                std::borrow::Cow::Owned(self.views[tab].settled())
            } else {
                std::borrow::Cow::Borrowed(&self.views[tab])
            };
            if *view != NavPrefs::default() {
                if let Ok(value) = serde_json::to_value(&*view) {
                    map.insert((*key).into(), value);
                }
            }
        }
        if !self.completed_projects.is_empty() {
            if let Ok(value) =
                serde_json::to_value(self.completed_projects.iter().collect::<Vec<_>>())
            {
                map.insert(COMPLETED_PROJECTS.into(), value);
            }
        }
        if !self.statuses.is_empty() {
            if let Ok(value) = serde_json::to_value(self.statuses.iter().collect::<Vec<_>>()) {
                map.insert(STATUSES.into(), value);
            }
        }
        if !self.notes.is_empty() || !self.raw_notes.is_empty() {
            let mut list: Vec<serde_json::Value> = self
                .notes
                .iter()
                .filter_map(|entry| serde_json::to_value(entry).ok())
                .collect();
            list.extend(self.raw_notes.iter().cloned());
            map.insert(GROUP_NOTES.into(), serde_json::Value::Array(list));
        }
        if !self.presets.is_empty() || !self.raw_presets.is_empty() {
            let mut list: Vec<serde_json::Value> = self
                .presets
                .iter()
                .filter_map(|p| serde_json::to_value(p).ok())
                .collect();
            list.extend(self.raw_presets.iter().cloned());
            map.insert(PRESETS.into(), serde_json::Value::Array(list));
        }
        if !self.targets.is_empty() {
            if let Ok(value) = serde_json::to_value(&self.targets) {
                map.insert(RECENT_TARGETS.into(), value);
            }
        }
    }

    pub(super) fn skip_work(&self, tab: usize, note: &Note) -> bool {
        self.views[tab].skip_archive
            && note
                .project
                .is_some_and(|p| self.status(p) == ProjectStatus::Archived)
    }

    pub(super) fn status(&self, project: usize) -> ProjectStatus {
        self.statuses
            .get(&project)
            .copied()
            .map_or_else(ProjectStatus::default, ProjectStatus::from_code)
    }

    /// Set a project's status; returns the previous one.
    pub(super) fn set_status(&mut self, project: usize, status: ProjectStatus) -> ProjectStatus {
        let old = self.status(project);
        if old != status {
            if status == ProjectStatus::Done {
                self.completed_projects
                    .insert(project, chrono::Local::now().naive_local());
            } else {
                self.completed_projects.remove(&project);
            }
        }
        if status == ProjectStatus::Active {
            self.statuses.remove(&project);
        } else {
            self.statuses.insert(project, status.code());
        }
        self.bump();
        old
    }

    pub(super) fn is_favorite(&self, tab: usize, key: NodeKey) -> bool {
        self.views[tab.min(1)].favorites.contains(&key)
    }

    /// Add or remove a favorite; returns whether it is one now.
    pub(super) fn toggle_favorite(&mut self, tab: usize, key: NodeKey) -> bool {
        if key == NodeKey::Unfiled || !key.of_view(tab) {
            return false;
        }
        let list = &mut self.views[tab.min(1)].favorites;
        let now = if let Some(at) = list.iter().position(|&k| k == key) {
            list.remove(at);
            false
        } else {
            list.push(key);
            true
        };
        self.bump();
        now
    }

    /// The group just selected goes first in the view's recent list.
    pub(super) fn touch_recent(&mut self, tab: usize, key: NodeKey) {
        if key == NodeKey::Unfiled || !key.of_view(tab) {
            return;
        }
        let list = &mut self.views[tab.min(1)].recent;
        if list.first() == Some(&key) {
            return;
        }
        list.retain(|&k| k != key);
        list.insert(0, key);
        list.truncate(RECENT);
        self.bump();
    }

    /// A move or project assignment went to `key`.
    pub(super) fn note_target(&mut self, key: NodeKey) {
        if !matches!(key, NodeKey::Folder(_) | NodeKey::Project(_)) {
            return;
        }
        if self.targets.first() == Some(&key) {
            return;
        }
        self.targets.retain(|&k| k != key);
        self.targets.insert(0, key);
        self.targets.truncate(TARGETS);
        self.bump();
    }

    pub(super) fn group_note(&self, key: NodeKey) -> Option<&GroupNote> {
        self.notes.get(&key)
    }

    pub(super) fn set_group_note(&mut self, key: NodeKey, note: GroupNote) {
        if note.is_empty() {
            self.notes.remove(&key);
        } else {
            self.notes.insert(key, note);
        }
        self.bump();
    }

    /// Representative memos that are no longer members are released.
    pub(super) fn release_pins(&mut self, stale: &[NodeKey]) {
        let mut changed = false;
        for key in stale {
            if let Some(note) = self.notes.get_mut(key) {
                if note.pinned.take().is_some() {
                    changed = true;
                }
                if note.is_empty() {
                    self.notes.remove(key);
                }
            }
        }
        if changed {
            self.bump();
        }
    }

    pub(super) fn add_preset(&mut self, preset: Preset) -> bool {
        if preset.name.trim().is_empty() || self.presets.len() >= PRESET_LIMIT {
            return false;
        }
        if let Some(same) = self
            .presets
            .iter_mut()
            .find(|p| p.view == preset.view && p.name == preset.name)
        {
            *same = preset;
        } else {
            self.presets.push(preset);
        }
        self.bump();
        true
    }

    pub(super) fn remove_preset(&mut self, at: usize) {
        if at < self.presets.len() {
            self.presets.remove(at);
            self.bump();
        }
    }

    /// Project `source` was merged into `target`: the target keeps what it
    /// has; what it lacks (status, description) comes from the source, and
    /// every key of the source now names the target.
    pub(super) fn merge_project(&mut self, source: usize, target: usize) {
        if source == target {
            return;
        }
        if let Some(code) = self.statuses.remove(&source) {
            if let std::collections::btree_map::Entry::Vacant(slot) = self.statuses.entry(target) {
                slot.insert(code);
                if let Some(time) = self.completed_projects.get(&source).copied() {
                    self.completed_projects.insert(target, time);
                }
            }
            self.completed_projects.remove(&source);
        }
        if let Some(note) = self.notes.remove(&NodeKey::Project(source)) {
            self.notes.entry(NodeKey::Project(target)).or_insert(note);
        }
        let swap = |k: &mut NodeKey| {
            if *k == NodeKey::Project(source) {
                *k = NodeKey::Project(target);
            }
        };
        for view in &mut self.views {
            for list in [&mut view.favorites, &mut view.recent, &mut view.expanded] {
                list.iter_mut().for_each(swap);
                let mut seen = BTreeSet::new();
                list.retain(|k| seen.insert(*k));
            }
            if let Some(selected) = view.selected.as_mut() {
                swap(selected);
            }
        }
        self.targets.iter_mut().for_each(swap);
        let mut seen = BTreeSet::new();
        self.targets.retain(|k| seen.insert(*k));
        self.bump();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts() -> Counts {
        Counts {
            folders: 3,
            projects: 2,
            project_folders: 1,
        }
    }

    fn note(created: NaiveDate) -> Note {
        let mut note = Note::new("메모", None, 0);
        note.created = created.and_hms_opt(9, 0, 0).unwrap();
        note
    }

    #[test]
    fn overdue_follows_schedules_and_deadlines_but_not_repeats() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
        let day = |d: i64| today + chrono::Duration::days(d);
        let mut n = note(day(-40));
        assert!(!overdue(&n, today), "no schedule");
        n.date = Some(day(-1));
        assert!(overdue(&n, today));
        n.date = Some(today);
        assert!(!overdue(&n, today), "today is not late");
        n.date = Some(day(-3));
        n.duration = 4;
        assert!(!overdue(&n, today), "a span ending today");
        n.duration = 3;
        assert!(overdue(&n, today), "a span that ended yesterday");
        n.deadline = true;
        n.duration = 3;
        assert_eq!(n.deadline_date(), Some(day(-1)));
        assert!(overdue(&n, today));
        n.done = true;
        assert!(!overdue(&n, today), "done");
        n.done = false;
        n.recurring = true;
        assert!(!overdue(&n, today), "repeating memos never end");
    }

    #[test]
    fn smart_groups_take_active_memos_and_wiki_comes_first() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
        let day = |d: i64| today + chrono::Duration::days(d);
        let mut n = note(today);
        n.starred = true;
        for (smart, expected) in [
            (Smart::Today, true),
            (Smart::Week, true),
            (Smart::Unscheduled, true),
            (Smart::Starred, true),
            (Smart::Stale, false),
            (Smart::Overdue, false),
            (Smart::DueToday, false),
            (Smart::Wiki, false),
            (Smart::Completed, false),
            (Smart::Stickers, false),
        ] {
            assert_eq!(
                smart.holds(&n, Bucket::Active, today, false),
                expected,
                "{smart:?}"
            );
        }
        assert!(Smart::Stickers.holds(&n, Bucket::Completed, today, true));
        assert!(!Smart::Today.holds(&n, Bucket::Completed, today, false));
        assert!(!Smart::Starred.holds(&n, Bucket::Wiki, today, false));
        assert!(Smart::Wiki.holds(&n, Bucket::Wiki, today, false));
        let old = note(day(-31));
        assert!(Smart::Stale.holds(&old, Bucket::Active, today, false));
        assert!(!Smart::Week.holds(&old, Bucket::Active, today, false));
        assert!(Smart::Week.holds(&note(day(-6)), Bucket::Active, today, false));
        assert!(!Smart::Week.holds(&note(day(-7)), Bucket::Active, today, false));
        for (period, days) in [(1, 1), (2, 7), (3, 30)] {
            let nav = NavPrefs {
                period,
                ..Default::default()
            };
            assert!(nav.passes(&note(day(1 - days)), today, false));
            assert!(!nav.passes(&note(day(-days)), today, false));
            assert!(!nav.passes(&note(day(1)), today, false));
        }
        let mut due = note(day(-2));
        due.date = Some(today);
        assert!(Smart::DueToday.holds(&due, Bucket::Active, today, false));
        for s in Smart::ALL {
            assert_eq!(Smart::from_code(s.code()), Some(s));
        }
    }

    #[test]
    fn filters_combine_and_sorting_breaks_ties_by_id() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
        let mut nav = NavPrefs::default();
        let mut n = note(today - chrono::Duration::days(10));
        assert!(nav.passes(&n, today, false) && !nav.filtering());
        nav.period = 2;
        assert!(!nav.passes(&n, today, false));
        nav.period = 3;
        assert!(nav.passes(&n, today, false));
        nav.kind = 2;
        assert!(!nav.passes(&n, today, false) && nav.passes(&n, today, true));
        nav.kind = 0;
        nav.schedule = 1;
        assert!(!nav.passes(&n, today, false));
        n.date = Some(today - chrono::Duration::days(1));
        assert!(nav.passes(&n, today, false));
        nav.schedule = 3;
        assert!(nav.passes(&n, today, false));
        nav.starred = true;
        assert!(!nav.passes(&n, today, false));
        n.starred = true;
        assert!(nav.passes(&n, today, false) && nav.filtering());

        let mut notes: crate::model::Notes = (0..4)
            .map(|id| {
                let mut n = note(today);
                n.title = ["다", "가", "나", "가"][id].into();
                n.date = [
                    Some(today),
                    None,
                    Some(today - chrono::Duration::days(1)),
                    None,
                ][id];
                n
            })
            .collect::<Vec<_>>()
            .into();
        notes[3].created -= chrono::Duration::days(1);
        let order = |sort: u8, notes: &crate::model::Notes| {
            let nav = NavPrefs {
                sort,
                ..Default::default()
            };
            let mut ids = vec![0, 1, 2, 3];
            nav.sort_memos(notes, &mut ids);
            ids
        };
        assert_eq!(order(0, &notes), [0, 1, 2, 3]);
        assert_eq!(order(1, &notes), [3, 0, 1, 2]);
        assert_eq!(order(2, &notes), [1, 3, 2, 0]);
        assert_eq!(order(3, &notes), [2, 0, 1, 3]);
    }

    #[test]
    fn project_done_time_survives_reopening_and_does_not_duplicate() {
        let mut store = NavStore::default();
        store.set_status(0, ProjectStatus::Done);
        let t = store.completed_projects[&0];
        let mut map = Map::new();
        store.write(&mut map);
        let mut store = NavStore::read(&mut map, counts());
        store.set_status(0, ProjectStatus::Done);
        assert_eq!(store.completed_projects[&0], t);
        store.set_status(0, ProjectStatus::Waiting);
        assert!(store.completed_projects.is_empty());
    }
    #[test]
    fn saved_sections_read_leniently_drop_stale_ids_and_keep_the_rest() {
        let mut extra: Map = serde_json::from_value(serde_json::json!({
            "folder_nav": {
                "layout": 1, "sort": 9, "favorites": [{"folder": 1}, {"folder": 7},
                {"project": 0}, {"folder": 1}, {"later": 3}],
                "recent": [{"folder": 2}], "selected": {"weird": true}, "added_later": 5
            },
            "project_nav": "broken",
            "project_status": [[0, 3], [1, 0], [9, 2]],
            "group_notes": [[{"folder": 0}, {"text": "설명", "pinned": 4}],
                            [{"folder": 50}, {"text": "범위 밖"}], "odd"],
            "view_presets": [{"name": "내 보기", "view": 1, "sort": 2}, {"name": ""}],
            "recent_targets": [{"folder": 2}, {"project": 1}, {"folder": 2}, {"unfiled": null}],
            "unknown": true
        }))
        .unwrap();
        let store = NavStore::read(&mut extra, counts());
        let folder = &store.views[FOLDER_TAB];
        assert_eq!(folder.layout, 1);
        assert_eq!(folder.sort, 9, "kept as saved");
        assert_eq!(folder.sanitized().sort, 0, "drawn as the default");
        assert_eq!(folder.favorites, [NodeKey::Folder(1)]);
        assert_eq!(folder.recent, [NodeKey::Folder(2)]);
        assert_eq!(folder.selected, None);
        assert_eq!(folder.other["added_later"], serde_json::json!(5));
        assert_eq!(store.views[PROJECT_TAB], NavPrefs::default());
        assert_eq!(store.status(0), ProjectStatus::Done);
        assert_eq!(store.status(1), ProjectStatus::Active);
        assert_eq!(store.statuses.len(), 1);
        assert_eq!(
            store.notes.keys().copied().collect::<Vec<_>>(),
            [NodeKey::Folder(0)]
        );
        assert_eq!(store.presets.len(), 1);
        assert_eq!(store.targets, [NodeKey::Folder(2), NodeKey::Project(1)]);
        // What did not read stays for writing back.
        assert_eq!(
            extra.keys().cloned().collect::<Vec<_>>(),
            ["project_nav", "unknown"]
        );
        let mut written = extra.clone();
        store.write(&mut written);
        assert_eq!(written["project_nav"], serde_json::json!("broken"));
        assert_eq!(written["folder_nav"]["added_later"], serde_json::json!(5));
        assert!(written["group_notes"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("odd")));
        let mut nothing = Map::new();
        NavStore::default().write(&mut nothing);
        assert!(nothing.is_empty(), "defaults are not written");
        assert!(NavStore::default().is_default());
    }

    #[test]
    fn favorites_recent_targets_and_merges_keep_one_entry_per_group() {
        let mut store = NavStore::default();
        assert!(store.toggle_favorite(FOLDER_TAB, NodeKey::Folder(1)));
        assert!(
            !store.toggle_favorite(FOLDER_TAB, NodeKey::Project(1)),
            "wrong view"
        );
        assert!(!store.toggle_favorite(FOLDER_TAB, NodeKey::Unfiled));
        assert!(store.is_favorite(FOLDER_TAB, NodeKey::Folder(1)));
        assert!(!store.toggle_favorite(FOLDER_TAB, NodeKey::Folder(1)));
        for id in 0..15 {
            store.touch_recent(FOLDER_TAB, NodeKey::Folder(id % 12));
        }
        let recent = &store.views[FOLDER_TAB].recent;
        assert_eq!(recent.len(), RECENT);
        assert_eq!(recent[0], NodeKey::Folder(2));
        assert_eq!(
            recent.iter().collect::<BTreeSet<_>>().len(),
            RECENT,
            "no duplicates"
        );
        store.note_target(NodeKey::Project(0));
        store.note_target(NodeKey::Folder(3));
        store.note_target(NodeKey::Project(0));
        store.note_target(NodeKey::ProjectFolder(0));
        assert_eq!(store.targets, [NodeKey::Project(0), NodeKey::Folder(3)]);

        store.toggle_favorite(PROJECT_TAB, NodeKey::Project(0));
        store.toggle_favorite(PROJECT_TAB, NodeKey::Project(1));
        store.set_status(0, ProjectStatus::Hold);
        store.views[PROJECT_TAB].selected = Some(NodeKey::Project(0));
        store.merge_project(0, 1);
        let project = &store.views[PROJECT_TAB];
        assert_eq!(project.favorites, [NodeKey::Project(1)]);
        assert_eq!(project.selected, Some(NodeKey::Project(1)));
        assert_eq!(store.status(1), ProjectStatus::Hold, "the target had none");
        assert_eq!(store.status(0), ProjectStatus::Active);
        store.set_status(2, ProjectStatus::Waiting);
        store.set_status(1, ProjectStatus::Done);
        store.merge_project(2, 1);
        assert_eq!(
            store.status(1),
            ProjectStatus::Done,
            "the target keeps its own"
        );
        assert_eq!(store.targets, [NodeKey::Project(1), NodeKey::Folder(3)]);
    }

    #[test]
    fn older_records_turn_dates_on_once_and_navigation_stays_out_of_the_settled_record() {
        // Written before `defaults`: 미분류 날짜별 comes on, the rest stays.
        let mut extra = Map::new();
        extra.insert(
            NAV_KEYS[FOLDER_TAB].into(),
            serde_json::json!({"dates": false, "sort": 2}),
        );
        let store = NavStore::read(&mut extra, counts());
        assert!(store.views[FOLDER_TAB].dates);
        assert_eq!(store.views[FOLDER_TAB].sort, 2);
        assert_eq!(store.views[FOLDER_TAB].defaults, DEFAULTS);
        // Turned off since: it stays off through a round trip.
        let mut extra = Map::new();
        extra.insert(
            NAV_KEYS[FOLDER_TAB].into(),
            serde_json::json!({"dates": false, "defaults": DEFAULTS}),
        );
        let mut store = NavStore::read(&mut extra, counts());
        assert!(!store.views[FOLDER_TAB].dates);
        let mut map = Map::new();
        store.write(&mut map);
        assert!(!NavStore::read(&mut map, counts()).views[FOLDER_TAB].dates);
        // Navigation alone is in the full record only.
        store.views[FOLDER_TAB].dates = true;
        store.views[FOLDER_TAB].selected = Some(NodeKey::Folder(1));
        store.touch_recent(FOLDER_TAB, NodeKey::Folder(1));
        store.views[FOLDER_TAB].fold_smart = false;
        store.views[PROJECT_TAB].expanded = vec![NodeKey::Project(0)];
        let (mut full, mut settled) = (Map::new(), Map::new());
        store.write(&mut full);
        store.write_settled(&mut settled);
        assert!(full.contains_key(NAV_KEYS[FOLDER_TAB]));
        assert!(full.contains_key(NAV_KEYS[PROJECT_TAB]));
        assert!(settled.is_empty(), "{settled:?}");
        assert!(store.is_settled_default() && !store.is_default());
        // A real choice is in both, without the navigation.
        store.views[FOLDER_TAB].sort = 1;
        let mut settled = Map::new();
        store.write_settled(&mut settled);
        let folder = &settled[NAV_KEYS[FOLDER_TAB]];
        assert_eq!(folder["sort"], 1);
        assert!(folder["selected"].is_null());
        assert_eq!(folder["recent"], serde_json::json!([]));
    }

    #[test]
    fn presets_carry_and_reset_the_filter_for_memos_filed_nowhere() {
        let mut nav = NavPrefs {
            both_unfiled: true,
            ..Default::default()
        };
        let kept = Preset::capture("정리".into(), FOLDER_TAB, &nav, None);
        let saved = serde_json::to_value(&kept).unwrap();
        for (k, (name, _)) in BUILTIN.iter().enumerate() {
            nav.both_unfiled = true;
            apply_builtin(k, &mut nav);
            assert!(!nav.both_unfiled, "{name}");
        }
        serde_json::from_value::<Preset>(saved)
            .unwrap()
            .apply(&mut nav);
        assert!(nav.both_unfiled);
        // One saved before it knew: off.
        let old = Preset::capture("전".into(), FOLDER_TAB, &NavPrefs::default(), None);
        let old = serde_json::to_value(&old).unwrap();
        assert!(old.get("both_unfiled").is_none(), "nothing more is saved");
        serde_json::from_value::<Preset>(old)
            .unwrap()
            .apply(&mut nav);
        assert!(!nav.both_unfiled);
    }
}
