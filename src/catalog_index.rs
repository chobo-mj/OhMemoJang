use super::visibility::Topology;
use super::*;
use chrono::NaiveDateTime;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) enum Bucket {
    Active,
    Completed,
    Wiki,
}

pub(super) fn bucket(note: &Note) -> Option<Bucket> {
    if note.deleted || note.purged {
        None
    } else if note.wiki {
        Some(Bucket::Wiki)
    } else if note.done {
        Some(Bucket::Completed)
    } else {
        Some(Bucket::Active)
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) enum Location {
    Folder(Option<usize>),
    Project(ProjectBranch),
}

impl Location {
    pub(super) fn unfiled(self) -> bool {
        matches!(
            self,
            Self::Folder(None) | Self::Project(ProjectBranch::Unfiled)
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) enum Age {
    Today,
    Week,
    Month,
    Older,
    Future,
}

impl Age {
    pub(super) fn of(created: NaiveDate, today: NaiveDate) -> Self {
        match (today - created).num_days() {
            ..=-1 => Self::Future,
            0 => Self::Today,
            1..=7 => Self::Week,
            8..=30 => Self::Month,
            _ => Self::Older,
        }
    }

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Today => "오늘",
            Self::Week => "1–7일 전",
            Self::Month => "8–30일 전",
            Self::Older => "31일 이상",
            Self::Future => "미래 생성일",
        }
    }
}

#[derive(Default)]
pub(super) struct Members {
    pub active: Vec<usize>,
    pub completed: Vec<usize>,
    pub wiki: Vec<usize>,
}

impl Members {
    fn push(&mut self, state: Bucket, id: usize) {
        match state {
            Bucket::Active => self.active.push(id),
            Bucket::Completed => self.completed.push(id),
            Bucket::Wiki => self.wiki.push(id),
        }
    }

    pub(super) fn ids(&self, state: Bucket) -> &[usize] {
        match state {
            Bucket::Active => &self.active,
            Bucket::Completed => &self.completed,
            Bucket::Wiki => &self.wiki,
        }
    }
}

/// Only fields affecting classification or creation-date ordering. What
/// smart groups, filters and schedule order read besides is checked by the
/// view only while it uses them (`schedule_fingerprint`), so this check,
/// run every frame while the preview's editor is open, stays small.
#[derive(Clone, Copy, Eq, PartialEq)]
struct NoteFields {
    // Invalidate attachment matches immediately on lock, even within the
    // smart folder's one-second content refresh interval.
    locked: bool,
    bucket: Option<Bucket>,
    project: Option<usize>,
    created: NaiveDateTime,
}

impl From<&Note> for NoteFields {
    fn from(note: &Note) -> Self {
        Self {
            locked: note.locked,
            bucket: bucket(note),
            project: note.project,
            created: note.created,
        }
    }
}

/// A fingerprint of what smart groups, filters and schedule order read of
/// every memo: importance, the schedule and the recorded activity times
/// (M5-4: one pass for all of them).
pub(super) fn schedule_fingerprint(notes: &crate::model::Notes) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for n in notes.iter() {
        (
            n.starred,
            n.date,
            n.when(),
            n.deadline,
            n.duration,
            (n.recurring, n.repeat),
            (
                n.content_modified_at,
                n.last_accessed_at,
                n.membership_changed_at,
                n.completed,
            ),
        )
            .hash(&mut h);
    }
    h.finish()
}

#[derive(Default)]
pub(super) struct Index {
    pub groups: HashMap<Location, Members>,
    pub children: HashMap<Location, Vec<Location>>,
    pub folder_roots: Vec<Location>,
    pub project_roots: Vec<Location>,
    pub project_counts: HashMap<usize, (usize, usize)>,
    pub invalid_references: usize,
    pub topology: Topology,
}

impl Index {
    fn build(app: &App) -> Self {
        let mut index = Self::default();
        let folders = &app.catalog.folders;
        // Invalid parents and cycles are normalized for display only (shared
        // with folder hiding). Every live folder is reachable, and no
        // persisted parent is modified.
        let topology = Topology::new(folders);
        index.invalid_references += topology.invalid_parents;
        index.folder_roots = topology
            .roots
            .iter()
            .map(|&f| Location::Folder(Some(f)))
            .collect();
        for (parent, children) in topology.children.iter().enumerate() {
            if !children.is_empty() {
                index.children.insert(
                    Location::Folder(Some(parent)),
                    children
                        .iter()
                        .map(|&f| Location::Folder(Some(f)))
                        .collect(),
                );
            }
        }
        index.topology = topology;
        index.folder_roots.push(Location::Folder(None));

        for id in 0..app.data.projects.len() {
            if app.catalog_valid_project(Some(id)) {
                index
                    .project_roots
                    .push(Location::Project(ProjectBranch::Project(id)));
            }
        }
        index
            .project_roots
            .push(Location::Project(ProjectBranch::Unfiled));
        for (id, folder) in app.catalog.project_folders.iter().enumerate() {
            if folder.deleted || !app.catalog_valid_project(Some(folder.project)) {
                continue;
            }
            let parent = folder
                .parent
                .filter(|&p| p < id && app.catalog.project_folders[p].project == folder.project);
            if parent != folder.parent {
                index.invalid_references += 1;
            }
            let parent = parent.map_or(
                ProjectBranch::Project(folder.project),
                ProjectBranch::Folder,
            );
            index
                .children
                .entry(Location::Project(parent))
                .or_default()
                .push(Location::Project(ProjectBranch::Folder(id)));
        }

        for (id, note) in app.data.notes.iter().enumerate() {
            let Some(state) = bucket(note).filter(|_| app.visible(id)) else {
                continue;
            };
            let raw_folder = app.catalog.assignments.get(&id).copied();
            let folder = raw_folder.filter(|&f| folders.get(f).is_some_and(|f| !f.deleted));
            if folder != raw_folder {
                index.invalid_references += 1;
            }
            index
                .groups
                .entry(Location::Folder(folder))
                .or_default()
                .push(state, id);

            let project = note.project.filter(|&p| p < app.data.projects.len());
            let location = app.project_note_location(id);
            let inner = location.folder.filter(|_| project.is_some());
            if project != note.project || inner != app.catalog.project_assignments.get(&id).copied()
            {
                index.invalid_references += 1;
            }
            let branch = inner.map_or_else(
                || project.map_or(ProjectBranch::Unfiled, ProjectBranch::Project),
                ProjectBranch::Folder,
            );
            index
                .groups
                .entry(Location::Project(branch))
                .or_default()
                .push(state, id);
            if let Some(p) = project.filter(|_| state != Bucket::Wiki) {
                let counts = index.project_counts.entry(p).or_default();
                counts.0 += usize::from(state == Bucket::Completed);
                counts.1 += 1;
            }
        }
        if app.catalog.folder_manual {
            for (location, group) in &mut index.groups {
                if let Location::Folder(folder) = *location {
                    for ids in [&mut group.active, &mut group.completed, &mut group.wiki] {
                        app.catalog_ordered(OrderScope::Folder(folder), ids);
                    }
                }
            }
        }
        index
    }
}

/// A mutable borrow by the preview increments Notes::revision even when the
/// classification fields are identical. Keep the index in that case.
#[derive(Default)]
pub(super) struct IndexCache {
    revision: Option<u64>,
    notes: Vec<NoteFields>,
    structure: Option<u64>,
    pub epoch: u64,
    index: Rc<Index>,
}

impl IndexCache {
    /// The next look works everything out from nothing.
    #[cfg(test)]
    pub(super) fn forget(&mut self) {
        (self.revision, self.structure) = (None, None);
        self.notes.clear();
    }
    pub(super) fn get(&mut self, app: &App) -> Rc<Index> {
        let structure = crate::lists::key((
            &app.catalog.assignments,
            &app.catalog.project_assignments,
            app.catalog
                .folders
                .iter()
                .map(|f| (f.parent, f.deleted))
                .collect::<Vec<_>>(),
            app.catalog
                .project_folders
                .iter()
                .map(|f| (f.project, f.parent, f.deleted))
                .collect::<Vec<_>>(),
            app.data.projects.len(),
            app.catalog_project_visibility_key(),
            app.catalog.folder_manual,
            app.catalog.order_revision,
        ));
        let revision = app.data.notes.revision();
        let mut changed = self.structure != Some(structure);
        if self.revision != Some(revision) || self.notes.len() != app.data.notes.len() {
            self.revision = Some(revision);
            if !self
                .notes
                .iter()
                .copied()
                .eq(app.data.notes.iter().map(NoteFields::from))
            {
                self.notes = app.data.notes.iter().map(NoteFields::from).collect();
                changed = true;
            }
        }
        if changed {
            self.structure = Some(structure);
            self.index = Rc::new(Index::build(app));
            self.epoch = self.epoch.wrapping_add(1);
        }
        self.index.clone()
    }
}
