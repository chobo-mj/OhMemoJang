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

/// The mouse is on the bar as it was last drawn.
fn under_mouse(ctx: &egui::Context, id: Id) -> bool {
    let rect = ctx.data(|d| d.get_temp::<Rect>(id.with("bar")));
    let mouse = ctx.input(|i| i.pointer.interact_pos());
    rect.zip(mouse).is_some_and(|(r, p)| r.contains(p))
}
/// A press on the bar leaves the keyboard with the cells. Not the mouse that
/// only rests there: something else may have the keyboard by now.
pub(super) fn pressed(ctx: &egui::Context, id: Id) -> bool {
    ctx.input(|i| i.pointer.any_pressed()) && under_mouse(ctx, id)
}
/// The wheel scrolls the memo also when the bar comes under the mouse.
pub(super) fn pass_wheel(ui: &egui::Ui, id: Id) {
    if under_mouse(ui.ctx(), id) {
        let by = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta));
        if by != Vec2::ZERO {
            ui.scroll_with_delta_animation(by, egui::style::ScrollAnimation::none());
        }
    }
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
        /// The text of a field above the memo, if there is one.
        pub field: Option<String>,
        size: Vec2,
        time: f64,
        out: Option<egui::PlatformOutput>,
    }
    impl Desk {
        /// Where the text is seen.
        fn view(&self) -> Rect {
            TABLE_VIEW.with(|v| v.get())
        }
        pub fn new(before: &str, table: Table, after: &str, size: Vec2) -> Self {
            let mut doc = Document::default();
            doc.tabs[0].body = format!("{before}{after}");
            let at = before.chars().count();
            doc.tabs[0].insert_table(at..at, table);
            let mut desk = Self {
                ctx: egui::Context::default(),
                body: doc.tabs[0].body.clone(),
                doc,
                field: None,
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
            let (doc, body, field) = (&mut self.doc, &mut self.body, &mut self.field);
            let out = self.ctx.run(input, |ctx| {
                if let Some(text) = field {
                    egui::TopBottomPanel::top("above").show(ctx, |ui| {
                        ui.add(egui::TextEdit::singleline(text).id(Id::new("find")));
                    });
                }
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
        /// Turns the wheel over `at` until the memo rests.
        pub fn wheel(&mut self, at: egui::Pos2, by: f32) {
            self.frame(vec![egui::Event::PointerMoved(at)]);
            self.frame(vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0., by),
                modifiers: Modifiers::NONE,
            }]);
            for _ in 0..20 {
                self.frame(vec![]);
            }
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
        grid_id(d).with("bar")
    }
    fn grid_id(d: &Desk) -> Id {
        let mut root = None;
        let _ = d.ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default()
                .show(ctx, |ui| root = Some(ui.make_persistent_id("desk")));
        });
        root.unwrap().with(("table_grid", 0usize, 0usize))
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

    /// A tool at the foot of the memo took the keyboard from the text: what
    /// was typed after it was gone.
    #[test]
    fn the_text_goes_on_with_the_look_that_was_pressed() {
        let mut d = Desk::new("앞\n\n\n", Table::new(1, 1), "", Vec2::new(420., 420.));
        let foot = egui::pos2(8. + 2. * 30. + 14., 420. - 8. - 14.);
        d.click(egui::pos2(100., 15.));
        d.key(Key::Home, Modifiers::NONE);
        for (text, press) in [("가", true), ("나", true), ("다", false)] {
            d.text(text);
            if press {
                d.click(foot);
            }
        }
        assert!(d.body.starts_with("가나다앞"), "{:?}", d.body);
        let bold = |d: &Desk| -> String {
            let tab = &d.doc.tabs[0];
            let looks = winning_spans(&tab.spans, tab.body.chars().count());
            let of = |k: u32| tab.spans.get(k as usize).is_some_and(|s| s.format.bold);
            let all = tab.body.chars().zip(looks);
            all.filter(|(_, k)| of(*k)).map(|(c, _)| c).collect()
        };
        assert_eq!(bold(&d), "나");
        // What is selected stays so, and gets the look.
        d.key(Key::ArrowLeft, Modifiers::SHIFT);
        d.click(foot);
        assert_eq!((d.doc.selection_range(), bold(&d)), (2..3, "나다".into()));
        d.text("라");
        assert!(d.body.starts_with("가나라앞"), "{:?}", d.body);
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

    /// A wide table is scrolled sideways below it.
    #[test]
    fn it_stays_where_the_text_begins() {
        for size in [Vec2::new(260., 420.), Vec2::new(420., 420.)] {
            let mut d = Desk::new("앞\n\n\n", Table::new(2, 6), "", size);
            let (margin, id) = (d.grid().left(), bar_id(&d));
            d.click(d.cell(0, 0));
            for _ in 0..5 {
                d.key(Key::ArrowRight, Modifiers::NONE);
                for _ in 0..12 {
                    d.frame(vec![]);
                }
                let bar = d.ctx.data(|x| x.get_temp::<Rect>(id)).unwrap();
                assert_eq!(bar.left(), margin, "{:?}", d.head());
            }
            // The table went on below it: its last column is in view.
            let at = egui::pos2(size.x - 40., d.cell(1, 0).y);
            d.click(at);
            assert_eq!(d.head(), Some(((1, 5), false)));
        }
    }

    /// Whatever is pressed around the lower border of a table that is wider
    /// than the memo does one thing: the border sizes the last row, the bar
    /// below it scrolls, and nothing else changes with either.
    #[test]
    fn the_scroll_bar_of_a_wide_table_sizes_nothing() {
        // Whole, at the very end of the memo, in a narrow sticker, zoomed,
        // and one that goes on below what is seen.
        for (rows, width, zoom) in [
            (2, 420., 1.),
            (2, 190., 1.),
            (2, 420., 0.7),
            (2, 420., 1.6),
            (30, 420., 1.),
        ] {
            let (mut sized, mut scrolled) = (0, 0);
            for y in -14..18 {
                let table = Table::new(rows, 6);
                let mut d = Desk::new("앞\n", table.clone(), "", Vec2::new(width, 420.));
                d.doc.zoom = zoom;
                for _ in 0..4 {
                    d.frame(vec![]);
                }
                let left = || TABLE_LEFT.with(|l| l.get());
                let seen = d.view().bottom();
                let from = egui::pos2(60., d.grid().bottom().min(seen) + y as f32);
                if from.y >= seen {
                    continue;
                }
                let (was, at) = (left(), from + Vec2::new(60., 25.));
                d.frame(vec![egui::Event::PointerMoved(from)]);
                // The bar has grown under the mouse.
                for _ in 0..4 {
                    d.frame(vec![]);
                }
                let caret = d.doc.selection_range();
                d.button(from, true);
                d.frame(vec![egui::Event::PointerMoved(at)]);
                d.frame(vec![]);
                d.button(at, false);
                d.frame(vec![]);
                let moved = left() != was;
                let sizes = |t: &Table| (t.row_manual.clone(), t.col_widths.clone());
                let changed = sizes(d.table().unwrap()) != sizes(&table);
                let picked = d.head().is_some();
                assert!(
                    !(moved && (changed || picked)),
                    "{rows} {width} {zoom}: {y}"
                );
                if moved || changed || y < BAR_ROOM as i32 {
                    let now = d.doc.selection_range();
                    assert_eq!(now, caret, "{rows} {width} {zoom}: {y}");
                }
                sized += usize::from(changed);
                scrolled += usize::from(moved);
            }
            assert!(scrolled >= 7, "{rows} {width} {zoom}: {scrolled}");
            assert!(rows > 9 || sized >= 5, "{rows} {width} {zoom}: {sized}");
        }
    }

    #[test]
    fn the_wheel_scrolls_the_memo_and_with_shift_the_table() {
        let after = "\n뒤".repeat(40);
        let mut d = Desk::new("앞\n", Table::new(4, 6), &after, Vec2::new(420., 420.));
        let left = || TABLE_LEFT.with(|l| l.get());
        for y in [20., 4. * 33. + 8.] {
            let (over, was) = (d.grid().left_top() + Vec2::new(60., y), left());
            let top = d.grid().top();
            d.wheel(over, -20.);
            assert_eq!((left(), d.grid().top()), (was, top - 20.));
            d.wheel(over, 20.);
            for _ in 0..7 {
                d.frame(vec![egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0., -20.),
                    modifiers: Modifiers::SHIFT,
                }]);
            }
            for _ in 0..20 {
                d.frame(vec![]);
            }
            assert!(left() < was - 20., "{} {was}", left());
            assert_eq!(d.grid().top(), top);
        }
    }

    /// A new tab is written in at once, and one that is chosen as well.
    #[test]
    fn the_tabs_give_the_keyboard_to_their_text() {
        let mut d = Desk::new("앞\n", Table::new(1, 1), "", Vec2::new(420., 420.));
        d.click(egui::pos2(58., 366.));
        assert_eq!(d.doc.tabs.len(), 2, "the button for a new tab");
        d.text("새 글");
        assert_eq!(d.doc.tabs[1].body, "새 글");
        d.click(egui::pos2(28., 366.));
        assert_eq!(d.doc.active, 0);
        d.text("가");
        assert!(d.body.contains('가'));
    }

    /// A picture above a table, where the picture is, and the bar of the table.
    fn with_picture() -> (Desk, egui::Pos2, egui::LayerId) {
        let mut d = Desk::new("앞\n\n\n", Table::new(2, 2), "\n뒤", Vec2::new(420., 420.));
        let blue = [40, 80, 200, 255].repeat(100 * 60);
        let picture = Picture::from_rgba(0, "p".into(), blue, [100, 60], 1., false);
        d.doc.tabs[0].insert_picture(2..2, picture);
        d.body = d.doc.tabs[0].body.clone();
        let bar = grid_id(&d).with("bar_area");
        for _ in 0..4 {
            d.frame(vec![]);
        }
        let at = egui::pos2(40., d.grid().top() - 40.);
        (d, at, egui::LayerId::new(egui::Order::Foreground, bar))
    }
    /// The tools of the picture are on the screen; those of the table are.
    fn tools(d: &mut Desk, bar: egui::LayerId) -> (bool, bool) {
        d.frame(vec![]);
        let picture = d.ctx.memory(|m| {
            let mut areas = m.areas().visible_layer_ids().into_iter();
            areas.any(|l| l.order == egui::Order::Foreground && l != bar)
        });
        (picture, d.tool("더보기").is_some())
    }

    #[test]
    fn one_block_has_its_tools_at_a_time() {
        let (mut d, picture, bar) = with_picture();
        let foot = egui::pos2(8. + 2. * 30. + 14., 420. - 8. - 14.);
        d.click(picture);
        assert_eq!(tools(&mut d, bar), (true, false));
        // The table: a press on a cell is enough.
        let cell = d.cell(1, 1);
        d.frame(vec![egui::Event::PointerMoved(cell)]);
        d.button(cell, true);
        assert_eq!(tools(&mut d, bar), (false, true));
        d.button(cell, false);
        assert_eq!(d.head(), Some(((1, 1), false)));
        // The picture again; what was written in the cell stays.
        d.text("가");
        d.click(picture);
        assert_eq!(tools(&mut d, bar), (true, false));
        assert_eq!((d.head(), d.doc.selected_cell), (None, None));
        assert_eq!(d.table().unwrap().cells[1][1].text, "가");
        // The text, a tool at the foot, its own picture, Escape.
        d.click(egui::pos2(200., 15.));
        assert_eq!(tools(&mut d, bar), (false, false));
        d.click(picture);
        d.click(picture);
        assert_eq!(tools(&mut d, bar), (true, false));
        d.click(foot);
        assert_eq!(tools(&mut d, bar), (false, false));
        d.click(picture);
        assert!(d.doc.takes_escape());
        d.key(Key::Escape, Modifiers::NONE);
        assert_eq!(tools(&mut d, bar), (false, false));
        assert!(!d.doc.takes_escape());
        // What is typed is for the text, whose keyboard it was all the time.
        d.click(picture);
        d.text("나");
        assert_eq!(tools(&mut d, bar), (false, false));
        assert!(d.body.contains('나'));
        // A field above the memo; another tab of it, and back.
        d.field = Some("찾기".into());
        d.frame(vec![]);
        let picture = egui::pos2(40., d.grid().top() - 40.);
        d.click(picture);
        assert_eq!(tools(&mut d, bar), (true, false));
        d.ctx.memory_mut(|m| m.request_focus(Id::new("find")));
        d.frame(vec![]);
        assert_eq!(tools(&mut d, bar), (false, false));
        d.click(picture);
        d.doc.add_tab();
        assert_eq!(tools(&mut d, bar), (false, false));
        d.doc.active = 0;
        assert_eq!(tools(&mut d, bar), (false, false));
    }

    #[test]
    fn a_selected_picture_is_deleted_and_comes_back() {
        let (mut d, picture, bar) = with_picture();
        let format = Format {
            bold: true,
            ..Default::default()
        };
        let end = d.body.chars().count();
        let bold = vec![Span {
            range: end - 1..end,
            format,
        }];
        d.doc.tabs[0].spans = bold.clone();
        let before = d.body.clone();
        d.click(picture);
        for delete in [Key::Delete, Key::Backspace] {
            d.key(delete, Modifiers::NONE);
            assert_eq!(d.body.chars().count(), end - 1, "{delete:?}");
            assert_eq!(d.doc.status, "이미지를 삭제했어요 · Ctrl+Z로 되돌리기");
            assert_eq!(d.doc.tabs[0].spans[0].range, end - 2..end - 1);
            d.key(Key::Z, Modifiers::CTRL);
            assert_eq!(d.body, before);
            assert_eq!(d.doc.tabs[0].spans, bold);
            // The next such key is for the text again.
            assert_eq!(tools(&mut d, bar), (false, false));
            d.click(picture);
        }
    }

    /// Scrolling to another column goes on with what was being written.
    #[test]
    fn the_scroll_bar_leaves_the_keyboard_with_the_cells() {
        let mut d = Desk::new("앞\n\n\n", Table::new(2, 6), "뒤", Vec2::new(420., 420.));
        let bar = egui::pos2(60., d.grid().bottom() + 8.);
        d.click(d.cell(0, 0));
        d.click(bar);
        assert_eq!(d.head(), Some(((0, 0), false)));
        d.text("가");
        d.click(bar);
        assert_eq!(d.head(), Some(((0, 0), true)));
        d.text("나");
        d.key(Key::Enter, Modifiers::NONE);
        assert_eq!(d.table().unwrap().cells[0][0].text, "가나");
        // The tools come below the bar where there is no room above.
        let mut d = Desk::new("", Table::new(2, 6), "뒤", Vec2::new(420., 420.));
        d.click(d.cell(0, 0));
        let tools = d.tool("더보기").unwrap();
        assert!(
            tools.y > d.grid().bottom() + BAR_ROOM + SIDE / 2.,
            "{tools:?}"
        );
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

    /// One cell of a new memo selected.
    fn desk(rows: usize, cols: usize, after: &str) -> Desk {
        let table = Table::new(rows, cols);
        let mut d = Desk::new("앞\n\n\n", table, after, Vec2::new(420., 420.));
        d.click(d.cell(0, 0));
        d
    }
    fn texts(d: &Desk) -> Vec<Vec<&str>> {
        let rows = d.table().unwrap().cells.iter();
        rows.map(|r| r.iter().map(|c| c.text.as_str()).collect())
            .collect()
    }
    const CTRL: Modifiers = Modifiers {
        ctrl: true,
        command: true,
        ..Modifiers::NONE
    };

    #[test]
    fn escape_leaves_the_keyboard_with_the_cells_and_then_with_the_text() {
        let mut d = desk(3, 2, "\n뒤");
        d.key(Key::B, CTRL);
        d.key(Key::F2, Modifiers::NONE);
        d.text("가");
        d.key(Key::Escape, Modifiers::NONE);
        assert_eq!(d.head(), Some(((0, 0), false)));
        // Not only for a moment.
        for _ in 0..10 {
            d.frame(vec![]);
        }
        assert!(d.tool("더보기").is_some());
        d.key(Key::ArrowDown, Modifiers::NONE);
        assert_eq!(d.head(), Some(((1, 0), false)));
        d.text("나");
        d.key(Key::Enter, Modifiers::NONE);
        assert_eq!(texts(&d), [["", ""], ["나", ""], ["", ""]]);
        // Out of the table: on behind it, where Ctrl+Z goes on too.
        d.key(Key::Escape, Modifiers::NONE);
        d.text("글");
        assert_eq!(strip_pictures(&d.body), "앞\n\n\n글\n뒤");
        for _ in 0..3 {
            d.key(Key::Z, CTRL);
        }
        assert_eq!(d.doc.undo_steps(), 0);
        assert_eq!(d.table().unwrap().cells[0][0], Cell::plain());
    }

    #[test]
    fn a_table_pasted_into_a_cell_being_written_is_undone_by_a_key() {
        let mut d = desk(2, 2, "");
        d.key(Key::F2, Modifiers::NONE);
        d.text("가");
        d.frame(vec![egui::Event::Paste("a\tb\r\nc\td\r\n".into())]);
        d.frame(vec![]);
        assert_eq!(texts(&d), [["a", "b"], ["c", "d"]]);
        d.key(Key::Z, CTRL);
        assert_eq!(texts(&d), [["", ""], ["", ""]]);
    }

    #[test]
    fn a_table_grows_for_what_is_pasted_into_a_cell_being_written() {
        let row = "p\tq\tr\r\n";
        for writing in [true, false] {
            let mut d = desk(2, 2, "");
            d.key(Key::ArrowDown, Modifiers::NONE);
            if writing {
                d.key(Key::F2, Modifiers::NONE);
            }
            // The bar is there while the table has no places for the new cells.
            d.frame(vec![egui::Event::Paste(row.repeat(3))]);
            d.frame(vec![]);
            let t = d.table().unwrap();
            assert_eq!((t.cells.len(), t.cells[0].len()), (4, 3));
            assert_eq!(texts(&d)[3], ["p", "q", "r"]);
            assert_eq!(d.head(), Some(((3, 2), false)));
            assert!(d.tool("더보기").is_some());
            d.key(Key::Z, CTRL);
            assert_eq!(texts(&d), [["", ""], ["", ""]]);
        }
    }

    #[test]
    fn steps_of_a_table_are_undone_from_another_tab_too() {
        let mut d = desk(2, 2, "");
        d.key(Key::B, CTRL);
        d.key(Key::I, CTRL);
        d.doc.add_tab();
        d.doc.requested_tab = Some(1);
        d.doc.requested_selection = Some(0..0);
        d.frame(vec![]);
        for left in [1, 0] {
            d.key(Key::Z, CTRL);
            assert_eq!((d.doc.active, d.doc.undo_steps()), (0, left));
        }
        d.key(Key::Y, CTRL);
        d.key(Key::Y, CTRL);
        let format = &d.table().unwrap().cells[0][0].format;
        assert!(format.bold && format.italic);
    }

    #[test]
    fn a_sticker_stays_open_for_the_escapes_of_its_table() {
        use crate::picture::Camera;
        let mut a = crate::App::sample(chrono::Local::now().date_naive());
        let mut n = crate::Note::new("표", None, 0);
        n.document.tabs[0].insert_table(0..0, Table::new(2, 2));
        n.body = n.document.tabs[0].body.clone();
        a.data.notes.push(n);
        let id = a.data.notes.len() - 1;
        a.studio.open(id, None);
        a.studio.windows.get_mut(&id).unwrap().mode = crate::studio::Mode::Sticker;
        let mut cam = Camera::new(Vec2::splat(20.));
        cam.size_of("표", Vec2::new(300., 240.));
        let mut run = |frames: Vec<Vec<egui::Event>>| {
            for events in frames {
                cam.send("표", events);
                cam.frame(vec![], |ctx| {
                    a.theme(ctx);
                    a.detached_note(ctx);
                });
            }
            let selected = a.data.notes[id].document.tsel.is_some();
            (a.studio.windows[&id].open, selected)
        };
        run(vec![vec![]; 4]);
        let grid = LAST_TABLE_RECT.with(|r| r.get()).unwrap();
        run(Camera::click(grid.min + Vec2::new(20., 16.)).into());
        run(vec![vec![egui::Event::Text("가".into())], vec![], vec![]]);
        let escape = || {
            let key = |pressed| egui::Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            };
            vec![vec![key(true)], vec![key(false)]]
        };
        // Written no longer, selected no longer; then two are for the memo.
        for want in [(true, true), (true, false), (true, false), (false, false)] {
            assert_eq!(run(escape()), want);
        }
    }

    #[test]
    fn escape_closes_a_sticker_that_does_not_show_its_table() {
        use crate::picture::Camera;
        for locked in [false, true] {
            let mut a = crate::App::sample(chrono::Local::now().date_naive());
            let mut n = crate::Note::new("표", None, 0);
            n.document.tabs[0].insert_table(0..0, Table::new(2, 2));
            n.body = n.document.tabs[0].body.clone();
            a.data.notes.push(n);
            let id = a.data.notes.len() - 1;
            a.studio.open(id, None);
            a.studio.windows.get_mut(&id).unwrap().mode = crate::studio::Mode::Sticker;
            let mut cam = Camera::new(Vec2::splat(20.));
            cam.size_of("표", Vec2::new(300., 240.));
            let mut run = |a: &mut crate::App, frames: Vec<Vec<egui::Event>>| {
                for events in frames {
                    cam.send("표", events);
                    cam.frame(vec![], |ctx| {
                        a.theme(ctx);
                        a.detached_note(ctx);
                    });
                }
                a.studio.windows[&id].open
            };
            run(&mut a, vec![vec![]; 4]);
            let grid = LAST_TABLE_RECT.with(|r| r.get()).unwrap();
            let cell = Camera::click(grid.min + Vec2::new(20., 16.));
            run(&mut a, cell.into());
            assert!(a.data.notes[id].document.keys_in_cells);
            if locked {
                a.data.notes[id].locked = true;
            } else {
                a.studio.windows.get_mut(&id).unwrap().fold();
            }
            let escape = |pressed| {
                vec![egui::Event::Key {
                    key: Key::Escape,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }]
            };
            for open in [true, false] {
                let now = run(&mut a, vec![escape(true), escape(false)]);
                assert_eq!(now, open, "locked: {locked}");
            }
        }
    }

    #[test]
    fn a_korean_word_can_be_typed_on_a_selected_cell() {
        use egui::{Event::Ime, ImeEvent::*};
        let mut d = desk(2, 2, "");
        assert!(d.ime_wanted(), "or Windows sends Latin letters");
        for (events, seen) in [
            (vec![Ime(Enabled), Ime(Preedit("ㄱ".into()))], ""),
            (vec![Ime(Preedit("가".into()))], "가"),
            (vec![Ime(Preedit("간".into()))], "간"),
            (
                vec![
                    Ime(Disabled),
                    Ime(Commit("가".into())),
                    Ime(Disabled),
                    Ime(Enabled),
                    Ime(Preedit("나".into())),
                ],
                "가나",
            ),
            (
                vec![Ime(Disabled), Ime(Commit("나".into())), Ime(Disabled)],
                "가나",
            ),
        ] {
            d.frame(events);
            assert_eq!(d.table().unwrap().cells[0][0].text, seen);
            assert!(d.ime_wanted());
        }
        d.key(Key::Enter, Modifiers::NONE);
        assert_eq!(texts(&d), [["가나", ""], ["", ""]]);
        assert_eq!((d.head(), d.doc.undo_steps()), (Some(((1, 0), false)), 1));
    }

    /// Whoever types fast goes on in the next cell at once: was the input
    /// method off for a frame on the way there, the first letter came as a
    /// Latin one.
    #[test]
    fn the_input_method_stays_on_from_cell_to_cell() {
        use egui::{Event::Ime, ImeEvent::*};
        for (key, to) in [(Key::Enter, (1, 0)), (Key::Tab, (0, 1))] {
            for together in [true, false] {
                let mut d = desk(2, 2, "");
                let mut frame = |events: Vec<egui::Event>| {
                    d.frame(events);
                    assert!(d.ime_wanted(), "{key:?} {together} {:?}", d.head());
                    d.head()
                };
                frame(vec![Ime(Enabled), Ime(Preedit("ㄱ".into()))]);
                frame(vec![Ime(Preedit("가".into()))]);
                let press = egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                };
                let end = vec![Ime(Disabled), Ime(Commit("가".into())), Ime(Disabled)];
                if together {
                    frame([end, vec![press]].concat());
                } else {
                    frame(end);
                    frame(vec![press]);
                }
                for _ in 0..3 {
                    frame(vec![]);
                }
                assert_eq!(frame(vec![]), Some((to, false)));
                frame(vec![Ime(Enabled), Ime(Preedit("ㄴ".into()))]);
                frame(vec![Ime(Preedit("나".into()))]);
                frame(vec![Ime(Disabled), Ime(Commit("나".into())), Ime(Disabled)]);
                let all = texts(&d);
                assert_eq!((all[0][0], all[to.0][to.1]), ("가", "나"));
            }
        }
    }

    #[test]
    fn a_new_tab_leaves_what_was_written_in_a_cell_as_a_step() {
        let mut d = desk(2, 2, "");
        d.text("가");
        // The only icon beside the one tab.
        let plus = d.ctx.viewport(|v| {
            let mut all = v.prev_pass.widgets.layers().flat_map(|(_, w)| w.iter());
            let icon = all.find(|w| w.sense.senses_click() && w.rect.width() == 22.);
            icon.expect("a button for a new tab").rect.center()
        });
        // Pressed and let go while a frame took long.
        let button = |pressed| egui::Event::PointerButton {
            pos: plus,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        d.frame(vec![egui::Event::PointerMoved(plus)]);
        d.frame(vec![button(true), button(false)]);
        assert_eq!((d.doc.tabs.len(), d.doc.undo_steps()), (2, 1));
        d.doc.undo();
        assert_eq!(texts(&d)[0][0], "");
    }

    #[test]
    fn ctrl_z_while_writing_brings_no_text_of_an_earlier_time() {
        let mut d = desk(2, 2, "");
        let write = |d: &mut Desk, text: &str| {
            d.text(text);
            // The field keeps what rested for a second.
            (0..40).for_each(|_| d.frame(vec![]));
        };
        write(&mut d, "가나");
        d.key(Key::Enter, Modifiers::NONE);
        d.key(Key::Z, CTRL);
        d.key(Key::ArrowUp, Modifiers::NONE);
        write(&mut d, "다");
        assert_eq!(texts(&d)[0][0], "다");
        for _ in 0..3 {
            d.key(Key::Z, CTRL);
            assert_eq!((d.head(), texts(&d)[0][0]), (Some(((0, 0), true)), ""));
        }
        d.key(Key::Y, CTRL);
        assert_eq!(texts(&d)[0][0], "다");
    }

    /// In a frame that took long, letters come together with the click after
    /// them: the clicked cell was opened for them and lost what was in it.
    #[test]
    fn what_was_typed_before_a_click_does_not_empty_the_clicked_cell() {
        for writing in [false, true] {
            let mut t = Table::new(2, 2);
            t.cells[0][1].text = "있던 글".into();
            let mut d = Desk::new("앞\n\n\n", t, "", Vec2::new(420., 420.));
            d.click(d.cell(0, 0));
            if writing {
                d.text("가");
            }
            // Two clicks at once would be a double click.
            (0..8).for_each(|_| d.frame(vec![]));
            let pos = d.cell(0, 1);
            let press = egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            };
            let typed = egui::Event::Text("7".into());
            d.frame(vec![typed, egui::Event::PointerMoved(pos), press]);
            d.button(pos, false);
            d.frame(vec![]);
            assert_eq!(d.head(), Some(((0, 1), false)));
            assert_eq!(texts(&d)[0][1], "있던 글", "{writing}");
        }
    }

    /// Windows goes on composing when the mouse leaves a field in the middle
    /// of a syllable. That emptied the clicked cell, or wrote it there.
    #[test]
    fn a_syllable_left_with_the_mouse_is_nothing_for_the_clicked_cell() {
        use egui::{Event::Ime, ImeEvent::*};
        let ends = |with: &str| vec![Ime(Disabled), Ime(Commit(with.into())), Ime(Disabled)];
        // Handed over once more, ended with nothing, or left to the next key.
        for late in [ends("동"), ends(""), vec![]] {
            for from_text in [false, true] {
                let mut t = Table::new(2, 2);
                t.cells[0][1].text = "있던 글".into();
                let mut d = Desk::new("앞\n\n\n", t, "", Vec2::new(420., 420.));
                let text = egui::pos2(100., 15.);
                d.click(if from_text { text } else { d.cell(0, 0) });
                for e in [Enabled, Preedit("도".into()), Preedit("동".into())] {
                    d.frame(vec![Ime(e)]);
                }
                let next = d.cell(0, 1);
                d.frame(vec![egui::Event::PointerMoved(next)]);
                d.button(next, true);
                d.button(next, false);
                assert!(!d.ime_wanted(), "what makes Windows end the syllable");
                d.frame(late.clone());
                assert!(d.ime_wanted(), "for what is typed next");
                let down = egui::Event::Key {
                    key: Key::ArrowDown,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                };
                let ended = if late.is_empty() { ends("동") } else { vec![] };
                d.frame([ended, vec![down]].concat());
                d.frame(vec![]);
                assert_eq!(d.head(), Some(((1, 1), false)));
                d.frame(vec![Ime(Enabled), Ime(Preedit("가".into()))]);
                d.frame(ends("가"));
                d.key(Key::Enter, Modifiers::NONE);
                let left = if from_text { "" } else { "동" };
                assert_eq!(texts(&d), [[left, "있던 글"], ["", "가"]]);
                let first = d.body.lines().next();
                assert_eq!(first, Some(if from_text { "앞동" } else { "앞" }));
            }
        }
    }

    /// After a frame that took long, all that was typed comes at once.
    #[test]
    fn keys_do_the_same_however_they_are_spread_over_frames() {
        use egui::{Event::Ime, ImeEvent::*};
        let tap = |key: Key, modifiers: Modifiers, text: &str| {
            let of = |pressed| egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            };
            let mut events = vec![of(true), of(false)];
            if !text.is_empty() {
                events.insert(1, egui::Event::Text(text.into()));
            }
            events
        };
        let enter = tap(Key::Enter, Modifiers::NONE, "");
        let syllable = vec![
            Ime(Enabled),
            Ime(Preedit("ㄱ".into())),
            Ime(Preedit("가".into())),
            Ime(Disabled),
            Ime(Commit("가".into())),
            Ime(Disabled),
        ];
        let kinds = [
            tap(Key::A, Modifiers::NONE, "a"),
            tap(Key::Num7, Modifiers::NONE, "7"),
            syllable,
            enter.clone(),
            tap(Key::Tab, Modifiers::NONE, ""),
            tap(Key::ArrowDown, Modifiers::NONE, ""),
            tap(Key::ArrowUp, Modifiers::NONE, ""),
            tap(Key::Delete, Modifiers::NONE, ""),
            tap(Key::B, CTRL, ""),
            [enter.clone(), tap(Key::Z, CTRL, "")].concat(),
        ];
        let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
        let mut rnd = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 20) as usize % n
        };
        // The keys, and each how many frames apart (none: all in one).
        let mut run = |keys: &[egui::Event], split: usize| {
            let mut d = desk(4, 3, "");
            let mut together = vec![];
            for e in keys {
                together.push(e.clone());
                if split > 0 && rnd(split) == 0 {
                    d.frame(std::mem::take(&mut together));
                    if split == 1 {
                        d.frame(vec![]);
                    }
                }
            }
            d.frame(together);
            for _ in 0..keys.len() {
                d.frame(vec![]);
            }
            (d.table().unwrap().cells.clone(), d.head())
        };
        // "12", down, "45", down, "7".
        let line = |t: &str| tap(Key::A, Modifiers::NONE, t);
        let known = [line("12"), enter.clone(), line("45"), enter, line("7")].concat();
        let (cells, head) = run(&known, 0);
        assert_eq!(head, Some(((2, 0), true)));
        assert_eq!(
            [0, 1, 2].map(|r| cells[r][0].text.as_str()),
            ["12", "45", "7"]
        );
        let mut pick = {
            let mut n = 7;
            move || {
                n = (n * 31 + 11) % 1009;
                kinds[n % kinds.len()].clone()
            }
        };
        for _ in 0..12 {
            let keys: Vec<_> = (0..12).flat_map(|_| pick()).collect();
            let want = run(&keys, 1);
            for split in [0, 3] {
                assert_eq!(run(&keys, split), want, "{keys:?}");
            }
        }
    }

    /// Two tables in one tab and one in the next, used in any way.
    #[test]
    fn whatever_was_done_goes_back_and_forth_by_keys_alone() {
        let mut seed = 0xDEAD_BEEF_CAFE_F00D_u64;
        let mut rnd = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 20) as usize % n
        };
        let all = |d: &Desk| -> Vec<(String, Vec<Vec<Vec<Cell>>>)> {
            let tables = |t: &Tab| {
                let shown = t.blocks.iter().filter(|b| t.shows(b));
                let cells = |b: &Block| match b {
                    Block::Table(t) => t.cells.clone(),
                    Block::Picture(_) => unreachable!(),
                };
                shown.map(cells).collect()
            };
            let tabs = d.doc.tabs.iter();
            tabs.map(|t| (t.body.clone(), tables(t))).collect()
        };
        for round in 0..25 {
            let mut d = Desk::new("앞\n", Table::new(2, 2), "\n\n", Vec2::new(420., 420.));
            d.doc.tabs[0].insert_table(4..4, Table::new(2, 2));
            d.doc.add_tab();
            d.doc.tabs[1].insert_table(0..0, Table::new(3, 2));
            d.doc.active = 0;
            d.body = d.doc.tabs[0].body.clone();
            for _ in 0..4 {
                d.frame(vec![]);
            }
            let into_text = |d: &mut Desk, tab: usize| {
                d.doc.requested_tab = Some(tab);
                d.doc.requested_selection = Some(0..0);
                d.frame(vec![]);
                d.frame(vec![]);
            };
            let first = all(&d);
            for _ in 0..12 {
                let none = Modifiers::NONE;
                let side = [Key::ArrowUp, Key::ArrowDown, Key::ArrowRight][rnd(3)];
                match rnd(13) {
                    0..=2 => d.click(egui::pos2(20. + rnd(200) as f32, 12. + rnd(220) as f32)),
                    3 => d.text(["가", "7"][rnd(2)]),
                    4 => d.key([Key::Enter, Key::Escape][rnd(2)], none),
                    5 => d.key(Key::Delete, none),
                    6 => d.key([Key::B, Key::I][rnd(2)], CTRL),
                    7 => d.key(side, [none, Modifiers::SHIFT][rnd(2)]),
                    8 | 9 => {
                        let tip = ["아래에 행 추가", "오른쪽에 열 추가", "표 삭제"][rnd(3)];
                        if d.tool(tip).is_some() {
                            d.press(tip);
                        }
                    }
                    10 => d.doc.paint_selection(rnd(2) == 0, rnd(6) as u8),
                    11 => d.frame(vec![egui::Event::Paste("p\tq\r\nr\ts\r\n".into())]),
                    _ => {
                        let other = 1 - d.doc.active;
                        into_text(&mut d, other);
                    }
                }
                d.frame(vec![]);
            }
            // What is still being written becomes a step.
            let tab = d.doc.active;
            into_text(&mut d, tab);
            let (last, steps) = (all(&d), d.doc.undo_steps());
            for left in (0..steps).rev() {
                d.key(Key::Z, CTRL);
                assert_eq!(d.doc.undo_steps(), left, "{round}: a dead key");
            }
            assert!(all(&d) == first, "{round}: {:?}", all(&d));
            for step in 1..=steps {
                d.key(Key::Y, CTRL);
                assert_eq!(d.doc.undo_steps(), step, "{round}: a dead key");
            }
            assert!(all(&d) == last, "{round}: {:?}", all(&d));
        }
    }

    #[test]
    fn a_table_larger_than_the_window_follows_the_keyboard() {
        let mut d = desk(30, 8, "\n뒤");
        let seen = |d: &Desk, row: usize| {
            let top = d.grid().top() + row as f32 * 33.;
            top >= 8. && top + 32. <= 380.
        };
        for _ in 0..24 {
            d.key(Key::ArrowDown, Modifiers::NONE);
        }
        for _ in 0..12 {
            d.frame(vec![]);
        }
        assert_eq!(d.head(), Some(((24, 0), false)));
        assert!(seen(&d, 24), "{:?}", d.grid());
        // The last column as well: there a click finds it.
        for _ in 0..7 {
            d.key(Key::Tab, Modifiers::NONE);
        }
        for _ in 0..12 {
            d.frame(vec![]);
        }
        let row = d.grid().top() + 23. * 33. + 16.;
        d.click(egui::pos2(380., row));
        assert_eq!(d.head(), Some(((23, 7), false)));
        // Scrolled away with the wheel it stays so until something is typed.
        d.key(Key::ArrowDown, Modifiers::NONE);
        d.wheel(egui::pos2(200., 200.), 2000.);
        assert!(!seen(&d, 24));
        d.text("가");
        for _ in 0..12 {
            d.frame(vec![]);
        }
        assert!(seen(&d, 24), "{:?}", d.grid());
        assert_eq!(texts(&d)[24][7], "가");
    }

    #[test]
    fn the_wheel_goes_on_when_the_bar_comes_under_the_mouse() {
        let lines = "\n글".repeat(60);
        let mut d = desk(2, 2, &lines);
        let bar = d.tool("표 복사").unwrap();
        let top = d.grid().top();
        d.wheel(bar, -40.);
        assert!((d.grid().top() - (top - 40.)).abs() < 1., "{:?}", d.grid());
        // Not over other text once its table is out of view.
        assert!(d.tool("더보기").is_some());
        d.wheel(egui::pos2(300., 300.), -300.);
        assert!(d.tool("더보기").is_none());
        d.wheel(egui::pos2(300., 300.), 400.);
        assert!(d.tool("더보기").is_some(), "and back with it");
        assert_eq!(d.head(), Some(((0, 0), false)));
    }

    #[test]
    fn the_mouse_that_rests_on_the_bar_does_not_take_the_keyboard() {
        let mut d = desk(2, 2, "");
        d.text("가");
        d.press("표 복사");
        // The bar for finding opens: what is typed now is for it.
        let find = Id::new("find");
        d.ctx.memory_mut(|m| m.request_focus(find));
        d.field = Some(String::new());
        for text in ["찾", "기"] {
            d.text(text);
        }
        assert_eq!(d.field.as_deref(), Some("찾기"));
        assert_eq!(texts(&d), [["가", ""], ["", ""]]);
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
        // What pages write in, and the darkest of the bar's own colors.
        for ink in [[0, 0, 0], [51, 51, 51], [23, 43, 77], [30, 50, 110]] {
            assert_eq!(of(None, Some(ink), light), light);
            assert_ne!(of(None, Some(ink), dark), dark);
        }
        for ink in [[255, 255, 255], [232, 234, 237], [201, 209, 217]] {
            assert_eq!(of(None, Some(ink), dark), dark);
            assert_ne!(of(None, Some(ink), light), light);
        }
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
