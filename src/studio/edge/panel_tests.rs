//! 캘린더와 수첩 숨기기: the whole program, without windows. Where the pointer
//! is, what is under it and which monitors there are is told, not asked.
use super::native::{told_window, Told, TOLD};
use super::panel::{Panel, Panels};
use super::*;
use crate::calendar_dock::DockState;
use crate::program_tests::Program;
use crate::storage::SettingsRec;
use egui::{pos2, vec2, Event, ViewportId};

const CAL: Panel = Panel::Calendar;
const BOOK: Panel = Panel::Notebook;
const FOLDERS: Panel = Panel::Folders;
const AWAY: Pos2 = pos2(600., 790.);

/// 1200 x 800, and 1200 x 800 at 150 % to the right of it.
fn main() -> Screen {
    Screen::sample(Rect::from_min_size(Pos2::ZERO, vec2(1200., 800.)), 1.)
}
fn second() -> Screen {
    let mut s = Screen::sample(Rect::from_min_size(pos2(1200., 0.), vec2(1200., 800.)), 1.5);
    (s.id, s.name, s.primary) = ("B".into(), "B".into(), false);
    s
}
fn tab_id(panel: Panel) -> ViewportId {
    ViewportId::from_hash_of(("edge-panel", panel as usize))
}
fn calendar() -> ViewportId {
    ViewportId::from_hash_of("calendar")
}

/// The program, and somebody with a mouse.
struct Hand {
    p: Program,
    /// The title and place of every frame's windows is in `p`.
    frames: usize,
}
impl Drop for Hand {
    fn drop(&mut self) {
        TOLD.set(None);
        crate::system::HAND.set(None);
    }
}
impl Hand {
    fn new() -> Self {
        Self::with(vec![main(), second()])
    }
    fn with(screens: Vec<Screen>) -> Self {
        let pointer = Pointer {
            pos: AWAY,
            down: false,
            hit: None,
            front: Some(99),
        };
        TOLD.set(Some(Told { screens, pointer }));
        crate::system::HAND.set(Some(((AWAY.x as i32, AWAY.y as i32), false)));
        let mut app = App::sample(chrono::Local::now().date_naive());
        app.extra.tutorial = 0;
        app.studio.windows.clear();
        // No alarm of the sample is to come in between.
        for n in app.data.notes.iter_mut() {
            (n.reminder, n.topmost) = (None, false);
        }
        app.main_open = false;
        let mut hand = Self {
            p: Program::new(app),
            frames: 0,
        };
        hand.p.settle(1.);
        hand
    }
    fn screens(&mut self, screens: Vec<Screen>) {
        TOLD.with_borrow_mut(|t| t.as_mut().unwrap().screens = screens);
        // The watch wakes the program for it.
        self.wait(2.1);
        self.p.settle(0.1);
    }
    /// Time passes; the keyboard may go from window to window.
    fn wait(&mut self, seconds: f64) {
        let end = self.p.time() + seconds;
        loop {
            let front = self.p.keys().map_or(Some(99), |id| Some(told_window(id)));
            let before = TOLD.with_borrow_mut(|t| {
                std::mem::replace(&mut t.as_mut().unwrap().pointer.front, front)
            });
            if before != front {
                self.p.frame();
                self.frames += 1;
            }
            if !self.p.step(end) {
                return;
            }
            self.frames += 1;
        }
    }
    /// The pointer goes there, onto this window, and rests.
    fn point(&mut self, pos: Pos2, on: Option<ViewportId>, seconds: f64) {
        TOLD.with_borrow_mut(|t| {
            let p = &mut t.as_mut().unwrap().pointer;
            (p.pos, p.hit) = (pos, on.map(told_window));
            crate::system::HAND.set(Some(((pos.x as i32, pos.y as i32), p.down)));
        });
        self.p.frame();
        self.wait(seconds);
    }
    fn button(&mut self, down: bool) {
        TOLD.with_borrow_mut(|t| {
            let p = &mut t.as_mut().unwrap().pointer;
            p.down = down;
            crate::system::HAND.set(Some(((p.pos.x as i32, p.pos.y as i32), down)));
        });
    }
    fn away(&mut self, seconds: f64) {
        self.point(AWAY, None, seconds);
    }
    fn put(&mut self, panel: Panel, screen: Screen, side: Side) {
        let put = self.p.app.set_panel_edge(panel, Some((&screen, side)));
        assert_eq!(put, Ok(()));
        self.p.settle(0.1);
    }
    fn edge(&self, panel: Panel) -> Option<(String, Side)> {
        let screens = self.p.app.edge_screens();
        screens.iter().find_map(|s| {
            let at = |side: &Side| s.side_of(panel) == Some(*side);
            Side::ALL
                .into_iter()
                .find(at)
                .map(|side| (s.id.clone(), side))
        })
    }
    fn tab(&self, panel: Panel) -> Rect {
        let app = &self.p.app;
        let screens = app.edge_screens();
        let (id, side) = self.edge(panel).unwrap();
        let s = screens.iter().find(|s| s.id == id).unwrap();
        s.panel_tab(
            side,
            panel,
            app.desktop.panels.along_of(panel),
            &app.desktop.panels,
            app.desktop.edge,
            1.,
        )
        .unwrap()
    }
    fn shown(&self, id: ViewportId) -> bool {
        self.p.windows().iter().any(|w| w.0 == id)
    }
    fn open(&self, panel: Panel) -> bool {
        self.shown(panel.viewport())
    }
    /// To the edge, and onto the tab that comes.
    fn hover(&mut self, panel: Panel, seconds: f64) {
        let tab = self.tab(panel);
        let left = self.edge(panel).unwrap().1 == Side::Left;
        let x = if left { tab.left() } else { tab.right() - 1. };
        self.point(pos2(x, tab.center().y + 30.), None, 0.2);
        assert!(self.shown(tab_id(panel)), "its tab is there");
        self.point(tab.center(), Some(tab_id(panel)), seconds);
    }
    fn press(&mut self, panel: Panel, name: &str) {
        self.p.press(panel.viewport(), name);
    }
    fn key(&mut self, window: ViewportId, key: egui::Key) {
        let key = Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        self.p.send(window, vec![key]);
        self.p.settle(0.1);
    }
}

#[test]
fn hidden_it_costs_nothing_and_its_tab_brings_it_out_and_it_goes_back() {
    let mut h = Hand::new();
    h.p.app.show_calendar();
    h.p.app.open_project_dock();
    h.p.settle(0.2);
    h.put(CAL, main(), Side::Left);
    h.put(BOOK, main(), Side::Right);
    h.p.app.toast.clear();
    assert!(h.p.windows().is_empty(), "both are hidden at once");
    let n = h.p.frames_at_rest();
    assert!(n < 30, "{n} frames in ten minutes");
    assert!(h.p.windows().is_empty());
    h.p.give_keys(None);

    for (panel, name) in [(CAL, "캘린더 탭"), (BOOK, "수첩 탭")] {
        h.hover(panel, 0.);
        assert_eq!(h.p.windows()[0].1, name);
        assert_eq!(h.p.windows().len(), 1, "the tab alone");
        h.wait(0.4);
        assert!(h.open(panel));
        assert_eq!(h.p.keys(), None, "the keyboard stays where it was");
        let (at, size) = h.p.app.studio.edge.panels.put_at(panel).unwrap();
        let (tab, window) = (h.tab(panel), Rect::from_min_size(at, size));
        assert!(main().work.contains_rect(window), "{window:?}");
        assert!(!window.shrink(1.).intersects(tab));
        let beside = if panel == CAL {
            window.left() - tab.right()
        } else {
            tab.left() - window.right()
        };
        assert!(beside.abs() < 1., "{beside}");
        // Read for a while: hardly any frames.
        h.frames = 0;
        h.point(window.center(), Some(panel.viewport()), 0.5);
        h.frames = 0;
        h.wait(60.);
        assert!(h.open(panel));
        assert!(h.frames < 100, "{} frames a minute", h.frames);
        // A moment outside is not leaving.
        h.away(0.3);
        h.point(window.center(), Some(panel.viewport()), 0.2);
        h.away(0.3);
        assert!(h.open(panel));
        h.wait(0.4);
        assert!(!h.open(panel));
        h.wait(1.);
        assert!(h.p.windows().is_empty(), "the tab goes, too");
        let n = h.p.frames_at_rest();
        assert!(n < 30, "{panel:?}: {n} frames in ten minutes");
        h.p.app.toast.clear();
    }
    assert_eq!(h.p.trouble(), Vec::<String>::new());
}

#[test]
fn a_pointer_that_passes_or_presses_opens_nothing() {
    let mut h = Hand::new();
    h.put(CAL, main(), Side::Left);
    let edge = pos2(0., 300.);
    // The corners, a button that is down, a window that covers it.
    for at in [pos2(0., 30.), pos2(0., 790.)] {
        h.point(at, None, 0.5);
        assert!(h.p.windows().is_empty(), "{at:?}");
    }
    h.away(0.1);
    h.button(true);
    h.point(edge, None, 0.5);
    h.button(false);
    h.wait(0.5);
    assert!(h.p.windows().is_empty(), "it was pressed on the way");
    // Its tab alone does not open it, nor does passing over that.
    h.away(0.1);
    h.point(edge, None, 2.);
    assert!(h.shown(tab_id(CAL)) && !h.open(CAL));
    let tab = h.tab(CAL).center();
    h.point(tab, Some(tab_id(CAL)), 0.05);
    h.away(1.);
    assert!(h.p.windows().is_empty());
    // 나오는 시간 and 바로 펼치기.
    h.p.app.desktop.panels.show_after = 0.8;
    h.hover(CAL, 0.6);
    assert!(!h.open(CAL));
    h.wait(0.4);
    assert!(h.open(CAL));
    h.p.app.desktop.panels.hide_after = 2.;
    h.away(1.7);
    assert!(h.open(CAL));
    h.wait(1.5);
    assert!(!h.open(CAL));
    h.p.app.desktop.panels.at_once = true;
    h.p.app.desktop.panels.show_after = 0.;
    h.point(edge, None, 0.1);
    assert!(h.open(CAL), "no tab has to be hit");
    h.p.app.desktop.panels.hide_after = 0.2;
    h.wait(3.);
    assert!(h.open(CAL), "the pointer is still at the edge");
    h.away(0.4);
    assert!(!h.open(CAL));
}

#[test]
fn it_stays_while_it_is_written_in_or_something_of_it_is_open() {
    let mut h = Hand::new();
    h.p.app.put_in_project_dock(0, true);
    h.p.settle(0.2);
    h.put(BOOK, main(), Side::Left);
    let note = (0..h.p.app.data.notes.len())
        .find(|&i| h.p.app.data.notes[i].project == Some(0) && !h.p.app.data.notes[i].done)
        .unwrap();
    h.p.give_keys(None);
    h.hover(BOOK, 0.5);
    let inside = pos2(200., 300.);
    h.point(inside, Some(BOOK.viewport()), 0.2);

    // The title of a memo of it.
    let title = h.p.app.data.notes[note].title.clone();
    h.p.press(BOOK.viewport(), &title);
    h.wait(0.6);
    assert!(h.p.app.project_dock.holds(note));
    let field = h.p.text(BOOK.viewport(), &title).unwrap();
    h.p.click(BOOK.viewport(), field);
    h.p.send(BOOK.viewport(), vec![Event::PointerGone]);
    h.away(1.);
    h.p.send(BOOK.viewport(), vec![Event::Text("한글".into())]);
    h.p.frame();
    assert_ne!(h.p.app.data.notes[note].title, title);
    h.frames = 0;
    h.wait(30.);
    assert!(h.open(BOOK), "somebody writes in it");
    assert!(h.frames < 60, "{}", h.frames);
    // Escape leaves the field first, and hides it then.
    h.key(BOOK.viewport(), egui::Key::Escape);
    assert!(h.open(BOOK));
    h.key(BOOK.viewport(), egui::Key::Escape);
    assert!(!h.open(BOOK));
    // The memo is there when it comes back.
    h.p.give_keys(None);
    h.hover(BOOK, 0.5);
    assert!(h.open(BOOK) && h.p.app.project_dock.holds(note));

    // A menu that belongs to it.
    h.point(inside, Some(BOOK.viewport()), 0.1);
    h.press(BOOK, "표시할 프로젝트 고르기");
    let menu = h.p.windows().iter().find(|w| w.1 == "메모 메뉴").unwrap().0;
    h.p.give_keys(Some(menu));
    h.p.send(BOOK.viewport(), vec![Event::PointerGone]);
    h.point(pos2(700., 300.), Some(menu), 3.);
    assert!(h.open(BOOK), "its menu is open");
    h.key(menu, egui::Key::Escape);
    h.p.give_keys(None);
    h.away(1.);
    assert!(!h.open(BOOK));

    // A question of the calendar, and its options over it.
    h.put(CAL, main(), Side::Right);
    h.hover(CAL, 0.5);
    h.p.app.pending_date_drop = Some((note, h.p.app.day));
    h.away(3.);
    assert!(h.open(CAL), "it asks something");
    h.p.app.pending_date_drop = None;
    h.p.frame();
    h.wait(1.);
    assert!(!h.open(CAL));
    assert_eq!(h.p.trouble(), Vec::<String>::new());
}

#[test]
fn a_memo_carried_to_its_edge_brings_the_calendar_out() {
    let mut h = Hand::new();
    h.put(CAL, main(), Side::Right);
    h.p.app.open_sticker(1, None);
    h.p.settle(0.3);
    h.p.give_keys(None);
    let carry = |h: &mut Hand, on: bool| {
        h.button(on);
        let started = h.p.time();
        h.p.app.studio.drag = on.then_some(StickerDrag {
            shift: false,
            note: 1,
            origin: pos2(300., 300.),
            mode: Mode::Sticker,
            always_restore: false,
            started,
            saw_down: true,
            carry: None,
        });
    };
    // Whoever does not want it.
    h.p.app.desktop.panels.drag_opens = false;
    carry(&mut h, true);
    h.point(pos2(1195., 400.), None, 0.5);
    assert!(!h.open(CAL));
    h.p.app.desktop.panels.drag_opens = true;
    h.point(pos2(1195., 400.), None, 0.5);
    assert!(h.open(CAL), "it comes, to be dropped on");
    h.point(pos2(700., 400.), None, 3.);
    assert!(h.open(CAL), "while it is carried");
    let day = h.p.app.cal_cells[&calendar()].1[10];
    let now = h.p.time();
    let hit = h.p.app.schedule_target_at(day.0.center(), now);
    assert_eq!(hit, Some((day.1, true)), "its days take it");
    carry(&mut h, false);
    h.away(1.);
    assert!(!h.open(CAL));

    // The edge takes no memo, wherever it is let go.
    h.p.app.desktop.edge.enabled = true;
    let drag = |at| StickerDrag {
        shift: false,
        note: 1,
        origin: at,
        mode: Mode::Sticker,
        always_restore: false,
        started: 0.,
        saw_down: true,
        carry: None,
    };
    let d = drag(pos2(300., 300.));
    assert!(!h.p.app.drop_at_edge(&d, pos2(1195., 400.)));
    assert!(h.p.app.drop_at_edge(&d, pos2(5., 400.)));
}

#[test]
fn the_same_command_brings_it_out_and_hides_it() {
    let mut h = Hand::new();
    h.put(CAL, main(), Side::Left);
    h.put(BOOK, second(), Side::Right);
    for (panel, toggle) in [
        (CAL, App::toggle_calendar as fn(&mut App)),
        (BOOK, App::toggle_project_dock),
    ] {
        h.p.give_keys(None);
        toggle(&mut h.p.app);
        h.p.settle(0.2);
        assert!(h.open(panel));
        assert_eq!(h.p.keys(), Some(panel.viewport()), "with the keyboard");
        h.wait(20.);
        assert!(h.open(panel), "while it has that");
        toggle(&mut h.p.app);
        h.p.settle(0.1);
        assert!(!h.open(panel));
        // Another window is used: it goes back by itself.
        toggle(&mut h.p.app);
        h.p.settle(0.2);
        h.wait(1.);
        h.p.give_keys(None);
        h.wait(1.);
        assert!(!h.open(panel));
        // Brought out by the pointer, the command gives it the keyboard.
        h.hover(panel, 0.5);
        toggle(&mut h.p.app);
        h.p.settle(0.2);
        assert!(h.open(panel) && h.p.keys() == Some(panel.viewport()));
        toggle(&mut h.p.app);
        h.p.settle(0.2);
        assert!(!h.open(panel));
        h.away(1.);
    }
    // 수첩에 띄우기 always shows it.
    for _ in 0..2 {
        h.p.app.put_in_project_dock(0, true);
        h.p.settle(0.2);
        assert!(h.open(BOOK));
    }
    // Without an edge the command shows it, as ever.
    h.p.app.set_panel_edge(CAL, None).unwrap();
    for _ in 0..2 {
        h.p.app.toggle_calendar();
        h.p.settle(0.2);
        assert!(h.open(CAL));
    }
    let anew = |t: &String| t.ends_with("made anew");
    assert!(!h.p.trouble().iter().any(anew));
}

#[test]
fn the_buttons_of_the_bars() {
    if !cfg!(windows) {
        return;
    }
    for panel in [CAL, BOOK] {
        let mut h = Hand::new();
        let at = pos2(500., 50.);
        let size = panel.sizes().1 + vec2(30., 20.);
        h.p.app.cal.set_place(at, size);
        h.p.app.project_dock.prefs.at = Some([at.x, at.y, size.x, size.y]);
        match panel {
            Panel::Calendar => h.p.app.show_calendar(),
            Panel::Notebook => h.p.app.open_project_dock(),
            Panel::Folders => unreachable!(),
        }
        h.p.settle(0.2);
        h.press(panel, "화면 끝에 숨기기");
        assert!(!h.open(panel));
        assert_eq!(h.edge(panel), Some(("A".into(), Side::Right)), "the nearer");
        assert!(h.p.app.toast.ends_with("화면 오른쪽 끝에 숨겼어요"));
        // 되돌리기.
        assert!(h.p.app.take_back_said());
        h.p.settle(0.1);
        assert!(h.open(panel) && h.edge(panel).is_none());
        // The nearest side can be shared even in immediate mode.
        h.p.app.desktop.panels.at_once = true;
        h.put(if panel == CAL { BOOK } else { CAL }, main(), Side::Right);
        h.p.settle(3.);
        h.press(panel, "화면 끝에 숨기기");
        assert_eq!(h.edge(panel), Some(("A".into(), Side::Right)));

        // 열어 두기.
        h.p.give_keys(None);
        h.hover(panel, 0.5);
        h.press(panel, "열어 두기");
        h.p.give_keys(None);
        h.p.send(panel.viewport(), vec![Event::PointerGone]);
        h.away(1.);
        h.frames = 0;
        h.wait(60.);
        assert!(h.open(panel));
        assert!(h.frames < 20, "{} frames a minute", h.frames);
        h.press(panel, "열어 두기");
        h.p.give_keys(None);
        h.p.send(panel.viewport(), vec![Event::PointerGone]);
        h.away(1.5);
        assert!(!h.open(panel));

        // 닫기 and 최소화 hide it at once.
        for k in 0..2 {
            h.hover(panel, 0.5);
            let all = h.p.find_all(panel.viewport(), "숨기기");
            assert_eq!(all.len(), 2);
            h.p.click(panel.viewport(), all[k]);
            assert!(!h.open(panel));
            assert!(h.p.app.panel_hides(panel));
            h.p.give_keys(None);
            h.away(1.);
        }

        // Its size is remembered, and that of the window is another.
        h.hover(panel, 0.5);
        let pulled = size + vec2(60., 40.);
        h.p.resize(panel.viewport(), pulled);
        h.point(pos2(300., 300.), Some(panel.viewport()), 0.3);
        h.away(1.5);
        h.hover(panel, 0.5);
        let window = |h: &Hand| {
            h.p.windows()
                .iter()
                .find(|w| w.0 == panel.viewport())
                .unwrap()
                .2
        };
        assert_eq!(window(&h), pulled);

        // 화면 끝에서 꺼내기: where and as large as it was.
        h.press(panel, "화면 끝에서 꺼내기");
        h.p.settle(0.2);
        h.away(2.);
        assert!(h.open(panel) && !h.p.app.panel_hides(panel));
        assert_eq!(window(&h), size);
        assert_eq!(h.p.trouble(), Vec::<String>::new());

        // 바탕화면에 고정 takes it from the edge.
        h.press(panel, "화면 끝에 숨기기");
        h.p.give_keys(None);
        h.hover(panel, 0.5);
        h.p.app.panel_from_edge_to_desktop(&h.p.ctx.clone(), panel);
        h.p.settle(0.3);
        h.away(2.);
        assert!(h.open(panel) && !h.p.app.panel_hides(panel));
        let stands = match panel {
            Panel::Calendar => h.p.app.cal.stands(),
            Panel::Notebook => h.p.app.project_dock.prefs.pinned,
            Panel::Folders => unreachable!(),
        };
        assert!(stands);
        assert_eq!(window(&h), size);
        // And hiding at the edge ends that.
        h.put(panel, main(), Side::Left);
        assert!(!h.open(panel));
        assert!(!h.p.app.cal.stands() && !h.p.app.project_dock.prefs.pinned);
        assert_eq!(h.p.trouble(), Vec::<String>::new());
    }
}

#[test]
fn a_tab_is_dragged_along_its_edge_to_another_one_and_away() {
    let mut h = Hand::new();
    h.put(CAL, main(), Side::Left);
    h.put(BOOK, second(), Side::Right);
    let drag = |h: &mut Hand, panel: Panel, to: Pos2| {
        let tab = h.tab(panel).center();
        h.p.app.desktop.panels.show_after = 1.;
        h.hover(panel, 0.1);
        h.button(true);
        let [press, _] = crate::picture::Camera::click(pos2(12., 50.));
        h.p.send(tab_id(panel), press);
        h.point(tab, Some(tab_id(panel)), 0.05);
        h.point(to, Some(tab_id(panel)), 0.2);
        assert!(h.p.windows().iter().any(|w| w.1 == "탭 이동"));
        h.button(false);
        h.point(to, None, 0.1);
        h.p.app.desktop.panels.show_after = 0.1;
    };
    drag(&mut h, CAL, pos2(3., 600.));
    assert_eq!(h.edge(CAL), Some(("A".into(), Side::Left)));
    assert!((h.tab(CAL).center().y - 600.).abs() < 2., "along its edge");
    h.away(1.);
    drag(&mut h, CAL, pos2(1190., 200.));
    assert_eq!(h.edge(CAL), Some(("A".into(), Side::Right)));
    assert!((h.tab(CAL).center().y - 200.).abs() < 2.);
    h.away(1.);
    // Dropping on a used side suspends immediate opening.
    h.p.app.desktop.panels.at_once = true;
    drag(&mut h, CAL, pos2(2390., 300.));
    assert_eq!(h.edge(CAL), Some(("B".into(), Side::Right)));
    assert_eq!(h.edge(CAL), h.edge(BOOK));
    assert!(!h
        .p
        .app
        .desktop
        .panels
        .opens_immediately(&h.p.app.edge_screens()));
    h.away(1.);
    drag(&mut h, CAL, pos2(1205., 300.));
    assert_eq!(h.edge(CAL), Some(("B".into(), Side::Left)));
    h.away(1.);
    assert!(!h.open(CAL));
    // Away from all of them it is a window there.
    drag(&mut h, CAL, pos2(600., 100.));
    h.p.settle(0.3);
    assert!(h.open(CAL) && !h.p.app.panel_hides(CAL));
    let (at, size) = h.p.app.cal.ordinary().unwrap();
    assert!(Rect::from_min_size(at, size).contains(pos2(600., 100.)));
    h.wait(3.);
    assert!(h.open(CAL));

    // A press without moving brings it out, with the keyboard.
    h.hover(BOOK, 0.);
    let [press, release] = crate::picture::Camera::click(pos2(12., 50.));
    h.button(true);
    h.p.send(tab_id(BOOK), press);
    h.p.frame();
    h.button(false);
    h.p.send(tab_id(BOOK), release);
    h.p.settle(0.2);
    assert!(h.open(BOOK) && h.p.keys() == Some(BOOK.viewport()));
}

/// Press within the tab, hold, then release at a physical desktop point.
fn drag_tab(h: &mut Hand, panel: Panel, grab: f32, to: Pos2, hold: f64) {
    h.away(0.04);
    h.p.app.desktop.panels.show_after = 1.;
    h.hover(panel, 0.02);
    let tab = h.tab(panel);
    let from = pos2(tab.center().x, tab.top() + grab * tab.height());
    h.point(from, Some(tab_id(panel)), 0.03);
    h.button(true);
    let [press, _] = crate::picture::Camera::click(pos2(12., grab * 100.));
    h.p.send(tab_id(panel), press);
    h.point(from, Some(tab_id(panel)), 0.05);
    let before = h.p.app.desktop.panels.clone();
    h.point(to, Some(tab_id(panel)), hold);
    assert_eq!(before, h.p.app.desktop.panels, "preview must not commit");
    assert!(h.p.windows().iter().any(|w| w.1 == "탭 이동"));
    for peer in Panel::ALL {
        if h.edge(peer) == h.edge(panel) {
            assert!(h.shown(tab_id(peer)), "{peer:?} vanished during drag");
            assert!(!h.open(peer));
        }
    }
    h.button(false);
    h.point(to, None, 0.1);
}

#[cfg(windows)]
#[test]
fn dragged_tab_tracks_the_grip_over_the_rail_and_swaps_only_on_release() {
    for side in [Side::Left, Side::Right] {
        let mut h = Hand::new();
        h.put(CAL, main(), side);
        h.put(BOOK, main(), side);
        h.p.app.desktop.panels.show_after = 1.;
        h.hover(CAL, 0.02);
        let (a, b) = (h.tab(CAL), h.tab(BOOK));
        let grip = vec2(
            if side == Side::Left {
                2.
            } else {
                a.width() - 2.
            },
            19.,
        );
        let from = a.min + grip;
        h.point(from, Some(tab_id(CAL)), 0.03);
        h.button(true);
        let [press, _] = crate::picture::Camera::click(grip.to_pos2());
        h.p.send(tab_id(CAL), press);
        h.point(from, Some(tab_id(CAL)), 0.05);
        let inward = side.inward();
        for distance in [50., 9., 0., -1., 0.] {
            let to = b.min + grip + inward * distance;
            h.point(to, Some(tab_id(CAL)), 0.1);
            let expected = b.min + inward * distance.max(0.);
            let asked = h.p.asked();
            let last = asked
                .iter()
                .rev()
                .find(|s| s.contains("\"탭 이동\": put "))
                .unwrap();
            assert!(
                last.contains(&format!("put {expected:?} ")),
                "{last} vs {expected:?}"
            );
            assert_eq!((h.tab(CAL), h.tab(BOOK)), (a, b));
        }
        h.button(false);
        h.point(b.min + grip, None, 0.1);
        assert_eq!((h.tab(CAL), h.tab(BOOK)), (b, a));
        assert!(!h.shown(ViewportId::from_hash_of("edge-panel-carry")));
    }
}

#[test]
fn centred_shared_tabs_swap_without_walking_down_the_edge() {
    for side in [Side::Left, Side::Right] {
        let mut h = Hand::new();
        for panel in Panel::ALL {
            h.put(panel, main(), side);
            assert!((h.tab(CAL).top() + h.tab(panel).bottom() - 800.).abs() <= 1.);
        }
        let mut expected = Panel::ALL.map(|p| h.tab(p));
        for (i, (a, b)) in [
            (CAL, BOOK),
            (FOLDERS, CAL),
            (BOOK, FOLDERS),
            (FOLDERS, BOOK),
            (CAL, FOLDERS),
            (BOOK, CAL),
        ]
        .into_iter()
        .enumerate()
        {
            let to = expected[b as usize].center();
            drag_tab(&mut h, a, 0.5, to, if i == 0 { 0.85 } else { 0.12 });
            expected.swap(a as usize, b as usize);
            assert_eq!(Panel::ALL.map(|p| h.tab(p)), expected);
        }
        // The top tab dropped exactly in the gap between the other two.
        let to = pos2(
            expected[0].center().x,
            (expected[1].bottom() + expected[2].top()) / 2.,
        );
        drag_tab(&mut h, CAL, 0.5, to, 0.15);
        let mut positions = Panel::ALL.map(|p| h.tab(p));
        positions.sort_by(|a, b| a.top().total_cmp(&b.top()));
        assert_eq!(positions, expected);
        assert_ne!(h.tab(CAL), expected[0]);
        assert_eq!(h.p.trouble(), Vec::<String>::new());
    }
}

#[test]
fn off_centre_grab_and_stored_slots_survive_a_restart() {
    let mut h = Hand::new();
    for p in Panel::ALL {
        h.put(p, main(), Side::Left);
    }
    let neighbours = [h.tab(BOOK), h.tab(FOLDERS)];
    drag_tab(&mut h, CAL, 0.1, pos2(5., 130.), 0.25);
    assert_eq!(h.tab(CAL).top(), 120.);
    assert_eq!([h.tab(BOOK), h.tab(FOLDERS)], neighbours);
    let to = h.tab(CAL).center();
    drag_tab(&mut h, BOOK, 0.5, to, 0.25);
    assert_eq!(h.tab(BOOK).top(), 120.);
    let positions = Panel::ALL.map(|p| h.tab(p));
    let mut saved = h.p.app.snapshot(&std::env::temp_dir());
    let json = serde_json::to_string(&saved.settings.edge_panels).unwrap();
    saved.settings.edge_panels = serde_json::from_str(&json).unwrap();
    h.p.app.restore(&saved);
    h.p.settle(0.3);
    assert_eq!(Panel::ALL.map(|p| h.tab(p)), positions);
    h.p.app.set_panel_edge(BOOK, None).unwrap();
    h.put(BOOK, second(), Side::Right);
    assert_eq!(h.tab(BOOK).center().y, 400.);
    h.put(BOOK, main(), Side::Left);
    assert_eq!(Panel::ALL.map(|p| h.tab(p)), positions);
}

#[test]
fn a_direct_drop_on_another_monitor_exchanges_the_two_slots() {
    let mut h = Hand::new();
    h.put(CAL, main(), Side::Left);
    h.put(BOOK, main(), Side::Left);
    h.put(FOLDERS, second(), Side::Right);
    let [a, b, c] = Panel::ALL.map(|p| h.tab(p));
    drag_tab(&mut h, CAL, 0.5, c.center(), 0.7);
    assert_eq!(Panel::ALL.map(|p| h.tab(p)), [c, b, a]);
    drag_tab(&mut h, CAL, 0.5, a.center(), 0.7);
    assert_eq!(Panel::ALL.map(|p| h.tab(p)), [a, b, c]);
}

#[test]
fn shared_tabs_stay_separate_and_each_opens_its_own_panel() {
    let mut h = Hand::new();
    for side in [Side::Top, Side::Bottom] {
        assert!(h
            .p
            .app
            .set_panel_edge(FOLDERS, Some((&main(), side)))
            .is_err());
    }
    for panel in Panel::ALL {
        h.put(panel, main(), Side::Left);
    }
    let saved = h.p.app.snapshot(&std::env::temp_dir());
    let json = serde_json::to_string(&saved.settings.edge_panels).unwrap();
    let read = serde_json::from_str::<Panels>(&json).unwrap().normalized();
    assert_eq!(read, saved.settings.edge_panels);
    h.p.app.restore(&saved);
    h.p.settle(0.3);
    for p in Panel::ALL {
        assert_eq!(h.edge(p), Some(("A".into(), Side::Left)));
        assert!(!h.open(p));
        for q in Panel::ALL {
            assert!(p == q || !h.tab(p).intersects(h.tab(q)));
        }
    }
    h.point(pos2(0., 100.), None, 0.5);
    for p in Panel::ALL {
        assert!(h.shown(tab_id(p)) && !h.open(p));
    }
    for p in Panel::ALL {
        h.point(h.tab(p).center(), Some(tab_id(p)), 0.4);
        for q in Panel::ALL {
            assert_eq!(h.open(q), p == q, "{p:?} hovered, {q:?} checked");
        }
    }
    h.away(2.);
    assert!(!h.open(FOLDERS));
    h.put(FOLDERS, second(), Side::Right);
    h.hover(FOLDERS, 0.5);
    assert!(h.open(FOLDERS));
    h.press(FOLDERS, "화면 끝에서 꺼내기");
    assert!(!h.open(FOLDERS) && !h.p.app.panel_hides(FOLDERS));
    assert_eq!(h.p.trouble(), Vec::<String>::new());
}

#[test]
fn carrying_a_sticker_to_a_shared_tab_files_it_only_on_release() {
    use crate::studio::FileIn;
    let mut h = Hand::new();
    h.p.app.put_in_project_dock(0, true);
    h.p.app.assign_project(1, None);
    let folder = h.p.app.catalog.create_folder();
    h.p.app.catalog.assign_notes(&[1], None);
    let date = h.p.app.data.notes[1].date;
    for p in Panel::ALL {
        h.put(p, main(), Side::Right);
    }
    h.p.app.open_sticker(1, None);
    h.p.settle(0.3);
    for (panel, target) in [
        (BOOK, FileIn::Project(0)),
        (FOLDERS, FileIn::Folder(Some(folder))),
    ] {
        h.button(true);
        h.p.app.studio.drag = Some(StickerDrag {
            shift: false,
            note: 1,
            origin: pos2(300., 300.),
            mode: Mode::Sticker,
            always_restore: false,
            started: h.p.time(),
            saw_down: true,
            carry: None,
        });
        h.point(pos2(1199., 120.), None, 0.4);
        for p in Panel::ALL {
            assert!(h.shown(tab_id(p)) && !h.open(p));
        }
        h.point(h.tab(panel).center(), None, 0.5);
        assert!(h.p.app.over_filing_panel(1));
        assert!(!h.p.app.over_filing_panel(2));
        for p in Panel::ALL {
            assert_eq!(h.open(p), p == panel);
        }
        let row =
            h.p.app
                .studio
                .filing_rows
                .iter()
                .find(|r| r.target == target)
                .expect("visible destination");
        h.point(row.area.center(), Some(panel.viewport()), 0.15);
        assert!(!h.p.app.catalog.assignments.contains_key(&1));
        if panel == BOOK {
            assert_eq!(h.p.app.data.notes[1].project, None);
        }
        h.button(false);
        h.p.frame();
        assert_eq!(h.p.app.data.notes[1].project, Some(0));
        assert_eq!(h.p.app.data.notes[1].date, date);
        assert!(h.p.app.studio.drag.is_none());
        assert!(!h.p.app.over_filing_panel(1));
        assert!(!h.p.app.data.notes[1].topmost);
        h.away(2.);
    }
    assert_eq!(h.p.app.catalog.assignments.get(&1), Some(&folder));
    h.p.app.catalog_history(false);
    assert!(!h.p.app.catalog.assignments.contains_key(&1));
    assert_eq!(h.p.app.data.notes[1].project, Some(0));
    h.p.app.catalog_history(false);
    assert_eq!(h.p.app.data.notes[1].project, None);
    assert_eq!(h.p.trouble(), Vec::<String>::new());
}

#[test]
#[cfg(feature = "catalog-revamp")]
fn folder_panel_respects_hidden_branches_and_opens_a_memo() {
    use crate::studio::FileIn;
    let mut h = Hand::new();
    let app = &mut h.p.app;
    let parent = app.catalog.create_folder();
    app.catalog.folder_selected = Some(parent);
    let child = app.catalog.create_folder();
    app.catalog.folders[child].title = "숨긴 하위 폴더".into();
    app.catalog.hidden_folders.insert(parent);
    app.catalog.folder_selected = None;
    let visible = app.catalog.create_folder();
    app.catalog.folders[visible].title = "검토할 메모".into();
    app.data.notes[1].title = "폴더로 찾은 메모".into();
    app.catalog.assign_notes(&[1], Some(visible));
    app.file_sticker(1, FileIn::Folder(Some(child)));
    assert_eq!(app.catalog.assignments.get(&1), Some(&visible));
    app.data.notes[1].locked = true;
    app.file_sticker(1, FileIn::Folder(None));
    assert_eq!(app.catalog.assignments.get(&1), Some(&visible));
    app.data.notes[1].locked = false;
    h.put(FOLDERS, main(), Side::Right);
    h.hover(FOLDERS, 0.5);
    let id = FOLDERS.viewport();
    assert!(h.p.text(id, "숨긴 하위 폴더").is_none());
    h.press(FOLDERS, "검토할 메모");
    h.press(FOLDERS, "폴더로 찾은 메모");
    assert!(h.p.app.studio.windows[&1].open);
    let memo = crate::studio::viewport(1);
    assert_eq!(h.p.keys(), Some(memo));
    assert!(h.p.app.studio.windows[&1].above_source);
    assert!(!h.p.app.data.notes[1].topmost);
    h.p.give_keys(Some(id));
    h.p.send(memo, vec![Event::WindowFocused(false)]);
    h.p.settle(0.2);
    assert!(!h.p.app.studio.windows[&1].above_source);
    assert_eq!(h.p.trouble(), Vec::<String>::new());
}

#[test]
fn edge_list_right_click_keeps_the_menu_and_acts_on_the_clicked_memo() {
    for panel in [BOOK, FOLDERS] {
        let mut h = Hand::new();
        let app = &mut h.p.app;
        let memo = app
            .data
            .notes
            .iter()
            .position(|n| n.project == Some(0) && !n.done)
            .unwrap();
        app.data.notes[memo].title = "우클릭할 메모".into();
        app.data.notes[memo].starred = false;
        app.data.notes[memo].wiki = false;
        app.desktop.edge.enabled = true;
        if panel == BOOK {
            app.put_in_project_dock(0, true);
        } else {
            let folder = app.catalog.create_folder();
            app.catalog.folders[folder].title = "검토".into();
            app.catalog.assign_notes(&[memo], Some(folder));
        }
        h.p.settle(0.2);
        h.put(panel, main(), Side::Left);
        h.hover(panel, 0.5);
        let id = panel.viewport();
        h.point(pos2(200., 300.), Some(id), 0.2);
        if panel == FOLDERS {
            h.press(panel, "검토");
        }
        h.p.settle(0.2);
        let pos = h.p.find(id, "우클릭할 메모").expect("memo row");
        h.p.right_click(id, pos);
        let menu =
            h.p.windows()
                .into_iter()
                .find(|w| w.1 == "메모 메뉴")
                .expect("a floating menu")
                .0;
        h.p.give_keys(Some(menu));
        h.point(pos2(530., 330.), Some(menu), 1.);
        assert!(h.open(panel));
        for command in [
            "스티커로 열기",
            "크게 열기",
            "새 스티커",
            "새 폴더",
            "새 프로젝트",
            "위키 등록",
            "알람 등록",
            "잠그기",
            "가장자리로 숨기기",
            "휴지통으로 이동",
            "메모 영구 삭제…",
        ] {
            assert!(h.p.text(menu, command).is_some(), "{panel:?}: {command}");
        }
        h.p.press(menu, "중요 메모 등록");
        assert!(h.p.app.data.notes[memo].starred);
        assert!(!h.p.app.data.notes[memo].deleted);
        h.point(pos2(200., 300.), Some(id), 0.2);
        h.p.right_click(id, pos);
        h.p.press(menu, "새 폴더");
        h.p.settle(0.3);
        let dialog =
            h.p.windows()
                .into_iter()
                .find(|w| w.1 == "새 폴더")
                .expect("name dialog")
                .0;
        h.p.give_keys(Some(dialog));
        h.p.send(dialog, vec![Event::Text("검토 자료".into())]);
        h.p.settle(0.2);
        h.key(dialog, egui::Key::Enter);
        h.p.settle(0.3);
        let app = &h.p.app;
        if panel == BOOK {
            let f = app.catalog.project_folders.last().expect("notebook folder");
            assert_eq!((f.title.as_str(), f.project), ("검토 자료", 0));
        } else {
            let f = app.catalog.folders.last().unwrap();
            assert_eq!(
                (f.title.as_str(), f.parent),
                ("검토 자료", Some(app.catalog.assignments[&memo]))
            );
        }
        assert_eq!(h.p.trouble(), Vec::<String>::new());
    }
}

#[test]
fn new_sticker_in_the_edge_menu_inherits_the_clicked_group() {
    for panel in [BOOK, FOLDERS] {
        let mut h = Hand::new();
        let app = &mut h.p.app;
        let mut folder = None;
        let title = if panel == BOOK {
            app.put_in_project_dock(0, true);
            app.data.projects[0].clone()
        } else {
            let f = app.catalog.create_folder();
            app.catalog.folders[f].title = "이번 주".into();
            app.catalog.folder_selected = None;
            folder = Some(f);
            "이번 주".into()
        };
        h.p.settle(0.2);
        h.put(panel, main(), Side::Left);
        h.hover(panel, 0.5);
        let id = panel.viewport();
        h.point(pos2(200., 300.), Some(id), 0.2);
        let pos = h.p.text(id, &title).expect("group header");
        h.p.right_click(id, pos);
        let menu =
            h.p.windows()
                .into_iter()
                .find(|w| w.1 == "메모 메뉴")
                .expect("group menu")
                .0;
        let before = h.p.app.data.notes.len();
        h.p.press(menu, "새 스티커");
        let app = &h.p.app;
        assert_eq!(app.data.notes.len(), before + 1);
        assert!(app.sticker_seen(before));
        assert_eq!(app.data.notes[before].project, (panel == BOOK).then_some(0));
        assert_eq!(app.catalog.assignments.get(&before).copied(), folder);
    }
}

#[test]
fn list_can_hide_a_closed_memo_and_take_it_back_out() {
    let mut h = Hand::new();
    let app = &mut h.p.app;
    app.desktop.edge.enabled = true;
    assert!(!app.sticker_seen(1));
    app.toggle_list_edge(&h.p.ctx, 1, None);
    assert!(app.memo_in_tab(1));
    assert!(!app.sticker_seen(1));
    app.toggle_list_edge(&h.p.ctx, 1, None);
    assert!(!app.memo_in_tab(1));
    assert!(app.sticker_seen(1));
}

#[test]
fn a_sticker_scrolls_a_long_folder_list_before_release() {
    let mut h = Hand::new();
    for _ in 0..90 {
        h.p.app.catalog.create_folder();
    }
    h.put(FOLDERS, main(), Side::Right);
    h.p.app.open_sticker(1, None);
    h.p.settle(0.3);
    h.button(true);
    h.p.app.studio.drag = Some(StickerDrag {
        shift: false,
        note: 1,
        origin: pos2(300., 300.),
        mode: Mode::Sticker,
        always_restore: false,
        started: h.p.time(),
        saw_down: true,
        carry: None,
    });
    h.point(pos2(1199., 120.), None, 0.5);
    assert!(h.open(FOLDERS));
    let rows = &h.p.app.studio.filing_rows;
    let first = rows.first().unwrap().target;
    let bottom = rows.last().unwrap().area.center_bottom();
    h.point(bottom - vec2(0., 2.), None, 1.5);
    let rows = &h.p.app.studio.filing_rows;
    assert_ne!(rows.first().unwrap().target, first);
    let destination = &rows[2];
    let crate::studio::FileIn::Folder(Some(f)) = destination.target else {
        panic!()
    };
    h.point(destination.area.center(), None, 0.2);
    h.button(false);
    h.p.frame();
    assert_eq!(h.p.app.catalog.assignments.get(&1), Some(&f));
}

#[test]
fn sharing_suspends_and_restores_the_saved_opening_preference() {
    for immediate in [true, false] {
        let mut h = Hand::new();
        h.p.app.desktop.panels.at_once = immediate;
        for p in Panel::ALL {
            h.put(p, main(), Side::Right);
        }
        let saved = h.p.app.snapshot(&std::env::temp_dir());
        h.p.app.restore(&saved);
        h.p.settle(0.3);
        let now = |h: &Hand| {
            h.p.app
                .desktop
                .panels
                .opens_immediately(&h.p.app.edge_screens())
        };
        assert!(!now(&h));
        h.point(pos2(1199., 120.), None, 0.6);
        for p in Panel::ALL {
            assert!(h.shown(tab_id(p)) && !h.open(p));
        }
        h.away(1.);
        h.put(BOOK, main(), Side::Left);
        assert!(!now(&h), "two panels still share the right side");
        h.p.app.set_panel_edge(FOLDERS, None).unwrap();
        assert_eq!(now(&h), immediate);
        h.point(pos2(1199., 120.), None, 0.6);
        assert_eq!(h.open(CAL), immediate);
        assert!(!h.open(BOOK));
    }
}

#[test]
#[ignore = "render the edge settings for visual review"]
fn shared_monitor_picture() {
    let mut h = Hand::with(vec![main()]);
    h.p.app.desktop.panels.at_once = true;
    for panel in Panel::ALL {
        h.put(panel, main(), Side::Right);
    }
    for (screens, name, width, page) in [
        (
            vec![main()],
            "edge-settings-shared",
            960.,
            crate::settings::EDGE,
        ),
        (
            vec![main(), second()],
            "edge-settings-pair",
            480.,
            crate::settings::EDGE,
        ),
        #[cfg(feature = "catalog-revamp")]
        (
            vec![main()],
            "list-settings-packed",
            960.,
            crate::settings::LISTS,
        ),
        (
            vec![main()],
            "memo-settings-grid",
            896.,
            crate::settings::MEMO,
        ),
        (
            vec![main()],
            "calendar-settings-grid",
            896.,
            crate::settings::CALENDAR,
        ),
        (
            vec![main()],
            "general-settings-grid",
            896.,
            crate::settings::GENERAL,
        ),
    ] {
        h.screens(screens);
        let height = if width < 500. {
            1100.
        } else if page == crate::settings::MEMO {
            820.
        } else {
            650.
        };
        let mut camera = crate::picture::Camera::new(vec2(width, height));
        for _ in 0..3 {
            camera.frame(Vec::new(), |ctx| {
                h.p.app.theme(ctx);
                egui::CentralPanel::default().show(ctx, |ui| h.p.app.settings_page(ui, page));
            });
        }
        camera.save("", name);
    }
}

#[test]
fn the_monitor_moves_all_three_with_one_click() {
    let mut h = Hand::new();
    h.p.app.desktop.panels.at_once = true;
    h.p.app.main_open = true;
    h.p.app.settings = true;
    h.p.app.desktop.settings_tab = crate::settings::EDGE;
    h.p.settle(0.3);
    let page = crate::ui::main_viewport();
    h.p.press(page, "모니터 1 왼쪽 모두 배치");
    for p in Panel::ALL {
        assert_eq!(h.edge(p), Some(("A".into(), Side::Left)));
    }
    h.p.press(page, "모니터 2 오른쪽 모두 배치");
    for p in Panel::ALL {
        assert_eq!(h.edge(p), Some(("B".into(), Side::Right)));
    }
    h.p.press(page, "모니터 2 오른쪽 모두 해제");
    assert!(!h.p.app.desktop.panels.any());
    assert!(h.p.app.desktop.panels.at_once);
    assert_eq!(h.p.trouble(), Vec::<String>::new());
}

#[test]
fn old_monitor_names_also_share_the_same_side() {
    let mut h = Hand::new();
    h.p.app.desktop.panels.at_once = true;
    h.put(CAL, main(), Side::Left);
    let why = |h: &mut Hand, panel, side| {
        let put = h.p.app.set_panel_edge(panel, Some((&main(), side)));
        put.unwrap_err()
    };
    assert_eq!(
        why(&mut h, BOOK, Side::Top),
        "왼쪽과 오른쪽에만 숨길 수 있어요"
    );
    assert!(!h.p.app.panel_hides(BOOK));
    h.put(BOOK, main(), Side::Right);
    // What a file says does not matter.
    let same = r#"{"at_once":true,"calendar":{"monitor":"A","side":"Left"},
        "notebook":{"monitor":"A","side":"Left"}}"#;
    let panels: Panels = serde_json::from_str(same).unwrap();
    // One monitor by its old and by its new name.
    let mut old = main();
    old.name = "OLD".into();
    let mut alias: Panels = panels.clone();
    alias.calendar_at("OLD");
    for panels in [panels.clone(), panels.normalized(), alias] {
        let mut screens = vec![old.clone()];
        panels.mark(&mut screens);
        assert_eq!(
            screens[0].panel[Side::Left as usize],
            vec![(CAL, false), (BOOK, false)]
        );
        assert!(!panels.opens_immediately(&screens));
    }
}

#[test]
fn a_missing_monitor_and_its_return() {
    let mut h = Hand::new();
    h.put(CAL, second(), Side::Left);
    h.put(BOOK, second(), Side::Right);
    h.screens(vec![main()]);
    assert_eq!(h.edge(CAL), Some(("A".into(), Side::Left)));
    assert_eq!(h.edge(BOOK), Some(("A".into(), Side::Right)));
    h.hover(CAL, 0.5);
    assert!(h.open(CAL));
    h.away(1.5);
    h.screens(vec![main(), second()]);
    assert_eq!(h.edge(CAL), Some(("B".into(), Side::Left)));
    assert_eq!(h.edge(BOOK), Some(("B".into(), Side::Right)));
    // Two panels borrow the same side until the other monitor returns.
    h.p.app.desktop.panels.at_once = true;
    h.put(BOOK, main(), Side::Left);
    h.screens(vec![main()]);
    assert_eq!(h.edge(BOOK), Some(("A".into(), Side::Left)));
    assert_eq!(h.edge(CAL), Some(("A".into(), Side::Left)));
    assert!(!h
        .p
        .app
        .desktop
        .panels
        .opens_immediately(&h.p.app.edge_screens()));
    // No edge is long enough: windows, until there is one again.
    let mut flat = main();
    flat.work.max.y = 100.;
    h.screens(vec![flat]);
    assert!(h.open(CAL) && h.open(BOOK));
    assert!(h.edge(CAL).is_none());
    h.away(3.);
    assert!(h.open(CAL) && h.open(BOOK));
    h.screens(vec![main(), second()]);
    assert!(!h.open(CAL) && !h.open(BOOK));
    assert_eq!(h.edge(CAL), Some(("B".into(), Side::Left)));
    assert_eq!(h.p.trouble(), Vec::<String>::new());
}

#[test]
fn no_memo_gets_to_the_edge_of_a_panel() {
    let mut h = Hand::with(vec![main()]);
    h.p.app.desktop.edge.enabled = true;
    h.p.app.desktop.edge.hide_folded = true;
    let lane = |h: &Hand, id: usize| h.p.app.studio.windows[&id].dock.clone().map(|d| d.side);
    // Two in tabs at the left, one at the top.
    for (id, side) in [(0, Side::Left), (1, Side::Left), (2, Side::Top)] {
        let mut w = Window::new(Mode::Sticker);
        w.last_pos = Some(pos2(140., 220.));
        h.p.app.studio.windows.insert(id, w);
        commit(&mut h.p.app.studio.windows, id, &main().key(side), 9);
    }
    h.p.settle(0.2);
    assert_eq!(lane(&h, 0), Some(Side::Left));
    // Taken by the calendar they go where they go when it is switched off.
    h.put(CAL, main(), Side::Left);
    h.p.settle(0.2);
    for id in [0, 1] {
        let side = lane(&h, id);
        assert!(side.is_some() && side != Some(Side::Left), "{side:?}");
    }
    let mut screens = h.p.app.edge_screens();
    assert!(!h.p.app.memos_may_hide(&screens[0], Side::Left));
    assert!(h.p.app.memos_may_hide(&screens[0], Side::Top));
    // Whatever looks for an edge.
    let (at, rect) = (
        pos2(2., 400.),
        Rect::from_min_size(pos2(2., 300.), Vec2::splat(200.)),
    );
    assert_eq!(target(&screens, at, 100), None);
    assert_ne!(screens[0].nearest(at), Some(Side::Left));
    assert_ne!(screens[0].nearest_to(rect), Some(Side::Left));
    screens[0].off = [false; 4];
    assert!(!screens[0].takes(Side::Left), "whatever the switches say");
    // 가장자리로 숨기기, and a folded one beside it.
    let mut w = Window::new(Mode::Sticker);
    w.last_pos = Some(pos2(4., 300.));
    let ctx = h.p.ctx.clone();
    h.p.app.desktop.arrange_monitor = Some(0);
    h.p.app.dock_on_arrange_monitor(&mut w, &ctx);
    assert_ne!(w.dock.as_ref().unwrap().side, Side::Left);
    let mut w = Window::new(Mode::Swatch);
    (w.last_pos, w.hwnd) = (Some(pos2(4., 300.)), Some(5));
    h.p.app.studio.windows.insert(3, w);
    let mut state = std::mem::take(&mut h.p.app.studio.edge);
    for t in [100., 105., 110.] {
        h.p.app.studio.windows.get_mut(&3).unwrap().hwnd = Some(5);
        let sample = Pointer {
            pos: AWAY,
            down: false,
            hit: None,
            front: Some(99),
        };
        h.p.app.hide_unused(&ctx, &mut state, t, &sample);
    }
    let side = lane(&h, 3);
    assert!(side.is_some() && side != Some(Side::Left), "{side:?}");
}

/// The edge is only borrowed while the panel's own monitor is missing.
#[test]
fn memos_go_back_to_an_edge_that_was_only_borrowed() {
    let mut h = Hand::new();
    h.p.app.desktop.edge.enabled = true;
    let mut w = Window::new(Mode::Sticker);
    w.last_pos = Some(pos2(140., 220.));
    h.p.app.studio.windows.insert(0, w);
    commit(&mut h.p.app.studio.windows, 0, &main().key(Side::Left), 0);
    h.put(CAL, second(), Side::Left);
    let side = |h: &Hand| h.p.app.studio.windows[&0].dock.as_ref().unwrap().side;
    assert_eq!(side(&h), Side::Left);
    h.screens(vec![main()]);
    assert_eq!(h.edge(CAL), Some(("A".into(), Side::Left)));
    assert_ne!(side(&h), Side::Left);
    h.screens(vec![main(), second()]);
    assert_eq!(side(&h), Side::Left);
}

#[test]
fn older_and_damaged_data() {
    let read = |json: &str| {
        let rec: SettingsRec = serde_json::from_str(json).unwrap();
        rec.edge_panels.normalized()
    };
    assert_eq!(read("{}"), Panels::default());
    let odd = read(
        r#"{"edge_panels":{"calendar":{"monitor":"A","side":"Top"},"notebook":{"monitor":7},
        "show_after":-4,"hide_after":1e300,"full":"yes","at_once":true,"later":[1]}}"#,
    );
    let mut usual = Panels::default();
    (usual.at_once, usual.show_after) = (true, 0.);
    assert_eq!(odd, usual, "what can be read is");
    let bent = read(
        r#"{"edge_panels":{"calendar":{"monitor":"A","side":"Right","along":"x","above":1e300,
        "size":[-3,1e300],"open":7}}}"#,
    );
    assert!(bent.any());

    // What was open or standing at the edge starts hidden, and there is a way
    // to it.
    let mut h = Hand::new();
    h.p.app.desktop.panels = bent;
    let mut saved = h.p.app.snapshot(&std::env::temp_dir());
    (saved.settings.cal_state, saved.settings.cal_standing) = (1, true);
    h.p.app.restore(&saved);
    h.p.settle(0.5);
    assert_eq!(h.p.app.cal.state, DockState::Hidden);
    assert!(!h.p.app.cal.stands());
    h.hover(CAL, 0.5);
    assert!(h.open(CAL));
    // That it is out is not kept, its place is.
    let again = h.p.app.snapshot(&std::env::temp_dir());
    assert_eq!(again.settings.cal_state, 0);
    assert!(again.settings.edge_panels == h.p.app.desktop.panels);
    // A monitor nobody knows.
    h.p.app.desktop.panels.calendar_at("gone");
    h.p.app.cal.state = DockState::Hidden;
    h.away(3.);
    assert_eq!(h.edge(CAL), Some(("A".into(), Side::Right)));
}

#[test]
fn as_high_as_the_screen_if_one_likes() {
    let mut h = Hand::new();
    h.p.app.desktop.panels.full = true;
    h.put(BOOK, main(), Side::Left);
    h.hover(BOOK, 0.5);
    let (at, size) = h.p.app.studio.edge.panels.put_at(BOOK).unwrap();
    assert_eq!((at.y, size.y), (0., 800.));
    assert_eq!(size.x, BOOK.sizes().0.x);
    // Pulled wider, its own height is still known.
    h.p.resize(BOOK.viewport(), vec2(450., size.y));
    h.point(at + vec2(50., 50.), Some(BOOK.viewport()), 0.2);
    h.p.app.desktop.panels.full = false;
    h.p.settle(0.2);
    let (_, size) = h.p.app.studio.edge.panels.put_at(BOOK).unwrap();
    assert_eq!(size.x, 450.);
    assert_eq!(size.y, BOOK.sizes().0.y);
}

/// From a list in the notebook, which stays as long as well.
#[test]
fn a_row_carried_to_its_edge_brings_the_calendar_out() {
    let mut h = Hand::new();
    h.p.app.put_in_project_dock(0, true);
    h.p.settle(0.2);
    h.put(BOOK, main(), Side::Left);
    h.put(CAL, main(), Side::Right);
    h.p.give_keys(None);
    h.hover(BOOK, 0.5);
    let notes = h.p.app.data.notes.iter().enumerate();
    let mut open = notes.filter(|(_, n)| n.project == Some(0) && !n.done);
    let (note, n) = open.next().unwrap();
    let title = n.title.clone();
    let window = BOOK.viewport();
    let row = h.p.find(window, &title).unwrap();
    h.p.point(window, row);
    h.button(true);
    h.p.button(window, row, true);
    h.p.point(window, pos2(1190., 400.));
    h.point(pos2(1195., 400.), None, 0.6);
    assert!(h.open(CAL) && h.open(BOOK));
    let (_, cells) = &h.p.app.cal_cells[&calendar()];
    let (cell, day) = cells[13];
    h.point(cell.center(), Some(calendar()), 0.1);
    h.button(false);
    h.p.frame();
    assert!(
        h.p.app.pending_date_drop == Some((note, day))
            || h.p.app.data.notes[note].date == Some(day)
    );
    h.p.app.pending_date_drop = None;
    h.p.frame();
    h.away(1.5);
    assert!(!h.open(CAL) && !h.open(BOOK));
}

/// A window is told where it is once, also where there is hardly room for it.
#[test]
fn a_small_monitor_holds_it_too() {
    let mut small = main();
    small.work.max = pos2(420., 390.);
    let mut h = Hand::with(vec![small]);
    for (panel, side) in [(CAL, Side::Left), (BOOK, Side::Right)] {
        let s = h.p.app.edge_screens().remove(0);
        h.put(panel, s.clone(), side);
        h.hover(panel, 0.5);
        let (at, size) = h.p.app.studio.edge.panels.put_at(panel).unwrap();
        assert!(s.work.contains_rect(Rect::from_min_size(at, size)));
        h.wait(5.);
        let title =
            h.p.windows()
                .iter()
                .find(|w| w.0 == panel.viewport())
                .unwrap()
                .1
                .clone();
        let asked = h.p.asked();
        let put = asked
            .iter()
            .filter(|a| a.contains(&title) && a.contains(": put"));
        assert_eq!(put.count(), 1, "{asked:?}");
        h.point(pos2(200., 380.), None, 1.5);
        assert!(!h.open(panel));
    }
}

/// From the settings page to the hidden windows and back.
#[test]
fn the_edges_are_chosen_in_the_picture_of_the_settings() {
    let mut h = Hand::new();
    h.p.app.main_open = true;
    h.p.app.settings = true;
    h.p.app.desktop.settings_tab = crate::settings::EDGE;
    h.p.settle(0.3);
    let page = crate::ui::main_viewport();
    let at = |id: &str, side| Some((id.to_owned(), side));

    assert!(h.p.find(page, "모니터 1 위쪽 캘린더").is_none());
    h.p.press(page, "모니터 1 왼쪽 캘린더");
    assert_eq!(h.edge(CAL), at("A", Side::Left));
    assert!(
        !h.p.app.desktop.edge.enabled,
        "the memos have their own switch"
    );
    h.p.press(page, "모니터 1 왼쪽 수첩");
    assert_eq!(h.edge(BOOK), at("A", Side::Left), "share with the calendar");
    h.p.press(page, "모니터 2 오른쪽 수첩");
    assert_eq!(h.edge(BOOK), at("B", Side::Right));
    h.p.press(page, "모니터 1 오른쪽 수첩");
    assert_eq!(h.edge(BOOK), at("A", Side::Right), "it moves there");

    // The memos: not where a panel is.
    h.p.press(page, "모니터 1 왼쪽");
    assert!(!h.p.app.desktop.edge.enabled);
    h.p.press(page, "모니터 1 위쪽");
    assert!(h.p.app.desktop.edge.enabled && h.p.app.desktop.edge_off.is_empty());
    h.p.press(page, "모니터 1 위쪽");
    assert!(!h
        .p
        .app
        .memos_may_hide(&h.p.app.edge_screens()[0], Side::Top));

    // It can be tried at once, also where the main window reaches the edge.
    let edge = pos2(0., h.tab(CAL).center().y);
    h.p.send(page, vec![Event::PointerMoved(pos2(1., edge.y))]);
    h.point(edge, Some(page), 0.3);
    assert!(h.shown(tab_id(CAL)));
    h.point(h.tab(CAL).center(), Some(tab_id(CAL)), 0.5);
    assert!(h.open(CAL));
    h.away(2.);
    assert!(!h.open(CAL));

    // Pressed again it is let go: closed, as it was before.
    h.p.press(page, "모니터 1 왼쪽 캘린더");
    assert!(!h.p.app.panel_hides(CAL) && !h.open(CAL));
    // One that is open hides at once, and is a window again then.
    h.p.app.show_calendar();
    h.p.settle(0.2);
    h.p.press(page, "모니터 2 왼쪽 캘린더");
    assert!(h.edge(CAL) == at("B", Side::Left) && !h.open(CAL));
    h.p.press(page, "모니터 2 왼쪽 캘린더");
    assert!(!h.p.app.panel_hides(CAL) && h.open(CAL));
    assert_eq!(h.p.trouble(), Vec::<String>::new());
}

/// Its page of the settings is two steps away from a panel, with its places.
#[test]
fn the_settings_of_the_edges_open_from_a_panel() {
    let mut h = Hand::new();
    h.put(BOOK, main(), Side::Left);
    h.hover(BOOK, 0.5);
    h.press(BOOK, "표시할 프로젝트 고르기");
    let menu = h.p.windows().iter().find(|w| w.1 == "메모 메뉴").unwrap().0;
    h.p.press(menu, "화면 끝 숨기기 설정");
    h.p.settle(0.2);
    let title = "화면 끝 숨기기 설정";
    let page = h.p.windows().iter().find(|w| w.1 == title).unwrap().0;
    // The windows of a test have no owner: it is told.
    let of = crate::ui::dialog_of(told_window(BOOK.viewport()));
    h.p.ctx.data_mut(|d| d.insert_temp(of, u64::MAX));
    h.p.give_keys(Some(page));
    h.away(2.);
    assert!(h.open(BOOK), "it is about this window");
    h.p.press(page, "모니터 1 오른쪽 수첩");
    assert_eq!(h.edge(BOOK), Some(("A".into(), Side::Right)));
    // What is chosen can be tried while the page is still open: it belongs to
    // the window that was, not to the new one.
    h.p.ctx.data_mut(|d| d.remove::<u64>(of));
    h.p.give_keys(None);
    h.away(1.);
    h.hover(BOOK, 0.5);
    assert!(h.open(BOOK));
    h.away(2.);
    assert!(!h.open(BOOK) && h.shown(page));
    assert_eq!(h.p.trouble(), Vec::<String>::new());
}

fn flat() -> Screen {
    let mut s = main();
    s.work.max.y = 100.;
    s
}

/// While there is no edge for it, it is an ordinary window with all that can
/// be done to one.
#[test]
fn what_is_done_to_it_while_it_has_no_edge() {
    let mut h = Hand::new();
    h.put(CAL, main(), Side::Left);
    h.put(BOOK, main(), Side::Right);
    h.screens(vec![flat()]);
    assert!(h.open(CAL) && h.open(BOOK));
    // The box it folds to goes with the return of the edge.
    let small = h.p.find(CAL.viewport(), "작은 캘린더 상자로 접기").unwrap();
    h.p.click(CAL.viewport(), small);
    assert_eq!(h.p.app.cal.state, DockState::Box);
    h.screens(vec![main()]);
    assert_eq!(h.p.app.cal.state, DockState::Hidden);
    h.hover(CAL, 0.5);
    assert!(h.open(CAL));
    h.away(2.);
    // Stood on the desktop it stays there, and has no edge any more.
    h.screens(vec![flat()]);
    h.p.app.cal.stand_soon();
    h.p.app.project_dock.prefs.pinned = true;
    h.p.settle(0.2);
    h.screens(vec![main()]);
    for panel in [CAL, BOOK] {
        assert!(h.open(panel) && !h.p.app.panel_hides(panel), "{panel:?}");
    }
    assert!(h.p.app.cal.stands() && h.p.app.project_dock.prefs.pinned);
}

/// The keyboard goes back to the window used last, not to the one of hours
/// ago.
#[test]
fn the_keyboard_goes_back_to_the_window_used_last() {
    let mut h = Hand::new();
    h.put(CAL, main(), Side::Left);
    h.hover(CAL, 0.5);
    h.press(CAL, "열어 두기");
    let back = |h: &Hand| h.p.app.studio.edge.panels.back(CAL);
    let front = |h: &mut Hand, to: isize| {
        TOLD.with_borrow_mut(|t| t.as_mut().unwrap().pointer.front = Some(to));
        h.p.frame();
    };
    assert_eq!(back(&h), Some(99));
    front(&mut h, 98);
    front(&mut h, told_window(CAL.viewport()));
    assert_eq!(back(&h), Some(98));
    // Not its tab.
    front(&mut h, told_window(tab_id(CAL)));
    front(&mut h, told_window(CAL.viewport()));
    assert_eq!(back(&h), Some(98));
}

/// Tabs of memos do not come up over a panel that reaches their edge.
#[test]
fn no_tab_of_a_memo_covers_a_panel() {
    let mut h = Hand::new();
    h.p.app.desktop.edge.enabled = true;
    h.p.app.desktop.panels.full = true;
    let mut w = Window::new(Mode::Sticker);
    w.last_pos = Some(pos2(140., 220.));
    h.p.app.studio.windows.insert(0, w);
    commit(&mut h.p.app.studio.windows, 0, &main().key(Side::Top), 0);
    h.put(CAL, main(), Side::Left);
    let top = pos2(400., 0.);
    h.point(top, None, 0.3);
    let strip = |h: &Hand| h.p.app.studio.edge.lane.is_some();
    assert!(strip(&h));
    h.away(1.);
    h.hover(CAL, 0.5);
    h.point(pos2(400., 300.), Some(calendar()), 0.3);
    h.point(top, Some(calendar()), 0.5);
    assert!(h.open(CAL) && !strip(&h));
}

/// A hand that shakes does not tear the window off its edge.
#[test]
fn its_bar_has_to_be_dragged_a_little_way() {
    let mut h = Hand::new();
    h.put(CAL, main(), Side::Left);
    h.hover(CAL, 0.5);
    let drag = |h: &mut Hand, by: f32| {
        // The windows of a test have no place: they count from 0.
        let from = pos2(300., 12.);
        let at = from;
        h.point(at, Some(calendar()), 0.1);
        h.p.point(calendar(), from);
        h.button(true);
        h.p.button(calendar(), from, true);
        h.p.point(calendar(), from + vec2(by, 0.));
        assert_eq!(h.p.app.studio.edge.panels.held(), Some(at));
        h.point(at + vec2(by, 0.), Some(calendar()), 0.1);
        h.button(false);
        h.p.button(calendar(), from + vec2(by, 0.), false);
        h.p.give_keys(None);
        h.p.settle(0.1);
    };
    drag(&mut h, 9.);
    assert!(h.p.app.panel_hides(CAL) && h.open(CAL));
    h.away(2.);
    assert!(!h.open(CAL), "nor does it hold it open");
    h.hover(CAL, 0.5);
    drag(&mut h, 60.);
    assert!(!h.p.app.panel_hides(CAL) && h.open(CAL));
}

/// A new memo that is still empty waits in the hidden notebook.
#[test]
fn an_empty_new_memo_waits_in_the_hidden_notebook() {
    let mut h = Hand::new();
    h.p.app.put_in_project_dock(0, true);
    h.put(BOOK, main(), Side::Left);
    h.hover(BOOK, 0.5);
    let n = h.p.app.data.notes.len();
    h.p.app
        .new_dock_memo(crate::catalog::ProjectBranch::Project(0));
    let id = n;
    h.p.settle(0.3);
    h.p.give_keys(None);
    h.away(3.);
    assert!(!h.open(BOOK));
    assert!(!h.p.app.data.notes[id].purged);
    h.hover(BOOK, 0.5);
    assert!(h.p.app.project_dock.holds(id));
}

/// Slid along the edge it has only borrowed, it still goes home.
#[test]
fn a_guest_slid_along_its_edge_goes_home() {
    let mut h = Hand::new();
    h.put(CAL, second(), Side::Left);
    h.screens(vec![main()]);
    let tab = h.tab(CAL).center();
    h.p.app.desktop.panels.show_after = 1.;
    h.hover(CAL, 0.1);
    h.button(true);
    let [press, _] = crate::picture::Camera::click(pos2(12., 50.));
    h.p.send(tab_id(CAL), press);
    h.point(tab, Some(tab_id(CAL)), 0.05);
    h.point(pos2(3., 600.), Some(tab_id(CAL)), 0.2);
    h.button(false);
    h.point(pos2(3., 600.), None, 0.1);
    assert!((h.tab(CAL).center().y - 600.).abs() < 2.);
    h.screens(vec![main(), second()]);
    assert_eq!(h.edge(CAL), Some(("B".into(), Side::Left)));
}

/// A question holds it, and lets it go once it is answered.
#[test]
fn it_waits_for_the_answer_to_its_question() {
    let mut h = Hand::new();
    h.put(CAL, main(), Side::Left);
    h.p.give_keys(None);
    h.hover(CAL, 0.5);
    h.p.app.pending_date_drop = Some((0, h.p.app.day));
    h.away(20.);
    assert!(h.open(CAL));
    let all = h.p.windows();
    let ask = all.iter().find(|w| w.1 == "일정으로 추가").unwrap().0;
    h.p.press(ask, "취소");
    h.p.give_keys(None);
    h.wait(3.);
    assert!(h.p.app.pending_date_drop.is_none() && !h.open(CAL));
}

/// Pulled by its free borders, the window is where the user has it: at both
/// sides, also where it did not begin beside its tab.
#[test]
fn a_window_that_is_pulled_stays_under_the_hand() {
    let mut h = Hand::new();
    for (side, scale) in [(Side::Left, 1.), (Side::Right, 1.5)] {
        for along in [0., 0.5, 1.] {
            h.p.app.desktop.panels = Panels::default();
            let mut screen = main();
            screen.scale = scale;
            TOLD.with_borrow_mut(|t| t.as_mut().unwrap().screens = vec![screen.clone()]);
            h.put(CAL, screen.clone(), side);
            let mut place = h.p.app.desktop.panels.place_along(CAL, along);
            let beside = h.p.app.beside_tab(CAL, &place, 1.).unwrap();
            let (at, size) = beside.window(CAL, &place);
            // The lower border up, the upper one down, the free one inwards.
            for (top, less) in [(0., 90.), (60., 60.), (0., 0.)] {
                let size = size - vec2(30., less / scale);
                let top = at.y + top;
                beside.pulled(CAL, &mut place, size, Some(top));
                let (now, known) = beside.window(CAL, &place);
                assert_eq!((now.y, known), (top, size), "{side:?} {along}");
                let (tab, right) = (h.tab(CAL), now.x + (known.x * scale).round());
                let gap = match side {
                    Side::Left => now.x - tab.right(),
                    _ => tab.left() - right,
                };
                assert_eq!(gap, 0., "{side:?} {along}");
            }
        }
    }
}
