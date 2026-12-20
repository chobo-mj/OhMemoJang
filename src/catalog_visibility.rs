//! Hidden general folders. Pure functions over the folder list: marks are
//! computed here and applied by the caller, which never touches the folders,
//! their `open` state, assignments or memos for this.
use super::Folder;
use std::collections::BTreeSet;

/// (folder ID, mark before, mark after) of one hide/reveal command.
pub(super) type Change = (usize, bool, bool);

/// The display tree of live general folders. A missing or deleted parent
/// makes the folder a root and a cycle is broken where it closes, so every
/// live folder is reachable exactly once. Stored parents are not modified.
#[derive(Default)]
pub(super) struct Topology {
    parents: Vec<Option<usize>>,
    live: Vec<bool>,
    pub children: Vec<Vec<usize>>,
    pub roots: Vec<usize>,
    pub invalid_parents: usize,
}

impl Topology {
    pub(super) fn new(folders: &[Folder]) -> Self {
        let live: Vec<bool> = folders.iter().map(|f| !f.deleted).collect();
        let mut parents: Vec<_> = folders
            .iter()
            .map(|folder| folder.parent.filter(|&p| live.get(p) == Some(&true)))
            .collect();
        let mut visited = vec![false; folders.len()];
        for id in 0..folders.len() {
            if !live[id] || visited[id] {
                continue;
            }
            let mut path = Vec::new();
            let mut cursor = Some(id);
            while let Some(f) = cursor {
                if visited[f] {
                    if path.contains(&f) {
                        parents[f] = None;
                    }
                    break;
                }
                visited[f] = true;
                path.push(f);
                cursor = parents[f];
            }
        }
        let mut top = Self {
            children: vec![Vec::new(); folders.len()],
            ..Default::default()
        };
        for (id, folder) in folders.iter().enumerate().filter(|(id, _)| live[*id]) {
            if folder.parent.is_some() && parents[id].is_none() {
                top.invalid_parents += 1;
            }
            match parents[id] {
                Some(parent) => top.children[parent].push(id),
                None => top.roots.push(id),
            }
        }
        for (id, parent) in parents.iter_mut().enumerate() {
            if !live[id] {
                *parent = None;
            }
        }
        top.parents = parents;
        top.live = live;
        top
    }

    pub(super) fn live(&self, id: usize) -> bool {
        self.live.get(id) == Some(&true)
    }

    /// The display parent (none for roots and deleted folders).
    pub(super) fn parent(&self, id: usize) -> Option<usize> {
        self.parents.get(id).copied().flatten()
    }

    /// Display ancestors from the parent up to the root.
    pub(super) fn ancestors(&self, id: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut cursor = self.parents.get(id).copied().flatten();
        while let Some(p) = cursor {
            if out.len() >= self.parents.len() {
                break;
            }
            out.push(p);
            cursor = self.parents[p];
        }
        out
    }

    /// The folder and every live folder below it.
    pub(super) fn subtree(&self, id: usize) -> Vec<usize> {
        if !self.live(id) {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut stack = vec![id];
        while let Some(f) = stack.pop() {
            out.push(f);
            stack.extend(self.children[f].iter().rev());
        }
        out
    }

    /// Live folders in display order (pre-order, children by ID) with depth.
    pub(super) fn preorder(&self) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        let mut stack: Vec<_> = self.roots.iter().rev().map(|&f| (f, 0)).collect();
        while let Some((f, depth)) = stack.pop() {
            out.push((f, depth));
            stack.extend(self.children[f].iter().rev().map(|&c| (c, depth + 1)));
        }
        out
    }

    /// Whether each folder is hidden: live, and marked itself or below a
    /// marked display ancestor. Marks on deleted folders count only once the
    /// folder is restored.
    pub(super) fn effective(&self, explicit: &BTreeSet<usize>) -> Vec<bool> {
        let mut hidden = vec![false; self.live.len()];
        let mut stack: Vec<_> = self.roots.iter().map(|&f| (f, false)).collect();
        while let Some((f, inherited)) = stack.pop() {
            let h = inherited || explicit.contains(&f);
            hidden[f] = h;
            stack.extend(self.children[f].iter().map(|&c| (c, h)));
        }
        hidden
    }

    pub(super) fn path(&self, folders: &[Folder], id: usize) -> String {
        let mut names: Vec<&str> = self
            .ancestors(id)
            .iter()
            .rev()
            .map(|&f| folders[f].title.as_str())
            .collect();
        names.push(folders[id].title.as_str());
        names.join(" / ")
    }
}

/// Changed marks only, in ID order.
fn diff(before: &BTreeSet<usize>, after: &BTreeSet<usize>) -> Vec<Change> {
    before
        .symmetric_difference(after)
        .map(|&id| (id, before.contains(&id), after.contains(&id)))
        .collect()
}

/// Hide the live folders `ids` with their whole current subtrees.
/// Idempotent: folders already marked are left as they are.
pub(super) fn hide(top: &Topology, explicit: &BTreeSet<usize>, ids: &[usize]) -> Vec<Change> {
    let mut next = explicit.clone();
    for &id in ids {
        next.extend(top.subtree(id));
    }
    diff(explicit, &next)
}

/// Show the hidden live folders `ids` and the hidden ancestors needed to
/// reach them. Before a mark is removed, every folder it hid gets its own
/// mark, so siblings and other subfolders stay hidden; with
/// `include_descendants` the selected subtrees are shown as well.
pub(super) fn reveal(
    top: &Topology,
    explicit: &BTreeSet<usize>,
    ids: &[usize],
    include_descendants: bool,
) -> Vec<Change> {
    let hidden = top.effective(explicit);
    let mut unmark = BTreeSet::new();
    for &id in ids.iter().filter(|&&id| hidden.get(id) == Some(&true)) {
        unmark.insert(id);
        unmark.extend(top.ancestors(id));
        if include_descendants {
            unmark.extend(top.subtree(id));
        }
    }
    let mut next = explicit.clone();
    for &f in unmark.iter().filter(|f| explicit.contains(f)) {
        next.extend(top.subtree(f).into_iter().filter(|&d| hidden[d]));
    }
    for f in &unmark {
        next.remove(f);
    }
    diff(explicit, &next)
}

/// Show every live folder. Marks of deleted folders stay, so a folder that
/// comes back from the recycle bin is hidden as it was.
pub(super) fn reveal_all(top: &Topology, explicit: &BTreeSet<usize>) -> Vec<Change> {
    explicit
        .iter()
        .filter(|&&id| top.live(id))
        .map(|&id| (id, true, false))
        .collect()
}

/// Identifies the folder structure (parents, deletion) of the first `len`
/// folders; undo of a hide/reveal is refused once it changed. Folders created
/// later do not change it. `None` if folders went missing.
pub(super) fn structure_key(folders: &[Folder], len: usize) -> Option<u64> {
    folders.get(..len).map(|folders| {
        crate::lists::key(
            folders
                .iter()
                .map(|f| (f.parent, f.deleted))
                .collect::<Vec<_>>(),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(title: &str, parent: Option<usize>) -> Folder {
        Folder {
            title: title.into(),
            parent,
            open: true,
            deleted: false,
        }
    }

    /// A/{B/{B1},C}, D
    fn tree() -> Vec<Folder> {
        vec![
            folder("A", None),
            folder("B", Some(0)),
            folder("B1", Some(1)),
            folder("C", Some(0)),
            folder("D", None),
        ]
    }

    fn apply(explicit: &mut BTreeSet<usize>, changes: &[Change]) {
        for &(id, old, new) in changes {
            assert_eq!(explicit.contains(&id), old);
            if new {
                explicit.insert(id);
            } else {
                explicit.remove(&id);
            }
        }
    }

    fn hidden(top: &Topology, explicit: &BTreeSet<usize>) -> Vec<usize> {
        let h = top.effective(explicit);
        (0..h.len()).filter(|&f| h[f]).collect()
    }

    #[test]
    fn hide_marks_the_current_subtree_and_is_idempotent() {
        let folders = tree();
        let top = Topology::new(&folders);
        let mut marks = BTreeSet::new();
        let changes = hide(&top, &marks, &[0]);
        apply(&mut marks, &changes);
        assert_eq!(marks, BTreeSet::from([0, 1, 2, 3]));
        assert!(hide(&top, &marks, &[0, 1]).is_empty());
        assert_eq!(hidden(&top, &marks), [0, 1, 2, 3]);
    }

    #[test]
    fn reveal_keeps_siblings_and_children_hidden_unless_asked() {
        let folders = tree();
        let top = Topology::new(&folders);
        // Only A is marked: B, B1, C are hidden through it (e.g. created later).
        for start in [BTreeSet::from([0]), BTreeSet::from([0, 1, 2, 3])] {
            let mut marks = start.clone();
            apply(&mut marks, &reveal(&top, &start, &[1], false));
            assert_eq!(hidden(&top, &marks), [2, 3], "B only, from {start:?}");
            let mut marks = start.clone();
            apply(&mut marks, &reveal(&top, &start, &[1], true));
            assert_eq!(hidden(&top, &marks), [3], "B and below, from {start:?}");
            let mut marks = start.clone();
            apply(&mut marks, &reveal(&top, &start, &[0], false));
            assert_eq!(hidden(&top, &marks), [1, 2, 3], "A only, from {start:?}");
        }
    }

    #[test]
    fn reveal_ignores_visible_deleted_and_unknown_ids_and_all_keeps_tombstones() {
        let mut folders = tree();
        let top = Topology::new(&folders);
        let marks = BTreeSet::from([1, 2]);
        assert!(reveal(&top, &marks, &[4, 99], true).is_empty());
        folders[4].deleted = true;
        let top = Topology::new(&folders);
        let marks = BTreeSet::from([1, 2, 4]);
        assert_eq!(
            reveal_all(&top, &marks),
            [(1, true, false), (2, true, false)]
        );
        assert!(hide(&top, &BTreeSet::new(), &[4]).is_empty());
    }

    #[test]
    fn cycles_and_missing_parents_stay_reachable() {
        let mut folders = tree();
        folders[0].parent = Some(2); // A -> B1 -> B -> A
        folders[4].parent = Some(42);
        let top = Topology::new(&folders);
        let order: BTreeSet<_> = top.preorder().into_iter().map(|(f, _)| f).collect();
        assert_eq!(order, BTreeSet::from([0, 1, 2, 3, 4]));
        assert_eq!(top.invalid_parents, 2);
        let mut marks = BTreeSet::new();
        let changes = hide(&top, &marks, &[1]);
        apply(&mut marks, &changes);
        assert!(top.ancestors(2).len() <= folders.len());
        assert!(!hidden(&top, &marks).is_empty());
    }

    #[test]
    fn structure_key_ignores_names_open_state_and_new_folders() {
        let mut folders = tree();
        let key = structure_key(&folders, 5);
        folders[0].title = "renamed".into();
        folders[0].open = false;
        folders.push(folder("new", Some(0)));
        assert_eq!(structure_key(&folders, 5), key);
        folders[3].parent = None;
        assert_ne!(structure_key(&folders, 5), key);
        assert_eq!(structure_key(&folders[..2], 5), None);
    }
}
