//! The work summary (M5-7): four numbers of the current view as a whole —
//! 진행 프로젝트, 미완료, 기한 초과, 미분류 — each a way into the list of
//! exactly those memos (or projects). The view's filters and search are set
//! aside for the count; a click sets aside the ones that would hide part of
//! the result, and says so. Off by default (View menu); nothing is recorded.
use super::index::{bucket, Bucket, Location};
use super::nav::{ProjectStatus, Smart};
use super::*;

/// The four numbers.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub(super) struct Summary {
    /// Shown projects (not hidden or deleted) whose status is 진행 중.
    pub projects: usize,
    /// Active memos the view shows (outside hidden folders).
    pub active: usize,
    /// Of those, overdue (the 기한 초과 smart group's rule).
    pub overdue: usize,
    /// Of those, in no folder (folder view) or no project (project view).
    pub unfiled: usize,
}

/// One of the numbers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Figure {
    Projects,
    Active,
    Overdue,
    Unfiled,
}

impl App {
    /// The current view's summary, worked out again only when the memos,
    /// the groups, the project statuses, hidden folders or the day changed.
    pub(super) fn revamp_summary(&mut self, today: NaiveDate) -> Summary {
        let tab = self.catalog.tab.min(1);
        let index = self.revamp_index();
        let activity = self.catalog.activity.revision;
        let schedules = (self.catalog.revamp).schedule_print(&self.data.notes, activity);
        let key = crate::lists::key((
            tab,
            self.catalog.revamp.index_epoch(),
            schedules,
            self.catalog.nav.revision,
            &self.catalog.hidden_folders,
            today,
        ));
        if let Some((at, summary)) = self.catalog.revamp.summary {
            if at == key {
                return summary;
            }
        }
        let folder_view = tab == FOLDER_TAB;
        let hidden = if folder_view {
            index.topology.effective(&self.catalog.hidden_folders)
        } else {
            Vec::new()
        };
        let mut s = Summary {
            projects: index
                .project_roots
                .iter()
                .filter(|l| {
                    matches!(l, Location::Project(ProjectBranch::Project(p))
                        if self.catalog.nav.status(*p) == ProjectStatus::Active)
                })
                .count(),
            ..Summary::default()
        };
        for (&node, members) in &index.groups {
            if matches!(node, Location::Folder(_)) != folder_view
                || matches!(node, Location::Folder(Some(f)) if hidden.get(f) == Some(&true))
            {
                continue;
            }
            for &id in members.ids(Bucket::Active) {
                let note = &self.data.notes[id];
                if self.catalog.nav.skip_work(tab, note) {
                    continue;
                }
                debug_assert_eq!(bucket(note), Some(Bucket::Active));
                s.active += 1;
                s.overdue += usize::from(super::nav::overdue(note, today));
                s.unfiled += usize::from(node.unfiled());
            }
        }
        self.catalog.revamp.summary = Some((key, s));
        s
    }

    /// Go to the list a number counts. Filters and the search that would
    /// hide part of it are set aside first (a toast says so).
    pub(super) fn revamp_summary_open(&mut self, figure: Figure) {
        if figure == Figure::Projects && self.catalog.tab != PROJECT_TAB {
            // As the view tabs do.
            self.catalog.tab = PROJECT_TAB;
            self.catalog.selection.clear();
            self.catalog.dragging = None;
        }
        // Cards show no memo list: a memo figure opens the list (three
        // panes), and the path line leads back to the cards.
        if figure != Figure::Projects && self.revamp_cards_shown() {
            self.revamp_nav_mut().layout = super::nav::LAYOUT_THREE;
            self.catalog.revamp.card_return = true;
        }
        let tab = self.revamp_tab();
        let searching = !self.catalog.revamp.query[tab].trim().is_empty();
        self.catalog.revamp.query[tab].clear();
        let nav = self.revamp_nav_mut();
        let filtered = nav.filtering() || nav.status != 0;
        nav.status = 0;
        nav.period = 0;
        nav.kind = 0;
        nav.schedule = 0;
        nav.both_unfiled = false;
        nav.starred = false;
        match figure {
            Figure::Projects => {
                nav.fold_status
                    .retain(|&c| c != ProjectStatus::Active.code());
                self.catalog.revamp.smart[PROJECT_TAB] = None;
                self.catalog.revamp.mine[PROJECT_TAB] = None;
            }
            Figure::Active => self.revamp_select_smart(Smart::Active),
            Figure::Overdue => self.revamp_select_smart(Smart::Overdue),
            Figure::Unfiled => self.revamp_select_smart(Smart::Unfiled),
        }
        self.catalog.revamp.scroll_to = Some(super::revamp::ScrollTo::Group);
        if filtered || searching {
            self.toast = "업무 요약의 범위로 보려고 필터·검색을 해제했어요".into();
        }
    }

    /// The summary line under the toolbar while it is on: one short row,
    /// wrapped in a narrow window.
    pub(super) fn revamp_summary_bar(&mut self, ui: &mut egui::Ui) {
        if !self.catalog.m5.summary {
            return;
        }
        let s = self.revamp_summary(Local::now().date_naive());
        let folder_view = self.catalog.tab == FOLDER_TAB;
        let tone = ui::t(ui);
        let mut open = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 12.;
            ui.label(RichText::new("현재 보기 전체").small().color(tone.muted))
                .on_hover_text(
                    "이 보기의 필터·검색과 상관없이 보이는 메모 전체를 세어요 (숨긴 폴더·프로젝트 제외)",
                );
            let unfiled = if folder_view {
                "어느 폴더에도 없는 미완료 메모 — 숨긴 폴더의 메모는 세지 않아요"
            } else {
                "프로젝트가 없는 미완료 메모"
            };
            let projects = if folder_view {
                "진행 중 상태인 프로젝트 (숨기거나 지운 프로젝트 제외) — 폴더 보기에서도 프로젝트 보기의 프로젝트를 세어요. 누르면 프로젝트 보기"
            } else {
                "진행 중 상태인 프로젝트 (숨기거나 지운 프로젝트 제외) — 누르면 진행 중 그룹"
            };
            for (figure, label, n, tip) in [
                (Figure::Projects, "진행 프로젝트", s.projects, projects),
                (
                    Figure::Active,
                    "미완료",
                    s.active,
                    "이 보기에 보이는 미완료 메모 (완료·위키 제외) — 누르면 그 목록",
                ),
                (
                    Figure::Overdue,
                    "기한 초과",
                    s.overdue,
                    "미완료 중 일정이나 기한이 지난 메모 (기한 초과 스마트 그룹과 같은 정의)",
                ),
                (Figure::Unfiled, "미분류", s.unfiled, unfiled),
            ] {
                let text = RichText::new(format!("{label} {n}")).small();
                let text = if figure == Figure::Overdue && n > 0 {
                    text.color(ui.visuals().error_fg_color)
                } else {
                    text
                };
                if ui
                    .add(egui::Button::new(text).frame(false))
                    .on_hover_text(tip)
                    .clicked()
                {
                    open = Some(figure);
                }
            }
        });
        if let Some(figure) = open {
            self.revamp_summary_open(figure);
        }
    }
}

#[cfg(test)]
impl App {
    /// Benchmarks: the summary line on or off.
    pub(crate) fn bench_summary(&mut self, on: bool) {
        self.catalog.m5.summary = on;
    }
}

#[cfg(test)]
mod tests {
    use super::super::appearance::tests::app;
    use super::super::nav::{LAYOUT_THREE, LAYOUT_TWO};
    use super::super::projects::ProjectLocation;
    use super::super::revamp::Row;
    use super::*;

    /// The fixture's day (its memos are dated then).
    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 20).unwrap()
    }

    /// Mixed states: memos 0–5 of the fixture (0–4 in folders A–D, 0–2 in
    /// projects), plus an overdue unfiled memo, a done one, a wiki one, a
    /// memo of a hidden project and one in a hidden folder.
    fn fixture() -> App {
        let mut app = app();
        let add = |app: &mut App, change: &dyn Fn(&mut Note)| {
            let id = app.data.notes.len();
            let mut n = Note::new(&format!("추가 {id}"), Some(today()), id);
            change(&mut n);
            app.data.notes.push(n);
            id
        };
        add(&mut app, &|n| {
            n.date = Some(today() - chrono::Duration::days(2))
        }); // 6
        add(&mut app, &|n| n.done = true); // 7
        add(&mut app, &|n| n.wiki = true); // 8
        let hidden_project = add(&mut app, &|_| {}); // 9
        app.data.projects.push("숨김".into());
        app.place_project_note(hidden_project, ProjectLocation::root(Some(2)));
        app.extra.hidden_projects.insert(2);
        let in_hidden = add(&mut app, &|_| {}); // 10
        app.catalog.assignments.insert(in_hidden, 4);
        app.revamp_hide_folders(&[4]);
        app.catalog.nav.set_status(1, ProjectStatus::Waiting);
        app.catalog.m5.summary = true;
        app
    }

    /// The memos a summary list shows: under its row (two panes) or in the
    /// list (three panes).
    fn listed(app: &mut App, kind: Smart) -> usize {
        let (_, p) = app.revamp_projection(today());
        if app.catalog.revamp.three[app.revamp_tab()] {
            p.list.iter().filter(|r| matches!(r, Row::Memo(..))).count()
        } else {
            p.rows
                .iter()
                .find_map(|r| match *r {
                    Row::Smart(k, n) if k == kind => Some(n),
                    _ => None,
                })
                .expect("the scope's row")
        }
    }

    #[test]
    fn q01_four_numbers_of_the_view_as_a_whole() {
        let mut app = fixture();
        // Folder view: hidden folder D (memo 4, 10) is not counted, nor its
        // memos as unfiled; the hidden project's memo is invisible.
        app.catalog.tab = FOLDER_TAB;
        let s = app.revamp_summary(today());
        assert_eq!(s.active, 6, "0–3, 5, 6 (not 4 or 10 in D, not 9)");
        assert_eq!(s.overdue, 1);
        assert_eq!(s.unfiled, 2, "5 and 6");
        assert_eq!(s.projects, 1, "알파; 베타 waits, 숨김 hidden");
        // Project view: 0–2 in projects, the rest unfiled (10 included: its
        // folder is hidden in the folder view only).
        app.catalog.tab = PROJECT_TAB;
        let s = app.revamp_summary(today());
        assert_eq!((s.active, s.overdue, s.unfiled, s.projects), (8, 1, 5, 1));
        // Filters and the search do not change the summary.
        app.catalog.nav.views[PROJECT_TAB].starred = true;
        app.catalog.revamp.query[PROJECT_TAB] = "없음".into();
        assert_eq!(app.revamp_summary(today()), s);
    }

    #[test]
    fn q02_each_number_leads_to_exactly_that_many() {
        for (tab, layout) in [
            (FOLDER_TAB, LAYOUT_TWO),
            (FOLDER_TAB, LAYOUT_THREE),
            (PROJECT_TAB, LAYOUT_TWO),
            (PROJECT_TAB, LAYOUT_THREE),
        ] {
            let mut app = fixture();
            app.catalog.tab = tab;
            app.catalog.nav.views[tab].layout = layout;
            app.catalog.revamp.three[tab] = layout == LAYOUT_THREE;
            // A filter and a search that would hide part of the lists.
            app.catalog.nav.views[tab].schedule = 2;
            app.catalog.revamp.query[tab] = "메모".into();
            let s = app.revamp_summary(today());
            for (figure, kind, n) in [
                (Figure::Active, Smart::Active, s.active),
                (Figure::Overdue, Smart::Overdue, s.overdue),
                (Figure::Unfiled, Smart::Unfiled, s.unfiled),
            ] {
                app.revamp_summary_open(figure);
                assert_eq!(app.catalog.revamp.smart[tab], Some(kind));
                assert_eq!(
                    listed(&mut app, kind),
                    n,
                    "{figure:?} tab {tab} layout {layout}"
                );
            }
            assert!(app.catalog.revamp.query[tab].is_empty());
            assert!(!app.catalog.nav.views[tab].filtering());
            assert!(app.toast.contains("해제"));
            // 진행 프로젝트: the project view's 진행 중 group.
            app.catalog.nav.views[PROJECT_TAB]
                .fold_status
                .push(ProjectStatus::Active.code());
            app.revamp_summary_open(Figure::Projects);
            assert_eq!(app.catalog.tab, PROJECT_TAB);
            let (_, p) = app.revamp_projection(today());
            let active = p
                .rows
                .iter()
                .find_map(|r| match *r {
                    Row::Status(ProjectStatus::Active, n) => Some(n),
                    _ => None,
                })
                .expect("the 진행 중 group");
            assert_eq!(active, s.projects);
            assert!(!app.catalog.nav.views[PROJECT_TAB]
                .fold_status
                .contains(&ProjectStatus::Active.code()));
        }
    }

    #[test]
    fn m55_r5_from_cards_a_memo_number_opens_its_list_and_leads_back() {
        let mut app = fixture();
        app.catalog.tab = FOLDER_TAB;
        app.catalog.selection.active = true;
        app.catalog.selection.items.insert(5);
        // 진행 프로젝트 from the folder view: the project tab, as its tab does.
        app.revamp_summary_open(Figure::Projects);
        assert_eq!(app.catalog.tab, PROJECT_TAB);
        assert!(app.catalog.selection.items.is_empty());
        // In cards, 미완료 shows its list in three panes; back to the cards
        // lets the scope go.
        app.catalog.nav.views[PROJECT_TAB].layout = super::super::nav::LAYOUT_CARDS;
        let s = app.revamp_summary(today());
        app.revamp_summary_open(Figure::Active);
        assert_eq!(app.catalog.nav.views[PROJECT_TAB].layout, LAYOUT_THREE);
        assert!(app.catalog.revamp.card_return);
        app.catalog.revamp.three[PROJECT_TAB] = true;
        assert_eq!(listed(&mut app, Smart::Active), s.active);
        app.revamp_back_to_cards();
        assert_eq!(app.catalog.revamp.smart[PROJECT_TAB], None);
        assert!(app.revamp_cards_shown());
    }

    #[test]
    fn q03_the_numbers_follow_changes_the_day_and_zero() {
        let mut app = fixture();
        app.catalog.tab = FOLDER_TAB;
        let s = app.revamp_summary(today());
        // A memo filed away from the inbox, a memo completed, a status.
        app.catalog_batch_action(vec![5], super::super::batch::Action::Folder(Some(0)));
        app.data.notes[0].done = true;
        app.catalog.nav.set_status(0, ProjectStatus::Hold);
        let t = app.revamp_summary(today());
        assert_eq!(t.unfiled, s.unfiled - 1);
        assert_eq!(t.active, s.active - 1);
        assert_eq!(t.projects, s.projects - 1);
        // Tomorrow: today's memos are overdue then.
        let tomorrow = app.revamp_summary(today() + chrono::Duration::days(1));
        assert!(tomorrow.overdue > t.overdue);
        // Switching views gives that view's numbers.
        app.catalog.tab = PROJECT_TAB;
        assert_ne!(app.revamp_summary(today()).unfiled, t.unfiled);
        // Zero: the list opens empty, nothing else happens.
        app.catalog.tab = FOLDER_TAB;
        for id in 0..app.data.notes.len() {
            app.data.notes[id].date = None;
        }
        assert_eq!(app.revamp_summary(today()).overdue, 0);
        app.revamp_summary_open(Figure::Overdue);
        let (_, p) = app.revamp_projection(today());
        assert!(p
            .rows
            .iter()
            .any(|r| matches!(r, Row::Smart(Smart::Overdue, 0))));
    }

    #[test]
    fn q04_off_by_default_one_short_row_when_on_and_nothing_changes() {
        assert!(
            !super::super::m5::M5Store::default().summary,
            "off by default"
        );
        let mut app = fixture();
        app.catalog.tab = FOLDER_TAB;
        let state = |app: &App| {
            app.data
                .notes
                .iter()
                .map(|n| (n.done, n.project, n.date, n.title.clone()))
                .collect::<Vec<_>>()
        };
        let before = state(&app);
        let ctx = egui::Context::default();
        let height = |app: &mut App, width: f32| {
            let mut h = 0.;
            for _ in 0..2 {
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            Vec2::new(width, 600.),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            let top = ui.cursor().top();
                            app.revamp_summary_bar(ui);
                            h = ui.cursor().top() - top;
                        });
                    },
                );
            }
            h
        };
        let wide = height(&mut app, 1200.);
        assert!(wide > 0. && wide < 32., "one short row: {wide}");
        let narrow = height(&mut app, 220.);
        assert!(narrow > wide && narrow < 140., "wrapped: {narrow}");
        app.catalog.m5.summary = false;
        assert_eq!(height(&mut app, 1200.), 0., "off: no room taken");
        assert_eq!(state(&app), before, "drawing changes no memo");
        // Saved with the workspace's view data.
        app.catalog.m5.set_summary(true);
        let mut map = serde_json::Map::new();
        app.catalog.m5.write(&mut map);
        assert!(super::super::m5::M5Store::read(&mut map).summary);
    }
}
