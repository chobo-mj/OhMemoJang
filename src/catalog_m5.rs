//! What M5 keeps for a workspace, in one section (`m5`) of the saved view
//! record beside the M2–M4 sections: user smart folders (M5-1), and in later
//! steps per-group sorting, classification rules, card and summary settings.
//! Entries that do not read stay as they were and are written back; fields a
//! later version added are kept; a section of a later schema is kept
//! untouched and M5 changes are refused meanwhile (`read_only`). IDs only
//! grow and are never reused. Nothing here changes memos or their places.
use super::query::{Condition, QueryDef};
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
    #[serde(flatten)]
    other: Map,
}

/// The M5 section of one workspace.
#[derive(Default)]
pub(crate) struct M5Store {
    pub(super) smart: Vec<SmartDef>,
    /// Smart folders this version could not read, written back as they are.
    raw_smart: Vec<serde_json::Value>,
    next_smart: u64,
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
        let rec = Rec {
            schema: SCHEMA,
            next_smart_id: self.next_smart,
            smart_folders: list,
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
        self.bump();
        Some(self.smart.remove(at))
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
        let shown: Vec<usize> = (0..self.smart.len())
            .filter(|&k| self.smart[k].shows_in(tab))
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

    /// Project `source` was merged into `target`: conditions naming the
    /// source name the target.
    pub(super) fn merge_project(&mut self, source: usize, target: usize) {
        let mut changed = false;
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
        if changed {
            self.bump();
        }
    }
}

/// A name cut to `NAME_MAX` characters.
pub(super) fn shorten_name(name: &str) -> String {
    name.trim().chars().take(NAME_MAX).collect()
}
