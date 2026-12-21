//! Quick classification suggestions (M5-3). Rules say "memos like this go
//! there"; they are worked out only when the user asks (the suggestion icon
//! of the unfiled memos), over the view's unfiled active memos, and fill
//! only the axes a memo has none of. Nothing moves until the user applies a
//! chosen set, checked again first and applied as one undoable command.
//! Making, changing or enabling a rule never moves a memo.
use super::index::{bucket, Bucket};
use super::projects::ProjectLocation;
use super::query::{self, Condition, Field, Problem, QueryDef};
use super::*;
use serde::{Deserialize, Serialize};

type Map = serde_json::Map<String, serde_json::Value>;

/// At most this many rules.
pub(super) const RULE_LIMIT: usize = 50;

/// Where a rule files memos: a general folder and/or a project (or one of
/// its folders). `None`: that axis is not touched.
#[derive(Clone, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Target {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<usize>,
    /// An inner folder of `project`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_folder: Option<usize>,
}

impl Target {
    pub(super) fn is_empty(&self) -> bool {
        self.folder.is_none() && self.project.is_none()
    }

    pub(super) fn place(&self) -> Option<ProjectLocation> {
        self.project.map(|p| ProjectLocation {
            project: Some(p),
            folder: self.project_folder,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum RunMode {
    #[default]
    Manual,
    Suggest,
    Confirm,
    Auto,
}

impl RunMode {
    const ALL: [Self; 4] = [Self::Manual, Self::Suggest, Self::Confirm, Self::Auto];
    fn label(self) -> &'static str {
        match self {
            Self::Manual => "수동",
            Self::Suggest => "추천 알림",
            Self::Confirm => "확인 후 적용",
            Self::Auto => "자동 적용",
        }
    }
}

/// A classification rule.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct RuleDef {
    pub mode: RunMode,
    pub id: u64,
    pub name: String,
    pub enabled: bool,
    pub query: QueryDef,
    pub target: Target,
    #[serde(flatten)]
    pub other: Map,
}

impl Default for RuleDef {
    fn default() -> Self {
        Self {
            id: 0,
            name: String::new(),
            enabled: true,
            mode: RunMode::Manual,
            query: QueryDef::default(),
            target: Target::default(),
            other: Map::new(),
        }
    }
}

/// Conditions a rule may use (the suggestion candidates are unfiled active
/// memos: schedules, states and recorded times stay out for now).
pub(super) fn rule_field(field: Field) -> bool {
    matches!(
        field,
        Field::Project
            | Field::Folder
            | Field::ProjectFolder
            | Field::Starred
            | Field::Attachment
            | Field::Title
            | Field::Created
    )
}

/// Why a rule cannot suggest.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum RuleProblem {
    Query(Problem),
    /// Condition `n` uses a field rules do not take.
    Field(usize),
    NoTarget,
    /// The folder target is gone or hidden.
    Folder,
    /// The project target (or its inner folder) is gone or hidden.
    Project,
}

impl RuleProblem {
    pub(super) fn message(&self) -> String {
        match self {
            Self::Query(p) => p.message().to_string(),
            Self::Field(_) => "규칙에는 쓸 수 없는 조건입니다".into(),
            Self::NoTarget => "분류할 곳(일반 폴더나 프로젝트)을 하나 이상 고르세요".into(),
            Self::Folder => "대상 일반 폴더가 없거나 숨겨졌습니다 — 규칙을 고쳐야 합니다".into(),
            Self::Project => {
                "대상 프로젝트(또는 그 폴더)가 없거나 숨겨졌습니다 — 규칙을 고쳐야 합니다".into()
            }
        }
    }
}

impl App {
    /// A general folder a rule may file into: live and not hidden.
    pub(super) fn revamp_rule_folder_ok(&self, f: usize) -> bool {
        self.catalog.folders.get(f).is_some_and(|x| !x.deleted)
            && self.catalog_hidden_mask().get(f) != Some(&true)
    }

    /// A project place a rule may file into: a live, shown project (and a
    /// folder of it).
    pub(super) fn revamp_rule_place_ok(&self, place: ProjectLocation) -> bool {
        place.project.is_some_and(|p| {
            !self.extra.hidden_projects.contains(&p) && !self.extra.deleted_projects.contains(&p)
        }) && self.valid_project_location(place)
    }

    pub(super) fn revamp_rule_problems(&self, rule: &RuleDef) -> Vec<RuleProblem> {
        let mut out: Vec<RuleProblem> = rule
            .query
            .problems(self, false)
            .into_iter()
            .map(RuleProblem::Query)
            .collect();
        for (n, c) in rule.query.conditions.iter().enumerate() {
            if !rule_field(c.field()) {
                out.push(RuleProblem::Field(n));
            }
        }
        if rule.target.is_empty() {
            out.push(RuleProblem::NoTarget);
        }
        if rule
            .target
            .folder
            .is_some_and(|f| !self.revamp_rule_folder_ok(f))
        {
            out.push(RuleProblem::Folder);
        }
        if rule
            .target
            .place()
            .is_some_and(|place| !self.revamp_rule_place_ok(place))
        {
            out.push(RuleProblem::Project);
        }
        out
    }
}

/// What a suggestion proposes on one axis: nothing, one target (with the
/// rules that ask for it), or targets in conflict (none chosen at first).
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Proposal<T> {
    None,
    One(T, Vec<u64>),
    Conflict(Vec<(T, Vec<u64>)>, Option<usize>),
}

impl<T: Clone + PartialEq> Proposal<T> {
    fn add(&mut self, target: T, rule: u64) {
        match self {
            Self::None => *self = Self::One(target, vec![rule]),
            Self::One(t, rules) if *t == target => {
                if !rules.contains(&rule) {
                    rules.push(rule);
                }
            }
            Self::One(t, rules) => {
                *self = Self::Conflict(vec![(t.clone(), rules.clone()), (target, vec![rule])], None)
            }
            Self::Conflict(list, _) => match list.iter_mut().find(|(t, _)| *t == target) {
                Some((_, rules)) => {
                    if !rules.contains(&rule) {
                        rules.push(rule);
                    }
                }
                None => list.push((target, vec![rule])),
            },
        }
    }

    /// The target to apply: the only one, or the one chosen in a conflict.
    pub(super) fn chosen(&self) -> Option<&T> {
        match self {
            Self::None => None,
            Self::One(t, _) => Some(t),
            Self::Conflict(list, choice) => choice.and_then(|k| list.get(k)).map(|(t, _)| t),
        }
    }

    pub(super) fn conflict(&self) -> bool {
        matches!(self, Self::Conflict(..))
    }

    /// Rules behind it (all of them, for its reason line).
    pub(super) fn rules(&self) -> Vec<u64> {
        match self {
            Self::None => Vec::new(),
            Self::One(_, rules) => rules.clone(),
            Self::Conflict(list, _) => list.iter().flat_map(|(_, r)| r.iter().copied()).collect(),
        }
    }
}

/// One memo's suggestion.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Suggestion {
    pub id: usize,
    /// Its places when worked out: general folder, project place.
    pub was: (Option<usize>, ProjectLocation),
    pub folder: Proposal<usize>,
    pub project: Proposal<ProjectLocation>,
    pub selected: bool,
}

impl Suggestion {
    /// Something to apply: every axis with a proposal has a target.
    pub(super) fn ready(&self) -> bool {
        let folder_ok = !matches!(self.folder, Proposal::Conflict(_, None));
        let project_ok = !matches!(self.project, Proposal::Conflict(_, None));
        folder_ok
            && project_ok
            && (self.folder.chosen().is_some() || self.project.chosen().is_some())
    }
}

/// Which unfiled memos a run looks at.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Range {
    /// Those the view shows now (its filters and search applied).
    Shown,
    All,
}

/// The suggestions on screen, with what they were worked out from.
pub(super) struct Preview {
    triggered: bool,
    pub tab: usize,
    pub range: Range,
    pub rows: Vec<Suggestion>,
    /// Unfiled active memos looked at, and those of the whole view.
    pub looked: usize,
    pub unfiled: usize,
    /// The rules as they were (revision of the M5 section).
    pub rules: u64,
    /// The view shows fewer unfiled memos than it has (filters, search).
    pub filtered: bool,
}

impl App {
    /// The view's unfiled active memos that may get suggestions: not
    /// locked, not in the bin. `shown`: only those the view lists now.
    pub(super) fn revamp_rule_candidates(&self, tab: usize, shown: bool) -> Vec<usize> {
        let listed: Option<HashSet<usize>> =
            shown.then(|| self.catalog.revamp.shown_order().iter().copied().collect());
        (0..self.data.notes.len())
            .filter(|&id| {
                self.revamp_rule_candidate(tab, id)
                    && listed.as_ref().is_none_or(|set| set.contains(&id))
            })
            .collect()
    }

    /// Whether one memo may get a suggestion in the view: unfiled there,
    /// active, not locked, not in the bin.
    fn revamp_rule_candidate(&self, tab: usize, id: usize) -> bool {
        let Some(n) = self.data.notes.get(id) else {
            return false;
        };
        bucket(n) == Some(Bucket::Active)
            && !n.locked
            && self.visible(id)
            && if tab == FOLDER_TAB {
                self.catalog
                    .assignments
                    .get(&id)
                    .is_none_or(|&f| self.catalog.folders.get(f).is_none_or(|x| x.deleted))
            } else {
                n.project.is_none_or(|p| p >= self.data.projects.len())
            }
    }

    /// The suggestion for one memo of the view when the rules have one ready
    /// to apply (the move dialog's first choice, M5.6). Nothing changes.
    pub(super) fn revamp_suggest_one(&self, tab: usize, id: usize) -> Option<Suggestion> {
        if !self.revamp_rule_candidate(tab, id) || !self.catalog.m5.rules.iter().any(|r| r.enabled)
        {
            return None;
        }
        self.revamp_suggest_rows(&[id])
            .into_iter()
            .find(|row| row.id == id && row.selected && row.ready())
    }

    /// Work out suggestions for the view (nothing changes).
    pub(super) fn revamp_suggest(&self, tab: usize, range: Range) -> Preview {
        let all = self.revamp_rule_candidates(tab, false);
        let candidates = match range {
            Range::All => all.clone(),
            Range::Shown => self.revamp_rule_candidates(tab, true),
        };
        let rows = self.revamp_suggest_rows(&candidates);
        Preview {
            triggered: false,
            tab,
            range,
            looked: candidates.len(),
            unfiled: all.len(),
            filtered: candidates.len() != all.len(),
            rows,
            rules: self.catalog.m5.rules_revision(),
        }
    }

    /// The enabled rules' suggestions for these candidates, by memo.
    fn revamp_suggest_rows(&self, candidates: &[usize]) -> Vec<Suggestion> {
        self.revamp_match_rules(candidates, false)
    }

    fn revamp_match_rules(&self, candidates: &[usize], automatic: bool) -> Vec<Suggestion> {
        let today = Local::now().date_naive();
        let open: Vec<usize> = self.studio.windows.keys().copied().collect();
        let mut rows: Vec<Suggestion> = Vec::new();
        let mut at: HashMap<usize, usize> = HashMap::new();
        for rule in self
            .catalog
            .m5
            .rules
            .iter()
            .filter(|r| r.enabled && (!automatic || r.mode != RunMode::Manual))
        {
            if !self.revamp_rule_problems(rule).is_empty() {
                continue;
            }
            let Some(compiled) = query::Compiled::new(self, &rule.query, today, &open, false)
            else {
                continue;
            };
            for &id in candidates {
                if !compiled.matches(id) {
                    continue;
                }
                let folder = self
                    .catalog
                    .assignments
                    .get(&id)
                    .copied()
                    .filter(|&f| self.catalog.folders.get(f).is_some_and(|x| !x.deleted));
                let place = self.project_note_location(id);
                let free_folder = folder.is_none() && rule.target.folder.is_some();
                let free_project = place.project.is_none() && rule.target.project.is_some();
                if !free_folder && !free_project {
                    continue;
                }
                let k = *at.entry(id).or_insert_with(|| {
                    rows.push(Suggestion {
                        id,
                        was: (folder, place),
                        folder: Proposal::None,
                        project: Proposal::None,
                        selected: false,
                    });
                    rows.len() - 1
                });
                if free_folder {
                    rows[k]
                        .folder
                        .add(rule.target.folder.unwrap_or_default(), rule.id);
                }
                if free_project {
                    if let Some(place) = rule.target.place() {
                        rows[k].project.add(place, rule.id);
                    }
                }
            }
        }
        for row in &mut rows {
            // A conflict is never decided by the rule order.
            row.selected = !row.folder.conflict() && !row.project.conflict();
        }
        rows.sort_by_key(|r| r.id);
        rows
    }

    /// Apply the chosen suggestions as one command, after checking every one
    /// again: the memo, its places, the targets and the rules must be as
    /// they were. Anything else refuses the whole set (nothing half done).
    /// Returns whether it was applied.
    pub(super) fn revamp_apply_suggestions(&mut self, preview: &Preview) -> bool {
        let chosen: Vec<&Suggestion> = preview.rows.iter().filter(|r| r.selected).collect();
        if chosen.is_empty() {
            return false;
        }
        let stale = preview.rules != self.catalog.m5.rules_revision()
            || chosen.iter().any(|row| {
                let Some(n) = self.data.notes.get(row.id) else {
                    return true;
                };
                let folder = self
                    .catalog
                    .assignments
                    .get(&row.id)
                    .copied()
                    .filter(|&f| self.catalog.folders.get(f).is_some_and(|x| !x.deleted));
                bucket(n) != Some(Bucket::Active)
                    || n.locked
                    || !self.visible(row.id)
                    || (folder, self.project_note_location(row.id)) != row.was
                    || !row.ready()
                    || row
                        .folder
                        .chosen()
                        .is_some_and(|&f| row.was.0.is_some() || !self.revamp_rule_folder_ok(f))
                    || row.project.chosen().is_some_and(|&place| {
                        row.was.1.project.is_some() || !self.revamp_rule_place_ok(place)
                    })
            });
        let ids: Vec<_> = chosen.iter().map(|r| r.id).collect();
        let stale = stale || {
            let fresh = self.revamp_match_rules(&ids, preview.triggered);
            let same = |row: &&Suggestion| {
                fresh
                    .binary_search_by_key(&row.id, |r| r.id)
                    .ok()
                    .is_some_and(|k| {
                        let r = &fresh[k];
                        let mut old = (*row).clone();
                        old.selected = r.selected;
                        if let Proposal::Conflict(_, v) = &mut old.folder {
                            *v = None;
                        }
                        if let Proposal::Conflict(_, v) = &mut old.project {
                            *v = None;
                        }
                        r == &old
                    })
            };
            !chosen.iter().all(same)
        };
        if stale {
            self.toast = "메모나 규칙이 바뀌어 추천을 다시 계산했습니다. 다시 확인하세요".into();
            return false;
        }
        let changes: Vec<Classify> = chosen
            .iter()
            .map(|row| Classify {
                id: row.id,
                folder: row.folder.chosen().map(|&f| (row.was.0, Some(f))),
                place: row.project.chosen().map(|&place| (row.was.1, place)),
            })
            .collect();
        let count = changes.len();
        let before = self.catalog.revamp.edits;
        self.catalog_apply_new(Edit::Classify(changes));
        if before == self.catalog.revamp.edits {
            return false;
        }
        self.revamp_retoast(format!(
            "메모 {count}개 분류 완료 · 메모 내용은 그대로 · Ctrl+Z로 되돌리기"
        ));
        true
    }

    /// Apply (or undo) a classification: both axes of every memo, all or
    /// nothing.
    pub(super) fn revamp_apply_classify(&mut self, changes: &[Classify], forward: bool) -> bool {
        let pick =
            |pair: (Option<usize>, Option<usize>)| if forward { pair } else { (pair.1, pair.0) };
        let pick_place = |pair: (ProjectLocation, ProjectLocation)| {
            if forward {
                pair
            } else {
                (pair.1, pair.0)
            }
        };
        let ok = !changes.is_empty()
            && changes.iter().all(|c| {
                self.catalog_actionable(c.id)
                    && c.folder.is_none_or(|pair| {
                        let (from, to) = pick(pair);
                        self.catalog.assignments.get(&c.id).copied() == from
                            && self.catalog_valid_folder(to)
                    })
                    && c.place.is_none_or(|pair| {
                        let (from, to) = pick_place(pair);
                        self.project_note_location(c.id) == from && self.valid_project_location(to)
                    })
            });
        if !ok {
            return false;
        }
        for c in changes {
            if let Some(pair) = c.folder {
                self.catalog.assign_notes(&[c.id], pick(pair).1);
            }
            if let Some(pair) = c.place {
                self.place_project_note(c.id, pick_place(pair).1);
            }
        }
        true
    }
}

/// One memo's change of a classification command.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Classify {
    pub id: usize,
    /// (before, after) of the general folder, when it changes.
    pub folder: Option<(Option<usize>, Option<usize>)>,
    /// (before, after) of the project place, when it changes.
    pub place: Option<(ProjectLocation, ProjectLocation)>,
}

// ── The dialogs: rules, one rule, and the suggestions ───────────────────

use super::smart::{Choices, Editor};
use crate::icons::{self, Icon};

/// What the classification dialogs show.
#[derive(Default)]
pub(super) struct RuleDialogs {
    pending: std::collections::BTreeSet<usize>,
    queued_rules: Option<(u64, u64)>,
    suggested: Vec<usize>,
    log: std::collections::VecDeque<String>,
    /// The rule list.
    pub manager: bool,
    /// A rule being made or changed.
    pub editor: Option<RuleEditor>,
    /// Suggestions waiting to be applied.
    pub preview: Option<Preview>,
}

impl RuleDialogs {
    pub(super) fn open(&self) -> bool {
        self.manager || self.editor.is_some() || self.preview.is_some()
    }
}

/// A rule being made or changed: its conditions in the shared editor, its
/// target, whether it is on.
pub(super) struct RuleEditor {
    mode: RunMode,
    pub id: Option<u64>,
    pub query: Editor,
    pub target: Target,
    pub enabled: bool,
}

impl RuleEditor {
    pub(super) fn new(rule: Option<&RuleDef>) -> Self {
        let def = super::m5::SmartDef {
            name: rule.map_or_else(|| "새 분류 규칙".into(), |r| r.name.clone()),
            query: rule.map_or_else(
                || QueryDef {
                    combine: query::Combine::All,
                    conditions: vec![Condition::Title {
                        text: String::new(),
                    }],
                },
                |r| r.query.clone(),
            ),
            ..Default::default()
        };
        let mut query = Editor::new(rule.map(|r| r.id), def);
        query.allowed = rule_field;
        query.examples = false;
        Self {
            id: rule.map(|r| r.id),
            query,
            target: rule.map(|r| r.target.clone()).unwrap_or_default(),
            mode: rule.map_or(RunMode::Manual, |r| r.mode),
            enabled: rule.is_none_or(|r| r.enabled),
        }
    }

    fn rule(&self) -> RuleDef {
        RuleDef {
            id: self.id.unwrap_or(0),
            name: super::m5::shorten_name(&self.query.draft.name),
            enabled: self.enabled,
            mode: self.mode,
            query: self.query.draft.query.clone(),
            target: self.target.clone(),
            other: Map::new(),
        }
    }
}

/// Examples of SPEC 3.2 (targets are chosen by the user).
pub(super) fn rule_examples() -> Vec<(&'static str, QueryDef)> {
    let title = |t: &str| QueryDef {
        combine: query::Combine::All,
        conditions: vec![Condition::Title { text: t.into() }],
    };
    vec![
        ("SEM 정리 — 제목에 SEM", title("SEM")),
        ("회의 — 제목에 회의", title("회의")),
        (
            "평가 — 제목에 평가, 중요",
            QueryDef {
                combine: query::Combine::All,
                conditions: vec![
                    Condition::Title {
                        text: "평가".into(),
                    },
                    Condition::Starred { starred: true },
                ],
            },
        ),
    ]
}

impl App {
    /// The suggestion icon: rules first when there are none.
    pub(super) fn revamp_open_suggestions(&mut self) {
        let tab = self.revamp_tab();
        if !self.catalog.m5.rules.iter().any(|r| r.enabled) {
            self.catalog.revamp.rules.manager = true;
            self.toast = "분류 규칙이 아직 없습니다. 규칙을 만든 뒤 추천을 받을 수 있습니다".into();
            return;
        }
        let range = if self.revamp_rule_candidates(tab, true).len()
            != self.revamp_rule_candidates(tab, false).len()
        {
            Range::Shown
        } else {
            Range::All
        };
        self.catalog.revamp.rules.preview = Some(self.revamp_suggest(tab, range));
    }

    /// Save a rule (checked once more).
    fn revamp_save_rule(&mut self, editor: &RuleEditor) -> bool {
        let mut rule = editor.rule();
        if let Some(previous) = self.catalog.m5.rule(rule.id) {
            rule.other.clone_from(&previous.other);
        }
        if rule.name.is_empty() || !self.revamp_rule_problems(&rule).is_empty() {
            self.toast = "규칙을 저장하지 못했습니다: 조건과 분류할 곳을 확인하세요".into();
            return false;
        }
        let saved = match editor.id {
            Some(_) => self.catalog.m5.update_rule(rule),
            None => self.catalog.m5.add_rule(rule).is_some(),
        };
        if saved {
            self.toast = "분류 규칙과 실행 방식을 저장했습니다".into();
            self.saving.request();
        } else {
            self.toast = format!("분류 규칙은 {RULE_LIMIT}개까지 만들 수 있습니다");
        }
        saved
    }

    /// A rule's line: "제목 ‘회의’ 포함 → 폴더 회의록".
    fn revamp_rule_line(&self, rule: &RuleDef) -> String {
        let mut to = Vec::new();
        if let Some(f) = rule.target.folder {
            to.push(format!(
                "폴더 {}",
                self.catalog
                    .folders
                    .get(f)
                    .map_or("?", |x| x.title.as_str())
            ));
        }
        if let Some(place) = rule.target.place() {
            to.push(format!("프로젝트 {}", self.revamp_place_name(place)));
        }
        format!(
            "{} → {}",
            self.revamp_query_summary(&rule.query),
            to.join(", ")
        )
    }

    fn revamp_place_name(&self, place: ProjectLocation) -> String {
        let project = place
            .project
            .and_then(|p| self.data.projects.get(p))
            .cloned()
            .unwrap_or_else(|| "없음".into());
        match place
            .folder
            .and_then(|f| self.catalog.project_folders.get(f))
        {
            Some(f) => format!("{project} › {}", f.title),
            None => project,
        }
    }

    /// The rule list, a rule's editor and the suggestions.
    /// Record content changes only. A move or its undo does not enqueue a second run.
    pub(super) fn revamp_queue_rule_check(&mut self, id: usize) {
        if self
            .catalog
            .m5
            .rules
            .iter()
            .any(|r| r.enabled && r.mode != RunMode::Manual)
        {
            let rules = &mut self.catalog.revamp.rules;
            let rev = self.catalog.m5.revision;
            if rules.queued_rules.is_none_or(|(at, _)| at != rev) {
                let hash = self.catalog.m5.rules_revision();
                if rules
                    .queued_rules
                    .is_some_and(|(_, previous)| previous != hash)
                {
                    rules.pending.clear();
                }
                rules.queued_rules = Some((rev, hash));
            }
            rules.pending.insert(id);
        }
    }

    fn triggered_preview(&self, rows: Vec<Suggestion>) -> Preview {
        Preview {
            triggered: true,
            tab: self.revamp_tab(),
            range: Range::All,
            looked: rows.len(),
            unfiled: rows.len(),
            rows,
            rules: self.catalog.m5.rules_revision(),
            filtered: false,
        }
    }

    fn triggered_rows(&self, ids: &[usize]) -> Vec<Suggestion> {
        let ids: Vec<_> = ids
            .iter()
            .copied()
            .filter(|&id| {
                (self.revamp_rule_candidate(FOLDER_TAB, id)
                    || self.revamp_rule_candidate(PROJECT_TAB, id))
                    && self
                        .catalog
                        .assignments
                        .get(&id)
                        .is_none_or(|&f| self.revamp_rule_folder_ok(f))
            })
            .collect();
        self.revamp_match_rules(&ids, true)
    }

    fn revamp_run_changed_rules(&mut self) {
        if self.catalog.revamp.rules.pending.is_empty()
            || self.catalog_modal_open()
            || self.catalog.dragging.is_some()
            || self.catalog.selection.active
            || self.catalog.m5.read_only()
        {
            return;
        }
        let pending = std::mem::take(&mut self.catalog.revamp.rules.pending);
        if self
            .catalog
            .revamp
            .rules
            .queued_rules
            .take()
            .is_none_or(|(_, hash)| hash != self.catalog.m5.rules_revision())
        {
            return;
        }
        let ids: Vec<_> = pending.into_iter().collect();
        let rows = self.triggered_rows(&ids);
        let (mut auto, mut confirm) = (Vec::new(), Vec::new());
        for row in rows {
            let modes: Vec<_> = row
                .folder
                .rules()
                .into_iter()
                .chain(row.project.rules())
                .filter_map(|id| self.catalog.m5.rule(id).map(|r| r.mode))
                .collect();
            if row.ready() && !modes.is_empty() && modes.iter().all(|m| *m == RunMode::Auto) {
                auto.push(row);
            } else if modes.contains(&RunMode::Confirm) || modes.contains(&RunMode::Auto) {
                confirm.push(row);
            } else {
                let list = &mut self.catalog.revamp.rules.suggested;
                if !list.contains(&row.id) {
                    list.push(row.id);
                }
            }
        }
        if !auto.is_empty() {
            let preview = self.triggered_preview(auto);
            if self.revamp_apply_suggestions(&preview) {
                for row in &preview.rows {
                    let reasons = row
                        .folder
                        .rules()
                        .into_iter()
                        .chain(row.project.rules())
                        .filter_map(|id| self.catalog.m5.rule(id).map(|r| r.name.as_str()))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let log = &mut self.catalog.revamp.rules.log;
                    log.push_front(format!(
                        "{} · 메모 #{} · {}",
                        Local::now().format("%H:%M:%S"),
                        row.id + 1,
                        reasons
                    ));
                    log.truncate(50);
                }
                self.revamp_retoast(format!(
                    "규칙으로 메모 {}개 자동 분류 · Ctrl+Z로 되돌리기",
                    preview.rows.len()
                ));
            }
        }
        if !confirm.is_empty() {
            self.catalog.revamp.rules.preview = Some(self.triggered_preview(confirm));
        }
    }

    pub(super) fn revamp_automation_bar(&mut self, ui: &mut egui::Ui) {
        self.revamp_run_changed_rules();
        let n = self.catalog.revamp.rules.suggested.len();
        if n == 0 {
            return;
        }
        ui.horizontal(|ui| {
            if ui.small_button(format!("분류 추천 {n}건 검토")).clicked() {
                let ids = std::mem::take(&mut self.catalog.revamp.rules.suggested);
                self.catalog.revamp.rules.preview =
                    Some(self.triggered_preview(self.triggered_rows(&ids)));
            }
            if ui.small_button("무시").clicked() {
                self.catalog.revamp.rules.suggested.clear();
            }
        });
    }

    pub(super) fn revamp_rule_dialogs(&mut self, ctx: &egui::Context) {
        self.revamp_rule_manager(ctx);
        self.revamp_rule_editor(ctx);
        self.revamp_rule_preview(ctx);
    }

    fn revamp_rule_manager(&mut self, ctx: &egui::Context) {
        if !self.catalog.revamp.rules.manager {
            return;
        }
        let mut open = true;
        let mut act: Option<(usize, u8)> = None;
        let mut new = false;
        let mut close = false;
        let lines: Vec<(u64, String, bool, String, bool)> = self
            .catalog
            .m5
            .rules
            .iter()
            .map(|r| {
                (
                    r.id,
                    r.name.clone(),
                    r.enabled,
                    format!("[{}] {}", r.mode.label(), self.revamp_rule_line(r)),
                    self.revamp_rule_problems(r).is_empty(),
                )
            })
            .collect();
        let read_only = self.catalog.m5.read_only();
        ui::dialog(
            ctx,
            "catalog_rules",
            "분류 규칙",
            [560., 420.],
            true,
            &mut open,
            |ui| {
                if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                    close = true;
                }
                ui::hint(
                ui,
                "기본은 수동입니다. 자동 실행은 변경 내용이 저장된 뒤 프로젝트·폴더 보기에서 처리합니다.",
            );
                if !self.catalog.revamp.rules.log.is_empty() {
                    ui.collapsing("이번 세션 자동 분류 기록 (최근 50건)", |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("catalog_rule_log")
                            .max_height(100.)
                            .show(ui, |ui| {
                                for line in &self.catalog.revamp.rules.log {
                                    ui.label(line);
                                }
                            });
                    });
                }
                ui.add_space(4.);
                egui::ScrollArea::vertical()
                    .max_height(280.)
                    .show(ui, |ui| {
                        if lines.is_empty() {
                            ui::hint(ui, "아직 규칙이 없습니다");
                        }
                        for (k, (_, name, enabled, line, ok)) in lines.iter().enumerate() {
                            ui.push_id(("rule", k), |ui| {
                                ui.horizontal(|ui| {
                                    let mut on = *enabled;
                                    if ui
                                        .add_enabled(!read_only, egui::Checkbox::new(&mut on, ""))
                                        .on_hover_text("켜진 규칙만 추천에 씁니다")
                                        .changed()
                                    {
                                        act = Some((k, 0));
                                    }
                                    let label = ui.label(RichText::new(name).strong());
                                    label.on_hover_text(line.as_str());
                                    if !ok {
                                        ui.colored_label(ui.visuals().error_fg_color, "고쳐야 함");
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.add_enabled_ui(!read_only, |ui| {
                                                for (code, icon, tip) in [
                                                    (5, Icon::Trash, "삭제"),
                                                    (4, Icon::ChevronDown, "아래로"),
                                                    (3, Icon::ChevronUp, "위로"),
                                                    (2, Icon::Copy, "복제"),
                                                    (1, Icon::Edit, "편집"),
                                                ] {
                                                    if icons::icon_button(ui, icon, tip).clicked() {
                                                        act = Some((k, code));
                                                    }
                                                }
                                            });
                                        },
                                    );
                                });
                                ui::hint(ui, line.as_str());
                            });
                        }
                    });
                ui.add_space(6.);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icons::icon_button(ui, Icon::Close, "닫기").clicked() {
                        close = true;
                    }
                    if ui
                        .add_enabled_ui(!read_only && lines.len() < RULE_LIMIT, |ui| {
                            icons::icon_button(ui, Icon::Plus, "새 규칙")
                        })
                        .inner
                        .clicked()
                    {
                        new = true;
                    }
                });
            },
        );
        if let Some((k, code)) = act {
            let id = lines[k].0;
            let store = &mut self.catalog.m5;
            match code {
                0 => store.toggle_rule(id),
                1 => {
                    let rule = store.rule(id).cloned();
                    self.catalog.revamp.rules.editor = Some(RuleEditor::new(rule.as_ref()));
                }
                2 => {
                    store.duplicate_rule(id);
                }
                3 | 4 => store.move_rule(id, code == 3),
                _ => {
                    store.remove_rule(id);
                    self.toast = "규칙을 지웠습니다 · 메모는 그대로입니다".into();
                }
            }
            self.saving.request();
        }
        if new {
            self.catalog.revamp.rules.editor = Some(RuleEditor::new(None));
        }
        if close || !open {
            self.catalog.revamp.rules.manager = false;
        }
    }

    fn revamp_rule_editor(&mut self, ctx: &egui::Context) {
        let Some(mut editor) = self.catalog.revamp.rules.editor.take() else {
            return;
        };
        let choices = Choices::of(self);
        let now = ctx.input(|i| i.time);
        let problems = self.revamp_rule_problems(&editor.rule());
        let hidden = self.catalog_hidden_mask();
        let mut open = true;
        let mut done = None;
        ui::dialog(
            ctx,
            "catalog_rule_editor",
            if editor.id.is_some() {
                "분류 규칙 편집"
            } else {
                "새 분류 규칙"
            },
            [600., 520.],
            true,
            &mut open,
            |ui| {
                if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                    done = Some(false);
                }
                ui.horizontal(|ui| {
                    ui.label("이름");
                    ui.add(
                        egui::TextEdit::singleline(&mut editor.query.draft.name)
                            .char_limit(super::m5::NAME_MAX)
                            .desired_width(300.),
                    );
                    ui.checkbox(&mut editor.enabled, "켜기");
                });
                ui.horizontal(|ui| {
                    ui.label("실행");
                    for mode in RunMode::ALL {
                        ui.radio_value(&mut editor.mode, mode, mode.label());
                    }
                });
                if editor.mode != RunMode::Manual {
                    ui::hint(ui,"새로 작성하거나 내용을 고친 미완료 메모의 빈 소속만 채웁니다. 충돌하면 확인이 필요합니다.");
                    if editor.mode == RunMode::Auto {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            "자동 적용 시 확인 없이 이동합니다. Ctrl+Z로 되돌릴 수 있습니다.",
                        );
                    }
                }
                ui.horizontal(|ui| {
                    ui.label("결합");
                    let q = &mut editor.query.draft.query;
                    ui.radio_value(&mut q.combine, query::Combine::All, "모두 충족 (AND)");
                    ui.radio_value(&mut q.combine, query::Combine::Any, "하나 이상 충족 (OR)");
                });
                if editor.query.conditions_ui(ui, &choices, false) {
                    editor.query.touch(now);
                }
                ui.menu_button("예시에서 가져오기", |ui| {
                    for (name, q) in rule_examples() {
                        if ui.button(name).clicked() {
                            editor.query.set_query(q, now);
                            ui.close_menu();
                        }
                    }
                });
                ui.separator();
                ui.label(RichText::new("분류할 곳 — 비어 있는 쪽만 채웁니다").strong());
                ui.horizontal(|ui| {
                    ui.label("일반 폴더");
                    let text = editor
                        .target
                        .folder
                        .map_or_else(|| "바꾸지 않음".to_string(), |f| choices.folder(f));
                    egui::ComboBox::from_id_salt("rule_folder")
                        .width(260.)
                        .selected_text(text)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut editor.target.folder, None, "바꾸지 않음");
                            for (f, name) in &choices.folders {
                                if hidden.get(*f) == Some(&true) {
                                    continue;
                                }
                                ui.selectable_value(&mut editor.target.folder, Some(*f), name);
                            }
                        });
                });
                ui.horizontal(|ui| {
                    ui.label("프로젝트");
                    let before = editor.target.project;
                    let text = editor
                        .target
                        .project
                        .map_or_else(|| "바꾸지 않음".to_string(), |p| choices.project(p));
                    egui::ComboBox::from_id_salt("rule_project")
                        .width(200.)
                        .selected_text(text)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut editor.target.project, None, "바꾸지 않음");
                            for (p, name) in &choices.projects {
                                ui.selectable_value(&mut editor.target.project, Some(*p), name);
                            }
                        });
                    if editor.target.project != before {
                        editor.target.project_folder = None;
                    }
                    if let Some(p) = editor.target.project {
                        let text = editor.target.project_folder.map_or_else(
                            || "프로젝트 루트".to_string(),
                            |f| choices.project_folder(f),
                        );
                        egui::ComboBox::from_id_salt("rule_project_folder")
                            .width(200.)
                            .selected_text(text)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut editor.target.project_folder,
                                    None,
                                    "프로젝트 루트",
                                );
                                for (f, name) in &choices.project_folders {
                                    if self.catalog.project_folders[*f].project == p {
                                        ui.selectable_value(
                                            &mut editor.target.project_folder,
                                            Some(*f),
                                            name,
                                        );
                                    }
                                }
                            });
                    }
                });
                for p in problems
                    .iter()
                    .filter(|p| !matches!(p, RuleProblem::Query(_)))
                {
                    ui.colored_label(ui.visuals().error_fg_color, p.message());
                }
                ui.add_space(8.);
                let ok = problems.is_empty() && !editor.query.draft.name.trim().is_empty();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled_ui(ok, |ui| {
                            icons::icon_button(
                                ui,
                                Icon::Check,
                                "적용 — 규칙만 저장합니다 (메모는 옮기지 않음)",
                            )
                        })
                        .inner
                        .on_disabled_hover_text("이름, 조건과 분류할 곳을 확인하세요")
                        .clicked()
                    {
                        done = Some(true);
                    }
                    if icons::icon_button(ui, Icon::Close, "취소 — 저장하지 않고 닫습니다")
                        .clicked()
                    {
                        done = Some(false);
                    }
                });
            },
        );
        match done {
            Some(true) => {
                // A refused save keeps the editor open with what was typed.
                if !self.revamp_save_rule(&editor) {
                    self.catalog.revamp.rules.editor = Some(editor);
                }
            }
            Some(false) => {}
            None if open => self.catalog.revamp.rules.editor = Some(editor),
            None => {}
        }
    }

    fn revamp_rule_preview(&mut self, ctx: &egui::Context) {
        let Some(mut preview) = self.catalog.revamp.rules.preview.take() else {
            return;
        };
        let names: HashMap<u64, String> = self
            .catalog
            .m5
            .rules
            .iter()
            .map(|r| (r.id, r.name.clone()))
            .collect();
        let folder_name = |f: usize| {
            self.catalog
                .folders
                .get(f)
                .map_or_else(|| "?".to_string(), |x| x.title.clone())
        };
        let rows: Vec<(String, String)> = preview
            .rows
            .iter()
            .map(|r| {
                let title = &self.data.notes[r.id].title;
                let title = if title.trim().is_empty() {
                    "제목 없음".to_string()
                } else {
                    title.clone()
                };
                let was = format!(
                    "원래: 폴더 {} · 프로젝트 {}",
                    r.was.0.map_or_else(|| "없음".to_string(), folder_name),
                    if r.was.1.project.is_some() {
                        self.revamp_place_name(r.was.1)
                    } else {
                        "없음".into()
                    }
                );
                (title, was)
            })
            .collect();
        let place_name = |p: ProjectLocation| self.revamp_place_name(p);
        let mut open = true;
        let mut done = None;
        let mut range = preview.range;
        ui::dialog(
            ctx,
            "catalog_suggestions",
            "분류 추천",
            [640., 520.],
            true,
            &mut open,
            |ui| {
                if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                    done = Some(false);
                }
                ui.label(
                    RichText::new(format!(
                        "분류 추천 {}개 / 미분류 {}개",
                        preview.rows.len(),
                        preview.looked
                    ))
                    .strong(),
                );
                if preview.filtered
                    || preview.range == Range::All && preview.looked != preview.unfiled
                {
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut range, Range::Shown, "현재 표시된 메모만");
                        ui.radio_value(
                            &mut range,
                            Range::All,
                            format!("전체 미분류 {}개", preview.unfiled),
                        );
                    });
                }
                egui::ScrollArea::vertical()
                    .max_height(320.)
                    .show(ui, |ui| {
                        if preview.rows.is_empty() {
                            ui::hint(ui, "규칙에 맞는 미분류 메모가 없습니다");
                        }
                        for (k, row) in preview.rows.iter_mut().enumerate() {
                            ui.push_id(("suggestion", k), |ui| {
                                ui.horizontal(|ui| {
                                    let ready = row.ready();
                                    ui.add_enabled_ui(ready, |ui| {
                                        ui.checkbox(&mut row.selected, "");
                                    });
                                    if !ready {
                                        row.selected = false;
                                    }
                                    let title = shorten(&rows[k].0, 36);
                                    ui.label(RichText::new(title).strong())
                                        .on_hover_text(rows[k].0.as_str());
                                });
                                ui::hint(ui, rows[k].1.as_str());
                                let mut to = Vec::new();
                                match &mut row.folder {
                                    Proposal::One(f, _) => {
                                        to.push(format!("폴더 {}", folder_name(*f)))
                                    }
                                    Proposal::Conflict(list, choice) => {
                                        ui.horizontal(|ui| {
                                            ui.colored_label(
                                                ui.visuals().warn_fg_color,
                                                "↯ 폴더 충돌",
                                            );
                                            let text =
                                                choice.and_then(|c| list.get(c)).map_or_else(
                                                    || "건너뛰기".to_string(),
                                                    |(f, _)| folder_name(*f),
                                                );
                                            egui::ComboBox::from_id_salt("folder_choice")
                                                .selected_text(text)
                                                .show_ui(ui, |ui| {
                                                    ui.selectable_value(choice, None, "건너뛰기");
                                                    for (c, (f, _)) in list.iter().enumerate() {
                                                        ui.selectable_value(
                                                            choice,
                                                            Some(c),
                                                            folder_name(*f),
                                                        );
                                                    }
                                                });
                                        });
                                    }
                                    Proposal::None => {}
                                }
                                match &mut row.project {
                                    Proposal::One(p, _) => {
                                        to.push(format!("프로젝트 {}", place_name(*p)))
                                    }
                                    Proposal::Conflict(list, choice) => {
                                        ui.horizontal(|ui| {
                                            ui.colored_label(
                                                ui.visuals().warn_fg_color,
                                                "↯ 프로젝트 충돌",
                                            );
                                            let text =
                                                choice.and_then(|c| list.get(c)).map_or_else(
                                                    || "건너뛰기".to_string(),
                                                    |(p, _)| place_name(*p),
                                                );
                                            egui::ComboBox::from_id_salt("project_choice")
                                                .selected_text(text)
                                                .show_ui(ui, |ui| {
                                                    ui.selectable_value(choice, None, "건너뛰기");
                                                    for (c, (p, _)) in list.iter().enumerate() {
                                                        ui.selectable_value(
                                                            choice,
                                                            Some(c),
                                                            place_name(*p),
                                                        );
                                                    }
                                                });
                                        });
                                    }
                                    Proposal::None => {}
                                }
                                if !to.is_empty() {
                                    ui.label(format!("→ {}", to.join(" · ")));
                                }
                                let mut why: Vec<u64> = row.folder.rules();
                                why.extend(row.project.rules());
                                why.dedup();
                                let why: Vec<&str> = why
                                    .iter()
                                    .filter_map(|id| names.get(id).map(String::as_str))
                                    .collect();
                                ui::hint(ui, format!("근거: {}", why.join(", ")));
                                ui.separator();
                            });
                        }
                    });
                let selected = preview.rows.iter().filter(|r| r.selected).count();
                ui.horizontal(|ui| {
                    ui.label(format!("선택 {selected}개 · 메모 원본 유지"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_enabled_ui(selected > 0, |ui| {
                                icons::icon_button(
                                    ui,
                                    Icon::Check,
                                    "적용 — 고른 메모만 분류합니다 (한 번에 되돌릴 수 있음)",
                                )
                            })
                            .inner
                            .clicked()
                        {
                            done = Some(true);
                        }
                        if icons::icon_button(ui, Icon::Close, "취소 — 아무것도 바꾸지 않습니다")
                            .clicked()
                        {
                            done = Some(false);
                        }
                    });
                });
            },
        );
        if range != preview.range {
            preview = self.revamp_suggest(preview.tab, range);
        }
        match done {
            Some(true) => {
                if !self.revamp_apply_suggestions(&preview) {
                    // Something changed: worked out again, the dialog stays.
                    if !preview.triggered {
                        self.catalog.revamp.rules.preview =
                            Some(self.revamp_suggest(preview.tab, preview.range));
                    } else {
                        self.toast="메모 또는 규칙이 바뀌어 분류를 중단했습니다. 수동 추천으로 다시 확인하세요.".into();
                    }
                }
            }
            Some(false) => {}
            None if open => self.catalog.revamp.rules.preview = Some(preview),
            None => {}
        }
    }
}

#[cfg(test)]
impl App {
    /// Benchmarks: `count` rules on titles, filing into the first folders.
    pub(crate) fn bench_rules(&mut self, count: usize) {
        if self.catalog.folders.is_empty() {
            self.catalog.create_folder();
        }
        let folders = self.catalog.folders.len();
        for k in 0..count {
            self.catalog.m5.add_rule(RuleDef {
                name: format!("규칙 {k}"),
                query: QueryDef {
                    combine: query::Combine::All,
                    conditions: vec![Condition::Title {
                        text: format!("메모 {k}"),
                    }],
                },
                target: Target {
                    folder: Some(k % folders),
                    ..Default::default()
                },
                ..Default::default()
            });
        }
    }

    /// Benchmarks: work out the suggestions of the view (all unfiled);
    /// (rows, memos looked at).
    pub(crate) fn bench_suggest(&self) -> (usize, usize) {
        let preview = self.revamp_suggest(self.revamp_tab(), Range::All);
        (preview.rows.len(), preview.looked)
    }
}

impl App {
    /// The suggestion icon at the right end of an unfiled row; whether it
    /// was clicked.
    pub(super) fn revamp_suggest_icon(&self, ui: &mut egui::Ui, row: egui::Rect) -> bool {
        let at = egui::Rect::from_center_size(
            egui::pos2(row.right() - 13., row.center().y),
            Vec2::splat(22.),
        );
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(at));
        icons::small_icon(
            &mut child,
            Icon::CircleCheck,
            "분류 추천 — 규칙에 맞는 미분류 메모의 분류를 제안합니다 (적용 전에는 바뀌지 않음)",
        )
        .clicked()
    }
}

#[cfg(test)]
mod tests {
    use super::super::appearance::tests::app;
    use super::*;

    fn rule(app: &mut App, name: &str, conditions: Vec<Condition>, target: Target) -> u64 {
        app.catalog
            .m5
            .add_rule(RuleDef {
                name: name.into(),
                query: QueryDef {
                    combine: query::Combine::All,
                    conditions,
                },
                target,
                ..Default::default()
            })
            .expect("room")
    }

    fn title(text: &str) -> Condition {
        Condition::Title { text: text.into() }
    }

    fn to_folder(f: usize) -> Target {
        Target {
            folder: Some(f),
            ..Default::default()
        }
    }

    fn to_project(p: usize, folder: Option<usize>) -> Target {
        Target {
            project: Some(p),
            project_folder: folder,
            ..Default::default()
        }
    }

    /// New unfiled memos (no folder, no project).
    fn memos(app: &mut App, titles: &[&str]) -> Vec<usize> {
        titles
            .iter()
            .map(|t| {
                let id = app.data.notes.len();
                let mut n = app.data.notes[5].clone();
                n.title = (*t).into();
                app.data.notes.push(n);
                id
            })
            .collect()
    }

    type State = Vec<(
        Option<usize>,
        Option<usize>,
        Option<usize>,
        bool,
        bool,
        String,
    )>;

    fn state(app: &App) -> State {
        (0..app.data.notes.len())
            .map(|id| {
                let n = &app.data.notes[id];
                let place = app.project_note_location(id);
                (
                    app.catalog.assignments.get(&id).copied(),
                    place.project,
                    place.folder,
                    n.done,
                    n.deleted,
                    n.title.clone(),
                )
            })
            .collect()
    }

    fn ids(preview: &Preview) -> Vec<usize> {
        preview.rows.iter().map(|r| r.id).collect()
    }

    #[test]
    fn m9_saved_content_triggers_once_and_undo_does_not_requeue() {
        let mut a = app();
        a.revamp_activity_loaded();
        let id = rule(&mut a, "분류", vec![title("새 제목")], to_folder(1));
        assert_eq!(a.catalog.m5.rule(id).unwrap().mode, RunMode::Manual);
        a.revamp_queue_rule_check(5);
        assert!(a.catalog.revamp.rules.pending.is_empty());
        a.catalog.m5.rules[0].mode = RunMode::Auto;
        a.data.notes[5].title = "새 제목".into();
        let rec = crate::storage::note_record(&a.data.notes[5]);
        assert!(a.revamp_stamp_content(5, &rec));
        a.catalog.m5.set_cards(|c| c.width = 320);
        a.revamp_run_changed_rules();
        assert_eq!(a.catalog.assignments.get(&5), Some(&1));
        assert_eq!(a.catalog.revamp.rules.log.len(), 1);
        a.catalog_history(false);
        let rec = crate::storage::note_record(&a.data.notes[5]);
        assert!(!a.revamp_stamp_content(5, &rec));
        a.revamp_run_changed_rules();
        assert!(!a.catalog.assignments.contains_key(&5));
        let saved = a.snapshot(&std::env::temp_dir());
        let mut b = app();
        b.restore(&saved);
        assert_eq!(b.catalog.m5.rule(id).unwrap().mode, RunMode::Auto);
        assert!(b.catalog.revamp.rules.pending.is_empty());
    }

    #[test]
    fn m9_conflicting_auto_needs_review_and_stale_titles_are_refused() {
        let mut a = app();
        a.data.notes[5].title = "초안".into();
        for f in [0, 1] {
            rule(&mut a, "분류", vec![title("초안")], to_folder(f));
        }
        for r in &mut a.catalog.m5.rules {
            r.mode = RunMode::Auto;
        }
        a.revamp_queue_rule_check(5);
        a.revamp_run_changed_rules();
        let preview = a.catalog.revamp.rules.preview.take().unwrap();
        assert!(!preview.rows[0].ready());
        assert!(!a.catalog.assignments.contains_key(&5));
        a.catalog.m5.rules[1].mode = RunMode::Manual;
        a.catalog.m5.rules[0].mode = RunMode::Suggest;
        a.revamp_queue_rule_check(5);
        a.revamp_run_changed_rules();
        assert_eq!(a.catalog.revamp.rules.suggested, [5]);
        a.catalog.m5.rules[0].mode = RunMode::Confirm;
        a.revamp_queue_rule_check(5);
        a.revamp_run_changed_rules();
        let preview = a.catalog.revamp.rules.preview.take().unwrap();
        assert!(preview.rows[0].ready());
        a.data.notes[5].title = "확정".into();
        assert!(!a.revamp_apply_suggestions(&preview));
        assert!(!a.catalog.assignments.contains_key(&5));
    }

    #[test]
    fn m9_smart_creation_exact_constraints_only() {
        let mut a = app();
        let def = super::super::m5::SmartDef {
            name: "테스트".into(),
            query: QueryDef {
                combine: query::Combine::All,
                conditions: vec![
                    Condition::Project { project: Some(0) },
                    Condition::ProjectFolder {
                        folder: 0,
                        below: false,
                    },
                    Condition::Folder {
                        folder: Some(2),
                        below: false,
                    },
                    Condition::Starred { starred: true },
                ],
            },
            ..Default::default()
        };
        let id = a.catalog.m5.add_smart(def.clone()).unwrap();
        a.catalog.revamp.mine[FOLDER_TAB] = Some(id);
        let memo = a.revamp_new_folder_memo();
        assert_eq!(a.catalog.assignments.get(&memo), Some(&2));
        assert_eq!(a.project_note_location(memo).folder, Some(0));
        assert!(a.data.notes[memo].starred);
        a.catalog.hidden_folders.insert(1);
        assert!(a.revamp_smart_defaults().is_none());
        a.catalog.hidden_folders.clear();
        let mut or = def;
        or.query.combine = query::Combine::Any;
        a.catalog.revamp.mine[FOLDER_TAB] = a.catalog.m5.add_smart(or);
        assert!(a.revamp_smart_defaults().is_none());
    }

    #[test]
    fn r01_making_and_switching_rules_moves_nothing() {
        let mut app = app();
        let m = memos(&mut app, &["회의 메모"]);
        let before = state(&app);
        let id = rule(&mut app, "회의", vec![title("회의")], to_folder(3));
        app.catalog.m5.toggle_rule(id);
        app.catalog.m5.toggle_rule(id);
        let preview = app.revamp_suggest(FOLDER_TAB, Range::All);
        assert_eq!(ids(&preview), m);
        assert_eq!(state(&app), before, "rules and suggestions change nothing");
    }

    #[test]
    fn r02_only_the_views_unfiled_memos_and_their_empty_axes() {
        let mut app = app();
        let m = memos(&mut app, &["회의 A", "회의 B"]);
        app.place_project_note(m[1], ProjectLocation::root(Some(1)));
        app.catalog.assignments.insert(0, 0);
        app.data.notes[0].title = "회의 이미 분류됨".into();
        rule(
            &mut app,
            "회의",
            vec![title("회의")],
            Target {
                folder: Some(3),
                project: Some(0),
                project_folder: None,
            },
        );
        // Folder view: memos without a folder; the project only when empty.
        let preview = app.revamp_suggest(FOLDER_TAB, Range::All);
        assert_eq!(ids(&preview), m);
        let b = &preview.rows[1];
        assert_eq!(b.folder, Proposal::One(3, vec![1]));
        assert_eq!(b.project, Proposal::None, "its project stays");
        // Project view: memos without a project (memo 0 has one).
        let preview = app.revamp_suggest(PROJECT_TAB, Range::All);
        assert_eq!(ids(&preview), [m[0]]);
    }

    #[test]
    fn r03_done_wiki_deleted_and_locked_memos_get_none() {
        let mut app = app();
        let m = memos(
            &mut app,
            &["회의 1", "회의 2", "회의 3", "회의 4", "회의 5"],
        );
        app.data.notes[m[0]].done = true;
        app.data.notes[m[1]].wiki = true;
        app.data.notes[m[2]].deleted = true;
        app.data.notes[m[3]].locked = true;
        rule(&mut app, "회의", vec![title("회의")], to_folder(3));
        assert_eq!(ids(&app.revamp_suggest(FOLDER_TAB, Range::All)), [m[4]]);
    }

    #[test]
    fn r04_hidden_or_missing_targets_stop_the_rule() {
        let mut app = app();
        memos(&mut app, &["회의"]);
        let folder = rule(&mut app, "숨긴 폴더", vec![title("회의")], to_folder(3));
        app.revamp_hide_folders(&[3]);
        let r = app.catalog.m5.rule(folder).unwrap().clone();
        assert_eq!(app.revamp_rule_problems(&r), [RuleProblem::Folder]);
        assert!(app.revamp_suggest(FOLDER_TAB, Range::All).rows.is_empty());
        let project = rule(
            &mut app,
            "없는 프로젝트",
            vec![title("회의")],
            to_project(1, None),
        );
        app.extra.deleted_projects.insert(1);
        let r = app.catalog.m5.rule(project).unwrap().clone();
        assert_eq!(app.revamp_rule_problems(&r), [RuleProblem::Project]);
        assert!(app.revamp_suggest(FOLDER_TAB, Range::All).rows.is_empty());
    }

    #[test]
    fn r05_one_target_from_two_rules_is_one_row_with_two_reasons() {
        let mut app = app();
        let m = memos(&mut app, &["회의 자료"]);
        app.data.notes[m[0]].starred = true;
        let a = rule(&mut app, "회의", vec![title("회의")], to_folder(4));
        let b = rule(
            &mut app,
            "중요",
            vec![Condition::Starred { starred: true }],
            to_folder(4),
        );
        let preview = app.revamp_suggest(FOLDER_TAB, Range::All);
        let rows: Vec<_> = preview.rows.iter().filter(|r| r.id == m[0]).collect();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].folder, Proposal::One(4, vec![a, b]));
        assert!(rows[0].selected);
    }

    #[test]
    fn r06_targets_in_conflict_wait_for_a_choice() {
        let mut app = app();
        let m = memos(&mut app, &["평가 회의"]);
        rule(&mut app, "평가", vec![title("평가")], to_folder(3));
        rule(&mut app, "회의", vec![title("회의")], to_folder(4));
        let mut preview = app.revamp_suggest(FOLDER_TAB, Range::All);
        let row = &mut preview.rows[0];
        assert!(row.folder.conflict() && !row.selected && !row.ready());
        // Nothing applies while undecided.
        assert!(!app.revamp_apply_suggestions(&preview));
        let row = &mut preview.rows[0];
        if let Proposal::Conflict(_, choice) = &mut row.folder {
            *choice = Some(1);
        }
        row.selected = true;
        assert!(app.revamp_apply_suggestions(&preview));
        assert_eq!(app.catalog.assignments.get(&m[0]), Some(&4));
    }

    #[test]
    fn r07_a_folder_rule_and_a_project_rule_fill_both_axes() {
        let mut app = app();
        let m = memos(&mut app, &["SEM 분석"]);
        rule(&mut app, "SEM", vec![title("SEM")], to_folder(3));
        rule(
            &mut app,
            "분석",
            vec![title("분석")],
            to_project(0, Some(0)),
        );
        let preview = app.revamp_suggest(FOLDER_TAB, Range::All);
        assert_eq!(preview.rows.len(), 1);
        assert!(app.revamp_apply_suggestions(&preview));
        assert_eq!(app.catalog.assignments.get(&m[0]), Some(&3));
        assert_eq!(
            app.project_note_location(m[0]),
            ProjectLocation {
                project: Some(0),
                folder: Some(0)
            }
        );
    }

    #[test]
    fn r08_some_applied_then_undone_and_redone_in_one_step() {
        let mut app = app();
        let m = memos(&mut app, &["회의 1", "회의 2", "회의 3"]);
        rule(
            &mut app,
            "회의",
            vec![title("회의")],
            Target {
                folder: Some(3),
                project: Some(1),
                project_folder: None,
            },
        );
        let before = state(&app);
        let mut preview = app.revamp_suggest(FOLDER_TAB, Range::All);
        preview.rows[1].selected = false;
        assert!(app.revamp_apply_suggestions(&preview));
        let applied = state(&app);
        assert_eq!(app.catalog.assignments.get(&m[1]), None, "not chosen");
        assert_eq!(app.data.notes[m[2]].project, Some(1));
        app.catalog_history(false);
        assert_eq!(state(&app), before, "both axes back, contents the same");
        app.catalog_history(true);
        assert_eq!(state(&app), applied);
    }

    #[test]
    fn r09_changes_before_applying_refuse_the_whole_set() {
        let mut app = app();
        let m = memos(&mut app, &["회의 1", "회의 2"]);
        let id = rule(&mut app, "회의", vec![title("회의")], to_folder(3));
        let preview = app.revamp_suggest(FOLDER_TAB, Range::All);
        // Another window filed one meanwhile.
        app.catalog.assignments.insert(m[0], 4);
        let before = state(&app);
        assert!(!app.revamp_apply_suggestions(&preview));
        assert_eq!(state(&app), before);
        // A rule changed meanwhile.
        app.catalog.assignments.remove(&m[0]);
        let preview = app.revamp_suggest(FOLDER_TAB, Range::All);
        let mut r = app.catalog.m5.rule(id).unwrap().clone();
        r.target.folder = Some(4);
        app.catalog.m5.update_rule(r);
        assert!(!app.revamp_apply_suggestions(&preview));
        assert_eq!(app.catalog.assignments.get(&m[1]), None);
    }

    #[test]
    fn r10_closing_the_suggestions_changes_nothing() {
        let mut app = app();
        memos(&mut app, &["회의"]);
        rule(&mut app, "회의", vec![title("회의")], to_folder(3));
        let before = state(&app);
        app.revamp_open_suggestions();
        assert!(app.catalog.revamp.rules.preview.is_some());
        app.catalog.revamp.rules.preview = None;
        assert_eq!(state(&app), before);
    }

    #[test]
    fn r11_one_invalid_memo_stops_all_of_them() {
        let mut app = app();
        let m = memos(&mut app, &["회의 1", "회의 2"]);
        rule(&mut app, "회의", vec![title("회의")], to_folder(3));
        let preview = app.revamp_suggest(FOLDER_TAB, Range::All);
        app.data.notes[m[1]].locked = true;
        let before = state(&app);
        assert!(!app.revamp_apply_suggestions(&preview));
        assert_eq!(state(&app), before, "no partial move");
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

    fn button(out: &egui::FullOutput, start: &str) -> Option<egui::Pos2> {
        out.platform_output
            .accesskit_update
            .as_ref()?
            .nodes
            .iter()
            .find(|(_, n)| {
                n.role() == egui::accesskit::Role::Button
                    && n.label().is_some_and(|l| l.starts_with(start))
            })
            .and_then(|(_, n)| n.bounds())
            .map(|b| egui::pos2(((b.x0 + b.x1) / 2.) as f32, ((b.y0 + b.y1) / 2.) as f32))
    }

    fn click(app: &mut App, ctx: &egui::Context, at: egui::Pos2) {
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        run(app, ctx, vec![egui::Event::PointerMoved(at), press(true)]);
        run(app, ctx, vec![press(false)]);
        run(app, ctx, vec![]);
    }

    #[test]
    fn the_unfiled_rows_suggestion_icon_opens_rules_then_suggestions_and_applies() {
        let mut app = app();
        let m = memos(&mut app, &["회의 메모"]);
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        run(&mut app, &ctx, vec![]);
        let out = run(&mut app, &ctx, vec![]);
        // No rule yet: the rules open.
        let icon = button(&out, "분류 추천").expect("the suggestion icon");
        click(&mut app, &ctx, icon);
        assert!(app.catalog.revamp.rules.manager);
        assert!(app.catalog.revamp.rules.preview.is_none());
        app.catalog.revamp.rules.manager = false;
        rule(&mut app, "회의", vec![title("회의")], to_folder(3));
        run(&mut app, &ctx, vec![]);
        let out = run(&mut app, &ctx, vec![]);
        click(&mut app, &ctx, button(&out, "분류 추천").unwrap());
        assert!(app.catalog.revamp.rules.preview.is_some());
        run(&mut app, &ctx, vec![]);
        let out = run(&mut app, &ctx, vec![]);
        click(
            &mut app,
            &ctx,
            button(&out, "적용 —").expect("the apply icon"),
        );
        assert!(app.catalog.revamp.rules.preview.is_none());
        assert_eq!(app.catalog.assignments.get(&m[0]), Some(&3));
        app.catalog_history(false);
        assert_eq!(app.catalog.assignments.get(&m[0]), None, "one undo");
    }

    #[test]
    fn rules_survive_a_round_trip_and_follow_a_project_merge() {
        let mut app = app();
        let id = rule(
            &mut app,
            "베타",
            vec![Condition::Project { project: Some(1) }],
            to_project(1, None),
        );
        let mut map = serde_json::Map::new();
        app.catalog.m5.write(&mut map);
        let back = super::super::m5::M5Store::read(&mut map);
        assert_eq!(back.rules, app.catalog.m5.rules);
        app.catalog_project_merged(1, 0);
        let r = app.catalog.m5.rule(id).unwrap();
        assert_eq!(r.target.project, Some(0));
        assert_eq!(
            r.query.conditions,
            [Condition::Project { project: Some(0) }]
        );
        // Copies start switched off; IDs are not reused.
        let copy = app.catalog.m5.duplicate_rule(id).unwrap();
        assert!(copy > id && !app.catalog.m5.rule(copy).unwrap().enabled);
        app.catalog.m5.remove_rule(copy);
        let next = rule(&mut app, "다음", vec![title("x")], to_folder(0));
        assert!(next > copy);
    }

    #[test]
    fn r12_many_rules_once_and_again_without_repeats() {
        let mut app = app();
        let titles: Vec<String> = (0..2000).map(|k| format!("작업 {k} 회의")).collect();
        let refs: Vec<&str> = titles.iter().map(String::as_str).collect();
        memos(&mut app, &refs);
        for k in 0..50 {
            rule(
                &mut app,
                &format!("규칙 {k}"),
                vec![title(&format!("작업 {k}"))],
                to_folder(k % 5),
            );
        }
        let start = std::time::Instant::now();
        let preview = app.revamp_suggest(FOLDER_TAB, Range::All);
        let took = start.elapsed();
        assert!(!preview.rows.is_empty());
        assert!(took.as_secs_f64() < 5., "{took:?} (debug build)");
        let chosen = preview.rows.iter().filter(|r| r.selected).count();
        assert!(app.revamp_apply_suggestions(&preview));
        // Filled axes are not suggested again.
        let again = app.revamp_suggest(FOLDER_TAB, Range::All);
        assert_eq!(again.rows.len(), preview.rows.len() - chosen);
        assert!(again.rows.iter().all(|r| r.folder.conflict()));
    }
}
