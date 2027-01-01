//! The whole program in a loop of its own: no window is ever made, and the
//! clock jumps to when the next frame was asked for. Every frame is one of
//! `App::update`; when the next one comes is decided as in
//! `vendor/eframe/src/native/run.rs`. So a test can count how often the
//! program wakes up while nothing happens, and see windows that blink.
//!
//! Somebody who does anything at all, for looking for faults by hand:
//! `SEED=1 STEPS=500 RUNS=20 cargo test random_use -- --ignored --nocapture`
use super::*;
use eframe::soft::Place;
use egui::{Event, Id, Pos2, RawInput, Rect, ViewportCommand, ViewportId, ViewportInfo};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Far from every monitor of whoever runs the tests: the real pointer is
/// never near a window of a test.
const FAR: Pos2 = Pos2::new(-90_000., -90_000.);
/// The shortest time between two frames.
const FRAME: f64 = 0.016;

/// Someone asked for a frame of a window: after how long, and in which pass
/// of it.
type Wish = (ViewportId, Duration, u64);

#[derive(Default)]
struct Windows {
    info: egui::ViewportIdMap<ViewportInfo>,
    size: HashMap<ViewportId, Vec2>,
    title: HashMap<ViewportId, String>,
    /// What happens in them in the next frame.
    events: HashMap<ViewportId, Vec<Event>>,
    /// Those of the last frame.
    shown: Vec<ViewportId>,
    /// What each was made as: another value of some makes the window anew.
    made: HashMap<ViewportId, egui::ViewportBuilder>,
    /// The frame in which each was there last, and when that was.
    seen: HashMap<ViewportId, (u64, f64)>,
    frame: u64,
    /// What flickers or costs Windows something: windows made anew or gone
    /// for a frame or two, and what was asked of them (when, which, what).
    trouble: Vec<String>,
    asked: Vec<(f64, String, String)>,
    /// The one with the keyboard; `None`: another program has it.
    keys: Option<ViewportId>,
    /// What screen readers are told of each: what there is, and where.
    names: HashMap<ViewportId, Vec<(String, Rect)>>,
    /// And what is written in it.
    texts: HashMap<ViewportId, Vec<(String, Rect)>>,
    time: f64,
    /// When the last frame was: what it asked for counts from then.
    drawn: f64,
}

impl Windows {
    fn input(&mut self, id: ViewportId) -> RawInput {
        let size = self.size.get(&id).copied().unwrap_or(Vec2::splat(1.));
        let focused = self.keys == Some(id);
        let info = self.info.entry(id).or_default();
        info.native_pixels_per_point = Some(1.);
        info.outer_rect = Some(Rect::from_min_size(FAR, size));
        info.inner_rect = info.outer_rect;
        info.focused = Some(focused);
        RawInput {
            viewport_id: id,
            viewports: self.info.clone(),
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            time: Some(self.time),
            events: self.events.remove(&id).unwrap_or_default(),
            focused,
            ..Default::default()
        }
    }
    fn note(&mut self, id: ViewportId, out: &egui::FullOutput) {
        self.texts.insert(id, crate::date_line::tests::texts(out));
        let Some(tree) = &out.platform_output.accesskit_update else {
            return;
        };
        let named = tree.nodes.iter().filter_map(|(_, node)| {
            let name = node.label().or(node.value())?;
            let b = node.bounds()?;
            let min = Pos2::new(b.x0 as f32, b.y0 as f32);
            let rect = Rect::from_min_max(min, Pos2::new(b.x1 as f32, b.y1 as f32));
            Some((name.to_owned(), rect))
        });
        self.names.insert(id, named.collect());
    }
    fn obey(&mut self, out: &egui::FullOutput) {
        for (id, window) in &out.viewport_output {
            for command in &window.commands {
                let title = self.title.get(id).cloned().unwrap_or_default();
                self.asked.push((self.time, title, format!("{command:?}")));
                match command {
                    ViewportCommand::InnerSize(size) => {
                        self.size.insert(*id, *size);
                    }
                    ViewportCommand::Focus => self.keys = Some(*id),
                    ViewportCommand::Minimized(on) => {
                        self.info.entry(*id).or_default().minimized = Some(*on);
                    }
                    _ => {}
                }
            }
        }
    }
}

/// The program, its clock, and what it asked for.
pub(crate) struct Program {
    pub app: App,
    pub ctx: egui::Context,
    windows: Rc<RefCell<Windows>>,
    wishes: Arc<Mutex<Vec<Wish>>>,
    folder: std::path::PathBuf,
    /// When the slowest frame was, and how long it took.
    slowest: (f64, f64),
}

impl Program {
    pub fn new(mut app: App) -> Self {
        // Nothing of whoever runs the tests is touched: neither the memos
        // nor the start-up entry, and no sound is made.
        static COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let folder = format!("ohmemojang-program-{}-{n}", std::process::id());
        let folder = std::env::temp_dir().join(folder);
        app.prefs.data_path = folder.display().to_string();
        app.prefs.first_run_done = true;
        app.prefs_saved = app.prefs.clone();
        app.autostart_applied = Some(app.desktop.autostart);
        (app.desktop.toast_center, app.desktop.sound) = (false, false);
        clipboard_copy::SHUT.set(true);
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        ctx.set_theme(egui::Theme::Light);
        ctx.set_fonts(program_fonts());
        ctx.enable_accesskit();
        storage::watch_input(&ctx);
        let wishes = Arc::new(Mutex::new(vec![]));
        let asked = wishes.clone();
        ctx.set_request_repaint_callback(move |i| {
            let wish = (i.viewport_id, i.delay, i.current_cumulative_pass_nr);
            asked.lock().unwrap().push(wish);
        });
        Self {
            app,
            ctx,
            windows: Default::default(),
            wishes,
            folder,
            slowest: (0., 0.),
        }
    }

    pub fn time(&self) -> f64 {
        self.windows.borrow().time
    }
    /// The window with the keyboard, unless another program has it.
    pub fn keys(&self) -> Option<ViewportId> {
        self.windows.borrow().keys
    }
    /// The user pulls a window to this size.
    pub fn resize(&mut self, window: ViewportId, size: Vec2) {
        self.windows.borrow_mut().size.insert(window, size);
        // The pointer is there: the window does not rest.
        let border = Event::PointerMoved(size.to_pos2());
        self.send(window, vec![border, Event::PointerGone]);
    }
    /// Windows that blinked or were made anew.
    pub fn trouble(&self) -> Vec<String> {
        self.windows.borrow().trouble.clone()
    }
    pub fn give_keys(&mut self, window: Option<ViewportId>) {
        self.windows.borrow_mut().keys = window;
    }
    /// What happens in a window in the next frame.
    pub fn send(&mut self, window: ViewportId, events: Vec<Event>) {
        self.windows.borrow_mut().events.insert(window, events);
    }
    /// The windows of the last frame, with their titles and sizes.
    pub fn windows(&self) -> Vec<(ViewportId, String, Vec2)> {
        let w = self.windows.borrow();
        let each = |id: &ViewportId| (*id, w.title[id].clone(), w.size[id]);
        w.shown.iter().map(each).collect()
    }

    /// Where something of this name is in a window (an explanation may come
    /// after it), the last one if there are several.
    pub fn find(&self, window: ViewportId, name: &str) -> Option<Pos2> {
        let w = self.windows.borrow();
        let all = w.names.get(&window)?;
        let explained = format!("{name} — ");
        let found = (all.iter().rev().find(|n| n.0 == name))
            .or_else(|| all.iter().rev().find(|n| n.0.starts_with(&explained)))?;
        Some(found.1.center())
    }
    /// All places of this name in a window.
    pub fn find_all(&self, window: ViewportId, name: &str) -> Vec<Pos2> {
        let w = self.windows.borrow();
        let all = w.names.get(&window).into_iter().flatten();
        all.filter(|n| n.0 == name).map(|n| n.1.center()).collect()
    }
    /// Where something is written in a window.
    pub fn text(&self, window: ViewportId, text: &str) -> Option<Pos2> {
        let w = self.windows.borrow();
        let all = w.texts.get(&window)?;
        let found = all.iter().rev().find(|n| n.0 == text)?;
        Some(found.1.center())
    }
    pub fn point(&mut self, window: ViewportId, at: Pos2) {
        self.send(window, vec![Event::PointerMoved(at)]);
        self.settle(0.1);
    }
    pub fn button(&mut self, window: ViewportId, at: Pos2, pressed: bool) {
        let press = Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        self.send(window, vec![press]);
        self.frame();
    }
    pub fn click(&mut self, window: ViewportId, at: Pos2) {
        self.give_keys(Some(window));
        self.point(window, at);
        self.button(window, at, true);
        self.button(window, at, false);
        self.settle(0.1);
    }
    pub fn right_click(&mut self, window: ViewportId, pos: Pos2) {
        self.give_keys(Some(window));
        self.point(window, pos);
        for pressed in [true, false] {
            self.send(
                window,
                vec![Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Secondary,
                    pressed,
                    modifiers: Default::default(),
                }],
            );
            self.frame();
        }
        self.settle(0.3);
    }
    /// Clicks what has this name.
    pub fn press(&mut self, window: ViewportId, name: &str) {
        self.settle(0.1);
        let at = self.find(window, name);
        let at = at.unwrap_or_else(|| {
            let w = self.windows.borrow();
            let all: Vec<_> = w.names[&window].iter().map(|n| &n.0).collect();
            panic!("no {name:?} in {all:?}")
        });
        self.click(window, at);
    }

    /// One frame, now.
    pub fn frame(&mut self) {
        let begun = std::time::Instant::now();
        self.draw();
        let took = begun.elapsed().as_secs_f64();
        if took > self.slowest.1 {
            self.slowest = (self.time(), took);
        }
    }
    fn draw(&mut self) {
        self.wishes.lock().unwrap().clear();
        let windows = self.windows.clone();
        windows.borrow_mut().shown.clear();
        windows.borrow_mut().frame += 1;
        let now = self.time();
        windows.borrow_mut().drawn = now;
        egui::Context::set_immediate_viewport_renderer(move |ctx, window| {
            let id = window.ids.this;
            let place = Id::new("eframe_place").with(id);
            let put = ctx.data_mut(|d| d.remove_temp::<Place>(place));
            let input = {
                let mut w = windows.borrow_mut();
                let asked = window.builder.inner_size.unwrap_or(Vec2::new(400., 300.));
                let new = put.and_then(|p| p.size);
                let title = window.builder.title.clone().unwrap_or_default();
                let (time, frame) = (w.time, w.frame);
                if let Some(put) = put {
                    let what = format!("put {:?} {:?}", put.at, put.size);
                    w.asked.push((time, title.clone(), what));
                }
                let last = w.seen.insert(id, (frame, time));
                let (away, long) = last.map_or((0, 0.), |(f, t)| (frame - f, time - t));
                if (2..=3).contains(&away) && long < 0.3 {
                    w.trouble
                        .push(format!("{title:?} was gone for {} frames", away - 1));
                }
                if away > 1 {
                    w.made.remove(&id);
                }
                let new_builder = window.builder.clone();
                if let Some(made) = w.made.get_mut(&id) {
                    let (commands, anew) = made.patch(new_builder);
                    if anew {
                        w.trouble.push(format!("{title:?} was made anew"));
                    }
                    for c in commands {
                        w.asked.push((time, title.clone(), format!("{c:?}")));
                    }
                } else {
                    w.made.insert(id, new_builder);
                }
                let size = new.unwrap_or(w.size.get(&id).copied().unwrap_or(asked));
                w.size.insert(id, size);
                w.title
                    .insert(id, window.builder.title.clone().unwrap_or_default());
                w.shown.push(id);
                w.input(id)
            };
            let mut draw = window.viewport_ui_cb;
            let out = ctx.run(input, |ctx| draw(ctx));
            let rest = Id::new("eframe_rest").with(id);
            // One that rests still shows what it did.
            let rests = ctx.data_mut(|d| d.remove_temp::<bool>(rest)).is_some();
            let mut w = windows.borrow_mut();
            if !rests {
                w.note(id, &out);
            }
            w.obey(&out);
        });
        let input = self.windows.borrow_mut().input(ViewportId::ROOT);
        // What other threads left for the program is there for all tests.
        let _alone = wake::ALONE.read().unwrap_or_else(|e| e.into_inner());
        let mut frame = eframe::Frame::_new_kittest();
        let out = self.ctx.clone().run(input, |ctx| {
            eframe::App::update(&mut self.app, ctx, &mut frame);
        });
        let mut w = self.windows.borrow_mut();
        w.obey(&out);
        let there =
            |id: &ViewportId| *id == ViewportId::ROOT || out.viewport_output.contains_key(id);
        w.info.retain(|id, _| there(id));
        for info in w.info.values_mut() {
            info.events.clear();
        }
    }

    /// How long until the next frame somebody asked for.
    fn wait(&self) -> f64 {
        let shown = self.windows.borrow().shown.clone();
        let wishes = self.wishes.lock().unwrap().clone();
        wishes
            .into_iter()
            .filter(|(id, _, pass)| {
                // One that was drawn since is an old wish; so is one of a
                // window that is gone.
                let there = *id == ViewportId::ROOT || shown.contains(id);
                there && self.ctx.cumulative_pass_nr_for(*id) <= pass + 1
            })
            .map(|w| w.1.as_secs_f64())
            .fold(f64::INFINITY, f64::min)
            .max(FRAME)
    }

    /// Lets the time pass, with a frame whenever one was asked for. Returns
    /// how many there were.
    pub fn run(&mut self, seconds: f64) -> usize {
        let end = self.time() + seconds;
        let mut frames = 0;
        while self.step(end) {
            frames += 1;
        }
        frames
    }
    /// The next frame, if one was asked for until then; else it is then.
    pub fn step(&mut self, end: f64) -> bool {
        let drawn = self.windows.borrow().drawn;
        let next = (drawn + self.wait()).max(self.time());
        self.windows.borrow_mut().time = next.min(end);
        if next <= end {
            self.frame();
        }
        next <= end
    }

    /// Something was done to the program: a frame, and what follows.
    pub fn settle(&mut self, seconds: f64) {
        self.frame();
        self.run(seconds);
    }
    /// Frames in ten minutes in which nothing happens, once what is going on
    /// has ended. The program looks around every 30 seconds.
    pub fn frames_at_rest(&mut self) -> usize {
        self.settle(20.);
        self.windows.borrow_mut().asked.clear();
        self.run(600.)
    }
    /// What was asked of windows since.
    pub fn asked(&self) -> Vec<String> {
        let all = self.windows.borrow();
        let each = all.asked.iter();
        each.map(|(t, w, what)| format!("{t:.2} {w:?}: {what}"))
            .collect()
    }
    /// Who asked for the last frames.
    fn causes(&self) -> Vec<String> {
        let mut all: Vec<_> = (self.ctx.repaint_causes().iter())
            .map(|c| format!("{c}"))
            .collect();
        all.dedup();
        all
    }
    /// What happened ends: no more frames than the look around, and nothing
    /// is asked of a window.
    pub fn assert_rests(&mut self, what: &str) {
        let n = self.frames_at_rest();
        // Tests beside this one can make it look for something to save.
        let who = self.causes();
        assert!(n < 80, "{what}: {n} frames in ten minutes for {who:?}");
        let asked = self.asked();
        assert!(asked.is_empty(), "{what}: {asked:?}");
        let trouble = &self.windows.borrow().trouble;
        assert!(trouble.is_empty(), "{what}: {trouble:?}");
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        // Its folder is let go first.
        self.app.saving = Default::default();
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn program() -> Program {
    Program::new(App::sample(Local::now().date_naive()))
}

fn scroll_to_bottom(p: &mut Program, window: ViewportId, at: Pos2) {
    p.send(
        window,
        vec![
            Event::PointerMoved(at),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0., -9000.),
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    p.settle(0.7);
}

#[test]
fn sticker_body_menu_stars_the_correct_memo_and_can_reverse_it() {
    let mut p = program();
    let i = p.app.new_sticker();
    let window = crate::studio::viewport(i);
    p.app.data.notes[i].body = "중요 표시를 확인하는 본문".into();
    p.settle(0.5);
    for (action, expected) in [("중요 메모 등록", true), ("중요 메모 해제", false)] {
        p.right_click(window, egui::pos2(80., 100.));
        let menu = p
            .windows()
            .into_iter()
            .find(|w| p.find(w.0, action).is_some())
            .expect("star on body menu")
            .0;
        p.press(menu, action);
        assert_eq!(p.app.data.notes[i].starred, expected);
    }
}

#[test]
fn roster_cycles_without_filtering_and_refresh_text_keeps_the_button_row_still() {
    let mut p = program();
    let main = main_viewport();
    p.app.open_page(5);
    p.settle(0.4);
    p.resize(main, Vec2::new(1400., 900.));
    p.settle(0.4);
    let basis = p.app.desktop.calendar_basis;
    let roster = p.text(main, "근무자").unwrap();
    let date = p.text(main, "작성일").unwrap();
    assert!(roster.x < date.x && (roster.y - date.y).abs() < 4.);
    p.app.cal.roster_updated = Some(
        NaiveDate::from_ymd_opt(2026, 12, 23)
            .unwrap()
            .and_hms_opt(11, 30, 0)
            .unwrap(),
    );
    p.settle(0.4);
    assert_eq!(p.text(main, "작성일"), Some(date));
    assert_eq!(p.text(main, "근무자"), Some(roster));
    assert!(p.text(main, "근무표갱신 시간 12/23 11시 30분").unwrap().y > date.y);
    for i in [1, 2, 0] {
        p.click(main, roster);
        assert_eq!(p.app.cal.roster_mode, i);
        assert_eq!(p.app.desktop.calendar_basis, basis);
    }
}

#[test]
fn crowded_calendar_opens_the_last_hidden_sticker_in_both_windows() {
    let calendar = ViewportId::from_hash_of("calendar");
    for owner in [main_viewport(), calendar] {
        let mut p = program();
        let day = NaiveDate::from_ymd_opt(2026, 11, 10).unwrap();
        p.app.day = day.succ_opt().unwrap();
        p.app.month = day.with_day(1).unwrap();
        p.app.prefs.cal_hide_done = true;
        p.app.data.notes = (0..32)
            .map(|i| {
                let mut n = Note::new(&format!("약속 {i}"), Some(day), i);
                n.untimed = true;
                n.done = i == 31;
                n
            })
            .collect::<Vec<_>>()
            .into();
        if owner == calendar {
            p.app.cal.horizontal = true;
            p.app.show_calendar();
        } else {
            p.app.open_page(5);
        }
        p.settle(0.5);
        p.resize(
            owner,
            if owner == calendar {
                Vec2::new(680., 720.)
            } else {
                Vec2::new(1400., 900.)
            },
        );
        p.settle(0.3);
        let (label, at) = p.windows.borrow().texts[&owner]
            .iter()
            .find(|(s, _)| s.starts_with('+') && s.contains('개'))
            .cloned()
            .unwrap();
        assert_eq!(
            label.ends_with("더보기"),
            owner == main_viewport(),
            "{label}"
        );
        let hidden = label[1..]
            .split('개')
            .next()
            .unwrap()
            .parse::<usize>()
            .unwrap();
        p.click(owner, at.center());
        assert_eq!(p.app.day, day);
        let (menu, _, size) = p
            .windows()
            .into_iter()
            .find(|w| w.1 == "메모 메뉴")
            .expect("more menu");
        assert!(p
            .text(menu, &format!("11월 10일 · 메모 {hidden}개"))
            .is_some());
        assert!(p.text(menu, "약속 0").is_none());
        assert!(p.text(menu, &format!("약속 {}", 31 - hidden)).is_some());
        scroll_to_bottom(&mut p, menu, (size * 0.5).to_pos2());
        assert!(p.text(menu, "약속 31").is_none());
        let last = p.text(menu, "약속 30").expect("last memo");
        assert!(last.y < size.y, "{last:?} {size:?}");
        if owner == calendar {
            p.right_click(menu, last);
            let open = p.text(menu, "스티커로 열기").expect("actions in overflow");
            p.click(menu, open);
        } else {
            p.click(menu, last);
        }
        assert!(p.app.sticker_seen(30));
        assert!(!p.windows().iter().any(|w| w.0 == menu));
        assert_eq!(p.app.data.notes.len(), 32);
        assert!(p.app.range_drag.is_none());
    }
}

#[test]
fn crowded_alarms_can_answer_the_last_without_dismissing_the_first() {
    let mut p = program();
    let popup = ViewportId::from_hash_of("alarm_popup");
    p.app.desktop.popup = true;
    p.app.desktop.mute = false;
    let now = Local::now().naive_local();
    p.app.data.notes = (0..9)
        .map(|i| {
            let mut n = Note::new(&format!("알림 {i}"), None, i);
            n.reminder = Some(now - chrono::Duration::minutes(1));
            n
        })
        .collect::<Vec<_>>()
        .into();
    p.settle(0.3);
    assert_eq!(p.app.alarms.due.len(), 9);
    scroll_to_bottom(&mut p, popup, Pos2::new(100., 160.));
    let last = p.text(popup, "알림 8").expect("last alarm");
    let confirm = p
        .find_all(popup, "확인")
        .into_iter()
        .find(|at| (at.y - last.y).abs() < 22.)
        .expect("last confirm");
    p.click(popup, confirm);
    assert_eq!(p.app.alarms.due, (0..8).collect::<Vec<_>>());
}

/// The harness itself: a window that asks again and again is seen.
#[test]
fn a_program_that_never_rests_is_noticed() {
    let mut p = program();
    p.frame();
    let mut frames = 0;
    for _ in 0..40 {
        p.ctx.request_repaint_after(Duration::from_millis(500));
        frames += p.run(0.5);
    }
    assert!(frames >= 39, "{frames}");
}

#[test]
fn every_page_and_every_window_comes_to_rest() {
    let mut p = program();
    for page in [0, 2, 3, 5, 4, 1, 6, 7] {
        p.app.open_page(page);
        p.assert_rests(&format!("page {page}"));
    }
    p.app.settings = true;
    for tab in 0..9 {
        p.app.desktop.settings_tab = tab;
        p.assert_rests(&format!("settings {tab}"));
    }
    p.app.open_page(0);
    p.app.show_calendar();
    p.app.put_in_project_dock(0, true);
    for i in 0..5 {
        p.app.open_sticker(i, None);
    }
    p.assert_rests("everything open");
    assert_eq!(p.windows().len(), 8, "{:?}", p.windows());
}

#[test]
fn a_vacation_comes_to_rest() {
    let main = main_viewport();
    let mut p = program();
    p.app.open_page(5);
    p.settle(1.);
    let day = p.app.day;
    let cells = p.app.cal_cells[&main].1.clone();
    let cell = cells.iter().find(|c| c.1 == day).unwrap().0;
    let cell = cell.translate(-FAR.to_vec2());
    p.point(main, cell.center());
    p.assert_rests("the buttons of a day");
    p.press(main, "휴가");
    assert_eq!(p.app.extra.vacations.list.len(), 1);
    p.assert_rests("a vacation");
    let word = Pos2::new(cell.left() + 45., cell.top() + 20.);
    p.click(main, word);
    assert!(p.app.extra.vacations.busy(main));
    p.assert_rests("its word is written");
    p.click(main, Pos2::new(600., 840.));
    let held = word + Vec2::new(30., 0.);
    p.point(main, held);
    p.button(main, held, true);
    p.point(main, held + Vec2::new(170., 0.));
    assert!(p.app.extra.vacations.dragging());
    p.assert_rests("it is held");
    p.button(main, held + Vec2::new(170., 0.), false);
    p.send(main, vec![Event::PointerGone]);
    p.assert_rests("it was let go");
}

/// What is asked in a window goes with it: waiting on without being seen, it
/// kept the tabs at the edges shut and the keys of the list of all memos off.
#[test]
fn a_question_goes_with_the_window_it_was_asked_in() {
    let calendar = ViewportId::from_hash_of("calendar");
    for owner in [main_viewport(), calendar] {
        let mut p = program();
        p.app.show_calendar();
        p.settle(0.5);
        let day = p.app.day;
        p.app.data.notes[0].duration = 3;
        p.app.data.notes[0].date = Some(day);
        p.app.extra.scope_owner = owner;
        p.app.extra.completion_scope = Some((0, day, true));
        p.settle(0.5);
        assert!(p.windows().iter().any(|w| w.1 == "기간 일정 완료"));
        if owner == calendar {
            p.press(calendar, "닫기");
        } else {
            // Down to the tray.
            p.app.main_open = false;
        }
        p.settle(0.5);
        assert!(!p.windows().iter().any(|w| w.0 == owner));
        assert_eq!(p.app.extra.completion_scope, None, "{owner:?}");
    }
}

/// The settings are a page of the main window, which can also be closed with
/// them open: a schedule in the calendar's own window is moved all the same.
#[test]
fn schedules_can_be_carried_while_the_settings_are_open() {
    let calendar = ViewportId::from_hash_of("calendar");
    for main_open in [true, false] {
        let mut p = program();
        let today = p.app.day;
        p.app.data.notes = vec![Note::new("보고서", Some(today), 0)].into();
        (p.app.settings, p.app.main_open) = (true, main_open);
        p.app.show_calendar();
        p.settle(1.);
        // In the month; the day's list below it comes later.
        let band = p.windows.borrow().texts[&calendar].clone();
        let band = band.iter().find(|t| t.0 == "보고서").unwrap().1.center();
        p.point(calendar, band);
        p.button(calendar, band, true);
        assert!(p.app.drag.is_some(), "main window: {main_open}");
    }
}

#[test]
fn the_menu_comes_to_rest_folded_and_open() {
    let main = main_viewport();
    let mut p = program();
    p.settle(1.);
    for name in ["메뉴 접기", "메뉴 펼치기"] {
        p.press(main, name);
        assert!(
            p.app.sidebar.moving() || p.run(0.5) > 5,
            "{name}: it slides"
        );
        p.assert_rests(name);
    }
}

#[test]
fn days_with_reminders_come_to_rest() {
    use chrono::Timelike;
    let mut p = program();
    let now = Local::now().naive_local();
    for d in &mut p.app.extra.my_days {
        d.lead = vec![0, 1, 3, 7];
        // Not in the next minutes: the clock of this test runs faster.
        d.at = ((now.hour() + 6) % 24 * 60) as u16;
    }
    p.assert_rests("reminders to come");
    let mut day = p.app.extra.my_days[0].clone();
    (day.id, day.date, day.at, day.told) = (100, now.date(), 0, None);
    p.app.extra.my_days.push(day);
    // Reminders are looked at once a second.
    p.run(2.);
    p.settle(3.);
    assert_eq!(p.windows().len(), 2, "one is told");
    p.assert_rests("a reminder waits");
    p.app.desktop.mute = true;
    p.assert_rests("no reminders are wanted");
}

#[test]
fn the_tools_of_a_table_come_to_rest() {
    let mut p = program();
    p.app.main_open = false;
    let i = p.app.new_sticker();
    let mut t = composer::Table::new(3, 3);
    t.cells[0][0].text = "가".into();
    let n = &mut p.app.data.notes[i];
    n.document.tabs[0].insert_table(0..0, t);
    n.body = n.document.tabs[0].body.clone();
    let memo = studio::viewport(i);
    p.settle(1.);
    let cell = p.text(memo, "가").unwrap();
    p.click(memo, cell);
    p.assert_rests("the bar of the table");
    p.press(memo, "표 삭제");
    let n = p.run(60.);
    assert!(n < 12, "{n} frames until the red button is as before");
    p.assert_rests("the red button");
    p.press(memo, "채우기 색");
    assert_eq!(p.windows().len(), 2);
    p.assert_rests("the colors");
    p.give_keys(None);
    p.assert_rests("another program is used");
}

/// The projects are managed from the list at the foot of a sticker, also
/// while the main window is closed.
#[test]
fn a_sticker_opens_the_projects_from_its_project_menu() {
    let mut p = program();
    p.app.main_open = false;
    let i = p.app.new_sticker();
    let memo = studio::viewport(i);
    p.settle(1.);
    for from_panel in [false, true] {
        if from_panel {
            p.press(memo, "더보기");
        } else {
            p.press(memo, "프로젝트 선택");
        }
        let menu = |p: &Program| p.windows().into_iter().find(|w| w.1 == "메모 메뉴");
        let id = menu(&p).expect("the menu").0;
        if from_panel {
            p.press(id, "프로젝트");
        }
        let (row, first) = (p.find(id, "프로젝트 관리"), p.text(id, "없음"));
        assert!(row.unwrap().y < first.unwrap().y, "above the projects");
        p.press(id, "프로젝트 관리");
        p.settle(1.);
        assert!(menu(&p).is_none(), "the menu is done with");
        let (dialog, ..) = p
            .windows()
            .into_iter()
            .find(|w| w.1 == "프로젝트 관리")
            .unwrap();
        assert_eq!(p.windows().len(), 2, "the main window stays closed");
        assert_eq!(p.windows.borrow().keys, Some(dialog), "it has the keyboard");
        p.app.extra.project_manager = false;
        p.settle(1.);
    }
}

#[test]
fn dialogs_and_messages_come_to_rest() {
    let mut p = program();
    p.app.open_page(4);
    p.app.extra.project_manager = true;
    p.assert_rests("the projects");
    p.app.extra.project_manager = false;
    #[cfg(feature = "catalog-revamp")]
    {
        p.press(main_viewport(), "자동분류");
        assert_eq!(p.windows().len(), 2);
        p.assert_rests("자동분류");
    }
    let mut p = program();
    p.app.open_page(6);
    p.app.extra.journal_export = Some(journal_export::Export::new(p.app.day));
    p.assert_rests("the export of the journal");
    let undo = message::Undo::Vacations(vec![]);
    p.app.say_undoable("지웠어요".into(), undo);
    p.settle(1.);
    assert!(!p.app.toast.is_empty());
    p.assert_rests("a message");
    assert!(p.app.toast.is_empty());
}

// ---- Somebody who does anything at all.

struct Dice(u64);
impl Dice {
    fn roll(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 20) as usize % below.max(1)
    }
    fn of<T: Clone>(&mut self, these: &[T]) -> T {
        these[self.roll(these.len())].clone()
    }
    fn one_in(&mut self, n: usize) -> bool {
        self.roll(n) == 0
    }
}

/// A workspace with a little of everything, also of what only a damaged or
/// strange file has.
fn full_app(dice: &mut Dice) -> App {
    use crate::composer::{Block, Picture, Table};
    let today = Local::now().date_naive();
    let mut a = App::sample(today);
    a.data.projects = ["OhMemoJang", "개인 업무", "신제품 출시", "회의", ""]
        .map(String::from)
        .to_vec();
    a.extra.wiki_tabs = ["위키 1", "업무", "참고", ""].map(String::from).to_vec();
    for (parent, tab) in [(None, 0), (Some(0), 0), (None, 1), (Some(1), 0)] {
        a.extra.folders.push(extras::Folder {
            title: format!("폴더 {tab}"),
            description: String::new(),
            parent,
            tab,
        });
    }
    for (title, parent) in [("회의록", None), ("2026", Some(0)), ("자료", None)] {
        a.catalog.folders.push(catalog::Folder {
            title: title.into(),
            parent,
            open: true,
            deleted: false,
        });
    }
    let far = ["1900-01-01", "2050-12-31", "0001-01-01", "9999-12-31"];
    let far = far.map(|d| d.parse::<NaiveDate>().unwrap());
    let now = Local::now().naive_local();
    for k in 0..40 {
        let title = dice.of(&[
            "회의",
            "신제품 출시 준비",
            "",
            "장보기",
            "https://example.com/a",
        ]);
        let near = today + chrono::Duration::days(dice.roll(90) as i64 - 45);
        let date = match dice.roll(12) {
            0 => Some(dice.of(&far)),
            1..=3 => None,
            _ => Some(near),
        };
        let mut n = Note::new(title, date, k);
        n.body = dice.of(&[
            String::new(),
            "한 줄".into(),
            "여러 줄\n둘째 줄 https://example.com/x 끝\n\n☐ 할 일\n☑ 한 일".into(),
            "긴 문단 하나 long paragraph ".repeat(60),
            "#회의 본문".into(),
        ]);
        n.duration = dice.of(&[1, 1, 1, 2, 5, 40, 400]);
        n.untimed = dice.one_in(3);
        n.end_time = dice.one_in(3).then(Default::default);
        n.deadline = dice.one_in(6);
        n.repeat = dice.of(&[
            repeat::Repeat::None,
            repeat::Repeat::None,
            repeat::Repeat::Daily,
            repeat::Repeat::Yearly,
            repeat::Repeat::MonthlyDay,
            repeat::Repeat::Weekly { every: 0, days: 0 },
            repeat::Repeat::Weekly { every: 2, days: 65 },
            repeat::Repeat::MonthlyNth {
                nth: -1,
                weekday: chrono::Weekday::Fri,
            },
        ]);
        n.project = dice.one_in(2).then(|| dice.roll(a.data.projects.len()));
        n.wiki = dice.one_in(4);
        n.wiki_tab = n.wiki.then(|| dice.roll(4));
        n.folder = (n.wiki && dice.one_in(2)).then(|| dice.roll(4));
        n.starred = dice.one_in(5);
        n.topmost = dice.one_in(8);
        n.deleted = dice.one_in(10);
        n.color = PALETTE[dice.roll(10)];
        if dice.one_in(4) {
            n.reminder = Some(now + chrono::Duration::minutes(dice.roll(9000) as i64 + 60));
            n.alarm_repeat = dice.roll(5) as u8;
            n.alarm_lead = dice.of(&[0, 5, 1440]);
        }
        if dice.one_in(3) {
            n.done = true;
            n.completed = Some(now - chrono::Duration::days(dice.roll(300) as i64));
            n.journal_comments.push("2026-12-01 09:00 댓글".into());
        }
        if dice.one_in(4) {
            let mut t = Table::new(1 + dice.roll(6), 1 + dice.roll(5));
            t.cells[0][0].text = "칸 하나".into();
            t.cells[0][0].fill = Some([200, 220, 255]);
            n.document.tabs[0].body = n.body.clone();
            let end = n.body.chars().count();
            n.document.tabs[0].insert_table(end..end, t);
            n.body = n.document.tabs[0].body.clone();
            n.has_table = true;
        }
        if dice.one_in(5) {
            let pixels = vec![180; 24 * 16 * 4];
            let p = Picture::from_rgba(0, "그림".into(), pixels, [24, 16], 1., dice.one_in(2));
            n.document.tabs[0].body = n.body.clone();
            n.document.tabs[0].insert_picture(0..0, p);
            n.body = n.document.tabs[0].body.clone();
            n.has_image = n.document.tabs[0]
                .blocks
                .iter()
                .any(|b| matches!(b, Block::Picture(_)));
        }
        a.data.notes.push(n);
    }
    for k in 6..46 {
        if dice.one_in(3) {
            a.catalog.assignments.insert(k, dice.roll(3));
        }
        if dice.one_in(9) {
            let parent = dice.roll(k);
            a.data.notes[k].parents.push(parent);
        }
    }
    for (k, d) in a.extra.my_days.iter_mut().enumerate() {
        d.lead = vec![0, 1, 7];
        d.off = k == 3;
    }
    let mut list = vec![];
    for (from, days, name) in [(3, 0, "휴가"), (-9, 4, "제주도"), (20, 30, "")] {
        let first = today + chrono::Duration::days(from);
        list.push(vacation::Vacation {
            first,
            last: first + chrono::Duration::days(days),
            name: name.into(),
        });
    }
    a.extra.vacations.list = list;
    a.own_days_changed();
    // The list of all memos, as someone uses it who knows it well.
    let folder = std::env::temp_dir();
    let mut saved = a.snapshot(&folder);
    let title = |text: &str| serde_json::json!({"field": "title", "text": text});
    let rule = |id: u64, mode: &str, words: &str, target: serde_json::Value| {
        serde_json::json!({
            "id": id, "name": format!("규칙 {id}"), "enabled": true, "mode": mode,
            "query": {"combine": "any", "conditions": [title(words)]}, "target": target,
        })
    };
    let layout = dice.roll(4);
    saved.catalog_view_v1 = Some(serde_json::json!({
        "schema": 1,
        "hidden_folders": [2],
        "project_nav": {"kanban": dice.one_in(2), "layout": layout, "labels": true},
        "folder_nav": {"layout": layout % 3, "body_search": true, "descendants": true},
        "project_colors": [[1, [255, 207, 214]], [3, [40, 40, 40]]],
        "m5": {
            "schema": 1,
            "smart_folders": [{
                "id": 1, "name": "중요한 회의", "views": 3, "favorite": true,
                "query": {"combine": "all", "conditions": [
                    title("회의"), {"field": "starred", "starred": true},
                ]},
            }],
            "rules": [
                rule(1, "auto", "회의", serde_json::json!({"folder": 0, "project": 3})),
                rule(2, "suggest", "출시", serde_json::json!({"project": 2})),
                rule(3, "auto", "우유", serde_json::json!({"folder": 1})),
                rule(4, "confirm", "우유", serde_json::json!({"folder": 0})),
                rule(5, "manual", "정리", serde_json::json!({"project": 9})),
            ],
            "summary": true,
        },
    }));
    a.restore(&saved);
    a
}

/// What was done, for when it goes wrong.
#[derive(Default)]
struct Diary(Vec<String>);
impl Drop for Diary {
    fn drop(&mut self) {
        let all = std::env::var_os("DIARY").is_some();
        if all || std::thread::panicking() {
            let from = self
                .0
                .len()
                .saturating_sub(if all { usize::MAX } else { 12 });
            eprintln!("What was done last:\n  {}", self.0[from..].join("\n  "));
        }
    }
}

impl Program {
    fn random_step(&mut self, dice: &mut Dice, diary: &mut Diary) {
        use egui::{Key, Modifiers, PointerButton};
        let all = self.windows();
        if all.is_empty() {
            self.app.main_open = true;
            self.settle(0.5);
            return;
        }
        // Dialogs and menus come last, and are used the most.
        let k = all.len() - 1 - dice.roll(all.len()).min(dice.roll(all.len()));
        let (id, title, size) = all[k].clone();
        let anywhere = |dice: &mut Dice| {
            let (x, y) = (
                dice.roll(1000) as f32 / 1000.,
                dice.roll(1000) as f32 / 1000.,
            );
            Pos2::new(x * size.x, y * size.y)
        };
        let named = |p: &Self, dice: &mut Dice| {
            let w = p.windows.borrow();
            let names = &w.names[&id];
            if names.is_empty() {
                return (String::new(), Pos2::ZERO);
            }
            let (name, rect) = &names[dice.roll(names.len())];
            (name.clone(), rect.center())
        };
        let what = dice.roll(100);
        let mut said = format!("{title}: ");
        let button = |at, button, pressed, modifiers| Event::PointerButton {
            pos: at,
            button,
            pressed,
            modifiers,
        };
        match what {
            0..=49 => {
                let (name, at) = named(self, dice);
                said += &format!("click {name:?} {at:?}");
                diary.0.push(said);
                self.click(id, at);
                if dice.one_in(8) {
                    diary.0.push("  twice".into());
                    self.click(id, at);
                }
            }
            50..=61 => {
                let at = anywhere(dice);
                diary.0.push(said + &format!("click at {at:?}"));
                self.click(id, at);
            }
            62..=69 => {
                let at = if dice.one_in(2) {
                    named(self, dice).1
                } else {
                    anywhere(dice)
                };
                diary.0.push(said + &format!("right click at {at:?}"));
                self.give_keys(Some(id));
                self.point(id, at);
                for pressed in [true, false] {
                    let press = button(at, PointerButton::Secondary, pressed, Modifiers::NONE);
                    self.send(id, vec![press]);
                    self.frame();
                }
                self.settle(0.2);
            }
            70..=77 => {
                let from = if dice.one_in(2) {
                    named(self, dice).1
                } else {
                    anywhere(dice)
                };
                let to = anywhere(dice);
                diary.0.push(said + &format!("drag {from:?} to {to:?}"));
                self.give_keys(Some(id));
                self.point(id, from);
                self.button(id, from, true);
                for k in 1..=3 {
                    self.point(id, from + (to - from) * (k as f32 / 3.));
                }
                if dice.one_in(6) {
                    self.send(id, vec![Event::PointerGone]);
                    self.settle(0.1);
                }
                self.button(id, to, false);
                self.settle(0.2);
            }
            78..=86 => {
                let text = dice.of(&[
                    "가",
                    "우유 사기",
                    "2050-01-31",
                    "31",
                    "0",
                    "99999999999",
                    "-1",
                    "a b\tc",
                    "👩‍💻🙂",
                    "http",
                    "https://example.com/very/long/address?with=query&and=more",
                    "#회의 ",
                    "\u{200B}\u{FEFF}",
                    "{",
                ]);
                diary.0.push(said + &format!("type {text:?}"));
                self.give_keys(Some(id));
                self.send(id, vec![Event::Text(text.into())]);
                self.settle(0.1);
            }
            87..=95 => {
                let (key, modifiers) = dice.of(&[
                    (Key::Escape, Modifiers::NONE),
                    (Key::Enter, Modifiers::NONE),
                    (Key::Enter, Modifiers::NONE),
                    (Key::Tab, Modifiers::NONE),
                    (Key::Tab, Modifiers::SHIFT),
                    (Key::Backspace, Modifiers::NONE),
                    (Key::Delete, Modifiers::NONE),
                    (Key::ArrowDown, Modifiers::NONE),
                    (Key::ArrowUp, Modifiers::SHIFT),
                    (Key::ArrowLeft, Modifiers::NONE),
                    (Key::ArrowRight, Modifiers::COMMAND),
                    (Key::Home, Modifiers::COMMAND),
                    (Key::End, Modifiers::COMMAND),
                    (Key::PageDown, Modifiers::NONE),
                    (Key::F2, Modifiers::NONE),
                    (Key::Space, Modifiers::NONE),
                    (Key::M, Modifiers::NONE),
                    (Key::Slash, Modifiers::NONE),
                    (Key::A, Modifiers::COMMAND),
                    (Key::Z, Modifiers::COMMAND),
                    (Key::Z, Modifiers::COMMAND),
                    (Key::Y, Modifiers::COMMAND),
                    (Key::B, Modifiers::COMMAND),
                    (Key::F, Modifiers::COMMAND),
                    (Key::H, Modifiers::COMMAND),
                    (Key::N, Modifiers::COMMAND),
                    (Key::T, Modifiers::COMMAND),
                ]);
                diary.0.push(said + &format!("press {modifiers:?} {key:?}"));
                self.give_keys(Some(id));
                let press = |pressed| Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers,
                };
                self.send(id, vec![press(true), press(false)]);
                self.settle(0.1);
            }
            96 => {
                let text = dice.of(&["가\t나\n다\t라", "한 줄", "1\t2\t3\n\n4", ""]);
                diary.0.push(said + &format!("paste {text:?}"));
                self.send(id, vec![Event::Paste(text.into())]);
                self.settle(0.1);
            }
            97 => {
                let at = anywhere(dice);
                let wheel = Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0., dice.of(&[-400., 400., -9000.])),
                    modifiers: dice.of(&[Modifiers::NONE, Modifiers::COMMAND]),
                };
                diary.0.push(said + "wheel");
                self.send(id, vec![Event::PointerMoved(at), wheel]);
                self.settle(0.3);
            }
            98 => {
                diary.0.push(said + "close");
                let mut w = self.windows.borrow_mut();
                let info = w.info.entry(id).or_default();
                info.events.push(egui::ViewportEvent::Close);
                drop(w);
                self.settle(0.2);
            }
            _ => {
                diary.0.push("another program".into());
                self.give_keys(None);
                self.send(id, vec![Event::PointerGone, Event::WindowFocused(false)]);
                self.settle(4.);
            }
        }
    }
}

/// Does anything at all with every window: nothing may stop the program, it
/// has to come to rest, and what is saved has to come back as it was. Tells
/// what blinked and what was slow. `DIARY=1` tells everything that was done.
#[test]
#[ignore]
fn random_use_of_the_whole_program() {
    let number = |name: &str, or: u64| {
        let given = std::env::var(name).ok();
        given.and_then(|v| v.parse().ok()).unwrap_or(or)
    };
    let (seed, steps, runs) = (number("SEED", 1), number("STEPS", 300), number("RUNS", 1));
    for seed in seed..seed + runs {
        println!("seed {seed}");
        use_at_random(seed, steps);
    }
}

fn use_at_random(seed: u64, steps: u64) {
    let mut dice = Dice(0x9E37_79B9_7F4A_7C15 ^ seed.wrapping_mul(0x2545_F491_4F6C_DD1D));
    let mut diary = Diary::default();
    let mut p = Program::new(full_app(&mut dice));
    // Some of it is as older versions wrote it: brought up to date first.
    let mut old = p.app.snapshot(&p.folder.clone());
    if seed % 3 == 2 {
        old = damaged(&old, &mut dice);
    }
    p.app.restore(&old);
    p.app.page = dice.of(&[0, 1, 2, 3, 4, 5, 6]);
    p.settle(1.);
    // Everybody has a taste: a bit of all, the main window, or one page of it.
    let taste = seed % 4;
    let page = dice.of(&[4, 4, 5, 1, 0, 2, 3, 6]);
    let mut backup = p.app.snapshot(&p.folder.clone());
    for step in 0..steps {
        // New windows now and then, or most of the time goes into one list.
        match dice.roll(60) {
            0 => p.app.toggle_calendar(),
            1 => p.app.toggle_project_dock(),
            7 => {
                use studio::edge::{Panel, Side};
                let panel = dice.of(&Panel::ALL);
                let side = dice.of(&[Side::Left, Side::Right]);
                let screen = p.app.edge_screens().into_iter().next();
                let at = screen.as_ref().filter(|_| dice.one_in(2));
                let put = p.app.set_panel_edge(panel, at.map(|s| (s, side)));
                diary.0.push(format!("{panel:?} at {side:?}: {put:?}"));
            }
            2 if !p.app.data.notes.is_empty() => {
                let i = dice.roll(p.app.data.notes.len());
                if !p.app.data.notes[i].deleted {
                    p.app.open_sticker(i, None);
                }
            }
            3 => p.app.open_page(dice.of(&[0, 1, 2, 3, 4, 5, 6])),
            4 => p.app.main_open = true,
            5 if dice.one_in(3) => {
                // A backup is opened, whatever is open or carried just now.
                diary.0.push("restore".into());
                p.app.restore(&backup);
                p.settle(0.1);
            }
            6 if dice.one_in(3) => {
                diary.0.push("take a backup".into());
                backup = p.app.snapshot(&p.folder.clone());
            }
            _ => {}
        }
        if taste > 1 {
            // The main window and what belongs to it.
            p.app.main_open = true;
            for w in p.app.studio.windows.values_mut() {
                w.open = false;
            }
            p.app.project_dock.prefs.open = false;
            if taste == 3 && dice.one_in(6) {
                p.app.open_page(page);
            }
            p.frame();
        }
        let begun = std::time::Instant::now();
        p.slowest = (0., 0.);
        p.random_step(&mut dice, &mut diary);
        for what in std::mem::take(&mut p.windows.borrow_mut().trouble) {
            let last = diary.0[diary.0.len().saturating_sub(4)..].join(" / ");
            println!("trouble: {what} after {last}");
        }
        if begun.elapsed().as_secs_f64() > 1. {
            let last = diary.0.last().unwrap();
            let (at, slow) = p.slowest;
            println!(
                "slow: {:.1} s, one frame {slow:.2} s at {at:.2}, page {}, {last}",
                begun.elapsed().as_secs_f64(),
                p.app.page
            );
        }
        if step % 100 == 99 {
            p.give_keys(None);
            let n = p.frames_at_rest();
            let who = p.causes();
            assert!(
                n < 80,
                "{n} frames in ten minutes, after {step} steps, for {who:?}"
            );
            let asked = p.asked();
            if !asked.is_empty() {
                println!(
                    "asked at rest: {} {:?}",
                    asked.len(),
                    &asked[..asked.len().min(6)]
                );
            }
            // What is saved comes back as it was, to the last bit.
            let saved = p.app.snapshot(&p.folder.clone());
            let text = serde_json::to_string(&saved).unwrap();
            let read: storage::Saved = serde_json::from_str(&text).unwrap();
            let mut other = App::sample(Local::now().date_naive());
            other.restore(&read);
            let again = other.snapshot(&p.folder.clone());
            let json = |s: &storage::Saved| serde_json::to_value(s).unwrap();
            let mut differs = vec![];
            difference("", &json(&saved), &json(&again), &mut differs);
            assert!(differs.is_empty(), "{step}: {}", differs.join("\n"));
        }
    }
}

/// The workspace with odd things in it, as far as it can still be opened.
fn damaged(saved: &storage::Saved, dice: &mut Dice) -> storage::Saved {
    use serde_json::{json, Value};
    /// Every value in it, by its place.
    fn places(v: &Value, at: &str, all: &mut Vec<String>) {
        all.push(at.into());
        match v {
            Value::Object(o) => {
                for (k, v) in o {
                    places(
                        v,
                        &format!("{at}/{}", k.replace('~', "~0").replace('/', "~1")),
                        all,
                    );
                }
            }
            Value::Array(a) => {
                for (k, v) in a.iter().enumerate() {
                    places(v, &format!("{at}/{k}"), all);
                }
            }
            _ => {}
        }
    }
    let mut record = serde_json::to_value(saved).unwrap();
    let mut changed = 0;
    for _ in 0..400 {
        // Each part as often as any other, however many memos there are.
        let parts: Vec<String> = record.as_object().unwrap().keys().cloned().collect();
        let part = dice.of(&parts);
        let mut all = vec![];
        places(&record[&part], &format!("/{part}"), &mut all);
        let at = dice.of(&all);
        let value = record.pointer_mut(&at).unwrap();
        let old = value.clone();
        *value = match &old {
            Value::Bool(b) => json!(!b),
            Value::Number(_) => {
                let odd = [0, 1, 2, 3, 7, 28, 59, 99, 255, 65535, 1_000_000, u32::MAX];
                match dice.roll(16) {
                    0 => json!(-1),
                    1 => json!(0.5),
                    2 => json!(1e30),
                    3 => json!(i64::MAX),
                    _ => json!(dice.of(&odd)),
                }
            }
            Value::String(s) => {
                let dates = ["0001-01-01", "1900-02-28", "2050-01-31", "9999-12-31"];
                match (s.len(), s.as_bytes().get(4)) {
                    (10, Some(b'-')) => json!(dice.of(&dates)),
                    (19.., Some(b'-')) => json!(format!("{}T23:59:59", dice.of(&dates))),
                    _ => json!(dice.of(&["", " ", "\n", "\u{e000}", "가", "9", "-", "auto"])),
                }
            }
            Value::Array(a) => {
                let mut a = a.clone();
                match (a.is_empty(), dice.roll(4)) {
                    (true, _) => {}
                    (_, 0) => a.clear(),
                    (_, 1) => a.push(a[0].clone()),
                    (_, 2) => a.reverse(),
                    _ => drop(a.remove(dice.roll(a.len()))),
                }
                json!(a)
            }
            Value::Null => json!(dice.roll(5)),
            Value::Object(_) => Value::Null,
        };
        if serde_json::from_value::<storage::Saved>(record.clone()).is_ok() {
            changed += 1;
        } else {
            *record.pointer_mut(&at).unwrap() = old;
        }
    }
    println!("{changed} odd things in it");
    let mut odd: storage::Saved = serde_json::from_value(record).unwrap();
    // The tour plays for as long as it is there.
    odd.tutorial = 0;
    odd
}

/// Where two records differ, and how.
fn difference(at: &str, a: &serde_json::Value, b: &serde_json::Value, out: &mut Vec<String>) {
    use serde_json::Value::{Array, Null, Object};
    match (a, b) {
        _ if a == b => {}
        (Object(x), Object(y)) => {
            let names: std::collections::BTreeSet<_> = x.keys().chain(y.keys()).collect();
            for name in names {
                let of = |all: &serde_json::Map<String, serde_json::Value>| {
                    all.get(name).cloned().unwrap_or(Null)
                };
                difference(&format!("{at}/{name}"), &of(x), &of(y), out);
            }
        }
        (Array(x), Array(y)) if x.len() == y.len() => {
            for (k, (x, y)) in x.iter().zip(y).enumerate() {
                difference(&format!("{at}/{k}"), x, y, out);
            }
        }
        _ => {
            let short = |v: &serde_json::Value| shorten(&v.to_string(), 160);
            out.push(format!("{at}: {} is read as {}", short(a), short(b)));
        }
    }
}

/// Writes a workspace with a little of everything into the folder `DATA`, or
/// opens and uses the one there: for trying by hand what another version of
/// the program makes of it, and this one of that.
#[test]
#[ignore]
fn another_version_by_hand() {
    let folder = std::env::var("DATA").unwrap();
    if std::path::Path::new(&folder).join(storage::DB).exists() {
        let mut p = Program::new(App::sample(Local::now().date_naive()));
        p.app.prefs.data_path = folder.clone();
        p.app.prefs_saved = p.app.prefs.clone();
        p.app.load_or_start();
        assert!(p.app.saving.problem.is_none(), "it could not be opened");
        for page in 0..7 {
            p.app.open_page(page);
            p.settle(1.);
        }
        let x = &p.app.extra;
        println!("memos {}", p.app.data.notes.len());
        println!("first {:?}", p.app.data.notes[0].title);
        println!("vacations {}", x.vacations.list.len());
        println!(
            "reminders {:?}",
            x.my_days.iter().map(|d| &d.lead).collect::<Vec<_>>()
        );
        println!(
            "wiki order {:?} hidden {:?}",
            x.wiki_tab_order, x.hidden_wiki_tabs
        );
        println!("notebook {:?}", p.app.in_project_dock(0));
        println!("edge {:?}", p.app.desktop.edge);
        println!("project color {:?}", p.app.project_mark(0, Color32::WHITE));
        return;
    }
    let mut a = full_app(&mut Dice(77));
    a.extra.wiki_tab_order = vec![2, 0, 1];
    a.extra.hidden_wiki_tabs.insert(3);
    a.put_in_project_dock(0, true);
    a.color_project(0, Some([200, 220, 255]));
    a.desktop.edge.enabled = true;
    a.desktop.edge.hide_folded = true;
    a.open_sticker(1, None);
    let folder = std::path::PathBuf::from(folder);
    let saved = a.snapshot(&folder);
    storage::write_all(&folder, &saved).unwrap();
    println!("wrote {} memos", saved.notes.len());
}

/// Folders, projects and wiki folders all go the same way: the Delete key or
/// their menu, one question, Ctrl+Z.
#[test]
fn a_folder_of_the_wiki_is_deleted_and_taken_back_by_keys() {
    let mut a = full_app(&mut Dice(7));
    a.extra.wiki_tab = 0;
    a.extra.folders = vec![extras::Folder {
        title: "지울 폴더".into(),
        description: String::new(),
        parent: None,
        tab: 0,
    }];
    for n in a.data.notes.iter_mut() {
        n.folder = None;
    }
    let n = &mut a.data.notes[0];
    (n.wiki, n.wiki_tab, n.folder, n.deleted) = (true, Some(0), Some(0), false);
    let mut p = Program::new(a);
    let main = main_viewport();
    p.app.open_page(1);
    p.settle(1.);
    let row = p.text(main, "지울 폴더").expect("its row");
    p.click(main, row);
    p.settle(0.5);
    let key = |key, modifiers| {
        let press = |pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        vec![press(true), press(false)]
    };
    let none = egui::Modifiers::NONE;
    for with_notes in [false, true] {
        p.send(main, key(egui::Key::Delete, none));
        p.settle(0.5);
        let asked = p.windows().into_iter().find(|w| w.1 == "폴더 삭제");
        let asked = asked.expect("the question").0;
        let press = ["폴더만 삭제", "메모도 휴지통으로"][usize::from(with_notes)];
        p.press(asked, press);
        p.settle(0.5);
        assert!(p.app.extra.folders.is_empty());
        assert_eq!(p.app.data.notes[0].deleted, with_notes);
        p.give_keys(Some(main));
        p.send(main, key(egui::Key::Z, egui::Modifiers::CTRL));
        p.settle(0.5);
        assert_eq!(p.app.extra.folders.len(), 1, "back again");
        assert_eq!(p.app.data.notes[0].folder, Some(0));
        assert!(!p.app.data.notes[0].deleted);
        p.click(main, row);
        p.settle(0.5);
    }

    // The keys are for the folder that was clicked, not for the one that has
    // its place and number when it is gone.
    let folder = |title: &str| extras::Folder {
        title: title.into(),
        description: String::new(),
        parent: None,
        tab: 0,
    };
    p.app.data.notes[0].folder = None;
    p.app.extra.folders = ["첫 폴더", "둘째 폴더", "셋째 폴더"].map(folder).into();
    p.app.extra.folder_selected = None;
    lists::CHANGES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    p.settle(0.5);
    let row = p.text(main, "첫 폴더").expect("its row");
    p.click(main, row);
    p.settle(0.5);
    let left = |p: &Program| p.app.extra.folders.len();
    for (pressed, modifiers, count) in [
        (egui::Key::Delete, none, 2),
        (egui::Key::Delete, none, 2),
        (egui::Key::Z, egui::Modifiers::CTRL, 3),
        (egui::Key::Z, egui::Modifiers::CTRL, 3),
    ] {
        p.send(main, key(pressed, modifiers));
        p.settle(0.5);
        assert_eq!(left(&p), count, "{pressed:?}: {}", p.app.toast);
    }
    assert_eq!(p.app.extra.folders[0].title, "첫 폴더");
}
