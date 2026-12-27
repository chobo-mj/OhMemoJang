//! The preview with no memo chosen (M5.6). Instead of an empty panel it
//! shows what the selected group holds — its path, numbers, description,
//! representative memo and nearest dated memos, each a click away from the
//! preview — and the view's keys. Nothing changes until a memo is picked.

use super::index::Location;
use super::nav::{self, NodeKey};
use super::revamp::ScrollTo;
use super::*;
use crate::icons::Icon;
use std::rc::Rc;

/// Dated memos listed at most.
const UPCOMING: usize = 5;

/// What a group holds, itself and below.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Glance {
    pub title: String,
    pub path: String,
    pub description: Option<String>,
    /// Its representative memo while it is a shown member.
    pub pinned: Option<usize>,
    pub active: usize,
    pub completed: usize,
    pub wiki: usize,
    pub overdue: usize,
    /// Active dated memos, earliest first.
    pub upcoming: Vec<(usize, NaiveDate)>,
}

impl App {
    /// The group the empty preview tells about: the selected real group.
    fn revamp_glance_group(&self) -> Option<Location> {
        let tab = self.revamp_tab();
        if self.catalog.revamp.smart[tab].is_some() || self.catalog.revamp.mine[tab].is_some() {
            return None;
        }
        if tab == FOLDER_TAB {
            self.catalog
                .folder_selected
                .filter(|&f| self.catalog.folders.get(f).is_some_and(|x| !x.deleted))
                .map(|f| Location::Folder(Some(f)))
        } else {
            self.catalog
                .project_branch
                .filter(|&b| {
                    self.project_branch_location(b).is_some_and(|loc| {
                        loc.project.is_some() && self.valid_project_location(loc)
                    })
                })
                .map(Location::Project)
        }
    }

    /// What `node` holds on `today`, kept while nothing it reads changed.
    pub(super) fn revamp_glance(&mut self, node: Location, today: NaiveDate) -> Rc<Glance> {
        let index = self.revamp_index();
        let group = NodeKey::of_location(node);
        let (title, path) = (self.revamp_key_name(group), self.revamp_path(node));
        let hidden = self.catalog_hidden_mask();
        let key = crate::lists::key((
            node,
            self.catalog.revamp.index_epoch(),
            today,
            self.catalog.nav.revision,
            self.data.notes.revision(),
            (&title, &path, &hidden),
        ));
        if let Some((k, glance)) = &self.catalog.revamp.glance {
            if *k == key {
                return glance.clone();
            }
        }
        let mut stack = vec![node];
        let mut seen = HashSet::new();
        let mut active = Vec::new();
        let (mut completed, mut wiki) = (0, 0);
        while let Some(n) = stack.pop() {
            if !seen.insert(n)
                || matches!(n, Location::Folder(Some(f)) if hidden.get(f) == Some(&true))
            {
                continue;
            }
            if let Some(m) = index.groups.get(&n) {
                active.extend(m.active.iter().copied().filter(|&id| self.visible(id)));
                completed += m.completed.iter().filter(|&&id| self.visible(id)).count();
                wiki += m.wiki.iter().filter(|&&id| self.visible(id)).count();
            }
            if let Some(children) = index.children.get(&n) {
                stack.extend(children.iter().copied());
            }
        }
        let notes = &self.data.notes;
        let overdue = active
            .iter()
            .filter(|&&id| nav::overdue(&notes[id], today))
            .count();
        // The nearest ones from today on, then what is left over from before.
        let mut upcoming: Vec<(usize, NaiveDate)> = active
            .iter()
            .filter_map(|&id| {
                let n = &notes[id];
                Some((id, n.next_on(today).or(n.date)?))
            })
            .collect();
        upcoming.sort_by_key(|&(id, day)| (day < today, (day - today).num_days().abs(), id));
        upcoming.truncate(UPCOMING);
        let note = self.catalog.nav.group_note(group);
        let glance = Rc::new(Glance {
            title,
            path,
            description: note
                .map(|n| n.text.trim().to_string())
                .filter(|t| !t.is_empty()),
            // A representative memo is a direct member (as the tree pins it).
            pinned: note.and_then(|n| n.pinned).filter(|&id| {
                self.visible(id)
                    && index
                        .groups
                        .get(&node)
                        .is_some_and(|m| m.active.contains(&id))
            }),
            active: active.len(),
            completed,
            wiki,
            overdue,
            upcoming,
        });
        self.catalog.revamp.glance = Some((key, glance.clone()));
        glance
    }

    /// The preview of the project and folder views while no memo is
    /// chosen.
    pub(super) fn revamp_empty_preview(&mut self, ui: &mut egui::Ui, height: f32) {
        let today = Local::now().date_naive();
        let glance = self
            .revamp_glance_group()
            .map(|node| self.revamp_glance(node, today));
        let tone = ui::t(ui);
        let mut pick = None;
        egui::Frame::NONE
            .fill(if ui::paper(ui) {
                Color32::WHITE
            } else {
                tone.sidebar
            })
            .stroke(Stroke::new(1_f32, tone.line))
            .corner_radius(if ui::variant(ui) == 2 { 16. } else { 12. })
            .inner_margin(18.)
            .show(ui, |ui| {
                ui.set_min_height(height - 36.);
                ui.set_min_width(ui.available_width());
                ui::section_header(ui, Icon::Notes, "미리보기", None);
                ui::divider(ui);
                match glance {
                    Some(g) => pick = Self::revamp_glance_body(ui, &g, &self.data.notes),
                    None => {
                        ui.add_space((height * 0.18 - 26.).max(0.));
                        ui::empty_state(
                            ui,
                            Icon::Notes,
                            "선택한 메모가 없습니다",
                            "목록에서 메모를 고르면 여기에서 바로 읽고 고칠 수 있습니다",
                        );
                    }
                }
                ui.add_space(14.);
                ui::caption(ui, "단축키");
                for line in [
                    "↑↓ 메모 고르기 · ←→ 그룹 접기·펴기 · Shift+↑↓ 여러 개",
                    "M 이동 · / 검색 · Delete 휴지통 · F2 이름 · Ctrl+Z 되돌리기",
                ] {
                    ui::hint(ui, line);
                }
            });
        if let Some(id) = pick {
            self.catalog.selected = Some(id);
            self.catalog.selected_day = self.data.notes[id].date;
            self.catalog.revamp.scroll_to = Some(ScrollTo::Memo(id));
        }
    }

    /// The group's part of the empty preview; returns a memo picked.
    fn revamp_glance_body(ui: &mut egui::Ui, g: &Glance, notes: &[Note]) -> Option<usize> {
        let tone = ui::t(ui);
        let mut pick = None;
        ui.add_space(6.);
        ui.add(egui::Label::new(RichText::new(&g.title).strong().size(16.)).truncate());
        if g.path != g.title {
            ui::hint(ui, &g.path);
        }
        ui.add_space(4.);
        ui.label(format!(
            "미완료 {} · 완료 {} · 위키 {}",
            g.active, g.completed, g.wiki
        ));
        if g.overdue > 0 {
            ui.label(
                RichText::new(format!("기한 초과 {}", g.overdue))
                    .color(ui.visuals().error_fg_color),
            );
        }
        if let Some(text) = &g.description {
            ui.add_space(6.);
            ui.add(egui::Label::new(RichText::new(text).color(tone.muted)).wrap());
        }
        let mut memo = |ui: &mut egui::Ui, id: usize, meta: String| {
            let title = notes[id].title.trim();
            let title = if title.is_empty() {
                "제목 없음"
            } else {
                title
            };
            let r = ui
                .horizontal(|ui| {
                    if !meta.is_empty() {
                        ui.label(RichText::new(meta).small().color(tone.muted));
                    }
                    ui.add(
                        egui::Label::new(RichText::new(title).color(ui::accent(ui)))
                            .truncate()
                            .sense(Sense::click()),
                    )
                })
                .inner;
            if r.on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("미리보기로 열기")
                .clicked()
            {
                pick = Some(id);
            }
        };
        if let Some(id) = g.pinned {
            ui.add_space(10.);
            ui::caption(ui, "대표 메모");
            memo(ui, id, String::new());
        }
        if !g.upcoming.is_empty() {
            ui.add_space(10.);
            ui::caption(ui, "가까운 일정");
            for &(id, day) in &g.upcoming {
                memo(ui, id, day.format("%m.%d").to_string());
            }
        }
        ui.add_space(8.);
        ui::hint(ui, "메모를 고르면 여기에서 바로 읽고 고칠 수 있습니다");
        pick
    }
}

#[cfg(test)]
mod tests {
    use super::super::appearance::tests::{app, texts};
    use super::super::nav::GroupNote;
    use super::super::panes::tests::{click, run, text_at, today};
    use super::*;

    #[test]
    fn g01_a_selected_group_fills_the_empty_preview_and_its_memos_open() {
        let mut app = app();
        // A: memo 0 itself, B (memo 1) and B1 (memo 2) below; C (3) too.
        app.data.notes[1].date = Some(today() - chrono::Duration::days(2));
        app.data.notes[2].done = true;
        app.catalog.nav.set_group_note(
            NodeKey::Folder(0),
            GroupNote {
                text: "분기별 자료".into(),
                pinned: Some(0),
                ..Default::default()
            },
        );
        let g = app.revamp_glance(Location::Folder(Some(0)), today());
        assert_eq!((g.active, g.completed, g.wiki), (3, 1, 0), "A and below");
        assert_eq!(g.overdue, 1);
        assert_eq!(g.pinned, Some(0));
        // What is ahead comes first, what is overdue after it.
        let days: Vec<NaiveDate> = g.upcoming.iter().map(|u| u.1).collect();
        assert_eq!(days.last(), Some(&(today() - chrono::Duration::days(2))));
        assert_eq!(g.upcoming.last().map(|u| u.0), Some(1));
        assert_eq!(g.description.as_deref(), Some("분기별 자료"));
        // Drawn while A is selected and no memo is.
        let ctx = egui::Context::default();
        app.catalog.folder_selected = Some(0);
        run(&mut app, &ctx, 1200., vec![]);
        let out = run(&mut app, &ctx, 1200., vec![]);
        let shown: Vec<String> = texts(&out).into_iter().map(|(t, _)| t).collect();
        // The screen counts overdue memos on the real day.
        let now = app.revamp_glance(Location::Folder(Some(0)), Local::now().date_naive());
        let overdue = format!("기한 초과 {}", now.overdue);
        for want in [
            "미완료 3 · 완료 1 · 위키 0",
            overdue.as_str(),
            "분기별 자료",
            "대표 메모",
            "가까운 일정",
        ] {
            assert!(shown.iter().any(|t| t == want), "{want}: {shown:?}");
        }
        assert!(!shown.iter().any(|t| t == "선택한 메모가 없습니다"));
        // A memo there opens in the preview.
        let at = texts(&out)
            .into_iter()
            .filter(|(t, _)| t == "메모 0")
            .map(|(_, r)| r)
            .max_by(|a, b| a.left().total_cmp(&b.left()))
            .expect("the representative memo, rightmost")
            .center();
        click(&mut app, &ctx, 1200., at);
        assert_eq!(app.catalog.selected, Some(0));
    }

    #[test]
    fn g02_no_group_says_so_and_shows_the_keys() {
        let mut app = app();
        let ctx = egui::Context::default();
        run(&mut app, &ctx, 1200., vec![]);
        let out = run(&mut app, &ctx, 1200., vec![]);
        text_at(&out, "선택한 메모가 없습니다");
        text_at(&out, "단축키");
        let shown: Vec<String> = texts(&out).into_iter().map(|(t, _)| t).collect();
        assert!(
            shown.iter().any(|t| t.starts_with("M 이동 · / 검색")),
            "{shown:?}"
        );
    }
}
