use super::index::{Age, Bucket, Index, IndexCache, Location, Members};
use super::nav::{NavPrefs, NodeKey, ProjectStatus, Smart};
use super::*;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) enum GroupKey {
    Status(Location, Bucket),
    Date(Location, Age),
    Smart(Smart),
    /// A user smart folder (M5) opened in the tree.
    Mine(u64),
}

/// Sections opened or closed by hand in one view this session. Whether the
/// completed and wiki sections start open is the view's saved choice
/// (`NavPrefs::completed`, `NavPrefs::wiki`).
#[derive(Clone, Default)]
pub(super) struct Options {
    open_status: HashSet<GroupKey>,
    closed_status: HashSet<GroupKey>,
    closed_dates: HashSet<GroupKey>,
    search_closed: HashSet<GroupKey>,
    open_smart: HashSet<GroupKey>,
}

impl Options {
    pub(super) fn open(&self, key: GroupKey, nav: &NavPrefs) -> bool {
        match key {
            GroupKey::Status(_, bucket) => {
                let all = match bucket {
                    Bucket::Completed => nav.completed,
                    Bucket::Wiki => nav.wiki,
                    Bucket::Active => false,
                };
                self.open_status.contains(&key) || (all && !self.closed_status.contains(&key))
            }
            GroupKey::Date(..) => !self.closed_dates.contains(&key),
            GroupKey::Smart(_) | GroupKey::Mine(_) => self.open_smart.contains(&key),
        }
    }

    pub(super) fn toggle(&mut self, key: GroupKey, nav: &NavPrefs) {
        let open = self.open(key, nav);
        match key {
            GroupKey::Status(..) => {
                if open {
                    self.open_status.remove(&key);
                    self.closed_status.insert(key);
                } else {
                    self.closed_status.remove(&key);
                    self.open_status.insert(key);
                }
            }
            GroupKey::Date(..) => {
                if open {
                    self.closed_dates.insert(key);
                } else {
                    self.closed_dates.remove(&key);
                }
            }
            GroupKey::Smart(..) | GroupKey::Mine(..) => {
                if open {
                    self.open_smart.remove(&key);
                } else {
                    self.open_smart.insert(key);
                }
            }
        }
    }

    /// Every completed (or wiki) section was opened or closed at once:
    /// hand-made exceptions of that bucket are dropped.
    pub(super) fn reset_bucket(&mut self, bucket: Bucket) {
        self.open_status
            .retain(|key| !matches!(key, GroupKey::Status(_, b) if *b == bucket));
        self.closed_status
            .retain(|key| !matches!(key, GroupKey::Status(_, b) if *b == bucket));
    }

    /// 모두 접기: the memo lists opened under smart groups close too.
    pub(super) fn close_smart(&mut self) {
        self.open_smart.clear();
    }

    fn key(&self) -> u64 {
        // HashSets hold typed keys but iterate in no set order: sort their
        // fingerprints so an unchanged set has a stable cache key.
        let set_key = |set: &HashSet<GroupKey>| {
            let mut keys: Vec<_> = set.iter().map(crate::lists::key).collect();
            keys.sort_unstable();
            keys
        };
        crate::lists::key((
            set_key(&self.open_status),
            set_key(&self.closed_status),
            set_key(&self.closed_dates),
            set_key(&self.search_closed),
            set_key(&self.open_smart),
        ))
    }
}

/// The section headers above the tree.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) enum Section {
    Favorites,
    Recent,
    Smart,
    /// User smart folders (M5-1).
    Mine,
}

impl Section {
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Favorites => "즐겨찾기",
            Self::Recent => "최근 접근",
            Self::Smart => "스마트 그룹",
            Self::Mine => "내 스마트 폴더",
        }
    }

    pub(super) fn icon(self) -> icons::Icon {
        match self {
            Self::Favorites => icons::Icon::Star,
            Self::Recent => icons::Icon::History,
            Self::Smart => icons::Icon::Filter,
            Self::Mine => icons::Icon::Preset,
        }
    }
}

/// What a user smart folder row counts: its query's memos (`None`: the
/// query has a problem, or it was not worked out while folded) and how many
/// the view shows with its filters and search.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct MineCount {
    pub base: Option<usize>,
    pub shown: usize,
}

/// Why a list has nothing to show.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Empty {
    /// The unfiled inbox is done.
    Inbox,
    /// Filters or the search leave nothing.
    NoMatch,
    /// The group has no memos.
    Nothing,
    /// A user smart folder whose query must be fixed (대상 없음 …).
    Invalid,
}

/// What a group row counts. `count` is shown (memos of the group itself
/// that pass the filters); the rest is for detailed statistics.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct Stats {
    pub count: usize,
    /// Active memos shown here and below.
    pub subtree: usize,
    /// Projects: whole-memo completion (done of active+done), wiki memos
    /// and overdue memos, whatever the filters.
    pub done: usize,
    pub total: usize,
    pub wiki: usize,
    pub overdue: usize,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Row {
    Branch(Location, usize, Stats),
    Group(GroupKey, usize, usize),
    /// A memo: ID, depth, and whether it is its group's representative memo.
    Memo(usize, usize, bool),
    Empty(usize, Empty),
    /// Folder view, while a folder is dragged: drop here for the top level.
    RootDrop,
    Section(Section, usize),
    Shortcut(Section, NodeKey),
    Smart(Smart, usize),
    Status(ProjectStatus, usize),
    /// A user smart folder by ID.
    Mine(u64, MineCount),
}

/// What a view shows its memos for: a group (`Folder(None)` is the folder
/// view's unfiled inbox and top level), a smart group or a user smart
/// folder.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) enum Scope {
    Group(Location),
    Smart(Smart),
    User(u64),
}

/// The state one view host draws with. The main window passes its own; a
/// detached project list passes another, so selection, expansion and the
/// search never cross between them while the data is shared.
pub(super) struct HostView<'a> {
    pub tab: usize,
    pub scope: Scope,
    pub expanded: &'a HashSet<ProjectBranch>,
    pub unfiled_open: bool,
    /// The search, lowercase and trimmed (empty: none).
    pub query: &'a str,
    /// Three panes: groups in the tree, the scope's memos in `list`.
    pub three: bool,
    pub dragging_folder: bool,
    /// A folder kept visible (being renamed).
    pub keep: Option<usize>,
    /// Folders made this session: shown even while empty (M4.5 R07).
    pub fresh: &'a BTreeSet<usize>,
    /// Memos with an open window, sorted.
    pub open: &'a [usize],
    /// Every memo's place in the view's order, shared between builds while
    /// the memos and the sort stay the same (none: worked out here).
    pub ranks: Option<&'a [u32]>,
    /// The view's user smart folders with their memos (M5-1).
    pub mine: &'a [super::smart::Mine],
    /// Groups whose memos have their own order (M5-2; none: every group
    /// follows the view).
    pub sorts: Option<&'a HashMap<Location, super::sort::Effective>>,
    /// By memo ID, whether the search is in it, when that is known already
    /// (none: looked for here).
    pub found: Option<&'a [bool]>,
}

/// The memos a search of titles and texts finds. Only those that may have
/// changed are read again: the memo in the preview is handed out for writing
/// in every frame.
#[derive(Default)]
pub(super) struct Found {
    query: String,
    revision: u64,
    pub hits: Vec<bool>,
    /// Counts every change of `hits`.
    stamp: u64,
}

impl Found {
    /// Looks again where needed; `query` is lowercase and trimmed.
    pub(super) fn refresh(&mut self, notes: &crate::model::Notes, query: &str) -> u64 {
        let mut changed = self.query != query || self.hits.len() > notes.len();
        if changed {
            self.hits.clear();
            self.query = query.into();
        } else if self.revision == notes.revision() && self.hits.len() == notes.len() {
            return self.stamp;
        }
        let pattern = super::picker::Pattern::new(query);
        for (i, note) in notes.iter().enumerate() {
            let known = self.hits.get(i).copied();
            if known.is_some() && !notes.changed_since(i, self.revision) {
                continue;
            }
            let hit = pattern.matches_note(note, true);
            match known {
                Some(_) => self.hits[i] = hit,
                None => self.hits.push(hit),
            }
            changed |= known != Some(hit);
        }
        self.revision = notes.revision();
        self.stamp += u64::from(changed);
        self.stamp
    }
}

pub(super) type CardProjection = (Rc<super::cards::Grid>, Rc<Projection>);

#[derive(Default)]
pub(super) struct Projection {
    pub(super) rows: Vec<Row>,
    /// Memos in logical display order: what selection, Ctrl+A and Shift
    /// work on (the tree's memos, or the list's in three panes).
    pub(super) order: Vec<usize>,
    pub(super) inbox_start: usize,
    /// Three panes: the scope's memos.
    pub(super) list: Vec<Row>,
    /// Folder view: which general folders are hidden, and how many.
    pub(super) hidden_mask: Vec<bool>,
    pub(super) hidden_count: usize,
    /// Groups whose representative memo is no longer a member.
    pub(super) stale_pins: Vec<NodeKey>,
    /// The row of the selected group in `rows`.
    pub(super) selected_row: Option<usize>,
    /// Rows before this one belong to the sections above the tree
    /// (shortcuts, smart groups): their memos are not in their own group.
    pub(super) sections_end: usize,
    /// Folders shown in the tree.
    pub(super) shown_folders: usize,
    /// With a search: memo titles and group names it found in the view
    /// (none: offer the body search, M5.6).
    pub(super) search_hits: usize,
}

struct Builder<'a> {
    app: &'a App,
    index: &'a Index,
    nav: &'a NavPrefs,
    options: &'a Options,
    local: &'a HostView<'a>,
    today: NaiveDate,
    folder_view: bool,
    hidden: Vec<bool>,
    name_hit: HashSet<Location>,
    /// The search scope's groups (none: everywhere).
    scope_set: Option<HashSet<Location>>,
    direct_active: HashMap<Location, usize>,
    /// Memos shown here and below, plus groups found by name.
    content: HashMap<Location, usize>,
    active_below: HashMap<Location, usize>,
    project_stats: HashMap<usize, Stats>,
    pins: HashMap<Location, usize>,
    /// Memos already in `order` (a smart group shows them twice).
    ordered: Vec<bool>,
    /// By memo ID, worked out once per build: passes the filters; its title
    /// has the search (all true without one); its place in the chosen
    /// order.
    pass: Vec<bool>,
    hit: Vec<bool>,
    rank: std::borrow::Cow<'a, [u32]>,
    p: Projection,
}

impl<'a> Builder<'a> {
    fn is_open_window(&self, id: usize) -> bool {
        self.local.open.binary_search(&id).is_ok()
    }

    fn is_hidden(&self, node: Location) -> bool {
        matches!(node, Location::Folder(Some(f)) if self.hidden.get(f) == Some(&true))
    }

    fn of_axis(&self, node: Location) -> bool {
        matches!(node, Location::Folder(_)) == self.folder_view
    }

    fn name(&self, node: Location) -> &'a str {
        let app = self.app;
        match node {
            Location::Folder(Some(f)) => app.catalog.folders.get(f).map_or("", |f| &f.title),
            Location::Project(ProjectBranch::Project(p)) => {
                app.data.projects.get(p).map_or("", String::as_str)
            }
            Location::Project(ProjectBranch::Folder(f)) => app
                .catalog
                .project_folders
                .get(f)
                .map_or("", |f| f.title.as_str()),
            _ => "",
        }
    }

    fn children(&self, node: Location) -> &'a [Location] {
        self.index.children.get(&node).map_or(&[], Vec::as_slice)
    }

    fn shows(&self, bucket: Bucket) -> bool {
        self.nav.only().is_none_or(|b| b == bucket)
    }

    /// Whether a memo of the group `node` passes the filters and search.
    fn memo_ok(&self, id: usize, node: Location) -> bool {
        if !self.pass[id] {
            return false;
        }
        if self.local.query.is_empty() {
            return true;
        }
        if self
            .scope_set
            .as_ref()
            .is_some_and(|set| !set.contains(&node))
        {
            return false;
        }
        self.hit[id] || self.name_hit.contains(&node)
    }

    fn members(&self, node: Location) -> Option<&'a Members> {
        self.index.groups.get(&node)
    }

    /// The group's memos of `bucket` that show, in the chosen order (the
    /// manual order in the folder view when it is on).
    fn shown(&self, node: Location, bucket: Bucket) -> Vec<usize> {
        if !self.shows(bucket) {
            return Vec::new();
        }
        let mut ids: Vec<usize> = self.members(node).map_or_else(Vec::new, |m| {
            m.ids(bucket)
                .iter()
                .copied()
                .filter(|&id| self.memo_ok(id, node))
                .collect()
        });
        if self.local.three && self.nav.descendants && self.scope_node() == Some(node) {
            let mut stack = self.children(node).to_vec();
            while let Some(child) = stack.pop() {
                if self.is_hidden(child) {
                    continue;
                }
                if let Some(m) = self.members(child) {
                    ids.extend(
                        m.ids(bucket)
                            .iter()
                            .copied()
                            .filter(|&id| self.memo_ok(id, child)),
                    );
                }
                stack.extend_from_slice(self.children(child));
            }
        }
        if !(self.folder_view && self.app.catalog.folder_manual) {
            ids.sort_unstable_by_key(|&id| self.rank[id]);
        }
        // The group's own order (M5-2).
        if let Some(effective) = self.local.sorts.and_then(|m| m.get(&node)) {
            self.app.revamp_apply_sort(effective, &mut ids);
        }
        ids
    }

    fn scope_node(&self) -> Option<Location> {
        match self.local.scope {
            Scope::Group(node) => Some(node),
            Scope::Smart(_) | Scope::User(_) => None,
        }
    }

    /// A user smart folder's memos that the view shows: its filters, status
    /// filter and search applied, in the view's order or its own (M5-2).
    fn mine_shown(&self, id: u64, ids: &[usize]) -> Vec<usize> {
        let mut out = self.mine_filtered(ids);
        let effective = self
            .app
            .revamp_effective_sort(super::sort::SortScope::Smart(id));
        self.app.revamp_apply_sort(&effective, &mut out);
        out
    }

    fn mine_filtered(&self, ids: &[usize]) -> Vec<usize> {
        let notes = &self.app.data.notes;
        super::smart::shown(
            ids,
            |id| {
                self.pass.get(id).copied().unwrap_or(false)
                    && (self.local.query.is_empty() || self.hit.get(id).copied().unwrap_or(false))
                    && notes
                        .get(id)
                        .and_then(super::index::bucket)
                        .is_some_and(|b| self.shows(b))
            },
            &self.rank,
        )
    }

    fn prepass(&mut self) {
        let query = self.local.query;
        let notes = &self.app.data.notes;
        let filters = self.nav.period != 0
            || self.nav.kind != 0
            || self.nav.schedule != 0
            || self.nav.starred;
        self.pass = vec![!filters; notes.len()];
        self.hit = vec![query.is_empty(); notes.len()];
        self.ordered = vec![false; notes.len()];
        // Hangul initials find names too (ㄱㄱ: 고객, M5.6).
        let pattern = super::picker::Pattern::new(query);
        for (&node, members) in &self.index.groups {
            if !self.of_axis(node) {
                continue;
            }
            for bucket in [Bucket::Active, Bucket::Completed, Bucket::Wiki] {
                for &id in members.ids(bucket) {
                    let note = &notes[id];
                    if filters {
                        self.pass[id] = self.nav.passes(note, self.today, self.is_open_window(id));
                    }
                    if self.nav.both_unfiled
                        && (note.project.is_some()
                            || self.app.catalog.assignments.contains_key(&id))
                    {
                        self.pass[id] = false;
                    }
                    if !query.is_empty() {
                        self.hit[id] = match self.local.found {
                            Some(found) => found.get(id) == Some(&true),
                            None => pattern.matches_note(note, self.nav.body_search),
                        };
                        self.p.search_hits += usize::from(self.hit[id]);
                    }
                }
            }
        }
        if self.rank.len() != notes.len() {
            self.rank = std::borrow::Cow::Owned(ranks(self.app, self.index, self.nav));
        }
        let roots: Vec<Location> = if self.folder_view {
            self.index.folder_roots.clone()
        } else {
            self.index.project_roots.clone()
        };
        if !query.is_empty() {
            // Every group of the view, also empty ones without children.
            let mut stack = roots.clone();
            while let Some(node) = stack.pop() {
                if pattern.matches(&self.name(node).to_lowercase()) {
                    self.name_hit.insert(node);
                }
                stack.extend_from_slice(self.children(node));
            }
            self.p.search_hits += self.name_hit.len();
            let within = self.nav.search_scope;
            if let Some(node) = self.scope_node().filter(|n| within > 0 && !n.unfiled()) {
                let mut set = HashSet::from([node]);
                if within == 1 {
                    let mut stack = vec![node];
                    while let Some(n) = stack.pop() {
                        for &child in self.children(n) {
                            if set.insert(child) {
                                stack.push(child);
                            }
                        }
                    }
                }
                self.scope_set = Some(set);
            }
        }
        let mut direct_any = HashMap::new();
        for (&node, members) in &self.index.groups {
            if !self.of_axis(node) || self.is_hidden(node) {
                continue;
            }
            let (mut any, mut active) = (0, 0);
            for bucket in [Bucket::Active, Bucket::Completed, Bucket::Wiki] {
                if !self.shows(bucket) {
                    continue;
                }
                let n = members
                    .ids(bucket)
                    .iter()
                    .filter(|&&id| self.memo_ok(id, node))
                    .count();
                any += n;
                if bucket == Bucket::Active {
                    active = n;
                }
            }
            direct_any.insert(node, any);
            self.direct_active.insert(node, active);
        }
        // Totals below each group, children first. The display trees have
        // no cycles (the index breaks them), so this ends.
        let mut stack: Vec<(Location, bool)> = roots.iter().rev().map(|&r| (r, false)).collect();
        while let Some((node, done)) = stack.pop() {
            if self.is_hidden(node) {
                continue;
            }
            if done {
                let mut any = direct_any.get(&node).copied().unwrap_or(0)
                    + usize::from(self.name_hit.contains(&node));
                let mut active = self.direct_active.get(&node).copied().unwrap_or(0);
                for child in self.children(node) {
                    any += self.content.get(child).copied().unwrap_or(0);
                    active += self.active_below.get(child).copied().unwrap_or(0);
                }
                self.content.insert(node, any);
                self.active_below.insert(node, active);
            } else {
                stack.push((node, true));
                stack.extend(self.children(node).iter().rev().map(|&c| (c, false)));
            }
        }
        if !self.folder_view {
            for (&node, members) in &self.index.groups {
                let project = match node {
                    Location::Project(ProjectBranch::Project(p)) => Some(p),
                    Location::Project(ProjectBranch::Folder(f)) => {
                        self.app.catalog.project_folders.get(f).map(|f| f.project)
                    }
                    _ => None,
                };
                let Some(p) = project else {
                    continue;
                };
                let stats = self.project_stats.entry(p).or_default();
                stats.wiki += members.wiki.len();
                stats.overdue += members
                    .active
                    .iter()
                    .filter(|&&id| super::nav::overdue(&self.app.data.notes[id], self.today))
                    .count();
            }
            for (&p, &(done, total)) in &self.index.project_counts {
                let stats = self.project_stats.entry(p).or_default();
                stats.done = done;
                stats.total = total;
            }
        }
        for (key, note) in &self.app.catalog.nav.notes {
            let (Some(id), Some(node)) = (note.pinned, key.location(self.local.tab)) else {
                continue;
            };
            let member = self.members(node).is_some_and(|m| {
                [Bucket::Active, Bucket::Completed, Bucket::Wiki]
                    .iter()
                    .any(|&b| m.ids(b).contains(&id))
            });
            if member {
                self.pins.insert(node, id);
            } else if self.app.catalog_actionable(id) || id >= self.app.data.notes.len() {
                // Moved elsewhere or gone: released. A memo only hidden by
                // its project keeps the mark.
                self.p.stale_pins.push(*key);
            } else if self.app.data.notes[id].purged {
                self.p.stale_pins.push(*key);
            }
        }
    }

    fn group_shown(&self, node: Location) -> bool {
        if node.unfiled() {
            return true;
        }
        if matches!(node, Location::Folder(Some(f)) if Some(f) == self.local.keep) {
            return true;
        }
        let content = self.content.get(&node).copied().unwrap_or(0);
        if !self.local.query.is_empty() {
            return content > 0;
        }
        if self.nav.show_empty
            || matches!(node, Location::Folder(Some(f)) if self.local.fresh.contains(&f))
        {
            return true;
        }
        match node {
            Location::Project(ProjectBranch::Project(_)) => true,
            _ => content > 0 || self.scope_node() == Some(node),
        }
    }

    fn loc_id(node: Location) -> usize {
        match node {
            Location::Folder(Some(id))
            | Location::Project(ProjectBranch::Project(id))
            | Location::Project(ProjectBranch::Folder(id)) => id,
            _ => usize::MAX,
        }
    }

    fn progress(&self, node: Location) -> usize {
        match node {
            Location::Project(ProjectBranch::Project(p)) => self
                .project_stats
                .get(&p)
                .filter(|s| s.total > 0)
                .map_or(1001, |s| s.done * 1000 / s.total),
            _ => 1001,
        }
    }

    fn sort_groups(&self, nodes: &mut [Location]) {
        match self.nav.group_sort {
            1 => nodes.sort_by_cached_key(|&n| (self.name(n).to_lowercase(), Self::loc_id(n))),
            2 => nodes.sort_by_key(|&n| {
                (
                    std::cmp::Reverse(self.content.get(&n).copied().unwrap_or(0)),
                    Self::loc_id(n),
                )
            }),
            3 => nodes.sort_by_key(|&n| (self.progress(n), Self::loc_id(n))),
            _ => {}
        }
    }

    fn stats(&self, node: Location) -> Stats {
        let mut stats = match node {
            Location::Project(ProjectBranch::Project(p)) => {
                self.project_stats.get(&p).copied().unwrap_or_default()
            }
            _ => Stats::default(),
        };
        stats.count = self.direct_active.get(&node).copied().unwrap_or(0);
        stats.subtree = self.active_below.get(&node).copied().unwrap_or(0);
        stats
    }

    fn is_open_node(&self, node: Location) -> bool {
        match node {
            Location::Folder(Some(id)) => self.app.catalog.folders[id].open,
            Location::Folder(None) => self.local.unfiled_open,
            Location::Project(branch) => self.local.expanded.contains(&branch),
        }
    }

    fn push(&mut self, list: bool, row: Row) {
        if list {
            self.p.list.push(row);
        } else {
            self.p.rows.push(row);
        }
    }

    fn push_memos(&mut self, list: bool, ids: &[usize], depth: usize, pinned: Option<usize>) {
        for &id in ids {
            self.push(list, Row::Memo(id, depth, Some(id) == pinned));
            // A memo in a smart group and in its own group is selected once.
            if !std::mem::replace(&mut self.ordered[id], true) {
                self.p.order.push(id);
            }
        }
    }

    fn subgroup(&mut self, list: bool, key: GroupKey, ids: &[usize], depth: usize) {
        if ids.is_empty() {
            return;
        }
        self.push(list, Row::Group(key, depth, ids.len()));
        let open = if !self.local.query.is_empty()
            && matches!(key, GroupKey::Status(..) | GroupKey::Date(..))
        {
            !self.options.search_closed.contains(&key)
        } else {
            self.options.open(key, self.nav)
        };
        if open {
            self.push_memos(list, ids, depth + 1, None);
        }
    }

    /// The memos of a group: its representative memo first, then the
    /// active ones (or the bucket the status filter shows); the unfiled
    /// inbox may be grouped by creation date.
    fn body(&mut self, node: Location, depth: usize, list: bool) {
        let bucket = self.nav.only().unwrap_or(Bucket::Active);
        let mut ids = self.shown(node, bucket);
        let pinned = self.pins.get(&node).copied().filter(|id| ids.contains(id));
        if let Some(pin) = pinned {
            ids.retain(|&id| id != pin);
            ids.insert(0, pin);
        }
        if ids.is_empty() {
            let filtered = self.nav.filtering() || !self.local.query.is_empty();
            if node.unfiled() || list {
                let why = if filtered {
                    Empty::NoMatch
                } else if node.unfiled() && bucket == Bucket::Active {
                    Empty::Inbox
                } else {
                    Empty::Nothing
                };
                self.push(list, Row::Empty(depth, why));
            }
            return;
        }
        if node.unfiled() && self.nav.dates && bucket == Bucket::Active {
            let mut ages = [Age::Today, Age::Week, Age::Month, Age::Older, Age::Future];
            if self.nav.sort == 1 {
                ages[..4].reverse();
            }
            // One pass: each memo into its creation-date group, in list order
            // (the inbox can hold most memos; 미분류 날짜별 is the default).
            let mut groups: [Vec<usize>; 5] = Default::default();
            for &id in &ids {
                let age = Age::of(self.app.data.notes[id].created.date(), self.today);
                groups[age as usize].push(id);
            }
            for age in ages {
                let group = std::mem::take(&mut groups[age as usize]);
                self.subgroup(list, GroupKey::Date(node, age), &group, depth);
            }
        } else {
            self.push_memos(list, &ids, depth, pinned);
        }
    }

    fn status_sections(&mut self, node: Location, depth: usize, list: bool) {
        if self.nav.only().is_some() {
            return;
        }
        for bucket in [Bucket::Completed, Bucket::Wiki] {
            let ids = self.shown(node, bucket);
            self.subgroup(list, GroupKey::Status(node, bucket), &ids, depth);
        }
    }

    fn subtree(&mut self, root: Location, depth: usize) {
        let mut stack = vec![(root, depth)];
        while let Some((node, depth)) = stack.pop() {
            if self.is_hidden(node) || !self.group_shown(node) {
                continue;
            }
            if self.scope_node() == Some(node) {
                self.p.selected_row = Some(self.p.rows.len());
            }
            if matches!(node, Location::Folder(Some(_))) {
                self.p.shown_folders += 1;
            }
            let stats = self.stats(node);
            self.p.rows.push(Row::Branch(node, depth, stats));
            let open = !self.local.query.is_empty() || self.is_open_node(node);
            if !self.local.three {
                if open {
                    self.body(node, depth + 1, false);
                }
                // Unfiled status sections stay apart from the active inbox.
                if open || node.unfiled() {
                    self.status_sections(node, depth + usize::from(!node.unfiled()), false);
                }
            }
            if open {
                let mut children = self.children(node).to_vec();
                self.sort_groups(&mut children);
                stack.extend(children.into_iter().rev().map(|c| (c, depth + 1)));
            }
        }
    }

    fn key_valid(&self, key: NodeKey) -> bool {
        match key {
            NodeKey::Folder(f) => {
                self.folder_view
                    && self.app.catalog.folders.get(f).is_some_and(|f| !f.deleted)
                    && self.hidden.get(f) != Some(&true)
            }
            NodeKey::Project(_) | NodeKey::ProjectFolder(_) => {
                !self.folder_view
                    && key.branch().is_some_and(|b| {
                        self.app
                            .project_branch_location(b)
                            .is_some_and(|l| self.app.valid_project_location(l))
                    })
            }
            NodeKey::Unfiled => false,
        }
    }

    fn smart_lists(&self) -> Vec<Vec<usize>> {
        let mut recent = self.app.catalog.m5.recent.sanitized();
        // Those not listed (the summary's scopes, hidden ones) are gathered
        // only while selected.
        let mut keep = self.app.catalog.m5.smart_shown();
        if let Scope::Smart(s) = self.local.scope {
            keep |= s.bit();
        }
        let kept = Smart::RECENT.iter().enumerate();
        recent.shown = kept
            .map(|(k, s)| u8::from(keep & s.bit() != 0) << k)
            .sum();
        let mut lists = vec![Vec::new(); Smart::ALL.len()];
        for (&node, members) in &self.index.groups {
            if !self.of_axis(node) || self.is_hidden(node) {
                continue;
            }
            for bucket in [Bucket::Active, Bucket::Completed, Bucket::Wiki] {
                if !self.shows(bucket) {
                    continue;
                }
                for &id in members.ids(bucket) {
                    if !self.memo_ok(id, node)
                        || self
                            .app
                            .catalog
                            .nav
                            .skip_work(usize::from(self.folder_view), &self.app.data.notes[id])
                    {
                        continue;
                    }
                    let bits = super::nav::kinds(
                        &self.app.data.notes[id],
                        bucket,
                        self.today,
                        self.is_open_window(id),
                        recent,
                    ) | if bucket == Bucket::Active && node.unfiled() {
                        1 << Smart::Unfiled.code()
                    } else {
                        0
                    };
                    let bits = bits & keep;
                    if bits == 0 {
                        continue;
                    }
                    for (k, list) in lists.iter_mut().enumerate() {
                        if bits & (1 << k) != 0 {
                            list.push(id);
                        }
                    }
                }
            }
        }
        for (k, ids) in lists.iter_mut().enumerate() {
            // 최근 작업: newest first by their time (M5-4).
            let notes = &self.app.data.notes;
            let time: Option<fn(&Note) -> Option<chrono::NaiveDateTime>> = match Smart::ALL[k] {
                Smart::RecentOpened => Some(|n| n.last_accessed_at),
                Smart::RecentModified | Smart::Neglected => Some(|n| n.content_modified_at),
                Smart::RecentClassified => Some(|n| n.membership_changed_at),
                Smart::RecentCompleted => Some(|n| n.completed),
                Smart::Unrecorded => Some(|n| Some(n.created)),
                _ => None,
            };
            match time {
                Some(time) => {
                    ids.sort_unstable_by(|&a, &b| {
                        time(&notes[b]).cmp(&time(&notes[a])).then(a.cmp(&b))
                    });
                    if Smart::ALL[k] == Smart::RecentOpened {
                        ids.truncate(usize::from(recent.opened));
                    }
                }
                None => ids.sort_unstable_by_key(|&id| self.rank[id]),
            }
        }
        lists
    }

    fn sections(&mut self, smart: &[Vec<usize>]) {
        for (section, keys, folded) in [
            (
                Section::Favorites,
                &self.nav.favorites,
                self.nav.fold_favorites,
            ),
            (Section::Recent, &self.nav.recent, self.nav.fold_recent),
        ] {
            let keys: Vec<NodeKey> = keys
                .iter()
                .copied()
                .filter(|&k| self.key_valid(k))
                .collect();
            if keys.is_empty() {
                continue;
            }
            self.p.rows.push(Row::Section(section, keys.len()));
            if !folded {
                self.p
                    .rows
                    .extend(keys.into_iter().map(|k| Row::Shortcut(section, k)));
            }
        }
        // The selected smart group shows (open) even where the smart
        // section does not show it: a summary scope (M5-7), a hidden one, or
        // the section off or folded.
        let shown = self.app.catalog.m5.smart_shown();
        let listed = |kind: Smart| kind.listed() && shown & kind.bit() != 0;
        let selected = match self.local.scope {
            Scope::Smart(kind) => Some(kind),
            _ => None,
        };
        if let Some(kind) = selected {
            if !(listed(kind) && self.nav.smart && !self.nav.fold_smart) {
                let ids = smart[kind as usize].clone();
                self.p.rows.push(Row::Smart(kind, ids.len()));
                if !self.local.three {
                    self.push_memos(false, &ids, 1, None);
                }
            }
        }
        if self.nav.smart {
            let kinds = Smart::ALL
                .iter()
                .zip(smart)
                .filter(|(kind, ids)| listed(**kind) && !ids.is_empty())
                .count();
            self.p.rows.push(Row::Section(Section::Smart, kinds));
            if !self.nav.fold_smart {
                for (k, kind) in Smart::ALL.into_iter().enumerate() {
                    let ids = &smart[k];
                    if !listed(kind) || (ids.is_empty() && selected != Some(kind)) {
                        continue;
                    }
                    self.p.rows.push(Row::Smart(kind, ids.len()));
                    if !self.local.three && self.options.open(GroupKey::Smart(kind), self.nav) {
                        let ids = ids.clone();
                        self.push_memos(false, &ids, 2, None);
                    }
                }
            }
        }
        // User smart folders: no room is taken before the first is made.
        let mine = self.local.mine;
        if mine.is_empty() {
            return;
        }
        self.p.rows.push(Row::Section(Section::Mine, mine.len()));
        if self.nav.fold_mine {
            return;
        }
        for m in mine {
            let shown = m.ids.as_ref().map(|ids| self.mine_shown(m.id, ids));
            self.p.rows.push(Row::Mine(
                m.id,
                MineCount {
                    base: m.ids.as_ref().map(|ids| ids.len()),
                    shown: shown.as_ref().map_or(0, Vec::len),
                },
            ));
            if let Some(shown) = shown {
                if !self.local.three && self.options.open(GroupKey::Mine(m.id), self.nav) {
                    self.push_memos(false, &shown, 2, None);
                }
            }
        }
    }

    fn run(mut self) -> Projection {
        if self.folder_view {
            self.p.hidden_mask = self.hidden.clone();
            self.p.hidden_count = self.hidden.iter().filter(|&&h| h).count();
        }
        self.prepass();
        let smart_needed =
            (self.nav.smart && !self.nav.fold_smart) || matches!(self.local.scope, Scope::Smart(_));
        let smart = if smart_needed {
            self.smart_lists()
        } else {
            vec![Vec::new(); Smart::ALL.len()]
        };
        self.sections(&smart);
        self.p.sections_end = self.p.rows.len();
        if self.folder_view {
            if self.local.dragging_folder {
                self.p.rows.push(Row::RootDrop);
            }
            let mut roots: Vec<Location> = self
                .index
                .folder_roots
                .iter()
                .copied()
                .filter(|n| !n.unfiled())
                .collect();
            self.sort_groups(&mut roots);
            for root in roots {
                self.subtree(root, 0);
            }
            self.p.inbox_start = self.p.rows.len();
            self.subtree(Location::Folder(None), 0);
        } else {
            let mut projects: Vec<Location> = self
                .index
                .project_roots
                .iter()
                .copied()
                .filter(|n| !n.unfiled())
                .collect();
            self.sort_groups(&mut projects);
            projects.retain(|&n| self.group_shown(n));
            let status = |n: Location| match n {
                Location::Project(ProjectBranch::Project(p)) => self.app.catalog.nav.status(p),
                _ => ProjectStatus::Active,
            };
            let used: HashSet<ProjectStatus> = projects.iter().map(|&n| status(n)).collect();
            if used.len() > 1 || used.iter().any(|&s| s != ProjectStatus::Active) {
                for kind in ProjectStatus::ALL {
                    let members: Vec<_> = projects
                        .iter()
                        .copied()
                        .filter(|&n| status(n) == kind)
                        .collect();
                    if members.is_empty() {
                        continue;
                    }
                    self.p.rows.push(Row::Status(kind, members.len()));
                    if !self.nav.fold_status.contains(&kind.code()) {
                        for node in members {
                            self.subtree(node, 1);
                        }
                    }
                }
            } else {
                for node in projects {
                    self.subtree(node, 0);
                }
            }
            self.subtree(Location::Project(ProjectBranch::Unfiled), 0);
        }
        if self.local.three {
            match self.local.scope {
                Scope::Smart(kind) => {
                    let ids = smart[kind as usize].clone();
                    if ids.is_empty() {
                        let why = if self.nav.filtering() || !self.local.query.is_empty() {
                            Empty::NoMatch
                        } else {
                            Empty::Nothing
                        };
                        self.p.list.push(Row::Empty(0, why));
                    } else {
                        self.push_memos(true, &ids, 0, None);
                    }
                }
                Scope::User(id) => {
                    let ids = self
                        .local
                        .mine
                        .iter()
                        .find(|m| m.id == id)
                        .and_then(|m| m.ids.as_ref())
                        .map(|ids| self.mine_shown(id, ids));
                    match ids {
                        Some(ids) if !ids.is_empty() => self.push_memos(true, &ids, 0, None),
                        Some(_) => {
                            let why = if self.nav.filtering() || !self.local.query.is_empty() {
                                Empty::NoMatch
                            } else {
                                Empty::Nothing
                            };
                            self.p.list.push(Row::Empty(0, why));
                        }
                        None => self.p.list.push(Row::Empty(0, Empty::Invalid)),
                    }
                }
                Scope::Group(node) => {
                    let unfiled = if self.folder_view {
                        Location::Folder(None)
                    } else {
                        Location::Project(ProjectBranch::Unfiled)
                    };
                    let node = if self.of_axis(node) && !self.is_hidden(node) {
                        node
                    } else {
                        unfiled
                    };
                    self.body(node, 0, true);
                    self.status_sections(node, 0, true);
                }
            }
        }
        self.p
    }
}

/// Every memo's place in the view's order (memo sort of `nav`): one sort
/// for all memos, then groups order by it. Memos outside the index rank
/// last.
pub(super) fn ranks(app: &App, index: &Index, nav: &NavPrefs) -> Vec<u32> {
    let mut all: Vec<usize> = index
        .groups
        .iter()
        .filter(|(node, _)| matches!(node, Location::Folder(_)))
        .flat_map(|(_, m)| m.active.iter().chain(&m.completed).chain(&m.wiki).copied())
        .collect();
    all.sort_unstable();
    nav.sort_memos(&app.data.notes, &mut all);
    let mut rank = vec![u32::MAX; app.data.notes.len()];
    for (at, &id) in all.iter().enumerate() {
        rank[id] = at as u32;
    }
    rank
}

impl Projection {
    pub(super) fn build(
        app: &App,
        index: &Index,
        nav: &NavPrefs,
        options: &Options,
        local: &HostView,
        hidden_folders: &BTreeSet<usize>,
        today: NaiveDate,
    ) -> Self {
        let folder_view = local.tab == FOLDER_TAB;
        Builder {
            app,
            index,
            nav,
            options,
            local,
            today,
            folder_view,
            hidden: if folder_view {
                index.topology.effective(hidden_folders)
            } else {
                Vec::new()
            },
            name_hit: HashSet::new(),
            scope_set: None,
            direct_active: HashMap::new(),
            content: HashMap::new(),
            active_below: HashMap::new(),
            project_stats: HashMap::new(),
            pins: HashMap::new(),
            ordered: Vec::new(),
            pass: Vec::new(),
            hit: Vec::new(),
            rank: local.ranks.map_or(
                std::borrow::Cow::Owned(Vec::new()),
                std::borrow::Cow::Borrowed,
            ),
            p: Projection::default(),
        }
        .run()
    }
}

/// What the view should scroll to on its next frame.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ScrollTo {
    Group,
    Memo(usize),
}

pub(super) struct ViewState {
    pub(super) travel: super::travel::Travel,
    index: IndexCache,
    pub(super) options: [Options; 2],
    pub(super) folder_unfiled_open: bool,
    projection: Option<(u64, Rc<Projection>)>,
    /// A selected smart group per view, shown instead of the selected group.
    pub(super) smart: [Option<Smart>; 2],
    /// Whether the saved navigation was applied since the last reset.
    pub(super) applied: [bool; 2],
    /// The search of each view (session only).
    pub(super) query: [String; 2],
    /// A narrow window shows the search field over the toolbar.
    pub(super) search_open: bool,
    /// Three panes are in effect this frame (the window is wide enough).
    pub(super) three: [bool; 2],
    /// The preview of a memo while it does not fit beside the list.
    pub(super) peek: bool,
    pub(super) scroll_to: Option<ScrollTo>,
    /// A project branch hovered while memos are dragged (auto expand).
    pub(super) hover_branch: Option<(ProjectBranch, f64)>,
    /// Folder view, detailed statistics: what the next folder row counts
    /// below itself.
    pub(super) row_subtree: Option<usize>,
    pub(super) status_dialog: Option<super::panes::StatusDialog>,
    pub(super) note_dialog: Option<super::panes::NoteDialog>,
    /// The name typed for a new preset in the presets menu.
    pub(super) preset_name: String,
    /// The fingerprint of every memo title at a note revision and count.
    titles: Option<((u64, usize), u64)>,
    /// `ranks` for (index epoch, memo sort, titles when sorted by name).
    ranks: Option<(u64, Rc<Vec<u32>>)>,
    /// `index::schedule_fingerprint` at a note revision, activity stamp
    /// count (M5-4) and note count.
    schedules: Option<((u64, u64, usize), u64)>,
    /// What the search of titles and texts found.
    pub(super) found: Found,
    /// The hidden-folder dialog while it is open (folder view only).
    pub(super) hidden_dialog: Option<super::hidden::Dialog>,
    /// This frame's fonts, density and color display of the current view.
    pub(super) look: Rc<super::render::Look>,
    /// Inherited folder colors by folder ID, keyed by index epoch and style
    /// revision.
    pub(super) folder_colors: Option<(u64, Rc<Vec<Option<super::style::Rgb>>>)>,
    pub(super) style_dialog: Option<super::appearance::StyleDialog>,
    pub(super) color_apply: Option<super::appearance::ColorApply>,
    /// The view the settings page edits (`PROJECT_TAB` or `FOLDER_TAB`).
    pub(super) settings_view: usize,
    /// While the project or folder view is being drawn (its preview then
    /// shows icon actions; the agenda's preview keeps text).
    pub(super) drawing: bool,
    /// The previewed memo with its membership key (`revamp_membership_key`)
    /// and the projection it was last seen in: a memo classified, completed
    /// or trashed out of the list hands the preview to the next one.
    preview_key: Option<(usize, u64)>,
    /// The memo last seen in the list, and what that list was about.
    listed: Option<(usize, u64)>,
    /// The memo written in within the preview, its field, and when the
    /// keyboard was last in it.
    pub(super) wrote: Option<(usize, egui::Id, f64)>,
    last_projection: Option<Rc<Projection>>,
    /// The folder deletion waiting for its confirmation.
    pub(super) delete_dialog: Option<super::panes::DeleteDialog>,
    /// The memo the preview moved to by itself this frame (R03): not an
    /// access by the user (M5-4).
    pub(super) auto_selected: Option<usize>,
    /// The memo selected when the view last looked (M5-4).
    seen_selected: Option<usize>,
    /// The project cards (M5-5) for their inputs.
    pub(super) cards: Option<(u64, Rc<super::cards::Grid>)>,
    /// The work summary (M5-7) for its inputs.
    pub(super) summary: Option<(u64, super::summary::Summary)>,
    /// The view's projection in the card layout, for its grid and the
    /// selected memo it keeps.
    pub(super) card_projection: Option<CardProjection>,
    /// A project was opened from its card: the path line goes back.
    pub(super) card_return: bool,
    /// Cards drawn (tests: only the rows in view are).
    #[cfg(test)]
    pub(super) cards_drawn: usize,
    /// Where each drawn card was this frame (tests).
    #[cfg(test)]
    pub(super) card_rects: Vec<(usize, egui::Rect)>,
    /// A selected user smart folder per view, shown instead of the selected
    /// group (M5-1).
    pub(super) mine: [Option<u64>; 2],
    /// Results of the user smart folders.
    pub(super) mine_cache: super::smart::MineCache,
    /// The smart folder editor and the smart folder waiting to be deleted.
    pub(super) mine_editor: Option<super::smart::Editor>,
    pub(super) mine_delete: Option<u64>,
    /// The sort dialog of a group (M5-2).
    pub(super) sort_dialog: Option<super::sort::SortDialog>,
    /// The classification rules, their editor and suggestions (M5-3).
    pub(super) rules: super::rules::RuleDialogs,
    /// While the list pane draws a group ordered by hand: that group (its
    /// rows take drops before and after them).
    pub(super) arranging: Option<super::sort::SortScope>,
    /// The move dialog while it is open (M5.6).
    pub(super) picker: Option<super::picker::Picker>,
    /// Commands applied so far (each one undoable).
    pub(super) edits: u64,
    /// The toast a button belongs to, and what it does (M5.6).
    pub(super) toast_action: Option<(String, super::undo::ToastAction)>,
    /// The memo row being drawn is listed away from its group: it tells
    /// where it belongs (M5.6).
    pub(super) row_origin: bool,
    /// The smart folder of the row being drawn, and of the row the open
    /// memo was picked in (it may have others).
    pub(super) row_place: Option<GroupKey>,
    pub(super) memo_place: Option<GroupKey>,
    /// What the empty preview tells about the selected group, for its
    /// inputs (M5.6).
    pub(super) glance: Option<(u64, Rc<super::glance::Glance>)>,
    /// A card's line for new memos while it is open (M5.6).
    pub(super) card_drafts: HashMap<usize, String>,
    pub(super) card_preview: Option<usize>,
    pub(super) card_add: Option<super::cards::CardAdd>,
    /// Folders made this session (M4.5 R07).
    pub(super) fresh_folders: BTreeSet<usize>,
    /// A folder's name as typed while it is renamed (M4.5 R05).
    pub(super) rename_text: Option<(usize, String)>,
    #[cfg(test)]
    pub(super) hidden_button: Option<egui::Rect>,
    /// Projections built so far (benchmarks).
    #[cfg(test)]
    pub(super) projection_builds: u64,
}

impl ViewState {
    /// The fingerprint of every memo title. Hashed again only when a memo
    /// was borrowed for writing (the preview's editor does so every frame
    /// without changing titles).
    pub(super) fn title_print(&mut self, notes: &crate::model::Notes) -> u64 {
        let revision = (notes.revision(), notes.len());
        match self.titles {
            Some((at, hash)) if at == revision => hash,
            _ => {
                let mut h = std::collections::hash_map::DefaultHasher::new();
                for note in notes.iter() {
                    std::hash::Hash::hash(&note.title, &mut h);
                }
                let hash = std::hash::Hasher::finish(&h);
                self.titles = Some((revision, hash));
                hash
            }
        }
    }

    /// `index::schedule_fingerprint`, worked out again when it may differ.
    /// `activity`: activity stamps do not count as list changes (M5-4).
    pub(super) fn schedule_print(&mut self, notes: &crate::model::Notes, activity: u64) -> u64 {
        let revision = (notes.revision(), activity, notes.len());
        match self.schedules {
            Some((at, hash)) if at == revision => hash,
            _ => {
                let hash = index::schedule_fingerprint(notes);
                self.schedules = Some((revision, hash));
                hash
            }
        }
    }

    pub(super) fn index_epoch(&self) -> u64 {
        self.index.epoch
    }

    /// Hidden folders as the last projection counted them.
    pub(super) fn cached_hidden_count(&self) -> Option<usize> {
        self.projection.as_ref().map(|(_, p)| p.hidden_count)
    }

    /// The memos the view shows now, in their order.
    pub(super) fn shown_order(&self) -> &[usize] {
        self.projection
            .as_ref()
            .map_or(&[], |(_, p)| p.order.as_slice())
    }
}

impl Default for ViewState {
    fn default() -> Self {
        Self {
            index: IndexCache::default(),
            options: Default::default(),
            folder_unfiled_open: true,
            projection: None,
            smart: [None; 2],
            applied: [false; 2],
            travel: Default::default(),
            query: Default::default(),
            search_open: false,
            three: [false; 2],
            peek: false,
            scroll_to: None,
            hover_branch: None,
            row_subtree: None,
            status_dialog: None,
            note_dialog: None,
            preset_name: String::new(),
            titles: None,
            ranks: None,
            schedules: None,
            found: Found::default(),
            hidden_dialog: None,
            look: Rc::default(),
            folder_colors: None,
            style_dialog: None,
            color_apply: None,
            settings_view: FOLDER_TAB,
            drawing: false,
            preview_key: None,
            listed: None,
            wrote: None,
            last_projection: None,
            delete_dialog: None,
            auto_selected: None,
            seen_selected: None,
            cards: None,
            summary: None,
            card_projection: None,
            card_return: false,
            #[cfg(test)]
            cards_drawn: 0,
            #[cfg(test)]
            card_rects: Vec::new(),
            mine: [None; 2],
            mine_cache: Default::default(),
            mine_editor: None,
            mine_delete: None,
            sort_dialog: None,
            rules: Default::default(),
            arranging: None,
            picker: None,
            edits: 0,
            toast_action: None,
            row_origin: false,
            row_place: None,
            memo_place: None,
            glance: None,
            card_drafts: Default::default(),
            card_preview: None,
            card_add: None,
            fresh_folders: BTreeSet::new(),
            rename_text: None,
            #[cfg(test)]
            hidden_button: None,
            #[cfg(test)]
            projection_builds: 0,
        }
    }
}

/// The smart folder a row heads, whose memos follow it.
fn place_of(row: &Row) -> Option<GroupKey> {
    match *row {
        Row::Smart(kind, _) => Some(GroupKey::Smart(kind)),
        Row::Mine(id, _) => Some(GroupKey::Mine(id)),
        _ => None,
    }
}

/// The smart folder that the memos at `at` are listed in.
fn place_at(rows: &[Row], at: usize) -> Option<GroupKey> {
    rows[..at].iter().rev().find_map(place_of)
}

/// The rows of memos in a tree whose first `own` rows are its sections:
/// where each is, the memo, and the smart folder it is listed in there.
pub(super) fn memo_places(
    rows: &[Row],
    own: usize,
) -> impl Iterator<Item = (usize, usize, Option<GroupKey>)> + '_ {
    let mut place = None;
    rows.iter().enumerate().filter_map(move |(at, row)| {
        place = place_of(row).or(place).filter(|_| at < own);
        match *row {
            Row::Memo(id, ..) => Some((at, id, place)),
            _ => None,
        }
    })
}

/// The first memo after `id` in `before` that `now` still lists, else the
/// nearest one before it.
fn next_kept(before: &[usize], id: usize, now: &[usize]) -> Option<usize> {
    let at = before.iter().position(|&x| x == id)?;
    let shown: HashSet<usize> = now.iter().copied().collect();
    before[at + 1..]
        .iter()
        .chain(before[..at].iter().rev())
        .copied()
        .find(|x| shown.contains(x))
}

impl App {
    #[cfg(test)]
    pub(super) fn expand_revamp_wiki(&mut self) {
        self.catalog.nav.views[self.catalog.tab.min(1)].wiki = true;
    }

    /// What the current tab shows: general folder rows, memos in display
    /// order, the hidden folder count, and the index. Prunes the selection
    /// as a frame would.
    #[cfg(test)]
    pub(super) fn revamp_shown(
        &mut self,
        today: NaiveDate,
    ) -> (Vec<usize>, Vec<usize>, usize, Rc<Index>) {
        let (index, projection) = self.revamp_projection(today);
        self.revamp_retain_visible(&projection);
        let folders = projection
            .rows
            .iter()
            .filter_map(|row| match *row {
                Row::Branch(Location::Folder(Some(id)), ..) => Some(id),
                _ => None,
            })
            .collect();
        (
            folders,
            projection.order.clone(),
            projection.hidden_count,
            index,
        )
    }

    pub(super) fn clear_revamp_transients(&mut self) {
        self.catalog.revamp = ViewState::default();
        self.catalog.selected = None;
        self.catalog.selected_day = None;
        self.catalog.folder_selected = None;
        self.catalog.rename = None;
        self.catalog.rename_focus = false;
        self.catalog.find_selection = None;
        self.catalog.results_open = false;
        self.catalog.results.clear();
        self.catalog.results_selected.clear();
        self.catalog.selection_order.clear();
        self.catalog.drag_sources.clear();
        self.catalog.drag_targets.clear();
        self.catalog.batch_targets.clear();
        self.catalog.hover_folder = None;
        self.catalog.folder_drop_list = false;
    }

    pub(super) fn close_view_dialogs(&mut self) {
        let v = &mut self.catalog.revamp;
        v.hidden_dialog = None;
        v.style_dialog = None;
        v.color_apply = None;
        v.status_dialog = None;
        v.note_dialog = None;
        v.delete_dialog = None;
        v.mine_editor = None;
        v.mine_delete = None;
        v.sort_dialog = None;
        v.picker = None;
    }

    /// The index, rebuilt first if the data changed.
    pub(super) fn revamp_index(&mut self) -> Rc<Index> {
        let mut state = std::mem::take(&mut self.catalog.revamp);
        let index = state.index.get(self);
        self.catalog.revamp = state;
        index
    }

    /// What the current view shows its memos for.
    pub(super) fn revamp_scope(&self) -> Scope {
        let tab = self.catalog.tab.min(1);
        if let Some(id) = self.catalog.revamp.mine[tab]
            .filter(|&id| self.catalog.m5.smart(id).is_some_and(|d| d.shows_in(tab)))
        {
            return Scope::User(id);
        }
        if let Some(smart) = self.catalog.revamp.smart[tab] {
            return Scope::Smart(smart);
        }
        Scope::Group(if tab == FOLDER_TAB {
            Location::Folder(self.catalog.folder_selected)
        } else {
            Location::Project(
                self.catalog
                    .project_branch
                    .unwrap_or(ProjectBranch::Unfiled),
            )
        })
    }

    pub(super) fn revamp_projection(&mut self, today: NaiveDate) -> (Rc<Index>, Rc<Projection>) {
        let scope = self.revamp_scope();
        let mut state = std::mem::take(&mut self.catalog.revamp);
        let old_epoch = state.index.epoch;
        let index = state.index.get(self);
        if old_epoch != state.index.epoch {
            self.catalog.dragging = None;
            self.catalog.hover_folder = None;
        }
        let tab = self.catalog.tab.min(1);
        let nav = self.catalog.nav.views[tab].sanitized();
        let query = state.query[tab].trim().to_lowercase();
        if query.is_empty() {
            state.options[tab].search_closed.clear();
        }
        let open: Vec<usize> = self.studio.open_windows();
        let dragging_folder = matches!(self.catalog.dragging, Some((FolderDrag::Folder(_), _)));
        let names = (nav.group_sort == 1 || !query.is_empty()).then(|| {
            crate::lists::key((
                self.catalog
                    .folders
                    .iter()
                    .map(|f| f.title.as_str())
                    .collect::<Vec<_>>(),
                &self.data.projects,
                self.catalog
                    .project_folders
                    .iter()
                    .map(|f| f.title.as_str())
                    .collect::<Vec<_>>(),
            ))
        });
        // What the user smart folders worked out now read besides the index.
        let mine_reads = self.revamp_mine_reads(tab, &nav, scope);
        // Groups with their own memo order and what their keys read (M5-2).
        let sorts = self.revamp_sorts(tab);
        let sort_reads = self.revamp_sort_reads(&sorts, scope);
        // Titles are not in the index: searching and name order follow them
        // here.
        let titles = (!query.is_empty() || nav.sort == 2 || mine_reads.titles || sort_reads.0)
            .then(|| state.title_print(&self.data.notes));
        let found = (nav.body_search && !query.is_empty())
            .then(|| state.found.refresh(&self.data.notes, &query));
        // Importance and schedules matter only to smart groups, the
        // schedule and importance filters and the schedule order.
        let schedules = ((nav.smart && !nav.fold_smart)
            || matches!(scope, Scope::Smart(_))
            || nav.schedule != 0
            || nav.starred
            || nav.sort == 3
            || mine_reads.schedules
            || mine_reads.activity
            || sort_reads.1)
            .then(|| state.schedule_print(&self.data.notes, self.catalog.activity.revision));
        let mine = self.revamp_mine(
            &mut state.mine_cache,
            &nav,
            scope,
            &super::smart::MineInputs {
                tab,
                index: &index,
                epoch: state.index.epoch,
                today,
                open: &open,
                titles,
                schedules,
                // The schedule fingerprint holds the activity times too.
                activity: schedules,
            },
        );
        let key = crate::lists::key((
            (state.index.epoch, tab, today, state.three[tab]),
            state.folder_unfiled_open,
            self.catalog
                .folders
                .iter()
                .map(|f| f.open)
                .collect::<Vec<_>>(),
            {
                let mut keys: Vec<_> = self
                    .catalog
                    .project_expanded
                    .iter()
                    .map(crate::lists::key)
                    .collect();
                keys.sort_unstable();
                keys
            },
            (
                // What the projection reads of the view's settings (the
                // remembered selection and expansion are read live).
                crate::lists::key((
                    [
                        nav.layout,
                        nav.sort,
                        nav.group_sort,
                        nav.status,
                        nav.period,
                        nav.kind,
                        nav.schedule,
                        nav.search_scope,
                    ],
                    [
                        nav.starred,
                        nav.dates,
                        nav.completed,
                        nav.wiki,
                        nav.details,
                        nav.show_empty,
                        nav.smart,
                        nav.fold_favorites,
                        nav.fold_recent,
                        nav.fold_smart,
                        nav.fold_mine,
                    ],
                    (
                        nav.both_unfiled,
                        nav.skip_archive,
                        nav.descendants,
                        nav.body_search,
                        found,
                    ),
                    &nav.fold_status,
                    &nav.favorites,
                    &nav.recent,
                )),
                state.options[tab].key(),
                self.catalog.nav.revision,
                mine.iter().map(|m| (m.id, m.key)).collect::<Vec<_>>(),
                (
                    self.catalog.m5.revision,
                    self.catalog.order_revision,
                    sorts.len(),
                ),
            ),
            // Ordered set: an unchanged set has the same key.
            &self.catalog.hidden_folders,
            (
                crate::lists::key(format!("{scope:?}")),
                titles.map(|hash| (query.as_str(), hash)),
                schedules,
                (nav.smart || nav.kind != 0).then_some(&open),
                names,
                dragging_folder,
                (self.catalog.rename, &state.fresh_folders),
            ),
        ));
        let projection =
            if let Some((_, projection)) = state.projection.as_ref().filter(|(k, _)| *k == key) {
                projection.clone()
            } else {
                // The order of all memos depends only on them and the sort:
                // hiding, searching or filtering reuse it.
                let rank_key = crate::lists::key((
                    state.index.epoch,
                    nav.sort,
                    titles.filter(|_| nav.sort == 2),
                    schedules.filter(|_| nav.sort == 3),
                ));
                let ranks = match &state.ranks {
                    Some((k, r)) if *k == rank_key && r.len() == self.data.notes.len() => r.clone(),
                    _ => {
                        let r = Rc::new(ranks(self, &index, &nav));
                        state.ranks = Some((rank_key, r.clone()));
                        r
                    }
                };
                let local = HostView {
                    tab,
                    scope,
                    expanded: &self.catalog.project_expanded,
                    unfiled_open: if tab == FOLDER_TAB {
                        state.folder_unfiled_open
                    } else {
                        self.catalog
                            .project_expanded
                            .contains(&ProjectBranch::Unfiled)
                    },
                    query: &query,
                    three: state.three[tab],
                    dragging_folder,
                    keep: self.catalog.rename,
                    fresh: &state.fresh_folders,
                    open: &open,
                    ranks: Some(&ranks),
                    mine: &mine,
                    sorts: Some(&sorts),
                    found: found.map(|_| state.found.hits.as_slice()),
                };
                let projection = Rc::new(Projection::build(
                    self,
                    &index,
                    &nav,
                    &state.options[tab],
                    &local,
                    &self.catalog.hidden_folders,
                    today,
                ));
                state.projection = Some((key, projection.clone()));
                #[cfg(test)]
                {
                    state.projection_builds += 1;
                }
                projection
            };
        self.catalog.revamp = state;
        if !projection.stale_pins.is_empty() && !self.catalog.view_read_only() {
            self.catalog.nav.release_pins(&projection.stale_pins);
        }
        (index, projection)
    }

    /// What a memo belongs to and its state: tells a memo classified,
    /// completed or trashed out of a list from one a collapse, a hide or a
    /// filter took out.
    fn revamp_membership_key(&self, id: usize) -> u64 {
        let Some(note) = self.data.notes.get(id) else {
            return 0;
        };
        let place = self.project_note_location(id);
        crate::lists::key((
            self.catalog.assignments.get(&id).copied(),
            (place.project, place.folder),
            (note.done, note.deleted, note.purged),
            index::bucket(note),
        ))
    }

    /// What the list is about, whatever its search and filters.
    fn revamp_list_key(&self) -> u64 {
        let tab = self.revamp_tab();
        let three = self.catalog.revamp.three[tab];
        crate::lists::key((
            (tab, three, self.revamp_cards_shown()),
            three.then(|| self.revamp_scope()),
            self.catalog.nav.views[tab].descendants,
            &self.catalog.hidden_folders,
        ))
    }

    /// Whether only the search or a filter leaves the open memo out: it was
    /// listed before, and it may still be written in.
    pub(super) fn revamp_filtered_out(&self, id: usize) -> bool {
        (self.revamp_searching() || self.catalog.nav.views[self.revamp_tab()].filtering())
            && self.catalog.revamp.listed == Some((id, self.revamp_list_key()))
            && self.catalog_actionable(id)
    }

    /// Notes that the keyboard is in a text of memo `i`, shown in `area`.
    pub(crate) fn revamp_note_writing(&mut self, ui: &egui::Ui, i: usize, area: egui::Rect) {
        let ctx = ui.ctx();
        let Some(field) = ctx.memory(|m| m.focused()) else {
            return;
        };
        let text = egui::TextEdit::load_state(ctx, field).is_some();
        let here = |r: egui::Response| area.intersects(r.rect);
        if text && ctx.read_response(field).is_some_and(here) {
            self.catalog.revamp.wrote = Some((i, field, ctx.input(|i| i.time)));
        }
    }

    /// The memo being written in within the preview, or that was a moment
    /// ago: on the way from the title to the text no field has the keyboard,
    /// nor while a menu of its tools is open.
    pub(super) fn revamp_written_in(&mut self, ctx: &egui::Context) -> Option<usize> {
        let (id, field, at) = self.catalog.revamp.wrote.as_mut()?;
        let now = ctx.input(|i| i.time);
        let menu = crate::float::open_now(ctx) || ctx.memory(|m| m.any_popup_open());
        if menu || ctx.memory(|m| m.focused()) == Some(*field) {
            *at = now;
        }
        (now - *at < 1. && self.catalog.selected == Some(*id)).then_some(*id)
    }

    pub(super) fn revamp_retain_visible(&mut self, projection: &Rc<Projection>) {
        if let Some(id) = self.catalog.selected {
            if projection.order.contains(&id) {
                self.catalog.revamp.listed = Some((id, self.revamp_list_key()));
                if self.revamp_cards_shown() {
                    self.catalog.revamp.card_preview = Some(id);
                }
            }
        }
        if let Some(id) = self
            .catalog
            .selected
            .filter(|id| !projection.order.contains(id))
        {
            // Classified, completed or trashed away: the next memo of the
            // list before takes the preview (M4.5 R03). A hide or another
            // group closes it.
            let moved = self
                .catalog
                .revamp
                .preview_key
                .is_some_and(|(seen, key)| seen == id && key != self.revamp_membership_key(id));
            let next = self
                .catalog
                .revamp
                .last_projection
                .as_ref()
                .filter(|_| moved)
                .and_then(|before| next_kept(&before.order, id, &projection.order));
            if let Some(next) = next {
                self.catalog.selected_day = None;
                self.catalog.find_selection = None;
                self.catalog.selected = Some(next);
                self.catalog.revamp.auto_selected = Some(next);
                self.catalog.revamp.scroll_to = Some(ScrollTo::Memo(next));
            } else if !moved && self.revamp_folded_away(id) {
                // Folded away (M4.5 R06): still being read; only its row
                // and its highlight are gone.
            } else if !moved && self.revamp_filtered_out(id) {
                // Maybe by the very word that is being corrected in it.
            } else {
                self.catalog.selected_day = None;
                self.catalog.find_selection = None;
                self.catalog.selected = None;
                self.catalog.revamp.peek = false;
            }
        }
        self.catalog.revamp.preview_key = self
            .catalog
            .selected
            .map(|id| (id, self.revamp_membership_key(id)));
        self.catalog.revamp.last_projection = Some(projection.clone());
        if self.catalog.selection_order != projection.order {
            self.catalog.selection.retain_visible(&projection.order);
            if let Some((FolderDrag::Notes(ids), _)) = &self.catalog.dragging {
                let visible: HashSet<_> = projection.order.iter().copied().collect();
                if ids.iter().any(|id| !visible.contains(id)) {
                    self.catalog.dragging = None;
                    self.catalog.hover_folder = None;
                }
            }
        }
    }

    /// Whether a memo is out of the tree only because a group above it is
    /// folded: a folder, a project (folder) or the unfiled memos (two panes;
    /// the lists of three panes never fold memos away). The completed and
    /// wiki sections are not groups: a memo gone into one closes as before.
    pub(super) fn revamp_folded_away(&self, id: usize) -> bool {
        let tab = self.revamp_tab();
        if self.revamp_cards_shown() {
            return self.catalog.revamp.card_preview == Some(id)
                && self.catalog_actionable(id)
                && self.data.notes[id].project.is_some_and(|project| {
                    self.catalog
                        .revamp
                        .cards
                        .as_ref()
                        .is_some_and(|(_, g)| g.shown().any(|c| c.project == project))
                });
        }
        if self.catalog.revamp.three[tab] {
            return false;
        }
        let Some(note) = self.data.notes.get(id) else {
            return false;
        };
        if note.purged || !self.visible(id) {
            return false;
        }
        if index::bucket(note) != Some(Bucket::Active) {
            return false;
        }
        if tab == FOLDER_TAB {
            let folders = &self.catalog.folders;
            let Some(mut f) = self
                .catalog
                .assignments
                .get(&id)
                .copied()
                .filter(|&f| folders.get(f).is_some_and(|x| !x.deleted))
            else {
                return !self.catalog.revamp.folder_unfiled_open;
            };
            for _ in 0..folders.len() {
                if !folders[f].open {
                    return true;
                }
                match folders[f].parent.filter(|&p| folders.get(p).is_some()) {
                    Some(p) => f = p,
                    None => break,
                }
            }
            false
        } else {
            let place = self.project_note_location(id);
            let mut branch = place.folder.map_or(
                place
                    .project
                    .map_or(ProjectBranch::Unfiled, ProjectBranch::Project),
                ProjectBranch::Folder,
            );
            for _ in 0..=self.catalog.project_folders.len() {
                if !self.catalog.project_expanded.contains(&branch) {
                    return true;
                }
                branch = match branch {
                    ProjectBranch::Folder(f) => {
                        let Some(folder) = self.catalog.project_folders.get(f) else {
                            break;
                        };
                        folder
                            .parent
                            .filter(|&p| {
                                p < f
                                    && self
                                        .catalog
                                        .project_folders
                                        .get(p)
                                        .is_some_and(|x| x.project == folder.project)
                            })
                            .map_or(
                                ProjectBranch::Project(folder.project),
                                ProjectBranch::Folder,
                            )
                    }
                    _ => break,
                };
            }
            false
        }
    }

    pub(super) fn catalog_revamp_ui(&mut self, ui: &mut egui::Ui) {
        self.catalog.revamp.drawing = true;
        self.catalog_revamp_view(ui);
        self.catalog.revamp.drawing = false;
    }

    fn catalog_revamp_view(&mut self, ui: &mut egui::Ui) {
        // Results from the all-memos search belong to its own view.
        self.catalog.results_open = false;
        self.catalog.revamp.auto_selected = None;
        #[cfg(test)]
        {
            self.catalog.revamp.cards_drawn = 0;
            self.catalog.revamp.card_rects.clear();
        }
        let tab = self.catalog.tab.min(1);
        let folder_view = tab == FOLDER_TAB;
        self.catalog.revamp.look = Rc::new(self.revamp_resolve_look(ui, tab));
        self.revamp_apply_nav(tab);
        if folder_view {
            if self.catalog.folder_selected.is_some_and(|id| {
                self.catalog
                    .folders
                    .get(id)
                    .is_none_or(|folder| folder.deleted)
            }) {
                self.catalog.folder_selected = None;
                self.catalog.rename = None;
            }
        } else {
            // The dialog belongs to the folder view.
            self.catalog.revamp.hidden_dialog = None;
            if self.catalog.project_branch.is_some_and(|branch| {
                self.project_branch_location(branch)
                    .is_none_or(|loc| !self.valid_project_location(loc))
            }) {
                self.catalog.project_branch = None;
                self.catalog.project_folder_rename = None;
            }
        }
        let memo_before = self.catalog.selected;
        if self.catalog.revamp.card_preview != self.catalog.selected || !self.revamp_cards_shown() {
            self.catalog.revamp.card_preview = None;
        }
        let before = self.revamp_nav_live(tab);
        let old_nav = self.catalog.nav.views[tab].clone();
        let previous_folder = self.catalog.folder_selected;
        self.revamp_search_key(ui);
        self.revamp_automation_bar(ui);
        self.revamp_toolbar(ui);
        self.revamp_summary_bar(ui);
        if previous_folder != self.catalog.folder_selected {
            self.catalog.selection.clear();
        }
        if old_nav != self.catalog.nav.views[tab] {
            self.catalog.dragging = None;
        }
        let layout = self.catalog.nav.views[tab].sanitized().layout;
        self.catalog.revamp.three[tab] = layout == super::nav::LAYOUT_THREE
            && ui.available_width() >= super::panes::TREE_MIN + super::panes::LIST_MIN + 8.;
        let today = Local::now().date_naive();
        let (index, projection) = self.revamp_view_projection(today);
        if folder_view {
            // A folder hidden by an undo, a restore or another window.
            let hidden = |f: usize| projection.hidden_mask.get(f) == Some(&true);
            if self.catalog.folder_selected.is_some_and(hidden)
                || self.catalog.rename.is_some_and(hidden)
            {
                self.revamp_visibility_changed();
            }
        }
        self.revamp_retain_visible(&projection);
        self.revamp_travel_bar(ui, &projection.order);
        self.revamp_refresh_folder_colors(&index);
        self.catalog_selection_bar_with(ui, projection.order.clone(), false);
        // Before ↑/↓: egui takes Shift+↓ for ↓ (M5.6 keys).
        self.revamp_view_keys(ui.ctx(), &projection);
        self.revamp_arrow_keys(ui, &projection);
        self.revamp_move_key(ui.ctx());
        let preview_fields = self.catalog.selected.and_then(|id| {
            self.data
                .notes
                .get(id)
                .map(|n| (id, n.project, index::bucket(n)))
        });
        if index.invalid_references > 0 {
            ui::hint(
                ui,
                format!(
                    "유효하지 않은 분류 참조 {}건 · 화면에 임시 위치로 표시",
                    index.invalid_references
                ),
            );
        }
        let query = self.catalog.revamp.query[tab].trim().to_string();
        if !query.is_empty()
            && projection.search_hits == 0
            && !self.catalog.nav.views[tab].body_search
            && !self.revamp_cards_shown()
        {
            self.revamp_body_search_hint(ui, &query);
        }
        self.revamp_panes(ui, &projection);
        if folder_view {
            self.revamp_hidden_dialog(ui.ctx(), &index);
        }
        self.revamp_style_dialogs(ui.ctx());
        self.revamp_nav_dialogs(ui.ctx(), &index);
        self.revamp_picker_ui(ui);
        // Refresh after input, including mutations made by the preview or a
        // row context menu, before the shared drag handler consumes a release.
        let preview_changed = preview_fields.is_some_and(|(id, project, bucket)| {
            self.data
                .notes
                .get(id)
                .is_none_or(|note| note.project != project || index::bucket(note) != bucket)
        });
        if preview_changed || ui.input(|input| !input.events.is_empty()) {
            let (_, current) = self.revamp_view_projection(today);
            if !Rc::ptr_eq(&projection, &current) {
                self.revamp_retain_visible(&current);
                self.catalog.selection_order = current.order.clone();
                self.catalog.drag_sources.clear();
                self.catalog.drag_targets.clear();
                self.catalog.batch_targets.clear();
                ui.ctx().request_repaint();
            }
        }
        let after = self.revamp_nav_live(tab);
        // Delete is about what was picked last: a group or a memo.
        if self.catalog.selected != memo_before {
            self.catalog.group_last = false;
        } else if after.selected != before.selected {
            self.catalog.group_last = true;
        }
        if after != before {
            self.revamp_store_nav(tab, &before, after);
        }
        // A memo the user selected (here or elsewhere since the last look)
        // is an access (M5-4); not the one the preview moved to by itself.
        let selected = self.catalog.selected;
        if self.catalog.nav.views[tab].last_memo != selected {
            // Only remembered: nothing in the list depends on it.
            self.catalog.nav.views[tab].last_memo = selected;
            self.saving.request();
        }
        if selected != self.catalog.revamp.seen_selected {
            self.catalog.revamp.seen_selected = selected;
            if let Some(id) = selected.filter(|&id| Some(id) != self.catalog.revamp.auto_selected) {
                self.revamp_touch_access(id, Local::now().timestamp() as f64);
            }
        }
    }

    /// The list chose a memo to show by itself: that is no access.
    pub(super) fn revamp_shown_by_itself(&mut self) {
        self.catalog.revamp.seen_selected = self.catalog.selected;
    }

    /// A scrolled list of rows; `scroll`: the row to bring into view.
    /// Memo rows from `own` on are in their own group (before it: the
    /// sections' shortcuts and smart groups).
    pub(super) fn revamp_tree(
        &mut self,
        ui: &mut egui::Ui,
        height: f32,
        id: &str,
        rows: &[Row],
        scroll: Option<usize>,
        own: usize,
    ) {
        let look = self.catalog.revamp.look.clone();
        let row_height = look.row;
        // Memos listed away from their group say where they belong (M5.6):
        // the sections' rows, and a smart scope's list.
        let mixed_list = id == "list"
            && (self.catalog.nav.views[self.revamp_tab()].descendants
                || !matches!(self.revamp_scope(), Scope::Group(_)));
        ui.scope(|ui| {
            // show_rows steps by row height plus item spacing: the gap.
            ui.spacing_mut().item_spacing.y = look.gap;
            let mut area = egui::ScrollArea::vertical()
                .id_salt(("catalog_revamp_tree", id))
                .max_height(height.max(0.))
                .auto_shrink([false, false]);
            if let Some(at) = scroll {
                let step = row_height + look.gap;
                area = area.vertical_scroll_offset((at as f32 * step - height / 3.).max(0.));
            }
            area.show_rows(ui, row_height, rows.len(), |ui, range| {
                self.catalog_drag_scroll(ui);
                let first = range.start;
                // A memo can be listed in several smart folders and in its
                // own group: each of its rows has to answer for itself.
                let mut place = place_at(rows, first);
                for (at, row) in rows[range].iter().enumerate() {
                    place = place_of(row).or(place).filter(|_| first + at < own);
                    let place = place.filter(|_| matches!(row, Row::Memo(..)));
                    self.catalog.revamp.row_place = place;
                    let response = ui.allocate_ui_with_layout(
                        Vec2::new(ui.available_width(), row_height),
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| {
                            ui.set_height(row_height);
                            let origin = if id == "list" {
                                mixed_list
                            } else {
                                first + at < own
                            };
                            ui.push_id((id, place), |ui| {
                                self.revamp_row(
                                    ui,
                                    *row,
                                    row_height,
                                    first + at >= own && !mixed_list,
                                    origin,
                                )
                            })
                        },
                    );
                    if look.view.dividers
                        && first + at > 0
                        && matches!(
                            row,
                            Row::Branch(_, 0, _) | Row::Section(..) | Row::Status(..)
                        )
                    {
                        let y = response.response.rect.top() - look.gap / 2.;
                        ui.painter().hline(
                            response.response.rect.x_range(),
                            y,
                            Stroke::new(1.0_f32, ui::t(ui).line),
                        );
                    }
                }
            });
        });
        self.catalog.revamp.row_place = None;
    }

    /// Depth indentation, never more than half the row.
    pub(super) fn revamp_indent(&self, ui: &egui::Ui, depth: usize) -> f32 {
        (depth as f32 * self.catalog.revamp.look.indent).min(ui.available_width() * 0.5)
    }

    fn revamp_row(&mut self, ui: &mut egui::Ui, row: Row, height: f32, own: bool, origin: bool) {
        let tab = self.catalog.tab.min(1);
        match row {
            Row::Branch(Location::Project(branch), depth, stats) => {
                self.project_tree_branch(ui, branch, depth, stats);
            }
            Row::Memo(id, depth, pinned) if tab == PROJECT_TAB => {
                self.catalog.revamp.row_origin = origin;
                let rect = ui
                    .horizontal(|ui| {
                        ui.add_space(self.revamp_indent(ui, depth));
                        if pinned {
                            self.revamp_pin_mark(ui);
                        }
                        self.project_tree_memo(ui, id, 0);
                    })
                    .response
                    .rect;
                self.catalog.revamp.row_origin = false;
                if let Some(scope) = self.revamp_row_arrange(id, own) {
                    self.revamp_arrange_drop(ui, rect, scope, id);
                }
            }
            Row::Branch(Location::Folder(Some(id)), depth, stats) => {
                if !self.catalog.folders[id].deleted {
                    self.catalog.revamp.row_subtree = Some(stats.subtree);
                    ui.push_id(("folder", id), |ui| {
                        ui.horizontal(|ui| {
                            ui.add_space(self.revamp_indent(ui, depth));
                            self.catalog_folder_header(ui, id, stats.count);
                        });
                    });
                    self.catalog.revamp.row_subtree = None;
                }
            }
            Row::Branch(Location::Folder(None), _, stats) => {
                let look = self.catalog.revamp.look.clone();
                let (r, _) = self.revamp_group_row_reserving(
                    ui,
                    ui.id().with("unfiled"),
                    self.revamp_scope() == Scope::Group(Location::Folder(None))
                        && self.catalog.revamp.three[FOLDER_TAB],
                    (!self.revamp_searching()).then_some(self.catalog.revamp.folder_unfiled_open),
                    icons::Icon::Notes,
                    "미분류 메모",
                    (look.view.counts && stats.count > 0).then(|| stats.count.to_string()),
                    &look.group,
                    26.,
                );
                // Classification suggestions for the unfiled memos (M5-3).
                if self.revamp_suggest_icon(ui, r.rect) {
                    self.revamp_open_suggestions();
                }
                if r.clicked() {
                    if !self.revamp_searching()
                        && (!self.catalog.revamp.three[FOLDER_TAB]
                            || r.interact_pointer_pos()
                                .is_some_and(|p| p.x < r.rect.left() + 24.))
                    {
                        self.catalog.revamp.folder_unfiled_open =
                            !self.catalog.revamp.folder_unfiled_open;
                    }
                    self.catalog.folder_selected = None;
                    self.catalog.revamp.smart[FOLDER_TAB] = None;
                    self.catalog.revamp.mine[FOLDER_TAB] = None;
                }
                self.catalog_folder_drop(ui, &r, None);
            }
            Row::Group(key, depth, count) => {
                let (title, icon) = match key {
                    GroupKey::Status(node, Bucket::Completed) => (
                        if node.unfiled() {
                            "완료 (분류 없음)"
                        } else {
                            "완료"
                        },
                        icons::Icon::Check,
                    ),
                    GroupKey::Status(node, Bucket::Wiki) => (
                        if node.unfiled() {
                            "위키 (분류 없음)"
                        } else {
                            "위키"
                        },
                        icons::Icon::Book,
                    ),
                    GroupKey::Date(_, age) => (age.title(), icons::Icon::Calendar),
                    _ => return,
                };
                let look = self.catalog.revamp.look.clone();
                let nav = self.catalog.nav.views[tab].sanitized();
                let searching = self.revamp_searching();
                let open = if searching {
                    !self.catalog.revamp.options[tab]
                        .search_closed
                        .contains(&key)
                } else {
                    self.catalog.revamp.options[tab].open(key, &nav)
                };
                let clicked = ui
                    .horizontal(|ui| {
                        ui.add_space(self.revamp_indent(ui, depth));
                        let (r, _) = self.revamp_group_row(
                            ui,
                            ui.id().with(key),
                            false,
                            Some(open),
                            icon,
                            title,
                            (look.view.counts && count > 0).then(|| count.to_string()),
                            &look.group,
                        );
                        r.clicked()
                    })
                    .inner;
                if clicked {
                    let opts = &mut self.catalog.revamp.options[tab];
                    if searching {
                        if open {
                            opts.search_closed.insert(key);
                        } else {
                            opts.search_closed.remove(&key);
                        }
                    } else {
                        opts.toggle(key, &nav);
                    }
                }
            }
            Row::Memo(id, depth, pinned) => {
                self.catalog.revamp.row_origin = origin;
                let rect = ui
                    .push_id(("memo", id), |ui| {
                        ui.horizontal(|ui| {
                            ui.add_space(self.revamp_indent(ui, depth));
                            if pinned {
                                self.revamp_pin_mark(ui);
                            }
                            self.catalog_folder_note(ui, id);
                        })
                        .response
                        .rect
                    })
                    .inner;
                self.catalog.revamp.row_origin = false;
                if let Some(scope) = self.revamp_row_arrange(id, own) {
                    self.revamp_arrange_drop(ui, rect, scope, id);
                }
            }
            Row::Empty(depth, why) => {
                ui.horizontal(|ui| {
                    ui.add_space(self.revamp_indent(ui, depth));
                    ui.label(
                        RichText::new(match why {
                            Empty::Inbox => "분류할 메모가 없어요",
                            Empty::NoMatch => "조건에 맞는 메모가 없어요",
                            Empty::Nothing => "메모가 없어요",
                            Empty::Invalid => "대상 없음 — 스마트 폴더의 조건을 고쳐야 해요",
                        })
                        .color(ui::t(ui).muted),
                    );
                });
            }
            Row::RootDrop => {
                let r = ui.add_sized(
                    [ui.available_width(), height],
                    egui::Label::new("여기로 끌면 최상위 폴더가 돼요").sense(Sense::hover()),
                );
                self.catalog_folder_drop(ui, &r, None);
            }
            Row::Section(section, count) => self.revamp_section_row(ui, section, count),
            Row::Shortcut(section, key) => self.revamp_shortcut_row(ui, section, key),
            Row::Smart(kind, count) => self.revamp_smart_row(ui, kind, count),
            Row::Status(status, count) => self.revamp_status_row(ui, status, count),
            Row::Mine(id, count) => self.revamp_mine_row(ui, id, count),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 20).unwrap()
    }

    fn app(count: usize) -> App {
        let mut app = App::sample(today());
        app.data.notes = (0..count)
            .map(|id| {
                let mut note = Note::new(&format!("note {id}"), Some(today()), id);
                note.created = today().and_hms_opt(12, 0, 0).unwrap();
                note
            })
            .collect::<Vec<_>>()
            .into();
        app.catalog.tab = FOLDER_TAB;
        app
    }

    fn inbox() -> Location {
        Location::Folder(None)
    }

    fn ids(app: &mut App, node: Location, state: Bucket) -> Vec<usize> {
        app.revamp_projection(today())
            .0
            .groups
            .get(&node)
            .map(|group| group.ids(state).to_vec())
            .unwrap_or_default()
    }

    fn nav(app: &mut App, tab: usize) -> &mut NavPrefs {
        &mut app.catalog.nav.views[tab]
    }

    #[test]
    fn c01_c04_completion_and_wiki_move_between_exclusive_groups() {
        let mut app = app(2);
        assert_eq!(ids(&mut app, inbox(), Bucket::Active), [0, 1]);
        app.done_at(0, None, true);
        assert_eq!(ids(&mut app, inbox(), Bucket::Active), [1]);
        assert_eq!(ids(&mut app, inbox(), Bucket::Completed), [0]);
        let (_, projection) = app.revamp_projection(today());
        assert!(!projection.order.contains(&0));
        app.catalog.selected = Some(0);
        app.catalog.selected_day = Some(today());
        app.catalog.selection.active = true;
        app.catalog.selection.items.insert(0);
        app.catalog.dragging = Some((FolderDrag::Notes(vec![0]), egui::Pos2::ZERO));
        app.revamp_retain_visible(&projection);
        assert!(app.catalog.selected.is_none());
        assert!(app.catalog.selected_day.is_none());
        assert!(app.catalog.selection.items.is_empty());
        assert!(app.catalog.dragging.is_none());

        app.done_at(0, None, false);
        assert_eq!(ids(&mut app, inbox(), Bucket::Active), [0, 1]);
        app.data.notes[0].wiki = true;
        assert_eq!(ids(&mut app, inbox(), Bucket::Wiki), [0]);
        app.done_at(0, None, true);
        assert!(ids(&mut app, inbox(), Bucket::Completed).is_empty());
        app.data.notes[0].project = Some(0);
        let index = app.revamp_projection(today()).0;
        assert!(!index.project_counts.contains_key(&0));
        app.unwiki_note(0);
        assert_eq!(ids(&mut app, inbox(), Bucket::Completed), [0]);
        app.done_at(0, None, false);
        assert_eq!(ids(&mut app, inbox(), Bucket::Active), [0, 1]);
    }

    #[test]
    fn c05_c06_independent_namespaces_and_hidden_projection() {
        let mut app = app(3);
        let f = app.catalog.create_folder();
        app.catalog.rename = None;
        app.catalog.project_folders.push(ProjectFolder {
            project: 0,
            parent: None,
            title: "project folder".into(),
        });
        app.data.notes[0].project = Some(0);
        app.catalog.assign_notes(&[1, 2], Some(f));
        app.data.notes[2].project = Some(0);
        app.data.notes[2].wiki = true;
        app.data.notes[2].folder = Some(f);
        app.catalog.project_assignments.insert(2, 0);
        let p_inbox = Location::Project(ProjectBranch::Unfiled);
        assert_eq!(ids(&mut app, inbox(), Bucket::Active), [0]);
        assert_eq!(ids(&mut app, p_inbox, Bucket::Active), [1]);
        assert_eq!(ids(&mut app, Location::Folder(Some(f)), Bucket::Wiki), [2]);
        assert_eq!(
            ids(
                &mut app,
                Location::Project(ProjectBranch::Folder(0)),
                Bucket::Wiki
            ),
            [2]
        );
        let before = app.snapshot(&std::env::temp_dir());
        let index = app.revamp_projection(today()).0;
        let expanded = HashSet::new();
        let hidden = Projection::build(
            &app,
            &index,
            &NavPrefs::default(),
            &Options::default(),
            &HostView {
                tab: FOLDER_TAB,
                scope: Scope::Group(inbox()),
                expanded: &expanded,
                unfiled_open: true,
                query: "",
                three: false,
                dragging_folder: false,
                keep: None,
                fresh: &BTreeSet::new(),
                open: &[],
                ranks: None,
                mine: &[],
                sorts: None,
                found: None,
            },
            &BTreeSet::from([f]),
            today(),
        );
        assert_eq!(hidden.order, [0]);
        assert_eq!(app.data.notes[2].folder, Some(f));
        assert!(before == app.snapshot(&std::env::temp_dir()));

        app.catalog_batch_action(vec![1], BatchAction::Folder(None));
        assert_eq!(ids(&mut app, inbox(), Bucket::Active), [0, 1]);
        assert_eq!(ids(&mut app, p_inbox, Bucket::Active), [1]);
    }

    #[test]
    fn c07_partial_completion_uses_whole_note_state() {
        let mut app = app(1);
        app.data.notes[0].duration = 3;
        let first = today();
        let now = first.and_hms_opt(13, 0, 0).unwrap();
        app.complete_span(0, first, true, false, now);
        assert!(app.data.notes[0].done_on(Some(first)));
        assert_eq!(ids(&mut app, inbox(), Bucket::Active), [0]);
        app.complete_span(0, first, true, true, now);
        assert_eq!(ids(&mut app, inbox(), Bucket::Completed), [0]);
        app.complete_span(0, first, false, false, now);
        assert_eq!(ids(&mut app, inbox(), Bucket::Active), [0]);
    }

    #[test]
    fn c08_trash_restore_and_purge_keep_exclusive_classification() {
        let mut app = app(3);
        app.data.notes[1].done = true;
        app.data.notes[2].wiki = true;
        for (id, state) in [Bucket::Active, Bucket::Completed, Bucket::Wiki]
            .into_iter()
            .enumerate()
        {
            app.trash_note(id);
            assert!(ids(&mut app, inbox(), state).is_empty());
            app.restore_note(id);
            assert_eq!(ids(&mut app, inbox(), state), [id]);
            app.trash_note(id);
            app.purge_note(id);
            assert!(ids(&mut app, inbox(), state).is_empty());
        }
    }

    #[test]
    fn c09_invalid_references_and_cycles_are_read_only_fallbacks() {
        let mut app = app(6);
        let a = app.catalog.create_folder();
        let b = app.catalog.create_folder();
        app.catalog.rename = None;
        app.catalog.folders[a].parent = Some(b);
        app.catalog.folders[b].parent = Some(a);
        app.catalog.assignments.extend([(0, a), (1, b), (2, 200)]);
        app.data.notes[2].project = Some(200);
        app.data.notes[3].project = Some(0);
        app.extra.hidden_projects.insert(0);
        app.data.notes[4].project = Some(1);
        app.catalog.project_assignments.insert(4, 300);
        app.data.notes[5].purged = true; // even if deleted is false
        let snapshot = app.snapshot(&std::env::temp_dir());
        let (index, projection) = app.revamp_projection(today());
        assert_eq!(projection.order.len(), 4);
        assert!(projection.order.iter().all(|id| [0, 1, 2, 4].contains(id)));
        assert_eq!(index.groups[&inbox()].active, [2, 4]);
        assert_eq!(
            index.groups[&Location::Project(ProjectBranch::Unfiled)].active,
            [0, 1, 2]
        );
        assert_eq!(
            index.groups[&Location::Project(ProjectBranch::Project(1))].active,
            [4]
        );
        assert!(index.invalid_references >= 3);
        assert!(snapshot == app.snapshot(&std::env::temp_dir()));
        assert_eq!(app.catalog.folders[a].parent, Some(b));
        app.extra.deleted_projects.insert(1);
        assert!(!app.revamp_projection(today()).1.order.contains(&4));
    }

    #[test]
    fn c10_date_boundaries_sort_and_midnight_refresh() {
        let mut app = app(7);
        for (id, days) in [0, 1, 7, 8, 30, 31, -1].into_iter().enumerate() {
            app.data.notes[id].created -= chrono::Duration::days(days);
        }
        nav(&mut app, FOLDER_TAB).dates = true;
        let (index, first) = app.revamp_projection(today());
        let groups = |projection: &Projection| {
            projection
                .rows
                .iter()
                .filter_map(|row| {
                    if let Row::Group(GroupKey::Date(_, age), _, count) = *row {
                        Some((age, count))
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            groups(&first),
            [
                (Age::Today, 1),
                (Age::Week, 2),
                (Age::Month, 2),
                (Age::Older, 1),
                (Age::Future, 1)
            ]
        );
        assert_eq!(first.order, [0, 1, 2, 3, 4, 5, 6]);
        let (same_index, next) = app.revamp_projection(today().succ_opt().unwrap());
        assert!(Rc::ptr_eq(&index, &same_index));
        assert!(!Rc::ptr_eq(&first, &next));
        assert_eq!(
            groups(&next),
            [
                (Age::Today, 1),
                (Age::Week, 2),
                (Age::Month, 2),
                (Age::Older, 2)
            ]
        );
        assert_eq!(next.order.len(), 7);
        let options = nav(&mut app, FOLDER_TAB);
        options.dates = false;
        options.sort = 1;
        assert_eq!(
            app.revamp_projection(today()).1.order,
            [5, 4, 3, 2, 1, 0, 6]
        );
        nav(&mut app, FOLDER_TAB).sort = 0;
        assert_eq!(
            app.revamp_projection(today()).1.order,
            [6, 0, 1, 2, 3, 4, 5]
        );
    }

    #[test]
    fn mixed_twenty_thousand_notes_and_preview_cache() {
        let mut app = app(20_000);
        for id in 0..1000 {
            app.catalog.folders.push(Folder {
                title: id.to_string(),
                parent: (id % 20 != 0).then(|| id - 1),
                open: true,
                deleted: false,
            });
        }
        app.data.projects = (0..200).map(|id| id.to_string()).collect();
        for (id, note) in app.data.notes.iter_mut().enumerate() {
            note.project = (id % 3 != 0).then_some(id % 200);
            note.wiki = id % 7 == 0;
            note.done = id % 5 == 0;
            note.deleted = id % 13 == 0;
            note.purged = id % 17 == 0;
            if id < 10000 {
                app.catalog.assignments.insert(id, id % 1000);
            }
        }
        app.expand_benchmark_projects();
        let (index, first) = app.revamp_projection(today());
        for tab in [FOLDER_TAB, PROJECT_TAB] {
            app.catalog.tab = tab;
            let active = app.revamp_projection(today()).1;
            assert!(active
                .order
                .iter()
                .all(|&id| super::index::bucket(&app.data.notes[id]) == Some(Bucket::Active)));
            nav(&mut app, tab).completed = true;
            nav(&mut app, tab).wiki = true;
            let all = app.revamp_projection(today()).1;
            let expected = app
                .data
                .notes
                .iter()
                .filter(|n| !n.deleted && !n.purged)
                .count();
            assert_eq!(all.order.len(), expected);
            assert_eq!(
                all.order.iter().copied().collect::<HashSet<_>>().len(),
                expected
            );
        }
        app.catalog.tab = FOLDER_TAB;
        app.data.notes[1].title.push('!');
        let (same_index, _) = app.revamp_projection(today());
        assert!(Rc::ptr_eq(&index, &same_index));
        app.catalog.nav.views[FOLDER_TAB] = NavPrefs::default();
        assert_eq!(app.revamp_projection(today()).1.order, first.order);
        app.data.notes[1].done = true;
        let (updated, projection) = app.revamp_projection(today());
        assert!(!Rc::ptr_eq(&index, &updated));
        assert!(!projection.order.contains(&1));
    }

    #[test]
    fn smart_groups_and_filters_follow_star_and_schedule_changes() {
        let mut app = app(3);
        app.catalog.revamp.three[FOLDER_TAB] = true;
        app.catalog.revamp.smart[FOLDER_TAB] = Some(Smart::Starred);
        assert!(app.revamp_projection(today()).1.order.is_empty());
        app.data.notes[1].starred = true;
        assert_eq!(app.revamp_projection(today()).1.order, [1], "starred now");
        app.catalog.revamp.smart[FOLDER_TAB] = Some(Smart::Overdue);
        assert!(app.revamp_projection(today()).1.order.is_empty());
        app.data.notes[2].date = Some(today() - chrono::Duration::days(1));
        assert_eq!(app.revamp_projection(today()).1.order, [2], "late now");
        app.catalog.revamp.smart[FOLDER_TAB] = None;
        app.catalog.nav.views[FOLDER_TAB].schedule = 2;
        assert!(app.revamp_projection(today()).1.order.is_empty());
        app.data.notes[0].date = None;
        assert_eq!(
            app.revamp_projection(today()).1.order,
            [0],
            "unscheduled now"
        );
    }

    #[test]
    fn a_search_with_the_preview_open_reuses_the_projection() {
        let mut app = app(40);
        app.catalog.revamp.query[FOLDER_TAB] = "note 1".into();
        let (_, first) = app.revamp_projection(today());
        assert_eq!(first.order.len(), 11, "note 1 and note 10..19");
        // The preview's editor borrows memos for writing every frame.
        let revision = app.data.notes.revision();
        let _ = &mut app.data.notes[3];
        assert_ne!(app.data.notes.revision(), revision);
        let (_, again) = app.revamp_projection(today());
        assert!(
            Rc::ptr_eq(&first, &again),
            "not rebuilt for an unchanged title"
        );
        app.data.notes[3].title = "note 1 renamed".into();
        let (_, changed) = app.revamp_projection(today());
        assert!(
            changed.order.contains(&3),
            "a changed title is searched again"
        );
    }

    #[test]
    fn idle_frames_reuse_the_projection_and_the_index() {
        let mut app = app(40);
        for id in 0..40 {
            app.data.notes[id].project = (id % 2 == 0).then_some(0);
        }
        app.catalog.selected = Some(1);
        let ctx = egui::Context::default();
        for tab in [FOLDER_TAB, PROJECT_TAB] {
            app.catalog.tab = tab;
            let mut seen = None;
            for frame in 0..8 {
                let pos = egui::pos2(300. + frame as f32, 300.);
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            Vec2::new(1200., 800.),
                        )),
                        events: vec![egui::Event::PointerMoved(pos)],
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| app.catalog_ui(ui));
                    },
                );
                let current = app
                    .catalog
                    .revamp
                    .projection
                    .as_ref()
                    .map(|(_, p)| p.clone());
                if frame >= 3 {
                    assert!(
                        Rc::ptr_eq(seen.as_ref().unwrap(), current.as_ref().unwrap()),
                        "tab {tab}: rebuilt on idle frame {frame}"
                    );
                }
                seen = current;
            }
        }
    }

    #[test]
    fn status_header_is_interactive_without_becoming_a_drop_target() {
        let mut app = app(3);
        app.data.notes[1].done = true;
        app.data.notes[2].wiki = true;
        let ctx = egui::Context::default();
        let draw = |app: &mut App, events| {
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
        for tab in [FOLDER_TAB, PROJECT_TAB] {
            app.catalog.tab = tab;
            draw(&mut app, vec![]);
            let out = draw(&mut app, vec![]);
            assert_eq!(app.catalog.selection_order, [0]);
            let pos = out
                .shapes
                .iter()
                .find_map(|shape| {
                    if let egui::Shape::Text(text) = &shape.shape {
                        if text.galley.job.text == "완료 (분류 없음)" {
                            return Some(text.pos + text.galley.size() / 2.);
                        }
                    }
                    None
                })
                .expect("completed section is visible");
            assert!(!app
                .catalog
                .drag_targets
                .iter()
                .any(|(rect, _)| rect.contains(pos)));
            assert!(!app
                .catalog
                .batch_targets
                .iter()
                .any(|(rect, _)| rect.contains(pos)));
            draw(
                &mut app,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: Default::default(),
                    },
                ],
            );
            draw(
                &mut app,
                vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Default::default(),
                }],
            );
            draw(&mut app, vec![]);
            assert_eq!(app.catalog.selection_order, [0, 1]);
            assert!(app.data.notes[1].done);
            assert!(app.data.notes[2].wiki);
        }
    }

    fn view_frame(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(1200., 800.),
            )),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| app.catalog_ui(ui));
        });
    }

    /// Another memo is picked: the list stays as it was worked out.
    #[test]
    fn picking_a_memo_does_not_work_the_list_out_anew() {
        for tab in [FOLDER_TAB, PROJECT_TAB] {
            let mut app = app(9);
            app.catalog.tab = tab;
            app.catalog.project_expanded.insert(ProjectBranch::Unfiled);
            app.catalog.selected = Some(1);
            let ctx = egui::Context::default();
            for _ in 0..3 {
                view_frame(&mut app, &ctx, vec![]);
            }
            let before = app.bench_counters();
            for id in [2, 5, 1] {
                app.catalog.selected = Some(id);
                view_frame(&mut app, &ctx, vec![]);
                assert_eq!(app.catalog.nav.views[tab].last_memo, Some(id));
            }
            assert_eq!(app.bench_counters(), before, "{tab}");
        }
    }

    #[test]
    fn the_open_memo_stays_while_only_the_search_or_a_filter_leaves_it_out() {
        for tab in [FOLDER_TAB, PROJECT_TAB] {
            for three in [false, true] {
                let mut app = app(3);
                app.catalog.tab = tab;
                app.catalog.project_expanded.insert(ProjectBranch::Unfiled);
                app.catalog.nav.views[tab].body_search = true;
                app.catalog.nav.views[tab].layout = u8::from(three);
                app.catalog.revamp.query[tab] = "오타".into();
                app.data.notes[1].body = "오타 하나".into();
                app.data.notes[2].body = "오타 둘".into();
                app.catalog.selected = Some(1);
                let ctx = egui::Context::default();
                view_frame(&mut app, &ctx, vec![]);
                assert_eq!(app.catalog.selected, Some(1));
                app.data.notes[1].body = "고친 말".into();
                view_frame(&mut app, &ctx, vec![]);
                view_frame(&mut app, &ctx, vec![]);
                assert!(!app.catalog.revamp.shown_order().contains(&1));
                assert_eq!(app.catalog.selected, Some(1), "{tab} {three}");
                app.catalog.revamp.query[tab].clear();
                app.catalog.nav.views[tab].starred = true;
                view_frame(&mut app, &ctx, vec![]);
                assert_eq!(app.catalog.selected, Some(1), "a filter");
                // Gone for another reason: closed as before.
                app.trash_note(1);
                view_frame(&mut app, &ctx, vec![]);
                assert_eq!(app.catalog.selected, None);
            }
        }
    }

    /// What is kept from frame to frame says the same as what is worked out
    /// from nothing, whatever changed in between.
    #[test]
    fn kept_lists_cards_and_numbers_are_never_out_of_date() {
        let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
        let mut rnd = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 20) as usize % n
        };
        let words = ["", "회의", "알파", "MAIL", "ㅎㅇ", "🙂", "메모 7"];
        for round in 0..40 {
            let mut app = app(30);
            app.data.projects = vec!["알파".into(), "Beta".into(), "".into()];
            for id in 0..30 {
                app.data.notes[id].project = [None, Some(id % 3)][id % 2];
            }
            let tab = [FOLDER_TAB, PROJECT_TAB][round % 2];
            app.catalog.tab = tab;
            app.catalog.project_expanded = [
                ProjectBranch::Unfiled,
                ProjectBranch::Project(0),
                ProjectBranch::Project(1),
            ]
            .into();
            for step in 0..120 {
                let id = rnd(app.data.notes.len());
                let what = rnd(20);
                match what {
                    0 => app.data.notes[id].title = words[rnd(7)].into(),
                    1 | 2 => app.data.notes[id].body = words[rnd(7)].into(),
                    3 => app.data.notes[id].starred ^= true,
                    4 => app.data.notes[id].done ^= true,
                    5 => {
                        let days = chrono::Duration::days(rnd(9) as i64 - 4);
                        app.data.notes[id].date = [None, Some(today() + days)][rnd(2)];
                    }
                    6 => app.data.notes[id].wiki ^= true,
                    7 => app.trash_note(id),
                    8 => app.data.notes[id].locked ^= true,
                    9 => app.catalog.revamp.query[tab] = words[rnd(7)].into(),
                    10 => app.catalog.nav.views[tab].body_search ^= true,
                    11 => app.catalog.nav.views[tab].status = rnd(4) as u8,
                    12 => app.catalog.nav.views[tab].schedule = rnd(4) as u8,
                    13 => app.catalog.nav.views[tab].sort = rnd(4) as u8,
                    14 => app.assign_project(id, [None, Some(1)][rnd(2)]),
                    15 => {
                        let note = Note::new(words[rnd(7)], Some(today()), id);
                        app.data.notes.push(note);
                    }
                    16 => {
                        for n in app.data.notes.iter_mut().skip(rnd(20)) {
                            n.body = "회의".into();
                        }
                    }
                    17 => app.catalog.nav.views[tab].group_sort = rnd(4) as u8,
                    18 => {
                        app.extra.hidden_projects =
                            [HashSet::new(), HashSet::from([1])][rnd(2)].clone();
                    }
                    _ => app.catalog_history(rnd(2) == 0),
                }
                let kept = app.revamp_projection(today()).1;
                let (cards, numbers) = (app.revamp_card_grid(today()), app.revamp_summary(today()));
                if step % 3 > 0 {
                    continue;
                }
                let state = &mut app.catalog.revamp;
                (state.projection, state.titles, state.schedules) = (None, None, None);
                (state.ranks, state.cards, state.summary) = (None, None, None);
                state.found = Found::default();
                state.index.forget();
                let new = app.revamp_projection(today()).1;
                assert_eq!(kept.order, new.order, "{round} {step} {what}");
                assert_eq!(kept.rows.len(), new.rows.len(), "{round} {step} {what}");
                assert_eq!(cards, app.revamp_card_grid(today()), "{step} {what}");
                assert_eq!(numbers, app.revamp_summary(today()), "{step} {what}");
            }
        }
    }

    #[test]
    fn a_body_search_is_worked_out_again_only_when_what_it_found_changes() {
        for layout in [0, super::super::nav::LAYOUT_CARDS] {
            let mut app = app(40);
            for id in 0..40 {
                app.data.notes[id].project = Some(id % 2);
            }
            app.data.projects = vec!["알파".into(), "베타".into()];
            app.catalog.tab = PROJECT_TAB;
            app.catalog.nav.views[PROJECT_TAB].layout = layout;
            app.catalog.nav.views[PROJECT_TAB].body_search = true;
            app.catalog.revamp.query[PROJECT_TAB] = "찾는말".into();
            app.data.notes[3].body = "여기 찾는말".into();
            app.catalog.selected = Some(3);
            let ctx = egui::Context::default();
            for _ in 0..3 {
                view_frame(&mut app, &ctx, vec![]);
            }
            let seen = |app: &App| {
                let v = &app.catalog.revamp;
                let cards = v.cards.as_ref().map(|(_, g)| Rc::as_ptr(g) as usize);
                (v.projection_builds, cards)
            };
            let before = seen(&app);
            for k in 0..5 {
                app.data.notes[3].body = format!("여기 찾는말 {k}");
                view_frame(&mut app, &ctx, vec![]);
            }
            assert_eq!(seen(&app), before, "layout {layout}: typing elsewhere");
            app.data.notes[5].body = "찾는말 또".into();
            let (_, p) = app.revamp_view_projection(Local::now().date_naive());
            assert!(p.order.contains(&5), "layout {layout}: found now");
        }
    }
}
