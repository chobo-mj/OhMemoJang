//! What M5 keeps for a workspace, in one section (`m5`) of the saved view
//! record beside the M2–M4 sections: user smart folders (M5-1), and in later
//! steps per-group sorting, classification rules, card and summary settings.
//! Entries that do not read stay as they were and are written back; fields a
//! later version added are kept; a section of a later schema is kept
//! untouched and M5 changes are refused meanwhile (`read_only`). IDs only
//! grow and are never reused. Nothing here changes memos or their places.
use super::nav::Smart;
use super::query::{Condition, QueryDef};
use super::rules::{RuleDef, RULE_LIMIT};
use super::sort::{SortPolicy, SortScope, MANUAL_LIMIT, MANUAL_TOTAL};
use super::style::Rgb;
use super::*;
use serde::{Deserialize, Serialize};

type Map = serde_json::Map<String, serde_json::Value>;

/// The section key in the saved view record.
pub(super) const SECTION: &str = "m5";
/// The schema this version writes.
pub(super) const SCHEMA: u32 = 1;
/// At most this many user smart folders.
pub(super) const SMART_LIMIT: usize = 50;
/// Names: 1 to this many characters.
pub(super) const NAME_MAX: usize = 60;

/// Shown in the project view / the folder view (`SmartDef::views` bits).
pub(super) const IN_PROJECTS: u8 = 1;
pub(super) const IN_FOLDERS: u8 = 2;

/// A user smart folder: a saved query shown as a virtual group. Its memos
/// stay where they are; deleting it changes no memo or folder.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct SmartDef {
    pub id: u64,
    pub name: String,
    /// `IN_PROJECTS` | `IN_FOLDERS`.
    pub views: u8,
    /// `smart::ICONS` index.
    pub icon: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<Rgb>,
    pub favorite: bool,
    pub query: QueryDef,
    #[serde(flatten)]
    pub other: Map,
}

impl Default for SmartDef {
    fn default() -> Self {
        Self {
            id: 0,
            name: String::new(),
            views: IN_FOLDERS,
            icon: 0,
            color: None,
            favorite: false,
            query: QueryDef::default(),
            other: Map::new(),
        }
    }
}

impl SmartDef {
    /// Whether it shows in the view `tab`.
    pub(super) fn shows_in(&self, tab: usize) -> bool {
        let bit = if tab == FOLDER_TAB {
            IN_FOLDERS
        } else {
            IN_PROJECTS
        };
        self.views & bit != 0
    }
}

/// The saved form of the section.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Rec {
    schema: u32,
    next_smart_id: u64,
    smart_folders: Vec<serde_json::Value>,
    /// `[scope, policy]` pairs (M5-2); groups without one follow the view.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    sort_policies: Vec<serde_json::Value>,
    /// `[scope, memo IDs]` hand-made orders of projects, project folders and
    /// smart folders (general folders keep theirs in the folder order record).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    manual_orders: Vec<serde_json::Value>,
    /// Classification rules (M5-3) and the next rule ID.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    rules: Vec<serde_json::Value>,
    #[serde(skip_serializing_if = "is_zero")]
    next_rule_id: u64,
    /// `[memo, folder, project]`: sides of memos the rules leave alone, and
    /// the rules it was decided under.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    settled: Vec<(usize, bool, bool)>,
    #[serde(skip_serializing_if = "is_zero")]
    settled_rules: u64,
    /// Which 최근 작업 groups show, and their periods (M5-4).
    #[serde(skip_serializing_if = "Option::is_none")]
    recent: Option<super::activity::Recent>,
    /// The smart groups listed (bits by `Smart::code`), once chosen.
    #[serde(skip_serializing_if = "Option::is_none")]
    smart_groups: Option<u32>,
    /// How project cards look (M5-5).
    #[serde(skip_serializing_if = "Option::is_none")]
    cards: Option<super::cards::CardSettings>,
    /// The work summary line is shown (M5-7; off by default).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    summary: bool,
    #[serde(flatten)]
    other: Map,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// A deleted smart folder: its place, and the order it had.
pub(super) struct KeptSmart {
    at: usize,
    def: SmartDef,
    sort: Option<SortPolicy>,
    order: Option<Vec<usize>>,
}

/// The M5 section of one workspace.
#[derive(Default)]
pub(crate) struct M5Store {
    pub(super) smart: Vec<SmartDef>,
    /// Smart folders this version could not read, written back as they are.
    raw_smart: Vec<serde_json::Value>,
    next_smart: u64,
    /// Memo orders by group (M5-2): settings other than the view's, and
    /// hand-made orders.
    pub(super) sort: BTreeMap<SortScope, SortPolicy>,
    pub(super) orders: BTreeMap<SortScope, Vec<usize>>,
    raw_sort: Vec<serde_json::Value>,
    raw_orders: Vec<serde_json::Value>,
    /// Classification rules (M5-3), in their order.
    pub(super) rules: Vec<RuleDef>,
    raw_rules: Vec<serde_json::Value>,
    next_rule: u64,
    /// Memos whose folder or project the rules decided, or the user did: a
    /// move taken back, a memo taken out, a suggestion declined. The rules
    /// leave that side of them alone until a rule changes.
    pub(super) settled: BTreeMap<usize, [bool; 2]>,
    /// `rules_revision` of the rules `settled` belongs to.
    pub(super) settled_rules: u64,
    /// The 최근 작업 groups' settings (M5-4).
    pub(super) recent: super::activity::Recent,
    /// The smart groups listed, once chosen (see `smart_shown`).
    smart_groups: Option<u32>,
    /// The project cards' settings (M5-5).
    pub(super) cards: super::cards::CardSettings,
    /// The work summary line is shown (M5-7).
    pub(super) summary: bool,
    /// Fields of the section this version does not know.
    other: Map,
    /// A section of a later schema, or not an object: kept as it was.
    unreadable: Option<serde_json::Value>,
    /// Bumped by every change.
    pub(super) revision: u64,
}

impl M5Store {
    /// Read the section out of `extra`.
    pub(crate) fn read(extra: &mut Map) -> Self {
        let mut store = Self::default();
        let Some(value) = extra.remove(SECTION) else {
            return store;
        };
        let rec = match serde_json::from_value::<Rec>(value.clone()) {
            Ok(rec) if rec.schema <= SCHEMA => rec,
            _ => {
                store.unreadable = Some(value);
                return store;
            }
        };
        let mut ids = std::collections::BTreeSet::new();
        for item in rec.smart_folders {
            match serde_json::from_value::<SmartDef>(item.clone()) {
                Ok(def) if ids.insert(def.id) => store.smart.push(def),
                _ => store.raw_smart.push(item),
            }
        }
        let highest = store.smart.iter().map(|d| d.id + 1).max().unwrap_or(1);
        store.next_smart = rec.next_smart_id.max(highest).max(1);
        for item in rec.sort_policies {
            match serde_json::from_value::<(SortScope, SortPolicy)>(item.clone()) {
                Ok((scope, policy)) if policy != SortPolicy::View && policy.valid() => {
                    store.sort.insert(scope, policy);
                }
                Ok(_) => {}
                Err(_) => store.raw_sort.push(item),
            }
        }
        for item in rec.manual_orders {
            match serde_json::from_value::<(SortScope, Vec<usize>)>(item.clone()) {
                Ok((scope, mut ids)) => {
                    let mut seen = BTreeSet::new();
                    ids.retain(|id| seen.insert(*id));
                    ids.truncate(MANUAL_LIMIT);
                    store.orders.insert(scope, ids);
                }
                Err(_) => store.raw_orders.push(item),
            }
        }
        let mut rule_ids = std::collections::BTreeSet::new();
        for item in rec.rules {
            match serde_json::from_value::<RuleDef>(item.clone()) {
                Ok(rule) if rule_ids.insert(rule.id) => store.rules.push(rule),
                _ => store.raw_rules.push(item),
            }
        }
        let highest = store.rules.iter().map(|r| r.id + 1).max().unwrap_or(1);
        store.next_rule = rec.next_rule_id.max(highest).max(1);
        let settled = rec.settled.into_iter();
        store.settled = settled.map(|(id, f, p)| (id, [f, p])).collect();
        store.settled_rules = rec.settled_rules;
        store.recent = rec.recent.unwrap_or_default();
        store.smart_groups = rec.smart_groups;
        store.cards = rec.cards.unwrap_or_default().sanitized();
        store.summary = rec.summary;
        store.other = rec.other;
        store
    }

    /// Write the section into `map` (nothing when there is nothing to keep).
    pub(crate) fn write(&self, map: &mut Map) {
        if let Some(raw) = &self.unreadable {
            map.insert(SECTION.into(), raw.clone());
            return;
        }
        if self.is_default() {
            return;
        }
        let mut list: Vec<serde_json::Value> = self
            .smart
            .iter()
            .filter_map(|d| serde_json::to_value(d).ok())
            .collect();
        list.extend(self.raw_smart.iter().cloned());
        let pairs = |items: Vec<serde_json::Value>, raw: &[serde_json::Value]| {
            let mut items = items;
            items.extend(raw.iter().cloned());
            items
        };
        let rec = Rec {
            schema: SCHEMA,
            next_smart_id: self.next_smart,
            smart_folders: list,
            sort_policies: pairs(
                self.sort
                    .iter()
                    .filter_map(|entry| serde_json::to_value(entry).ok())
                    .collect(),
                &self.raw_sort,
            ),
            manual_orders: pairs(
                self.orders
                    .iter()
                    .filter_map(|entry| serde_json::to_value(entry).ok())
                    .collect(),
                &self.raw_orders,
            ),
            rules: pairs(
                self.rules
                    .iter()
                    .filter_map(|r| serde_json::to_value(r).ok())
                    .collect(),
                &self.raw_rules,
            ),
            next_rule_id: if self.next_rule > 1 {
                self.next_rule
            } else {
                0
            },
            settled: (self.settled.iter())
                .map(|(&id, &[f, p])| (id, f, p))
                .collect(),
            settled_rules: if self.settled.is_empty() {
                0
            } else {
                self.settled_rules
            },
            recent: (self.recent != Default::default()).then_some(self.recent),
            smart_groups: self.smart_groups,
            cards: (self.cards != Default::default()).then_some(self.cards),
            summary: self.summary,
            other: self.other.clone(),
        };
        if let Ok(value) = serde_json::to_value(rec) {
            map.insert(SECTION.into(), value);
        }
    }

    pub(crate) fn is_default(&self) -> bool {
        self.unreadable.is_none()
            && self.smart.is_empty()
            && self.raw_smart.is_empty()
            && self.next_smart <= 1
            && self.sort.is_empty()
            && self.orders.is_empty()
            && self.raw_sort.is_empty()
            && self.raw_orders.is_empty()
            && self.rules.is_empty()
            && self.raw_rules.is_empty()
            && self.next_rule <= 1
            && self.settled.is_empty()
            && self.recent == super::activity::Recent::default()
            && self.smart_groups.is_none()
            && self.cards == super::cards::CardSettings::default()
            && !self.summary
            && self.other.is_empty()
    }

    /// A later version's section is kept as it is: no changes meanwhile.
    pub(super) fn read_only(&self) -> bool {
        self.unreadable.is_some()
    }

    fn bump(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    pub(super) fn smart(&self, id: u64) -> Option<&SmartDef> {
        self.smart.iter().find(|d| d.id == id)
    }

    /// Smart folders of the view `tab`, favorites first, then in their order.
    pub(super) fn smart_in(&self, tab: usize) -> Vec<&SmartDef> {
        let mut list: Vec<&SmartDef> = self.smart.iter().filter(|d| d.shows_in(tab)).collect();
        list.sort_by_key(|d| !d.favorite);
        list
    }

    /// Room for another smart folder.
    pub(super) fn can_add(&self) -> bool {
        !self.read_only() && self.smart.len() + self.raw_smart.len() < SMART_LIMIT
    }

    /// Save a new smart folder (a fresh ID); `None` when full or refused.
    pub(super) fn add_smart(&mut self, mut def: SmartDef) -> Option<u64> {
        if !self.can_add() {
            return None;
        }
        def.id = self.next_smart.max(1);
        self.next_smart = def.id + 1;
        let id = def.id;
        self.smart.push(def);
        self.bump();
        Some(id)
    }

    /// Replace the smart folder of the same ID.
    pub(super) fn update_smart(&mut self, def: SmartDef) -> bool {
        if self.read_only() {
            return false;
        }
        let Some(slot) = self.smart.iter_mut().find(|d| d.id == def.id) else {
            return false;
        };
        *slot = def;
        self.bump();
        true
    }

    pub(super) fn remove_smart(&mut self, id: u64) -> Option<SmartDef> {
        if self.read_only() {
            return None;
        }
        let at = self.smart.iter().position(|d| d.id == id)?;
        // Its order goes with it.
        self.sort.remove(&SortScope::Smart(id));
        self.orders.remove(&SortScope::Smart(id));
        self.bump();
        Some(self.smart.remove(at))
    }

    /// A smart folder with its order, to have it back after a deletion.
    pub(super) fn keep_smart(&self, id: u64) -> Option<KeptSmart> {
        let at = self.smart.iter().position(|d| d.id == id)?;
        Some(KeptSmart {
            at,
            def: self.smart[at].clone(),
            sort: self.sort.get(&SortScope::Smart(id)).cloned(),
            order: self.orders.get(&SortScope::Smart(id)).cloned(),
        })
    }

    pub(super) fn put_smart_back(&mut self, kept: KeptSmart) -> bool {
        let id = kept.def.id;
        if !self.can_add() || self.smart(id).is_some() {
            return false;
        }
        self.smart.insert(kept.at.min(self.smart.len()), kept.def);
        let scope = SortScope::Smart(id);
        self.sort.extend(kept.sort.map(|sort| (scope, sort)));
        self.orders.extend(kept.order.map(|order| (scope, order)));
        self.bump();
        true
    }

    /// How a group orders its memos (`View` when it has no setting).
    pub(super) fn policy(&self, scope: SortScope) -> SortPolicy {
        self.sort.get(&scope).cloned().unwrap_or_default()
    }

    pub(super) fn set_policy(&mut self, scope: SortScope, policy: SortPolicy) -> bool {
        if self.read_only() || !policy.valid() {
            return false;
        }
        if policy == SortPolicy::View {
            self.sort.remove(&scope);
        } else {
            self.sort.insert(scope, policy);
        }
        self.bump();
        true
    }

    /// Keep a hand-made order. Refused beyond the limits (automatic orders
    /// have none).
    pub(super) fn set_order(&mut self, scope: SortScope, ids: Vec<usize>) -> bool {
        let others: usize = self
            .orders
            .iter()
            .filter(|(s, _)| **s != scope)
            .map(|(_, v)| v.len())
            .sum();
        if self.read_only() || ids.len() > MANUAL_LIMIT || others + ids.len() > MANUAL_TOTAL {
            return false;
        }
        self.orders.insert(scope, ids);
        self.bump();
        true
    }

    /// A copy right after it, named "… 사본".
    pub(super) fn duplicate_smart(&mut self, id: u64) -> Option<u64> {
        let mut copy = self.smart(id)?.clone();
        copy.name = shorten_name(&format!("{} 사본", copy.name));
        copy.favorite = false;
        let new = self.add_smart(copy)?;
        // Right after the original.
        if let (Some(from), Some(at)) = (
            self.smart.iter().position(|d| d.id == new),
            self.smart.iter().position(|d| d.id == id),
        ) {
            let def = self.smart.remove(from);
            self.smart.insert(at + 1, def);
        }
        Some(new)
    }

    pub(super) fn toggle_favorite(&mut self, id: u64) {
        if self.read_only() {
            return;
        }
        if let Some(def) = self.smart.iter_mut().find(|d| d.id == id) {
            def.favorite = !def.favorite;
            self.bump();
        }
    }

    /// Move a smart folder one place up or down among those of `tab`.
    pub(super) fn move_smart(&mut self, id: u64, tab: usize, up: bool) {
        if self.read_only() {
            return;
        }
        // The neighbour as the list shows it: favorites are on top, and stay.
        let Some(favorite) = self.smart(id).map(|d| d.favorite) else {
            return;
        };
        let shown: Vec<usize> = (0..self.smart.len())
            .filter(|&k| self.smart[k].shows_in(tab) && self.smart[k].favorite == favorite)
            .collect();
        let Some(at) = shown.iter().position(|&k| self.smart[k].id == id) else {
            return;
        };
        let other = if up {
            at.checked_sub(1)
        } else {
            Some(at + 1).filter(|&k| k < shown.len())
        };
        if let Some(other) = other {
            self.smart.swap(shown[at], shown[other]);
            self.bump();
        }
    }

    /// Show or hide the work summary line.
    pub(super) fn set_summary(&mut self, on: bool) -> bool {
        if self.read_only() {
            return false;
        }
        self.summary = on;
        self.bump();
        true
    }

    /// Change the project cards' settings.
    pub(super) fn set_cards(
        &mut self,
        change: impl FnOnce(&mut super::cards::CardSettings),
    ) -> bool {
        if self.read_only() {
            return false;
        }
        change(&mut self.cards);
        self.cards = self.cards.sanitized();
        self.bump();
        true
    }

    /// Change the 최근 작업 settings.
    pub(super) fn set_recent(&mut self, change: impl FnOnce(&mut super::activity::Recent)) -> bool {
        if self.read_only() {
            return false;
        }
        change(&mut self.recent);
        self.recent = self.recent.sanitized();
        self.bump();
        true
    }

    /// The smart groups listed, as bits by `Smart::code`. Until chosen a few;
    /// whoever chose among 최근 작업 before there was this list keeps those.
    pub(super) fn smart_shown(&self) -> u32 {
        self.smart_groups.unwrap_or_else(|| {
            let first = Smart::bits(&Smart::FIRST);
            if self.recent.shown == super::activity::Recent::default().shown {
                return first;
            }
            let chosen = Smart::RECENT.into_iter().enumerate();
            let chosen = chosen.filter(|&(k, _)| self.recent.shows(k));
            first & !Smart::bits(&Smart::RECENT) | chosen.map(|(_, s)| s.bit()).sum::<u32>()
        })
    }

    /// List these smart groups. An older version finds the 최근 작업 ones
    /// where it looks for them.
    pub(super) fn show_smart(&mut self, groups: u32) -> bool {
        if self.read_only() {
            return false;
        }
        self.smart_groups = Some(groups);
        let recent = Smart::RECENT.iter().enumerate();
        self.recent.shown = recent
            .map(|(k, s)| u8::from(groups & s.bit() != 0) << k)
            .sum();
        self.bump();
        true
    }

    /// What the rules are now (suggestions worked out under other rules are
    /// stale).
    pub(super) fn rules_revision(&self) -> u64 {
        crate::lists::key(serde_json::to_string(&self.rules).unwrap_or_default())
    }

    pub(super) fn rule(&self, id: u64) -> Option<&RuleDef> {
        self.rules.iter().find(|r| r.id == id)
    }

    /// Save a new rule (a fresh ID); `None` when full or refused.
    pub(super) fn add_rule(&mut self, mut rule: RuleDef) -> Option<u64> {
        if self.read_only() || self.rules.len() + self.raw_rules.len() >= RULE_LIMIT {
            return None;
        }
        rule.id = self.next_rule.max(1);
        self.next_rule = rule.id + 1;
        let id = rule.id;
        self.rules.push(rule);
        self.bump();
        Some(id)
    }

    pub(super) fn update_rule(&mut self, rule: RuleDef) -> bool {
        if self.read_only() {
            return false;
        }
        let Some(slot) = self.rules.iter_mut().find(|r| r.id == rule.id) else {
            return false;
        };
        *slot = rule;
        self.bump();
        true
    }

    pub(super) fn remove_rule(&mut self, id: u64) -> Option<RuleDef> {
        if self.read_only() {
            return None;
        }
        let at = self.rules.iter().position(|r| r.id == id)?;
        self.bump();
        Some(self.rules.remove(at))
    }

    /// A deleted rule in its place again.
    pub(super) fn put_rule_back(&mut self, at: usize, rule: RuleDef) -> bool {
        let full = self.rules.len() + self.raw_rules.len() >= RULE_LIMIT;
        if self.read_only() || full || self.rule(rule.id).is_some() {
            return false;
        }
        self.rules.insert(at.min(self.rules.len()), rule);
        self.bump();
        true
    }

    /// A copy right after it, named "… 사본", switched off.
    pub(super) fn duplicate_rule(&mut self, id: u64) -> Option<u64> {
        let mut copy = self.rule(id)?.clone();
        copy.name = shorten_name(&format!("{} 사본", copy.name));
        copy.enabled = false;
        let new = self.add_rule(copy)?;
        if let (Some(from), Some(at)) = (
            self.rules.iter().position(|r| r.id == new),
            self.rules.iter().position(|r| r.id == id),
        ) {
            let rule = self.rules.remove(from);
            self.rules.insert(at + 1, rule);
        }
        Some(new)
    }

    pub(super) fn toggle_rule(&mut self, id: u64) {
        if self.read_only() {
            return;
        }
        if let Some(rule) = self.rules.iter_mut().find(|r| r.id == id) {
            rule.enabled = !rule.enabled;
            self.bump();
        }
    }

    /// One place up or down (the order only sorts the reasons shown).
    pub(super) fn move_rule(&mut self, id: u64, up: bool) {
        if self.read_only() {
            return;
        }
        let Some(at) = self.rules.iter().position(|r| r.id == id) else {
            return;
        };
        let other = if up {
            at.checked_sub(1)
        } else {
            Some(at + 1).filter(|&k| k < self.rules.len())
        };
        if let Some(other) = other {
            self.rules.swap(at, other);
            self.bump();
        }
    }

    /// Project `source` was merged into `target`: conditions naming the
    /// source name the target.
    pub(super) fn merge_project(&mut self, source: usize, target: usize) {
        let mut changed = false;
        // The target keeps its own order; it takes the source's when it has
        // none.
        if let Some(policy) = self.sort.remove(&SortScope::Project(source)) {
            self.sort
                .entry(SortScope::Project(target))
                .or_insert(policy);
            changed = true;
        }
        if let Some(order) = self.orders.remove(&SortScope::Project(source)) {
            self.orders
                .entry(SortScope::Project(target))
                .or_insert(order);
            changed = true;
        }
        for def in &mut self.smart {
            for c in &mut def.query.conditions {
                if let Condition::Project {
                    project: Some(p), ..
                } = c
                {
                    if *p == source {
                        *p = target;
                        changed = true;
                    }
                }
            }
            // The same condition twice says nothing more.
            let mut seen = Vec::new();
            def.query.conditions.retain(|c| {
                if seen.contains(c) {
                    false
                } else {
                    seen.push(c.clone());
                    true
                }
            });
        }
        for rule in &mut self.rules {
            for c in &mut rule.query.conditions {
                if let Condition::Project {
                    project: Some(p), ..
                } = c
                {
                    if *p == source {
                        *p = target;
                        changed = true;
                    }
                }
            }
            if rule.target.project == Some(source) {
                // Its inner folders moved with the memos, so one of them stays
                // the target.
                rule.target.project = Some(target);
                changed = true;
            }
        }
        if changed {
            self.bump();
        }
    }
}

/// A name cut to `NAME_MAX` characters.
pub(super) fn shorten_name(name: &str) -> String {
    crate::whole_prefix(name.trim(), NAME_MAX).to_owned()
}
