//! The bar of icons that comes with the selected cells: it floats beside
//! their table, wherever that is scrolled to, and moves nothing.
use super::cell_look::{self, Looks};
use super::*;
use crate::icons::Icon;

const SIDE: f32 = 24.;
const PAD: f32 = 3.;
const GAP: f32 = 2.;
/// How long the red button waits for the second press.
const ARMED_SECS: f64 = 3.;

/// What the bar needs to know of the table.
pub(super) struct Bar<'a> {
    pub id: Id,
    /// The whole table on the screen, also what is scrolled out of view.
    pub table: Rect,
    /// The selected cells, and the one being worked in.
    pub cells: Rect,
    pub head: Rect,
    /// The part of the text that is seen.
    pub view: Rect,
    pub looks: &'a Looks,
}

/// The buttons, from the first to give way in a narrow memo to the last.
/// The menu has the first two as well.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Button {
    AddCol,
    AddRow,
    CopyText,
    Copy,
    Delete,
    Fill,
    Text,
    More,
}
/// As they stand in the bar.
const ORDER: [Button; 8] = [
    Button::Fill,
    Button::Text,
    Button::AddRow,
    Button::AddCol,
    Button::Copy,
    Button::CopyText,
    Button::Delete,
    Button::More,
];

fn fitting(width: f32) -> Vec<Button> {
    let room = ((width - 2. * PAD) / SIDE).floor().max(1.) as usize;
    let gone = ORDER.len().saturating_sub(room);
    (ORDER.into_iter())
        .filter(|b| *b as usize >= gone)
        .collect()
}

/// Where the bar goes: above the table, or else below it. Where neither is
/// in view it stays at the edge of the view, away from the selected cells.
fn place(view: Rect, table: Rect, cells: Rect, head: Rect, size: Vec2) -> egui::Pos2 {
    let right = (view.right() - size.x).max(view.left());
    let x = table.left().clamp(view.left(), right);
    let (top, bottom) = (view.top(), (view.bottom() - size.y).max(view.top()));
    let (above, below) = (table.top() - GAP - size.y, table.bottom() + GAP);
    if above >= top {
        return egui::pos2(x, above.min(bottom));
    }
    if below <= bottom {
        return egui::pos2(x, below.max(top));
    }
    let clear = |y: f32, of: Rect| {
        let bar = Rect::from_min_size(egui::pos2(x, y), size);
        !bar.y_range().intersects(of.y_range())
    };
    for of in [cells, head] {
        for y in [top, bottom] {
            if clear(y, of) {
                return egui::pos2(x, y);
            }
        }
    }
    // The cell fills the view: beside it, or where its text ends last.
    let free = view.right() - head.right();
    let x = if free >= size.x { head.right() } else { x };
    egui::pos2(x, bottom)
}

/// The mouse is on the bar as it was last drawn: a press there leaves the
/// keyboard with the cells.
pub(super) fn under_mouse(ctx: &egui::Context, id: Id) -> bool {
    let rect = ctx.data(|d| d.get_temp::<Rect>(id.with("bar")));
    let mouse = ctx.input(|i| i.pointer.interact_pos());
    rect.zip(mouse).is_some_and(|(r, p)| r.contains(p))
}

fn popups(id: Id) -> [Id; 3] {
    ["bar_fill", "bar_text", "bar_more"].map(|name| id.with(name))
}

/// Whether the bar belongs on the screen. Its panels are windows of their
/// own: for a moment nobody has the keyboard when one opens or closes, and
/// the bar must not blink meanwhile.
pub(super) fn wanted(ctx: &egui::Context, id: Id, active: bool) -> bool {
    let key = id.with("bar_seen");
    let now = ctx.input(|i| i.time);
    let open = popups(id).iter().any(|p| crate::float::is_open(ctx, *p));
    if active || open {
        ctx.data_mut(|d| d.insert_temp(key, now));
        return true;
    }
    let seen = ctx.data(|d| d.get_temp::<f64>(key));
    let left = seen.map_or(0., |at| 0.3 - (now - at));
    if left > 0. {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
    }
    left > 0.
}

/// Forgets what the bar was in the middle of.
pub(super) fn hide(ctx: &egui::Context, id: Id) {
    for popup in popups(id) {
        crate::float::close(ctx, popup);
    }
    ctx.data_mut(|d| {
        d.remove::<Rect>(id.with("bar"));
        d.remove::<f64>(id.with("bar_seen"));
        d.remove::<f64>(id.with("bar_armed"));
    });
}

pub(super) fn show(
    ctx: &egui::Context,
    bar: &Bar,
    menu: impl FnOnce(&mut egui::Ui) -> Option<TAct>,
) -> Option<TAct> {
    let view = bar.view.intersect(ctx.screen_rect());
    let buttons = fitting(view.width());
    let size = Vec2::new(buttons.len() as f32 * SIDE, SIDE) + Vec2::splat(2. * PAD);
    let at = place(view, bar.table, bar.cells, bar.head, size).round();
    let rect = Rect::from_min_size(at, size);
    ctx.data_mut(|d| d.insert_temp(bar.id.with("bar"), rect));
    let mut act = None;
    egui::Area::new(bar.id.with("bar_area"))
        .order(egui::Order::Foreground)
        .fixed_pos(at)
        .default_size(size)
        .constrain(false)
        .fade_in(false)
        .show(ctx, |ui| {
            let tone = crate::ui::t(ui);
            let line = Stroke::new(1.0_f32, tone.line_strong);
            ui.painter()
                .rect(rect, 7., tone.bg, line, egui::StrokeKind::Inside);
            // Also the gaps belong to the bar, not to the text below.
            ui.allocate_rect(rect, Sense::click_and_drag());
            let inner = egui::UiBuilder::new().max_rect(rect.shrink(PAD));
            let mut ui =
                ui.new_child(inner.layout(egui::Layout::left_to_right(egui::Align::Center)));
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            act = draw(&mut ui, bar, &buttons, menu);
        });
    act
}

fn draw(
    ui: &mut egui::Ui,
    bar: &Bar,
    buttons: &[Button],
    menu: impl FnOnce(&mut egui::Ui) -> Option<TAct>,
) -> Option<TAct> {
    let [fill, text, more] = popups(bar.id);
    let mut act = None;
    let mut menu = Some(menu);
    for button in buttons {
        let (icon, tip) = match button {
            Button::Fill => (Icon::Fill, "채우기 색"),
            Button::Text => (Icon::TextStyle, "글자 서식 · 정렬"),
            Button::AddRow => (Icon::RowBelow, "아래에 행 추가"),
            Button::AddCol => (Icon::ColRight, "오른쪽에 열 추가"),
            Button::Copy => (Icon::Copy, "표 복사"),
            Button::CopyText => (Icon::CopyText, "표를 텍스트로 복사 · 탭으로 구분"),
            Button::Delete => (Icon::Trash, "표 삭제"),
            Button::More => (Icon::More, "더보기"),
        };
        if *button == Button::Delete {
            if delete(ui, bar.id, icon, tip) {
                act = Some(TAct::Remove);
            }
            continue;
        }
        let r = crate::icons::icon_button_sized(ui, icon, tip, SIDE);
        #[cfg(test)]
        tests::BUTTONS.with(|b| b.borrow_mut().push((tip, r.rect)));
        if *button == Button::Fill {
            // The color it would show under the bucket, as elsewhere.
            if let Some(Some([red, green, blue])) = bar.looks.fill {
                let under = Rect::from_min_max(
                    r.rect.left_bottom() + Vec2::new(5., -4.),
                    r.rect.right_bottom() + Vec2::new(-5., -1.5),
                );
                let color = Color32::from_rgb(red, green, blue);
                ui.painter().rect_filled(under, 1., color);
            }
        }
        let clicked = r.clicked();
        let panel = |id: Id, width: f32, add: &mut dyn FnMut(&mut egui::Ui)| {
            if clicked {
                ui.memory_mut(|m| m.toggle_popup(id));
            }
            crate::float::popup(ui, id, &r, width, add);
        };
        let look = |picked: cell_look::Picked| picked.map(|(l, live)| TAct::Look(l, live));
        match button {
            Button::Fill => panel(fill, cell_look::PANEL_WIDTH, &mut |ui| {
                let picked = cell_look::fill_panel(ui, bar.looks);
                if picked.is_some_and(|(_, live)| !live) {
                    ui.memory_mut(|m| m.close_popup());
                }
                act = act.or(look(picked));
            }),
            Button::Text => panel(text, cell_look::PANEL_WIDTH, &mut |ui| {
                act = act.or(look(cell_look::text_panel(ui, bar.looks)));
            }),
            Button::More => panel(more, 190., &mut |ui| {
                let picked = menu.take().and_then(|menu| menu(ui));
                if picked.is_some() {
                    ui.memory_mut(|m| m.close_popup());
                }
                act = act.or(picked);
            }),
            Button::AddRow if clicked => act = Some(TAct::RowBelow),
            Button::AddCol if clicked => act = Some(TAct::ColRight),
            Button::Copy if clicked => act = Some(TAct::CopyAll),
            Button::CopyText if clicked => act = Some(TAct::CopyAllText),
            _ => {}
        }
    }
    act
}

/// Asks by turning red: the second press, in the same place, deletes. True
/// then. Anything else pressed, or a few seconds, turn it back.
fn delete(ui: &mut egui::Ui, id: Id, icon: Icon, tip: &'static str) -> bool {
    let key = id.with("bar_armed");
    let now = ui.input(|i| i.time);
    let armed = (ui.data(|d| d.get_temp::<f64>(key))).filter(|at| now - at < ARMED_SECS);
    let r = if let Some(at) = armed {
        let left = std::time::Duration::from_secs_f64(ARMED_SECS - (now - at));
        ui.ctx().request_repaint_after(left);
        let (rect, r) = ui.allocate_exact_size(Vec2::splat(SIDE), Sense::click());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tip));
        let red = if r.hovered() {
            [200, 35, 38]
        } else {
            [220, 53, 54]
        };
        let red = Color32::from_rgb(red[0], red[1], red[2]);
        ui.painter().rect_filled(rect, 6., red);
        let place = rect.shrink(SIDE * 0.2);
        crate::icons::paint_icon(ui.painter(), place, icon, Color32::WHITE);
        r.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        crate::icons::icon_button_sized(ui, icon, tip, SIDE)
    };
    #[cfg(test)]
    tests::BUTTONS.with(|b| b.borrow_mut().push((tip, r.rect)));
    let sure = r.clicked() && armed.is_some();
    let elsewhere = !r.contains_pointer() && ui.input(|i| i.pointer.any_pressed());
    let key_pressed = ui.input(|i| {
        i.events.iter().any(|e| {
            matches!(
                e,
                egui::Event::Key { pressed: true, .. } | egui::Event::Text(_)
            )
        })
    });
    if r.clicked() && !sure {
        ui.data_mut(|d| d.insert_temp(key, now));
        ui.ctx().request_repaint();
    } else if sure || elsewhere || key_pressed || armed.is_none() {
        ui.data_mut(|d| d.remove::<f64>(key));
    }
    sure
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::composer::tests::{CLIPBOARD_HTML, CLIPBOARD_TEXT};

    thread_local! {
        /// The buttons drawn since the last frame began, by what they say.
        pub static BUTTONS: std::cell::RefCell<Vec<(&'static str, Rect)>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }

    #[test]
    fn it_lies_beside_the_table_and_never_on_the_cell() {
        let view = Rect::from_min_max(egui::pos2(10., 50.), egui::pos2(210., 350.));
        let size = Vec2::new(174., 30.);
        let head = |table: Rect, top: f32| {
            Rect::from_min_size(table.left_top() + Vec2::new(0., top), Vec2::new(80., 32.))
        };
        let at = |table: Rect, cell: Rect| {
            Rect::from_min_size(place(view, table, cell, cell, size), size)
        };
        let table = |top: f32, height: f32| {
            Rect::from_min_size(egui::pos2(10., top), Vec2::new(400., height))
        };
        // Room above; at the very top of the text; higher than the view.
        let t = table(150., 100.);
        assert_eq!(at(t, head(t, 0.)).bottom(), 148.);
        let t = table(52., 100.);
        assert_eq!(at(t, head(t, 0.)).top(), 154.);
        let t = table(52., 900.);
        assert_eq!(at(t, head(t, 0.)).bottom(), 350.);
        assert_eq!(at(t, head(t, 200.)).top(), 50.);
        // Wherever it is scrolled to.
        for scroll in 0..90 {
            for (height, cell) in [(100., 0.), (900., 330.), (900., 600.), (330., 298.)] {
                let t = table(340. - 10. * scroll as f32, height);
                let cell = head(t, cell);
                if !cell.intersects(view) {
                    continue;
                }
                let bar = at(t, cell);
                assert!(view.contains_rect(bar), "{t:?} {bar:?}");
                assert!(!bar.shrink(0.1).intersects(cell), "{t:?} {bar:?} {cell:?}");
            }
        }
    }

    #[test]
    fn a_narrow_memo_keeps_the_most_used() {
        assert_eq!(fitting(400.), ORDER);
        let narrow = fitting(172.);
        assert!(narrow.len() == 6 || narrow.len() == 7, "{narrow:?}");
        for b in [
            Button::Fill,
            Button::Text,
            Button::Copy,
            Button::CopyText,
            Button::Delete,
            Button::More,
        ] {
            assert!(narrow.contains(&b), "{b:?}");
        }
        assert_eq!(fitting(20.), [Button::More]);
    }

    /// A memo in a window, used with mouse and keyboard.
    pub struct Desk {
        pub ctx: egui::Context,
        pub doc: Document,
        pub body: String,
        size: Vec2,
        time: f64,
        out: Option<egui::PlatformOutput>,
    }
    impl Desk {
        pub fn new(before: &str, table: Table, after: &str, size: Vec2) -> Self {
            let mut doc = Document::default();
            doc.tabs[0].body = format!("{before}{after}");
            let at = before.chars().count();
            doc.tabs[0].insert_table(at..at, table);
            let mut desk = Self {
                ctx: egui::Context::default(),
                body: doc.tabs[0].body.clone(),
                doc,
                size,
                time: 0.,
                out: None,
            };
            for _ in 0..4 {
                desk.frame(vec![]);
            }
            desk
        }
        pub fn frame(&mut self, events: Vec<egui::Event>) {
            self.time += 0.05;
            let modifiers = (events.iter().rev())
                .find_map(|e| match e {
                    egui::Event::Key { modifiers, .. }
                    | egui::Event::PointerButton { modifiers, .. } => Some(*modifiers),
                    _ => None,
                })
                .unwrap_or_default();
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, self.size)),
                time: Some(self.time),
                modifiers,
                events,
                ..Default::default()
            };
            BUTTONS.with(|b| b.borrow_mut().clear());
            let (doc, body) = (&mut self.doc, &mut self.body);
            let out = self.ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    show_with(ui, body, doc, "desk", 0.);
                });
            });
            self.out = Some(out.platform_output);
        }
        fn button(&mut self, at: egui::Pos2, pressed: bool) {
            self.frame(vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        pub fn click(&mut self, at: egui::Pos2) {
            self.frame(vec![egui::Event::PointerMoved(at)]);
            self.button(at, true);
            self.button(at, false);
            self.frame(vec![]);
        }
        pub fn key(&mut self, key: Key, modifiers: Modifiers) {
            self.frame(vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }]);
            self.frame(vec![]);
        }
        pub fn text(&mut self, text: &str) {
            self.frame(vec![egui::Event::Text(text.into())]);
            self.frame(vec![]);
        }
        /// Whether the window would have the input method on.
        pub fn ime_wanted(&self) -> bool {
            self.out.as_ref().is_some_and(|o| o.ime.is_some())
        }
        pub fn grid(&self) -> Rect {
            LAST_TABLE_RECT
                .with(|r| r.get())
                .expect("a table was drawn")
        }
        pub fn cell(&self, r: usize, c: usize) -> egui::Pos2 {
            self.grid().min + Vec2::new(c as f32 * 121. + 20., r as f32 * 33. + 16.)
        }
        pub fn select(&mut self, from: (usize, usize), to: (usize, usize)) {
            let (a, b) = (self.cell(from.0, from.1), self.cell(to.0, to.1));
            self.frame(vec![egui::Event::PointerMoved(a)]);
            self.button(a, true);
            self.frame(vec![egui::Event::PointerMoved(b)]);
            self.frame(vec![]);
            self.button(b, false);
            self.frame(vec![]);
        }
        pub fn tool(&self, tip: &str) -> Option<egui::Pos2> {
            let of = |b: &Vec<(&str, Rect)>| b.iter().find(|b| b.0 == tip).map(|b| b.1.center());
            BUTTONS.with(|b| of(&b.borrow()))
        }
        pub fn press(&mut self, tip: &str) {
            // Another memo may have been drawn last.
            self.frame(vec![]);
            let at = self.tool(tip).unwrap_or_else(|| panic!("no {tip}"));
            self.click(at);
        }
        pub fn table(&self) -> Option<&Table> {
            let tab = &self.doc.tabs[0];
            tab.blocks.iter().find_map(|b| match b {
                Block::Table(t) if tab.shows(b) => Some(t),
                _ => None,
            })
        }
        pub fn head(&self) -> Option<((usize, usize), bool)> {
            self.doc.tsel.as_ref().map(|s| (s.head, s.editing))
        }
    }

    #[test]
    fn it_comes_with_the_selected_cell_and_moves_nothing() {
        for width in [200., 420.] {
            let mut d = Desk::new("앞\n\n\n", Table::new(3, 3), "\n뒤", Vec2::new(width, 420.));
            let before = d.grid();
            assert!(d.tool("더보기").is_none(), "no cell is selected");
            d.click(d.cell(1, 0));
            assert_eq!(d.grid(), before);
            assert!(BUTTONS.with(|b| b.borrow().len()) >= 6);
            let id = bar_id(&d);
            let bar = d.ctx.data(|x| x.get_temp::<Rect>(id)).unwrap();
            assert!(bar.left() >= 0. && bar.right() <= width, "{bar:?}");
            assert!(bar.bottom() <= before.top(), "{bar:?} {before:?}");
            assert_eq!(d.head(), Some(((1, 0), false)));
            // It goes with the selection.
            d.click(egui::pos2(100., 15.));
            d.frame(vec![]);
            assert!(d.tool("더보기").is_none());
        }
    }
    fn bar_id(d: &Desk) -> Id {
        let mut root = None;
        let _ = d.ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default()
                .show(ctx, |ui| root = Some(ui.make_persistent_id("desk")));
        });
        root.unwrap()
            .with(("table_grid", 0usize, 0usize))
            .with("bar")
    }

    #[test]
    fn deleting_takes_two_presses_and_one_key_brings_it_back() {
        let mut t = Table::new(2, 2);
        t.cells[0][0].text = "가".into();
        let mut d = Desk::new("앞\n\n\n", t, "\n뒤 글", Vec2::new(420., 420.));
        let format = Format {
            bold: true,
            ..Default::default()
        };
        let bold = |d: &Desk| {
            let tab = &d.doc.tabs[0];
            let span = tab.spans[0].range.clone();
            let text: String = tab.body.chars().skip(span.start).take(span.len()).collect();
            text
        };
        d.doc.tabs[0].spans.push(Span {
            range: 6..7,
            format,
        });
        assert_eq!(bold(&d), "뒤");
        d.click(d.cell(0, 0));
        d.press("표 삭제");
        assert!(d.table().is_some(), "the first press only asks");
        // Something else pressed: it no longer asks.
        d.click(d.cell(1, 1));
        d.press("표 삭제");
        assert!(d.table().is_some());
        // It stops asking by itself.
        d.time += ARMED_SECS;
        d.frame(vec![]);
        d.press("표 삭제");
        assert!(d.table().is_some());
        d.press("표 삭제");
        assert!(d.table().is_none(), "the second press deletes");
        assert_eq!(bold(&d), "뒤");
        d.key(Key::Z, Modifiers::CTRL);
        assert_eq!(d.table().expect("it is back").cells[0][0].text, "가");
        assert_eq!(bold(&d), "뒤");
    }

    #[test]
    fn a_table_is_copied_as_it_is_or_as_text() {
        let mut t = Table::new(2, 2);
        t.cells[0][0].text = "가".into();
        t.cells[0][0].fill = Some([1, 2, 3]);
        t.cells[1][1].size = Some(20.);
        t.col_widths[1] = 77.;
        let mut d = Desk::new("앞\n\n\n", t.clone(), "", Vec2::new(420., 420.));
        d.click(d.cell(1, 1));
        d.press("표 복사");
        let html = CLIPBOARD_HTML.with(|h| h.borrow().clone()).unwrap();
        let mut other = Desk::new("", Table::new(1, 1), "", Vec2::new(420., 420.));
        other.doc.tabs[0].blocks.clear();
        other.doc.tabs[0].body.clear();
        other.body.clear();
        other.doc.requested_selection = Some(0..0);
        other.frame(vec![]);
        other.frame(vec![egui::Event::Paste("가\t".into())]);
        let pasted = other.table().expect("a table was pasted");
        assert_eq!(
            (&pasted.cells, &pasted.col_widths),
            (&t.cells, &t.col_widths)
        );
        assert!(html.contains("data-ohmemojang"));
        d.press("표를 텍스트로 복사 · 탭으로 구분");
        assert!(CLIPBOARD_HTML.with(|h| h.borrow().is_none()));
        let text = CLIPBOARD_TEXT.with(|t| t.borrow().clone());
        assert_eq!(text.as_deref(), Some("가\t\r\n\t\r\n"));
        assert_eq!(d.head(), Some(((1, 1), false)));
    }

    #[test]
    fn the_tools_and_keys_of_the_memo_are_for_the_selected_cells() {
        let mut d = Desk::new("앞\n\n\n", Table::new(2, 3), "", Vec2::new(420., 420.));
        let bold = |d: &Desk| -> Vec<bool> {
            let cells = d.table().unwrap().cells.iter().flatten();
            cells.map(|c| c.format.bold).collect()
        };
        d.select((0, 0), (0, 1));
        d.key(Key::B, Modifiers::CTRL | Modifiers::COMMAND);
        assert_eq!(bold(&d), [true, true, false, false, false, false]);
        assert!(
            !d.doc.format.bold,
            "what is typed in the text stays as it was"
        );
        // The button at the foot of the memo, over one more cell: all on.
        d.select((0, 0), (0, 2));
        let foot = egui::pos2(8. + 2. * 30. + 14., 420. - 8. - 14.);
        d.click(foot);
        assert_eq!(bold(&d), [true, true, true, false, false, false]);
        d.click(foot);
        assert_eq!(bold(&d), [false; 6]);
        // The cells still have the keyboard: the steps go back one by one.
        for all in [3, 2, 0] {
            d.key(Key::Z, Modifiers::CTRL);
            assert_eq!(bold(&d).iter().filter(|b| **b).count(), all);
        }
    }

    #[test]
    fn a_cell_being_written_in_stays_so_while_it_is_styled() {
        let mut d = Desk::new("앞\n\n\n", Table::new(2, 2), "", Vec2::new(420., 420.));
        d.click(d.cell(0, 0));
        d.text("가");
        assert_eq!(d.head(), Some(((0, 0), true)));
        d.key(Key::I, Modifiers::CTRL | Modifiers::COMMAND);
        d.click(egui::pos2(8. + 2. * 30. + 14., 420. - 8. - 14.));
        d.press("표 복사");
        d.press("표 삭제");
        assert_eq!(d.head(), Some(((0, 0), true)));
        d.text("나");
        d.key(Key::Enter, Modifiers::NONE);
        let cell = |d: &Desk| d.table().unwrap().cells[0][0].clone();
        assert_eq!(cell(&d).text, "가나");
        assert!(cell(&d).format.italic && cell(&d).format.bold);
        let mut texts = vec![];
        while d.doc.undo().is_some() {
            texts.push(cell(&d).text);
        }
        assert_eq!(texts, ["", "", ""]);
        assert_eq!(cell(&d), Cell::plain());
    }

    #[test]
    fn each_table_has_a_bar_of_its_own_wherever_it_is_scrolled() {
        let mut d = Desk::new("앞\n", Table::new(2, 4), "\n\n\n", Vec2::new(260., 420.));
        let end = d.doc.tabs[0].body.chars().count();
        d.doc.tabs[0].insert_table(end..end, Table::new(2, 2));
        d.body = d.doc.tabs[0].body.clone();
        for _ in 0..4 {
            d.frame(vec![]);
        }
        let bars = || BUTTONS.with(|b| b.borrow().iter().filter(|b| b.0 == "더보기").count());
        // The one drawn last is the second.
        d.click(d.cell(0, 0));
        assert_eq!((bars(), d.doc.tsel.as_ref().unwrap().bi), (1, 1));
        let below = d.grid();
        d.press("채우기 색");
        let first = egui::pos2(below.left() + 20., 50.);
        d.click(first);
        d.frame(vec![]);
        assert_eq!((bars(), d.doc.tsel.as_ref().unwrap().bi), (1, 0));
        // To its last column, out of view at first: the bar stays in view.
        for _ in 0..3 {
            d.key(Key::ArrowRight, Modifiers::NONE);
        }
        let over = vec![egui::Event::PointerMoved(first)];
        d.frame(over);
        for _ in 0..12 {
            d.frame(vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(-60., 0.),
                modifiers: Modifiers::NONE,
            }]);
        }
        let more = d.tool("더보기").unwrap();
        assert!(more.x > 0. && more.x < 260., "{more:?}");
        // Another tab of the memo has nothing selected.
        d.doc.add_tab();
        d.frame(vec![]);
        assert_eq!(bars(), 0);
    }

    #[test]
    fn what_was_written_is_a_step_to_undo_whichever_table_is_used_next() {
        for (from, to) in [(0, 1), (1, 0)] {
            let mut d = Desk::new("", Table::new(2, 2), "\n\n\n", Vec2::new(420., 420.));
            let end = d.doc.tabs[0].body.chars().count();
            d.doc.tabs[0].insert_table(end..end, Table::new(2, 2));
            d.body = d.doc.tabs[0].body.clone();
            for _ in 0..4 {
                d.frame(vec![]);
            }
            let second = d.cell(0, 0);
            let places = [egui::pos2(second.x, 24.), second];
            let texts = |d: &Desk| -> Vec<String> {
                let blocks = d.doc.tabs[0].blocks.iter();
                let text = |b: &Block| match b {
                    Block::Table(t) => t.cells[0][0].text.clone(),
                    Block::Picture(_) => unreachable!(),
                };
                blocks.map(text).collect()
            };
            d.click(places[from]);
            d.text("가");
            assert_eq!(texts(&d)[from], "가");
            d.click(places[to]);
            assert_eq!(d.doc.tsel.as_ref().map(|s| s.bi), Some(to));
            assert_eq!(d.doc.undo_steps(), 1);
            d.key(Key::Z, Modifiers::CTRL);
            assert_eq!(texts(&d), ["", ""]);
        }
    }

    #[test]
    fn text_in_a_cell_can_be_read_in_every_look() {
        let (dark, light) = (Color32::from_gray(44), Color32::from_gray(230));
        let of = |fill, text_color, theme| {
            let cell = Cell {
                fill,
                text_color,
                ..Cell::plain()
            };
            cell_colors(&cell, theme).1
        };
        for theme in [dark, light] {
            assert_eq!(of(None, None, theme), theme);
            assert_eq!(of(Some([255, 236, 100]), None, theme), Color32::BLACK);
            assert_eq!(of(Some([35, 100, 210]), None, theme), Color32::WHITE);
            // What was chosen stays, also white on a filled cell.
            let red = Color32::from_rgb(214, 48, 49);
            assert_eq!(of(None, Some([214, 48, 49]), theme), red);
            let white = Some([255, 255, 255]);
            assert_eq!(of(Some([0, 0, 0]), white, theme), Color32::WHITE);
        }
        assert_eq!(of(None, Some([0, 0, 0]), light), light);
        assert_eq!(of(None, Some([255, 255, 255]), dark), dark);
    }

    /// Stickers and editors with a table being worked in.
    #[test]
    #[ignore]
    fn table_bar_pictures() {
        use crate::picture::Camera;
        let (menu, title) = ("메모 메뉴", "주간 회의");
        // (name, size, dark, zoom, editor, lines above, scrolled by, row)
        for (name, size, dark, zoom, editor, lines, scroll, row) in [
            ("narrow", Vec2::new(290., 400.), false, 1., false, 2, 0., 1),
            ("top", Vec2::new(290., 400.), true, 1., false, 0, 0., 0),
            (
                "scrolled",
                Vec2::new(290., 300.),
                false,
                1.,
                false,
                2,
                130.,
                3,
            ),
            ("wide", Vec2::new(900., 620.), false, 1., true, 2, 0., 1),
            ("dark", Vec2::new(900., 620.), true, 1., true, 2, 0., 1),
            ("large", Vec2::new(460., 520.), false, 1.5, false, 2, 0., 1),
        ] {
            let mut a = crate::App::sample(chrono::Local::now().date_naive());
            a.dark = dark;
            let mut n = crate::Note::new(title, None, 0);
            let mut t = Table::new(7, 4);
            for (k, text) in [
                "담당",
                "할 일",
                "기한",
                "상태",
                "민수",
                "초안 정리",
                "12/30",
                "완료",
            ]
            .iter()
            .enumerate()
            {
                t.cells[k / 4][k % 4].text = (*text).into();
            }
            t.col_widths = vec![60., 120., 70., 80.];
            for c in &mut t.cells[0] {
                c.fill = Some([35, 100, 210]);
                c.format.bold = true;
                c.align = CellAlign::Center;
            }
            t.cells[1][1].text_color = Some([214, 48, 49]);
            t.cells[1][3].fill = Some([178, 240, 150]);
            t.cells[2][1].text = "큰 글자".into();
            t.cells[2][1].size = Some(24.);
            t.cells[3][1].text = "검정".into();
            t.cells[3][1].text_color = Some([0, 0, 0]);
            let before = "이번 주에 할 일을 정리했어요.\n".repeat(lines);
            n.document.tabs[0].body = format!("{before}표 아래에 이어지는 글이에요.");
            n.document.zoom = zoom;
            let at = before.chars().count();
            n.document.tabs[0].insert_table(at..at, t);
            n.body = n.document.tabs[0].body.clone();
            a.data.notes.push(n);
            let id = a.data.notes.len() - 1;
            a.studio.open(id, None);
            if !editor {
                a.studio.windows.get_mut(&id).unwrap().mode = crate::studio::Mode::Sticker;
            }
            let mut cam = Camera::new(Vec2::splat(20.));
            cam.size_of(title, size);
            let mut run = |cam: &mut Camera, events: Vec<Vec<egui::Event>>| {
                for events in events {
                    cam.send(title, events);
                    BUTTONS.with(|b| b.borrow_mut().clear());
                    cam.frame(vec![], |ctx| {
                        a.theme(ctx);
                        a.detached_note(ctx);
                    });
                }
            };
            let button = |tip: &str| {
                let of = |b: &Vec<(&str, Rect)>| b.iter().find(|b| b.0 == tip).map(|b| b.1);
                BUTTONS.with(|b| of(&b.borrow())).map(|r| r.center())
            };
            run(&mut cam, vec![vec![]; 5]);
            let grid = || LAST_TABLE_RECT.with(|r| r.get()).unwrap();
            if scroll > 0. {
                let over = egui::Event::PointerMoved(grid().center_top() + Vec2::Y * 40.);
                let wheel = egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0., -scroll),
                    modifiers: Modifiers::NONE,
                };
                run(&mut cam, vec![vec![over], vec![wheel]]);
                run(&mut cam, vec![vec![]; 20]);
            }
            let cell = grid().min + Vec2::new(90., 16. + 34. * row as f32) * zoom;
            run(&mut cam, Camera::click(cell).into());
            run(&mut cam, vec![vec![]; 4]);
            cam.save(title, &format!("table_{name}"));
            for (tip, what) in [
                ("채우기 색", "fill"),
                ("글자 서식 · 정렬", "text"),
                ("더보기", "more"),
                ("표 삭제", "delete"),
            ] {
                let at = button(tip).unwrap();
                run(&mut cam, Camera::click(at).into());
                run(&mut cam, vec![vec![]; 5]);
                if what == "delete" {
                    cam.save(title, &format!("table_{name}_{what}"));
                } else {
                    cam.save(menu, &format!("table_{name}_{what}"));
                    if what == "fill" {
                        // The free color, below the others.
                        for events in Camera::click(egui::pos2(182., 50.)) {
                            cam.send(menu, events);
                            run(&mut cam, vec![vec![]]);
                        }
                        run(&mut cam, vec![vec![]; 5]);
                        cam.save(menu, &format!("table_{name}_mix"));
                    }
                    run(&mut cam, Camera::click(at).into());
                }
                run(&mut cam, vec![vec![]; 3]);
            }
        }
    }
}
