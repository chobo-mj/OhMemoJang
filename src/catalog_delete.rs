//! Deleting something that holds memos: a folder, a project or a folder of
//! it, a wiki folder, a wiki tab. One question for all of them, asked only
//! when there is something inside, and each can be taken back.
use super::batch::Edit;
use super::projects::ProjectLocation;
use super::*;
use crate::ui;

/// What can be deleted with memos in it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Holder {
    /// A folder of the folder view.
    Folder(usize),
    Project(usize),
    ProjectFolder(usize),
    WikiFolder(usize),
    WikiTab(usize),
}

impl Holder {
    pub(crate) fn in_project(branch: ProjectBranch) -> Option<Self> {
        match branch {
            ProjectBranch::Project(p) => Some(Self::Project(p)),
            ProjectBranch::Folder(f) => Some(Self::ProjectFolder(f)),
            ProjectBranch::Unfiled => None,
        }
    }
    #[cfg(feature = "catalog-revamp")]
    pub(super) fn of(group: super::index::Location) -> Option<Self> {
        match group {
            super::index::Location::Folder(f) => f.map(Self::Folder),
            super::index::Location::Project(branch) => Self::in_project(branch),
        }
    }
}

/// The question that is open.
pub(crate) struct Asked {
    holder: Holder,
    focused: bool,
}

/// What is inside.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Held {
    /// Memos, also those of the folders in it.
    memos: usize,
    /// Memos that lose their place when only the holder goes.
    direct: usize,
    folders: usize,
}

/// A deleted project, or one of its folders, to take it back.
pub(super) struct Deletion {
    project: usize,
    /// None: all of the project.
    folder: Option<usize>,
    with_notes: bool,
    /// Memos and where they were, also in a folder deleted before.
    memos: Vec<(usize, ProjectLocation)>,
    trashed: Vec<usize>,
    /// Folders that go with it, and those that only move up.
    branch: Vec<usize>,
    lifted: Vec<usize>,
    /// The project was hidden, and what was filtered by it.
    hidden: bool,
    filtered: [bool; 3],
}

/// `root` and everything below it: `parents` has the parent of every item
/// that is still there.
fn below(root: usize, parents: &[(usize, Option<usize>)]) -> Vec<usize> {
    let mut children: HashMap<usize, Vec<usize>> = HashMap::new();
    for &(id, parent) in parents {
        if let Some(parent) = parent {
            children.entry(parent).or_default().push(id);
        }
    }
    let (mut out, mut at) = (vec![root], 0);
    while let Some(id) = out.get(at) {
        for child in children.remove(id).unwrap_or_default() {
            if !out.contains(&child) {
                out.push(child);
            }
        }
        at += 1;
    }
    out
}

impl App {
    /// Its name; none if it is not there (any more).
    fn holder_name(&self, holder: Holder) -> Option<String> {
        let folders = &self.catalog.folders;
        match holder {
            Holder::Folder(f) => folders.get(f).filter(|x| !x.deleted).map(|x| &x.title),
            Holder::Project(p) => {
                let there = !self.extra.deleted_projects.contains(&p);
                self.data.projects.get(p).filter(|_| there)
            }
            Holder::ProjectFolder(f) => {
                let folder = self.catalog.project_folders.get(f);
                folder.filter(|x| !x.deleted).map(|x| &x.title)
            }
            Holder::WikiFolder(f) => self.extra.folders.get(f).map(|x| &x.title),
            Holder::WikiTab(t) => {
                let there = !self.extra.deleted_wiki_tabs.contains(&t);
                self.extra.wiki_tabs.get(t).filter(|_| there)
            }
        }
        .cloned()
    }

    fn project_folder_branch(&self, f: usize) -> Vec<usize> {
        let all = self.catalog.project_folders.iter().enumerate();
        let there: Vec<_> = all
            .filter(|(_, x)| !x.deleted)
            .map(|(id, x)| (id, x.parent))
            .collect();
        below(f, &there)
    }

    fn held(&self, holder: Holder) -> Held {
        let notes = &self.data.notes;
        let live = |i: usize| notes.get(i).is_some_and(|n| !n.deleted && !n.purged);
        let count = |places: &BTreeMap<usize, usize>, inside: &[usize]| {
            let memos = places
                .iter()
                .filter(|(&i, f)| live(i) && inside.contains(f));
            memos.count()
        };
        match holder {
            Holder::Folder(f) => {
                let folders = self.catalog.folders.iter().enumerate();
                let there: Vec<_> = folders
                    .filter(|(_, x)| !x.deleted)
                    .map(|(id, x)| (id, x.parent))
                    .collect();
                let branch = below(f, &there);
                Held {
                    memos: count(&self.catalog.assignments, &branch),
                    direct: count(&self.catalog.assignments, &[f]),
                    folders: branch.len() - 1,
                }
            }
            Holder::Project(p) => {
                let folders = self.catalog.project_folders.iter();
                let memos = (0..notes.len()).filter(|&i| live(i) && notes[i].project == Some(p));
                let memos = memos.count();
                Held {
                    memos,
                    direct: memos,
                    folders: folders.filter(|x| x.project == p && !x.deleted).count(),
                }
            }
            Holder::ProjectFolder(f) => {
                let branch = self.project_folder_branch(f);
                let place = |i: usize| self.project_note_location(i).folder;
                let memos = |inside: &[usize]| {
                    let all = (0..notes.len()).filter(|&i| live(i));
                    all.filter(|&i| place(i).is_some_and(|f| inside.contains(&f)))
                        .count()
                };
                Held {
                    memos: memos(&branch),
                    direct: memos(&[f]),
                    folders: branch.len() - 1,
                }
            }
            Holder::WikiFolder(f) => {
                let branch = self.wiki_folder_branch(f);
                let memos = |inside: &[usize]| {
                    let all = (0..notes.len()).filter(|&i| live(i));
                    all.filter(|&i| notes[i].folder.is_some_and(|f| inside.contains(&f)))
                        .count()
                };
                Held {
                    memos: memos(&branch),
                    direct: memos(&[f]),
                    folders: branch.len() - 1,
                }
            }
            Holder::WikiTab(t) => {
                let memos = (0..notes.len()).filter(|&i| live(i) && self.wiki_tab_of(i) == Some(t));
                let memos = memos.count();
                Held {
                    memos,
                    direct: memos,
                    folders: self.extra.folders.iter().filter(|x| x.tab == t).count(),
                }
            }
        }
    }

    fn wiki_folder_branch(&self, f: usize) -> Vec<usize> {
        let folders = self.extra.folders.iter().enumerate();
        let there: Vec<_> = folders.map(|(id, x)| (id, x.parent)).collect();
        below(f, &there)
    }

    /// Where the memos of a holder are when only it is deleted.
    fn left_in(&self, holder: Holder) -> String {
        let named = |name: Option<&String>| name.map(|n| format!("‘{}’", shorten(n, 14)));
        let above = match holder {
            Holder::Folder(_) | Holder::Project(_) | Holder::WikiTab(_) => None,
            Holder::ProjectFolder(f) => {
                let all = &self.catalog.project_folders;
                named(match all[f].parent {
                    Some(p) => all.get(p).map(|x| &x.title),
                    None => self.data.projects.get(all[f].project),
                })
            }
            Holder::WikiFolder(f) => {
                let all = &self.extra.folders;
                named(match all[f].parent {
                    Some(p) => all.get(p).map(|x| &x.title),
                    None => self.extra.wiki_tabs.get(all[f].tab),
                })
            }
        };
        above.unwrap_or_else(|| "미분류".into())
    }

    /// 삭제 of a menu, or the Delete key. An empty one goes at once.
    pub(crate) fn ask_delete(&mut self, holder: Holder) {
        if self.holder_name(holder).is_none() {
            return;
        }
        let held = self.held(holder);
        if held.memos == 0 && held.folders == 0 {
            self.delete_holder(holder, false);
        } else {
            self.extra.deleting = Some(Asked {
                holder,
                focused: false,
            });
        }
    }

    pub(crate) fn delete_question(&mut self, ctx: &egui::Context) {
        let Some(mut asked) = self.extra.deleting.take() else {
            return;
        };
        let holder = asked.holder;
        let Some(name) = self.holder_name(holder) else {
            return;
        };
        let held = self.held(holder);
        let (title, what, below) = match holder {
            Holder::Project(_) => ("프로젝트 삭제", "프로젝트만", "폴더"),
            Holder::WikiTab(_) => ("위키 탭 삭제", "", "폴더"),
            _ => ("폴더 삭제", "폴더만", "하위 폴더"),
        };
        // The memos of a tab go with it, as ever; and nothing in a project
        // is left to be asked about when it has no memos.
        let choice = match holder {
            Holder::WikiTab(_) => false,
            Holder::Project(_) => held.memos > 0,
            _ => true,
        };
        let all = match (choice, held.memos) {
            (_, 1..) => "메모도 휴지통으로",
            (true, 0) => "하위 폴더도 삭제",
            (false, 0) => "삭제",
        };
        let mut inside = Vec::new();
        if held.memos > 0 {
            inside.push(format!("메모 {}개", held.memos));
        }
        if held.folders > 0 {
            inside.push(format!("{below} {}개", held.folders));
        }
        let left = if held.direct > 0 {
            format!("{what} 삭제하면 메모는 {}에 남아요", self.left_in(holder))
        } else {
            format!("{what} 삭제하면 하위 폴더는 위로 올라가요")
        };
        let mut open = true;
        // Whether the memos go too.
        let mut answer = None;
        let mut cancelled = false;
        ui::dialog(
            ctx,
            "delete_holder",
            title,
            [440., 164.],
            true,
            &mut open,
            |ui| {
                ui.add_space(2.);
                ui.add(egui::Label::new(RichText::new(format!("‘{name}’")).strong()).truncate());
                ui.add_space(2.);
                ui.label(RichText::new(inside.join(" · ")).color(ui::t(ui).muted));
                if choice {
                    ui::hint(ui, left);
                }
                ui.add_space(10.);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let red = ui::red(ui);
                    let text = RichText::new(all).color(red).strong();
                    let fill = red.gamma_multiply(0.13);
                    if ui.add(egui::Button::new(text).fill(fill)).clicked() {
                        answer = Some(true);
                    }
                    if choice && ui.button(format!("{what} 삭제")).clicked() {
                        answer = Some(false);
                    }
                    let cancel = ui.button("취소");
                    // Enter keeps everything.
                    if !std::mem::replace(&mut asked.focused, true) {
                        cancel.request_focus();
                    }
                    let escape = egui::Key::Escape;
                    cancelled = cancel.clicked()
                        || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, escape));
                });
            },
        );
        match answer {
            Some(with_notes) => self.delete_holder(holder, with_notes),
            None if open && !cancelled => self.extra.deleting = Some(asked),
            None => {}
        }
    }

    /// Deletes it; its memos go to the trash as well, or stay.
    pub(crate) fn delete_holder(&mut self, holder: Holder, with_notes: bool) {
        match holder {
            #[cfg(feature = "catalog-revamp")]
            Holder::Folder(f) => self.revamp_delete_folder(f, with_notes),
            #[cfg(not(feature = "catalog-revamp"))]
            Holder::Folder(f) if with_notes => self.trash_catalog_folder_with_notes(f),
            #[cfg(not(feature = "catalog-revamp"))]
            Holder::Folder(f) => {
                self.catalog.remove_folder(f);
                self.toast = "폴더를 삭제했어요".into();
            }
            Holder::Project(p) => self.delete_from_project(p, None, with_notes),
            Holder::ProjectFolder(f) => {
                if let Some(folder) = self.catalog.project_folders.get(f) {
                    self.delete_from_project(folder.project, Some(f), with_notes);
                }
            }
            Holder::WikiFolder(f) => {
                let (name, held) = (self.holder_name(holder), self.held(holder));
                let Some(name) = name else {
                    return;
                };
                let left = self.left_in(holder);
                let was = self.wiki_places();
                let said = if with_notes {
                    self.delete_wiki_folder_with_notes(f);
                    let memos = held.memos;
                    if memos > 0 {
                        // The trash has no wiki folders: only the memos.
                        format!("‘{name}’ 폴더를 삭제했어요 · 메모 {memos}개는 휴지통에 있어요")
                    } else {
                        format!("‘{name}’ 폴더를 삭제했어요")
                    }
                } else {
                    self.delete_wiki_folder(f);
                    let memos = held.direct;
                    if memos > 0 {
                        format!("‘{name}’ 폴더를 삭제했어요 · 메모 {memos}개는 {left}에 있어요")
                    } else {
                        format!("‘{name}’ 폴더를 삭제했어요")
                    }
                };
                self.say_wiki_undoable(said, was);
            }
            Holder::WikiTab(t) => {
                let was = self.wiki_places();
                self.trash_wiki_tab(t);
                if self.extra.wiki_tab == t {
                    self.extra.wiki_tab = self.first_wiki_tab();
                }
                let said = std::mem::take(&mut self.toast);
                self.say_wiki_undoable(said, was);
            }
        }
        crate::lists::CHANGES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.saving.request();
    }

    fn delete_from_project(&mut self, project: usize, folder: Option<usize>, with_notes: bool) {
        let gone = self.extra.deleted_projects.contains(&project);
        let there = |f: usize| {
            let folder = self.catalog.project_folders.get(f);
            folder.is_some_and(|x| !x.deleted)
        };
        if gone || project >= self.data.projects.len() || !folder.is_none_or(there) {
            return;
        }
        let branch = match folder {
            Some(f) if with_notes => self.project_folder_branch(f),
            Some(f) => vec![f],
            None => vec![],
        };
        let memos = self.project_members(project, folder, &branch);
        let trashed =
            |&&(i, _): &&(usize, ProjectLocation)| with_notes && !self.data.notes[i].deleted;
        let folders = self.catalog.project_folders.iter().enumerate();
        let lifted = folders
            .filter(|(_, x)| folder.is_some() && x.parent == folder && !with_notes && !x.deleted);
        let deletion = Deletion {
            project,
            folder,
            with_notes,
            trashed: memos.iter().filter(trashed).map(|m| m.0).collect(),
            lifted: lifted.map(|(id, _)| id).collect(),
            memos,
            branch,
            hidden: self.extra.hidden_projects.contains(&project),
            filtered: [
                self.project_filter,
                self.board_project_filter,
                self.extra.search_project,
            ]
            .map(|f| f == Some(project)),
        };
        self.catalog_apply_new(Edit::ProjectDelete(Box::new(deletion)));
        // The old views have no button for their own history.
        #[cfg(not(feature = "catalog-revamp"))]
        {
            let said = std::mem::take(&mut self.toast);
            self.say_undoable(said, crate::message::Undo::Catalog);
        }
    }

    /// The memos of a project, or of these folders of it, and where they are.
    fn project_members(
        &self,
        project: usize,
        folder: Option<usize>,
        branch: &[usize],
    ) -> Vec<(usize, ProjectLocation)> {
        let notes = self.data.notes.iter().enumerate();
        notes
            .filter(|(_, n)| n.project == Some(project) && !n.purged)
            .map(|(i, _)| (i, self.filed_in_project(i)))
            .filter(|(_, at)| folder.is_none() || at.folder.is_some_and(|f| branch.contains(&f)))
            .collect()
    }

    /// Where a memo is filed, whether or not that is still there.
    fn filed_in_project(&self, i: usize) -> ProjectLocation {
        ProjectLocation {
            project: self.data.notes[i].project,
            folder: self.catalog.project_assignments.get(&i).copied(),
        }
    }

    /// Deletes a project or a folder of it (`forward`), or brings it back.
    /// Refused when it was changed since.
    pub(super) fn apply_project_deletion(&mut self, d: &Deletion, forward: bool) -> bool {
        let Some(name) = self.data.projects.get(d.project).cloned() else {
            return false;
        };
        let gone = self.extra.deleted_projects.contains(&d.project);
        let folders = &self.catalog.project_folders;
        let state = |f: &usize| folders.get(*f).is_some_and(|x| x.deleted != forward);
        let parent = d.folder.and_then(|f| folders.get(f)?.parent);
        let ready = match d.folder {
            None => gone != forward,
            Some(_) => !gone && d.branch.iter().all(state),
        } && if forward {
            self.project_members(d.project, d.folder, &d.branch) == d.memos
        } else {
            let up = |&c: &usize| folders.get(c).is_some_and(|x| x.parent == parent);
            d.lifted.iter().all(up)
        };
        if !ready {
            return false;
        }
        let name = d.folder.map_or(name, |f| folders[f].title.clone());
        let what = if d.folder.is_some() {
            "폴더"
        } else {
            "프로젝트"
        };
        let left = d.folder.map(|f| self.left_in(Holder::ProjectFolder(f)));
        for &c in &d.lifted {
            self.catalog.project_folders[c].parent = if forward { parent } else { d.folder };
        }
        for &f in &d.branch {
            self.catalog.project_folders[f].deleted = forward;
        }
        if d.folder.is_none() {
            self.show_project(d, forward);
        }
        // A memo in the trash keeps its project and folder, which come back
        // with it.
        let keeps = d.with_notes;
        for &(i, was) in d.memos.iter().filter(|_| !keeps) {
            let note = &self.data.notes[i];
            let now = ProjectLocation {
                project: d.folder.map(|_| d.project),
                folder: parent,
            };
            if forward {
                self.place_project_note(i, now);
            } else if !note.purged && self.filed_in_project(i) == now {
                self.place_project_note(i, was);
            }
        }
        for &i in &d.trashed {
            if forward {
                self.trash_note(i);
            } else if self.data.notes[i].deleted {
                self.restore_note(i);
            }
        }
        #[cfg(feature = "catalog-revamp")]
        if !keeps {
            self.revamp_stamp_membership(d.memos.iter().map(|m| m.0));
        }
        if forward {
            self.picked.retain(|&i| !self.data.notes[i].deleted);
            if self.data.notes.get(self.active).is_some_and(|n| n.deleted) {
                self.editor = false;
                self.sticky = false;
            }
            // The view goes on where the memos are now.
            let shown = self.catalog.project_branch;
            let here = |f: &usize| shown == Some(ProjectBranch::Folder(*f));
            if d.branch.iter().any(here) {
                self.catalog.project_branch =
                    Some(parent.map_or(ProjectBranch::Project(d.project), ProjectBranch::Folder));
            }
        }
        let kept = d.memos.iter().filter(|m| !self.data.notes[m.0].deleted);
        self.toast = match (forward, d.trashed.len(), kept.count()) {
            (false, ..) => format!("‘{name}’ {what}를 되돌렸어요"),
            (true, 0, 0) => format!("‘{name}’ {what}를 삭제했어요"),
            (true, 0, n) => format!(
                "‘{name}’ {what}를 삭제했어요 · 메모 {n}개는 {}에 있어요",
                left.unwrap_or_else(|| "미분류".into())
            ),
            (true, n, _) => format!("‘{name}’ {what}와 메모 {n}개를 휴지통으로 옮겼어요"),
        };
        self.catalog_changed();
        true
    }

    /// A project goes from every list, or is back in them.
    fn show_project(&mut self, d: &Deletion, forward: bool) {
        let p = d.project;
        if forward {
            self.extra.deleted_projects.insert(p);
            self.extra.hidden_projects.remove(&p);
        } else {
            self.extra.deleted_projects.remove(&p);
            if d.hidden {
                self.extra.hidden_projects.insert(p);
            }
        }
        for (filter, was) in [
            &mut self.project_filter,
            &mut self.board_project_filter,
            &mut self.extra.search_project,
        ]
        .into_iter()
        .zip(d.filtered)
        {
            if forward && *filter == Some(p) {
                *filter = None;
            } else if !forward && was && filter.is_none() {
                *filter = Some(p);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{Folder as Shelf, ProjectFolder as Inner};
    use Holder::{Folder, Project, ProjectFolder, WikiFolder, WikiTab};

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 20).unwrap()
    }

    /// Memos 0..=7. Folder 0 holds 1 (folder 0 has 0, folder 1 has 1);
    /// project 0 has 2, its folder 0 has 3 and that one's folder 1 has 4;
    /// wiki tab 0 has 5, its folder 0 has 6 and that one's folder 1 has 7.
    /// Folder 2, project 1, project folder 2, wiki folder 2 and tab 1 are
    /// empty.
    fn app() -> App {
        let mut a = App::sample(day());
        let notes = (0..8).map(|i| Note::new(&format!("메모 {i}"), None, i));
        a.data.notes = notes.collect::<Vec<_>>().into();
        for n in a.data.notes.iter_mut() {
            n.project = None;
        }
        a.data.projects = vec!["가".into(), "나".into()];
        a.extra.hidden_projects.clear();
        a.extra.deleted_projects.clear();
        let folder = |title: &str, parent| Shelf {
            title: title.into(),
            parent,
            open: true,
            deleted: false,
        };
        a.catalog.folders = vec![
            folder("위", None),
            folder("아래", Some(0)),
            folder("빈", None),
        ];
        a.catalog.assignments = [(0, 0), (1, 1)].into();
        let inner = |title: &str, parent| Inner {
            title: title.into(),
            parent,
            ..Default::default()
        };
        a.catalog.project_folders = vec![
            inner("안", None),
            inner("더 안", Some(0)),
            inner("빈", None),
        ];
        for (i, folder) in [(2, None), (3, Some(0)), (4, Some(1))] {
            let at = ProjectLocation {
                project: Some(0),
                folder,
            };
            a.place_project_note(i, at);
        }
        a.extra.wiki_tabs = vec!["위키".into(), "빈 탭".into()];
        a.extra.deleted_wiki_tabs.clear();
        let filed = |title: &str, parent| crate::extras::Folder {
            title: title.into(),
            description: String::new(),
            parent,
            tab: 0,
        };
        a.extra.folders = vec![filed("책", None), filed("장", Some(0)), filed("빈", None)];
        for (i, folder) in [(5, None), (6, Some(0)), (7, Some(1))] {
            let n = &mut a.data.notes[i];
            (n.wiki, n.wiki_tab, n.folder) = (true, Some(0), folder);
        }
        // Locked, completed and hidden ones are as good as any.
        a.data.notes[1].locked = true;
        a.data.notes[4].done = true;
        a.catalog.hidden_folders.insert(1);
        a
    }

    /// Where every memo is, and whether it is in the trash.
    fn places(a: &App) -> Vec<String> {
        let notes = a.data.notes.iter().enumerate();
        notes
            .map(|(i, n)| {
                let folder = a.catalog.assignments.get(&i);
                let at = a.project_note_location(i);
                format!(
                    "{folder:?} {at:?} {:?} {:?} {}",
                    n.wiki_tab, n.folder, n.deleted
                )
            })
            .collect()
    }

    fn shelves(a: &App) -> String {
        let folders = a.catalog.folders.iter();
        let folders: Vec<_> = folders.map(|f| (&f.title, f.parent, f.deleted)).collect();
        let wiki = a.extra.folders.iter();
        let wiki: Vec<_> = wiki.map(|f| (&f.title, f.parent, f.tab)).collect();
        format!(
            "{folders:?} {:?} {wiki:?} {:?} {:?} {:?}",
            a.catalog.project_folders,
            a.extra.deleted_projects,
            a.extra.deleted_wiki_tabs,
            a.catalog.hidden_folders
        )
    }

    fn held(memos: usize, direct: usize, folders: usize) -> Held {
        Held {
            memos,
            direct,
            folders,
        }
    }

    #[test]
    fn every_holder_counts_what_is_in_it() {
        let a = app();
        assert_eq!(a.held(Folder(0)), held(2, 1, 1));
        assert_eq!(a.held(Project(0)), held(3, 3, 3));
        assert_eq!(a.held(ProjectFolder(0)), held(2, 1, 1));
        assert_eq!(a.held(WikiFolder(0)), held(2, 1, 1));
        assert_eq!(a.held(WikiTab(0)), held(3, 3, 3));
        let empty = [Folder(2), Project(1), ProjectFolder(2), WikiFolder(2)];
        for holder in empty.into_iter().chain([WikiTab(1)]) {
            assert_eq!(a.held(holder), held(0, 0, 0), "{holder:?}");
        }
    }

    /// The message's button, and Ctrl+Z, bring all of it back.
    #[cfg(feature = "catalog-revamp")]
    #[test]
    fn every_deletion_can_be_taken_back() {
        let all = [Folder(0), Project(0), ProjectFolder(0), WikiFolder(0)];
        for holder in all.into_iter().chain([WikiTab(0)]) {
            for with_notes in [false, true] {
                if holder == WikiTab(0) && !with_notes {
                    continue;
                }
                let mut a = app();
                let (memos, shelf) = (places(&a), shelves(&a));
                a.delete_holder(holder, with_notes);
                let case = format!("{holder:?} {with_notes}: {}", a.toast);
                let gone = a.data.notes.iter().filter(|n| n.deleted).count();
                let all = a.held_before(holder);
                assert_eq!(gone, if with_notes { all } else { 0 }, "{case}");
                assert_ne!(shelves(&a), shelf, "{case}");
                let ctx = egui::Context::default();
                let key = |key, modifiers| egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                };
                let input = egui::RawInput {
                    events: vec![key(egui::Key::Z, egui::Modifiers::CTRL)],
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| a.undo_key(ctx));
                assert_eq!(places(&a), memos, "{case}");
                assert_eq!(shelves(&a), shelf, "{case}");
            }
        }
    }

    #[cfg(feature = "catalog-revamp")]
    impl App {
        /// How many memos these had in `app`.
        fn held_before(&self, holder: Holder) -> usize {
            app().held(holder).memos
        }
    }

    #[test]
    fn an_empty_one_goes_without_a_question() {
        let empty = [Folder(2), Project(1), ProjectFolder(2), WikiFolder(2)];
        for holder in empty.into_iter().chain([WikiTab(1)]) {
            let mut a = app();
            let memos = places(&a);
            a.ask_delete(holder);
            assert!(a.extra.deleting.is_none(), "{holder:?}");
            assert_ne!(shelves(&a), shelves(&app()), "{holder:?}");
            assert_eq!(places(&a), memos, "{holder:?}");
        }
        for holder in [Folder(0), Project(0), ProjectFolder(0), WikiFolder(0)] {
            let mut a = app();
            a.ask_delete(holder);
            assert!(a.extra.deleting.is_some(), "{holder:?}");
            assert_eq!(shelves(&a), shelves(&app()), "nothing yet: {holder:?}");
        }
    }

    /// A folder of a project: its memos and folders move up, or it comes
    /// back from the trash with one of its memos.
    #[test]
    fn a_folder_of_a_project_goes_alone_or_with_its_memos() {
        let mut a = app();
        a.catalog.project_branch = Some(ProjectBranch::Folder(0));
        a.delete_holder(ProjectFolder(0), false);
        assert_eq!(
            a.project_note_location(3),
            ProjectLocation::root(Some(0)),
            "to the project"
        );
        assert_eq!(a.project_note_location(4).folder, Some(1));
        assert_eq!(a.catalog.project_folders[1].parent, None);
        assert_eq!(a.catalog.project_branch, Some(ProjectBranch::Project(0)));
        assert!(!a.valid_project_location(ProjectLocation {
            project: Some(0),
            folder: Some(0)
        }));

        let mut a = app();
        a.delete_holder(ProjectFolder(0), true);
        let there = |a: &App| {
            let all = a.catalog.project_folders.iter();
            all.map(|f| !f.deleted).collect::<Vec<_>>()
        };
        assert_eq!(there(&a), [false, false, true]);
        a.restore_note(4);
        assert_eq!(there(&a), [true, true, true]);
        assert_eq!(a.project_note_location(4).folder, Some(1));
        // Saved with a mark that others leave out; read back the same.
        let folder = &app().catalog.project_folders[0];
        let saved = serde_json::to_string(folder).unwrap();
        assert!(!saved.contains("deleted"), "{saved}");
        assert_eq!(&serde_json::from_str::<Inner>(&saved).unwrap(), folder);
    }

    /// In the trash a project is a folder of its own; it comes back with it,
    /// or with any of its memos, and each memo is where it was.
    #[test]
    fn a_project_comes_back_from_the_trash_with_its_memos() {
        use crate::trash_groups::Group;
        let group = Group::Project(0);
        let mut a = app();
        // Thrown away before: one of the project like the others.
        a.trash_note(2);
        let before = places(&app());
        a.delete_holder(Project(0), true);
        assert!(a.toast.contains("메모 2개를 휴지통으로"), "{}", a.toast);
        let (groups, members) = a.trash_grouped_members();
        assert_eq!(groups, [group]);
        assert_eq!(members[&group], [2, 3, 4]);
        assert_eq!(a.group_name(group), "가");
        assert_eq!(a.group_member_title(group, 4), "안/더 안/메모 4");
        a.catalog.undo.clear();
        a.restore_note(4);
        assert!(a.extra.deleted_projects.is_empty());
        assert_eq!(places(&a)[4], before[4]);
        assert!(a.data.notes[3].deleted, "one of them only");
        assert!(a.trash_grouped_members().0.is_empty());

        a.delete_holder(Project(0), true);
        a.restore_group(group);
        assert!(a.extra.deleted_projects.is_empty());
        assert_eq!(places(&a), before);

        // One of the same name was made since: they go there.
        a.delete_holder(Project(0), true);
        a.data.projects.push("가".into());
        a.restore_note(4);
        a.restore_group(group);
        assert!(a.extra.deleted_projects.contains(&0), "not two of them");
        let theirs = [2, 3, 4].map(|i| a.data.notes[i].project);
        assert_eq!(theirs, [Some(2); 3]);
        assert!(a.trash_grouped_members().0.is_empty());
        a.data.projects.pop();
        a.extra.deleted_projects.clear();
        for i in [2, 3, 4] {
            a.data.notes[i].project = Some(0);
        }

        // Without its memos those in the trash are nobody's, like the others.
        a.trash_note(2);
        a.delete_holder(Project(0), false);
        assert!(a.trash_grouped_members().0.is_empty());
        a.restore_note(2);
        assert!(a.extra.deleted_projects.contains(&0));
    }

    /// A folder of a project and then the project, taken back one after the
    /// other.
    #[cfg(feature = "catalog-revamp")]
    #[test]
    fn a_folder_deleted_before_its_project_gets_its_memos_back() {
        for with_notes in [false, true] {
            let mut a = app();
            let (memos, shelf) = (places(&a), shelves(&a));
            a.delete_holder(ProjectFolder(0), true);
            a.delete_holder(Project(0), with_notes);
            a.catalog_history(false);
            a.catalog_history(false);
            assert_eq!(places(&a), memos, "{with_notes}");
            assert_eq!(shelves(&a), shelf, "{with_notes}");
        }
    }

    /// Ctrl+Z takes back what the message offers; pressed once more it does
    /// not delete it again.
    #[test]
    fn a_second_undo_does_not_delete_again() {
        for page in 0..4 {
            let mut a = app();
            a.page = page;
            a.delete_holder(Project(0), true);
            let ctx = egui::Context::default();
            for _ in 0..3 {
                undo_pressed(&mut a, &ctx);
                assert_eq!(shelves(&a), shelves(&app()), "page {page}");
                assert_eq!(places(&a), places(&app()), "page {page}");
            }
        }
    }

    fn undo_pressed(a: &mut App, ctx: &egui::Context) {
        let input = egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::Z,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::CTRL,
            }],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| a.undo_key(ctx));
    }

    /// Everything of the question is in its window, also with a long name
    /// and with the largest letters.
    #[test]
    fn the_question_fits_its_window() {
        for letters in [8., 10., 13., 16.] {
            let mut a = app();
            a.desktop.font_size = letters;
            let long = "아주 긴 이름을 가진 어느 부서의 오래된 자료 ".repeat(3);
            a.catalog.project_folders[0].title = long.clone();
            a.extra.folders[0].title = long;
            for holder in [
                Folder(0),
                Project(0),
                ProjectFolder(0),
                ProjectFolder(1),
                WikiFolder(1),
                WikiTab(0),
            ] {
                a.extra.deleting = None;
                a.ask_delete(holder);
                let ctx = egui::Context::default();
                ctx.set_fonts(crate::program_fonts());
                let windows = crate::ui::tests::windows_with_texts(&ctx, |ctx| {
                    a.look().set_for_program(ctx);
                    a.delete_question(ctx);
                });
                let [(size, texts)] = &windows[..] else {
                    panic!("one dialog");
                };
                assert!(texts.iter().any(|t| t.0 == "취소"), "{texts:?}");
                for (text, at) in texts {
                    let inside = at.left() >= 12.
                        && at.right() <= size.x - 12.
                        && at.bottom() <= size.y - 8.;
                    assert!(inside, "{text:?} at {at:?} of {size:?}, {letters}");
                }
            }
        }
    }

    /// Whatever was filtered by a deleted project shows everything; another
    /// filter stays.
    #[test]
    fn a_deleted_project_leaves_the_filters() {
        let mut a = app();
        (a.project_filter, a.board_project_filter) = (Some(0), Some(1));
        a.delete_holder(Project(0), false);
        assert_eq!((a.project_filter, a.board_project_filter), (None, Some(1)));
        a.catalog_history(false);
        assert_eq!(a.project_filter, Some(0));
    }

    /// In the wiki Ctrl+Z works after the message has gone, but not over
    /// what was done since.
    #[test]
    fn the_wiki_is_put_back_as_long_as_nothing_was_moved() {
        for moved in [false, true] {
            let mut a = app();
            a.page = 1;
            a.delete_holder(WikiFolder(0), false);
            a.toast.clear();
            if moved {
                a.create_wiki_folder(None);
            }
            undo_pressed(&mut a, &egui::Context::default());
            assert_eq!(shelves(&a) == shelves(&app()), !moved);
        }
        // Nor while the message is still there: a folder made since stays,
        // with what was put in it.
        let mut a = app();
        a.page = 1;
        a.delete_holder(WikiFolder(2), false);
        a.create_wiki_folder(None);
        let new = a.extra.folders.len() - 1;
        a.data.notes[5].folder = Some(new);
        undo_pressed(&mut a, &egui::Context::default());
        assert_eq!(a.data.notes[5].folder, Some(new));
        assert_eq!(a.extra.folders.len(), new + 1);
        assert!(a.toast.contains("되돌릴 수 없어요"), "{}", a.toast);
    }
}
