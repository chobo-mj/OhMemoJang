//! Reversible jumps from a search result, a smart list or card statistics.
use super::index::Location;
use super::nav::{NavPrefs, LAYOUT_THREE};
use super::revamp::{Scope, ScrollTo};
use super::*;

struct Visit {
    tab: usize,
    scope: Scope,
    query: String,
    prefs: NavPrefs,
    memo: Option<usize>,
    cards: bool,
}

#[derive(Default)]
pub(super) struct Travel {
    back: Vec<Visit>,
    forward: Vec<Visit>,
    jump: Option<(usize, usize)>,
    history: Option<bool>,
    pub created: Option<usize>,
    /// The memo the line says is open but not listed.
    told: Option<usize>,
}

impl App {
    fn visit(&self) -> Visit {
        let tab = self.revamp_tab();
        Visit {
            tab,
            scope: self.revamp_scope(),
            query: self.catalog.revamp.query[tab].clone(),
            prefs: self.catalog.nav.views[tab].clone(),
            memo: self.catalog.selected,
            cards: self.catalog.revamp.card_return,
        }
    }

    pub(super) fn revamp_remember(&mut self) {
        let visit = self.visit();
        let t = &mut self.catalog.revamp.travel;
        if t.back.len() >= 32 {
            t.back.remove(0);
        }
        t.back.push(visit);
        t.forward.clear();
    }

    pub(super) fn revamp_origin_menu(&mut self, ui: &mut egui::Ui, id: usize) {
        if self.catalog.tab > FOLDER_TAB {
            return;
        }
        for tab in [FOLDER_TAB, PROJECT_TAB] {
            let node = self.origin(tab, id);
            let path = node
                .map(|n| self.revamp_path(n))
                .unwrap_or_else(|| "숨겼거나 지운 곳이에요".into());
            let (icon, label) = if tab == FOLDER_TAB {
                (crate::icons::Icon::Folder, "폴더에서 보기")
            } else {
                (crate::icons::Icon::Cards, "프로젝트에서 보기")
            };
            let item = ui.add_enabled_ui(node.is_some(), |ui| {
                crate::icons::menu_item(ui, icon, label, None)
            });
            let r = item
                .inner
                .on_hover_text(&path)
                .on_disabled_hover_text(&path);
            if r.clicked() {
                self.catalog.revamp.travel.jump = Some((tab, id));
                ui.close_menu();
            }
        }
    }

    fn origin(&self, tab: usize, id: usize) -> Option<Location> {
        if !self.catalog_actionable(id) {
            return None;
        }
        if tab == FOLDER_TAB {
            let f = self.catalog.assignments.get(&id).copied();
            if f.is_some_and(|f| !self.revamp_rule_folder_ok(f)) {
                return None;
            }
            Some(Location::Folder(f))
        } else {
            let loc = self.project_note_location(id);
            if !self.valid_project_location(loc) {
                return None;
            }
            Some(Location::Project(match (loc.project, loc.folder) {
                (_, Some(f)) => ProjectBranch::Folder(f),
                (Some(p), _) => ProjectBranch::Project(p),
                _ => ProjectBranch::Unfiled,
            }))
        }
    }

    pub(super) fn revamp_travel_pending(&mut self) {
        if let Some((tab, id)) = self.catalog.revamp.travel.jump.take() {
            let Some(node) = self.origin(tab, id) else {
                return;
            };
            self.revamp_remember();
            self.catalog.tab = tab;
            self.revamp_apply_nav(tab);
            self.catalog.revamp.query[tab].clear();
            self.revamp_nav_act(super::render::NavAct::ClearFilters);
            self.revamp_nav_mut().layout = LAYOUT_THREE;
            self.revamp_select(node, true);
            self.catalog.revamp.folder_unfiled_open = true;
            match node {
                Location::Folder(Some(f)) => self.catalog.folders[f].open = true,
                Location::Project(b) => {
                    self.catalog.project_expanded.insert(b);
                    if let Some(p) = self.data.notes[id].project {
                        let status = self.catalog.nav.status(p).code();
                        self.revamp_nav_mut().fold_status.retain(|s| *s != status);
                    }
                }
                _ => {}
            }
            if let Some(bucket) = super::index::bucket(&self.data.notes[id]) {
                let key = super::revamp::GroupKey::Status(node, bucket);
                let options = &mut self.catalog.revamp.options[tab];
                let nav = &self.catalog.nav.views[tab];
                if bucket != super::index::Bucket::Active && !options.open(key, nav) {
                    options.toggle(key, nav);
                }
                if node.unfiled() {
                    let age = super::index::Age::of(
                        self.data.notes[id].created.date(),
                        Local::now().date_naive(),
                    );
                    let key = super::revamp::GroupKey::Date(node, age);
                    if !options.open(key, nav) {
                        options.toggle(key, nav);
                    }
                }
            }
            self.catalog.revamp.card_return = false;
            self.travel_finish(Some(id));
        } else if let Some(back) = self.catalog.revamp.travel.history.take() {
            let current = self.visit();
            let t = &mut self.catalog.revamp.travel;
            let (from, to) = if back {
                (&mut t.back, &mut t.forward)
            } else {
                (&mut t.forward, &mut t.back)
            };
            let Some(v) = from.pop() else {
                return;
            };
            to.push(current);
            self.catalog.tab = v.tab;
            self.catalog.revamp.query[v.tab] = v.query;
            let n = self.revamp_nav_mut();
            n.layout = v.prefs.layout;
            n.kanban = v.prefs.kanban;
            n.status = v.prefs.status;
            n.period = v.prefs.period;
            n.kind = v.prefs.kind;
            n.schedule = v.prefs.schedule;
            n.starred = v.prefs.starred;
            n.both_unfiled = v.prefs.both_unfiled;
            n.descendants = v.prefs.descendants;
            n.fold_status = v.prefs.fold_status;
            self.catalog.revamp.smart[v.tab] = None;
            self.catalog.revamp.mine[v.tab] = None;
            match v.scope {
                Scope::Group(node) => self.revamp_select(node, true),
                Scope::Smart(s) => self.catalog.revamp.smart[v.tab] = Some(s),
                Scope::User(s) => self.catalog.revamp.mine[v.tab] = Some(s),
            }
            self.catalog.revamp.card_return = v.cards;
            self.travel_finish(v.memo);
        }
    }

    fn travel_finish(&mut self, memo: Option<usize>) {
        let tab = self.revamp_tab();
        self.catalog.nav.views[PROJECT_TAB].last_tab = tab;
        self.catalog.selection.clear();
        self.catalog.dragging = None;
        self.catalog.selected = memo.filter(|&id| self.catalog_actionable(id));
        self.catalog.selected_day = None;
        self.catalog.revamp.scroll_to = self.catalog.selected.map(ScrollTo::Memo);
        let live = self.revamp_nav_live(tab);
        self.revamp_store_nav(tab, &live, live.clone());
        self.saving.request();
    }

    pub(super) fn revamp_travel_bar(&mut self, ui: &mut egui::Ui, order: &[usize]) {
        let tab = self.revamp_tab();
        let offscreen = self.catalog.selected.filter(|id| !order.contains(id));
        let filtered = offscreen.is_some_and(|id| self.revamp_filtered_out(id));
        let offscreen = offscreen.filter(|&id| filtered || self.revamp_folded_away(id));
        let cards = self.revamp_cards_shown();
        // The line would push the text down that is just being written.
        let writing = self.revamp_written_in(ui.ctx());
        let t = &mut self.catalog.revamp.travel;
        let offscreen = offscreen.filter(|id| t.told == Some(*id) || writing != Some(*id));
        t.told = offscreen;
        if let Some(id) = t.created.take() {
            if !order.contains(&id) {
                t.created = Some(id);
            }
        }
        if t.back.is_empty() && t.forward.is_empty() && t.created.is_none() && offscreen.is_none() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for (back, label, available) in [
                (true, "← 이전 위치", !t.back.is_empty()),
                (false, "다음 위치 →", !t.forward.is_empty()),
            ] {
                if available && ui.button(label).clicked() {
                    t.history = Some(back);
                }
            }
            if let Some(id) = offscreen.filter(|_| t.created.is_none()) {
                ui.label(if filtered {
                    "보고 있는 메모는 지금 검색이나 필터에 맞지 않아요"
                } else if cards {
                    "미리보기 중인 메모는 카드에 보이지 않아요"
                } else {
                    "미리보기 중인 메모의 그룹이 접혀 있어요"
                });
                if ui.button("위치 보기").clicked() {
                    t.jump = Some((tab, id));
                }
            }
            if let Some(id) = t.created {
                if ui.button("새 메모가 있는 곳 보기").clicked() {
                    t.jump = Some((tab, id));
                    t.created = None;
                }
                if ui.button("닫기").clicked() {
                    t.created = None;
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::super::appearance::tests::app;
    use super::*;
    #[test]
    fn m8_restore_tab_and_memo() {
        let mut a = app();
        a.catalog.nav.views[PROJECT_TAB].last_tab = FOLDER_TAB;
        a.catalog.nav.views[FOLDER_TAB].last_memo = Some(5);
        a.catalog.nav.views[FOLDER_TAB].body_search = true;
        let saved = a.snapshot(&std::env::temp_dir());
        let mut b = app();
        b.catalog.tab = PROJECT_TAB;
        b.restore(&saved);
        assert_eq!(b.catalog.tab, FOLDER_TAB);
        b.revamp_apply_nav(FOLDER_TAB);
        assert_eq!(b.catalog.selected, Some(5));
        assert!(b.catalog.nav.views[FOLDER_TAB].body_search);
    }

    #[test]
    fn m8_jump_round_trip_and_subtree() {
        let mut a = app();
        a.catalog.tab = FOLDER_TAB;
        a.catalog.revamp.query[FOLDER_TAB] = "test".into();
        a.catalog.nav.views[FOLDER_TAB].starred = true;
        a.catalog.revamp.travel.jump = Some((PROJECT_TAB, 0));
        a.revamp_travel_pending();
        assert_eq!(a.catalog.selected, Some(0));
        assert_eq!(a.catalog.tab, PROJECT_TAB);
        a.catalog.revamp.travel.history = Some(true);
        a.revamp_travel_pending();
        assert_eq!(a.catalog.tab, FOLDER_TAB);
        assert_eq!(a.catalog.revamp.query[FOLDER_TAB], "test");
        assert!(a.catalog.nav.views[FOLDER_TAB].starred);
        a.catalog.revamp.travel.history = Some(false);
        a.revamp_travel_pending();
        assert_eq!(a.catalog.selected, Some(0));
        a.catalog.tab = FOLDER_TAB;
        a.catalog.revamp.query[FOLDER_TAB].clear();
        a.catalog.nav.views[FOLDER_TAB].starred = false;
        a.catalog.nav.views[FOLDER_TAB].descendants = true;
        a.catalog.revamp.three[FOLDER_TAB] = true;
        a.revamp_select(Location::Folder(Some(0)), true);
        let today = Local::now().date_naive();
        assert!(a.revamp_projection(today).1.order.contains(&2));
        a.catalog.hidden_folders.insert(1);
        assert!(!a.revamp_projection(today).1.order.contains(&2));
    }
}
