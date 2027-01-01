//! The tabs over the wiki: their order, the hidden ones, and the bar.
//!
//! Memos and folders name a tab by its number, so the list of tabs is never
//! reordered: the order and what is hidden are kept beside it.
use crate::extras::WikiRename;
use crate::icons::{self, Icon};
use crate::*;
use egui::{Color32, Rect, Vec2};

/// A tab on its way to another place, and where on it it is held.
#[derive(Clone, Copy)]
struct Carried {
    tab: usize,
    grip: Vec2,
}

/// Where a carried tab would go: before that tab (`None`: to the end), and
/// the line that shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Gap {
    before: Option<usize>,
    x: f32,
    y: egui::Rangef,
}

/// The gap nearest to `p` between tabs that may stand in several rows.
fn gap_at(places: &[(usize, Rect)], p: egui::Pos2) -> Option<Gap> {
    let away = |r: &Rect| (p.y - p.y.clamp(r.top(), r.bottom())).abs();
    let (_, row) = (places.iter()).min_by(|a, b| away(&a.1).total_cmp(&away(&b.1)))?;
    let row = row.y_range();
    let in_row = |r: &Rect| row.contains(r.center().y);
    let mut gap = None;
    for (k, (tab, r)) in places.iter().enumerate() {
        if !in_row(r) {
            continue;
        }
        if p.x < r.center().x {
            return Some(Gap {
                before: Some(*tab),
                x: r.left() - 2.,
                y: r.y_range(),
            });
        }
        gap = Some(Gap {
            before: places.get(k + 1).map(|(tab, _)| *tab),
            x: r.right() + 2.,
            y: r.y_range(),
        });
    }
    gap
}

impl App {
    /// Every tab in the user's order, new ones last, deleted ones included.
    fn wiki_tab_order(&self) -> Vec<usize> {
        let all = self.extra.wiki_tabs.len();
        let mut order = Vec::with_capacity(all);
        for t in self.extra.wiki_tab_order.iter().copied().chain(0..all) {
            if t < all && !order.contains(&t) {
                order.push(t);
            }
        }
        order
    }
    fn hidden_wiki_tabs(&self) -> Vec<usize> {
        let mut tabs = self.wiki_tab_order();
        tabs.retain(|t| {
            self.extra.hidden_wiki_tabs.contains(t)
                && !self.extra.deleted_wiki_tabs.contains(t)
                && *t != self.extra.wiki_tab
        });
        tabs
    }
    /// The tabs of the bar. A hidden one is there while it is open, which a
    /// search or a link can do.
    fn shown_wiki_tabs(&self) -> Vec<usize> {
        let mut tabs = self.wiki_tab_order();
        tabs.retain(|t| {
            !self.extra.deleted_wiki_tabs.contains(t)
                && (*t == self.extra.wiki_tab || !self.extra.hidden_wiki_tabs.contains(t))
        });
        tabs
    }
    /// The tab to open when none is chosen.
    pub fn first_wiki_tab(&self) -> usize {
        let mut tabs = self.wiki_tab_order();
        tabs.retain(|t| !self.extra.deleted_wiki_tabs.contains(t));
        let hidden = &self.extra.hidden_wiki_tabs;
        let first = tabs.iter().find(|t| !hidden.contains(t));
        first.or(tabs.first()).copied().unwrap_or(0)
    }
    /// Puts a tab before another one, or after all that are shown.
    fn move_wiki_tab(&mut self, tab: usize, before: Option<usize>) {
        if before == Some(tab) {
            return;
        }
        let shown = self.shown_wiki_tabs();
        let last = shown.iter().rfind(|t| **t != tab).copied();
        let mut order = self.wiki_tab_order();
        order.retain(|t| *t != tab);
        let place = |t: usize| order.iter().position(|o| *o == t);
        let at = match before {
            Some(b) => place(b),
            None => last.and_then(place).map(|k| k + 1),
        };
        order.insert(at.unwrap_or(order.len()), tab);
        self.extra.wiki_tab_order = order;
        self.saving.request();
    }
    fn hide_wiki_tab(&mut self, tab: usize) {
        if self.extra.wiki_tab == tab {
            let row = self.shown_wiki_tabs();
            let k = row.iter().position(|t| *t == tab).unwrap_or(0);
            let next = row.get(k + 1).or(k.checked_sub(1).and_then(|k| row.get(k)));
            let Some(&next) = next else { return };
            self.open_wiki_tab(next);
        }
        self.extra.hidden_wiki_tabs.insert(tab);
        let name = self.extra.wiki_tabs[tab].trim();
        self.toast = format!("‘{name}’ 탭을 숨겼어요 · 탭 줄 끝의 눈 아이콘으로 다시 꺼내요");
        self.saving.request();
    }
    /// Switching tabs changes only the tree; open memos stay.
    fn open_wiki_tab(&mut self, tab: usize) {
        self.extra.wiki_tab = tab;
        self.extra.folder_selected = None;
    }

    fn wiki_tab_button(&self, ui: &mut egui::Ui, t: usize) -> egui::Response {
        let tone = ui::t(ui);
        let paper = ui::paper(ui);
        let on = self.extra.wiki_tab == t;
        let base = (self.extra.wiki_tab_colors.get(&t).copied()).unwrap_or(if paper {
            ui::MEMO_YELLOW
        } else {
            ui::accent(ui)
        });
        let text = RichText::new(shorten(&self.extra.wiki_tabs[t], 24))
            .size(13.)
            .strong()
            .color(if on { tone.ink } else { tone.muted });
        let fill = if on && paper {
            ui::lerp_color(Color32::WHITE, base, 0.68)
        } else if on && ui::variant(ui) == 2 {
            ui::lerp_color(tone.field, base, 0.28)
        } else if on {
            ui::lerp_color(tone.bg, base, 0.20)
        } else {
            tone.sidebar
        };
        let corners = if paper {
            egui::CornerRadius {
                nw: 8,
                ne: 8,
                sw: 1,
                se: 1,
            }
        } else {
            egui::CornerRadius::same(8)
        };
        let button = egui::Button::new(text)
            .fill(fill)
            .stroke(egui::Stroke::new(
                1.0_f32,
                if on { base } else { tone.line },
            ))
            .corner_radius(corners)
            // Whole, into the next row if there is no room in this one.
            .wrap_mode(egui::TextWrapMode::Extend)
            .min_size(Vec2::new(72., 34.))
            .sense(egui::Sense::click_and_drag());
        ui.add(button)
    }

    pub fn wiki_tabs_bar(&mut self, ui: &mut egui::Ui) {
        let key = ui.id().with("wiki_tab_carried");
        let mut carried = ui.data(|d| d.get_temp::<Carried>(key));
        if carried.is_some() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            carried = None;
            ui.ctx().stop_dragging();
        }
        let row = self.shown_wiki_tabs();
        let mut places = Vec::with_capacity(row.len());
        let mut let_go = false;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            for &t in &row {
                if self.extra.wiki_rename == Some(WikiRename::Tab(t)) {
                    let name = &mut self.extra.wiki_tabs[t];
                    let fresh = &mut self.extra.wiki_rename_focus;
                    let (rect, done) = ui::rename_field(ui, name, fresh, 90.);
                    if done {
                        self.extra.wiki_rename = None;
                    }
                    places.push((t, rect));
                    continue;
                }
                let away = carried.is_some_and(|c| c.tab == t);
                let r = ui
                    .scope(|ui| {
                        if away {
                            ui.multiply_opacity(0.35);
                        }
                        self.wiki_tab_button(ui, t)
                    })
                    .inner;
                places.push((t, r.rect));
                if r.drag_started_by(egui::PointerButton::Primary) {
                    let press = ui.input(|i| i.pointer.press_origin());
                    carried = press.map(|p| Carried {
                        tab: t,
                        grip: p - r.rect.min,
                    });
                }
                let_go |= away && !ui.ctx().is_being_dragged(r.id);
                if r.clicked() {
                    self.open_wiki_tab(t);
                }
                let mut rename = r.double_clicked();
                float::context_menu(&r, 200., |ui| {
                    self.list_create_items(ui, crate::catalog::Place::Wiki(Some(t), None));
                    ui.separator();
                    rename |= icons::menu_item(ui, Icon::Edit, "이름 바꾸기", None).clicked();
                    self.wiki_tab_colors_menu(ui, t);
                    ui.separator();
                    ui.add_enabled_ui(row.len() > 1, |ui| {
                        if icons::menu_item(ui, Icon::EyeOff, "숨기기", None).clicked() {
                            self.hide_wiki_tab(t);
                        }
                        if icons::menu_item(ui, Icon::Trash, "삭제", None).clicked() {
                            self.ask_delete(crate::catalog::Holder::WikiTab(t));
                        }
                    });
                });
                if rename {
                    self.extra.wiki_rename = Some(WikiRename::Tab(t));
                    self.extra.wiki_rename_focus = true;
                }
                let name = &self.extra.wiki_tabs[t];
                let mut tip = "끌어서 순서 바꾸기 · 우클릭해서 이름, 색, 숨기기".to_owned();
                if shorten(name, 24) != *name {
                    tip = format!("{name}\n{tip}");
                }
                let r = r.on_hover_text(tip);
                self.targets.push(dragging::Target {
                    viewport: ui.ctx().viewport_id(),
                    layer: ui.layer_id(),
                    rect: r.rect.intersect(ui.clip_rect()),
                    kind: dragging::Destination::WikiTab(t),
                });
            }
            self.wiki_tab_adder(ui);
            self.hidden_wiki_tabs_button(ui);
        });
        let Some(c) = carried else {
            ui.data_mut(|d| d.remove::<Carried>(key));
            return;
        };
        let pointer = ui.ctx().pointer_latest_pos();
        let gap = pointer.and_then(|p| gap_at(&places, p));
        if let_go {
            ui.data_mut(|d| d.remove::<Carried>(key));
            if let Some(gap) = gap {
                self.move_wiki_tab(c.tab, gap.before);
            }
            return;
        }
        ui.data_mut(|d| d.insert_temp(key, c));
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        if let Some(gap) = gap {
            let line = Rect::from_x_y_ranges(gap.x - 1.5..=gap.x + 1.5, gap.y);
            ui.painter().rect_filled(line, 1.5, ui::accent(ui));
        }
        if let Some(p) = pointer {
            egui::Area::new(key)
                .order(egui::Order::Tooltip)
                .interactable(false)
                .constrain(false)
                .fixed_pos(p - c.grip)
                .show(ui.ctx(), |ui| {
                    ui.multiply_opacity(0.85);
                    self.wiki_tab_button(ui, c.tab);
                });
        }
    }

    fn wiki_tab_colors_menu(&mut self, ui: &mut egui::Ui, t: usize) {
        ui.add_space(4.);
        ui.horizontal_wrapped(|ui| {
            let side = (ui.available_width() / 5.).floor();
            ui.spacing_mut().item_spacing = Vec2::new(0., 2.);
            for c in PALETTE {
                let size = Vec2::new(side, 24.);
                let (rect, r) = ui.allocate_exact_size(size, egui::Sense::click());
                let edge = egui::Stroke::new(1.0_f32, ui::t(ui).line);
                ui.painter().circle(rect.center(), 8.5, c, edge);
                if self.extra.wiki_tab_colors.get(&t) == Some(&c) || r.hovered() {
                    let ring = egui::Stroke::new(2.0_f32, ui::accent(ui));
                    ui.painter().circle_stroke(rect.center(), 10., ring);
                }
                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.extra.wiki_tab_colors.insert(t, c);
                }
            }
        });
    }

    fn wiki_tab_adder(&mut self, ui: &mut egui::Ui) {
        let tone = ui::t(ui);
        let plus = egui::Button::new(RichText::new("+").size(14.))
            .fill(tone.sidebar)
            .stroke(egui::Stroke::new(1.0_f32, tone.line))
            .corner_radius(8.)
            .min_size(Vec2::new(32., 30.));
        if ui.add(plus).on_hover_text("새 위키 탭").clicked() {
            let t = self.extra.wiki_tabs.len();
            self.extra.wiki_tabs.push(format!("위키 {}", t + 1));
            self.open_wiki_tab(t);
        }
    }

    fn hidden_wiki_tabs_button(&mut self, ui: &mut egui::Ui) {
        let hidden = self.hidden_wiki_tabs();
        if hidden.is_empty() {
            return;
        }
        let r = icons::icon_button(ui, Icon::EyeOff, "숨긴 탭");
        let popup = ui.id().with("hidden_wiki_tabs");
        if r.clicked() {
            ui.memory_mut(|m| m.toggle_popup(popup));
        }
        float::popup(ui, popup, &r, 200., |ui| {
            for t in hidden {
                let name = &self.extra.wiki_tabs[t];
                if icons::menu_item(ui, Icon::Eye, name, None).clicked() {
                    self.extra.hidden_wiki_tabs.remove(&t);
                    self.open_wiki_tab(t);
                    self.saving.request();
                    ui.memory_mut(|m| m.toggle_popup(popup));
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;
    fn app(tabs: usize) -> App {
        let mut a = App::sample(NaiveDate::from_ymd_opt(2026, 12, 27).unwrap());
        a.extra.wiki_tabs = (1..=tabs).map(|n| format!("위키 {n}")).collect();
        a
    }

    #[test]
    fn tabs_keep_the_order_they_are_given_and_new_ones_come_last() {
        let mut a = app(4);
        assert_eq!(a.shown_wiki_tabs(), [0, 1, 2, 3]);
        a.move_wiki_tab(3, Some(1));
        assert_eq!(a.shown_wiki_tabs(), [0, 3, 1, 2]);
        a.move_wiki_tab(0, None);
        assert_eq!(a.shown_wiki_tabs(), [3, 1, 2, 0]);
        a.move_wiki_tab(1, Some(1));
        assert_eq!(a.shown_wiki_tabs(), [3, 1, 2, 0]);
        a.extra.wiki_tabs.push("새 탭".into());
        assert_eq!(a.shown_wiki_tabs(), [3, 1, 2, 0, 4]);
        assert_eq!(a.first_wiki_tab(), 3);
        // Numbers that lead nowhere and doubles do no harm.
        a.extra.wiki_tab_order = vec![9, 2, 2, 0];
        assert_eq!(a.shown_wiki_tabs(), [2, 0, 1, 3, 4]);
    }

    #[test]
    fn a_hidden_tab_leaves_the_bar_and_keeps_its_place() {
        let mut a = app(3);
        a.move_wiki_tab(2, Some(0));
        a.open_wiki_tab(0);
        a.hide_wiki_tab(0);
        assert_eq!(a.extra.wiki_tab, 1, "its neighbour opens");
        assert_eq!(a.shown_wiki_tabs(), [2, 1]);
        assert_eq!(a.hidden_wiki_tabs(), [0]);
        // Moved past the hidden one, that stays between.
        a.move_wiki_tab(2, None);
        assert_eq!(a.wiki_tab_order(), [0, 1, 2]);
        // Opened from elsewhere it is shown as long as it is open.
        a.open_wiki_tab(0);
        assert_eq!(a.shown_wiki_tabs(), [0, 1, 2]);
        a.open_wiki_tab(1);
        assert_eq!(a.shown_wiki_tabs(), [1, 2]);
        assert_eq!(a.first_wiki_tab(), 1);
        // The last one in the bar cannot be hidden.
        a.hide_wiki_tab(1);
        a.hide_wiki_tab(2);
        assert_eq!(a.shown_wiki_tabs(), [2]);
    }

    #[test]
    fn without_a_shown_tab_a_hidden_one_opens_and_deleted_ones_never() {
        let mut a = app(3);
        a.extra.deleted_wiki_tabs = [0].into();
        a.extra.hidden_wiki_tabs = [1].into();
        assert_eq!(a.first_wiki_tab(), 2);
        a.extra.deleted_wiki_tabs.insert(2);
        assert_eq!(a.first_wiki_tab(), 1);
        a.extra.deleted_wiki_tabs.insert(1);
        assert_eq!(a.first_wiki_tab(), 0, "nothing panics without tabs");
    }

    #[test]
    fn the_gap_nearest_to_the_pointer_takes_the_tab() {
        let r = |x: f32, y: f32| Rect::from_min_size(pos2(x, y), Vec2::new(72., 34.));
        let places = [(5, r(0., 0.)), (7, r(76., 0.)), (2, r(0., 40.))];
        let before = |x, y| gap_at(&places, pos2(x, y)).unwrap().before;
        assert_eq!(before(10., 10.), Some(5));
        assert_eq!(before(60., 10.), Some(7));
        assert_eq!(before(140., 10.), Some(2), "the end of the first row");
        assert_eq!(before(10., 50.), Some(2));
        assert_eq!(before(500., 300.), None, "below and to the right");
        assert_eq!(gap_at(&[], pos2(0., 0.)), None);
    }

    /// A tab for which the row has no room left goes into the next one: its
    /// name used to be broken into two lines there.
    #[test]
    fn a_tabs_name_stays_on_one_line_at_every_width() {
        for width in (400..=1000).step_by(20) {
            let mut a = app(6);
            a.extra.wiki_tabs[1] = "개인 공부".into();
            a.extra.wiki_tabs[3] = "아주 긴 이름을 가진 위키 탭이 하나 있어요 ".repeat(3);
            let ctx = egui::Context::default();
            for _ in 0..2 {
                let size = Vec2::new(width as f32, 400.);
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), size)),
                    ..Default::default()
                };
                a.targets.clear();
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| a.wiki_tabs_bar(ui));
                });
            }
            assert_eq!(a.targets.len(), 6);
            for t in &a.targets {
                assert!(t.rect.height() < 36., "{:?} at {width}", t.rect);
                assert!(t.rect.right() <= width as f32, "{:?} at {width}", t.rect);
            }
        }
    }

    /// With the real widgets: a tab pulled over another one's far half goes
    /// behind it, and Escape leaves everything as it was.
    #[test]
    fn a_tab_is_dragged_along_the_bar() {
        let press = |at, pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let moved = egui::Event::PointerMoved;
        for escape in [false, true] {
            let mut a = app(3);
            let ctx = egui::Context::default();
            let mut time = 0.;
            let mut frame = |a: &mut App, events: Vec<egui::Event>| {
                time += 0.1;
                let input = egui::RawInput {
                    time: Some(time),
                    events,
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), Vec2::new(700., 300.))),
                    ..Default::default()
                };
                a.targets.clear();
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| a.wiki_tabs_bar(ui));
                });
                (a.targets.iter())
                    .map(|t| t.rect.center())
                    .collect::<Vec<_>>()
            };
            let tabs = frame(&mut a, vec![]);
            frame(&mut a, vec![moved(tabs[0]), press(tabs[0], true)]);
            let to = tabs[2] + Vec2::new(-10., 0.);
            frame(&mut a, vec![moved(tabs[1])]);
            frame(&mut a, vec![moved(to)]);
            if escape {
                let key = egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Default::default(),
                };
                frame(&mut a, vec![key]);
            }
            frame(&mut a, vec![press(to, false)]);
            frame(&mut a, vec![]);
            let want: &[usize] = if escape { &[0, 1, 2] } else { &[1, 0, 2] };
            assert_eq!(a.shown_wiki_tabs(), want, "escape: {escape}");
            assert_eq!(a.extra.wiki_tab, 0, "a drag opens nothing");
        }
    }

    /// One press ends the writing of a name and already does its work.
    #[test]
    fn a_tab_is_opened_or_dragged_while_another_is_being_renamed() {
        let press = |at, pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let moved = egui::Event::PointerMoved;
        for drag in [false, true] {
            let mut a = app(4);
            a.extra.wiki_tabs[0] = "이름이 조금 더 긴 탭".into();
            let ctx = egui::Context::default();
            let mut time = 0.;
            let mut frame = |a: &mut App, events: Vec<egui::Event>| {
                time += 0.1;
                let input = egui::RawInput {
                    time: Some(time),
                    events,
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), Vec2::new(700., 300.))),
                    ..Default::default()
                };
                a.targets.clear();
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| a.wiki_tabs_bar(ui));
                });
                let tab = |t: &dragging::Target| match t.kind {
                    dragging::Destination::WikiTab(k) => (k, t.rect),
                    _ => unreachable!(),
                };
                a.targets
                    .iter()
                    .map(tab)
                    .collect::<std::collections::HashMap<_, _>>()
            };
            a.extra.wiki_rename = Some(WikiRename::Tab(0));
            a.extra.wiki_rename_focus = true;
            frame(&mut a, vec![]);
            frame(&mut a, vec![egui::Event::Text("가".into())]);
            assert!(a.extra.wiki_tabs[0].contains('가'), "written in");
            let tabs = frame(&mut a, vec![]);
            let at = tabs[&3].center();
            frame(&mut a, vec![moved(at), press(at, true)]);
            if drag {
                let tabs = frame(&mut a, vec![moved(at + Vec2::new(-20., 0.))]);
                let to = tabs[&1].left_center() + Vec2::new(5., 0.);
                frame(&mut a, vec![moved(to)]);
                frame(&mut a, vec![press(to, false)]);
                assert_eq!(a.shown_wiki_tabs(), [0, 3, 1, 2]);
            } else {
                frame(&mut a, vec![press(at, false)]);
                assert_eq!(a.extra.wiki_tab, 3);
            }
            assert!(a.extra.wiki_rename.is_none());
        }
    }

    #[test]
    fn a_hidden_tab_that_was_deleted_comes_back_into_the_bar() {
        let mut a = app(3);
        a.data.notes[0].wiki = true;
        a.data.notes[0].folder = None;
        a.data.notes[0].wiki_tab = Some(1);
        a.hide_wiki_tab(1);
        // It is open once more, and deleted there.
        a.open_wiki_tab(1);
        a.trash_wiki_tab(1);
        a.open_wiki_tab(a.first_wiki_tab());
        assert_eq!(a.shown_wiki_tabs(), [0, 2]);
        a.restore_note(0);
        assert_eq!(a.shown_wiki_tabs(), [0, 1, 2]);
    }

    /// Pictures of the bar: a tab on its way, the hidden ones, and the menu.
    #[test]
    #[ignore]
    fn wiki_tab_pictures() {
        use crate::picture::Camera;
        let press = |at, pressed, button| egui::Event::PointerButton {
            pos: at,
            button,
            pressed,
            modifiers: Default::default(),
        };
        let left = egui::PointerButton::Primary;
        for dark in [false, true] {
            let mut a = app(4);
            a.dark = dark;
            a.page = 1;
            a.extra.wiki_tabs[1] = "회의 자료".into();
            a.extra.wiki_tabs[2] = "업무 노트".into();
            a.extra.hidden_wiki_tabs.insert(3);
            let name = |n: &str| format!("wiki_{n}{}", if dark { "_dark" } else { "" });
            let mut cam = Camera::new(Vec2::new(1100., 600.));
            let mut tabs = vec![];
            let mut shoot = |cam: &mut Camera, events: Vec<egui::Event>| {
                a.targets.clear();
                cam.frame(events, |ctx| {
                    a.theme(ctx);
                    a.main_ui(ctx);
                });
                tabs = (a.targets.iter())
                    .filter(|t| matches!(t.kind, dragging::Destination::WikiTab(_)))
                    .map(|t| t.rect.center())
                    .collect();
                tabs.clone()
            };
            for _ in 0..3 {
                shoot(&mut cam, vec![]);
            }
            let at = shoot(&mut cam, vec![]);
            cam.save("", &name("tabs"));
            shoot(
                &mut cam,
                vec![egui::Event::PointerMoved(at[0]), press(at[0], true, left)],
            );
            shoot(&mut cam, vec![egui::Event::PointerMoved(at[1])]);
            let to = at[1] + Vec2::new(30., 6.);
            shoot(&mut cam, vec![egui::Event::PointerMoved(to)]);
            shoot(&mut cam, vec![]);
            cam.save("", &name("tab_carried"));
            shoot(&mut cam, vec![press(to, false, left)]);
            let right = egui::PointerButton::Secondary;
            shoot(
                &mut cam,
                vec![egui::Event::PointerMoved(at[1]), press(at[1], true, right)],
            );
            shoot(&mut cam, vec![press(at[1], false, right)]);
            for _ in 0..6 {
                shoot(&mut cam, vec![]);
            }
            cam.save("메모 메뉴", &name("tab_menu"));
        }
    }
}
