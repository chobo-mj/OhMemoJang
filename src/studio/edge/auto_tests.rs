//! 자동 숨기기 and 접은 메모도 숨기기, without windows: where the pointer and
//! the keyboard are is told, not asked.
use super::*;
use crate::studio::{Menu, MenuKind};
use egui::{pos2, vec2};

const TABS: isize = 17;
const ELSEWHERE: Option<isize> = Some(99);

/// Memos with tabs on top of a monitor of 1200 x 800, and their runtime.
struct Desk {
    app: App,
    state: Runtime,
    now: f64,
    ctx: egui::Context,
}

fn screen() -> Screen {
    Screen::sample(Rect::from_min_size(Pos2::ZERO, vec2(1200., 800.)), 1.)
}
fn hwnd(id: usize) -> Option<isize> {
    Some(1000 + id as isize)
}

impl Desk {
    /// Memo `k` is shown as `modes[k]`; with `tabs` each has one.
    fn new(modes: &[Mode], tabs: bool) -> Self {
        let mut app = App::sample(chrono::Local::now().date_naive());
        app.desktop.edge.enabled = true;
        app.extra.tutorial = 0;
        app.studio.windows.clear();
        for (id, &mode) in modes.iter().enumerate() {
            let mut w = Window::new(mode);
            w.sticker_preferred = true;
            w.last_pos = Some(pos2(140., 220.));
            w.center = false;
            w.focus = false;
            let n = &mut app.data.notes[id];
            (n.topmost, n.locked, n.deleted) = (false, false, false);
            app.studio.windows.insert(id, w);
            if tabs {
                commit(&mut app.studio.windows, id, &screen().key(Side::Top), id);
            }
        }
        let state = Runtime {
            screens: vec![screen()],
            last_layout: Some(app.desktop.edge),
            ..Default::default()
        };
        let mut desk = Self {
            app,
            state,
            now: 1.,
            ctx: Default::default(),
        };
        desk.draw();
        desk
    }
    fn w(&mut self, id: usize) -> &mut Window {
        self.app.studio.windows.get_mut(&id).unwrap()
    }
    fn shown(&self, id: usize) -> bool {
        let w = &self.app.studio.windows[&id];
        w.open && (w.dock.is_none() || w.stay.out || self.state.revealed(id))
    }
    fn dock(&self, id: usize) -> Option<&Dock> {
        self.app.studio.windows[&id].dock.as_ref()
    }
    /// What building the windows does to those shown and hidden.
    fn draw(&mut self) {
        let ids: Vec<_> = self.app.studio.windows.keys().copied().collect();
        for id in ids {
            let shown = self.shown(id);
            let w = self.w(id);
            if shown {
                w.hwnd = hwnd(id);
                w.applied = Some((w.mode, false));
                w.last_pos = w.place.take().or(w.last_pos);
                w.focus = false;
            } else {
                w.end_preview();
                w.hwnd = None;
                w.applied = None;
                w.focus = false;
            }
        }
    }
    /// A frame a little later. `hit`: the window under the pointer.
    fn frame(
        &mut self,
        after: f64,
        at: (f32, f32),
        hit: Option<isize>,
        front: Option<isize>,
        down: bool,
    ) {
        self.now += after;
        let cfg = self.app.desktop.edge;
        let mut state = std::mem::take(&mut self.state);
        for (&i, w) in &mut self.app.studio.windows {
            if w.dock.is_some() && cfg.auto() && w.open {
                let topmost = self.app.data.notes[i].topmost;
                w.follow_member(cfg, &state, i, topmost, false);
            }
        }
        state.strip_hwnd = Some(TABS);
        let ctx = self.ctx.clone();
        let sample = Pointer {
            pos: pos2(at.0, at.1),
            down,
            hit,
            front,
        };
        let now = self.now;
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            self.app.edge_input(ctx, &mut state, now, sample, |_| false);
        });
        self.state = state;
        self.draw();
    }
    /// The pointer rests somewhere, another program having the keyboard.
    fn rest(&mut self, seconds: f64, at: (f32, f32), hit: Option<isize>) {
        for _ in 0..(seconds / 0.05).round() as usize {
            self.frame(0.05, at, hit, ELSEWHERE, false);
        }
    }
    fn away(&mut self, seconds: f64) {
        self.rest(seconds, (600., 700.), None);
    }
    /// Shows memo `id` by its tab, one of `n`.
    fn hover(&mut self, id: usize, n: usize) {
        let layout = Layout::new(&screen(), Side::Top, self.app.desktop.edge, n, 1.).unwrap();
        let p = layout.slot(id).center();
        self.frame(0.05, (p.x, 0.), None, ELSEWHERE, false);
        self.rest(0.4, (p.x, p.y), Some(TABS));
        assert!(self.state.revealed(id), "tab {id} shows its memo");
    }
    /// Drags the shown memo `id` by its header, away from all edges.
    fn drag_to(&mut self, id: usize, to: Pos2) {
        self.frame(0.05, (150., 40.), hwnd(id), hwnd(id), true);
        let drag = StickerDrag {
            note: id,
            mode: self.w(id).mode,
            shift: false,
            origin: self.w(id).last_pos.unwrap(),
            always_restore: false,
            started: self.now,
            saw_down: true,
            carry: None,
        };
        // Far from every monitor this test may run on.
        assert!(!self.app.drop_at_edge(&drag, pos2(-90000., -90000.)));
        self.w(id).last_pos = Some(to);
        self.frame(0.05, (to.x + 9., to.y + 9.), hwnd(id), hwnd(id), false);
    }
}

#[test]
fn it_is_on_for_everyone_and_folded_memos_are_left_alone_at_first() {
    let old: Settings = serde_json::from_str(r#"{"enabled":true,"drop_px":50}"#).unwrap();
    assert!(old.auto() && !old.folded());
    let mut cfg = Settings::default();
    assert!(
        cfg.auto_hide && !cfg.auto(),
        "nothing hides before it is on"
    );
    (cfg.enabled, cfg.hide_folded, cfg.auto_hide) = (true, true, false);
    assert!(!cfg.folded(), "only together with 자동 숨기기");
}

#[test]
fn a_memo_dragged_out_of_its_tab_goes_back_and_opens_there_again() {
    let mut desk = Desk::new(&[Mode::Sticker, Mode::Sticker], true);
    desk.hover(0, 2);
    desk.drag_to(0, pos2(600., 300.));
    assert!(desk.shown(0) && desk.dock(0).is_some());
    // The keyboard is still in it: read or written for as long as one likes.
    for _ in 0..100 {
        desk.frame(1., (20., 700.), None, hwnd(0), false);
    }
    assert!(desk.shown(0));
    // The pointer alone keeps it, too.
    desk.rest(5., (650., 350.), hwnd(0));
    assert!(desk.shown(0));
    // A moment outside is not leaving.
    desk.away(0.6);
    desk.rest(0.1, (650., 350.), hwnd(0));
    desk.away(0.6);
    assert!(desk.shown(0));
    desk.away(0.4);
    assert!(!desk.shown(0));
    let lane = screen().key(Side::Top);
    assert_eq!(group(&desk.app.studio.windows, &lane, None), [0, 1]);
    // It opens where it was, at its size.
    desk.w(0).sticker_size = vec2(400., 300.);
    desk.hover(0, 2);
    assert_eq!(desk.w(0).last_pos, Some(pos2(600., 300.)));
    assert_eq!(desk.w(0).sticker_size, vec2(400., 300.));
    // Closed for good is closed, where the user left it.
    desk.drag_to(0, pos2(500., 200.));
    desk.w(0).open = false;
    desk.w(0).leave_edge(true);
    assert_eq!(desk.w(0).last_pos, Some(pos2(500., 200.)));
}

#[test]
fn the_way_from_the_tab_to_a_memo_far_away_does_not_hide_it() {
    let mut desk = Desk::new(&[Mode::Sticker; 3], true);
    desk.w(0).dock.as_mut().unwrap().at = Some([700, 420]);
    desk.hover(0, 3);
    // Slowly along the edge, past the other tabs, and down to the memo.
    for x in (110..700).step_by(20) {
        let hit = (x < 370).then_some(TABS);
        desk.frame(0.05, (x as f32, 12.), hit, ELSEWHERE, false);
        assert!(desk.state.revealed(0), "at {x}");
    }
    for y in (12..420).step_by(20) {
        desk.frame(0.05, (700., y as f32), None, ELSEWHERE, false);
        assert!(desk.state.revealed(0), "down at {y}");
    }
    desk.rest(3., (720., 440.), hwnd(0));
    assert!(desk.shown(0));
    // Stopping on the way, or going elsewhere, does.
    desk.away(1.);
    assert!(!desk.shown(0));
    desk.hover(0, 3);
    for y in 0..20 {
        desk.frame(0.05, (40., 30. + 30. * y as f32), None, ELSEWHERE, false);
    }
    desk.rest(1., (40., 700.), None);
    assert!(!desk.shown(0));
}

#[test]
fn nothing_hides_while_something_of_it_is_open_or_a_button_is_held() {
    let mut desk = Desk::new(&[Mode::Sticker], true);
    desk.hover(0, 1);
    desk.drag_to(0, pos2(600., 300.));
    let day = chrono::Local::now().date_naive();
    type Set = fn(&mut App, bool, chrono::NaiveDate);
    let holds: [(&str, Set); 8] = [
        ("menu", |a, on, _| {
            let menu = Menu::new(MenuKind::More, Rect::ZERO);
            a.studio.windows.get_mut(&0).unwrap().menu = on.then_some(menu);
        }),
        ("popup or caret", |a, on, _| {
            a.studio.windows.get_mut(&0).unwrap().edge_busy = on;
        }),
        ("schedule", |a, on, _| {
            if on {
                a.open_schedule(0);
            } else {
                a.desktop.schedule = None;
            }
        }),
        ("date", |a, on, day| {
            let time = chrono::NaiveTime::default();
            a.extra.picker = on.then(|| crate::extras::Picker::new(0, day, time));
        }),
        ("alarm setting", |a, on, _| {
            a.desktop.reminder_target = on.then_some(0);
        }),
        ("password", |a, on, _| {
            let ask = (0, true, crate::desktop::Unlocked::Here);
            a.desktop.lock_target = on.then_some(ask);
        }),
        ("settings", |a, on, _| {
            a.desktop.settings_dialog = on.then_some(2);
        }),
        ("its alarm", |a, on, _| {
            a.desktop.popup = true;
            a.alarms.due.clear();
            a.alarms.due.extend(on.then_some(0));
        }),
    ];
    for (name, set) in holds {
        set(&mut desk.app, true, day);
        desk.away(3.);
        assert!(desk.shown(0), "{name}");
        set(&mut desk.app, false, day);
        // The wait begins anew once that is closed.
        desk.away(0.5);
        assert!(desk.shown(0), "{name} closed");
        desk.rest(0.1, (650., 350.), hwnd(0));
    }
    // A file or a text is on its way from another window.
    for _ in 0..60 {
        desk.frame(0.05, (20., 700.), None, ELSEWHERE, true);
    }
    assert!(desk.shown(0));
    // The alarm of another memo is no reason to stay.
    desk.app.alarms.due.push(3);
    desk.away(1.);
    assert!(!desk.shown(0));
}

#[test]
fn preview_and_edit_delays_are_independent_and_pause_during_input() {
    let mut desk = Desk::new(&[Mode::Sticker, Mode::Sticker], true);
    desk.app.desktop.edge.preview_hide_after = Some(0.3);
    desk.app.desktop.edge.edit_hide_after = Some(2.);
    desk.hover(0, 2);
    desk.frame(0.05, (150., 100.), hwnd(0), hwnd(0), false);
    for _ in 0..55 {
        desk.frame(0.05, (600., 400.), None, hwnd(0), false);
    }
    assert!(desk.shown(0));
    desk.hover(1, 2);
    desk.away(0.15);
    assert!(desk.shown(0) && desk.shown(1));
    desk.away(0.35);
    assert!(desk.shown(0) && !desk.shown(1));
    desk.rest(0.2, (150., 100.), hwnd(0));
    desk.away(1.8);
    assert!(desk.shown(0));
    desk.away(0.4);
    assert!(!desk.shown(0));
}

#[test]
fn a_clicked_preview_stays_with_the_keyboard_and_other_tabs_work_meanwhile() {
    let mut desk = Desk::new(&[Mode::Sticker, Mode::Sticker], true);
    desk.hover(0, 2);
    let place = desk.w(0).last_pos;
    desk.frame(0.05, (150., 100.), hwnd(0), hwnd(0), false);
    assert!(desk.w(0).stay.out);
    assert_eq!(desk.w(0).last_pos, place, "it does not move for that");
    // The pointer leaves; the keyboard is in it. Another tab opens.
    for (x, y, hit) in [(600., 400., None), (190., 0., Some(TABS))] {
        for _ in 0..30 {
            desk.frame(0.05, (x, y), hit, hwnd(0), false);
        }
    }
    assert!(desk.shown(0) && desk.state.revealed(1));
    // Both go, each on its own; it was never dragged: beside its tab again.
    desk.away(1.2);
    assert!(!desk.shown(0) && !desk.shown(1));
    assert_eq!(desk.dock(0).unwrap().at, None);
}

#[test]
fn several_memos_of_one_tab_strip_are_out_at_a_time() {
    let mut desk = Desk::new(&[Mode::Sticker; 3], true);
    for (id, x) in [(0, 500.), (2, 800.)] {
        desk.hover(id, 3);
        desk.drag_to(id, pos2(x, 300.));
    }
    // The second one has been in use; the first left long ago by then.
    desk.rest(2., (850., 350.), hwnd(2));
    assert!(!desk.shown(0) && desk.shown(2));
    // Resting on the tab of one that is out keeps it, where it is.
    let layout = Layout::new(&screen(), Side::Top, desk.app.desktop.edge, 3, 1.).unwrap();
    let tab = layout.slot(2).center();
    desk.rest(0.2, (tab.x, 0.), None);
    desk.rest(3., (tab.x, tab.y), Some(TABS));
    assert!(desk.w(2).stay.out && desk.state.reveal.current.is_none());
    assert_eq!(desk.w(2).last_pos, Some(pos2(800., 300.)));
    desk.away(1.);
    assert!(!desk.shown(2));
}

#[test]
fn a_pinned_memo_stays_until_it_is_unpinned() {
    let mut desk = Desk::new(&[Mode::Swatch, Mode::Sticker], true);
    desk.hover(0, 2);
    let place = desk.w(0).last_pos.unwrap();
    desk.app.data.notes[0].topmost = true;
    // Hidden, and pinned in the main window: it comes out, too.
    desk.app.data.notes[1].topmost = true;
    desk.away(5.);
    for id in [0, 1] {
        assert!(desk.shown(id) && desk.dock(id).is_some());
        assert_eq!(desk.w(id).mode, Mode::Sticker);
    }
    assert_eq!(desk.w(0).last_pos, Some(place));
    // The program starts again: there it is, still pinned, still of its tab.
    let r = desk.w(0).session(0);
    let mut w = Window::from_session(&r);
    w.follow_member(desk.app.desktop.edge, &Runtime::default(), 0, true, false);
    assert!(w.stay.out && !w.focus && w.mode == Mode::Sticker);
    assert_eq!(w.place, Some(place));
    desk.app.data.notes[0].topmost = false;
    desk.away(1.);
    assert!(!desk.shown(0) && desk.shown(1));
}

#[test]
fn a_memo_opened_from_a_list_waits_to_be_seen_and_hides_afterwards() {
    let mut desk = Desk::new(&[Mode::Title, Mode::Sticker], true);
    desk.app.studio.edge.screens = vec![screen()];
    desk.w(0).dock.as_mut().unwrap().at = Some([500, 250]);
    desk.app.open_sticker(0, None);
    let w = desk.w(0);
    assert!(w.focus && w.stay.out && w.mode == Mode::Sticker);
    assert_eq!(w.place, Some(pos2(500., 250.)));
    assert_eq!(w.session(0).mode, 1, "still folded in its tab");
    desk.draw();
    // Windows may keep the keyboard elsewhere: it stays until it is used.
    desk.away(60.);
    assert!(desk.shown(0));
    desk.frame(0.05, (600., 700.), None, hwnd(0), false);
    desk.away(0.5);
    assert!(desk.shown(0));
    desk.away(0.5);
    assert!(!desk.shown(0));
    assert_eq!(desk.w(0).mode, Mode::Title);
    // As a large window it comes back as well, and is a sticker again.
    desk.app.open_editor_on(1, None);
    assert_eq!(desk.w(1).place, Some(pos2(140., 220.)));
    desk.draw();
    desk.frame(0.05, (600., 700.), None, hwnd(1), false);
    desk.away(1.);
    assert!(!desk.shown(1) && desk.dock(1).is_some());
    assert_eq!(desk.w(1).mode, Mode::Sticker);
    // Without 자동 숨기기 it leaves the tab, as ever.
    desk.app.desktop.edge.auto_hide = false;
    desk.app.open_sticker(1, None);
    assert!(desk.dock(1).is_none() && desk.w(1).focus);
}

#[test]
fn the_eye_in_a_list_shows_a_hidden_memo_and_puts_it_back_into_its_tab() {
    let mut desk = Desk::new(&[Mode::Sticker, Mode::Sticker], true);
    desk.app.studio.edge.screens = vec![screen()];
    assert!(!desk.app.sticker_seen(0));
    desk.app.toggle_sticker(0, None);
    desk.draw();
    assert!(desk.app.sticker_seen(0) && desk.shown(0));
    desk.app.toggle_sticker(0, None);
    desk.draw();
    assert!(!desk.shown(0) && desk.dock(0).is_some() && desk.w(0).open);
    // A pinned one would come out again at once.
    desk.app.data.notes[1].topmost = true;
    desk.away(0.1);
    assert!(desk.app.sticker_seen(1));
    desk.app.toggle_sticker(1, None);
    assert!(!desk.w(1).open);
    // Without a tab it is closed, as ever.
    desk.w(0).leave_edge(false);
    desk.app.toggle_sticker(0, None);
    assert!(!desk.w(0).open);
}

#[test]
fn without_it_dragging_takes_a_memo_out_of_its_tab_for_good() {
    let mut desk = Desk::new(&[Mode::Sticker], true);
    desk.app.desktop.edge.auto_hide = false;
    desk.hover(0, 1);
    desk.drag_to(0, pos2(600., 300.));
    assert!(desk.dock(0).is_none());
    desk.away(5.);
    assert!(desk.shown(0));
}

#[test]
fn switching_it_off_leaves_memos_that_are_out_where_they_are() {
    let mut desk = Desk::new(&[Mode::Sticker, Mode::Sticker], true);
    desk.hover(0, 2);
    desk.drag_to(0, pos2(600., 300.));
    desk.app.desktop.edge.auto_hide = false;
    desk.app.update_edges(&egui::Context::default());
    assert!(desk.dock(0).is_none() && desk.w(0).place.is_none());
    assert_eq!(desk.w(0).last_pos, Some(pos2(600., 300.)));
    assert!(desk.dock(1).is_some());
}

#[test]
fn the_menu_takes_a_memo_out_of_its_tab() {
    let mut desk = Desk::new(&[Mode::Sticker], true);
    desk.app.desktop.edge.hide_folded = true;
    desk.hover(0, 1);
    desk.drag_to(0, pos2(600., 300.));
    let mut w = desk.app.studio.windows.remove(&0).unwrap();
    w.fold();
    desk.app.take_out_of_tab(&mut w);
    desk.app.studio.windows.insert(0, w);
    // Unfolded, or it would only hide again.
    assert_eq!(desk.w(0).mode, Mode::Sticker);
    desk.away(5.);
    assert!(desk.dock(0).is_none() && desk.shown(0));
}

#[test]
fn a_member_folded_by_the_user_leaves_its_tab_unless_folded_memos_hide() {
    for hide_folded in [false, true] {
        let mut desk = Desk::new(&[Mode::Sticker, Mode::Sticker], true);
        desk.app.desktop.edge.hide_folded = hide_folded;
        desk.hover(0, 2);
        desk.drag_to(0, pos2(600., 300.));
        desk.w(0).fold();
        desk.rest(3., (610., 310.), hwnd(0));
        assert!(desk.shown(0), "under the pointer it stays");
        assert_eq!(desk.w(0).mode, Mode::Title);
        // A folded one is not written in: the keyboard does not keep it.
        for _ in 0..20 {
            desk.frame(0.05, (600., 700.), None, hwnd(0), false);
        }
        assert_eq!(desk.shown(0), !hide_folded);
        assert_eq!(desk.dock(0).is_some(), hide_folded);
        assert_eq!(desk.w(0).mode, Mode::Title);
        if hide_folded {
            // Into its own tab; there it unfolds, and hides folded again.
            assert_eq!(desk.dock(0).unwrap().side, Side::Top);
            desk.hover(0, 2);
            assert_eq!(desk.w(0).mode, Mode::Sticker);
            desk.away(1.);
            assert!(!desk.shown(0));
            assert_eq!(desk.w(0).mode, Mode::Title);
        }
    }
}

#[test]
fn folded_memos_hide_at_the_nearest_edge_and_come_back_folded() {
    let modes = [
        Mode::Title,
        Mode::Swatch,
        Mode::Title,
        Mode::Title,
        Mode::Sticker,
        Mode::Editor,
    ];
    let mut desk = Desk::new(&modes, false);
    let places = [
        pos2(800., 500.),
        pos2(30., 400.),
        pos2(800., 300.),
        pos2(500., 300.),
        pos2(300., 300.),
        pos2(300., 300.),
    ];
    for (id, &p) in places.iter().enumerate() {
        desk.w(id).last_pos = Some(p);
    }
    desk.app.data.notes[3].topmost = true;
    desk.away(5.);
    assert!((0..6).all(|id| desk.dock(id).is_none()), "off by default");
    desk.app.desktop.edge.hide_folded = true;
    assert!(desk.app.any_foldable());
    desk.away(1.);
    // Beside one another in the order they had on the desktop; the pinned
    // one and those that are not folded stay.
    let on = |desk: &Desk, side| group(&desk.app.studio.windows, &screen().key(side), None);
    assert_eq!(on(&desk, Side::Right), [2, 0]);
    assert_eq!(on(&desk, Side::Left), [1]);
    assert!((3..6).all(|id| desk.dock(id).is_none()));
    assert!(!desk.app.any_foldable());
    // Kept over a restart, and then switched off.
    let r = serde_json::to_vec(&desk.w(1).session(1)).unwrap();
    let r: crate::storage::SessionRec = serde_json::from_slice(&r).unwrap();
    *desk.w(1) = Window::from_session(&r);
    desk.draw();
    desk.app.desktop.edge.hide_folded = false;
    desk.frame(0.05, (600., 700.), None, ELSEWHERE, false);
    for id in 0..3 {
        assert!(desk.dock(id).is_none() && desk.shown(id));
        assert_eq!(desk.w(id).mode, modes[id]);
        assert_eq!(desk.w(id).last_pos, Some(places[id]));
    }
}

#[test]
fn a_folded_memo_put_into_a_tab_by_hand_is_not_let_out_by_the_switch() {
    let mut desk = Desk::new(&[Mode::Swatch], true);
    desk.away(1.);
    assert!(desk.dock(0).is_some());
    desk.app.desktop.edge.hide_folded = true;
    desk.away(1.);
    desk.app.desktop.edge.hide_folded = false;
    desk.away(1.);
    assert!(desk.dock(0).is_some());
}

#[test]
fn hidden_folded_memos_come_back_when_everything_is_switched_off() {
    for which in 0..3 {
        let mut desk = Desk::new(&[Mode::Title], false);
        desk.app.desktop.edge.hide_folded = true;
        desk.away(1.);
        desk.hover_side(0);
        let cfg = &mut desk.app.desktop.edge;
        match which {
            0 => cfg.auto_hide = false,
            1 => cfg.enabled = false,
            _ => {
                let mut off = screen();
                off.off = [true; 4];
                recover_lanes(&mut desk.app.studio.windows, &[off], None);
            }
        }
        desk.app.update_edges(&egui::Context::default());
        assert!(desk.dock(0).is_none(), "{which}");
        assert_eq!(desk.w(0).mode, Mode::Title);
        assert_eq!(desk.w(0).place, Some(pos2(140., 220.)));
    }
}
impl Desk {
    fn hover_side(&mut self, id: usize) {
        assert!(self.dock(id).is_some());
        self.state.reveal.current = Some(id);
        self.w(id).begin_preview();
        self.draw();
    }
}

#[test]
fn folded_memos_stay_where_no_side_is_on_or_locked_or_just_laid_out() {
    let mut desk = Desk::new(&[Mode::Title, Mode::Swatch, Mode::Title], false);
    desk.app.desktop.edge.hide_folded = true;
    desk.app.desktop.edge.edit_hide_after = Some(10.);
    desk.app.data.notes[1].locked = true;
    let now = desk.now;
    desk.w(2).stay.linger(now);
    desk.state.screens[0].off = [true; 4];
    desk.away(2.);
    assert!((0..3).all(|id| desk.dock(id).is_none()));
    desk.state.screens[0].off = [false; 4];
    desk.away(1.);
    assert!(desk.dock(0).is_some());
    assert!(desk.dock(2).is_none(), "arranged a moment ago");
    desk.away(2.);
    assert!(desk.dock(2).is_some() && desk.dock(1).is_none());
}

#[test]
fn a_place_on_a_monitor_that_is_gone_is_not_used() {
    let mut desk = Desk::new(&[Mode::Sticker], true);
    for odd in [[5000, 300], [i32::MIN, i32::MAX], [-4000, -9]] {
        desk.w(0).dock.as_mut().unwrap().at = Some(odd);
        desk.hover(0, 1);
        let at = desk.w(0).last_pos.unwrap();
        let shown = Rect::from_min_size(at, desk.w(0).sticker_size);
        assert!(screen().work.contains_rect(shown), "{odd:?}: {shown:?}");
        desk.away(1.);
        // It is only out of reach, not forgotten.
        assert_eq!(desk.dock(0).unwrap().at, Some(odd));
    }
    // Partly off the monitor: moved in.
    desk.w(0).dock.as_mut().unwrap().at = Some([1100, 700]);
    desk.hover(0, 1);
    assert_eq!(desk.w(0).last_pos, Some(pos2(840., 440.)));
}

#[test]
fn records_of_older_versions_and_of_memos_that_were_out_load() {
    let old: Dock =
        serde_json::from_str(r#"{"monitor":"A","side":"Top","order":0,"restore":[1,2]}"#).unwrap();
    assert!(old.at.is_none() && !old.folded);
    let text = serde_json::to_string(&old).unwrap();
    assert!(
        !text.contains("folded") && !text.contains("\"at\""),
        "{text}"
    );
    let mut desk = Desk::new(&[Mode::Sticker], true);
    desk.hover(0, 1);
    desk.drag_to(0, pos2(600., 300.));
    desk.away(0.1);
    // Ended while it was out: in its tab, and there it knows its place.
    let r = serde_json::to_vec(&desk.w(0).session(0)).unwrap();
    *desk.w(0) = Window::from_session(&serde_json::from_slice(&r).unwrap());
    desk.state.reveal = Reveal::default();
    desk.draw();
    assert!(!desk.shown(0));
    desk.hover(0, 1);
    assert_eq!(desk.w(0).last_pos, Some(pos2(600., 300.)));
}

#[test]
fn dropped_at_another_edge_the_tab_moves_there() {
    let Some(real) = native::screens().into_iter().next() else {
        return;
    };
    let mut desk = Desk::new(&[Mode::Sticker, Mode::Sticker], true);
    desk.hover(0, 2);
    desk.drag_to(0, pos2(600., 300.));
    let drag = StickerDrag {
        note: 0,
        mode: Mode::Sticker,
        shift: false,
        origin: pos2(600., 300.),
        always_restore: false,
        started: 0.,
        saw_down: true,
        carry: None,
    };
    let p = pos2(real.work.left() + 3., real.work.center().y);
    assert!(desk.app.drop_at_edge(&drag, p));
    let d = desk.dock(0).unwrap();
    assert_eq!((d.side, &d.monitor), (Side::Left, &real.id));
    assert_eq!(d.at, None, "it opens beside its new tab");
    assert!(!desk.w(0).stay.out);
    // Moving the tab itself keeps where the memo opens.
    desk.w(1).dock.as_mut().unwrap().at = Some([5, 6]);
    commit(&mut desk.app.studio.windows, 1, &real.key(Side::Left), 0);
    assert_eq!(desk.dock(1).unwrap().at, Some([5, 6]));
}

#[test]
fn a_memo_dropped_on_a_calendar_goes_back_to_its_tab() {
    let mut desk = Desk::new(&[Mode::Sticker], true);
    desk.hover(0, 1);
    let origin = desk.w(0).last_pos.unwrap();
    let day = chrono::Local::now().date_naive();
    let drag = StickerDrag {
        note: 0,
        mode: Mode::Sticker,
        shift: false,
        origin,
        always_restore: true,
        started: 0.,
        saw_down: true,
        carry: None,
    };
    // While it is carried it may look folded; that is no folding.
    desk.w(0).mode = Mode::Title;
    let cfg = desk.app.desktop.edge;
    let state = std::mem::take(&mut desk.state);
    desk.w(0).follow_member(cfg, &state, 0, false, true);
    desk.state = state;
    assert!(desk.dock(0).is_some());
    desk.app.drop_sticker(&drag, Some(day));
    assert_eq!(desk.app.data.notes[0].date, Some(day));
    desk.app.extra.completion_scope = None;
    desk.draw();
    assert_eq!(desk.w(0).last_pos, Some(origin));
    desk.away(1.);
    assert!(!desk.shown(0) && desk.dock(0).unwrap().at.is_none());
}

#[test]
fn closing_deleting_or_completing_a_memo_that_is_out_ends_its_tab() {
    for how in 0..3 {
        let mut desk = Desk::new(&[Mode::Sticker, Mode::Sticker], true);
        desk.hover(0, 2);
        desk.drag_to(0, pos2(600., 300.));
        match how {
            0 => {
                for w in desk.app.studio.windows.values_mut() {
                    w.open = false;
                }
            }
            1 => desk.app.trash_note(0),
            _ => {
                desk.app.prefs.close_completed_sticker = true;
                desk.app.prefs.rearrange_completed_stickers = false;
                desk.app.completed_stickers.push(0);
                desk.app
                    .finish_completed_stickers(&egui::Context::default());
            }
        }
        desk.app.update_edges(&egui::Context::default());
        assert!(!desk.w(0).open && desk.dock(0).is_none(), "{how}");
        assert_eq!(desk.dock(1).is_some(), how != 0);
        assert!(!desk.w(0).stay.out);
    }
}

#[test]
fn arranging_leaves_memos_that_are_out_of_a_tab_alone() {
    let mut desk = Desk::new(&[Mode::Sticker, Mode::Sticker], true);
    desk.w(1).leave_edge(false);
    desk.hover(0, 1);
    desk.drag_to(0, pos2(600., 300.));
    desk.app.arrange = Some(crate::studio::Arrange {
        left_out: 0,
        preserve_sticker_order: false,
        layout: crate::studio::Layout::Right,
        fold: Some(Mode::Title),
        screen: screen(),
    });
    let ctx = egui::Context::default();
    let _ = ctx.run(Default::default(), |ctx| desk.app.apply_arrangement(ctx));
    assert_eq!(desk.w(0).mode, Mode::Sticker);
    assert!(desk.w(0).place.is_none());
    assert_eq!(desk.w(1).mode, Mode::Title);
}

#[test]
fn one_that_is_out_is_drawn_and_one_in_its_tab_is_not() {
    let mut desk = Desk::new(&[Mode::Sticker, Mode::Sticker], true);
    for (id, body) in [(0, "밖에 있는 글"), (1, "숨은 글")] {
        desk.app.data.notes[id].body = body.into();
    }
    desk.w(0).stay = Stay::moved();
    let ctx = egui::Context::default();
    let texts = |app: &mut App| {
        let mut seen = String::new();
        for _ in 0..3 {
            let drawn = crate::ui::tests::windows_drawn(&ctx, |ctx| {
                // The real pointer must not open a tab of this test.
                app.studio.edge.main_blocked = true;
                app.render_note_windows(ctx);
            });
            seen = drawn.into_iter().map(|(_, text)| text).collect();
        }
        seen
    };
    let seen = texts(&mut desk.app);
    assert!(
        seen.contains("밖에 있는 글") && !seen.contains("숨은 글"),
        "{seen}"
    );
    // Folded in its own window with both switches as they are at first: out
    // of the tab, and there as a title.
    desk.w(0).fold();
    let seen = texts(&mut desk.app);
    assert!(!seen.contains("밖에 있는 글"), "{seen}");
    assert!(seen.contains(&desk.app.data.notes[0].title), "{seen}");
    assert!(desk.dock(0).is_none() && desk.dock(1).is_some());
}

#[test]
fn a_pinned_memo_of_a_tab_is_one_of_the_stickers_on_the_desktop() {
    let mut desk = Desk::new(&[Mode::Sticker, Mode::Sticker, Mode::Sticker], true);
    desk.w(2).leave_edge(false);
    desk.app.data.notes[0].topmost = true;
    desk.away(2.);
    // Win+D keeps it in sight like any other, and new windows do not cover
    // it; the one in its tab is not there.
    assert_eq!(desk.app.memo_windows(), [1000, 1002]);
    let seen: Vec<_> = (0..3).map(|id| desk.w(id).on_desktop()).collect();
    assert_eq!(seen, [true, false, true]);
}

#[test]
fn a_folded_and_pinned_memo_is_found_where_it_was_after_a_restart() {
    let mut desk = Desk::new(&[Mode::Sticker], true);
    desk.app.desktop.edge.hide_folded = true;
    desk.hover(0, 1);
    desk.drag_to(0, pos2(600., 300.));
    desk.app.data.notes[0].topmost = true;
    desk.w(0).fold();
    desk.frame(0.05, (600., 700.), None, ELSEWHERE, false);
    // The folded one is dragged elsewhere.
    desk.w(0).last_pos = Some(pos2(900., 50.));
    desk.frame(0.05, (600., 700.), None, ELSEWHERE, false);
    let mut w = Window::from_session(&desk.w(0).session(0));
    let cfg = desk.app.desktop.edge;
    w.follow_member(cfg, &Runtime::default(), 0, true, false);
    assert_eq!(w.mode, Mode::Title);
    assert_eq!(w.place, Some(pos2(900., 50.)));
    // As a sticker it still opens where that was.
    assert_eq!(w.dock.unwrap().at, Some([600, 300]));
}

/// Nothing asks for frames once all is quiet, in tabs and out of them.
#[test]
fn an_idle_program_asks_for_no_frames() {
    let modes = [
        Mode::Sticker,
        Mode::Sticker,
        Mode::Title,
        Mode::Editor,
        Mode::Sticker,
    ];
    let mut desk = Desk::new(&modes, true);
    desk.w(4).leave_edge(false);
    desk.app.desktop.edge.hide_folded = true;
    desk.app.data.notes[1].topmost = true;
    desk.app.studio.edge.screens = vec![screen()];
    desk.app.open_sticker(0, None);
    desk.draw();
    for front in [ELSEWHERE, hwnd(4), hwnd(1), None] {
        for _ in 0..100 {
            desk.frame(0.05, (600., 700.), None, front, false);
        }
        assert!(desk.shown(0) && desk.shown(1) && !desk.shown(2));
        let mut state = std::mem::take(&mut desk.state);
        let sample = Pointer {
            pos: pos2(600., 700.),
            down: false,
            hit: None,
            front,
        };
        let ctx = desk.ctx.clone();
        // egui itself asks for a second pass of a new context only.
        let out = ctx.run(egui::RawInput::default(), |ctx| {
            desk.app
                .edge_input(ctx, &mut state, desk.now, sample, |_| false);
        });
        desk.state = state;
        let wait = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        assert!(wait > Duration::from_secs(1000), "{front:?}: {wait:?}");
    }
}

/// The pointer lies on a tab, or on the memo it shows, while somebody reads
/// or types elsewhere: whatever happens next comes with an event.
#[test]
fn a_pointer_that_lies_still_on_a_tab_or_its_memo_costs_next_to_nothing() {
    let mut desk = Desk::new(&[Mode::Sticker, Mode::Sticker], true);
    // The strip is a window of its own.
    crate::ui::tests::windows_drawn(&desk.ctx, |_| {});
    let wishes = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
    let asked = wishes.clone();
    desk.ctx
        .set_request_repaint_callback(move |i| asked.lock().unwrap().push(i.delay));
    let wait = |desk: &mut Desk, at: Pos2, hit| {
        desk.rest(3., (at.x, at.y), hit);
        wishes.lock().unwrap().clear();
        desk.rest(0.05, (at.x, at.y), hit);
        let all = std::mem::take(&mut *wishes.lock().unwrap());
        all.into_iter().min().unwrap_or(Duration::MAX)
    };
    desk.hover(0, 2);
    let layout = Layout::new(&screen(), Side::Top, desk.app.desktop.edge, 2, 1.);
    let tab = layout.unwrap().slot(0).center();
    let on_tab = wait(&mut desk, tab, Some(TABS));
    assert!(desk.shown(0));
    let on_memo = wait(&mut desk, tab + vec2(0., 150.), hwnd(0));
    assert!(desk.shown(0));
    let long = Duration::from_millis(900);
    assert!(on_tab > long && on_memo > long, "{on_tab:?} {on_memo:?}");
    // The next frame comes when the pointer moves. There is as much time as
    // ever for the way between the memo and its tab, and after that it hides.
    for (at, hit) in [(tab, TABS), (tab + vec2(0., 150.), hwnd(0).unwrap())] {
        desk.rest(3., (at.x, at.y), Some(hit));
        desk.frame(0.9, (600., 700.), None, ELSEWHERE, false);
        assert!(desk.shown(0), "it is gone at once");
        desk.rest(0.3, (600., 700.), None);
        assert!(desk.shown(0));
    }
    desk.away(1.);
    assert!(!desk.shown(0));
}

/// The pointer and the monitors are looked at by a small thread, which wakes
/// the program when there is something to do.
#[test]
fn memos_in_their_tabs_need_no_frames() {
    let mut state = Runtime {
        screens: vec![screen()],
        ..Default::default()
    };
    let ctx = egui::Context::default();
    let mut wait = Duration::ZERO;
    // egui itself asks for a second frame of a new context.
    for _ in 0..3 {
        let out = ctx.run(egui::RawInput::default(), |ctx| state.watch(ctx, 1, true));
        wait = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    }
    assert!(state.watcher.is_some());
    assert!(wait > Duration::from_secs(1000), "{wait:?}");
    // What the thread wakes it for.
    let mut known = [screen()];
    known[0].off = [true, false, false, true];
    assert!(same_screens(&[screen()], &known) && same_screens(&[], &known));
    let mut other = screen();
    other.work.max.y -= 48.;
    assert!(!same_screens(&[other], &known), "the taskbar is there now");
    other = screen();
    other.scale = 1.5;
    assert!(!same_screens(&[other], &known));
    assert!(!same_screens(&[screen(), screen()], &known));
}

/// Whatever is done in whatever order: left alone, every memo ends up hidden
/// in its tab or seen on the desktop, as its state says, nothing asks for
/// frames any more, and switched off everything is seen again.
#[test]
fn no_order_of_actions_loses_a_memo() {
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut roll = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 33) as usize % n
    };
    let modes = [Mode::Sticker, Mode::Title, Mode::Swatch, Mode::Editor];
    for round in 0..40 {
        let start: Vec<Mode> = (0..4).map(|_| modes[roll(4)]).collect();
        let mut desk = Desk::new(&start, roll(2) == 0);
        desk.app.studio.edge.screens = vec![screen()];
        desk.app.desktop.edge.hide_folded = roll(2) == 0;
        let mut done = vec![];
        for _ in 0..25 {
            let (what, id) = (roll(12), roll(4));
            done.push((what, id));
            let to = pos2(roll(1000) as f32, roll(700) as f32);
            let shown = desk.shown(id);
            match what {
                0 if desk.dock(id).is_some() && desk.dock(id).unwrap().side == Side::Top => {
                    let ids = group(&desk.app.studio.windows, &screen().key(Side::Top), None);
                    let k = ids.iter().position(|&i| i == id).unwrap();
                    let cfg = desk.app.desktop.edge;
                    let layout = Layout::new(&screen(), Side::Top, cfg, ids.len(), 1.).unwrap();
                    let p = layout.slot(k).center();
                    desk.frame(0.05, (p.x, 0.), None, ELSEWHERE, false);
                    desk.rest(0.4, (p.x, p.y), Some(TABS));
                    if !desk.w(id).stay.out {
                        assert!(desk.shown(id), "{round}: {done:?}");
                        assert_eq!(desk.w(id).mode, Mode::Sticker, "{round}: {done:?}");
                    }
                }
                1 if shown && desk.w(id).mode != Mode::Editor => desk.drag_to(id, to),
                2 if shown => desk.w(id).fold(),
                3 if shown => desk.w(id).sticker(),
                4 if shown => desk.w(id).edit(),
                5 => {
                    let n = &mut desk.app.data.notes[id];
                    n.topmost = !n.topmost;
                }
                6 => desk.app.open_sticker(id, None),
                7 => desk.app.open_editor_on(id, None),
                8 if shown => desk.frame(0.05, (650., 350.), hwnd(id), hwnd(id), false),
                9 => {
                    let r = serde_json::to_vec(&desk.w(id).session(id)).unwrap();
                    *desk.w(id) = Window::from_session(&serde_json::from_slice(&r).unwrap());
                    if desk.state.revealed(id) {
                        desk.state.reveal = Reveal::default();
                    }
                }
                10 => {
                    let cfg = &mut desk.app.desktop.edge;
                    cfg.hide_folded = !cfg.hide_folded;
                }
                _ => {}
            }
            desk.draw();
            desk.rest(roll(30) as f64 * 0.05, (600., 750.), None);
        }
        // Everything has been looked at once, then nobody is there.
        for id in 0..4 {
            if desk.shown(id) {
                desk.frame(0.05, (650., 350.), hwnd(id), hwnd(id), false);
            }
        }
        desk.away(6.);
        let folds = desk.app.desktop.edge.hide_folded;
        for id in 0..4 {
            let pinned = desk.app.data.notes[id].topmost;
            let w = &desk.app.studio.windows[&id];
            let hidden = !pinned && (w.dock.is_some() || (folds && w.is_folded()));
            let state = format!("{round}, memo {id}, {:?}: {done:?}", w.mode);
            assert!(w.open && w.edge_preview.is_none(), "{state}");
            assert_eq!(!desk.shown(id), hidden, "{state}");
            assert!(!hidden || desk.dock(id).is_some(), "{state}");
        }
        desk.app.desktop.edge.enabled = false;
        desk.app.update_edges(&egui::Context::default());
        for id in 0..4 {
            assert!(desk.shown(id) && desk.dock(id).is_none());
            assert!(desk.w(id).place.or(desk.w(id).last_pos).is_some());
        }
    }
}

/// `cargo test --offline edge_pictures -- --ignored --nocapture`
#[test]
#[ignore]
fn edge_pictures() {
    use crate::picture::Camera;
    for dark in [false, true] {
        let look = if dark { "dark" } else { "light" };
        let mut desk = Desk::new(&[Mode::Sticker, Mode::Title, Mode::Swatch], true);
        let app = &mut desk.app;
        app.dark = dark;
        app.settings = true;
        app.desktop.settings_tab = if cfg!(feature = "catalog-revamp") {
            8
        } else {
            7
        };
        for (size, name) in [(vec2(1440., 900.), "wide"), (vec2(980., 640.), "small")] {
            for on in [true, false] {
                app.desktop.edge.auto_hide = on;
                let mut cam = Camera::new(size);
                for _ in 0..4 {
                    cam.frame(vec![], |ctx| {
                        app.theme(ctx);
                        app.main_ui(ctx);
                    });
                }
                cam.save("", &format!("edge-settings-{look}-{name}-{on}"));
            }
        }
        app.desktop.edge.auto_hide = true;
        // The memo out of its tab with its menu, and the strip meanwhile.
        desk.w(0).stay = Stay::moved();
        desk.w(0).menu = Some(Menu::new(MenuKind::More, Rect::ZERO));
        let title = desk.app.data.notes[0].title.clone();
        let mut cam = Camera::new(vec2(100., 100.));
        for _ in 0..5 {
            cam.frame(vec![], |ctx| {
                desk.app.studio.edge.main_blocked = true;
                desk.app.render_note_windows(ctx);
            });
        }
        cam.save(&title, &format!("edge-memo-{look}"));
        cam.save("메모 메뉴", &format!("edge-menu-{look}"));
        desk.w(0).menu = None;
        let mut state = std::mem::take(&mut desk.state);
        state.screens[0].scale = 2.;
        let layout = Layout::new(&state.screens[0], Side::Top, desk.app.desktop.edge, 3, 1.);
        let layout = layout.unwrap();
        state.activate(screen().key(Side::Top), 0.);
        cam.frame(vec![], |ctx| {
            let p = pos2(5., 300.);
            let app = &desk.app;
            app.paint_strip(ctx, &mut state, &layout, &[0, 1, 2], 0, p, 9.);
        });
        cam.save("가장자리 탭", &format!("edge-strip-{look}"));
    }
}
