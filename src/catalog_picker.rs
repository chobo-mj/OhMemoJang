//! The move dialog (M5.6): sends the previewed memo, or the selected ones,
//! to a general folder, a project or a project folder found by typing part
//! of its name or path — Hangul initials too (ㄱㄱㅇ finds 고객 인터뷰).
//! The rules' suggestion (M5-3) and the recent destinations come first.
//! Every move goes through the batch path: undoable with Ctrl+Z, recorded as
//! a recent destination, exactly like the toolbar menus and drags.

use super::batch::{Action as BatchAction, Edit};
use super::index::Location;
use super::nav::NodeKey;
use super::projects::{ProjectBranch, ProjectLocation};
use super::rules::Classify;
use super::*;
use crate::icons::{self, Icon};

/// The 19 initial consonants of Hangul syllables, as typed (compatibility
/// jamo), in syllable order.
const INITIALS: [char; 19] = [
    'ㄱ', 'ㄲ', 'ㄴ', 'ㄷ', 'ㄸ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅃ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅉ', 'ㅊ', 'ㅋ',
    'ㅌ', 'ㅍ', 'ㅎ',
];

/// Two consonants the Korean input method joins into one letter: ㄱ and ㅅ
/// typed for "검사" arrive as ㄳ.
const JOINED: [(char, [char; 2]); 11] = [
    ('ㄳ', ['ㄱ', 'ㅅ']),
    ('ㄵ', ['ㄴ', 'ㅈ']),
    ('ㄶ', ['ㄴ', 'ㅎ']),
    ('ㄺ', ['ㄹ', 'ㄱ']),
    ('ㄻ', ['ㄹ', 'ㅁ']),
    ('ㄼ', ['ㄹ', 'ㅂ']),
    ('ㄽ', ['ㄹ', 'ㅅ']),
    ('ㄾ', ['ㄹ', 'ㅌ']),
    ('ㄿ', ['ㄹ', 'ㅍ']),
    ('ㅀ', ['ㄹ', 'ㅎ']),
    ('ㅄ', ['ㅂ', 'ㅅ']),
];

/// The initial consonant of a Hangul syllable.
fn initial(c: char) -> Option<char> {
    let code = u32::from(c);
    (0xAC00..=0xD7A3)
        .contains(&code)
        .then(|| INITIALS[((code - 0xAC00) / 588) as usize])
}

/// A typed search: found as it is, or — when it has an initial consonant in
/// it — with each such consonant also standing for a syllable that starts
/// with it ("ㄱㄱ" and "고ㄱ" both find "고객").
#[derive(Clone, Debug, Default)]
pub(super) struct Pattern {
    text: String,
    chars: Vec<char>,
    initials: bool,
}

impl Pattern {
    /// `query` already lowercase and trimmed.
    pub(super) fn new(query: &str) -> Self {
        let chars: Vec<char> = query
            .chars()
            .flat_map(|c| match JOINED.iter().find(|(joined, _)| *joined == c) {
                Some((_, two)) => two.to_vec(),
                None => vec![c],
            })
            .collect();
        Self {
            initials: chars.iter().any(|c| INITIALS.contains(c)),
            text: query.to_string(),
            chars,
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }

    /// Where the search first starts in `hay` (lowercase), in bytes.
    pub(super) fn find(&self, hay: &str) -> Option<usize> {
        if !self.initials {
            return hay.find(self.text.as_str());
        }
        let n = self.chars.len();
        let hay: Vec<(usize, char)> = hay.char_indices().collect();
        (0..(hay.len() + 1).saturating_sub(n))
            .find(|&start| {
                self.chars
                    .iter()
                    .zip(&hay[start..start + n])
                    .all(|(&q, &(_, c))| c == q || (INITIALS.contains(&q) && initial(c) == Some(q)))
            })
            .map(|start| hay[start].0)
    }

    pub(super) fn matches_note(&self, n: &Note, body: bool) -> bool {
        self.matches(&n.title.to_lowercase())
            || (body
                && !n.locked
                && (self.matches(&n.body.to_lowercase())
                    || n.document
                        .tabs
                        .iter()
                        .skip(1)
                        .any(|t| self.matches(&t.body.to_lowercase()))))
    }

    pub(super) fn matches(&self, hay: &str) -> bool {
        self.find(hay).is_some()
    }
}

/// Where an entry sends the memos.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Dest {
    /// A general folder (`None`: out of every folder).
    Folder(Option<usize>),
    /// A project, a project folder, or no project (`project: None`).
    Place(ProjectLocation),
    /// The rules' suggestion for the memo: both axes at once, one undo.
    Suggest(Vec<Classify>),
}

/// One place the dialog offers.
#[derive(Clone, Debug)]
pub(super) struct Entry {
    pub dest: Dest,
    pub label: String,
    /// The label lowercase, and where its last part starts in it (bytes).
    key: String,
    leaf: usize,
    pub icon: Icon,
    /// Rank among the recent destinations (newest 0).
    pub recent: Option<usize>,
    /// Not the view's own axis (a project in the folder view, a folder in
    /// the project view).
    pub other: bool,
    /// Every memo is already there.
    pub here: bool,
}

impl Entry {
    fn new(dest: Dest, label: String, icon: Icon) -> Self {
        let key = label.to_lowercase();
        let leaf = key.rfind(" / ").map_or(0, |at| at + 3);
        Self {
            dest,
            label,
            key,
            leaf,
            icon,
            recent: None,
            other: false,
            here: false,
        }
    }

    fn suggested(&self) -> bool {
        matches!(self.dest, Dest::Suggest(_))
    }
}

/// The entries shown for `query` (lowercase, trimmed), in order. Without a
/// query: the suggestion, the recent destinations, then every other place
/// (the view's own axis first). With one: the suggestion, then places whose
/// own name matches before those matching by a parent's name; recent ones
/// first within each.
pub(super) fn visible(entries: &[Entry], query: &str) -> Vec<usize> {
    let pattern = Pattern::new(query);
    if pattern.is_empty() {
        let mut recent: Vec<usize> = (0..entries.len())
            .filter(|&k| entries[k].recent.is_some() && !entries[k].suggested())
            .collect();
        recent.sort_by_key(|&k| entries[k].recent);
        return (0..entries.len())
            .filter(|&k| entries[k].suggested())
            .chain(recent)
            .chain(
                (0..entries.len())
                    .filter(|&k| entries[k].recent.is_none() && !entries[k].suggested()),
            )
            .collect();
    }
    let mut hits: Vec<(bool, bool, usize, bool, usize)> = entries
        .iter()
        .enumerate()
        .filter_map(|(k, e)| {
            let own = pattern.matches(&e.key[e.leaf..]);
            (own || pattern.matches(&e.key)).then_some((
                !e.suggested(),
                !own,
                e.recent.unwrap_or(usize::MAX),
                e.other,
                k,
            ))
        })
        .collect();
    hits.sort_unstable();
    hits.into_iter().map(|hit| hit.4).collect()
}

/// The dialog while it is open.
pub(super) struct Picker {
    both: bool,
    first: Option<Entry>,
    /// The view it was opened in (another view closes it).
    pub tab: usize,
    /// The memos it moves, as they were picked.
    pub ids: Vec<usize>,
    pub entries: Vec<Entry>,
    pub query: String,
    /// The highlighted row of the shown entries.
    pub cursor: usize,
    /// Bring the highlighted row into view (moved by a key).
    scroll: bool,
}

/// Rows the list shows at once.
const ROWS: usize = 9;
const ROW_HEIGHT: f32 = 28.;

fn field_id() -> egui::Id {
    egui::Id::new("revamp_move_query")
}

impl App {
    /// The memos 이동 works on: the selected ones while selecting, else the
    /// previewed memo.
    pub(super) fn revamp_move_ids(&self) -> Vec<usize> {
        if self.catalog_selecting() {
            self.catalog_batch_ids()
        } else {
            self.catalog.selected.into_iter().collect()
        }
    }

    /// Open the dialog for these memos (those that can still move).
    pub(super) fn revamp_open_picker(&mut self, ids: Vec<usize>) {
        let ids: Vec<usize> = ids
            .into_iter()
            .filter(|&id| self.catalog_actionable(id))
            .collect();
        if ids.is_empty() {
            self.toast = "옮길 메모를 먼저 고르세요".into();
            return;
        }
        let tab = self.revamp_tab();
        let entries = self.revamp_move_entries(tab, &ids);
        self.catalog.dragging = None;
        self.catalog.revamp.picker = Some(Picker {
            tab,
            ids,
            entries,
            both: false,
            first: None,
            query: String::new(),
            cursor: 0,
            scroll: false,
        });
    }

    /// `M` on the list (or with nothing focused) opens the dialog for the
    /// previewed or selected memos.
    pub(super) fn revamp_move_key(&mut self, ctx: &egui::Context) {
        if self.catalog_modal_open()
            || self.catalog.dragging.is_some()
            || ctx.memory(|m| m.any_popup_open())
            || !ctx
                .memory(|m| m.focused())
                .is_none_or(|id| id == catalog_list_focus())
            || !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::M))
        {
            return;
        }
        // The typed letter belongs to the key, not to the dialog's field.
        ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(_))));
        let ids = self.revamp_move_ids();
        self.revamp_open_picker(ids);
    }

    /// Every place the memos can go, in the dialog's order.
    fn revamp_move_entries(&self, tab: usize, ids: &[usize]) -> Vec<Entry> {
        let mut folders = Vec::new();
        if ids
            .iter()
            .any(|id| self.catalog.assignments.contains_key(id))
        {
            folders.push(Entry::new(
                Dest::Folder(None),
                "폴더 분류 해제".into(),
                Icon::Unlink,
            ));
        }
        let mut named: Vec<Entry> = self
            .catalog_folder_targets()
            .into_iter()
            .map(|f| {
                Entry::new(
                    Dest::Folder(Some(f)),
                    self.catalog_folder_path(f),
                    Icon::Folder,
                )
            })
            .collect();
        named.sort_by(|a, b| a.key.cmp(&b.key));
        folders.extend(named);
        let mut places = Vec::new();
        if ids.iter().any(|&id| self.data.notes[id].project.is_some()) {
            places.push(Entry::new(
                Dest::Place(ProjectLocation::root(None)),
                "프로젝트 미분류로".into(),
                Icon::Unlink,
            ));
        }
        let mut named = Vec::new();
        for (p, name) in self.data.projects.iter().enumerate() {
            if self.catalog_valid_project(Some(p)) {
                named.push(Entry::new(
                    Dest::Place(ProjectLocation::root(Some(p))),
                    name.clone(),
                    Icon::Grid,
                ));
            }
        }
        for (f, folder) in self.catalog.project_folders.iter().enumerate() {
            let place = ProjectLocation {
                project: Some(folder.project),
                folder: Some(f),
            };
            if self.valid_project_location(place) {
                named.push(Entry::new(
                    Dest::Place(place),
                    self.revamp_path(Location::Project(ProjectBranch::Folder(f))),
                    Icon::Folder,
                ));
            }
        }
        named.sort_by(|a, b| a.key.cmp(&b.key));
        places.extend(named);
        let (own, other) = if tab == FOLDER_TAB {
            (folders, places)
        } else {
            (places, folders)
        };
        let mut entries: Vec<Entry> = own
            .into_iter()
            .chain(other.into_iter().map(|e| Entry { other: true, ..e }))
            .collect();
        for e in &mut entries {
            e.here = match e.dest {
                Dest::Folder(f) => ids
                    .iter()
                    .all(|id| self.catalog.assignments.get(id).copied() == f),
                Dest::Place(place) => ids
                    .iter()
                    .all(|&id| self.project_note_location(id) == place),
                Dest::Suggest(_) => false,
            };
        }
        for (rank, key) in self.catalog.nav.targets.iter().enumerate() {
            let dest = match *key {
                NodeKey::Folder(f) => Dest::Folder(Some(f)),
                NodeKey::Project(p) => Dest::Place(ProjectLocation::root(Some(p))),
                _ => continue,
            };
            if let Some(e) = entries
                .iter_mut()
                .find(|e| e.dest == dest && e.recent.is_none())
            {
                e.recent = Some(rank);
            }
        }
        if let [id] = *ids {
            if let Some(entry) = self.revamp_suggest_entry(tab, id) {
                entries.insert(0, entry);
            }
        }
        if self.catalog.nav.views[tab].skip_archive {
            entries.retain(|e| match &e.dest {
                Dest::Place(place) => self.revamp_move_allowed(*place),
                Dest::Suggest(v) => v
                    .iter()
                    .all(|c| c.place.is_none_or(|(_, to)| self.revamp_move_allowed(to))),
                _ => true,
            });
        }
        entries
    }

    fn revamp_move_allowed(&self, place: ProjectLocation) -> bool {
        self.valid_project_location(place)
            && (!self.catalog.nav.views[self.revamp_tab()].skip_archive
                || place.project.is_none_or(|p| {
                    self.catalog.nav.status(p) != super::nav::ProjectStatus::Archived
                }))
    }

    fn revamp_pair_move(&mut self, ids: &[usize], a: &Dest, b: &Dest) -> bool {
        let (f, place) = match (a, b) {
            (Dest::Folder(f), Dest::Place(p)) | (Dest::Place(p), Dest::Folder(f)) => (*f, *p),
            _ => return false,
        };
        if !self.revamp_move_allowed(place)
            || f.is_some_and(|id| !self.revamp_rule_folder_ok(id))
            || !ids.iter().all(|&id| self.catalog_actionable(id))
        {
            return false;
        }
        let changes = ids
            .iter()
            .filter_map(|&id| {
                let old = self.catalog.assignments.get(&id).copied();
                let before = self.project_note_location(id);
                (old != f || before != place).then_some(Classify {
                    id,
                    folder: (old != f).then_some((old, f)),
                    place: (before != place).then_some((before, place)),
                })
            })
            .collect();
        let edits = self.catalog.revamp.edits;
        self.catalog_apply_new(Edit::Classify(changes));
        self.catalog.revamp.edits != edits
    }

    /// What can be made of the typed name, for the memos to move into: the
    /// kind of the open view first.
    fn revamp_new_places(&self, tab: usize, name: &str) -> Vec<(String, Dest)> {
        let folders = tab == FOLDER_TAB;
        let mut out = vec![];
        let parent = self
            .catalog
            .folder_selected
            .filter(|&f| folders && self.revamp_rule_folder_ok(f));
        if let Some(f) = parent {
            let above = &self.catalog.folders[f].title;
            out.push((
                format!("‘{above}’ 아래에 ‘{name}’ 폴더 만들기"),
                Dest::Folder(Some(f)),
            ));
        }
        let place = self
            .revamp_project_target()
            .filter(|p| !folders && p.project.is_some() && self.revamp_move_allowed(*p));
        if let Some(place) = place {
            let above = match place.folder {
                Some(f) => &self.catalog.project_folders[f].title,
                None => &self.data.projects[place.project.unwrap_or_default()],
            };
            out.push((
                format!("‘{above}’ 아래에 ‘{name}’ 폴더 만들기"),
                Dest::Place(place),
            ));
        }
        let folder = (format!("‘{name}’ 폴더 만들기"), Dest::Folder(None));
        let project = (
            format!("‘{name}’ 프로젝트 만들기"),
            Dest::Place(ProjectLocation::root(None)),
        );
        out.extend(if folders {
            [folder, project]
        } else {
            [project, folder]
        });
        out
    }

    fn revamp_create_and_move(&mut self, ids: &[usize], name: &str, target: Dest) -> bool {
        let name = name.trim();
        if name.is_empty() || ids.is_empty() || !ids.iter().all(|&id| self.catalog_actionable(id)) {
            return false;
        }
        let same = |s: &str| s.trim().to_lowercase() == name.to_lowercase();
        let dest = match target {
            Dest::Folder(parent) => {
                if parent.is_some_and(|f| !self.revamp_rule_folder_ok(f))
                    || self
                        .catalog
                        .folders
                        .iter()
                        .any(|f| !f.deleted && f.parent == parent && same(&f.title))
                {
                    return false;
                }
                let old = self.catalog.folder_selected;
                self.catalog.folder_selected = parent;
                let f = self.catalog.create_folder();
                self.catalog.folder_selected = old;
                self.catalog.rename = None;
                self.catalog.rename_focus = false;
                self.catalog.folders[f].title = name.to_owned();
                Dest::Folder(Some(f))
            }
            Dest::Place(place) if place.project.is_none() => {
                if self
                    .data
                    .projects
                    .iter()
                    .enumerate()
                    .any(|(p, s)| !self.extra.deleted_projects.contains(&p) && same(s))
                {
                    return false;
                }
                let Some(p) = self.project_named(name) else {
                    return false;
                };
                Dest::Place(ProjectLocation::root(Some(p)))
            }
            Dest::Place(place) => {
                if !self.revamp_move_allowed(place)
                    || self.catalog.project_folders.iter().any(|f| {
                        !f.deleted
                            && Some(f.project) == place.project
                            && f.parent == place.folder
                            && same(&f.title)
                    })
                {
                    return false;
                }
                let f = self.catalog.project_folders.len();
                let old = self.catalog.project_branch;
                self.create_project_folder(place);
                self.catalog.project_branch = old;
                self.catalog.project_folder_rename = None;
                self.catalog.project_folders[f].title = name.to_owned();
                Dest::Place(ProjectLocation {
                    folder: Some(f),
                    ..place
                })
            }
            _ => return false,
        };
        self.saving.request();
        self.revamp_move_apply(ids, &Entry::new(dest, name.to_owned(), Icon::Folder))
    }

    /// The rules' suggestion for one memo as an entry.
    fn revamp_suggest_entry(&self, tab: usize, id: usize) -> Option<Entry> {
        let s = self.revamp_suggest_one(tab, id)?;
        let change = Classify {
            id,
            folder: s.folder.chosen().map(|&f| (s.was.0, Some(f))),
            place: s.project.chosen().map(|&place| (s.was.1, place)),
        };
        let mut parts = Vec::new();
        if let Some((_, Some(f))) = change.folder {
            parts.push(format!("폴더 ‘{}’", self.catalog_folder_path(f)));
        }
        if let Some((_, place)) = change.place {
            let name = match (place.project, place.folder) {
                (_, Some(f)) => self.revamp_path(Location::Project(ProjectBranch::Folder(f))),
                (Some(p), None) => self.data.projects.get(p).cloned().unwrap_or_default(),
                (None, None) => "미분류".into(),
            };
            parts.push(format!("프로젝트 ‘{name}’"));
        }
        (!parts.is_empty()).then(|| {
            Entry::new(
                Dest::Suggest(vec![change]),
                format!("추천 — {}", parts.join(" · ")),
                Icon::CircleCheck,
            )
        })
    }

    /// Carry out an entry for the memos through the batch path (undoable).
    /// Returns whether anything moved.
    pub(super) fn revamp_move_apply(&mut self, ids: &[usize], entry: &Entry) -> bool {
        let before = self.catalog.revamp.edits;
        match &entry.dest {
            Dest::Folder(target) => {
                self.catalog_batch_action(ids.to_vec(), BatchAction::Folder(*target));
            }
            Dest::Place(place) => self.catalog_move_to_project(ids, *place),
            Dest::Suggest(changes) => self.catalog_apply_new(Edit::Classify(changes.clone())),
        }
        let moved = self.catalog.revamp.edits != before;
        let n = ids.len();
        if moved {
            let text = match entry.dest {
                Dest::Folder(None) => format!("메모 {n}개의 폴더 분류를 풀었어요"),
                Dest::Place(ProjectLocation { project: None, .. }) => {
                    format!("메모 {n}개를 프로젝트 미분류로 옮겼어요")
                }
                Dest::Suggest(_) => format!("메모 {n}개에 추천 분류를 적용했어요"),
                _ => format!("메모 {n}개를 ‘{}’(으)로 옮겼어요", entry.label),
            };
            // The toast's own 되돌리기 takes it back (as Ctrl+Z does).
            self.revamp_retoast(text);
        } else if entry.here {
            self.toast = "이미 그곳에 있어요".into();
        }
        moved
    }

    /// Replace the toast a command just showed, keeping its button.
    pub(super) fn revamp_retoast(&mut self, text: String) {
        if let Some((key, _)) = self.catalog.revamp.toast_action.as_mut() {
            if *key == self.toast {
                key.clone_from(&text);
            }
        }
        self.toast = text;
    }

    /// The dialog over the view, near its top, while it is open.
    pub(super) fn revamp_picker_ui(&mut self, ui: &mut egui::Ui) {
        let Some(mut picker) = self.catalog.revamp.picker.take() else {
            return;
        };
        if picker.tab != self.revamp_tab() {
            return;
        }
        let ctx = ui.ctx().clone();
        let view = ui.max_rect();
        let width = (view.width() - 24.).clamp(220., 460.);
        let pos = egui::pos2(view.center().x - width / 2., view.top() + 44.);
        // Its keys come first: they belong to the dialog while it is open.
        let (up, down, enter, escape) = ctx.input_mut(|i| {
            let up = i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp);
            let down = i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)
                | i.consume_key(egui::Modifiers::NONE, egui::Key::Tab);
            let escape = i.consume_key(egui::Modifiers::NONE, egui::Key::Escape);
            (up, down, i.key_pressed(egui::Key::Enter), escape)
        });
        let mut chosen = None;
        let mut create = None;
        let title = match picker.ids.as_slice() {
            [id] => {
                let title = self.data.notes[*id].title.trim();
                format!(
                    "‘{}’ 이동",
                    if title.is_empty() {
                        "제목 없음"
                    } else {
                        title
                    }
                )
            }
            ids => format!("메모 {}개 이동", ids.len()),
        };
        let area = egui::Area::new(egui::Id::new("revamp_move_picker"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(&ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .inner_margin(10.)
                    .show(ui, |ui| {
                        ui.set_width(width);
                        ui.add(egui::Label::new(RichText::new(&title).strong()).truncate());
                        ui.add_space(4.);
                        let typed = picker.query.clone();
                        let field = ui.add(
                            egui::TextEdit::singleline(&mut picker.query)
                                .id(field_id())
                                .hint_text("폴더·프로젝트 이름 — 초성도 돼요 (ㄱㄱ)")
                                .desired_width(f32::INFINITY),
                        );
                        // ↑↓ and Tab choose a row: egui must not move the
                        // focus with them.
                        ui.memory_mut(|m| {
                            m.set_focus_lock_filter(
                                field_id(),
                                egui::EventFilter {
                                    tab: true,
                                    horizontal_arrows: true,
                                    vertical_arrows: true,
                                    escape: false,
                                },
                            )
                        });
                        // Compared by hand: Enter also reports the field changed.
                        if picker.query != typed {
                            picker.cursor = 0;
                        }
                        if let Some(first) = &picker.first {
                            let next = match first.dest {
                                Dest::Folder(_) => "프로젝트",
                                _ => "폴더",
                            };
                            ui.label(format!("{} · 이제 {next}를 고르세요", first.label));
                        } else {
                            let mut pair = picker.both;
                            let r = ui.checkbox(&mut pair, "폴더와 프로젝트를 함께 고르기");
                            if r.changed() && !enter {
                                picker.both = pair;
                            }
                        }
                        let rows = visible(&picker.entries, &picker.query.trim().to_lowercase());
                        if !rows.is_empty() {
                            if down {
                                picker.cursor = (picker.cursor + 1).min(rows.len() - 1);
                                picker.scroll = true;
                            } else if up {
                                picker.cursor = picker.cursor.saturating_sub(1);
                                picker.scroll = true;
                            }
                        }
                        picker.cursor = picker.cursor.min(rows.len().saturating_sub(1));
                        if enter {
                            chosen = rows.get(picker.cursor).copied();
                        }
                        ui.add_space(4.);
                        if rows.is_empty() {
                            ui.label(RichText::new("맞는 곳이 없어요").color(ui::t(ui).muted));
                        } else if let Some(k) = self.revamp_picker_rows(ui, &mut picker, &rows) {
                            // Enter is the highlighted row's, never a row's
                            // own (keyboard) click.
                            if !enter {
                                chosen = Some(k);
                            }
                        }
                        let name = picker.query.trim();
                        if !picker.both && !name.is_empty() {
                            ui.separator();
                            for (text, dest) in self.revamp_new_places(picker.tab, name) {
                                let r = crate::icons::menu_item(ui, Icon::FolderPlus, &text, None)
                                    .on_hover_text("되돌려도 새로 만든 곳은 남아요");
                                if r.clicked() && !enter {
                                    create = Some(dest);
                                }
                            }
                        }
                        ui.add_space(4.);
                        ui::hint(ui, "↑↓ 고르기 · Enter 이동 · Esc 닫기 · Ctrl+Z 되돌리기");
                        field
                    })
                    .inner
            });
        let outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !area.response.rect.contains(p))
        });
        if chosen.is_some() || create.is_some() || escape {
            // The list has the keyboard again: Ctrl+Z, the arrows.
            ctx.memory_mut(|m| m.request_focus(catalog_list_focus()));
        }
        if let Some(dest) = create.filter(|_| !enter) {
            if self.revamp_create_and_move(&picker.ids, &picker.query, dest) {
                return;
            }
            self.toast = "같은 이름이 있거나 옮길 수 없는 곳이에요".into();
        }
        if let Some(k) = chosen {
            let entry = picker.entries[k].clone();
            if let Some(first) = picker.first {
                if self.revamp_pair_move(&picker.ids, &first.dest, &entry.dest) {
                    self.revamp_retoast("폴더와 프로젝트로 함께 옮겼어요".into());
                } else {
                    self.toast = "이미 그곳에 있어요".into();
                }
            } else if picker.both && !entry.suggested() {
                let folder = matches!(entry.dest, Dest::Folder(_));
                picker
                    .entries
                    .retain(|e| !e.suggested() && matches!(e.dest, Dest::Folder(_)) != folder);
                picker.first = Some(entry);
                picker.query.clear();
                picker.cursor = 0;
                area.inner.request_focus();
                self.catalog.revamp.picker = Some(picker);
            } else {
                self.revamp_move_apply(&picker.ids, &entry);
            }
            return;
        }
        if escape || outside {
            return;
        }
        area.inner.request_focus();
        self.catalog.revamp.picker = Some(picker);
    }

    /// The shown entries, scrolled; returns the one clicked.
    fn revamp_picker_rows(
        &self,
        ui: &mut egui::Ui,
        picker: &mut Picker,
        rows: &[usize],
    ) -> Option<usize> {
        let step = ROW_HEIGHT + ui.spacing().item_spacing.y;
        let shown = rows.len().min(ROWS) as f32;
        let height = shown * step;
        let salt = egui::Id::new("revamp_move_rows");
        let mut area = egui::ScrollArea::vertical()
            .id_salt(salt)
            .max_height(height)
            .auto_shrink([false, true]);
        if std::mem::take(&mut picker.scroll) {
            let top = egui::scroll_area::State::load(ui.ctx(), ui.make_persistent_id(salt))
                .map_or(0., |s| s.offset.y);
            let y = picker.cursor as f32 * step;
            if y < top {
                area = area.vertical_scroll_offset(y);
            } else if y + step > top + height {
                area = area.vertical_scroll_offset(y + step - height);
            }
        }
        let mut clicked = None;
        let tone = ui::t(ui);
        area.show_rows(ui, ROW_HEIGHT, rows.len(), |ui, range| {
            for at in range {
                let entry = &picker.entries[rows[at]];
                // Clicked, never focused: the keys stay with the field.
                let (rect, r) = ui
                    .allocate_exact_size(Vec2::new(ui.available_width(), ROW_HEIGHT), Sense::CLICK);
                r.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &entry.label)
                });
                if at == picker.cursor {
                    ui.painter().rect_filled(rect, 6., tone.accent_soft);
                } else if r.hovered() {
                    ui.painter().rect_filled(rect, 6., tone.hover);
                }
                let ink = if entry.here { tone.muted } else { tone.ink };
                icons::paint_icon(
                    ui.painter(),
                    egui::Rect::from_center_size(
                        egui::pos2(rect.left() + 14., rect.center().y),
                        Vec2::splat(16.),
                    ),
                    entry.icon,
                    if entry.suggested() {
                        ui::accent(ui)
                    } else {
                        ink
                    },
                );
                let tag = if entry.suggested() {
                    "추천"
                } else if entry.here {
                    "지금 위치"
                } else if entry.recent.is_some() {
                    "최근"
                } else if entry.other {
                    match entry.dest {
                        Dest::Folder(_) => "폴더",
                        _ => "프로젝트",
                    }
                } else {
                    ""
                };
                let mut right = rect.right() - 8.;
                if !tag.is_empty() {
                    let galley = ui.painter().layout_no_wrap(
                        tag.to_string(),
                        egui::FontId::proportional(11.5),
                        tone.muted,
                    );
                    right -= galley.size().x;
                    ui.painter().galley(
                        egui::pos2(right, rect.center().y - galley.size().y / 2.),
                        galley,
                        tone.muted,
                    );
                    right -= 8.;
                }
                let left = rect.left() + 30.;
                let galley = egui::WidgetText::from(RichText::new(&entry.label).color(ink))
                    .into_galley(
                        ui,
                        Some(egui::TextWrapMode::Truncate),
                        (right - left).max(10.),
                        egui::TextStyle::Body,
                    );
                ui.painter().galley(
                    egui::pos2(left, rect.center().y - galley.size().y / 2.),
                    galley,
                    ink,
                );
                if r.clicked() {
                    clicked = Some(rows[at]);
                }
            }
        });
        clicked
    }
}

#[cfg(test)]
mod tests {
    use super::super::appearance::tests::{app, texts};
    use super::super::nav::{Smart, LAYOUT_CARDS, LAYOUT_THREE};
    use super::super::panes::tests::{button, click, key, memo_state, run, text_at, today};
    use super::super::query::{Combine, Condition, QueryDef};
    use super::super::rules::{RuleDef, Target};
    use super::*;

    fn labels(app: &App, entries: &[Entry], query: &str) -> Vec<String> {
        let _ = app;
        visible(entries, query)
            .into_iter()
            .map(|k| entries[k].label.clone())
            .collect()
    }

    fn text(t: &str) -> Vec<egui::Event> {
        vec![egui::Event::Text(t.into())]
    }

    #[test]
    fn m8_pair_is_one_command_and_new_places_survive_undo() {
        let mut a = app();
        let dest = Dest::Place(ProjectLocation::root(Some(0)));
        assert!(a.revamp_pair_move(&[5], &Dest::Folder(Some(1)), &dest));
        assert_eq!(a.catalog.assignments.get(&5), Some(&1));
        assert_eq!(a.data.notes[5].project, Some(0));
        a.catalog_history(false);
        assert!(!a.catalog.assignments.contains_key(&5));
        assert_eq!(a.data.notes[5].project, None);
        let n = a.catalog.folders.len();
        assert!(a.revamp_create_and_move(&[5], " 새 위치 ", Dest::Folder(None)));
        assert_eq!(a.catalog.assignments.get(&5), Some(&n));
        a.catalog_history(false);
        assert_eq!(a.catalog.folders[n].title, "새 위치");
        assert!(!a.revamp_create_and_move(&[5], "새 위치", Dest::Folder(None)));
        assert!(a.revamp_create_and_move(
            &[5],
            "신규 프로젝트",
            Dest::Place(ProjectLocation::root(None))
        ));
        assert!(a.revamp_create_and_move(&[5], "내부", dest));
        assert!(a.project_note_location(5).folder.is_some());
    }

    #[test]
    fn m8_archive_exclusion_agrees_with_move_and_work_counts() {
        let mut a = app();
        let today = Local::now().date_naive();
        a.catalog
            .nav
            .set_status(0, super::super::nav::ProjectStatus::Archived);
        let before = a.revamp_summary(today).active;
        a.revamp_nav_act(super::super::render::NavAct::SkipArchive);
        let after = a.revamp_summary(today).active;
        assert_eq!(before - after, 2);
        let entries = a.revamp_move_entries(FOLDER_TAB, &[5]);
        assert!(!entries
            .iter()
            .any(|e| matches!(e.dest,Dest::Place(p) if p.project==Some(0))));
        a.catalog.revamp.three[FOLDER_TAB] = true;
        a.catalog.revamp.smart[FOLDER_TAB] = Some(super::super::nav::Smart::Active);
        assert_eq!(a.revamp_projection(today).1.order.len(), after);
    }

    #[test]
    fn m8_body_search_obeys_lock_and_updates_when_edited() {
        let mut a = app();
        a.catalog.nav.views[FOLDER_TAB].body_search = true;
        a.catalog.revamp.query[FOLDER_TAB] = "unique-body".into();
        let today = Local::now().date_naive();
        a.data.notes[1].body = "Unique-Body".into();
        assert!(a.revamp_projection(today).1.order.contains(&1));
        a.data.notes[1].locked = true;
        assert!(!a.revamp_projection(today).1.order.contains(&1));
        a.data.notes[1].locked = false;
        a.data.notes[1].body.clear();
        assert!(!a.revamp_projection(today).1.order.contains(&1));
    }

    #[test]
    fn p01_initials_and_plain_text_find_names() {
        let find = |hay: &str, q: &str| Pattern::new(q).find(hay);
        assert_eq!(find("고객 인터뷰", "ㄱㄱ"), Some(0));
        assert_eq!(find("고객 인터뷰", "ㅇㅌㅂ"), Some("고객 ".len()));
        assert_eq!(
            find("고객 인터뷰", "고ㄱ"),
            Some(0),
            "a syllable and an initial"
        );
        assert_eq!(
            find("고객 인터뷰", "ㄱㅇ"),
            None,
            "the space is a character too"
        );
        assert_eq!(find("고객 인터뷰", "ㄱ ㅇ"), Some("고".len()), "객 인");
        assert_eq!(find("고객 인터뷰", "인터"), Some("고객 ".len()));
        assert_eq!(find("분기 보고서", "ㄲ"), None, "ㄲ is not ㄱ");
        assert_eq!(find("꽃", "ㄲ"), Some(0));
        assert_eq!(find("a / b1", "b1"), Some(4));
        assert_eq!(find("ㄱ자 폴더", "ㄱ자"), Some(0), "a typed jamo in a name");
        assert_eq!(find("짧", "ㅉㅉ"), None, "longer than the text");
        assert!(Pattern::new("").is_empty());
    }

    #[test]
    fn p02_places_in_order_recent_and_suggested_first_hidden_ones_never() {
        let mut app = app();
        // Folder view, memo 5 (unfiled, no project).
        app.revamp_hide_folders(&[4]);
        let entries = app.revamp_move_entries(FOLDER_TAB, &[5]);
        assert_eq!(
            labels(&app, &entries, ""),
            [
                "A",
                "A / B",
                "A / B / B1",
                "A / C",
                "베타",
                "알파",
                "알파 / 알파 하위"
            ],
            "the view's folders (D is hidden) then projects; nothing to unfile"
        );
        assert!(entries.iter().all(|e| !e.here));
        // Memo 1: in folder B and in 알파 / 알파 하위.
        let entries = app.revamp_move_entries(FOLDER_TAB, &[1]);
        assert_eq!(labels(&app, &entries, "")[0], "폴더 분류 해제");
        let here: Vec<&str> = entries
            .iter()
            .filter(|e| e.here)
            .map(|e| e.label.as_str())
            .collect();
        assert_eq!(here, ["A / B", "알파 / 알파 하위"]);
        // The project view puts projects first.
        let entries = app.revamp_move_entries(PROJECT_TAB, &[1]);
        assert_eq!(labels(&app, &entries, "")[0], "프로젝트 미분류로");
        assert!(entries.iter().find(|e| e.label == "A").unwrap().other);
        // Recent destinations lead, newest first; a hidden project is gone.
        app.catalog.nav.note_target(NodeKey::Folder(3));
        app.catalog.nav.note_target(NodeKey::Project(1));
        app.extra.hidden_projects.insert(0);
        let entries = app.revamp_move_entries(FOLDER_TAB, &[5]);
        assert_eq!(
            labels(&app, &entries, ""),
            ["베타", "A / C", "A", "A / B", "A / B / B1"]
        );
        // Typed: own names before parents' names, recent first.
        app.extra.hidden_projects.clear();
        let entries = app.revamp_move_entries(FOLDER_TAB, &[5]);
        assert_eq!(labels(&app, &entries, "b"), ["A / B", "A / B / B1"]);
        // "a" names A itself; the rest match by their parent A, the recent
        // A / C first.
        assert_eq!(
            labels(&app, &entries, "a"),
            ["A", "A / C", "A / B", "A / B / B1"]
        );
        assert_eq!(labels(&app, &entries, "ㅇㅍ"), ["알파", "알파 / 알파 하위"]);
        assert_eq!(labels(&app, &entries, "하위"), ["알파 / 알파 하위"]);
        assert!(labels(&app, &entries, "없는 곳").is_empty());
        // A rule's suggestion comes first, for one memo only.
        app.catalog.m5.add_rule(RuleDef {
            name: "다섯".into(),
            query: QueryDef {
                combine: Combine::All,
                conditions: vec![Condition::Title { text: "5".into() }],
            },
            target: Target {
                folder: Some(3),
                ..Default::default()
            },
            ..Default::default()
        });
        let entries = app.revamp_move_entries(FOLDER_TAB, &[5]);
        assert_eq!(labels(&app, &entries, "")[0], "추천 — 폴더 ‘A / C’");
        assert_eq!(labels(&app, &entries, "c")[0], "추천 — 폴더 ‘A / C’");
        assert!(!app
            .revamp_move_entries(FOLDER_TAB, &[5, 0])
            .iter()
            .any(Entry::suggested));
        // Applying the suggestion files the memo, one undo takes it back.
        let suggestion = entries[0].clone();
        assert!(app.revamp_move_apply(&[5], &suggestion));
        assert_eq!(app.catalog.assignments.get(&5), Some(&3));
        app.catalog_history(false);
        assert_eq!(app.catalog.assignments.get(&5), None);
    }

    #[test]
    fn p03_m_then_typing_and_enter_moves_the_previewed_memo_undoably() {
        let mut app = app();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        run(&mut app, &ctx, 1200., vec![]);
        let out = run(&mut app, &ctx, 1200., vec![]);
        // Clicking memo 5 (unfiled) previews it and focuses the list.
        click(&mut app, &ctx, 1200., text_at(&out, "메모 5"));
        assert_eq!(app.catalog.selected, Some(5));
        let memos = memo_state(&app);
        let mut m = key(egui::Key::M);
        m.push(egui::Event::Text("m".into()));
        run(&mut app, &ctx, 1200., m);
        assert_eq!(
            app.catalog.revamp.picker.as_ref().map(|p| p.ids.clone()),
            Some(vec![5]),
            "M opens it for the previewed memo"
        );
        run(&mut app, &ctx, 1200., vec![]);
        assert!(
            ctx.memory(|m| m.has_focus(field_id())),
            "typing goes to the field"
        );
        assert!(
            app.catalog.revamp.picker.as_ref().unwrap().query.is_empty(),
            "the M is not typed"
        );
        // Initials: ㅂㅌ is 베타.
        run(&mut app, &ctx, 1200., text("ㅂㅌ"));
        let out = run(&mut app, &ctx, 1200., vec![]);
        button(&out, "베타");
        assert_eq!(memo_state(&app), memos, "typing moves nothing");
        run(&mut app, &ctx, 1200., key(egui::Key::Enter));
        assert!(app.catalog.revamp.picker.is_none(), "Enter closes it");
        assert_eq!(app.data.notes[5].project, Some(1));
        assert!(app.toast.contains("‘베타’"), "{}", app.toast);
        assert_eq!(
            app.catalog.nav.targets.first(),
            Some(&NodeKey::Project(1)),
            "a recent destination"
        );
        app.catalog_history(false);
        assert_eq!(memo_state(&app), memos, "Ctrl+Z puts it back");
        // Again, by a folder's path.
        run(&mut app, &ctx, 1200., key(egui::Key::M));
        run(&mut app, &ctx, 1200., vec![]);
        run(&mut app, &ctx, 1200., text("b1"));
        run(&mut app, &ctx, 1200., key(egui::Key::Enter));
        assert_eq!(app.catalog.assignments.get(&5), Some(&2), "filed into B1");
        assert!(app.toast.contains("‘A / B / B1’"), "{}", app.toast);
    }

    #[test]
    fn p04_arrows_choose_escape_and_a_click_outside_close_without_moving() {
        let mut app = app();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let memos = memo_state(&app);
        app.catalog.selected = Some(5);
        app.revamp_open_picker(vec![5]);
        run(&mut app, &ctx, 1200., key(egui::Key::Escape));
        assert!(app.catalog.revamp.picker.is_none(), "Esc closes");
        app.revamp_open_picker(vec![5]);
        run(&mut app, &ctx, 1200., vec![]);
        let at = egui::pos2(5., 790.);
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        run(
            &mut app,
            &ctx,
            1200.,
            vec![egui::Event::PointerMoved(at), press(true)],
        );
        run(&mut app, &ctx, 1200., vec![press(false)]);
        assert!(
            app.catalog.revamp.picker.is_none(),
            "a click outside closes"
        );
        assert_eq!(memo_state(&app), memos);
        // ↓ ↓ Enter: the third place (A / B / B1).
        app.revamp_open_picker(vec![5]);
        run(&mut app, &ctx, 1200., vec![]);
        run(&mut app, &ctx, 1200., key(egui::Key::ArrowDown));
        run(&mut app, &ctx, 1200., key(egui::Key::ArrowDown));
        run(&mut app, &ctx, 1200., key(egui::Key::ArrowUp));
        run(&mut app, &ctx, 1200., key(egui::Key::ArrowDown));
        run(&mut app, &ctx, 1200., key(egui::Key::ArrowDown));
        assert_eq!(app.catalog.revamp.picker.as_ref().unwrap().cursor, 3);
        run(&mut app, &ctx, 1200., key(egui::Key::Enter));
        assert_eq!(app.catalog.assignments.get(&5), Some(&3), "A / C");
    }

    #[test]
    fn p05_the_row_menu_offers_move_for_one_memo_and_for_the_selection() {
        let mut app = app();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        app.catalog.folders[0].open = true;
        let out = run(&mut app, &ctx, 1200., vec![]);
        let row = text_at(&out, "메모 0");
        let secondary = |pressed| egui::Event::PointerButton {
            pos: row,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Default::default(),
        };
        run(
            &mut app,
            &ctx,
            1200.,
            vec![egui::Event::PointerMoved(row), secondary(true)],
        );
        run(&mut app, &ctx, 1200., vec![secondary(false)]);
        let out = run(&mut app, &ctx, 1200., vec![]);
        click(&mut app, &ctx, 1200., button(&out, "이동…").center());
        assert_eq!(
            app.catalog.revamp.picker.as_ref().map(|p| p.ids.clone()),
            Some(vec![0])
        );
        // Clicking a place moves the memo.
        let out = run(&mut app, &ctx, 1200., vec![]);
        click(&mut app, &ctx, 1200., button(&out, "베타").center());
        assert_eq!(
            app.data.notes[0].project,
            Some(1),
            "a project from the folder view"
        );
        assert_eq!(app.catalog.assignments.get(&0), Some(&0), "its folder kept");
        // Selected memos move together into a project folder; one undo.
        app.catalog.selection.active = true;
        app.catalog.selection.items.extend([3, 5]);
        app.catalog.selection_order = vec![3, 5];
        assert_eq!(app.revamp_move_ids(), [3, 5]);
        app.revamp_open_picker(app.revamp_move_ids());
        let entry = app
            .catalog
            .revamp
            .picker
            .as_ref()
            .unwrap()
            .entries
            .iter()
            .find(|e| e.label == "알파 / 알파 하위")
            .cloned()
            .unwrap();
        assert!(app.revamp_move_apply(&[3, 5], &entry));
        for id in [3, 5] {
            assert_eq!(
                app.project_note_location(id),
                ProjectLocation {
                    project: Some(0),
                    folder: Some(0)
                }
            );
        }
        app.catalog_history(false);
        assert_eq!(app.data.notes[3].project, None);
        assert_eq!(app.data.notes[5].project, None);
        // Moving where they already are says so and records nothing.
        let undo = app.catalog.undo.len();
        let entry = app
            .revamp_move_entries(FOLDER_TAB, &[3])
            .into_iter()
            .find(|e| e.here)
            .unwrap();
        assert!(!app.revamp_move_apply(&[3], &entry));
        assert_eq!(app.catalog.undo.len(), undo);
        assert!(app.toast.contains("이미"));
    }

    #[test]
    fn s01_initials_find_titles_groups_and_cards() {
        let mut app = app();
        app.data.notes[3].title = "고객 인터뷰".into();
        app.catalog.revamp.query[FOLDER_TAB] = "ㄱㄱ".into();
        let (_, p) = app.revamp_projection(today());
        assert_eq!(p.order, [3], "ㄱㄱ: 고객 인터뷰 only");
        assert_eq!(p.search_hits, 1);
        // A project by its initials, in the tree and as a card.
        app.catalog.tab = PROJECT_TAB;
        app.catalog.revamp.query[PROJECT_TAB] = "ㅂㅌ".into();
        let (_, p) = app.revamp_projection(today());
        assert_eq!(p.search_hits, 1, "베타 by name");
        assert!(p.order.contains(&2), "베타's memo shows");
        app.catalog.nav.views[PROJECT_TAB].layout = LAYOUT_CARDS;
        let grid = app.revamp_card_grid(today());
        let shown: Vec<usize> = grid.shown().map(|c| c.project).collect();
        assert_eq!(shown, [1]);
        // Nothing found: no hits.
        app.catalog.nav.views[PROJECT_TAB].layout = super::super::nav::LAYOUT_TWO;
        app.catalog.revamp.query[PROJECT_TAB] = "없는 말".into();
        assert_eq!(app.revamp_projection(today()).1.search_hits, 0);
    }

    #[test]
    fn s02_slash_goes_to_the_search_and_is_not_typed() {
        let mut app = app();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        run(&mut app, &ctx, 1200., vec![]);
        let out = run(&mut app, &ctx, 1200., vec![]);
        click(&mut app, &ctx, 1200., text_at(&out, "메모 5"));
        let mut slash = key(egui::Key::Slash);
        slash.push(egui::Event::Text("/".into()));
        run(&mut app, &ctx, 1200., slash);
        run(&mut app, &ctx, 1200., vec![]);
        assert!(ctx.memory(|m| m.has_focus(App::revamp_search_id(FOLDER_TAB))));
        assert!(
            app.catalog.revamp.query[FOLDER_TAB].is_empty(),
            "no slash typed"
        );
        run(&mut app, &ctx, 1200., text("ㄱ"));
        assert_eq!(app.catalog.revamp.query[FOLDER_TAB], "ㄱ");
        // A narrow window opens its search row for it.
        let mut app = super::super::appearance::tests::app();
        let ctx = egui::Context::default();
        run(&mut app, &ctx, 420., vec![]);
        let mut slash = key(egui::Key::Slash);
        slash.push(egui::Event::Text("/".into()));
        run(&mut app, &ctx, 420., slash);
        run(&mut app, &ctx, 420., vec![]);
        assert!(app.catalog.revamp.search_open);
        assert!(ctx.memory(|m| m.has_focus(App::revamp_search_id(FOLDER_TAB))));
    }

    #[test]
    fn s03_nothing_found_by_title_offers_the_body_search() {
        let mut app = app();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        app.data.notes[1].body = "본문에만 있는 말".into();
        app.catalog.revamp.query[FOLDER_TAB] = "본문에만".into();
        run(&mut app, &ctx, 1200., vec![]);
        let out = run(&mut app, &ctx, 1200., vec![]);
        let at = button(&out, "본문에서도 찾기").center();
        click(&mut app, &ctx, 1200., at);
        // Right here: the view and its search stay.
        assert!(app.catalog.nav.views[FOLDER_TAB].body_search);
        assert_eq!(app.catalog.revamp.query[FOLDER_TAB], "본문에만");
        assert!(!app.extra.search_mode);
        let today = Local::now().date_naive();
        assert!(app.revamp_projection(today).1.order.contains(&1));
        // On, or found by title: no offer.
        for (query, bodies) in [("본문에만", true), ("메모 1", false)] {
            app.catalog.nav.views[FOLDER_TAB].body_search = bodies;
            app.catalog.revamp.query[FOLDER_TAB] = query.into();
            run(&mut app, &ctx, 1200., vec![]);
            let out = run(&mut app, &ctx, 1200., vec![]);
            assert!(!super::super::panes::tests::named(&out)
                .iter()
                .any(|(_, l, _)| l.starts_with("본문에서도 찾기")));
        }
    }

    #[test]
    fn s04_memos_away_from_their_group_say_where_they_belong() {
        let mut app = app();
        let ctx = egui::Context::default();
        app.data.notes[2].starred = true;
        app.data.notes[5].starred = true;
        app.catalog.nav.views[FOLDER_TAB].layout = LAYOUT_THREE;
        app.catalog.revamp.smart[FOLDER_TAB] = Some(Smart::Starred);
        run(&mut app, &ctx, 1200., vec![]);
        let out = run(&mut app, &ctx, 1200., vec![]);
        let shown: Vec<String> = texts(&out).into_iter().map(|(t, _)| t).collect();
        assert!(shown.iter().any(|t| t == "B1 · 12.20"), "{shown:?}");
        assert!(shown.iter().any(|t| t == "미분류 · 12.20"), "{shown:?}");
        // A group's own list does not repeat its name.
        app.catalog.revamp.smart[FOLDER_TAB] = None;
        app.catalog.folder_selected = Some(2);
        run(&mut app, &ctx, 1200., vec![]);
        let out = run(&mut app, &ctx, 1200., vec![]);
        let shown: Vec<String> = texts(&out).into_iter().map(|(t, _)| t).collect();
        assert!(!shown.iter().any(|t| t.starts_with("B1 · ")), "{shown:?}");
        // The project view: the project folder's own name.
        app.catalog.tab = PROJECT_TAB;
        app.data.notes[1].starred = true;
        app.catalog.nav.views[PROJECT_TAB].layout = LAYOUT_THREE;
        app.catalog.revamp.smart[PROJECT_TAB] = Some(Smart::Starred);
        run(&mut app, &ctx, 1200., vec![]);
        let out = run(&mut app, &ctx, 1200., vec![]);
        let shown: Vec<String> = texts(&out).into_iter().map(|(t, _)| t).collect();
        assert!(shown.iter().any(|t| t == "알파 하위"), "{shown:?}");
        assert!(shown.iter().any(|t| t == "베타"), "{shown:?}");
    }
}
