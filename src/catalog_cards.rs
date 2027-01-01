//! Project cards (M5-5): the project view as a grid of cards, one per shown
//! project, grouped by project status like the tree. A card carries the
//! project's color, its completion (active and done memos, wiki apart), the
//! overdue count and its first active memos; it is a drop target for memos
//! (the project root) and opens the project in the list. Only the card rows
//! in view are drawn. The numbers are the ones of the tree (M4); nothing
//! here changes memos.
use super::batch::DropTarget;
use super::index::{bucket, Bucket, Index, Location};
use super::nav::{NodeKey, ProjectStatus};
use super::panes::HEADER;
use super::projects::ProjectLocation;
use super::sort::{Effective, SortScope};
use super::*;
use crate::icons::{self, Icon};
use serde::{Deserialize, Serialize};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Density {
    /// Name, status, rate and counts.
    Compact,
    /// With the progress bar, wiki count and three memos.
    #[default]
    Normal,
    /// With five (to ten) memos and the description.
    Detailed,
}

impl Density {
    pub(super) const ALL: [Self; 3] = [Self::Compact, Self::Normal, Self::Detailed];

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Compact => "간결형",
            Self::Normal => "기본형",
            Self::Detailed => "상세형",
        }
    }
}

/// How cards look (workspace data, `m5.cards`).
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct CardSettings {
    pub density: Density,
    /// The narrowest a card may be (pt): 180–400.
    pub width: u16,
    /// Memos a detailed card lists: 5–10.
    pub detail_rows: u8,
    /// A detailed card shows the project description (two lines).
    pub description: bool,
}

impl Default for CardSettings {
    fn default() -> Self {
        Self {
            density: Density::Normal,
            width: 280,
            detail_rows: 5,
            description: true,
        }
    }
}

/// The gap between cards (pt).
pub(super) const CARD_GAP: f32 = 10.;
/// The status header rows of the grid (pt).
pub(super) const HEADER_ROW: f32 = 28.;

/// What a card list shows: the view's (or a host's) filters, folded
/// statuses and group order, the search (lowercase, trimmed) and the card
/// size. The data and the numbers are everyone's.
pub(super) struct CardInputs<'a> {
    pub nav: &'a super::nav::NavPrefs,
    pub query: &'a str,
    pub branch: Option<ProjectBranch>,
    pub settings: CardSettings,
    /// Stands for all that is read of the memos besides the index.
    pub reads: u64,
    /// By memo ID, whether the search is in it (none: looked for here).
    pub found: Option<&'a [bool]>,
}

impl CardSettings {
    pub(super) fn sanitized(mut self) -> Self {
        self.width = self.width.clamp(180, 400);
        self.detail_rows = self.detail_rows.clamp(5, 10);
        self
    }

    /// Memos listed on a card.
    pub(super) fn rows(&self) -> usize {
        match self.density {
            Density::Compact => 0,
            Density::Normal => 3,
            Density::Detailed => usize::from(self.detail_rows),
        }
    }

    /// The (fixed) height of a card with memo rows `row` high: the same
    /// for every card of a density, so the grid is drawn by rows and no
    /// card is clipped.
    pub(super) fn height(&self, row: f32) -> f32 {
        let line = 20.;
        let head = 26.;
        let bar = if self.density == Density::Compact {
            0.
        } else {
            line
        };
        let description = if self.density == Density::Detailed && self.description {
            2. * line
        } else {
            0.
        };
        let memos = self.rows() as f32 * (row + 2.);
        let foot = if self.density == Density::Compact {
            0.
        } else {
            26.
        };
        // Padding, the head, the counts and overdue lines.
        16. + head + bar + 2. * line + description + memos + foot
    }
}

/// Columns for a width: as many cards of at least `min` as fit, 1 to 8.
pub(super) fn columns(width: f32, min: f32) -> usize {
    (((width + CARD_GAP) / (min + CARD_GAP)).floor() as usize).clamp(1, 8)
}

/// One project's card.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Card {
    pub project: usize,
    pub status: ProjectStatus,
    pub favorite: bool,
    /// Whole-project numbers (inner folders included): active, done
    /// (completed, not wiki), wiki, and active overdue memos.
    pub active: usize,
    pub done: usize,
    pub wiki: usize,
    pub overdue: usize,
    /// The first active memos (the project's own order, else 중요 →
    /// 기한 초과 → nearest schedule → newest → ID).
    pub top: Vec<usize>,
    /// Active memos the view's filters and search let through (`top` is
    /// the first of them).
    pub candidates: usize,
    /// The memo list is narrowed by filters or the search: the numbers
    /// above stay the whole project's.
    pub narrowed: bool,
}

impl Card {
    /// Done of active and done memos (wiki apart); `None` when it has none.
    pub(super) fn rate(&self) -> Option<f32> {
        let total = self.active + self.done;
        (total > 0).then(|| self.done as f32 / total as f32)
    }

    /// Active memos the card could list but does not.
    pub(super) fn more(&self) -> usize {
        self.candidates.saturating_sub(self.top.len())
    }
}

/// The grid: status sections (those in use, in status order) with their
/// cards, and whether each is folded.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Grid {
    pub sections: Vec<(ProjectStatus, Vec<Card>, bool)>,
}

impl Grid {
    pub(super) fn cards(&self) -> usize {
        self.sections.iter().map(|(_, c, _)| c.len()).sum()
    }

    /// Status headers show unless every card is 진행 중.
    pub(super) fn headers(&self) -> bool {
        self.sections.len() > 1
            || self
                .sections
                .first()
                .is_some_and(|(s, _, folded)| *folded || *s != ProjectStatus::Active)
    }

    /// The cards drawn (not in a folded status), in grid order.
    pub(super) fn shown(&self) -> impl Iterator<Item = &Card> {
        let headers = self.headers();
        self.sections
            .iter()
            .filter(move |(_, _, folded)| !(headers && *folded))
            .flat_map(|(_, cards, _)| cards)
    }

    /// Only actually listed rows are eligible for range and bulk actions.
    pub(super) fn order(&self) -> Vec<usize> {
        self.shown().flat_map(|c| c.top.iter().copied()).collect()
    }
}

/// One drawn row of the grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum GridRow {
    Header(usize),
    /// Section, first card of the row.
    Cards(usize, usize),
}

/// The rows of the grid for `cols` columns, with each row's top and height.
pub(super) fn grid_rows(grid: &Grid, cols: usize, card: f32) -> Vec<(GridRow, f32, f32)> {
    let mut out = Vec::new();
    let mut y = 0.;
    let headers = grid.headers();
    for (k, (_, cards, folded)) in grid.sections.iter().enumerate() {
        if headers {
            out.push((GridRow::Header(k), y, HEADER_ROW));
            y += HEADER_ROW;
            if *folded {
                continue;
            }
        }
        for first in (0..cards.len()).step_by(cols.max(1)) {
            out.push((GridRow::Cards(k, first), y, card + CARD_GAP));
            y += card + CARD_GAP;
        }
    }
    out
}

impl App {
    /// The default order of a card's memos: 중요, 기한 초과, the nearest
    /// schedule, newest, then by ID.
    fn revamp_card_order(&self, ids: &mut [usize], today: NaiveDate) {
        let notes = &self.data.notes;
        ids.sort_by_key(|&id| {
            let n = &notes[id];
            (
                !n.starred,
                !super::nav::overdue(n, today),
                n.date.map_or(i64::MAX, |d| (d - today).num_days().abs()),
                std::cmp::Reverse(n.created),
                id,
            )
        });
    }

    /// The cards, worked out again only when what they show changed.
    pub(super) fn revamp_card_grid(&mut self, today: NaiveDate) -> Rc<Grid> {
        let index = self.revamp_index();
        let nav = self.catalog.nav.views[PROJECT_TAB].sanitized();
        let query = self.catalog.revamp.query[PROJECT_TAB].trim().to_lowercase();
        let (notes, view) = (&self.data.notes, &mut self.catalog.revamp);
        let bodies = nav.body_search && !query.is_empty();
        let titles = !query.is_empty() || !self.catalog.m5.sort.is_empty();
        let reads = crate::lists::key((
            titles.then(|| view.title_print(notes)),
            view.schedule_print(notes, self.catalog.activity.revision),
            bodies.then(|| view.found.refresh(notes, &query)),
        ));
        let found = std::mem::take(&mut view.found);
        let inputs = CardInputs {
            nav: &nav,
            query: &query,
            branch: self.catalog.project_branch,
            settings: self.catalog.m5.cards.sanitized(),
            reads,
            found: bodies.then_some(found.hits.as_slice()),
        };
        let key = self.revamp_card_key(today, &inputs);
        let known = self.catalog.revamp.cards.as_ref();
        let grid = match known.filter(|(at, _)| *at == key) {
            Some((_, grid)) => grid.clone(),
            None => {
                let grid = Rc::new(self.revamp_cards(&index, today, &inputs));
                self.catalog.revamp.cards = Some((key, grid.clone()));
                grid
            }
        };
        self.catalog.revamp.found = found;
        grid
    }

    /// Everything cards are worked out from: the shared data and `inputs`.
    pub(super) fn revamp_card_key(&self, today: NaiveDate, inputs: &CardInputs) -> u64 {
        let nav = inputs.nav;
        crate::lists::key((
            (
                self.catalog.revamp.index_epoch(),
                inputs.reads,
                self.catalog.m5.revision,
                self.catalog.order_revision,
                self.catalog.nav.revision,
            ),
            &self.catalog.nav.views[PROJECT_TAB].favorites,
            (
                nav.group_sort,
                &nav.fold_status,
                nav.body_search,
                nav.search_scope,
                inputs.branch,
                nav.both_unfiled,
            ),
            (
                nav.period,
                nav.kind,
                nav.schedule,
                nav.starred,
                nav.status,
                nav.sort,
            ),
            // Open memo windows matter to the 스티커 filter only.
            (nav.kind != 0).then(|| self.studio.open_windows()),
            &self.data.projects,
            inputs.settings,
            inputs.query,
            today,
            // A group's own order may read activity times (M5-2, M5-4).
            (!self.catalog.m5.sort.is_empty()).then_some(self.catalog.activity.revision),
        ))
    }

    /// The cards of the project view: the projects the tree shows (not
    /// hidden or deleted; the search on names and memo titles), grouped by
    /// status in the tree's group order, favorites first within a status.
    pub(super) fn revamp_cards(
        &self,
        index: &Index,
        today: NaiveDate,
        inputs: &CardInputs,
    ) -> Grid {
        let tab = PROJECT_TAB;
        let nav = inputs.nav;
        let query = inputs.query;
        // Hangul initials find names too (M5.6).
        let pattern = super::picker::Pattern::new(query);
        let scope = inputs
            .branch
            .filter(|b| !query.is_empty() && nav.search_scope > 0 && *b != ProjectBranch::Unfiled);
        let mut within = HashSet::new();
        if let Some(root) = scope {
            let mut stack = vec![Location::Project(root)];
            while let Some(node) = stack.pop() {
                if within.insert(node) && nav.search_scope == 1 {
                    if let Some(children) = index.children.get(&node) {
                        stack.extend_from_slice(children);
                    }
                }
            }
        }
        let rows = inputs.settings.rows();
        let filters = nav.filtering();
        let open: HashSet<usize> = self.studio.open_windows().into_iter().collect();
        let projects: Vec<usize> = index
            .project_roots
            .iter()
            .filter_map(|l| match l {
                Location::Project(ProjectBranch::Project(p)) => Some(*p),
                _ => None,
            })
            .collect();
        // Every memo of each project (inner folders included).
        let mut members: HashMap<usize, Vec<usize>> = HashMap::new();
        for (&node, group) in &index.groups {
            let Location::Project(branch) = node else {
                continue;
            };
            let project = match branch {
                ProjectBranch::Project(p) => p,
                ProjectBranch::Folder(f) => match self.catalog.project_folders.get(f) {
                    Some(x) => x.project,
                    None => continue,
                },
                ProjectBranch::Unfiled => continue,
            };
            let list = members.entry(project).or_default();
            list.extend(
                group
                    .active
                    .iter()
                    .chain(&group.completed)
                    .chain(&group.wiki),
            );
        }
        let mut cards: Vec<Card> = Vec::new();
        for p in projects {
            if let Some(branch) = scope {
                if self.project_branch_location(branch).and_then(|l| l.project) != Some(p) {
                    continue;
                }
            }
            let ids = members.remove(&p).unwrap_or_default();
            // The search as in the tree: the project by its name, else by
            // the titles of its memos (then only those are listed).
            let name_hit =
                query.is_empty() || pattern.matches(&self.data.projects[p].to_lowercase());
            let in_scope = |id: usize| {
                if scope.is_none() {
                    return true;
                }
                let branch = self
                    .project_note_location(id)
                    .folder
                    .map_or(ProjectBranch::Project(p), ProjectBranch::Folder);
                within.contains(&Location::Project(branch))
            };
            let title_hit = |id: usize| {
                in_scope(id)
                    && match inputs.found {
                        Some(found) => found.get(id) == Some(&true),
                        None => pattern.matches_note(&self.data.notes[id], nav.body_search),
                    }
            };
            if !name_hit && !ids.iter().any(|&id| title_hit(id)) {
                continue;
            }
            let (mut active, mut count, mut done, mut wiki, mut overdue) = (Vec::new(), 0, 0, 0, 0);
            for &id in &ids {
                let n = &self.data.notes[id];
                match bucket(n) {
                    Some(Bucket::Active) => {
                        count += 1;
                        if super::nav::overdue(n, today) {
                            overdue += 1;
                        }
                    }
                    Some(Bucket::Completed) => done += 1,
                    Some(Bucket::Wiki) => wiki += 1,
                    None => continue,
                }
                let in_bucket = nav.only().map_or_else(
                    || bucket(n) == Some(Bucket::Active) || !name_hit,
                    |b| bucket(n) == Some(b),
                );
                if in_bucket
                    && (!filters || nav.passes(n, today, open.contains(&id)))
                    && !nav.both_unfiled
                    && ((name_hit && in_scope(id)) || title_hit(id))
                {
                    active.push(id);
                }
            }
            match self.revamp_effective_sort(SortScope::Project(p)) {
                Effective::View => self.revamp_card_order(&mut active, today),
                e => {
                    active.sort_unstable();
                    self.revamp_apply_sort(&e, &mut active);
                }
            }
            let candidates = active.len();
            active.truncate(rows);
            cards.push(Card {
                project: p,
                status: self.catalog.nav.status(p),
                favorite: self.catalog.nav.is_favorite(tab, NodeKey::Project(p)),
                active: count,
                done,
                wiki,
                overdue,
                top: active,
                candidates,
                narrowed: filters || !name_hit,
            });
        }
        // The tree's group order (M4 그룹 정렬), favorites first.
        let names: HashMap<usize, String> = cards
            .iter()
            .map(|c| (c.project, self.data.projects[c.project].to_lowercase()))
            .collect();
        cards.sort_by(|a, b| {
            let by_group = match nav.group_sort {
                1 => names[&a.project].cmp(&names[&b.project]),
                2 => (b.active + b.done + b.wiki).cmp(&(a.active + a.done + a.wiki)),
                3 => a
                    .rate()
                    .unwrap_or(f32::MAX)
                    .total_cmp(&b.rate().unwrap_or(f32::MAX)),
                _ => std::cmp::Ordering::Equal,
            };
            (!a.favorite)
                .cmp(&!b.favorite)
                .then(by_group)
                .then(a.project.cmp(&b.project))
        });
        let mut grid = Grid::default();
        for status in ProjectStatus::ALL {
            let list: Vec<Card> = cards
                .iter()
                .filter(|c| c.status == status)
                .cloned()
                .collect();
            if !list.is_empty() {
                grid.sections
                    .push((status, list, nav.fold_status.contains(&status.code())));
            }
        }
        grid
    }
}

/// The card layout's code (benchmarks).
#[cfg(test)]
pub(crate) fn bench_cards_layout() -> u8 {
    super::nav::LAYOUT_CARDS
}

#[cfg(test)]
impl App {
    /// Benchmarks: work the grid out from nothing.
    pub(crate) fn bench_card_grid(&mut self) {
        self.catalog.revamp.cards = None;
        self.revamp_card_grid(Local::now().date_naive());
    }

    /// Benchmarks: a density (`Density::ALL` index).
    pub(crate) fn bench_card_density(&mut self, k: usize) {
        self.catalog
            .m5
            .set_cards(|c| c.density = Density::ALL[k.min(2)]);
    }
}

// ── Drawing ───────────────────────────────────────────────────────────────

struct ProjectDrag(usize);

/// What a card asked for this frame.
enum CardAct {
    Status(usize, ProjectStatus),
    List(usize, Option<u8>),
    Open(usize),
    Favorite(usize),
    /// ＋: the card's line for new memos opens (M5.6).
    NewMemo(usize),
    /// Enter on the line: a memo with that title, the line stays.
    Add(usize),
    /// Shift+Enter (or its icon): the memo is made and opens in the preview.
    AddOpen(usize),
    /// Esc, the ✕, or an empty line left: the line closes.
    AddEnd,
    Group(usize, super::panes::GroupAct),
    Fold(ProjectStatus),
}

/// A card's line for new memos (M5.6): the project and what is typed.
pub(super) struct CardAdd {
    pub project: usize,
    pub text: String,
    /// Give the line the keyboard on the next frame.
    pub focus: bool,
}

impl App {
    /// The card layout's left pane: a header and the grid. `scroll`: bring
    /// a memo's card into view (arrow keys, search).
    pub(super) fn revamp_card_area(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        folded: bool,
        scroll: Option<super::revamp::ScrollTo>,
    ) {
        let mut pane = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("catalog_card_pane")
                .max_rect(rect),
        );
        pane.set_clip_rect(rect.intersect(ui.clip_rect()));
        let grid = self.revamp_card_grid(Local::now().date_naive());
        let tone = ui::t(&pane);
        // The filters narrowing the cards' memos (M5.6).
        let (chips, _) = self.revamp_chip_plan(&pane, rect.width() * 0.5);
        let mut chip = None;
        pane.horizontal(|ui| {
            ui.set_height(HEADER);
            ui.label(
                RichText::new(if self.catalog.nav.views[PROJECT_TAB].kanban {
                    format!("프로젝트 {}개 · 제목을 끌면 상태가 바뀌어요", grid.cards())
                } else {
                    format!("프로젝트 카드 {}개", grid.cards())
                })
                .small()
                .color(tone.muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if folded
                    && self.catalog.selected.is_some()
                    && icons::small_icon(ui, Icon::Notes, "미리보기 열기 — 선택한 메모").clicked()
                {
                    self.catalog.revamp.peek = true;
                }
                chip = Self::revamp_draw_chips(ui, &chips);
            });
        });
        if let Some(change) = chip {
            self.revamp_nav_act(change);
        }
        let rest = rect.bottom() - pane.cursor().min.y;
        self.revamp_card_pane(&mut pane, &grid, rest, scroll);
    }

    /// The card grid: only the rows in view are drawn. A card's title (or
    /// its ↗) opens the project's list; "←" in the path line comes back.
    pub(super) fn revamp_card_pane(
        &mut self,
        ui: &mut egui::Ui,
        grid: &Grid,
        height: f32,
        scroll: Option<super::revamp::ScrollTo>,
    ) {
        #[cfg(test)]
        {
            self.catalog.revamp.cards_drawn = 0;
            self.catalog.revamp.card_rects.clear();
        }
        if grid.cards() == 0 {
            self.revamp_cards_empty(ui);
            return;
        }
        let settings = self.catalog.m5.cards.sanitized();
        if self.catalog.nav.views[PROJECT_TAB].kanban {
            let act = self.revamp_kanban(ui, grid, height, &settings, scroll);
            self.revamp_card_action(ui, act);
            return;
        }
        let row = self.catalog.revamp.look.row;
        let width = (ui.available_width() - 4.).max(1.);
        let cols = columns(width, f32::from(settings.width));
        let card_w = ((width - CARD_GAP * (cols as f32 - 1.)) / cols as f32).max(1.);
        let card_h = settings.height(row);
        let rows = grid_rows(grid, cols, card_h);
        let total = rows.last().map_or(0., |(_, y, h)| y + h);
        let mut act = None;
        let mut area = egui::ScrollArea::vertical()
            .id_salt("catalog_cards")
            .max_height(height.max(0.))
            .auto_shrink([false, false]);
        // The card of a memo asked for, when it is out of view.
        if let Some(super::revamp::ScrollTo::Memo(id)) = scroll {
            let target = rows.iter().find_map(|&(row, y, h)| match row {
                GridRow::Cards(k, first) => grid.sections[k]
                    .1
                    .iter()
                    .skip(first)
                    .take(cols)
                    .any(|c| c.top.contains(&id))
                    .then_some((y, h)),
                GridRow::Header(_) => None,
            });
            let state = egui::scroll_area::State::load(
                ui.ctx(),
                ui.make_persistent_id(egui::Id::new("catalog_cards")),
            );
            let offset = state.map_or(0., |s| s.offset.y);
            if let Some((y, h)) = target {
                if y < offset || y + h > offset + height {
                    area = area.vertical_scroll_offset((y - height / 3.).max(0.));
                }
            }
        }
        area.show_viewport(ui, |ui, view| {
            self.catalog_drag_scroll(ui);
            let origin = ui.min_rect().min;
            ui.set_height(total);
            for &(grid_row, y, h) in &rows {
                if y + h < view.min.y || y > view.max.y {
                    continue;
                }
                let top = origin + Vec2::new(0., y);
                match grid_row {
                    GridRow::Header(k) => {
                        let (status, cards, folded) = &grid.sections[k];
                        let rect = egui::Rect::from_min_size(top, Vec2::new(width, HEADER_ROW));
                        if Self::revamp_card_header(ui, rect, *status, cards.len(), *folded) {
                            act = Some(CardAct::Fold(*status));
                        }
                    }
                    GridRow::Cards(k, first) => {
                        let cards = &grid.sections[k].1;
                        for (c, card) in cards.iter().skip(first).take(cols).enumerate() {
                            let rect = egui::Rect::from_min_size(
                                top + Vec2::new(c as f32 * (card_w + CARD_GAP), 0.),
                                Vec2::new(card_w, card_h),
                            );
                            #[cfg(test)]
                            {
                                self.catalog.revamp.cards_drawn += 1;
                                self.catalog.revamp.card_rects.push((card.project, rect));
                            }
                            if let Some(a) = self.revamp_card(ui, rect, card, &settings) {
                                act = Some(a);
                            }
                        }
                    }
                }
            }
        });
        self.revamp_card_action(ui, act);
    }

    fn revamp_kanban(
        &mut self,
        ui: &mut egui::Ui,
        grid: &Grid,
        height: f32,
        settings: &CardSettings,
        scroll: Option<super::revamp::ScrollTo>,
    ) -> Option<CardAct> {
        let mut act = None;
        let w = f32::from(settings.width).max(240.);
        let h = settings.height(self.catalog.revamp.look.row);
        let height = (height - 12.).max(1.);
        let target = match scroll {
            Some(super::revamp::ScrollTo::Memo(id)) => Some(id),
            _ => None,
        };
        let tone = ui::t(ui);
        egui::ScrollArea::horizontal()
            .id_salt("kanban")
            .auto_shrink([false, false])
            .max_height(height)
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    for status in ProjectStatus::ALL {
                        let cards = grid
                            .sections
                            .iter()
                            .find(|(s, _, _)| *s == status)
                            .map_or(&[][..], |(_, cards, _)| cards.as_slice());
                        let folded = self.catalog.nav.views[PROJECT_TAB]
                            .fold_status
                            .contains(&status.code());
                        let (lane, response) =
                            ui.allocate_exact_size(Vec2::new(w + 12., height), Sense::hover());
                        let hover = response.dnd_hover_payload::<ProjectDrag>().is_some();
                        ui.painter().rect_filled(
                            lane,
                            6.,
                            if hover { tone.accent_soft } else { tone.field },
                        );
                        if let Some(project) = response.dnd_release_payload::<ProjectDrag>() {
                            if self.catalog.nav.status(project.0) != status {
                                act = Some(CardAct::Status(project.0, status));
                            }
                        }
                        let mut column = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(lane.shrink(6.))
                                .id_salt(("lane", status.code()))
                                .layout(egui::Layout::top_down(egui::Align::LEFT)),
                        );
                        column.set_clip_rect(ui.clip_rect().intersect(lane));
                        let (header, _) =
                            column.allocate_exact_size(Vec2::new(w, HEADER_ROW), Sense::hover());
                        if Self::revamp_card_header(
                            &mut column,
                            header,
                            status,
                            cards.len(),
                            folded,
                        ) {
                            act = Some(CardAct::Fold(status));
                        }
                        if folded {
                            continue;
                        }
                        if cards.is_empty() {
                            column.label(
                                RichText::new("여기에 끌어 놓으세요")
                                    .small()
                                    .color(tone.muted),
                            );
                            continue;
                        }
                        let mut list = egui::ScrollArea::vertical()
                            .id_salt("projects")
                            .auto_shrink([false, false]);
                        if let Some(pos) =
                            target.and_then(|id| cards.iter().position(|c| c.top.contains(&id)))
                        {
                            column.scroll_to_rect(header, Some(egui::Align::Center));
                            list = list.vertical_scroll_offset(
                                pos as f32 * (h + column.spacing().item_spacing.y),
                            );
                        }
                        list.show_rows(&mut column, h, cards.len(), |ui, range| {
                            for card in &cards[range] {
                                let (rect, _) =
                                    ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
                                if !ui.is_rect_visible(rect) {
                                    continue;
                                }
                                #[cfg(test)]
                                {
                                    self.catalog.revamp.cards_drawn += 1;
                                    self.catalog.revamp.card_rects.push((card.project, rect));
                                }
                                if let Some(a) = self.revamp_card(ui, rect, card, settings) {
                                    act = Some(a);
                                }
                            }
                        });
                    }
                });
            });
        act
    }

    fn revamp_card_action(&mut self, ui: &mut egui::Ui, act: Option<CardAct>) {
        match act {
            Some(CardAct::Status(p, status)) => self.revamp_set_status(p, status),
            Some(CardAct::List(p, status)) => {
                self.revamp_remember();
                self.revamp_open_card(p);
                self.revamp_nav_mut().descendants = true;
                if let Some(status) = status {
                    self.catalog.revamp.query[PROJECT_TAB].clear();
                    self.revamp_nav_act(super::render::NavAct::ClearFilters);
                    self.revamp_nav_mut().status = status;
                }
            }
            Some(CardAct::Open(p)) => self.revamp_open_card(p),
            Some(CardAct::Favorite(p)) => self.revamp_toggle_favorite(NodeKey::Project(p)),
            Some(CardAct::NewMemo(p)) => {
                let state = &mut self.catalog.revamp;
                if let Some(prev) = state.card_add.take() {
                    if !prev.text.is_empty() {
                        state.card_drafts.insert(prev.project, prev.text);
                    }
                }
                state.card_add = Some(CardAdd {
                    project: p,
                    text: state.card_drafts.remove(&p).unwrap_or_default(),
                    focus: true,
                });
            }
            Some(CardAct::Add(p)) => {
                if let Some(add) = self.catalog.revamp.card_add.as_mut() {
                    let title = std::mem::take(&mut add.text).trim().to_string();
                    add.focus = true;
                    self.revamp_quick_project_memo(ProjectLocation::root(Some(p)), &title);
                    self.toast = format!(
                        "‘{}’에 ‘{title}’ 추가 · 이어서 입력하거나 Esc",
                        self.data.projects.get(p).cloned().unwrap_or_default()
                    );
                }
            }
            Some(CardAct::AddOpen(p)) => {
                let title = self
                    .catalog
                    .revamp
                    .card_add
                    .take()
                    .map(|add| add.text.trim().to_string())
                    .unwrap_or_default();
                self.revamp_pick_project(p);
                let id = self.revamp_new_project_memo();
                self.catalog.revamp.card_preview = Some(id);
                if !title.is_empty() {
                    self.data.notes[id].title = title;
                }
            }
            Some(CardAct::AddEnd) => self.catalog.revamp.card_add = None,
            Some(CardAct::Group(p, a)) => {
                let ctx = ui.ctx().clone();
                self.revamp_group_act(&ctx, Location::Project(ProjectBranch::Project(p)), a);
            }
            Some(CardAct::Fold(status)) => {
                let nav = self.revamp_nav_mut();
                if let Some(at) = nav.fold_status.iter().position(|&c| c == status.code()) {
                    nav.fold_status.remove(at);
                } else {
                    nav.fold_status.push(status.code());
                }
            }
            None => {}
        }
    }

    /// A status header of the grid; returns whether it was clicked (fold).
    fn revamp_card_header(
        ui: &mut egui::Ui,
        rect: egui::Rect,
        status: ProjectStatus,
        count: usize,
        folded: bool,
    ) -> bool {
        let r = ui.interact(
            rect,
            ui.id().with(("card_status", status.code())),
            Sense::click(),
        );
        let label = format!("{} {count}", status.title());
        r.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::CollapsingHeader, true, !folded, &label)
        });
        let tone = ui::t(ui);
        if r.hovered() || r.has_focus() {
            ui.painter().rect_filled(rect, 4., tone.hover);
        }
        icons::paint_icon(
            ui.painter(),
            egui::Rect::from_center_size(
                egui::pos2(rect.left() + 10., rect.center().y),
                Vec2::splat(14.),
            ),
            if folded {
                Icon::ChevronRight
            } else {
                Icon::ChevronDown
            },
            tone.muted,
        );
        ui.painter().text(
            egui::pos2(rect.left() + 22., rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(13.),
            tone.ink,
        );
        r.on_hover_text(if folded { "펼치기" } else { "접기" })
            .clicked()
    }

    /// Nothing to show: say why and keep the ways back (search, the
    /// project manager, the tree).
    fn revamp_cards_empty(&mut self, ui: &mut egui::Ui) {
        let searching = !self.catalog.revamp.query[PROJECT_TAB].trim().is_empty();
        ui.add_space(16.);
        ui::hint(
            ui,
            if searching {
                "검색에 맞는 프로젝트가 없어요"
            } else {
                "보이는 프로젝트가 없어요 · 숨기거나 지운 프로젝트는 카드로 보이지 않아요"
            },
        );
        ui.horizontal(|ui| {
            if searching && icons::icon_button(ui, Icon::Close, "검색 지우기").clicked() {
                self.catalog.revamp.query[PROJECT_TAB].clear();
            }
            if searching
                && !self.catalog.nav.views[PROJECT_TAB].body_search
                && icons::icon_button(ui, Icon::Search, "본문에서도 찾기").clicked()
            {
                self.revamp_nav_act(super::render::NavAct::BodySearch);
            }
            if icons::icon_button(
                ui,
                Icon::ProjectManage,
                "프로젝트 관리 — 숨긴 프로젝트 다시 표시",
            )
            .clicked()
            {
                self.extra.project_manager = true;
            }
            if icons::icon_button(ui, Icon::SplitView, "트리 보기로").clicked() {
                self.revamp_nav_mut().layout = super::nav::LAYOUT_TWO;
            }
        });
    }

    /// The project view shows cards.
    pub(super) fn revamp_cards_shown(&self) -> bool {
        // No copy of the view settings: an unknown layout is never cards.
        self.catalog.tab == PROJECT_TAB
            && self.catalog.nav.views[PROJECT_TAB].layout == super::nav::LAYOUT_CARDS
    }

    /// What the view works on: in the card layout, the cards' memos are
    /// the visible ones (selection, preview, arrow keys).
    pub(super) fn revamp_view_projection(
        &mut self,
        today: NaiveDate,
    ) -> (Rc<Index>, Rc<super::revamp::Projection>) {
        let (index, projection) = self.revamp_projection(today);
        if !self.revamp_cards_shown() {
            return (index, projection);
        }
        let grid = self.revamp_card_grid(today);
        if let Some((seen, p)) = &self.catalog.revamp.card_projection {
            if Rc::ptr_eq(seen, &grid) {
                return (index, p.clone());
            }
        }
        let p = Rc::new(super::revamp::Projection {
            order: grid.order(),
            ..Default::default()
        });
        self.catalog.revamp.card_projection = Some((grid, p.clone()));
        (index, p)
    }

    /// The project of a card becomes the selected group (as the tree's
    /// name click does).
    fn revamp_pick_project(&mut self, p: usize) {
        self.catalog.project_branch = Some(ProjectBranch::Project(p));
        self.catalog.revamp.smart[PROJECT_TAB] = None;
        self.catalog.revamp.mine[PROJECT_TAB] = None;
    }

    /// Open a project from its card: the three-pane list of the project,
    /// with the way back to the cards in the path line.
    pub(super) fn revamp_open_card(&mut self, p: usize) {
        self.revamp_pick_project(p);
        self.catalog.revamp.card_return = true;
        self.catalog.revamp.peek = false;
        self.revamp_nav_mut().layout = super::nav::LAYOUT_THREE;
    }

    /// Back to the cards (their scroll is kept by the grid's scroll area).
    /// A smart scope chosen meanwhile is let go: cards show projects.
    pub(super) fn revamp_back_to_cards(&mut self) {
        self.catalog.revamp.card_return = false;
        self.catalog.revamp.peek = false;
        self.catalog.revamp.smart[PROJECT_TAB] = None;
        self.catalog.revamp.mine[PROJECT_TAB] = None;
        self.revamp_nav_mut().layout = super::nav::LAYOUT_CARDS;
    }

    /// The color edge of a card: the project's color, else the theme's line.
    pub(super) fn revamp_card_color(&self, ui: &egui::Ui, p: usize) -> egui::Color32 {
        let mark = |c| super::style::mark(super::style::rgb(c), ui::t(ui).bg);
        self.revamp_branch_color(ProjectBranch::Project(p))
            .map_or(ui::t(ui).line_strong, mark)
    }

    /// A card's line for new memos in its foot (right to left): ✕, the
    /// preview icon, then the field. Enter adds a memo and keeps the line;
    /// Shift+Enter makes it and opens it; Esc or an empty Enter closes.
    fn revamp_card_add_line(&mut self, bar: &mut egui::Ui, p: usize) -> Option<CardAct> {
        let mut act = None;
        if icons::small_icon(bar, Icon::Close, "그만 넣기 — Esc").clicked() {
            act = Some(CardAct::AddEnd);
        }
        if icons::small_icon(bar, Icon::Notes, "만들고 미리보기에서 쓰기 — Shift+Enter").clicked()
        {
            act = Some(CardAct::AddOpen(p));
        }
        let add = self.catalog.revamp.card_add.as_mut()?;
        let r = bar.add_sized(
            [bar.available_width().max(40.), 22.],
            egui::TextEdit::singleline(&mut add.text)
                .id(egui::Id::new(("card_add", p)))
                .hint_text("할 일 — Enter로 추가"),
        );
        if std::mem::take(&mut add.focus) {
            r.request_focus();
        }
        if act.is_some() || !(r.has_focus() || r.lost_focus()) {
            return act;
        }
        let line = bar.max_rect();
        let (enter, shift, escape, pressed_here) = bar.input(|i| {
            // Shift as the key event carries it.
            let shifted = i.events.iter().any(|e| {
                matches!(e, egui::Event::Key { key: egui::Key::Enter, pressed: true, modifiers, .. }
                    if modifiers.shift)
            });
            (
                i.key_pressed(egui::Key::Enter),
                shifted || i.modifiers.shift,
                i.key_pressed(egui::Key::Escape),
                i.pointer.press_origin().is_some_and(|p| line.contains(p)),
            )
        });
        let empty = add.text.trim().is_empty();
        if escape {
            Some(CardAct::AddEnd)
        } else if enter && shift {
            Some(CardAct::AddOpen(p))
        } else if enter {
            Some(if empty {
                CardAct::AddEnd
            } else {
                CardAct::Add(p)
            })
        } else if r.lost_focus() && empty && !pressed_here {
            // Left empty for somewhere else (its own icons keep it).
            Some(CardAct::AddEnd)
        } else {
            None
        }
    }

    /// One card. Each control does one thing; the card is a drop target
    /// for memos (to the project root).
    fn revamp_card(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        card: &Card,
        settings: &CardSettings,
    ) -> Option<CardAct> {
        let p = card.project;
        let tone = ui::t(ui);
        // The project or one of its folders is the selected group.
        let selected = match self.catalog.project_branch {
            Some(ProjectBranch::Project(q)) => q == p,
            Some(ProjectBranch::Folder(f)) => self
                .catalog
                .project_folders
                .get(f)
                .is_some_and(|x| x.project == p),
            _ => false,
        };
        let mut act = None;
        ui.painter().rect(
            rect,
            8.,
            if selected { tone.accent_soft } else { tone.bg },
            Stroke::new(1.0_f32, if selected { ui::accent(ui) } else { tone.line }),
            egui::StrokeKind::Inside,
        );
        let edge = self.revamp_card_color(ui, p);
        ui.painter().rect_filled(
            egui::Rect::from_min_size(
                rect.min + Vec2::new(2., 8.),
                Vec2::new(4., (rect.height() - 16.).max(0.)),
            ),
            2.,
            edge,
        );
        self.catalog_batch_drop(
            ui,
            rect,
            DropTarget::Project(ProjectLocation::root(Some(p))),
        );
        let inner = rect.shrink2(Vec2::new(12., 8.));
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("card", p))
                .max_rect(inner)
                .layout(egui::Layout::top_down(egui::Align::LEFT)),
        );
        child.set_clip_rect(inner.intersect(ui.clip_rect()));
        let ui = &mut child;
        ui.spacing_mut().item_spacing.y = 2.;
        let name = self.data.projects[p].clone();
        let head = egui::Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), 28.));
        ui.allocate_rect(head, Sense::hover());
        // ☆ ⋯ at the right edge, the name in the rest (cut to one line).
        let mut icons_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(head)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        icons_ui.spacing_mut().item_spacing.x = 2.;
        let (_, picked) = icons::icon_menu_button(
            &mut icons_ui,
            Icon::More,
            "프로젝트 메뉴",
            true,
            "",
            |ui| {
                self.list_create_items(ui, Place::Project(ProjectBranch::Project(p), false));
                ui.separator();
                let group = Location::Project(ProjectBranch::Project(p));
                let act = self.revamp_group_menu(ui, group);
                if icons::menu_item(ui, Icon::Edit, "이름 바꾸기", None).clicked() {
                    ui.close_menu();
                    return Some(super::panes::GroupAct::Rename);
                }
                ui.separator();
                if icons::menu_item(ui, Icon::Trash, "삭제", None).clicked() {
                    ui.close_menu();
                    return Some(super::panes::GroupAct::Delete);
                }
                act
            },
        );
        if let Some(Some(a)) = picked {
            act = Some(CardAct::Group(p, a));
        }
        if icons::toggle_icon(
            &mut icons_ui,
            Icon::Star,
            if card.favorite {
                "즐겨찾기 해제"
            } else {
                "즐겨찾기"
            },
            card.favorite,
        )
        .clicked()
        {
            act = Some(CardAct::Favorite(p));
        }
        let name_rect = egui::Rect::from_min_max(
            head.min,
            egui::pos2(
                (icons_ui.min_rect().left() - 4.).max(head.left() + 20.),
                head.bottom(),
            ),
        );
        let mut name_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(name_rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        let board = self.catalog.nav.views[PROJECT_TAB].kanban;
        let title = name_ui
            .add(
                egui::Label::new(RichText::new(&name).strong())
                    .truncate()
                    .sense(if board {
                        Sense::click_and_drag()
                    } else {
                        Sense::click()
                    }),
            )
            .on_hover_text(format!(
                "{name} — {} · 누르면 이 프로젝트의 메모 목록{}",
                card.status.title(),
                if board {
                    " · 다른 열로 끌면 상태가 바뀌어요"
                } else {
                    ""
                }
            ));
        title.context_menu(|ui| {
            self.list_create_items(ui, Place::Project(ProjectBranch::Project(p), false))
        });
        if board {
            title.dnd_set_drag_payload(ProjectDrag(p));
        }
        if title.clicked() {
            act = Some(CardAct::Open(p));
        }
        let percent = card
            .rate()
            .map_or_else(|| "—".to_string(), |r| format!("{:.0}%", r * 100.));
        if settings.density != Density::Compact {
            ui.horizontal(|ui| {
                ui.set_height(18.);
                ui.label(RichText::new(&percent).small());
                let (bar, _) = ui.allocate_exact_size(
                    Vec2::new((ui.available_width() - 2.).max(10.), 6.),
                    Sense::hover(),
                );
                ui.painter().rect_filled(bar, 3., tone.line);
                if let Some(rate) = card.rate() {
                    ui.painter().rect_filled(
                        egui::Rect::from_min_size(
                            bar.min,
                            Vec2::new(bar.width() * rate, bar.height()),
                        ),
                        3.,
                        ui::accent(ui),
                    );
                }
            });
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.;
            if settings.density == Density::Compact {
                ui.label(RichText::new(&percent).small());
            }
            for (name, count, status) in [
                ("미완료", card.active, 1),
                ("완료", card.done, 2),
                ("위키", card.wiki, 3),
            ] {
                if ui
                    .link(RichText::new(format!("{name} {count}")).small())
                    .on_hover_text("안쪽 폴더까지 모두 목록으로 열기")
                    .clicked()
                {
                    act = Some(CardAct::List(p, Some(status)));
                }
            }
        });
        ui.label(
            RichText::new(format!("기한 초과 {}", card.overdue))
                .small()
                .color(if card.overdue > 0 {
                    ui.visuals().error_fg_color
                } else {
                    tone.muted
                }),
        );
        if settings.density == Density::Detailed && settings.description {
            let text = self
                .catalog
                .nav
                .group_note(NodeKey::Project(p))
                .map(|n| n.text.trim().to_string())
                .unwrap_or_default();
            let (area, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 38.), Sense::hover());
            if !text.is_empty() {
                let mut job = egui::text::LayoutJob::simple(
                    text,
                    egui::FontId::proportional(12.),
                    tone.muted,
                    area.width(),
                );
                job.wrap.max_rows = 2;
                job.wrap.break_anywhere = true;
                let galley = ui.fonts(|f| f.layout_job(job));
                ui.painter().galley(area.min, galley, tone.muted);
            }
        }
        for &id in &card.top {
            self.project_tree_memo(ui, id, 0);
        }
        if settings.density != Density::Compact {
            let foot =
                egui::Rect::from_min_max(egui::pos2(inner.left(), inner.bottom() - 24.), inner.max);
            let mut bar = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(foot)
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
            );
            bar.spacing_mut().item_spacing.x = 2.;
            if self
                .catalog
                .revamp
                .card_add
                .as_ref()
                .is_some_and(|add| add.project == p)
            {
                return self.revamp_card_add_line(&mut bar, p).or(act);
            }
            if icons::small_icon(&mut bar, Icon::Detach, "프로젝트 열기 — 메모 목록으로").clicked()
            {
                act = Some(CardAct::Open(p));
            }
            let add = icons::small_icon(&mut bar, Icon::Plus, "이 프로젝트에 새 메모");
            let mut add_clicked = add.clicked();
            if let Some(draft) = self.catalog.revamp.card_drafts.get(&p) {
                // A title begun here waits.
                let dot = add.rect.right_top() + Vec2::new(-5., 5.);
                bar.painter().circle_filled(dot, 3., ui::accent(&bar));
                add_clicked |= add
                    .on_hover_text(format!("쓰다 만 제목: {draft}"))
                    .clicked();
            }
            if add_clicked {
                act = Some(CardAct::NewMemo(p));
            }
            if card.more() > 0 || card.narrowed {
                bar.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let mut text = String::new();
                    if card.more() > 0 {
                        text = format!("+{}개", card.more());
                    }
                    if card.narrowed {
                        text = format!("{text} 표시 범위").trim().to_string();
                    }
                    if ui
                        .link(RichText::new(text).small().color(tone.muted))
                        .on_hover_text(if card.narrowed {
                            "필터·검색에 맞는 메모만 나열해요 (위 숫자는 프로젝트 전체)"
                        } else {
                            "카드에 보이지 않는 메모까지 목록으로 보기"
                        })
                        .clicked()
                    {
                        act = Some(CardAct::List(p, None));
                    }
                });
            }
        }
        act
    }
}

#[cfg(test)]
mod pure_tests {
    use super::*;

    #[test]
    fn columns_follow_the_width_one_to_eight() {
        assert_eq!(columns(100., 280.), 1);
        assert_eq!(columns(570., 280.), 2);
        assert_eq!(columns(569., 280.), 1);
        assert_eq!(columns(5000., 180.), 8);
    }

    #[test]
    fn densities_have_fixed_heights() {
        let mut s = CardSettings::default();
        let normal = s.height(26.);
        s.density = Density::Compact;
        assert!(s.height(26.) < normal);
        s.density = Density::Detailed;
        assert!(s.height(26.) > normal);
        s.detail_rows = 10;
        let ten = s.height(26.);
        s.detail_rows = 5;
        assert!(ten > s.height(26.));
        let odd = CardSettings {
            width: 50,
            detail_rows: 99,
            ..s
        }
        .sanitized();
        assert_eq!((odd.width, odd.detail_rows), (180, 10));
    }
}

#[cfg(test)]
mod tests {
    use super::super::appearance::tests::app;
    use super::super::nav::{LAYOUT_CARDS, LAYOUT_THREE, LAYOUT_TWO};
    use super::super::revamp::Row;
    use super::super::sort::{SortField, SortKey, SortPolicy};
    use super::super::style::ProjectColorCommands;
    use super::*;
    use egui::accesskit::Role;

    fn today() -> NaiveDate {
        Local::now().date_naive()
    }

    fn add(app: &mut App, title: &str, loc: ProjectLocation, change: impl Fn(&mut Note)) -> usize {
        let id = app.data.notes.len();
        let mut n = Note::new(title, None, id);
        n.created = today().and_hms_opt(9, 0, 0).unwrap() - chrono::Duration::days(id as i64);
        change(&mut n);
        app.data.notes.push(n);
        app.place_project_note(id, loc);
        id
    }

    /// 알파: memos 0 (중요) and 1 (in its folder) dated today, 6 overdue —
    /// three active — two completed and four wiki memos (two in its
    /// folder). 베타: memo 2. The project view in cards.
    fn fixture() -> App {
        let mut app = app();
        app.catalog.tab = PROJECT_TAB;
        app.data.notes[0].starred = true;
        for id in 0..3 {
            app.data.notes[id].date = Some(today());
        }
        let root = ProjectLocation::root(Some(0));
        let inner = ProjectLocation {
            project: Some(0),
            folder: Some(0),
        };
        add(&mut app, "기한 지난", root, |n| {
            n.date = Some(today() - chrono::Duration::days(3))
        });
        for k in 0..2 {
            add(&mut app, &format!("끝난 {k}"), root, |n| n.done = true);
        }
        for k in 0..4 {
            add(
                &mut app,
                &format!("위키 {k}"),
                if k < 2 { root } else { inner },
                |n| n.wiki = true,
            );
        }
        app.catalog.nav.views[PROJECT_TAB].layout = LAYOUT_CARDS;
        app
    }

    fn card(app: &mut App, p: usize) -> Card {
        let grid = app.revamp_card_grid(today());
        grid.sections
            .iter()
            .flat_map(|(_, cards, _)| cards)
            .find(|c| c.project == p)
            .cloned()
            .unwrap_or_else(|| panic!("no card for {p}"))
    }

    fn run(
        app: &mut App,
        ctx: &egui::Context,
        width: f32,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(width, 800.),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.catalog_ui(ui));
            },
        )
    }

    fn named(out: &egui::FullOutput) -> Vec<(Role, String, egui::Rect)> {
        let update = out
            .platform_output
            .accesskit_update
            .as_ref()
            .expect("accesskit is on");
        update
            .nodes
            .iter()
            .map(|(_, node)| {
                let b = node.bounds().unwrap_or_default();
                (
                    node.role(),
                    node.label().unwrap_or_default().to_string(),
                    egui::Rect::from_min_max(
                        egui::pos2(b.x0 as f32, b.y0 as f32),
                        egui::pos2(b.x1 as f32, b.y1 as f32),
                    ),
                )
            })
            .collect()
    }

    /// The control labelled `label`, or else the text, on the card of
    /// project `p`.
    fn on_card(app: &App, out: &egui::FullOutput, p: usize, label: &str) -> egui::Rect {
        let card = app
            .catalog
            .revamp
            .card_rects
            .iter()
            .find(|(q, _)| *q == p)
            .map(|(_, r)| *r)
            .expect("the card is drawn");
        named(out)
            .into_iter()
            .map(|(_, l, r)| (l, r))
            .chain(super::super::appearance::tests::texts(out))
            .find(|(l, r)| l == label && card.contains_rect(*r))
            .map(|(_, r)| r)
            .unwrap_or_else(|| panic!("no ‘{label}’ on the card of {p}"))
    }

    fn press(at: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        }
    }

    fn click(app: &mut App, ctx: &egui::Context, width: f32, at: egui::Pos2) -> egui::FullOutput {
        run(
            app,
            ctx,
            width,
            vec![egui::Event::PointerMoved(at), press(at, true)],
        );
        run(app, ctx, width, vec![press(at, false)]);
        run(app, ctx, width, vec![])
    }

    fn started(app: &mut App, width: f32) -> (egui::Context, egui::FullOutput) {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        run(app, &ctx, width, vec![]);
        let out = run(app, &ctx, width, vec![]);
        (ctx, out)
    }

    /// What cards must never change: each memo's state and both places.
    type MemoState = (
        bool,
        bool,
        Option<usize>,
        Option<usize>,
        Option<NaiveDate>,
        bool,
    );

    fn memo_state(app: &App) -> Vec<MemoState> {
        app.data
            .notes
            .iter()
            .enumerate()
            .map(|(id, n)| {
                (
                    n.done,
                    n.wiki,
                    n.project,
                    app.catalog.assignments.get(&id).copied(),
                    n.date,
                    n.starred,
                )
            })
            .collect()
    }

    /// Writes a synthetic workspace with cards for looking at the real
    /// window (`OHMEMOJANG_DEMO_DATA`: its data folder). Never the user's.
    #[test]
    #[ignore]
    fn demo_workspace() {
        let Some(dir) = std::env::var_os("OHMEMOJANG_DEMO_DATA") else {
            return;
        };
        let mut app = fixture();
        app.data.projects[0] = "웹사이트 개편 — 디자인 시스템과 랜딩 페이지 전면 재작업".into();
        app.data.projects[1] = "분기 보고서".into();
        let more = [
            ("고객 인터뷰", 5, ProjectStatus::Active),
            ("채용", 3, ProjectStatus::Active),
            ("사내 행사", 6, ProjectStatus::Waiting),
            ("데이터 이전", 4, ProjectStatus::Hold),
            ("작년 실험", 2, ProjectStatus::Archived),
        ];
        for (name, memos, status) in more {
            let p = app.data.projects.len();
            app.data.projects.push(name.into());
            for m in 0..memos {
                add(
                    &mut app,
                    &format!("{name} 할 일 {}", m + 1),
                    ProjectLocation::root(Some(p)),
                    |n| {
                        n.done = m % 3 == 2;
                        n.starred = m == 0;
                        n.date = (m == 1).then(|| today() - chrono::Duration::days(2));
                    },
                );
            }
            app.catalog.nav.set_status(p, status);
        }
        app.catalog.set_project_color(0, Some([66, 133, 244]));
        app.catalog.set_project_color(2, Some([234, 67, 53]));
        app.catalog.set_project_color(3, Some([52, 168, 83]));
        app.catalog.nav.views[PROJECT_TAB].fold_status.clear();
        let dir = std::path::PathBuf::from(dir);
        assert!(dir.is_absolute(), "use an absolute demo path");
        std::fs::create_dir_all(&dir).unwrap();
        assert!(
            std::fs::read_dir(&dir).unwrap().next().is_none(),
            "demo directory must be empty"
        );
        app.prefs.data_path = dir.display().to_string();
        app.autosave(0., true);
        assert!(app.saving.error.is_empty(), "{}", app.saving.error);
    }

    #[test]
    fn m55_r1_a_new_memo_from_a_card_keeps_the_preview() {
        let mut app = fixture();
        let (ctx, out) = started(&mut app, 1300.);
        let plus = on_card(&app, &out, 0, "이 프로젝트에 새 메모");
        let count = app.data.notes.len();
        // ＋ opens the card's line (M5.6); its preview icon makes the memo
        // to be written in the preview, as ＋ did before.
        let out = click(&mut app, &ctx, 1300., plus.center());
        let open = on_card(&app, &out, 0, "만들고 미리보기에서 쓰기 — Shift+Enter");
        click(&mut app, &ctx, 1300., open.center());
        run(&mut app, &ctx, 1300., vec![]);
        assert_eq!(
            app.catalog.selected,
            Some(count),
            "the new memo keeps the preview"
        );
    }

    fn key_event(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn m56_a_cards_line_adds_memos_one_after_another() {
        let mut app = fixture();
        let (ctx, out) = started(&mut app, 1300.);
        let plus = on_card(&app, &out, 1, "이 프로젝트에 새 메모");
        let count = app.data.notes.len();
        let selected = app.catalog.selected;
        let line = egui::Id::new(("card_add", 1_usize));
        click(&mut app, &ctx, 1300., plus.center());
        assert!(ctx.memory(|m| m.has_focus(line)), "the line takes the keys");
        assert_eq!(app.data.notes.len(), count, "nothing made yet");
        for (k, title) in ["할 일 하나", "할 일 둘"].into_iter().enumerate() {
            run(&mut app, &ctx, 1300., vec![egui::Event::Text(title.into())]);
            let none = egui::Modifiers::NONE;
            run(
                &mut app,
                &ctx,
                1300.,
                vec![key_event(egui::Key::Enter, none)],
            );
            run(&mut app, &ctx, 1300., vec![]);
            let id = count + k;
            assert_eq!(app.data.notes.len(), id + 1);
            assert_eq!(app.data.notes[id].title, title);
            assert_eq!(
                app.project_note_location(id),
                ProjectLocation::root(Some(1))
            );
            assert!(!app.studio.windows.contains_key(&id), "no window opens");
            assert!(ctx.memory(|m| m.has_focus(line)), "the line stays");
        }
        assert_eq!(app.catalog.selected, selected, "the preview is left alone");
        // An empty Enter (or Esc) closes it.
        run(
            &mut app,
            &ctx,
            1300.,
            vec![key_event(egui::Key::Enter, egui::Modifiers::NONE)],
        );
        assert!(app.catalog.revamp.card_add.is_none());
        // Shift+Enter makes the memo and opens it in the preview.
        let out = run(&mut app, &ctx, 1300., vec![]);
        let plus = on_card(&app, &out, 1, "이 프로젝트에 새 메모").center();
        click(&mut app, &ctx, 1300., plus);
        run(
            &mut app,
            &ctx,
            1300.,
            vec![egui::Event::Text("길게 쓸 일".into())],
        );
        run(
            &mut app,
            &ctx,
            1300.,
            vec![key_event(egui::Key::Enter, egui::Modifiers::SHIFT)],
        );
        let id = count + 2;
        assert_eq!(app.data.notes[id].title, "길게 쓸 일");
        assert_eq!(app.catalog.selected, Some(id));
        assert!(app.catalog.revamp.card_add.is_none());
    }

    #[test]
    fn m55_r2_cards_ordered_by_access_follow_an_access() {
        let mut app = fixture();
        app.catalog.m5.set_policy(
            SortScope::Project(0),
            SortPolicy::Auto {
                keys: vec![SortKey {
                    field: SortField::Accessed,
                    descending: true,
                }],
            },
        );
        let before = card(&mut app, 0).top;
        app.revamp_touch_access(1, 0.);
        let after = card(&mut app, 0).top;
        assert_eq!(after.first(), Some(&1), "{before:?} → {after:?}");
    }

    #[test]
    fn m55_r3_the_grid_scrolls_to_a_memo_asked_for() {
        let mut app = fixture();
        let mut far = 0;
        for k in 0..30 {
            let p = app.data.projects.len();
            app.data.projects.push(format!("더 {k:02}"));
            far = add(
                &mut app,
                &format!("먼 메모 {k}"),
                ProjectLocation::root(Some(p)),
                |_| {},
            );
        }
        let (ctx, _) = started(&mut app, 1300.);
        let last = app.data.projects.len() - 1;
        assert!(
            !app.catalog
                .revamp
                .card_rects
                .iter()
                .any(|(p, _)| *p == last),
            "out of view"
        );
        app.catalog.selected = Some(far);
        app.catalog.revamp.scroll_to = Some(super::super::revamp::ScrollTo::Memo(far));
        for _ in 0..3 {
            run(&mut app, &ctx, 1300., vec![]);
        }
        let rect = app
            .catalog
            .revamp
            .card_rects
            .iter()
            .find(|(p, _)| *p == last)
            .map(|(_, r)| *r)
            .expect("scrolled into view");
        assert!(rect.top() >= 0. && rect.bottom() <= 800.);
        assert_eq!(app.catalog.selected, Some(far));
        // A memo of a project folder lights its project's card.
        app.catalog.project_branch = Some(ProjectBranch::Folder(0));
        let ctx = egui::Context::default();
        run(&mut app, &ctx, 1300., vec![]);
        run(&mut app, &ctx, 1300., vec![]);
        assert!(app.catalog.revamp.card_rects.iter().any(|(p, _)| *p == 0));
    }

    #[test]
    fn k01_card_settings_and_layouts_survive_a_restart_and_change_no_memo() {
        let mut app = fixture();
        let before = memo_state(&app);
        app.catalog.m5.set_cards(|c| {
            c.density = Density::Detailed;
            c.width = 320;
            c.detail_rows = 7;
        });
        app.catalog.nav.views[PROJECT_TAB].layout = LAYOUT_CARDS;
        app.catalog.nav.views[FOLDER_TAB].layout = LAYOUT_THREE;
        let raw = app.catalog.view_record().expect("something to keep");
        let mut again = fixture();
        again.catalog.nav.views[PROJECT_TAB].layout = LAYOUT_TWO;
        again
            .catalog
            .load_view_record(Some(&raw), again.data.projects.len());
        assert_eq!(again.catalog.m5.cards, app.catalog.m5.cards);
        assert_eq!(again.catalog.nav.views[PROJECT_TAB].layout, LAYOUT_CARDS);
        assert_eq!(
            again.catalog.nav.views[FOLDER_TAB].layout, LAYOUT_THREE,
            "each view its own"
        );
        // The card width beside the preview is this PC's, kept apart.
        let mut prefs = crate::prefs::Prefs::default();
        prefs.main_widths.catalog.cards = 700.;
        let back = crate::prefs::Prefs::from_text(&prefs.to_text());
        assert_eq!(back.main_widths.catalog.cards, 700.);
        assert_eq!(
            back.main_widths.catalog.tree,
            prefs.main_widths.catalog.tree
        );
        // Drawing cards, opening a project and coming back change no memo.
        let (ctx, _) = started(&mut app, 1200.);
        app.revamp_open_card(0);
        run(&mut app, &ctx, 1200., vec![]);
        app.revamp_back_to_cards();
        run(&mut app, &ctx, 1200., vec![]);
        assert_eq!(memo_state(&app), before);
        // The folder view has no cards: drawn as two panes.
        app.catalog.nav.views[FOLDER_TAB].layout = LAYOUT_CARDS;
        app.catalog.tab = FOLDER_TAB;
        run(&mut app, &ctx, 1200., vec![]);
        assert_eq!(app.catalog.revamp.cards_drawn, 0);
        assert!(!app.revamp_cards_shown());
    }

    #[test]
    fn k02_numbers_and_rate_are_the_trees() {
        let mut app = fixture();
        let c = card(&mut app, 0);
        assert_eq!((c.active, c.done, c.wiki, c.overdue), (3, 2, 4, 1));
        assert_eq!(c.rate(), Some(0.4));
        // The tree's numbers for the same project.
        app.catalog.nav.views[PROJECT_TAB].layout = LAYOUT_TWO;
        app.catalog.nav.views[PROJECT_TAB].details = true;
        let (_, p) = app.revamp_projection(today());
        let stats = p
            .rows
            .iter()
            .find_map(|r| match *r {
                Row::Branch(Location::Project(ProjectBranch::Project(0)), _, s) => Some(s),
                _ => None,
            })
            .expect("the project row");
        assert_eq!(
            (stats.done, stats.total, stats.wiki, stats.overdue),
            (2, 5, 4, 1)
        );
        // No active or done memo: no rate (shown as —).
        let empty = card(&mut app, 1);
        assert_eq!(empty.rate().is_some(), empty.active + empty.done > 0);
        app.data.notes[2].wiki = true;
        assert_eq!(card(&mut app, 1).rate(), None);
    }

    #[test]
    fn k03_the_edge_is_the_projects_color_on_every_card() {
        let mut app = fixture();
        let ctx = egui::Context::default();
        let mut colors = Vec::new();
        let mut look = |app: &mut App| {
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    colors.push((
                        app.revamp_card_color(ui, 0),
                        app.revamp_card_color(ui, 1),
                        ui::t(ui).line_strong,
                    ));
                });
            });
        };
        look(&mut app);
        app.catalog.set_project_color(0, Some([200, 40, 40]));
        look(&mut app);
        app.catalog.set_project_color(0, Some([40, 40, 200]));
        look(&mut app);
        app.catalog.set_project_color(0, None);
        look(&mut app);
        let neutral = colors[0].2;
        assert_eq!(colors[0].0, neutral, "no color: the theme's");
        assert_eq!(colors[1].0, egui::Color32::from_rgb(200, 40, 40));
        assert_eq!(colors[2].0, egui::Color32::from_rgb(40, 40, 200));
        assert_eq!(colors[3].0, neutral, "reset");
        assert!(
            colors.iter().all(|c| c.1 == neutral),
            "the other card keeps its own"
        );
    }

    #[test]
    fn k04_columns_follow_the_width_and_cards_never_overlap() {
        let mut app = fixture();
        app.data.projects[0] =
            "아주 긴 프로젝트 이름이 카드 폭을 훌쩍 넘어도 한 줄로 잘려야 해요".into();
        for k in 0..10 {
            app.data.projects.push(format!("프로젝트 {k}"));
        }
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        for density in Density::ALL {
            for (width, min) in [(520., 180), (900., 280), (1500., 320), (2400., 400)] {
                app.catalog.m5.set_cards(|c| {
                    c.density = density;
                    c.width = min;
                });
                run(&mut app, &ctx, width, vec![]);
                let out = run(&mut app, &ctx, width, vec![]);
                let rects = app.catalog.revamp.card_rects.clone();
                assert!(!rects.is_empty());
                for (i, (_, a)) in rects.iter().enumerate() {
                    for (_, b) in &rects[i + 1..] {
                        assert!(
                            !a.shrink(0.5).intersects(b.shrink(0.5)),
                            "{density:?} {width}: {a:?} {b:?}"
                        );
                    }
                }
                let first_row: Vec<_> = rects
                    .iter()
                    .filter(|(_, r)| (r.top() - rects[0].1.top()).abs() < 1.)
                    .collect();
                let cols = first_row.len();
                assert!(
                    cols == 1 || rects[0].1.width() >= f32::from(min) - 0.5,
                    "at least the minimum"
                );
                assert!(cols <= 8);
                // The long name stays on its card, cut to one line.
                if let Some(title) = named(&out)
                    .into_iter()
                    .find(|(_, l, _)| l.starts_with("아주 긴"))
                {
                    let card0 = rects.iter().find(|(p, _)| *p == 0).unwrap().1;
                    assert!(
                        card0.expand(1.).contains_rect(title.2),
                        "{density:?} {width}"
                    );
                    assert!(title.2.height() < 30.);
                }
            }
        }
        // Bigger text (125–200% scale) is fewer points: fewer columns.
        app.catalog.m5.set_cards(|c| c.width = 280);
        run(&mut app, &ctx, 1200., vec![]);
        let at_100 = app.catalog.revamp.card_rects.len();
        run(&mut app, &ctx, 600., vec![]);
        assert!(app.catalog.revamp.card_rects.len() <= at_100);
    }

    #[test]
    fn k05_three_memos_in_order_then_more_and_the_groups_own_order() {
        let mut app = fixture();
        let late = add(&mut app, "새 메모", ProjectLocation::root(Some(0)), |_| {});
        let c = card(&mut app, 0);
        // 중요, 기한 초과, the nearest schedule, then the newest.
        assert_eq!(c.top, [0, 6, 1]);
        assert_eq!((c.active, c.candidates, c.more()), (4, 4, 1));
        assert!(!c.top.contains(&late));
        // The project's own order wins.
        app.catalog.m5.set_policy(
            SortScope::Project(0),
            SortPolicy::Auto {
                keys: vec![SortKey {
                    field: SortField::Title,
                    descending: false,
                }],
            },
        );
        assert_eq!(
            card(&mut app, 0).top,
            [6, 0, 1],
            "기한 지난, 메모 0, 메모 1"
        );
        // A view filter narrows the list, not the numbers.
        app.catalog.nav.views[PROJECT_TAB].starred = true;
        let c = card(&mut app, 0);
        assert_eq!(
            (c.top.clone(), c.active, c.more(), c.narrowed),
            (vec![0], 4, 0, true)
        );
        // Titles only: bodies are never read for cards.
        app.catalog.nav.views[PROJECT_TAB].starred = false;
        app.data.notes[late].body = "기한".into();
        app.catalog.revamp.query[PROJECT_TAB] = "기한".into();
        let c = card(&mut app, 0);
        assert_eq!(c.top, [6], "the title hit only");
        assert!(c.narrowed);
    }

    #[test]
    fn k06_each_control_does_one_thing() {
        let mut app = fixture();
        let (ctx, out) = started(&mut app, 1300.);
        let before = memo_state(&app);
        // ☆: the favorite only.
        let star = on_card(&app, &out, 0, "즐겨찾기");
        let out = click(&mut app, &ctx, 1300., star.center());
        assert!(app
            .catalog
            .nav
            .is_favorite(PROJECT_TAB, NodeKey::Project(0)));
        assert_eq!(app.catalog.nav.views[PROJECT_TAB].layout, LAYOUT_CARDS);
        assert_eq!(memo_state(&app), before);
        // A memo title: the preview, nothing else.
        let memo = on_card(&app, &out, 0, "메모 0");
        let out = click(&mut app, &ctx, 1300., memo.center());
        assert_eq!(app.catalog.selected, Some(0));
        assert_eq!(app.catalog.nav.views[PROJECT_TAB].layout, LAYOUT_CARDS);
        assert_eq!(memo_state(&app), before);
        // ＋: the card's line (M5.6); Enter makes one new memo in the
        // project, Esc closes the line.
        let plus = on_card(&app, &out, 1, "이 프로젝트에 새 메모");
        let count = app.data.notes.len();
        click(&mut app, &ctx, 1300., plus.center());
        run(
            &mut app,
            &ctx,
            1300.,
            vec![egui::Event::Text("새 일".into())],
        );
        run(
            &mut app,
            &ctx,
            1300.,
            vec![key_event(egui::Key::Enter, egui::Modifiers::NONE)],
        );
        run(&mut app, &ctx, 1300., vec![]);
        run(
            &mut app,
            &ctx,
            1300.,
            vec![key_event(egui::Key::Escape, egui::Modifiers::NONE)],
        );
        let out = run(&mut app, &ctx, 1300., vec![]);
        assert!(app.catalog.revamp.card_add.is_none());
        assert_eq!(app.data.notes.len(), count + 1);
        assert_eq!(
            app.project_note_location(count),
            ProjectLocation::root(Some(1))
        );
        // ⋯: the project menu opens, nothing changes.
        let more = on_card(&app, &out, 0, "프로젝트 메뉴");
        let state = memo_state(&app);
        let out = click(&mut app, &ctx, 1300., more.center());
        let menu = super::super::appearance::tests::texts(&out);
        assert!(
            menu.iter().any(|(t, _)| t == "프로젝트 상태"),
            "the project menu is open"
        );
        assert_eq!(memo_state(&app), state);
        run(
            &mut app,
            &ctx,
            1300.,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }],
        );
        let out = run(&mut app, &ctx, 1300., vec![]);
        // The title: the project's list, and back to the cards.
        let name = app.data.projects[0].clone();
        let title = on_card(&app, &out, 0, &name);
        let out = click(&mut app, &ctx, 1300., title.center());
        assert_eq!(app.catalog.nav.views[PROJECT_TAB].layout, LAYOUT_THREE);
        assert_eq!(app.catalog.project_branch, Some(ProjectBranch::Project(0)));
        let back = named(&out)
            .into_iter()
            .find(|(_, l, _)| l == "카드로 돌아가기")
            .expect("the way back")
            .2;
        click(&mut app, &ctx, 1300., back.center());
        assert_eq!(app.catalog.nav.views[PROJECT_TAB].layout, LAYOUT_CARDS);
        assert!(!app.catalog.revamp.card_return);
    }

    #[test]
    fn k07_the_check_completes_as_everywhere_else() {
        let mut app = fixture();
        let mut twin = fixture();
        let (ctx, out) = started(&mut app, 1300.);
        let checks: Vec<egui::Rect> = named(&out)
            .into_iter()
            .filter(|(role, l, r)| {
                *role == Role::CheckBox
                    && l == "완료"
                    && app
                        .catalog
                        .revamp
                        .card_rects
                        .iter()
                        .any(|(p, c)| *p == 0 && c.contains_rect(*r))
            })
            .map(|(_, _, r)| r)
            .collect();
        assert_eq!(checks.len(), 3, "one per listed memo");
        // The first listed memo is 0: the same as completing it elsewhere.
        click(&mut app, &ctx, 1300., checks[0].center());
        twin.done_at(0, None, true);
        assert_eq!(app.data.notes[0].done, twin.data.notes[0].done);
        assert_eq!(
            app.extra.completion_scope.is_some(),
            twin.extra.completion_scope.is_some()
        );
        let c = card(&mut app, 0);
        let t = card(&mut twin, 0);
        assert_eq!((c.active, c.done), (t.active, t.done));
    }

    #[test]
    fn k08_dragging_memos_between_cards_moves_only_the_project_and_undoes() {
        let mut app = fixture();
        let folders_before = app.catalog.assignments.clone();
        // Two selected memos go together.
        app.catalog.selection.active = true;
        app.catalog.selection.items = [0, 6].into_iter().collect();
        let (ctx, out) = started(&mut app, 1300.);
        let from = on_card(&app, &out, 0, "메모 0").center();
        let to = app
            .catalog
            .revamp
            .card_rects
            .iter()
            .find(|(p, _)| *p == 1)
            .unwrap()
            .1
            .center_bottom()
            - Vec2::new(0., 30.);
        run(
            &mut app,
            &ctx,
            1300.,
            vec![egui::Event::PointerMoved(from), press(from, true)],
        );
        run(
            &mut app,
            &ctx,
            1300.,
            vec![egui::Event::PointerMoved(from + Vec2::new(30., 10.))],
        );
        run(&mut app, &ctx, 1300., vec![egui::Event::PointerMoved(to)]);
        run(&mut app, &ctx, 1300., vec![press(to, false)]);
        run(&mut app, &ctx, 1300., vec![]);
        for id in [0, 6] {
            assert_eq!(
                app.project_note_location(id),
                ProjectLocation::root(Some(1)),
                "memo {id}"
            );
        }
        assert_eq!(
            app.catalog.assignments, folders_before,
            "general folders untouched"
        );
        app.catalog_history(false);
        for id in [0, 6] {
            assert_eq!(
                app.project_note_location(id),
                ProjectLocation::root(Some(0))
            );
        }
        // Released outside every card: nothing.
        app.catalog.selection.items.clear();
        app.catalog.selection.active = false;
        let (ctx, out) = started(&mut app, 1300.);
        let from = on_card(&app, &out, 0, "메모 0").center();
        let outside = egui::pos2(1290., 790.);
        run(
            &mut app,
            &ctx,
            1300.,
            vec![egui::Event::PointerMoved(from), press(from, true)],
        );
        run(
            &mut app,
            &ctx,
            1300.,
            vec![egui::Event::PointerMoved(from + Vec2::new(30., 10.))],
        );
        run(
            &mut app,
            &ctx,
            1300.,
            vec![egui::Event::PointerMoved(outside)],
        );
        run(&mut app, &ctx, 1300., vec![press(outside, false)]);
        assert_eq!(app.project_note_location(0), ProjectLocation::root(Some(0)));
    }

    #[test]
    fn k09_a_project_hidden_or_gone_during_a_drag_takes_nothing() {
        let mut app = fixture();
        let (ctx, out) = started(&mut app, 1300.);
        let from = on_card(&app, &out, 0, "메모 0").center();
        let to = app
            .catalog
            .revamp
            .card_rects
            .iter()
            .find(|(p, _)| *p == 1)
            .unwrap()
            .1
            .center();
        run(
            &mut app,
            &ctx,
            1300.,
            vec![egui::Event::PointerMoved(from), press(from, true)],
        );
        run(
            &mut app,
            &ctx,
            1300.,
            vec![egui::Event::PointerMoved(from + Vec2::new(30., 10.))],
        );
        // 베타 is hidden in another window while the memo is carried.
        app.extra.hidden_projects.insert(1);
        run(&mut app, &ctx, 1300., vec![egui::Event::PointerMoved(to)]);
        assert!(
            app.catalog.revamp.card_rects.iter().all(|(p, _)| *p != 1),
            "no card, no target"
        );
        run(&mut app, &ctx, 1300., vec![press(to, false)]);
        assert_eq!(app.project_note_location(0), ProjectLocation::root(Some(0)));
        // Deleted between the frame and the release: refused as well.
        app.extra.hidden_projects.clear();
        let out = run(&mut app, &ctx, 1300., vec![]);
        let from = on_card(&app, &out, 0, "메모 0").center();
        let to = app
            .catalog
            .revamp
            .card_rects
            .iter()
            .find(|(p, _)| *p == 1)
            .unwrap()
            .1
            .center();
        run(
            &mut app,
            &ctx,
            1300.,
            vec![egui::Event::PointerMoved(from), press(from, true)],
        );
        run(&mut app, &ctx, 1300., vec![egui::Event::PointerMoved(to)]);
        app.extra.deleted_projects.insert(1);
        run(&mut app, &ctx, 1300., vec![press(to, false)]);
        assert_eq!(app.project_note_location(0), ProjectLocation::root(Some(0)));
    }

    #[test]
    fn k10_a_thousand_projects_draw_only_the_rows_in_view() {
        let mut app = fixture();
        for k in 0..1000 {
            app.data.projects.push(format!("프로젝트 {k:04}"));
        }
        for k in 0..2000 {
            add(
                &mut app,
                &format!("할 일 {k}"),
                ProjectLocation::root(Some(2 + k % 1000)),
                |_| {},
            );
        }
        let (_, _) = started(&mut app, 1300.);
        let drawn = app.catalog.revamp.cards_drawn;
        assert_eq!(app.revamp_card_grid(today()).cards(), 1002);
        assert!(drawn > 0 && drawn <= 3 * 8, "{drawn} cards drawn of 1002");
    }

    #[test]
    fn k11_nothing_to_show_keeps_the_ways_back_and_a_narrow_window_has_one_column() {
        let mut app = fixture();
        app.extra.hidden_projects.extend([0, 1]);
        let (ctx, out) = started(&mut app, 1200.);
        let labels: Vec<String> = named(&out).into_iter().map(|(_, l, _)| l).collect();
        assert!(labels.iter().any(|l| l.starts_with("프로젝트 관리")));
        let tree = named(&out)
            .into_iter()
            .find(|(_, l, _)| l == "트리 보기로")
            .unwrap()
            .2;
        assert!(
            labels.iter().any(|l| l.starts_with("보기 모드")),
            "the toolbar's menus stay"
        );
        click(&mut app, &ctx, 1200., tree.center());
        assert_eq!(app.catalog.nav.views[PROJECT_TAB].layout, LAYOUT_TWO);
        // A search with no match: its own way back.
        app.extra.hidden_projects.clear();
        app.catalog.nav.views[PROJECT_TAB].layout = LAYOUT_CARDS;
        app.catalog.revamp.query[PROJECT_TAB] = "없는 이름".into();
        let (ctx, out) = started(&mut app, 1200.);
        let clear = named(&out)
            .into_iter()
            .find(|(_, l, _)| l == "검색 지우기")
            .unwrap()
            .2;
        click(&mut app, &ctx, 1200., clear.center());
        assert!(app.catalog.revamp.query[PROJECT_TAB].is_empty());
        // 300 pt: one column, the preview folded away.
        let (_, out) = started(&mut app, 300.);
        let rects = app.catalog.revamp.card_rects.clone();
        assert!(rects
            .windows(2)
            .all(|w| (w[0].1.left() - w[1].1.left()).abs() < 1.));
        assert!(!named(&out).iter().any(|(_, l, _)| l == "구획 너비 조절"));
    }

    #[test]
    fn k12_status_groups_fold_by_click_and_keys_and_the_scroll_is_kept() {
        let mut app = fixture();
        app.catalog.nav.set_status(1, ProjectStatus::Waiting);
        app.catalog.nav.views[PROJECT_TAB].fold_status.clear();
        let (ctx, out) = started(&mut app, 1300.);
        let waiting = format!("{} 1", ProjectStatus::Waiting.title());
        let header = named(&out)
            .into_iter()
            .find(|(_, l, _)| *l == waiting)
            .expect("the header")
            .2;
        click(&mut app, &ctx, 1300., header.center());
        assert!(app.catalog.nav.views[PROJECT_TAB]
            .fold_status
            .contains(&ProjectStatus::Waiting.code()));
        assert!(app.catalog.revamp.card_rects.iter().all(|(p, _)| *p != 1));
        // The keyboard reaches the header and Enter opens it again.
        let tab = egui::Event::Key {
            key: egui::Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        let enter = egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        let mut reached = false;
        for _ in 0..80 {
            let out = run(&mut app, &ctx, 1300., vec![tab.clone()]);
            let update = out.platform_output.accesskit_update.as_ref().unwrap();
            let focus = update.focus;
            if update
                .nodes
                .iter()
                .any(|(id, n)| *id == focus && n.label().is_some_and(|l| l == waiting))
            {
                reached = true;
                break;
            }
        }
        assert!(reached, "Tab reaches the status header");
        run(&mut app, &ctx, 1300., vec![enter]);
        run(&mut app, &ctx, 1300., vec![]);
        assert!(!app.catalog.nav.views[PROJECT_TAB]
            .fold_status
            .contains(&ProjectStatus::Waiting.code()));
        // Scrolled down, into a project and back: the same place.
        for k in 0..30 {
            app.data.projects.push(format!("더 {k}"));
        }
        run(&mut app, &ctx, 1300., vec![]);
        let wheel = egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: Vec2::new(0., -600.),
            modifiers: Default::default(),
        };
        run(
            &mut app,
            &ctx,
            1300.,
            vec![egui::Event::PointerMoved(egui::pos2(300., 400.)), wheel],
        );
        for _ in 0..30 {
            run(&mut app, &ctx, 1300., vec![]);
        }
        let top = |app: &App| {
            app.catalog
                .revamp
                .card_rects
                .iter()
                .map(|(_, r)| r.top())
                .fold(f32::MAX, f32::min)
        };
        let scrolled = top(&app);
        app.revamp_open_card(0);
        run(&mut app, &ctx, 1300., vec![]);
        app.revamp_back_to_cards();
        run(&mut app, &ctx, 1300., vec![]);
        run(&mut app, &ctx, 1300., vec![]);
        assert!(
            (top(&app) - scrolled).abs() < 1.,
            "{} vs {scrolled}",
            top(&app)
        );
    }
    #[test]
    fn m9_card_search_respects_subtree_and_locked_tabs() {
        let mut a = fixture();
        a.catalog.project_branch = Some(ProjectBranch::Project(0));
        a.catalog.nav.views[PROJECT_TAB].body_search = true;
        a.catalog.nav.views[PROJECT_TAB].search_scope = 2;
        a.catalog.revamp.query[PROJECT_TAB] = "extra-tab".into();
        let doc = &mut a.data.notes[1].document;
        doc.add_tab();
        doc.tabs.last_mut().unwrap().body = "extra-tab".into();
        assert!(a.revamp_card_grid(today()).order().is_empty());
        a.catalog.nav.views[PROJECT_TAB].search_scope = 1;
        assert_eq!(a.revamp_card_grid(today()).order(), [1]);
        a.data.notes[1].locked = true;
        assert!(a.revamp_card_grid(today()).order().is_empty());
    }

    #[test]
    fn m9_kanban_drag_to_empty_lane_and_confirm_done() {
        let mut a = fixture();
        a.revamp_nav_act(super::super::render::NavAct::Kanban);
        let width = 2200.;
        let (ctx, out) = started(&mut a, width);
        let before = memo_state(&a);
        let drag = |app: &mut App, out: &egui::FullOutput, delta: f32| {
            let from = on_card(app, out, 0, "알파").center();
            let to = from + Vec2::new(delta, 0.);
            run(
                app,
                &ctx,
                width,
                vec![egui::Event::PointerMoved(from), press(from, true)],
            );
            run(
                app,
                &ctx,
                width,
                vec![egui::Event::PointerMoved(from + Vec2::new(12., 0.))],
            );
            run(app, &ctx, width, vec![egui::Event::PointerMoved(to)]);
            run(app, &ctx, width, vec![press(to, false)]);
            run(app, &ctx, width, vec![])
        };
        let step = f32::from(a.catalog.m5.cards.width).max(240.) + 20.;
        let out = drag(&mut a, &out, step);
        assert_eq!(a.catalog.nav.status(0), ProjectStatus::Waiting);
        drag(&mut a, &out, step * 2.);
        assert!(a.catalog.revamp.status_dialog.is_some());
        assert_eq!(a.catalog.nav.status(0), ProjectStatus::Waiting);
        assert_eq!(memo_state(&a), before);
    }

    #[test]
    fn m8_card_counts_open_descendants() {
        let mut a = fixture();
        let (ctx, out) = started(&mut a, 1400.);
        let link = on_card(&a, &out, 0, "위키 4").center();
        click(&mut a, &ctx, 1400., link);
        assert_eq!(a.catalog.nav.views[PROJECT_TAB].status, 3);
        assert_eq!(a.revamp_projection(today()).1.order.len(), 4);
    }

    #[test]
    fn m7_card_sections_fold_and_reopen_without_changing_tree() {
        let mut a = fixture();
        let before = a.catalog.project_expanded.clone();
        a.revamp_expand_all(false);
        assert!(a.revamp_card_grid(today()).order().is_empty());
        a.revamp_expand_all(true);
        assert!(!a.revamp_card_grid(today()).order().is_empty());
        assert_eq!(a.catalog.project_expanded, before);
    }
    #[test]
    fn m7_filter_never_selects_an_invisible_preview() {
        let mut a = fixture();
        let (ctx, out) = started(&mut a, 1300.);
        let r = on_card(&a, &out, 0, "메모 1");
        click(&mut a, &ctx, 1300., r.center());
        assert_eq!(a.catalog.selected, Some(1));
        a.catalog.nav.views[PROJECT_TAB].starred = true;
        run(&mut a, &ctx, 1300., vec![]);
        assert_eq!(card(&mut a, 0).top, vec![0]);
        ctx.memory_mut(|m| m.request_focus(super::super::catalog_list_focus()));
        run(
            &mut a,
            &ctx,
            1300.,
            vec![key_event(egui::Key::A, egui::Modifiers::CTRL)],
        );
        assert_eq!(a.catalog_batch_ids(), vec![0]);
    }
    #[test]
    fn m7_card_draft_survives_switch() {
        let mut a = fixture();
        let (ctx, out) = started(&mut a, 1300.);
        let r = on_card(&a, &out, 0, "이 프로젝트에 새 메모");
        click(&mut a, &ctx, 1300., r.center());
        let out = run(
            &mut a,
            &ctx,
            1300.,
            vec![egui::Event::Text("제안서 초안".into())],
        );
        assert_eq!(
            a.catalog.revamp.card_add.as_ref().unwrap().text,
            "제안서 초안"
        );
        let r = on_card(&a, &out, 1, "이 프로젝트에 새 메모");
        let out = click(&mut a, &ctx, 1300., r.center());
        let r = on_card(&a, &out, 0, "이 프로젝트에 새 메모");
        click(&mut a, &ctx, 1300., r.center());
        assert_eq!(
            a.catalog.revamp.card_add.as_ref().unwrap().text,
            "제안서 초안"
        );
    }
    #[test]
    fn m7_card_bucket_filter_and_search() {
        let mut a = fixture();
        a.catalog.nav.views[PROJECT_TAB].status = 2;
        let _ = started(&mut a, 1300.);
        let c = card(&mut a, 0);
        assert_eq!(c.top.len(), 2);
        assert!(c.top.iter().all(|&id| a.data.notes[id].done));
        a.catalog.revamp.query[PROJECT_TAB] = "끝난 0".into();
        assert_eq!(card(&mut a, 0).top.len(), 1);
    }

    #[test]
    fn a_memo_chosen_from_a_card_stays_open_when_it_drops_out_of_its_rows() {
        let mut a = fixture();
        for k in 0..12 {
            add(
                &mut a,
                &format!("더 {k}"),
                ProjectLocation::root(Some(0)),
                |n| {
                    n.date = Some(today());
                },
            );
        }
        let (ctx, out) = started(&mut a, 1300.);
        let r = on_card(&a, &out, 0, "메모 0");
        click(&mut a, &ctx, 1300., r.center());
        assert_eq!(a.catalog.selected, Some(0));
        // No longer 중요 and due much later: others come first.
        a.data.notes[0].starred = false;
        a.data.notes[0].date = None;
        run(&mut a, &ctx, 1300., vec![]);
        run(&mut a, &ctx, 1300., vec![]);
        assert!(!card(&mut a, 0).top.contains(&0));
        assert_eq!(a.catalog.selected, Some(0));
    }

    #[test]
    fn the_status_filter_shows_that_it_narrows_the_cards() {
        let mut a = fixture();
        a.catalog.nav.views[PROJECT_TAB].status = 2;
        let (_, out) = started(&mut a, 1300.);
        assert_eq!(a.revamp_active_filters()[0].0, "완료만");
        let named = named(&out);
        assert!(named.iter().any(|(_, l, _)| l == "필터 — 켜짐 (완료만)"));
        assert!(named.iter().any(|(_, l, _)| l == "필터 끄기 — 완료만"));
    }
}
