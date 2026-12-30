//! Saved conditions of user smart folders and classification rules (M5):
//! typed, checked against the current folders and projects, and evaluated
//! over memos with the M4 meanings (buckets with wiki first, schedules,
//! overdue). A condition that cannot be decided for a memo — a locked memo's
//! attachments, a time never recorded — is unknown and never matches, also
//! under "하나 이상 충족". Reads memo fields only, never bodies of locked
//! memos, and changes nothing.
use super::index::{bucket, Bucket};
use super::visibility::Topology;
use super::*;
use serde::{Deserialize, Serialize};

/// At most this many conditions in one query.
pub(super) const MAX_CONDITIONS: usize = 8;
/// Title text: 1 to this many characters.
pub(super) const TITLE_MAX: usize = 80;
/// A day range of a schedule condition covers at most this many days.
pub(super) const SCHEDULE_SPAN: i64 = 366;

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Combine {
    /// 모두 충족.
    #[default]
    All,
    /// 하나 이상 충족.
    Any,
}

/// Memos by state (the M4 buckets: wiki first, then done).
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum StateMatch {
    Active,
    Completed,
    Wiki,
    /// Active and completed, without wiki memos.
    NotWiki,
}

impl StateMatch {
    pub(super) const ALL: [Self; 4] = [Self::Active, Self::Completed, Self::Wiki, Self::NotWiki];

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Active => "미완료(활성)",
            Self::Completed => "완료",
            Self::Wiki => "위키",
            Self::NotWiki => "미완료와 완료(위키 제외)",
        }
    }

    fn holds(self, state: Bucket) -> bool {
        match self {
            Self::Active => state == Bucket::Active,
            Self::Completed => state == Bucket::Completed,
            Self::Wiki => state == Bucket::Wiki,
            Self::NotWiki => state != Bucket::Wiki,
        }
    }
}

/// Local days. "Last N days" includes today (최근 7일 = today and the six
/// days before); weeks run Monday to Sunday; ranges include both ends.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum DateRange {
    Today,
    Last {
        days: u16,
    },
    ThisWeek,
    Between {
        from: NaiveDate,
        to: NaiveDate,
    },
    /// Never recorded (activity times only).
    Missing,
}

impl DateRange {
    /// The first and last day, for a day `today`.
    pub(super) fn days(self, today: NaiveDate) -> Option<(NaiveDate, NaiveDate)> {
        match self {
            Self::Today => Some((today, today)),
            Self::Last { days } => Some((
                today - chrono::Duration::days(i64::from(days.max(1)) - 1),
                today,
            )),
            Self::ThisWeek => {
                let monday = today
                    - chrono::Duration::days(i64::from(today.weekday().num_days_from_monday()));
                Some((monday, monday + chrono::Duration::days(6)))
            }
            Self::Between { from, to } => Some((from, to)),
            Self::Missing => None,
        }
    }

    pub(super) fn title(self) -> String {
        match self {
            Self::Today => "오늘".into(),
            Self::Last { days } => format!("최근 {days}일"),
            Self::ThisWeek => "이번 주".into(),
            Self::Between { from, to } => format!("{from} ~ {to}"),
            Self::Missing => "미기록".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum ScheduleMatch {
    /// A schedule that falls on today (repeats and spans included).
    Today,
    ThisWeek,
    /// Ended before today and not done (repeating memos never).
    Overdue,
    Dated,
    Undated,
    Between {
        from: NaiveDate,
        to: NaiveDate,
    },
}

impl ScheduleMatch {
    pub(super) fn title(self) -> String {
        match self {
            Self::Today => "오늘".into(),
            Self::ThisWeek => "이번 주".into(),
            Self::Overdue => "기한 초과".into(),
            Self::Dated => "예정일 있음".into(),
            Self::Undated => "일정 없음".into(),
            Self::Between { from, to } => format!("{from} ~ {to}"),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Attachment {
    Image,
    Table,
    Link,
}

impl Attachment {
    pub(super) const ALL: [Self; 3] = [Self::Image, Self::Table, Self::Link];

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Image => "이미지",
            Self::Table => "표",
            Self::Link => "링크",
        }
    }
}

/// One condition. Groups are named by typed IDs: general folders, projects
/// and project folders have separate numbers. `None` folder or project:
/// the memo has none.
#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(tag = "field", rename_all = "snake_case")]
pub(super) enum Condition {
    Project {
        project: Option<usize>,
    },
    Folder {
        folder: Option<usize>,
        #[serde(default)]
        below: bool,
    },
    ProjectFolder {
        folder: usize,
        #[serde(default)]
        below: bool,
    },
    State {
        state: StateMatch,
    },
    Wiki {
        wiki: bool,
    },
    Created {
        range: DateRange,
    },
    /// Recorded activity times (M5-4).
    Modified {
        range: DateRange,
    },
    Accessed {
        range: DateRange,
    },
    Classified {
        range: DateRange,
    },
    Schedule {
        schedule: ScheduleMatch,
    },
    Starred {
        starred: bool,
    },
    /// The memo has a window open (the M4 열린 스티커 meaning).
    Sticker {
        open: bool,
    },
    /// The title contains the text (letters compared without case).
    Title {
        text: String,
    },
    Attachment {
        kind: Attachment,
    },
}

/// The condition kinds as the editor offers them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Field {
    State,
    Wiki,
    Project,
    Folder,
    ProjectFolder,
    Created,
    Modified,
    Accessed,
    Classified,
    Schedule,
    Starred,
    Sticker,
    Title,
    Attachment,
}

impl Field {
    pub(super) const ALL: [Self; 14] = [
        Self::State,
        Self::Wiki,
        Self::Project,
        Self::Folder,
        Self::ProjectFolder,
        Self::Created,
        Self::Modified,
        Self::Accessed,
        Self::Classified,
        Self::Schedule,
        Self::Starred,
        Self::Sticker,
        Self::Title,
        Self::Attachment,
    ];

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::State => "메모 상태",
            Self::Wiki => "위키 여부",
            Self::Project => "프로젝트",
            Self::Folder => "일반 폴더",
            Self::ProjectFolder => "프로젝트 내부 폴더",
            Self::Created => "생성일",
            Self::Modified => "수정일",
            Self::Accessed => "접근일",
            Self::Classified => "분류 변경일",
            Self::Schedule => "일정",
            Self::Starred => "중요",
            Self::Sticker => "스티커",
            Self::Title => "제목",
            Self::Attachment => "첨부",
        }
    }

    /// Recorded activity times; offered once they are recorded (M5-4).
    pub(super) fn activity(self) -> bool {
        matches!(self, Self::Modified | Self::Accessed | Self::Classified)
    }

    /// A new condition of this kind.
    pub(super) fn condition(self) -> Condition {
        match self {
            Self::State => Condition::State {
                state: StateMatch::Active,
            },
            Self::Wiki => Condition::Wiki { wiki: true },
            Self::Project => Condition::Project { project: None },
            Self::Folder => Condition::Folder {
                folder: None,
                below: true,
            },
            Self::ProjectFolder => Condition::ProjectFolder {
                folder: usize::MAX,
                below: true,
            },
            Self::Created => Condition::Created {
                range: DateRange::Last { days: 7 },
            },
            Self::Modified => Condition::Modified {
                range: DateRange::Last { days: 7 },
            },
            Self::Accessed => Condition::Accessed {
                range: DateRange::Last { days: 7 },
            },
            Self::Classified => Condition::Classified {
                range: DateRange::Last { days: 7 },
            },
            Self::Schedule => Condition::Schedule {
                schedule: ScheduleMatch::ThisWeek,
            },
            Self::Starred => Condition::Starred { starred: true },
            Self::Sticker => Condition::Sticker { open: true },
            Self::Title => Condition::Title {
                text: String::new(),
            },
            Self::Attachment => Condition::Attachment {
                kind: Attachment::Image,
            },
        }
    }
}

impl Condition {
    pub(super) fn field(&self) -> Field {
        match self {
            Self::Project { .. } => Field::Project,
            Self::Folder { .. } => Field::Folder,
            Self::ProjectFolder { .. } => Field::ProjectFolder,
            Self::State { .. } => Field::State,
            Self::Wiki { .. } => Field::Wiki,
            Self::Created { .. } => Field::Created,
            Self::Modified { .. } => Field::Modified,
            Self::Accessed { .. } => Field::Accessed,
            Self::Classified { .. } => Field::Classified,
            Self::Schedule { .. } => Field::Schedule,
            Self::Starred { .. } => Field::Starred,
            Self::Sticker { .. } => Field::Sticker,
            Self::Title { .. } => Field::Title,
            Self::Attachment { .. } => Field::Attachment,
        }
    }
}

/// What a saved query asks for: one combination over 1 to 8 conditions.
/// The order of conditions is for display only.
#[derive(Clone, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct QueryDef {
    pub combine: Combine,
    pub conditions: Vec<Condition>,
}

/// Why a query cannot be used as it is.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Problem {
    /// No condition: it would list every memo.
    Empty,
    TooMany,
    /// Condition `n` names a folder, project or project folder that does
    /// not exist (deleted): 대상 없음, 조건 수정 필요.
    Missing(usize),
    /// Condition `n`'s title text is empty or too long.
    Text(usize),
    /// Condition `n`'s day range is reversed or too long.
    Range(usize),
    /// Condition `n` reads a time that is not recorded yet.
    Unavailable(usize),
}

impl Problem {
    /// The condition it is about.
    pub(super) fn condition(&self) -> Option<usize> {
        match *self {
            Self::Missing(n) | Self::Text(n) | Self::Range(n) | Self::Unavailable(n) => Some(n),
            Self::Empty | Self::TooMany => None,
        }
    }

    pub(super) fn message(&self) -> &'static str {
        match self {
            Self::Empty => "조건을 하나 이상 넣어야 해요 (조건이 없으면 모든 메모가 나와요)",
            Self::TooMany => "조건은 8개까지 넣을 수 있어요",
            Self::Missing(_) => "대상 없음 — 조건을 고쳐야 해요",
            Self::Text(_) => "제목 문구는 1~80자예요",
            Self::Range(_) => "기간이 잘못되었어요 (시작 ≤ 끝, 일정은 366일까지)",
            Self::Unavailable(_) => "이 시각은 아직 기록되지 않아요",
        }
    }
}

/// Whether a general folder is live.
fn live_folder(app: &App, f: usize) -> bool {
    app.catalog.folders.get(f).is_some_and(|x| !x.deleted)
}

/// Whether a project exists and is not deleted.
fn live_project(app: &App, p: usize) -> bool {
    p < app.data.projects.len() && !app.extra.deleted_projects.contains(&p)
}

fn live_project_folder(app: &App, f: usize) -> bool {
    app.catalog
        .project_folders
        .get(f)
        .is_some_and(|x| !x.deleted && live_project(app, x.project))
}

impl QueryDef {
    /// What keeps the query from being saved or used; empty when it can.
    /// `activity`: recorded times are available.
    pub(super) fn problems(&self, app: &App, activity: bool) -> Vec<Problem> {
        let mut out = Vec::new();
        if self.conditions.is_empty() {
            out.push(Problem::Empty);
        }
        if self.conditions.len() > MAX_CONDITIONS {
            out.push(Problem::TooMany);
        }
        for (n, c) in self.conditions.iter().enumerate() {
            let missing = match *c {
                Condition::Project { project } => project.is_some_and(|p| !live_project(app, p)),
                Condition::Folder { folder, .. } => folder.is_some_and(|f| !live_folder(app, f)),
                Condition::ProjectFolder { folder, .. } => !live_project_folder(app, folder),
                _ => false,
            };
            if missing {
                out.push(Problem::Missing(n));
            }
            match c {
                Condition::Title { text } => {
                    let len = text.trim().chars().count();
                    if len == 0 || len > TITLE_MAX {
                        out.push(Problem::Text(n));
                    }
                }
                Condition::Created { range }
                | Condition::Modified { range }
                | Condition::Accessed { range }
                | Condition::Classified { range } => {
                    let bad = match *range {
                        DateRange::Between { from, to } => from > to,
                        DateRange::Last { days } => days == 0,
                        DateRange::Missing => c.field() == Field::Created,
                        _ => false,
                    };
                    if bad {
                        out.push(Problem::Range(n));
                    }
                    if c.field().activity() && !activity {
                        out.push(Problem::Unavailable(n));
                    }
                }
                Condition::Schedule {
                    schedule: ScheduleMatch::Between { from, to },
                } if from > to || (*to - *from).num_days() >= SCHEDULE_SPAN => {
                    out.push(Problem::Range(n));
                }
                _ => {}
            }
        }
        out
    }

    /// Conditions that cannot all hold at once under 모두 충족 (the query
    /// is valid but lists nothing): said in the editor.
    pub(super) fn contradiction(&self) -> Option<&'static str> {
        if self.combine != Combine::All {
            return None;
        }
        let mut states = Vec::new();
        let mut wiki = None;
        for c in &self.conditions {
            match *c {
                Condition::State { state } => states.push(state),
                Condition::Wiki { wiki: w } => {
                    if wiki.is_some_and(|x| x != w) {
                        return Some("위키 여부 조건이 서로 반대라 결과가 없어요");
                    }
                    wiki = Some(w);
                }
                _ => {}
            }
        }
        let possible = [Bucket::Active, Bucket::Completed, Bucket::Wiki]
            .into_iter()
            .filter(|&b| states.iter().all(|s| s.holds(b)))
            .any(|b| wiki.is_none_or(|w| w == (b == Bucket::Wiki)));
        (!possible).then_some("메모 상태와 위키 여부 조건이 서로 맞지 않아 결과가 없어요")
    }

    /// What the result depends on besides the index (classification,
    /// creation, visibility), the day and the query itself.
    pub(super) fn reads(&self) -> Reads {
        let mut r = Reads::default();
        for c in &self.conditions {
            match c {
                Condition::Schedule { .. } | Condition::Starred { .. } => r.schedules = true,
                Condition::Sticker { .. } => r.open = true,
                Condition::Title { .. } => r.titles = true,
                Condition::Attachment { .. } => r.contents = true,
                Condition::Modified { .. }
                | Condition::Accessed { .. }
                | Condition::Classified { .. } => r.activity = true,
                _ => {}
            }
        }
        r
    }
}

/// Memo fields a query reads beyond the M4 index.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct Reads {
    pub schedules: bool,
    pub open: bool,
    pub titles: bool,
    pub contents: bool,
    pub activity: bool,
}

/// A memo against one condition.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Verdict {
    Yes,
    No,
    Unknown,
}

impl From<bool> for Verdict {
    fn from(b: bool) -> Self {
        if b {
            Self::Yes
        } else {
            Self::No
        }
    }
}

/// A query ready to test memos: folder subtrees and lowercase texts worked
/// out once.
pub(super) struct Compiled<'a> {
    app: &'a App,
    def: &'a QueryDef,
    today: NaiveDate,
    /// Memos with a window open, sorted.
    open: &'a [usize],
    /// By condition: the general or project folders it accepts (by ID).
    folders: Vec<Option<Vec<bool>>>,
    /// By condition: the lowercase title text.
    texts: Vec<Option<String>>,
}

impl<'a> Compiled<'a> {
    /// `None` when the query has problems (it lists nothing then).
    pub(super) fn new(
        app: &'a App,
        def: &'a QueryDef,
        today: NaiveDate,
        open: &'a [usize],
        activity: bool,
    ) -> Option<Self> {
        if !def.problems(app, activity).is_empty() {
            return None;
        }
        let topology = def
            .conditions
            .iter()
            .any(|c| matches!(c, Condition::Folder { below: true, .. }))
            .then(|| Topology::new(&app.catalog.folders));
        let folders = def
            .conditions
            .iter()
            .map(|c| match *c {
                Condition::Folder {
                    folder: Some(f),
                    below,
                } => {
                    let mut set = vec![false; app.catalog.folders.len()];
                    if let (true, Some(top)) = (below, topology.as_ref()) {
                        for d in top.subtree(f) {
                            set[d] = true;
                        }
                    }
                    set[f] = true;
                    Some(set)
                }
                Condition::ProjectFolder { folder, below } => {
                    let all = &app.catalog.project_folders;
                    let mut set = vec![false; all.len()];
                    set[folder] = true;
                    if below {
                        // Parents come before their children.
                        for (id, x) in all.iter().enumerate() {
                            if let Some(p) = x.parent.filter(|&p| p < id) {
                                if set[p] && all[p].project == x.project {
                                    set[id] = true;
                                }
                            }
                        }
                    }
                    Some(set)
                }
                _ => None,
            })
            .collect();
        let texts = def
            .conditions
            .iter()
            .map(|c| match c {
                Condition::Title { text } => Some(text.trim().to_lowercase()),
                _ => None,
            })
            .collect();
        Some(Self {
            app,
            def,
            today,
            open,
            folders,
            texts,
        })
    }

    fn verdict(&self, n: usize, id: usize) -> Verdict {
        let app = self.app;
        let note = &app.data.notes[id];
        let Some(state) = bucket(note) else {
            return Verdict::No;
        };
        match &self.def.conditions[n] {
            Condition::Project { project } => {
                let own = note.project.filter(|&p| p < app.data.projects.len());
                (own == *project).into()
            }
            Condition::Folder { folder, .. } => {
                let own = app
                    .catalog
                    .assignments
                    .get(&id)
                    .copied()
                    .filter(|&f| live_folder(app, f));
                match (folder, own, &self.folders[n]) {
                    (None, own, _) => own.is_none().into(),
                    (Some(_), Some(f), Some(set)) => set.get(f).copied().unwrap_or(false).into(),
                    _ => Verdict::No,
                }
            }
            Condition::ProjectFolder { .. } => {
                let place = app.project_note_location(id);
                match (
                    place.folder.filter(|_| place.project.is_some()),
                    &self.folders[n],
                ) {
                    (Some(f), Some(set)) => set.get(f).copied().unwrap_or(false).into(),
                    _ => Verdict::No,
                }
            }
            Condition::State { state: want } => want.holds(state).into(),
            Condition::Wiki { wiki } => ((state == Bucket::Wiki) == *wiki).into(),
            Condition::Created { range } => in_range(*range, Some(note.created), self.today),
            Condition::Modified { range } => {
                in_range(*range, activity_time(note, Activity::Modified), self.today)
            }
            Condition::Accessed { range } => {
                in_range(*range, activity_time(note, Activity::Accessed), self.today)
            }
            Condition::Classified { range } => in_range(
                *range,
                activity_time(note, Activity::Classified),
                self.today,
            ),
            Condition::Schedule { schedule } => schedule_holds(note, *schedule, self.today).into(),
            Condition::Starred { starred } => (note.starred == *starred).into(),
            Condition::Sticker { open } => (self.open.binary_search(&id).is_ok() == *open).into(),
            Condition::Title { .. } => {
                let text = self.texts[n].as_deref().unwrap_or_default();
                note.title.to_lowercase().contains(text).into()
            }
            Condition::Attachment { kind } => {
                // A locked memo's contents are protected: unknown.
                if note.locked {
                    return Verdict::Unknown;
                }
                match kind {
                    Attachment::Image => note.has_image || note.document.has_images(),
                    Attachment::Table => note.has_table || note.document.has_tables(),
                    Attachment::Link => note.has_link || note.body.contains("http"),
                }
                .into()
            }
        }
    }

    /// Whether the memo belongs: every condition holds (모두 충족) or one
    /// does (하나 이상 충족); unknown never holds.
    pub(super) fn matches(&self, id: usize) -> bool {
        let n = self.def.conditions.len();
        match self.def.combine {
            Combine::All => (0..n).all(|k| self.verdict(k, id) == Verdict::Yes),
            Combine::Any => (0..n).any(|k| self.verdict(k, id) == Verdict::Yes),
        }
    }
}

/// The recorded activity times of a memo (M5-4).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Activity {
    Modified,
    Accessed,
    Classified,
}

/// When a memo was last changed, opened or classified; `None` when that was
/// never recorded (M5-4).
pub(super) fn activity_time(note: &Note, which: Activity) -> Option<chrono::NaiveDateTime> {
    match which {
        Activity::Modified => note.content_modified_at,
        Activity::Accessed => note.last_accessed_at,
        Activity::Classified => note.membership_changed_at,
    }
}

/// A recorded time against a day range; a time never recorded matches only
/// `Missing` (otherwise unknown).
fn in_range(range: DateRange, at: Option<chrono::NaiveDateTime>, today: NaiveDate) -> Verdict {
    match (range, at) {
        (DateRange::Missing, at) => at.is_none().into(),
        (_, None) => Verdict::Unknown,
        (range, Some(at)) => range
            .days(today)
            .is_some_and(|(from, to)| (from..=to).contains(&at.date()))
            .into(),
    }
}

/// The M4 schedule meanings: a day the memo occurs on, overdue, dated.
fn schedule_holds(note: &Note, schedule: ScheduleMatch, today: NaiveDate) -> bool {
    let between = |from: NaiveDate, to: NaiveDate| {
        note.date.is_some()
            && from
                .iter_days()
                .take_while(|&d| d <= to)
                .take(SCHEDULE_SPAN as usize)
                .any(|d| note.occurs(d))
    };
    match schedule {
        ScheduleMatch::Today => note.date.is_some() && note.occurs(today),
        ScheduleMatch::ThisWeek => {
            let (from, to) = DateRange::ThisWeek.days(today).unwrap_or((today, today));
            between(from, to)
        }
        ScheduleMatch::Overdue => super::nav::overdue(note, today),
        ScheduleMatch::Dated => note.date.is_some(),
        ScheduleMatch::Undated => note.date.is_none(),
        ScheduleMatch::Between { from, to } => between(from, to),
    }
}

/// The memos of `candidates` the query lists, in their order. Nothing when
/// the query has problems.
pub(super) fn select(
    app: &App,
    def: &QueryDef,
    today: NaiveDate,
    open: &[usize],
    activity: bool,
    candidates: impl IntoIterator<Item = usize>,
) -> Option<Vec<usize>> {
    let compiled = Compiled::new(app, def, today, open, activity)?;
    Some(
        candidates
            .into_iter()
            .filter(|&id| compiled.matches(id))
            .collect(),
    )
}
