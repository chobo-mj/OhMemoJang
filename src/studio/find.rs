//! Finding and replacing in one memo: a bar at the top of its own window, so
//! the user stays where the text is.
use super::*;

/// The bar while it is open.
#[derive(Default)]
pub(crate) struct Find {
    query: String,
    with: String,
    /// The line for replacing is shown as well.
    replacing: bool,
    /// The match the user is at.
    at: usize,
    /// The field for the query takes the keyboard in this frame.
    take_keyboard: bool,
    /// Escape was pressed in the window.
    pub(super) close: bool,
    /// Replacements that Ctrl+Z in the bar takes back.
    replaced: usize,
}

impl Find {
    /// Opens the bar with what is selected in the memo, or takes the user
    /// back to it.
    pub(crate) fn open(find: &mut Option<Self>, doc: &crate::composer::Document, replacing: bool) {
        let selected = doc.selected_text();
        let bar = find.get_or_insert_with(Find::default);
        if !selected.is_empty() && !selected.contains('\n') && selected.chars().count() < 60 {
            bar.query = selected;
            bar.at = 0;
        }
        bar.replacing |= replacing;
        bar.take_keyboard = true;
    }
    /// Escape closes the bar first; the memo stays.
    pub(crate) fn escape(&mut self) {
        self.close = true;
    }
}

impl App {
    /// Draws the bar, if it is open, above the text of memo `i`: at the top
    /// of what is left of its window, or of `inside`.
    pub(crate) fn memo_find(
        &mut self,
        ctx: &egui::Context,
        inside: Option<&mut egui::Ui>,
        i: usize,
        find: &mut Option<Find>,
        paper: Color32,
    ) {
        let doc = &mut self.data.notes[i].document;
        let Some(bar) = find else {
            // It can be open in two windows, and is searched in one of them.
            if doc.used_here(ctx) {
                doc.found = Default::default();
            }
            return;
        };
        let tab = doc.active.min(doc.tabs.len().saturating_sub(1));
        let mut ranges = crate::catalog::find_ranges(&doc.tabs[tab].body, &bar.query);
        let query_id = egui::Id::new(("memo_find_query", i));
        let with_id = egui::Id::new(("memo_find_with", i));
        let mut close = bar.close;
        // Right after replacing, the keyboard is still in the bar.
        let here = ctx.memory(|m| m.has_focus(query_id) || m.has_focus(with_id));
        if here
            && bar.replaced > 0
            && ctx.input_mut(|v| v.consume_key(egui::Modifiers::CTRL, egui::Key::Z))
        {
            bar.replaced -= 1;
            doc.undo_replacement();
            ranges = crate::catalog::find_ranges(&doc.tabs[tab].body, &bar.query);
        }
        // How often it is in the memo's other tabs, from the shown one on.
        let count = doc.tabs.len();
        let others: Vec<(usize, usize)> = (1..count)
            .map(|k| (tab + k) % count)
            .filter(|&k| !doc.tabs[k].hidden)
            .map(|k| {
                let found = crate::catalog::find_ranges(&doc.tabs[k].body, &bar.query);
                (k, found.len())
            })
            .filter(|(_, n)| *n > 0)
            .collect();
        let (mut step, mut replace, mut all) = (0isize, false, false);
        let place = egui::TopBottomPanel::top(egui::Id::new(("memo_find", i)))
            .show_separator_line(false)
            .frame(
                egui::Frame::NONE
                    .fill(paper)
                    .inner_margin(egui::Margin::symmetric(12, 3)),
            );
        let draw = |ui: &mut egui::Ui| {
            paper_style(ui, paper);
            ui.spacing_mut().item_spacing = Vec2::new(4., 4.);
            let field = |ui: &mut egui::Ui, text: &mut String, id, hint: &str, right: f32| {
                let width = (ui.available_width() - right).max(50.);
                ui.add(
                    egui::TextEdit::singleline(text)
                        .id(id)
                        .hint_text(hint)
                        .desired_width(width - 12.)
                        .margin(egui::Margin::symmetric(6, 4))
                        .background_color(Color32::from_white_alpha(150)),
                )
            };
            ui.horizontal(|ui| {
                let r = field(ui, &mut bar.query, query_id, "찾을 말", 156.);
                if std::mem::take(&mut bar.take_keyboard) {
                    r.request_focus();
                }
                if r.changed() {
                    bar.at = 0;
                    doc.found.follow = true;
                }
                if r.lost_focus() && ui.input(|v| v.key_pressed(egui::Key::Enter)) {
                    step = if ui.input(|v| v.modifiers.shift) {
                        -1
                    } else {
                        1
                    };
                    // Enter goes on to the next one: the field keeps it.
                    r.request_focus();
                }
                let count = match (bar.query.is_empty(), ranges.len(), others.len()) {
                    (true, ..) => String::new(),
                    (_, 0, 0) => "없음".into(),
                    (_, 0, _) => "다른 탭".into(),
                    (_, n, _) => format!("{}/{n}", bar.at.min(n - 1) + 1),
                };
                let (place, r) = ui.allocate_exact_size(Vec2::new(44., 22.), Sense::hover());
                if !others.is_empty() {
                    let more: usize = others.iter().map(|(_, n)| n).sum();
                    r.on_hover_text(format!("다른 탭에 {more}개 더 있어요 · Enter로 넘어가요"));
                }
                ui.painter().text(
                    place.center(),
                    egui::Align2::CENTER_CENTER,
                    count,
                    egui::FontId::proportional(11.5),
                    ui.visuals().weak_text_color(),
                );
                use crate::icons::{small_icon, Icon};
                if small_icon(ui, Icon::ChevronUp, "앞의 것  Shift+Enter").clicked() {
                    step = -1;
                }
                if small_icon(ui, Icon::ChevronDown, "다음 것  Enter").clicked() {
                    step = 1;
                }
                let swap = format!(
                    "바꾸기  {}",
                    crate::keys::combo(crate::keys::Action::Replace)
                );
                if small_icon(ui, Icon::Edit, &swap).clicked() {
                    bar.replacing = !bar.replacing;
                }
                close |= small_icon(ui, Icon::Close, "닫기  Esc").clicked();
            });
            if bar.replacing {
                ui.horizontal(|ui| {
                    let r = field(ui, &mut bar.with, with_id, "바꿀 말", 112.);
                    if r.lost_focus() && ui.input(|v| v.key_pressed(egui::Key::Enter)) {
                        replace = true;
                        r.request_focus();
                    }
                    ui.add_enabled_ui(!ranges.is_empty(), |ui| {
                        replace |= ui.button("바꾸기").clicked();
                        all = ui
                            .button("모두")
                            .on_hover_text("찾은 것을 모두 바꿔요")
                            .clicked();
                    });
                });
            }
        };
        match inside {
            Some(ui) => place.show_inside(ui, draw),
            None => place.show(ctx, draw),
        };
        if close {
            // The keyboard goes back to the text, at what was found.
            doc.requested_tab = Some(tab);
            doc.requested_selection = Some(
                ranges
                    .get(bar.at)
                    .cloned()
                    .unwrap_or_else(|| doc.selection_range()),
            );
            doc.found = Default::default();
            *find = None;
            return;
        }
        let now = ctx.input(|v| v.time);
        if all && !ranges.is_empty() {
            let count = ranges.len();
            doc.replace_ranges(tab, &ranges, &bar.with, now);
            bar.replaced += 1;
            doc.status = format!("{count}개를 바꿨어요 · Ctrl+Z로 되돌려요");
            bar.at = 0;
        } else if replace && !ranges.is_empty() {
            let at = bar.at.min(ranges.len() - 1);
            doc.replace_ranges(tab, &ranges[at..at + 1], &bar.with, now);
            bar.replaced += 1;
            // What was put in may hold the query itself: go on after it.
            let after = ranges[at].start + bar.with.chars().count();
            let left = crate::catalog::find_ranges(&doc.tabs[tab].body, &bar.query);
            bar.at = left.iter().position(|r| r.start >= after).unwrap_or(0);
            doc.found.follow = true;
        }
        if all || replace || !step.eq(&0) {
            ranges = crate::catalog::find_ranges(&doc.tabs[tab].body, &bar.query);
        }
        // Past the last one, or before the first, it goes on in another tab.
        let ends =
            ranges.is_empty() || step > 0 && bar.at + 1 >= ranges.len() || step < 0 && bar.at == 0;
        let to = if step > 0 {
            others.first()
        } else {
            others.last()
        };
        if let Some(&(k, n)) = to.filter(|_| step != 0 && ends) {
            doc.requested_tab = Some(k);
            bar.at = if step > 0 { 0 } else { n - 1 };
            doc.found.follow = true;
            doc.found.at = bar.at;
            doc.found.ranges = crate::catalog::find_ranges(&doc.tabs[k].body, &bar.query);
            return;
        }
        if step != 0 && !ranges.is_empty() {
            let len = ranges.len() as isize;
            bar.at = (bar.at.min(ranges.len() - 1) as isize + step).rem_euclid(len) as usize;
            doc.found.follow = true;
        }
        bar.at = bar.at.min(ranges.len().saturating_sub(1));
        doc.found.at = bar.at;
        doc.found.ranges = ranges;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::composer::{Format, Span};

    struct Stage {
        app: App,
        w: Window,
        ctx: egui::Context,
        time: f64,
    }
    impl Stage {
        fn new(body: &str) -> Self {
            let mut app = App::sample(Local::now().date_naive());
            app.data.notes[0].body = body.into();
            let mut s = Self {
                app,
                w: Window::new(Mode::Sticker),
                ctx: egui::Context::default(),
                time: 0.,
            };
            s.frame(vec![]);
            s
        }
        fn frame(&mut self, events: Vec<egui::Event>) {
            self.time += 0.1;
            let modifiers = events.iter().rev().find_map(|e| match e {
                egui::Event::Key { modifiers, .. } => Some(*modifiers),
                _ => None,
            });
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(360., 360.))),
                time: Some(self.time),
                modifiers: modifiers.unwrap_or_default(),
                events,
                ..Default::default()
            };
            let (app, w) = (&mut self.app, &mut self.w);
            let _ = self.ctx.run(input, |ctx| {
                app.memo_shortcuts(ctx, 0, w);
                app.memo_find(ctx, None, 0, &mut w.find, Color32::WHITE);
                egui::CentralPanel::default().show(ctx, |ui| {
                    let n = &mut app.data.notes[0];
                    crate::composer::content(ui, &mut n.body, &mut n.document, "find_test");
                });
            });
        }
        fn key(&mut self, key: egui::Key, modifiers: egui::Modifiers) {
            self.frame(vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }]);
        }
        fn type_in(&mut self, text: &str) {
            self.frame(vec![egui::Event::Text(text.into())]);
            self.frame(vec![]);
        }
        fn body(&self) -> &str {
            &self.app.data.notes[0].body
        }
    }

    #[test]
    fn a_memo_is_searched_in_its_own_window() {
        let mut s = Stage::new("사과와 배\n사과 두 개\n포도와 사과");
        s.app.main_open = false;
        s.key(egui::Key::F, egui::Modifiers::CTRL);
        s.frame(vec![]);
        assert!(s.w.find.is_some());
        assert!(!s.app.main_open, "the main window is left alone");
        s.type_in("사과");
        s.frame(vec![]);
        let found = |s: &Stage| {
            let f = &s.app.data.notes[0].document.found;
            (f.ranges.len(), f.at)
        };
        assert_eq!(found(&s), (3, 0));
        // Enter walks on and keeps the keyboard; Shift+Enter goes back.
        s.key(egui::Key::Enter, egui::Modifiers::NONE);
        s.key(egui::Key::Enter, egui::Modifiers::NONE);
        assert_eq!(found(&s), (3, 2));
        s.key(egui::Key::Enter, egui::Modifiers::NONE);
        assert_eq!(found(&s), (3, 0), "round again");
        s.key(egui::Key::Enter, egui::Modifiers::SHIFT);
        assert_eq!(found(&s), (3, 2));
        assert_eq!(s.body(), "사과와 배\n사과 두 개\n포도와 사과");
        // Escape closes the bar, not the memo, and selects what was found.
        s.key(egui::Key::Escape, egui::Modifiers::NONE);
        s.frame(vec![]);
        assert!(s.w.find.is_none() && s.w.open);
        assert_eq!(s.app.data.notes[0].document.selected_text(), "사과");
        assert!(s.app.data.notes[0].document.found.ranges.is_empty());
    }

    #[test]
    fn replacing_keeps_formatting_and_can_be_undone() {
        let mut s = Stage::new("a cat, a cat, a cat");
        let bold = Format {
            bold: true,
            ..Format::default()
        };
        s.app.data.notes[0].document.tabs[0].spans = vec![Span {
            range: 9..12,
            format: bold,
        }];
        s.key(egui::Key::H, egui::Modifiers::CTRL);
        s.frame(vec![]);
        s.type_in("cat");
        s.ctx
            .memory_mut(|m| m.request_focus(egui::Id::new(("memo_find_with", 0usize))));
        s.frame(vec![]);
        s.type_in("wildcat");
        // One at a time: what was put in is not found again at once.
        s.key(egui::Key::Enter, egui::Modifiers::NONE);
        s.frame(vec![]);
        assert_eq!(s.body(), "a wildcat, a cat, a cat");
        let doc = &s.app.data.notes[0].document;
        assert_eq!(doc.tabs[0].spans[0].range, 13..16, "bold stays on its word");
        assert_eq!(doc.found.at, 1);
        // Ctrl+Z in the bar takes back what was replaced, not what was typed.
        s.key(egui::Key::Enter, egui::Modifiers::NONE);
        s.frame(vec![]);
        assert_eq!(s.body(), "a wildcat, a wildcat, a cat");
        s.key(egui::Key::Z, egui::Modifiers::CTRL);
        s.frame(vec![]);
        assert_eq!(s.body(), "a wildcat, a cat, a cat");
        assert_eq!(s.w.find.as_ref().unwrap().with, "wildcat");
        // The keyboard is in the text now: the next one is taken back there.
        s.key(egui::Key::Z, egui::Modifiers::CTRL);
        s.frame(vec![]);
        assert_eq!(s.body(), "a cat, a cat, a cat");
        let spans = &s.app.data.notes[0].document.tabs[0].spans;
        assert_eq!(spans[0].range, 9..12);
    }

    #[test]
    fn finding_goes_on_in_the_other_tabs_of_the_memo() {
        let mut s = Stage::new("a cat");
        let doc = &mut s.app.data.notes[0].document;
        for body in ["nothing here", "two cats, cat"] {
            doc.add_tab();
            let tab = doc.tabs.len() - 1;
            doc.tabs[tab].body = body.into();
        }
        doc.active = 1;
        s.key(egui::Key::F, egui::Modifiers::CTRL);
        s.frame(vec![]);
        s.type_in("cat");
        let shown = |s: &Stage| {
            let doc = &s.app.data.notes[0].document;
            (doc.active, doc.found.at, doc.found.ranges.len())
        };
        assert_eq!(shown(&s), (1, 0, 0));
        let mut seen = vec![];
        for _ in 0..4 {
            s.key(egui::Key::Enter, egui::Modifiers::NONE);
            s.frame(vec![]);
            seen.push(shown(&s));
        }
        assert_eq!(seen, [(2, 0, 2), (2, 1, 2), (0, 0, 1), (2, 0, 2)]);
        s.key(egui::Key::Enter, egui::Modifiers::SHIFT);
        s.frame(vec![]);
        assert_eq!(shown(&s), (0, 0, 1));
    }

    #[test]
    fn a_full_monitor_begins_a_new_layer_of_stickers() {
        let area = Rect::from_min_size(Pos2::ZERO, Vec2::new(1920., 1040.));
        for layout in [Layout::Right, Layout::Left, Layout::Cascade] {
            let places = plan(layout, area, &[Vec2::splat(360.); 40]);
            for (k, p) in places.iter().enumerate() {
                assert!(area.contains(*p), "{layout:?} {k}: {p:?}");
                assert!(!places[..k].contains(p), "{layout:?}: {k} hides another");
            }
        }
    }
}
