//! Quick classification suggestions (M5-3). Rules say "memos like this go
//! there", and a memo that has the name of a project or folder in it belongs
//! there without one. They are worked out when the user asks (자동분류), over
//! the view's unfiled active memos, and fill only the axes a memo has none of. Nothing moves until the user applies a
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
    /// As [`Self::Confirm`]; older versions had both.
    Suggest,
    Confirm,
    Auto,
}

impl RunMode {
    const OFFERED: [Self; 3] = [Self::Manual, Self::Confirm, Self::Auto];
    fn label(self) -> &'static str {
        match self {
            Self::Manual => "수동",
            Self::Suggest | Self::Confirm => "확인 후 적용",
            Self::Auto => "자동 적용",
        }
    }
    fn explain(self) -> &'static str {
        match self {
            Self::Manual => "자동분류를 누를 때만 써요",
            Self::Suggest | Self::Confirm => {
                "새로 쓰거나 고친 메모가 맞으면 목록 위에 모아 둬요. 보고 확인하면 옮겨요"
            }
            Self::Auto => "새로 쓰거나 고친 메모가 맞으면 다 쓴 다음 옮겨요. 규칙끼리 다르면 목록 위에 알려 줘요",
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
            Self::Field(_) => "규칙에는 쓸 수 없는 조건이에요".into(),
            Self::NoTarget => "분류할 곳(일반 폴더나 프로젝트)을 하나 이상 고르세요".into(),
            Self::Folder => "대상 일반 폴더가 없거나 숨겨졌어요 — 규칙을 고쳐야 해요".into(),
            Self::Project => {
                "대상 프로젝트(또는 그 폴더)가 없거나 숨겨졌어요 — 규칙을 고쳐야 해요".into()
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

/// Why a place is proposed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Why {
    /// A rule asks for it, by its ID.
    Rule(u64),
    /// Its name is in the memo's title.
    Title,
    /// Its name is in the memo's text.
    Text,
}

/// What a suggestion proposes on one axis: nothing, one target (with the
/// reasons for it), or targets in conflict (none chosen at first).
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Proposal<T> {
    None,
    One(T, Vec<Why>),
    Conflict(Vec<(T, Vec<Why>)>, Option<usize>),
}

impl<T: Clone + PartialEq> Proposal<T> {
    fn add(&mut self, target: T, rule: Why) {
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

    /// The target to apply: the only one, or the one chosen in a conflict
    /// (past its end: the memo is left as it is on this axis).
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

    /// Rules behind it (all of them).
    pub(super) fn rules(&self) -> Vec<u64> {
        let rule = |why: Why| match why {
            Why::Rule(id) => Some(id),
            _ => None,
        };
        self.reasons().into_iter().filter_map(rule).collect()
    }

    /// Every reason with the name of the place it is for.
    fn named(&self, name: &dyn Fn(&T) -> String) -> Vec<(Why, String)> {
        let each = |to: &T, why: &[Why]| why.iter().map(|w| (*w, name(to))).collect::<Vec<_>>();
        match self {
            Self::None => Vec::new(),
            Self::One(to, why) => each(to, why),
            Self::Conflict(list, _) => list.iter().flat_map(|(to, why)| each(to, why)).collect(),
        }
    }

    fn reasons(&self) -> Vec<Why> {
        match self {
            Self::None => Vec::new(),
            Self::One(_, why) => why.clone(),
            Self::Conflict(list, _) => list.iter().flat_map(|(_, w)| w.iter().copied()).collect(),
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
    /// The rules as they were, and the revision of the M5 section then.
    pub rules: u64,
    seen: u64,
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
        self.revamp_match_rules(&[id], false)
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
            // The choice stays there after 전체 미분류 was picked.
            filtered: self.revamp_rule_candidates(tab, true).len() != all.len(),
            rows,
            rules: self.catalog.m5.rules_revision(),
            seen: self.catalog.m5.revision,
        }
    }

    /// The suggestions anew after something changed. What the user unticked
    /// or decided in `old` stays so.
    fn revamp_suggest_again(&self, old: &Preview, range: Range) -> Preview {
        fn decide<T: Clone + PartialEq>(new: &mut Proposal<T>, old: &Proposal<T>) {
            let (Proposal::Conflict(list, choice), Proposal::Conflict(_, Some(_))) = (new, old)
            else {
                return;
            };
            *choice = match old.chosen() {
                Some(to) => list.iter().position(|(t, _)| t == to),
                None => Some(list.len()),
            };
        }
        let mut new = if old.triggered && old.rules == self.catalog.m5.rules_revision() {
            let ids: Vec<usize> = old.rows.iter().map(|r| r.id).collect();
            self.triggered_preview(self.triggered_rows(&ids))
        } else {
            self.revamp_suggest(old.tab, range)
        };
        let before: HashMap<usize, &Suggestion> = old.rows.iter().map(|r| (r.id, r)).collect();
        for row in &mut new.rows {
            if let Some(was) = before.get(&row.id) {
                decide(&mut row.folder, &was.folder);
                decide(&mut row.project, &was.project);
                row.selected = row.ready() && (was.selected || !was.ready());
            }
        }
        new
    }

    /// The suggestions for these candidates, by memo: what the enabled rules
    /// ask for, else what the names of the places say.
    fn revamp_suggest_rows(&self, candidates: &[usize]) -> Vec<Suggestion> {
        let mut rows = self.revamp_match_rules(candidates, false);
        let ruled: HashMap<usize, usize> =
            rows.iter().enumerate().map(|(k, r)| (r.id, k)).collect();
        let places = super::names::Places::new(self);
        for &id in candidates {
            let known = ruled.get(&id).map(|&k| rows[k].clone());
            let mut row = known.unwrap_or_else(|| Suggestion {
                id,
                was: self.revamp_places_of(id),
                folder: Proposal::None,
                project: Proposal::None,
                selected: false,
            });
            let folder = row.was.0.is_none() && row.folder == Proposal::None;
            let project = row.was.1.project.is_none() && row.project == Proposal::None;
            if !folder && !project {
                continue;
            }
            let (folders, projects) = places.of(self, id, folder, project);
            if folders.is_empty() && projects.is_empty() {
                continue;
            }
            for (f, why) in folders {
                row.folder.add(f, why);
            }
            for (place, why) in projects {
                row.project.add(place, why);
            }
            row.selected = row.ready();
            match ruled.get(&id) {
                Some(&k) => rows[k] = row,
                None => rows.push(row),
            }
        }
        rows.sort_by_key(|r| r.id);
        rows
    }

    /// A memo's general folder and project place now.
    fn revamp_places_of(&self, id: usize) -> (Option<usize>, ProjectLocation) {
        let folder = self.catalog.assignments.get(&id).copied();
        let live = |&f: &usize| self.catalog.folders.get(f).is_some_and(|x| !x.deleted);
        (folder.filter(live), self.project_note_location(id))
    }

    fn revamp_match_rules(&self, candidates: &[usize], automatic: bool) -> Vec<Suggestion> {
        let today = Local::now().date_naive();
        let open: Vec<usize> = self.studio.open_windows();
        let settled = &self.catalog.m5.settled;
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
                let (folder, place) = self.revamp_places_of(id);
                let [no_folder, no_project] = settled
                    .get(&id)
                    .copied()
                    .filter(|_| automatic)
                    .unwrap_or_default();
                let free_folder = folder.is_none() && rule.target.folder.is_some() && !no_folder;
                let free_project =
                    place.project.is_none() && rule.target.project.is_some() && !no_project;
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
                        .add(rule.target.folder.unwrap_or_default(), Why::Rule(rule.id));
                }
                if free_project {
                    if let Some(place) = rule.target.place() {
                        rows[k].project.add(place, Why::Rule(rule.id));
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
                bucket(n) != Some(Bucket::Active)
                    || n.locked
                    || !self.visible(row.id)
                    || self.revamp_places_of(row.id) != row.was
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
            let fresh = if preview.triggered {
                self.revamp_match_rules(&ids, true)
            } else {
                self.revamp_suggest_rows(&ids)
            };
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
            self.toast = "메모나 규칙이 바뀌어 추천을 다시 계산했어요. 다시 확인하세요".into();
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
        self.revamp_retoast(format!("메모 {count}개를 분류했어요"));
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
    /// The bar above the list is there.
    told: bool,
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
            name: rule.map_or_else(String::new, |r| r.name.clone()),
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
        query.fresh = rule.is_none();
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

impl App {
    /// 자동분류: which unfiled memos can go where, and why.
    pub(super) fn revamp_open_suggestions(&mut self) {
        let tab = self.revamp_tab();
        // Only a filter or a search narrows it, not the group that is open.
        let narrowed =
            self.revamp_searching() || self.catalog.nav.views[tab].sanitized().filtering();
        let range = if narrowed && !self.revamp_rule_candidates(tab, true).is_empty() {
            Range::Shown
        } else {
            Range::All
        };
        self.catalog.revamp.rules.preview = Some(self.revamp_suggest(tab, range));
    }

    /// Save a rule (checked once more).
    fn revamp_save_rule(&mut self, editor: &RuleEditor) -> bool {
        let mut rule = editor.rule();
        if rule.name.is_empty() {
            rule.name = super::m5::shorten_name(&self.revamp_rule_name(&rule.query));
        }
        if let Some(previous) = self.catalog.m5.rule(rule.id) {
            rule.other.clone_from(&previous.other);
        }
        if rule.name.is_empty() || !self.revamp_rule_problems(&rule).is_empty() {
            self.toast = "규칙을 저장하지 못했어요. 조건과 보낼 곳을 확인하세요".into();
            return false;
        }
        let saved = match editor.id {
            Some(_) => self.catalog.m5.update_rule(rule),
            None => self.catalog.m5.add_rule(rule).is_some(),
        };
        if saved {
            self.toast = "규칙을 저장했어요".into();
            self.saving.request();
        } else {
            self.toast = format!("분류 규칙은 {RULE_LIMIT}개까지 만들 수 있어요");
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
        let what = self.revamp_query_summary(&rule.query);
        // How the conditions go together says nothing about a single one.
        let what = match what.split_once(": ") {
            Some((_, only)) if rule.query.conditions.len() == 1 => only,
            _ => what.as_str(),
        };
        format!("{what} → {}", to.join(", "))
    }

    /// The name of a rule the user gave none: the word it looks for.
    fn revamp_rule_name(&self, query: &QueryDef) -> String {
        let word = query.conditions.iter().find_map(|c| match c {
            Condition::Title { text } => Some(text.trim().to_string()),
            _ => None,
        });
        word.filter(|w| !w.is_empty())
            .unwrap_or_else(|| self.revamp_query_summary(query))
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
            seen: self.catalog.m5.revision,
            filtered: false,
        }
    }

    /// The rules leave these sides (folder, project) of the memos alone.
    pub(super) fn revamp_settle(&mut self, memos: impl IntoIterator<Item = (usize, [bool; 2])>) {
        let mut memos = memos.into_iter().peekable();
        if memos.peek().is_none() || self.catalog.m5.rules.is_empty() {
            return;
        }
        self.revamp_settled_rules();
        let settled = &mut self.catalog.m5.settled;
        for (id, [folder, project]) in memos {
            let sides = settled.entry(id).or_default();
            *sides = [sides[0] || folder, sides[1] || project];
        }
    }

    /// Forgets what was settled under other rules.
    fn revamp_settled_rules(&mut self) {
        let now = self.catalog.m5.rules_revision();
        let m5 = &mut self.catalog.m5;
        if std::mem::replace(&mut m5.settled_rules, now) != now {
            m5.settled.clear();
        }
    }

    /// Suggestions the user does not want: not made again by themselves.
    fn revamp_decline_suggestions(&mut self, ids: &[usize]) {
        self.revamp_settle(ids.iter().map(|&id| (id, [true; 2])));
        let suggested = &mut self.catalog.revamp.rules.suggested;
        suggested.retain(|id| !ids.contains(id));
    }

    /// Memos being written in now: in the preview, in a window of their own
    /// or in the notebook. A move would take them from under the hands.
    fn revamp_held_memos(&mut self, ctx: &egui::Context) -> Vec<usize> {
        let pending = &self.catalog.revamp.rules.pending;
        let in_window = |&id: &usize| {
            let open = self.studio.windows.get(&id).is_some_and(|w| w.open);
            open && ctx.input_for(crate::studio::viewport(id), |i| i.focused)
                || self.project_dock.written_in(ctx, id)
        };
        let mut held: Vec<usize> = pending.iter().copied().filter(in_window).collect();
        held.extend(self.revamp_written_in(ctx));
        held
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

    /// Runs the rules over the memos changed since; the `held` ones wait.
    fn revamp_run_changed_rules(&mut self, held: &[usize]) {
        if self.catalog.revamp.rules.pending.is_empty()
            || self.catalog_modal_open()
            || self.catalog.dragging.is_some()
            || self.catalog.selection.active
            || self.catalog.m5.read_only()
        {
            return;
        }
        let pending = std::mem::take(&mut self.catalog.revamp.rules.pending);
        let (waiting, ids): (Vec<usize>, Vec<usize>) =
            pending.into_iter().partition(|id| held.contains(id));
        if ids.is_empty() {
            self.catalog.revamp.rules.pending.extend(waiting);
            return;
        }
        let queued = self.catalog.revamp.rules.queued_rules;
        if queued.is_none_or(|(_, hash)| hash != self.catalog.m5.rules_revision()) {
            self.catalog.revamp.rules.queued_rules = None;
            return;
        }
        if waiting.is_empty() {
            self.catalog.revamp.rules.queued_rules = None;
        }
        self.catalog.revamp.rules.pending.extend(waiting);
        self.revamp_settled_rules();
        let rows = self.triggered_rows(&ids);
        // What no longer fits is not suggested any more.
        let suggested = &mut self.catalog.revamp.rules.suggested;
        suggested.retain(|id| !ids.contains(id));
        let mut auto = Vec::new();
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
            } else {
                // Never a window by itself: it would take the keyboard from
                // whatever is being written.
                self.catalog.revamp.rules.suggested.push(row.id);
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
                self.revamp_settle(preview.rows.iter().map(|row| {
                    let sides = [
                        row.folder.chosen().is_some(),
                        row.project.chosen().is_some(),
                    ];
                    (row.id, sides)
                }));
                self.revamp_retoast(format!(
                    "규칙에 따라 메모 {}개를 옮겼어요",
                    preview.rows.len()
                ));
            }
        }
    }

    /// What the rules found to suggest, in a line above the list.
    pub(super) fn revamp_automation_bar(&mut self, ui: &mut egui::Ui) {
        if !self.catalog.revamp.rules.pending.is_empty() {
            let held = self.revamp_held_memos(ui.ctx());
            self.revamp_run_changed_rules(&held);
            // Whatever else they wait for ends with something the user does,
            // which draws anew by itself; not the moment after the keyboard
            // has left the preview.
            let field = self.catalog.revamp.wrote.map(|w| w.1);
            if !self.catalog.revamp.rules.pending.is_empty()
                && self.revamp_written_in(ui.ctx()).is_some()
                && ui.memory(|m| m.focused()) != field
            {
                let soon = std::time::Duration::from_secs(1);
                ui.ctx().request_repaint_after(soon);
            }
        }
        let n = self.catalog.revamp.rules.suggested.len();
        // The line moves the preview down: not under the hands.
        let writing = self.revamp_written_in(ui.ctx()).is_some();
        let told = n > 0 && (self.catalog.revamp.rules.told || !writing);
        self.catalog.revamp.rules.told = told;
        if !told {
            return;
        }
        ui.horizontal(|ui| {
            let name = format!("분류 추천 {n}건 보기");
            let tip = "규칙에 맞는 메모를 어디로 옮길지 보여 줘요";
            if icons::text_button(ui, Icon::AutoSort, &name, tip).clicked() {
                self.revamp_settled_rules();
                let ids = std::mem::take(&mut self.catalog.revamp.rules.suggested);
                let rows = self.triggered_rows(&ids);
                if rows.is_empty() {
                    self.toast = "그사이 모두 정리됐어요".into();
                } else {
                    self.catalog.revamp.rules.preview = Some(self.triggered_preview(rows));
                }
            }
            if ui.button("무시").clicked() {
                let ids = std::mem::take(&mut self.catalog.revamp.rules.suggested);
                self.revamp_decline_suggestions(&ids);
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
                    format!("{} · {}", self.revamp_rule_line(r), r.mode.label()),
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
                if lines.is_empty() {
                    // What it is for, and the one thing to do.
                    ui.add_space(70.);
                    ui.vertical_centered(|ui| {
                        ui.label("‘제목에 회의가 있으면 회의록 폴더로’처럼 정해 두는 거예요");
                        ui.add_space(14.);
                        let add = |ui: &mut egui::Ui| ui::primary(ui, "새 규칙");
                        new = ui.add_enabled_ui(!read_only, add).inner.clicked();
                    });
                    return;
                }
                if !self.catalog.revamp.rules.log.is_empty() {
                    ui.collapsing("자동 분류 기록 (이번 실행, 최근 50건)", |ui| {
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
                        for (k, (_, name, enabled, line, ok)) in lines.iter().enumerate() {
                            ui.push_id(("rule", k), |ui| {
                                ui.horizontal(|ui| {
                                    let mut on = *enabled;
                                    if ui
                                        .add_enabled(!read_only, egui::Checkbox::new(&mut on, ""))
                                        .on_hover_text("켜진 규칙만 써요")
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
                let more = !read_only && lines.len() < RULE_LIMIT;
                let add = |ui: &mut egui::Ui| {
                    icons::text_button(
                        ui,
                        Icon::Plus,
                        "새 규칙",
                        "조건에 맞는 메모를 어디로 보낼지 정해요",
                    )
                };
                new = ui.add_enabled_ui(more, add).inner.clicked();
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
                    let gone = store.remove_rule(id);
                    self.toast = "규칙을 지웠어요 · 메모는 그대로예요".into();
                    if let Some(rule) = gone {
                        let undo = super::undo::ViewUndo::RuleGone(k, Box::new(rule));
                        self.revamp_offer(super::undo::ToastAction::View(Box::new(undo)));
                    }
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
        let query = editor.query.draft.query.problems(self, false);
        editor.query.missing = super::smart::missing(&query);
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
                if ui::escape_pressed(ui) {
                    done = Some(false);
                }
                let blank = problems.iter().any(|p| matches!(p, RuleProblem::Query(_)));
                let why = if blank {
                    "어떤 메모인지 적어 주세요"
                } else {
                    "보낼 곳을 골라 주세요"
                };
                done = ui::dialog_footer(ui, "저장", problems.is_empty(), why).or(done);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("이런 메모를").strong());
                    let q = &mut editor.query.draft.query;
                    if q.conditions.len() > 1 {
                        let mut any = usize::from(q.combine == query::Combine::Any);
                        if ui::segmented(ui, &mut any, &["모두 맞으면", "하나만 맞아도"])
                        {
                            q.combine = [query::Combine::All, query::Combine::Any][any];
                            editor.query.touch(now);
                        }
                    }
                });
                if editor.query.conditions_ui(ui, &choices, false) {
                    editor.query.touch(now);
                }
                ui.add_space(12.);
                // The two kinds of places line up.
                let side = |ui: &mut egui::Ui, name: &str| {
                    let left = egui::Layout::left_to_right(egui::Align::Center);
                    ui.allocate_ui_with_layout(Vec2::new(60., 24.), left, |ui| {
                        ui.set_min_width(60.);
                        ui.label(name);
                    });
                };
                ui.label(RichText::new("여기로 보내요").strong());
                ui::hint(ui, "이미 프로젝트나 폴더가 있는 메모는 그대로 둬요");
                ui.horizontal(|ui| {
                    side(ui, "폴더");
                    let text = editor
                        .target
                        .folder
                        .map_or_else(|| "고르지 않음".to_string(), |f| choices.folder(f));
                    egui::ComboBox::from_id_salt("rule_folder")
                        .width(200.)
                        .truncate()
                        .selected_text(text)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut editor.target.folder, None, "고르지 않음");
                            for (f, name) in &choices.folders {
                                if hidden.get(*f) == Some(&true) {
                                    continue;
                                }
                                ui.selectable_value(&mut editor.target.folder, Some(*f), name);
                            }
                        });
                });
                ui.horizontal(|ui| {
                    side(ui, "프로젝트");
                    let before = editor.target.project;
                    let text = editor
                        .target
                        .project
                        .map_or_else(|| "고르지 않음".to_string(), |p| choices.project(p));
                    egui::ComboBox::from_id_salt("rule_project")
                        .width(200.)
                        .truncate()
                        .selected_text(text)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut editor.target.project, None, "고르지 않음");
                            for (p, name) in &choices.projects {
                                ui.selectable_value(&mut editor.target.project, Some(*p), name);
                            }
                        });
                    if editor.target.project != before {
                        editor.target.project_folder = None;
                    }
                    if let Some(p) = editor.target.project {
                        let text = editor
                            .target
                            .project_folder
                            .map_or_else(|| "폴더 없이".to_string(), |f| choices.project_folder(f));
                        egui::ComboBox::from_id_salt("rule_project_folder")
                            .width(200.)
                            .truncate()
                            .selected_text(text)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut editor.target.project_folder,
                                    None,
                                    "폴더 없이",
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
                    .filter(|p| !matches!(p, RuleProblem::Query(_) | RuleProblem::NoTarget))
                {
                    ui.colored_label(ui.visuals().error_fg_color, p.message());
                }
                ui.add_space(12.);
                ui.label(RichText::new("언제").strong());
                let label = editor.mode.label();
                let at = RunMode::OFFERED.iter().position(|m| m.label() == label);
                let mut at = at.unwrap_or(0);
                if ui::segmented(ui, &mut at, &RunMode::OFFERED.map(RunMode::label)) {
                    editor.mode = RunMode::OFFERED[at];
                }
                ui::hint(ui, editor.mode.explain());
                ui.add_space(12.);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("이름").strong());
                    let hint = if problems.is_empty() {
                        self.revamp_rule_name(&editor.query.draft.query)
                    } else {
                        "비워 두면 알아서 지어요".into()
                    };
                    ui.add(
                        egui::TextEdit::singleline(&mut editor.query.draft.name)
                            .char_limit(super::m5::NAME_MAX)
                            .hint_text(shorten(&hint, 24))
                            .desired_width(280.),
                    );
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
        // The rules were changed meanwhile, from here maybe: looked at anew,
        // with what was unticked left so.
        if preview.seen != self.catalog.m5.revision {
            if preview.rules != self.catalog.m5.rules_revision() {
                preview = self.revamp_suggest_again(&preview, preview.range);
            }
            preview.seen = self.catalog.m5.revision;
        }
        let mut open = true;
        let mut done = None;
        let mut range = preview.range;
        let mut act = None;
        ui::dialog(
            ctx,
            "catalog_suggestions",
            "자동분류",
            [620., 540.],
            true,
            &mut open,
            |ui| {
                if ui::escape_pressed(ui) {
                    done = Some(false);
                }
                let (answer, asked) = self.revamp_preview_footer(ui, &preview);
                done = answer.or(done);
                act = asked;
                if preview.filtered && !preview.triggered {
                    let mut all = usize::from(range == Range::All);
                    let every = format!("미분류 전체 {}개", preview.unfiled);
                    if ui::segmented(ui, &mut all, &["지금 보이는 메모", &every]) {
                        range = [Range::Shown, Range::All][all];
                    }
                    ui.add_space(8.);
                }
                if preview.rows.is_empty() {
                    if self.revamp_preview_empty(ui, &preview) {
                        act = Some(RuleAct::New);
                    }
                    return;
                }
                ui.horizontal(|ui| {
                    let found = format!("메모 {}개가 갈 곳을 찾았어요", preview.rows.len());
                    ui.label(RichText::new(found).size(15.).strong());
                    if preview.rows.len() > 1 {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add_space(14.);
                            let ready = || preview.rows.iter().filter(|r| r.ready());
                            let any = ready().next().is_some();
                            let mut all = any && ready().all(|r| r.selected);
                            let tick = egui::Checkbox::new(&mut all, "모두");
                            if ui.add_enabled(any, tick).changed() {
                                for row in &mut preview.rows {
                                    row.selected = all && row.ready();
                                }
                            }
                        });
                    }
                });
                ui.add_space(6.);
                let rows = &mut preview.rows;
                ui.spacing_mut().item_spacing.y = 4.;
                egui::ScrollArea::vertical().auto_shrink(false).show_rows(
                    ui,
                    SUGGESTION,
                    rows.len(),
                    |ui, range| {
                        for row in &mut rows[range] {
                            if let Some(rule) = self.revamp_suggestion_row(ui, row) {
                                act = Some(RuleAct::Edit(rule));
                            }
                        }
                    },
                );
            },
        );
        match act {
            Some(RuleAct::New) => {
                self.catalog.revamp.rules.editor = Some(RuleEditor::new(None));
            }
            Some(RuleAct::Edit(id)) => {
                let rule = self.catalog.m5.rule(id);
                self.catalog.revamp.rules.editor = rule.map(|r| RuleEditor::new(Some(r)));
            }
            Some(RuleAct::All) => self.catalog.revamp.rules.manager = true,
            None => {}
        }
        if range != preview.range {
            preview = self.revamp_suggest_again(&preview, range);
        }
        // Asked for by a rule: what was not wanted is not asked about again.
        let left = |all: bool| -> Vec<usize> {
            let rows = preview.rows.iter().filter(|r| all || !r.selected);
            rows.filter(|_| preview.triggered).map(|r| r.id).collect()
        };
        match done {
            Some(true) => {
                let left = left(false);
                if self.revamp_apply_suggestions(&preview) {
                    self.revamp_decline_suggestions(&left);
                } else {
                    // Something changed: worked out again, the window stays.
                    let again = self.revamp_suggest_again(&preview, preview.range);
                    if again.triggered && again.rows.is_empty() {
                        self.toast = "그사이 메모나 규칙이 바뀌어 옮기지 않았어요".into();
                    } else {
                        self.catalog.revamp.rules.preview = Some(again);
                    }
                }
            }
            None if open => self.catalog.revamp.rules.preview = Some(preview),
            _ => self.revamp_decline_suggestions(&left(true)),
        }
    }

    /// The lower edge of the suggestions: the one button that moves them,
    /// and the rules. Returns the answer, and what was asked about rules.
    fn revamp_preview_footer(
        &self,
        ui: &mut egui::Ui,
        preview: &Preview,
    ) -> (Option<bool>, Option<RuleAct>) {
        let (mut answer, mut act) = (None, None);
        let n = preview.rows.iter().filter(|r| r.selected).count();
        let rules = self.catalog.m5.rules.len();
        let editable = !self.catalog.m5.read_only();
        egui::TopBottomPanel::bottom(ui.id().with("suggestions_footer"))
            .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                top: 12,
                ..Default::default()
            }))
            .show_separator_line(false)
            .resizable(false)
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    if rules > 0 {
                        let tip = "정해 둔 규칙을 보고 고쳐요";
                        if icons::text_button(ui, Icon::Edit, "규칙 고치기", tip).clicked() {
                            act = Some(RuleAct::All);
                        }
                    }
                    if !preview.rows.is_empty() || rules > 0 {
                        let tip = "어떤 메모를 어디로 보낼지 정해요";
                        let add = |ui: &mut egui::Ui| {
                            icons::text_button(ui, Icon::Plus, "새 규칙", tip).clicked()
                        };
                        if ui.add_enabled_ui(editable, add).inner {
                            act = Some(RuleAct::New);
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !preview.rows.is_empty() {
                            let name = format!("{n}개 옮기기");
                            let go = ui.add_enabled_ui(n > 0, |ui| ui::primary(ui, &name));
                            let go = go.inner.on_disabled_hover_text("옮길 메모를 골라 주세요");
                            if go.clicked() {
                                answer = Some(true);
                            }
                        }
                        if ui.button("닫기").clicked() {
                            answer = Some(false);
                        }
                    });
                });
            });
        (answer, act)
    }

    /// No memo has a place to go: why, and what helps. Whether a rule is
    /// asked for.
    fn revamp_preview_empty(&self, ui: &mut egui::Ui, preview: &Preview) -> bool {
        let mut new = false;
        ui.add_space((ui.available_height() * 0.5 - 90.).max(8.));
        ui.vertical_centered(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(34.), Sense::hover());
            icons::paint_icon(ui.painter(), rect, Icon::AutoSort, ui::t(ui).faint);
            ui.add_space(8.);
            let none = preview.looked == 0;
            let what = if none {
                "모두 제자리에 있어요".to_string()
            } else {
                format!("미분류 메모 {}개가 어디로 갈지 아직 몰라요", preview.looked)
            };
            ui.label(RichText::new(what).size(15.).strong());
            ui.add_space(4.);
            if none {
                ui::hint(ui, "미분류 메모가 생기면 여기서 한 번에 옮길 수 있어요");
                return;
            }
            ui::hint(
                ui,
                "제목이나 내용에 프로젝트·폴더 이름이 있으면 찾아 드려요",
            );
            ui::hint(
                ui,
                "‘회의’가 있으면 회의록으로 보내는 규칙도 만들 수 있어요",
            );
            ui.add_space(14.);
            let editable = !self.catalog.m5.read_only();
            let add = |ui: &mut egui::Ui| ui::primary(ui, "규칙 만들기").clicked();
            new = ui.add_enabled_ui(editable, add).inner;
        });
        new
    }

    /// One memo and where it goes; a click ticks it. Returns the rule whose
    /// name was clicked.
    fn revamp_suggestion_row(&self, ui: &mut egui::Ui, row: &mut Suggestion) -> Option<u64> {
        let note = &self.data.notes[row.id];
        let title = match note.title.trim() {
            "" => "제목 없음",
            title => title,
        };
        let size = Vec2::new(ui.available_width() - 14., SUGGESTION);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let tone = ui::t(ui);
        let r = ui.interact(rect, ui.id().with(("suggestion", row.id)), Sense::click());
        ui.painter().rect_filled(rect, 8., tone.field);
        if r.hovered() {
            ui.painter().rect_filled(rect, 8., tone.hover);
        }
        let ready = row.ready();
        row.selected &= ready;
        let middle = (rect.left() + 40. + (rect.width() - 40.) * 0.54).round();
        let part = |ui: &mut egui::Ui, left: f32, right: f32, id: &str| {
            let at = egui::Rect::from_x_y_ranges(left..=right.max(left), rect.y_range());
            ui.new_child(
                egui::UiBuilder::new()
                    .id_salt((id, row.id))
                    .max_rect(at)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            )
        };
        let mut check = part(ui, rect.left() + 12., rect.left() + 34., "tick");
        check.add_enabled_ui(ready, |ui| {
            let r = ui.add(egui::Checkbox::without_text(&mut row.selected));
            r.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ready, row.selected, title)
            });
        });
        if r.clicked() && ready {
            row.selected = !row.selected;
        }
        if !note.body.trim().is_empty() {
            r.on_hover_text(shorten(note.body.trim(), 160));
        }
        let mut rule = None;
        let mut left = part(ui, rect.left() + 40., middle - 14., "memo");
        left.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(4., 2.);
            ui.add_space(7.);
            let name = RichText::new(title).size(14.).color(tone.ink);
            ui.add(egui::Label::new(name).truncate().selectable(false));
            ui.horizontal(|ui| rule = self.revamp_suggestion_why(ui, row));
        });
        let arrow = egui::Rect::from_center_size(
            egui::pos2(middle - 4., rect.center().y),
            Vec2::splat(12.),
        );
        icons::paint_icon(ui.painter(), arrow, Icon::ChevronRight, tone.faint);
        // The view's own kind of place first.
        let mut right = part(ui, middle + 8., rect.right() - 10., "places");
        right.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            let both = row.folder != Proposal::None && row.project != Proposal::None;
            ui.add_space((SUGGESTION - if both { 48. } else { 24. }) * 0.5);
            let line = |ui: &mut egui::Ui, add: &mut dyn FnMut(&mut egui::Ui)| {
                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), 24.),
                    egui::Layout::left_to_right(egui::Align::Center),
                    add,
                );
            };
            let folder = |f: &usize| self.catalog_folder_path(*f);
            let place = |p: &ProjectLocation| self.revamp_place_name(*p);
            let mut folders = |ui: &mut egui::Ui| {
                line(ui, &mut |ui| {
                    proposal(ui, Icon::Folder, "폴더", &mut row.folder, &folder)
                });
            };
            if self.revamp_tab() == FOLDER_TAB {
                folders(ui);
            }
            line(ui, &mut |ui| {
                proposal(ui, Icon::Grid, "프로젝트", &mut row.project, &place)
            });
            if self.revamp_tab() != FOLDER_TAB {
                folders(ui);
            }
        });
        // Just decided: it goes along.
        if !ready && row.ready() {
            row.selected = true;
        }
        rule
    }

    /// Why a memo goes there, in small letters. A rule's name leads to it.
    fn revamp_suggestion_why(&self, ui: &mut egui::Ui, row: &Suggestion) -> Option<u64> {
        // Each reason with the name it is about.
        let mut why = row
            .project
            .named(&|p| self.revamp_place_name(ProjectLocation::root(p.project)));
        why.extend(
            row.folder
                .named(&|f| self.catalog.folders[*f].title.clone()),
        );
        let muted = ui::t(ui).muted;
        let text = |s: &str| RichText::new(s).size(11.5).color(muted);
        let mut clicked = None;
        let mut told: Vec<String> = Vec::new();
        for (reason, name) in why {
            let name = shorten(&name, 14);
            let line = match reason {
                Why::Title => format!("제목에 ‘{name}’"),
                Why::Text => format!("내용에 ‘{name}’"),
                Why::Rule(id) => match self.catalog.m5.rule(id) {
                    Some(rule) => format!("규칙 ‘{}’", shorten(&rule.name, 14)),
                    None => continue,
                },
            };
            if told.contains(&line) {
                continue;
            }
            if !told.is_empty() {
                ui.label(text("·"));
            }
            match reason {
                Why::Rule(id) => {
                    let what = self.catalog.m5.rule(id).map(|r| self.revamp_rule_line(r));
                    let tip = format!("{} · 눌러서 고치기", what.unwrap_or_default());
                    if ui.link(text(&line)).on_hover_text(tip).clicked() {
                        clicked = Some(id);
                    }
                }
                _ => {
                    let label = egui::Label::new(text(&line)).truncate();
                    ui.add(label.selectable(false));
                }
            }
            told.push(line);
        }
        clicked
    }
}

const LEAVE: &str = "그대로 두기";
/// Height of a suggestion.
const SUGGESTION: f32 = 54.;

/// What was asked for about the rules.
#[derive(Clone, Copy)]
enum RuleAct {
    New,
    Edit(u64),
    All,
}

/// Where a memo goes on one side: the place, or a choice of several.
fn proposal<T: Clone + PartialEq>(
    ui: &mut egui::Ui,
    icon: Icon,
    kind: &str,
    proposal: &mut Proposal<T>,
    name: &dyn Fn(&T) -> String,
) {
    if *proposal == Proposal::None {
        return;
    }
    let tone = ui::t(ui);
    let (at, r) = ui.allocate_exact_size(Vec2::splat(16.), Sense::hover());
    icons::paint_icon(ui.painter(), at, icon, tone.muted);
    r.on_hover_text(kind);
    match proposal {
        Proposal::None => {}
        Proposal::One(to, _) => {
            let text = RichText::new(name(to)).size(13.5).color(tone.ink);
            ui.add(egui::Label::new(text).truncate().selectable(false));
        }
        Proposal::Conflict(list, choice) => {
            let chosen = choice.and_then(|k| list.get(k));
            let text = match (chosen, *choice) {
                (Some((to, _)), _) => name(to),
                (None, Some(_)) => LEAVE.into(),
                (None, None) => "어디로 보낼까요?".into(),
            };
            egui::ComboBox::from_id_salt(kind)
                .width(ui.available_width() - 6.)
                .truncate()
                .selected_text(text)
                .show_ui(ui, |ui| {
                    for (k, (to, _)) in list.iter().enumerate() {
                        ui.selectable_value(choice, Some(k), name(to));
                    }
                    ui.selectable_value(choice, Some(list.len()), LEAVE);
                });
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
            Icon::AutoSort,
            "자동분류 — 미분류 메모가 갈 곳을 찾아 줘요",
        )
        .clicked()
    }
}

#[cfg(test)]
mod tests {
    use super::super::appearance::tests::app;
    use super::super::batch::Action as BatchAction;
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
        a.revamp_run_changed_rules(&[]);
        assert_eq!(a.catalog.assignments.get(&5), Some(&1));
        assert_eq!(a.catalog.revamp.rules.log.len(), 1);
        a.catalog_history(false);
        let rec = crate::storage::note_record(&a.data.notes[5]);
        assert!(!a.revamp_stamp_content(5, &rec));
        a.revamp_run_changed_rules(&[]);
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
        a.revamp_run_changed_rules(&[]);
        assert!(a.catalog.revamp.rules.preview.is_none(), "no window");
        assert_eq!(a.catalog.revamp.rules.suggested, [5]);
        let preview = a.triggered_preview(a.triggered_rows(&[5]));
        assert!(!preview.rows[0].ready());
        assert!(!a.catalog.assignments.contains_key(&5));
        a.catalog.m5.rules[1].mode = RunMode::Manual;
        a.catalog.m5.rules[0].mode = RunMode::Suggest;
        a.revamp_queue_rule_check(5);
        a.revamp_run_changed_rules(&[]);
        assert_eq!(a.catalog.revamp.rules.suggested, [5]);
        a.catalog.m5.rules[0].mode = RunMode::Confirm;
        a.revamp_queue_rule_check(5);
        a.revamp_run_changed_rules(&[]);
        assert_eq!(a.catalog.revamp.rules.suggested, [5]);
        let preview = a.triggered_preview(a.triggered_rows(&[5]));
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
        assert_eq!(b.folder, Proposal::One(3, vec![Why::Rule(1)]));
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
        assert_eq!(
            rows[0].folder,
            Proposal::One(4, vec![Why::Rule(a), Why::Rule(b)])
        );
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
    fn a_memo_goes_to_its_folder_while_its_project_is_left_open() {
        let mut a = app();
        let m = memos(&mut a, &["D 알파 베타"])[0];
        a.revamp_open_suggestions();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        run(&mut a, &ctx, vec![]);
        let row = &a.catalog.revamp.rules.preview.as_ref().unwrap().rows[0];
        assert!(row.project.conflict() && !row.ready());
        // The choice as it is made with the mouse.
        let choose = |a: &mut App, name: &str| {
            let out = run(a, &ctx, vec![]);
            let texts = super::super::appearance::tests::texts(&out);
            let at = texts.iter().rev().find(|(t, _)| t == name);
            click(a, &ctx, at.unwrap_or_else(|| panic!("{name}")).1.center());
        };
        choose(&mut a, "어디로 보낼까요?");
        choose(&mut a, "그대로 두기");
        let out = run(&mut a, &ctx, vec![]);
        click(&mut a, &ctx, button(&out, "1개 옮기기").unwrap());
        assert_eq!(a.catalog.assignments.get(&m), Some(&4));
        assert_eq!(a.data.notes[m].project, None);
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
    fn sorting_is_one_click_from_the_tools_and_needs_no_rule() {
        let mut app = app();
        // No rule: "D" is the name of a folder, "알파" of a project.
        let m = memos(&mut app, &["D 정리", "점심", "주간 보고"]);
        app.data.notes[m[2]].body = "알파 하위 일정과 알파 예산".into();
        app.catalog.nav.views[PROJECT_TAB].layout = super::super::nav::LAYOUT_CARDS;
        for tab in [FOLDER_TAB, PROJECT_TAB] {
            app.catalog.tab = tab;
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            run(&mut app, &ctx, vec![]);
            let out = run(&mut app, &ctx, vec![]);
            let tool = button(&out, "자동분류 — 미분류 메모가 갈 프로").expect("in the toolbar");
            let select = button(&out, "여러 개 선택").unwrap();
            let away = tool - select;
            assert!(away.y == 0. && (32. ..80.).contains(&away.x), "beside it");
            click(&mut app, &ctx, tool);
            let preview = app.catalog.revamp.rules.preview.as_ref().unwrap();
            assert_eq!(ids(preview), [m[0], m[2]]);
            assert!(preview.rows.iter().all(|r| r.selected));
            assert_eq!(preview.rows[0].folder, Proposal::One(4, vec![Why::Title]));
            let inner = ProjectLocation {
                project: Some(0),
                folder: Some(0),
            };
            assert_eq!(
                preview.rows[1].project,
                Proposal::One(inner, vec![Why::Text])
            );
            let before = state(&app);
            run(&mut app, &ctx, vec![]);
            let out = run(&mut app, &ctx, vec![]);
            click(&mut app, &ctx, button(&out, "2개 옮기기").unwrap());
            assert_eq!(app.catalog.assignments.get(&m[0]), Some(&4));
            assert_eq!(app.project_note_location(m[2]), inner);
            assert_eq!(app.catalog_toast_button(), Some("되돌리기"));
            app.catalog_toast_press();
            assert_eq!(state(&app), before, "one undo");
        }
    }

    #[test]
    fn a_rule_comes_before_a_name_and_hidden_or_finished_places_are_no_places() {
        let mut app = app();
        let m = memos(&mut app, &["D 회의", "베타 회의"]);
        rule(&mut app, "회의", vec![title("회의")], to_folder(3));
        let preview = app.revamp_suggest(FOLDER_TAB, Range::All);
        let why = vec![Why::Rule(1)];
        assert_eq!(preview.rows[0].folder, Proposal::One(3, why.clone()));
        assert_eq!(preview.rows[1].folder, Proposal::One(3, why));
        assert_eq!(
            preview.rows[1].project,
            Proposal::One(ProjectLocation::root(Some(1)), vec![Why::Title])
        );
        app.catalog.m5.remove_rule(1);
        app.revamp_hide_folders(&[4]);
        app.catalog
            .nav
            .set_status(1, super::super::nav::ProjectStatus::Archived);
        assert!(app.revamp_suggest(FOLDER_TAB, Range::All).rows.is_empty());
        // The deepest of folders within each other; two places are a choice.
        app.data.notes[m[0]].title = "A의 B1과 C".into();
        let preview = app.revamp_suggest(FOLDER_TAB, Range::All);
        let row = &preview.rows[0];
        let Proposal::Conflict(places, None) = &row.folder else {
            panic!("{row:?}");
        };
        assert_eq!(places.iter().map(|p| p.0).collect::<Vec<_>>(), [2, 3]);
        assert!(!row.selected);
    }

    #[test]
    fn a_rule_made_from_the_suggestions_shows_in_them_at_once() {
        let mut app = app();
        let m = memos(&mut app, &["장보기", "D 정리"]);
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        app.revamp_open_suggestions();
        let preview = app.catalog.revamp.rules.preview.as_mut().unwrap();
        assert_eq!(ids(preview), [m[1]]);
        preview.rows[0].selected = false;
        run(&mut app, &ctx, vec![]);
        let out = run(&mut app, &ctx, vec![]);
        click(&mut app, &ctx, button(&out, "새 규칙").unwrap());
        let mut editor = app.catalog.revamp.rules.editor.take().unwrap();
        editor.query.draft.query.conditions = vec![title("장보기")];
        editor.target = to_folder(3);
        assert!(app.revamp_save_rule(&editor));
        assert_eq!(app.catalog.m5.rules[0].name, "장보기", "named by its word");
        run(&mut app, &ctx, vec![]);
        let preview = app.catalog.revamp.rules.preview.as_ref().unwrap();
        assert_eq!(ids(preview), m);
        assert!(preview.rows[0].selected && !preview.rows[1].selected);
    }

    /// Thousands of memos and names are looked through at once.
    #[test]
    fn names_are_looked_for_quickly() {
        let mut app = app();
        let titles: Vec<String> = (0..3000).map(|k| format!("작업 {k}번 정리")).collect();
        let refs: Vec<&str> = titles.iter().map(String::as_str).collect();
        for id in memos(&mut app, &refs) {
            app.data.notes[id].body = "오늘 할 일을 적어 두는 글이에요. ".repeat(20);
        }
        for k in 0..500 {
            app.data.projects.push(format!("작업 {k}번"));
        }
        let start = std::time::Instant::now();
        let preview = app.revamp_suggest(PROJECT_TAB, Range::All);
        assert_eq!(preview.rows.len(), 500);
        assert!(start.elapsed().as_secs_f64() < 5., "(debug build)");
        println!("{:?}", start.elapsed());
    }

    #[test]
    fn the_unfiled_rows_suggestion_icon_opens_the_suggestions_and_applies() {
        let mut app = app();
        let m = memos(&mut app, &["회의 메모"]);
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        run(&mut app, &ctx, vec![]);
        let out = run(&mut app, &ctx, vec![]);
        // Nothing to go by yet: it says so and offers to make a rule.
        let icon = button(&out, "자동분류 — 미분류 메모가 갈 곳").expect("the icon");
        click(&mut app, &ctx, icon);
        assert!(app.catalog.revamp.rules.preview.is_some());
        run(&mut app, &ctx, vec![]);
        let out = run(&mut app, &ctx, vec![]);
        click(&mut app, &ctx, button(&out, "규칙 만들기").unwrap());
        assert!(app.catalog.revamp.rules.editor.is_some());
        app.catalog.revamp.rules = Default::default();
        rule(&mut app, "회의", vec![title("회의")], to_folder(3));
        run(&mut app, &ctx, vec![]);
        let out = run(&mut app, &ctx, vec![]);
        let icon = button(&out, "자동분류 — 미분류 메모가 갈 곳").unwrap();
        click(&mut app, &ctx, icon);
        assert!(app.catalog.revamp.rules.preview.is_some());
        run(&mut app, &ctx, vec![]);
        let out = run(&mut app, &ctx, vec![]);
        click(
            &mut app,
            &ctx,
            button(&out, "1개 옮기기").expect("the apply button"),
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

    /// The rightmost text that reads so: the preview is right of the list.
    fn in_preview(out: &egui::FullOutput, text: &str) -> egui::Pos2 {
        super::super::appearance::tests::texts(out)
            .into_iter()
            .filter(|(t, _)| t == text)
            .map(|(_, r)| r.center())
            .max_by(|a, b| a.x.total_cmp(&b.x))
            .unwrap_or_else(|| panic!("no ‘{text}’"))
    }

    fn at_time(app: &mut App, ctx: &egui::Context, time: f64) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(1200., 800.),
            )),
            time: Some(time),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| app.catalog_ui(ui));
        });
    }

    fn saved(app: &mut App, id: usize) {
        let rec = crate::storage::note_record(&app.data.notes[id]);
        app.revamp_stamp_content(id, &rec);
    }

    fn typed(app: &mut App, ctx: &egui::Context, text: &str) {
        run(app, ctx, vec![egui::Event::Text(text.into())]);
        run(app, ctx, vec![]);
    }

    #[test]
    fn a_memo_is_filed_by_a_rule_only_once_it_is_not_written_in_any_more() {
        let mut a = app();
        let other = memos(&mut a, &["다른 메모"])[0];
        a.revamp_activity_loaded();
        rule(&mut a, "회의", vec![title("회의")], to_folder(3));
        a.catalog.m5.rules[0].mode = RunMode::Auto;
        a.catalog.selected = Some(5);
        let ctx = egui::Context::default();
        run(&mut a, &ctx, vec![]);
        let out = run(&mut a, &ctx, vec![]);
        let field = in_preview(&out, "메모 5");
        click(&mut a, &ctx, field);
        let end = egui::Event::Key {
            key: egui::Key::End,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        run(&mut a, &ctx, vec![end]);
        typed(&mut a, &ctx, " 회의");
        assert_eq!(a.data.notes[5].title, "메모 5 회의");
        saved(&mut a, 5);
        run(&mut a, &ctx, vec![]);
        run(&mut a, &ctx, vec![]);
        typed(&mut a, &ctx, "록");
        assert_eq!(a.data.notes[5].title, "메모 5 회의록");
        assert_eq!(
            a.data.notes[other].title, "다른 메모",
            "not in another memo"
        );
        assert_eq!(a.catalog.selected, Some(5));
        assert!(!a.catalog.assignments.contains_key(&5), "still written in");
        // The keyboard goes elsewhere: now it is filed.
        ctx.memory_mut(|m| m.request_focus(catalog_list_focus()));
        run(&mut a, &ctx, vec![]);
        at_time(&mut a, &ctx, 60.);
        at_time(&mut a, &ctx, 61.);
        assert_eq!(a.catalog.assignments.get(&5), Some(&3));
    }

    #[test]
    fn a_memo_is_not_filed_while_a_menu_of_it_is_open() {
        let mut a = app();
        a.revamp_activity_loaded();
        rule(&mut a, "회의", vec![title("회의")], to_folder(3));
        a.catalog.m5.rules[0].mode = RunMode::Auto;
        a.catalog.selected = Some(5);
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        run(&mut a, &ctx, vec![]);
        let out = run(&mut a, &ctx, vec![]);
        click(&mut a, &ctx, in_preview(&out, "메모 5"));
        typed(&mut a, &ctx, "회의");
        let out = run(&mut a, &ctx, vec![]);
        click(&mut a, &ctx, button(&out, "프로젝트 선택").unwrap());
        assert!(crate::float::open_now(&ctx));
        saved(&mut a, 5);
        for k in 0..8 {
            at_time(&mut a, &ctx, 60. + k as f64);
        }
        assert!(!a.catalog.assignments.contains_key(&5), "still at work");
        assert!(crate::float::open_now(&ctx));
        // A click beside the menu closes it.
        let list = egui::pos2(600., 790.);
        click(&mut a, &ctx, list);
        assert!(!crate::float::open_now(&ctx));
        for k in 0..3 {
            at_time(&mut a, &ctx, 70. + k as f64);
        }
        assert_eq!(a.catalog.assignments.get(&5), Some(&3));
    }

    /// The main window may stay open for days with the caret in a memo.
    #[test]
    fn a_memo_that_waits_for_the_rules_does_not_keep_the_program_awake() {
        for selecting in [false, true] {
            let mut a = app();
            a.revamp_activity_loaded();
            rule(&mut a, "회의", vec![title("회의")], to_folder(3));
            a.catalog.m5.rules[0].mode = RunMode::Auto;
            a.catalog.selected = Some(5);
            let ctx = egui::Context::default();
            run(&mut a, &ctx, vec![]);
            let out = run(&mut a, &ctx, vec![]);
            click(&mut a, &ctx, in_preview(&out, "메모 5"));
            typed(&mut a, &ctx, "회의");
            a.catalog.selection.active = selecting;
            saved(&mut a, 5);
            // Another program is in front.
            let away = |a: &mut App, time: f64| {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        Vec2::new(1200., 800.),
                    )),
                    time: Some(time),
                    focused: false,
                    ..Default::default()
                };
                let out = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| a.catalog_ui(ui));
                });
                out.viewport_output[&egui::ViewportId::ROOT].repaint_delay
            };
            for k in 0..5 {
                away(&mut a, 100. + k as f64);
            }
            assert!(!a.catalog.revamp.rules.pending.is_empty(), "it waits");
            let next = away(&mut a, 110.);
            assert!(next.as_secs() > 20, "{next:?} {selecting}");
        }
    }

    /// Whatever memo comes next, the letters meant for one never reach it.
    #[test]
    fn the_title_field_of_the_preview_belongs_to_its_memo() {
        let mut a = app();
        let other = memos(&mut a, &["다른 메모"])[0];
        a.catalog.selected = Some(5);
        let ctx = egui::Context::default();
        run(&mut a, &ctx, vec![]);
        let out = run(&mut a, &ctx, vec![]);
        let field = in_preview(&out, "메모 5");
        click(&mut a, &ctx, field);
        assert!(ctx.memory(|m| m.focused().is_some()));
        a.catalog.selected = Some(other);
        run(&mut a, &ctx, vec![]);
        typed(&mut a, &ctx, "가");
        assert_eq!(a.data.notes[other].title, "다른 메모");
    }

    #[test]
    fn a_rule_that_asks_waits_in_the_bar_and_never_opens_by_itself() {
        let mut a = app();
        a.revamp_activity_loaded();
        rule(&mut a, "회의", vec![title("회의")], to_folder(3));
        a.catalog.m5.rules[0].mode = RunMode::Confirm;
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        run(&mut a, &ctx, vec![]);
        let edit = |a: &mut App, text: &str| {
            a.data.notes[5].title = text.into();
            saved(a, 5);
            run(a, &ctx, vec![]);
            run(a, &ctx, vec![])
        };
        let out = edit(&mut a, "회의");
        assert!(a.catalog.revamp.rules.preview.is_none(), "no window");
        let see = button(&out, "분류 추천 1건 보기").expect("told above the list");
        click(&mut a, &ctx, see);
        let rows = &a.catalog.revamp.rules.preview.as_ref().unwrap().rows;
        assert!(rows.len() == 1 && rows[0].selected);
        // Closed without moving it: it is not asked about again...
        run(&mut a, &ctx, vec![]);
        let out = run(&mut a, &ctx, vec![]);
        let close = button(&out, "닫기").expect("the way out");
        click(&mut a, &ctx, close);
        assert!(a.catalog.revamp.rules.preview.is_none());
        let out = edit(&mut a, "회의 둘");
        assert!(button(&out, "분류 추천 1건").is_none());
        // ...until a rule changes.
        a.catalog.m5.rules[0].name = "다른 이름".into();
        let out = edit(&mut a, "회의 셋");
        assert!(button(&out, "분류 추천 1건 보기").is_some());
    }

    #[test]
    fn what_was_taken_back_or_out_is_left_alone_until_the_rules_change() {
        for by_undo in [true, false] {
            let mut a = app();
            a.revamp_activity_loaded();
            rule(&mut a, "회의", vec![title("회의")], to_folder(3));
            a.catalog.m5.rules[0].mode = RunMode::Auto;
            let ctx = egui::Context::default();
            run(&mut a, &ctx, vec![]);
            let edit = |a: &mut App, text: &str| {
                a.data.notes[5].title = text.into();
                saved(a, 5);
                run(a, &ctx, vec![]);
                a.catalog.assignments.get(&5).copied()
            };
            assert_eq!(edit(&mut a, "회의"), Some(3));
            if by_undo {
                a.catalog_history(false);
            } else {
                a.catalog_batch_action(vec![5], BatchAction::Folder(None));
            }
            assert!(!a.catalog.assignments.contains_key(&5));
            assert_eq!(edit(&mut a, "회의 둘"), None, "undo: {by_undo}");
            // Also after a new start.
            let kept = a.snapshot(&std::env::temp_dir());
            a.restore(&serde_json::from_str(&serde_json::to_string(&kept).unwrap()).unwrap());
            a.catalog.tab = FOLDER_TAB;
            assert_eq!(edit(&mut a, "회의 두울"), None, "undo: {by_undo}");
            a.catalog.m5.rules[0].name = "다른 이름".into();
            assert_eq!(edit(&mut a, "회의 셋"), Some(3), "undo: {by_undo}");
        }
    }

    /// Whatever goes on around a memo that is written in, the letters land in
    /// it and nowhere else.
    #[test]
    fn typing_stays_in_its_memo_whatever_changes_around_it() {
        let mut seed = 0x2545_F491_4F6C_DD1D_u64;
        let mut rnd = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 20) as usize % n
        };
        for round in 0..18 {
            let mut a = app();
            memos(&mut a, &["회의 하나", "회의 둘", "알파 셋", "넷"]);
            a.revamp_activity_loaded();
            rule(&mut a, "회의", vec![title("회의")], to_folder(3));
            rule(&mut a, "가", vec![title("가")], to_project(1, None));
            for r in &mut a.catalog.m5.rules {
                r.mode = [RunMode::Suggest, RunMode::Confirm, RunMode::Auto][rnd(3)];
            }
            a.catalog.tab = [FOLDER_TAB, PROJECT_TAB][round % 2];
            let tab = a.revamp_tab();
            a.catalog.nav.views[tab].layout = [0, 1, 3][round / 2 % 3];
            a.catalog.project_expanded = [
                ProjectBranch::Project(0),
                ProjectBranch::Project(1),
                ProjectBranch::Unfiled,
            ]
            .into();
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let mut time = 0.;
            let mut frame = |a: &mut App, events: Vec<egui::Event>, step: f64| {
                time += step;
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        Vec2::new(1200., 800.),
                    )),
                    time: Some(time),
                    events,
                    ..Default::default()
                };
                ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| a.catalog_ui(ui));
                })
            };
            frame(&mut a, vec![], 0.1);
            let shown = a.catalog.revamp.shown_order().to_vec();
            if shown.is_empty() {
                continue;
            }
            let id = shown[rnd(shown.len())];
            a.catalog.selected = Some(id);
            frame(&mut a, vec![], 0.1);
            let out = frame(&mut a, vec![], 0.1);
            if a.catalog.selected != Some(id) {
                continue;
            }
            let texts = super::super::appearance::tests::texts(&out);
            let there =
                |(t, r): &(String, egui::Rect)| *t == a.data.notes[id].title && r.left() > 330.;
            let Some(field) = texts.iter().rev().find(|t| there(t)).map(|t| t.1.center()) else {
                continue;
            };
            let press = |pressed| egui::Event::PointerButton {
                pos: field,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            frame(
                &mut a,
                vec![egui::Event::PointerMoved(field), press(true)],
                0.1,
            );
            frame(&mut a, vec![press(false)], 0.1);
            frame(&mut a, vec![], 0.1);
            let mut done = vec![];
            for _ in 0..40 {
                let what = rnd(14);
                done.push(what);
                match what {
                    0 => a.color_project(rnd(2), Some(style::PALETTE[rnd(20)])),
                    1 => a.catalog_history(rnd(2) == 0),
                    2 => a.catalog.nav.views[tab].sort = rnd(4) as u8,
                    3 => a.catalog.revamp.query[tab] = ["", "회의", "없는 말", "메"][rnd(4)].into(),
                    4 => a.catalog.nav.views[tab].body_search ^= true,
                    5 => a.catalog.nav.views[tab].status = rnd(4) as u8,
                    6 => a.catalog.nav.views[tab].starred ^= true,
                    7 => saved(&mut a, id),
                    8 => {
                        let other = rnd(a.data.notes.len());
                        if other != id {
                            a.data.notes[other].title.push('가');
                            saved(&mut a, other);
                        }
                    }
                    9 => {
                        let f = rnd(a.catalog.folders.len());
                        a.catalog.folders[f].open ^= true;
                    }
                    10 => {
                        let b = ProjectBranch::Project(rnd(2));
                        if !a.catalog.project_expanded.remove(&b) {
                            a.catalog.project_expanded.insert(b);
                        }
                    }
                    11 => {
                        let other = rnd(a.data.notes.len());
                        if other != id {
                            a.trash_note(other);
                        }
                    }
                    12 => a.catalog.nav.views[tab].period = rnd(3) as u8,
                    _ => {
                        let other = rnd(a.data.notes.len());
                        let to = [None, Some(3)][rnd(2)];
                        if other != id && !a.data.notes[other].deleted {
                            a.catalog_batch_action(vec![other], BatchAction::Folder(to));
                        }
                    }
                }
                let step = [0.05, 0.4, 5.][rnd(3)];
                frame(&mut a, vec![], step);
                let before: Vec<_> = a.data.notes.iter().map(|n| n.title.clone()).collect();
                let bodies: Vec<_> = a.data.notes.iter().map(|n| n.body.clone()).collect();
                frame(&mut a, vec![egui::Event::Text("의".into())], 0.05);
                for (k, n) in a.data.notes.iter().enumerate() {
                    let hands = k == id;
                    assert_eq!(n.title != before[k], hands, "{round} {k} {id}: {done:?}");
                    assert_eq!(n.body, bodies[k]);
                }
                assert_eq!(a.catalog.selected, Some(id), "{done:?}");
            }
        }
    }

    #[test]
    fn what_was_unticked_or_decided_stays_so_when_the_suggestions_are_made_anew() {
        let mut a = app();
        let m = memos(&mut a, &["D 하나", "D 둘", "D, A", "D 넷"]);
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        a.revamp_open_suggestions();
        let preview = a.catalog.revamp.rules.preview.as_mut().unwrap();
        assert_eq!(ids(preview), m);
        preview.rows[1].selected = false;
        let Proposal::Conflict(places, choice) = &mut preview.rows[2].folder else {
            panic!("two places");
        };
        let to = places[1].0;
        *choice = Some(1);
        preview.rows[2].selected = true;
        // One is filed meanwhile, from a sticker say: nothing moves yet.
        a.catalog.assignments.insert(m[3], 0);
        run(&mut a, &ctx, vec![]);
        let out = run(&mut a, &ctx, vec![]);
        click(&mut a, &ctx, button(&out, "3개 옮기기").unwrap());
        let preview = a.catalog.revamp.rules.preview.as_ref().expect("still open");
        assert_eq!(ids(preview), m[..3]);
        let ticks: Vec<_> = preview.rows.iter().map(|r| r.selected).collect();
        assert_eq!(ticks, [true, false, true]);
        run(&mut a, &ctx, vec![]);
        let out = run(&mut a, &ctx, vec![]);
        click(&mut a, &ctx, button(&out, "2개 옮기기").unwrap());
        assert_eq!(a.catalog.assignments.get(&m[0]), Some(&4));
        assert_eq!(a.catalog.assignments.get(&m[1]), None);
        assert_eq!(a.catalog.assignments.get(&m[2]), Some(&to));
    }

    #[test]
    fn a_window_of_the_views_does_not_hold_up_the_keys_of_the_other_tabs() {
        let mut a = app();
        memos(&mut a, &["D 하나"]);
        a.catalog.tab = FOLDER_TAB;
        for what in 0..2 {
            match what {
                0 => a.revamp_open_suggestions(),
                _ => a.revamp_open_hidden_dialog(0),
            }
            assert!(a.catalog_modal_open());
            // What a click on 목록 does.
            a.catalog.tab = 2;
            a.close_view_dialogs();
            assert!(!a.catalog_modal_open(), "{what}: nothing to be seen of it");
            a.catalog.tab = FOLDER_TAB;
            assert_eq!(a.catalog_modal_open(), what == 0, "half a rule is kept");
            a.catalog.revamp.rules.preview = None;
        }
    }

    #[test]
    fn a_new_memo_filed_from_the_list_or_by_a_rule_takes_the_projects_color() {
        let mut a = app();
        a.color_project(1, Some(style::PALETTE[0]));
        let color = style::rgb(a.catalog.styles.project_colors[&1]);
        let id = a.add_note(None);
        let made = a.data.notes[id].color;
        a.catalog_move_to_project(&[id], ProjectLocation::root(Some(1)));
        assert_eq!(a.data.notes[id].color, color);
        a.catalog_history(false);
        assert_eq!(a.data.notes[id].color, made);
        a.data.notes[id].title = "베타 회의".into();
        let preview = a.revamp_suggest(PROJECT_TAB, Range::All);
        assert!(a.revamp_apply_suggestions(&preview));
        assert_eq!(a.data.notes[id].project, Some(1));
        assert_eq!(a.data.notes[id].color, color);
    }

    #[test]
    fn of_folders_inside_a_project_the_deepest_that_is_named_counts() {
        let mut a = app();
        let base = a.catalog.project_folders.len();
        for (k, t) in ["기획실", "중간", "초안함"].into_iter().enumerate() {
            a.catalog.project_folders.push(ProjectFolder {
                project: 1,
                parent: k.checked_sub(1).map(|k| base + k),
                title: t.into(),
                deleted: false,
            });
        }
        let m = memos(&mut a, &["베타 기획실 초안함"]);
        let preview = a.revamp_suggest(PROJECT_TAB, Range::All);
        let row = preview.rows.iter().find(|r| r.id == m[0]).unwrap();
        let place = row.project.chosen().unwrap();
        assert_eq!(place.folder, Some(base + 2));
    }

    /// Commands of all kinds, one after another, are taken back and done
    /// again step by step.
    #[test]
    fn any_mix_of_commands_is_undone_and_redone_exactly() {
        let mut seed = 0xD1B5_4A32_D192_ED03_u64;
        let mut rnd = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 20) as usize % n
        };
        for round in 0..150 {
            let mut a = app();
            memos(&mut a, &["D 회의", "알파 둘", "베타 A 셋"]);
            // New ones, which take the color of their project.
            for _ in 0..3 {
                let id = a.blank_note();
                a.data.notes[id].title = "D 새 메모".into();
            }
            rule(&mut a, "회의", vec![title("회의")], to_folder(3));
            let look = |a: &App| {
                let colors: Vec<_> = a.data.notes.iter().map(|n| n.color).collect();
                let mut own: Vec<_> = a
                    .catalog
                    .styles
                    .project_colors
                    .clone()
                    .into_iter()
                    .collect();
                own.sort_unstable();
                (state(a), colors, own)
            };
            let mut seen = vec![look(&a)];
            let mut done = vec![];
            while seen.len() < 15 {
                let id = rnd(a.data.notes.len());
                let edits = a.catalog.revamp.edits;
                let what = rnd(7);
                match what {
                    0 => {
                        let to = [None, Some(1), Some(3)][rnd(3)];
                        a.catalog_batch_action(vec![id], BatchAction::Folder(to));
                    }
                    1 | 2 => {
                        let to = [None, Some(0), Some(1)][rnd(3)];
                        a.catalog_batch_action(vec![id], BatchAction::Project(to));
                    }
                    3 => {
                        let color = [None, Some(style::PALETTE[rnd(20)])][rnd(4).min(1)];
                        a.color_project(rnd(2), color);
                    }
                    4 => a.catalog_batch_action(vec![id], BatchAction::Complete(rnd(2) == 0)),
                    5 => {
                        let preview = a.revamp_suggest(rnd(2), Range::All);
                        a.revamp_apply_suggestions(&preview);
                    }
                    _ => {
                        let changes = a.revamp_color_plan(&[id]).changes;
                        a.catalog_apply_new(Edit::NoteColors(changes));
                    }
                }
                if a.catalog.revamp.edits != edits {
                    done.push(what);
                    seen.push(look(&a));
                } else if look(&a) != *seen.last().unwrap() {
                    panic!("{what} changed something that cannot be undone");
                }
            }
            for _ in 0..2 {
                for k in (0..seen.len() - 1).rev() {
                    a.catalog_history(false);
                    assert_eq!(look(&a), seen[k], "{round} {k} {done:?} {}", a.toast);
                }
                for want in &seen[1..] {
                    a.catalog_history(true);
                    assert_eq!(look(&a), *want, "{round} {done:?} {}", a.toast);
                }
            }
        }
    }

    /// A workspace with memos that have a place to go.
    fn office(dark: bool) -> App {
        let mut a = app();
        a.start_fresh();
        a.dark = dark;
        a.page = 4;
        a.data.notes = Vec::new().into();
        a.catalog.assignments.clear();
        a.catalog.project_assignments.clear();
        a.catalog.project_folders.clear();
        a.data.projects = ["신제품 출시", "홈페이지 개편", "채용"]
            .map(String::from)
            .into();
        a.catalog.folders = ["회의록", "아이디어", "영수증"]
            .map(|t| Folder {
                title: t.into(),
                parent: None,
                open: true,
                deleted: false,
            })
            .into();
        let today = Local::now().date_naive();
        for (k, (title, body, project)) in [
            ("신제품 출시 일정 정리", "마케팅팀과 공유", None),
            ("월요일 회의록", "채용 면접 질문도 함께 정리", None),
            ("면접 질문 모음", "채용 담당자에게 전달", None),
            ("점심 메뉴", "", None),
            ("홈페이지 개편 아이디어", "첫 화면을 단순하게", None),
            ("시안 검토", "2안으로 결정", Some(1)),
            ("포장 디자인", "", Some(0)),
        ]
        .into_iter()
        .enumerate()
        {
            let mut n = Note::new(title, None, k);
            n.body = body.into();
            n.project = project;
            n.color = crate::PALETTE[k % 10];
            n.created = today.and_hms_opt(9, 0, 0).unwrap();
            a.data.notes.push(n);
        }
        a.catalog.project_expanded = (0..3)
            .map(ProjectBranch::Project)
            .chain([ProjectBranch::Unfiled])
            .collect();
        a.catalog.tab = PROJECT_TAB;
        a
    }

    fn picture(cam: &mut crate::picture::Camera, a: &mut App, window: &str, file: &str) {
        for _ in 0..4 {
            cam.frame(vec![], |ctx| {
                a.theme(ctx);
                a.main_ui(ctx);
            });
        }
        cam.save(window, file);
    }

    #[test]
    #[ignore]
    fn sorting_pictures() {
        for dark in [false, true] {
            let mut a = office(dark);
            let name = |s: &str| format!("list_{s}{}", if dark { "_dark" } else { "" });
            let mut cam = crate::picture::Camera::new(egui::vec2(1240., 760.));
            a.catalog.tab = FOLDER_TAB;
            let mut small = crate::picture::Camera::new(egui::vec2(700., 520.));
            picture(&mut small, &mut a, "", &name("small"));
            a.catalog.tab = PROJECT_TAB;
            a.catalog.revamp.rules.suggested = vec![0, 1];
            picture(&mut cam, &mut a, "", &name("view"));
            a.revamp_open_suggestions();
            picture(&mut cam, &mut a, "자동분류", &name("sort"));
            a.data.notes[0].title = "신제품 출시와 채용 일정".into();
            a.data.notes[1].title = "월요일 회의".into();
            rule(&mut a, "회의", vec![title("회의")], to_folder(0));
            a.revamp_open_suggestions();
            picture(&mut cam, &mut a, "자동분류", &name("sort_rule"));
            a.catalog.m5.rules.clear();
            for n in a.data.notes.iter_mut() {
                n.title = "장보기".into();
                n.body.clear();
            }
            a.revamp_open_suggestions();
            picture(&mut cam, &mut a, "자동분류", &name("sort_none"));
            a.catalog.revamp.rules.preview = None;
            rule(&mut a, "회의", vec![title("회의")], to_folder(0));
            rule(&mut a, "면접", vec![title("면접")], to_project(2, None));
            a.catalog.revamp.rules.manager = true;
            picture(&mut cam, &mut a, "분류 규칙", &name("rules"));
            a.catalog.revamp.rules.manager = false;
            a.catalog.revamp.rules.editor = Some(RuleEditor::new(None));
            picture(&mut cam, &mut a, "새 분류 규칙", &name("rule"));
        }
    }
}
