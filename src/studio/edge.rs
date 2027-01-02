//! Dock membership belongs to the saved window. A single transient strip
//! and at most one revealed sticker belong to the current workspace.
mod auto;
#[cfg(test)]
mod auto_tests;
mod native;
pub(crate) use native::screens;
mod panel;
#[cfg(test)]
mod panel_tests;
pub(crate) use panel::{Act, Made, Panel, PanelWas, Panels};
mod settings;
#[cfg(test)]
mod tests;
use super::{Mode, StickerDrag, Window};
use crate::App;
pub(super) use auto::Stay;
use eframe::egui::{self, Pos2, Rect, Vec2};
use serde::{Deserialize, Serialize};
pub use settings::Settings;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};

/// Sides of monitors on which no memo is hidden, by monitor and side.
pub(crate) type SidesOff = BTreeSet<(String, Side)>;

const CORNER: f32 = 60.;
const LEAVE: f64 = 0.48;
const REVEAL: f64 = 0.095;
/// How often the monitors are looked at, in seconds.
const SCREENS: f64 = 2.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) enum Side {
    Left,
    Right,
    Top,
    Bottom,
}
impl Side {
    /// In the order in which a memo looks for another one.
    pub(crate) const ALL: [Self; 4] = [Self::Right, Self::Left, Self::Top, Self::Bottom];
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Left => "왼쪽",
            Self::Right => "오른쪽",
            Self::Top => "위쪽",
            Self::Bottom => "아래쪽",
        }
    }
    fn vertical(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
    fn axis(self, p: Pos2) -> f32 {
        if self.vertical() {
            p.y
        } else {
            p.x
        }
    }
    fn along(self, delta: f32) -> Vec2 {
        if self.vertical() {
            egui::vec2(0., delta)
        } else {
            egui::vec2(delta, 0.)
        }
    }
    fn inward(self) -> Vec2 {
        match self {
            Self::Left => Vec2::RIGHT,
            Self::Right => Vec2::LEFT,
            Self::Top => Vec2::DOWN,
            Self::Bottom => Vec2::UP,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dock {
    pub(super) monitor: String,
    side: Side,
    order: usize,
    #[serde(default)]
    pub(super) restore: Option<[i32; 2]>,
    /// The monitor, side and order it goes back to: its monitor is missing
    /// for now (switched off, a remote session).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    home: Option<(String, Side, usize)>,
    /// Where the user dragged it to: it opens there, not beside its tab.
    #[serde(
        default,
        deserialize_with = "crate::storage::lenient",
        skip_serializing_if = "Option::is_none"
    )]
    at: Option<[i32; 2]>,
    /// Hidden because it is folded, not because it was put here.
    #[serde(
        default,
        deserialize_with = "crate::storage::lenient",
        skip_serializing_if = "std::ops::Not::not"
    )]
    folded: bool,
}

impl Window {
    /// Seen as a window of its own, not hidden in a tab.
    pub(crate) fn on_desktop(&self) -> bool {
        self.open && (self.dock.is_none() || self.stay.out)
    }

    fn begin_preview(&mut self) {
        self.edge_preview
            .get_or_insert((self.mode, self.sticker_preferred));
        self.sticker();
    }

    pub(super) fn end_preview(&mut self) {
        if let Some((mode, preferred)) = self.edge_preview.take() {
            self.mode = mode;
            self.sticker_preferred = preferred;
        }
        if let Some([x, y]) = self.dock.as_ref().and_then(|d| d.restore) {
            self.last_pos = Some(egui::pos2(x as f32, y as f32));
        }
    }

    /// Disable/reopen restores the stored window. Pin, unfold, edit and
    /// manual undock keep the user's current choice at the revealed position.
    pub(super) fn leave_edge(&mut self, restore: bool) {
        let Some(d) = &self.dock else {
            return;
        };
        // One that is out of its tab stays where the user has it.
        if restore && (d.folded || !self.stay.out) {
            let at = d.at;
            self.end_preview();
            if let Some([x, y]) = at.filter(|_| !self.is_folded()) {
                self.last_pos = Some(egui::pos2(x as f32, y as f32));
            }
            self.place = self.last_pos;
            self.fit_place = true;
            self.center = self.place.is_none();
        }
        self.dock = None;
        self.edge_preview = None;
        self.edge_busy = false;
        self.stay = Stay::default();
    }
}

/// A monitor, in physical pixels.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Screen {
    /// Stays the same when Windows numbers the monitors anew.
    id: String,
    /// What Windows calls it now (`\\\\.\\DISPLAY1`); the id before 3.0.
    name: String,
    /// All of it.
    pub(crate) full: Rect,
    /// Without the taskbar.
    pub(crate) work: Rect,
    pub(crate) scale: f32,
    pub(crate) primary: bool,
    /// Sides on which nothing is hidden, in the order of [`Side`].
    off: [bool; 4],
    /// Panels on each side, in the same order as Side,
    /// with whether it is there only while its own monitor is missing.
    panel: [Vec<(Panel, bool)>; 4],
}

/// The scale of the main monitor.
pub(crate) fn main_scale() -> f32 {
    screens().first().map_or(1., |s| s.scale)
}

// Win32 screen rectangles exclude their right and bottom edges. In particular
// the first pixel of a gap belongs to neither tab.
fn contains_pixel(r: Rect, p: Pos2) -> bool {
    r.contains(p) && p.x < r.right() && p.y < r.bottom()
}

impl Screen {
    #[cfg(test)]
    pub(crate) fn sample(work: Rect, scale: f32) -> Self {
        Self {
            id: "A".into(),
            name: "A".into(),
            full: work,
            work,
            scale,
            primary: true,
            off: [false; 4],
            panel: Default::default(),
        }
    }
    /// Stickers need an enabled side with enough room and no panels.
    fn takes(&self, side: Side) -> bool {
        !self.off[side as usize] && self.panel[side as usize].is_empty() && self.long_enough(side)
    }
    /// For a tab between the corners.
    fn long_enough(&self, side: Side) -> bool {
        side.axis(self.work.max) - side.axis(self.work.min) > 2. * CORNER
    }
    /// The side with the smallest gap to `rect` that takes memos.
    fn nearest_to(&self, rect: Rect) -> Option<Side> {
        let r = self.work;
        let gap = |side: Side| match side {
            Side::Left => rect.left() - r.left(),
            Side::Right => r.right() - rect.right(),
            Side::Top => rect.top() - r.top(),
            Side::Bottom => r.bottom() - rect.bottom(),
        };
        Side::ALL
            .into_iter()
            .filter(|&side| self.takes(side))
            .min_by(|&a, &b| gap(a).total_cmp(&gap(b)))
    }
    /// The side nearest to `p` that takes memos.
    fn nearest(&self, p: Pos2) -> Option<Side> {
        let r = self.work;
        let away = |side: Side| match side {
            Side::Left => p.x - r.left(),
            Side::Right => r.right() - p.x,
            Side::Top => p.y - r.top(),
            Side::Bottom => r.bottom() - p.y,
        };
        Side::ALL
            .into_iter()
            .filter(|&side| self.takes(side))
            .min_by(|&a, &b| away(a).total_cmp(&away(b)))
    }
    fn zone(&self, p: Pos2, reach: f32) -> Option<Side> {
        let r = self.work;
        if !contains_pixel(r, p) {
            return None;
        }
        let dx = (p.x - r.left()).min(r.right() - 1. - p.x);
        let dy = (p.y - r.top()).min(r.bottom() - 1. - p.y);
        if dx < CORNER && dy < CORNER {
            return None;
        }
        [
            (Side::Left, p.x - r.left()),
            (Side::Right, r.right() - 1. - p.x),
            (Side::Top, p.y - r.top()),
            (Side::Bottom, r.bottom() - 1. - p.y),
        ]
        .into_iter()
        .filter(|(side, d)| {
            *d < reach
                && self.takes(*side)
                && if side.vertical() {
                    dy >= CORNER
                } else {
                    dx >= CORNER
                }
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(s, _)| s)
    }
    fn key(&self, side: Side) -> Lane {
        Lane {
            monitor: self.id.clone(),
            side,
        }
    }
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
struct Lane {
    monitor: String,
    side: Side,
}
impl Lane {
    fn owns(&self, d: &Dock) -> bool {
        self.monitor == d.monitor && self.side == d.side
    }
}
fn target(screens: &[Screen], p: Pos2, reach: u8) -> Option<Lane> {
    screens
        .iter()
        .find_map(|s| s.zone(p, reach.into()).map(|side| s.key(side)))
}

struct Layout {
    rect: Rect,
    side: Side,
    step: f32,
    size: Vec2,
    count: usize,
}
impl Layout {
    fn new(s: &Screen, side: Side, settings: Settings, n: usize, zoom: f32) -> Option<Self> {
        let area = s.work;
        let span = side.axis(area.max) - side.axis(area.min) - 2. * CORNER;
        if n == 0 || span < 1. {
            return None;
        }
        let scale = s.scale * zoom;
        let wanted = (settings.size(side) * scale).round().max(Vec2::splat(1.));
        let length = if side.vertical() { wanted.y } else { wanted.x };
        // Compress a crowded side before scrolling. Every tab remains reachable.
        let minimum = length.min((24. * scale).round());
        let count = n.min((span / minimum).floor().max(1.) as usize);
        let gap = if count > 1 {
            (4. * scale).round().min(
                ((span - count as f32 * minimum) / (count - 1) as f32)
                    .max(0.)
                    .floor(),
            )
        } else {
            0.
        };
        let along = ((span - gap * (count - 1) as f32) / count as f32)
            .floor()
            .min(length)
            .max(1.);
        let size = if side.vertical() {
            egui::vec2(wanted.x.min(area.width()), along)
        } else {
            egui::vec2(along, wanted.y.min(area.height()))
        };
        let extent = size + side.along((along + gap) * (count - 1) as f32);
        let mut start = area.min + side.along(CORNER);
        match side {
            Side::Right => start.x = area.right() - extent.x,
            Side::Bottom => start.y = area.bottom() - extent.y,
            _ => {}
        }
        Some(Self {
            rect: Rect::from_min_size(start, extent),
            side,
            step: along + gap,
            size,
            count,
        })
    }
    fn slot(&self, k: usize) -> Rect {
        Rect::from_min_size(
            self.rect.min + self.side.along(k as f32 * self.step),
            self.size,
        )
    }
    fn depth(&self) -> f32 {
        if self.side.vertical() {
            self.size.x
        } else {
            self.size.y
        }
    }

    /// Only the already visible side gets this wider band. It spans the
    /// work area even where the transparent strip has no window under the
    /// pointer. Corner exclusions and nearest-side selection apply to wake
    /// and drop, never to retaining a strip that is already open.
    fn keeps_open(&self, work: Rect, p: Pos2, wake_px: u8) -> bool {
        if !contains_pixel(work, p) {
            return false;
        }
        let depth = self.depth().max(f32::from(wake_px));
        match self.side {
            Side::Left => p.x < work.left() + depth,
            Side::Right => p.x >= work.right() - depth,
            Side::Top => p.y < work.top() + depth,
            Side::Bottom => p.y >= work.bottom() - depth,
        }
    }
    fn insertion(&self, p: Pos2, same_group: bool) -> usize {
        let offset = self.side.axis(p) - self.side.axis(self.slot(0).center());
        let slot = if same_group {
            (offset / self.step).round()
        } else {
            (offset / self.step).floor() + 1.
        };
        slot.clamp(0., self.count as f32) as usize
    }
    fn body(&self, k: usize, size: Vec2, area: Rect) -> Pos2 {
        let r = self.slot(k);
        let anchor = match self.side {
            Side::Left => r.right_top(),
            Side::Right => r.min - egui::vec2(size.x, 0.),
            Side::Top => r.left_bottom(),
            Side::Bottom => r.min - egui::vec2(0., size.y),
        };
        crate::native_window::fit_position(anchor, size, area)
    }
}
fn group(windows: &BTreeMap<usize, Window>, lane: &Lane, except: Option<usize>) -> Vec<usize> {
    let mut entries: Vec<_> = windows
        .iter()
        .filter_map(|(&i, w)| {
            let d = w.dock.as_ref()?;
            (w.open && Some(i) != except && lane.owns(d)).then_some((d.order, i))
        })
        .collect();
    entries.sort_unstable();
    entries.into_iter().map(|(_, i)| i).collect()
}

fn commit(windows: &mut BTreeMap<usize, Window>, id: usize, lane: &Lane, slot: usize) {
    let mut ids = group(windows, lane, Some(id));
    ids.insert(slot.min(ids.len()), id);
    for (order, i) in ids.into_iter().enumerate() {
        if let Some(w) = windows.get_mut(&i) {
            let restore = w
                .dock
                .as_ref()
                .and_then(|d| d.restore)
                .or_else(|| w.last_pos.map(|p| [p.x.round() as i32, p.y.round() as i32]));
            let (at, folded) = w.dock.as_ref().map_or((None, false), |d| (d.at, d.folded));
            w.dock = Some(Dock {
                monitor: lane.monitor.clone(),
                side: lane.side,
                order,
                restore,
                home: None,
                at,
                folded,
            });
        }
    }
    crate::storage::INPUT.store(true, Relaxed);
}

/// Tabs whose monitor is missing or whose side takes none go behind those of
/// another side, each displaced lane in its original order: first on the same
/// monitor, then on the preferred one. Those of a missing monitor go back
/// once it is there again. With no side left they become windows again.
fn recover_lanes(
    windows: &mut BTreeMap<usize, Window>,
    screens: &[Screen],
    preferred: Option<usize>,
) {
    let mut moved = BTreeMap::<Lane, Vec<_>>::new();
    for (&id, w) in windows.iter_mut() {
        let Some(d) = &mut w.dock else { continue };
        // Saved before 3.0, or by a Windows that did not tell more.
        let known = |m: &str| screens.iter().find(|s| s.id == m || s.name == m);
        if let Some(s) = known(&d.monitor) {
            d.monitor.clone_from(&s.id);
        }
        if let Some((monitor, side, order)) = d.home.clone() {
            if let Some(s) = known(&monitor).filter(|s| s.takes(side)) {
                d.home = None;
                moved
                    .entry(s.key(side))
                    .or_default()
                    .push((String::new(), order, id));
                continue;
            }
        }
        let own = screens.iter().find(|s| s.id == d.monitor);
        if own.is_some_and(|s| s.takes(d.side)) {
            continue;
        }
        let sides = || std::iter::once(d.side).chain(Side::ALL);
        let lane = own
            .into_iter()
            .chain(preferred.and_then(|i| screens.get(i)))
            .chain(screens)
            .find_map(|s| sides().find(|&side| s.takes(side)).map(|side| s.key(side)));
        let Some(lane) = lane else {
            w.leave_edge(true);
            continue;
        };
        // Taken only for now, too: by a panel whose own monitor is missing.
        let guest = |s: &Screen| s.panel[d.side as usize].iter().any(|p| p.1);
        if own.is_none_or(guest) && d.home.is_none() {
            d.home = Some((d.monitor.clone(), d.side, d.order));
        }
        moved
            .entry(lane)
            .or_default()
            .push((d.monitor.clone(), d.order, id));
    }
    for (lane, mut incoming) in moved {
        incoming.sort_unstable();
        let ids: Vec<_> = incoming.iter().map(|(_, _, i)| *i).collect();
        let mut existing = group(windows, &lane, None);
        existing.retain(|i| !ids.contains(i));
        for (from, order, id) in incoming {
            // Back home: into the place it had there.
            let at = if from.is_empty() {
                order.min(existing.len())
            } else {
                existing.len()
            };
            existing.insert(at, id);
        }
        for (order, id) in existing.into_iter().enumerate() {
            if let Some(d) = windows.get_mut(&id).and_then(|w| w.dock.as_mut()) {
                d.monitor.clone_from(&lane.monitor);
                d.side = lane.side;
                d.order = order;
            }
        }
        crate::storage::INPUT.store(true, Relaxed);
    }
}

#[derive(Default)]
struct Reveal {
    pending: Option<(usize, f64)>,
    current: Option<usize>,
    touched: f64,
    /// Where the current one is shown, if that is away from its tab, and how
    /// near the pointer has come to it: on its way there it stays.
    apart: Option<(Rect, f32)>,
}
impl Reveal {
    fn approached(&mut self, p: Pos2, on_tab: bool) -> bool {
        let Some((rect, reach)) = &mut self.apart else {
            return false;
        };
        if on_tab {
            *reach = f32::INFINITY;
            return false;
        }
        let away = rect.distance_to_pos(p);
        let nearer = away + 1. < *reach;
        if nearer {
            *reach = away;
        }
        nearer
    }
    fn update(&mut self, hover: Option<usize>, hold: bool, now: f64, cfg: Settings) {
        if hold {
            self.touched = now;
            self.pending = None;
            return;
        }
        if self.pending.map(|p| p.0) != hover {
            self.pending = hover.map(|id| (id, now));
        }
        if let Some((id, since)) = self.pending {
            // Other tabs may lie on the way to one that is shown elsewhere.
            let at_once = self.current == Some(id)
                || (cfg.show_after.is_none() && self.current.is_some() && self.apart.is_none());
            if at_once || now - since >= cfg.show_after.unwrap_or(REVEAL) {
                self.current = Some(id);
                self.touched = now;
            }
        }
        let leave = if self.apart.is_some() {
            auto::AWAY
        } else {
            LEAVE
        };
        if now - self.touched >= cfg.preview_hide_after.unwrap_or(leave) {
            self.current = None;
            self.apart = None;
        }
    }
}

#[derive(Clone)]
struct TabDrag {
    id: usize,
    source: Lane,
    origin: Pos2,
    started: bool,
    owner: isize,
}

#[derive(Clone, Copy)]
struct Pointer {
    pos: Pos2,
    down: bool,
    hit: Option<isize>,
    /// The window with the keyboard.
    front: Option<isize>,
}

#[derive(Default)]
pub(crate) struct Runtime {
    pub(crate) main_blocked: bool,
    pub(crate) main_hovered: bool,
    screens: Vec<Screen>,
    checked: Option<f64>,
    watcher: Option<mpsc::Sender<()>>,
    lane: Option<Lane>,
    reveal: Reveal,
    since: f64,
    touched: f64,
    /// The pointer lay still on the strip or on the memo it shows.
    still: bool,
    drag: Option<TabDrag>,
    scroll: usize,
    blocked_at: Option<Pos2>,
    pointer: Option<Pos2>,
    strip_hwnd: Option<isize>,
    last_layout: Option<Settings>,
    last_off: SidesOff,
    last_panels: Panels,
    /// What the pointer watch wakes for: also for memos, or panels only.
    watched_memos: bool,
    /// It tells of another window with the keyboard, too.
    watch_front: Arc<AtomicBool>,
    panels: panel::Run,
}
impl Runtime {
    pub(crate) fn block_main_input(&mut self, ctx: &egui::Context, settings: bool) {
        self.main_hovered |= settings && ctx.input(|i| i.pointer.hover_pos().is_some());
        self.main_blocked |= ctx.memory(|m| m.any_popup_open())
            || crate::float::shown_in(ctx)
            || ctx.input(|v| v.pointer.any_pressed());
    }
    pub(super) fn revealed(&self, id: usize) -> bool {
        self.reveal.current == Some(id)
    }
    fn activate(&mut self, lane: Lane, now: f64) {
        if self.lane.as_ref() != Some(&lane) {
            self.lane = Some(lane);
            self.since = now;
            self.scroll = 0;
            self.reveal = Reveal::default();
        }
        self.touched = now;
    }
    fn suspend(&mut self) {
        self.lane = None;
        self.drag = None;
        self.strip_hwnd = None;
        self.reveal.pending = None;
    }
    fn dismiss(&mut self) {
        self.suspend();
        self.reveal = Reveal::default();
    }
    fn refresh(&mut self, now: f64, desktop: &crate::desktop::Desktop) {
        let (settings, off) = (desktop.edge, &desktop.edge_off);
        if self.last_layout != Some(settings) {
            if self
                .last_layout
                .is_none_or(|previous| previous.wake_px != settings.wake_px)
            {
                self.watcher = None;
            }
            self.last_layout = Some(settings);
            self.suspend();
        }
        if self.last_off != *off {
            self.last_off.clone_from(off);
            self.checked = None;
        }
        if !self.last_panels.same_edges(&desktop.panels) {
            self.last_panels.clone_from(&desktop.panels);
            self.checked = None;
        }
        if self.checked.is_none_or(|t| now - t >= SCREENS) {
            self.checked = Some(now);
            let screens = usable_screens(desktop);
            if !screens.is_empty() && self.screens != screens {
                self.suspend();
                self.screens = screens;
                self.watcher = None;
            }
        }
    }
    fn watch(&mut self, ctx: &egui::Context, reach: u8, memos: bool) {
        if native::told() {
            return;
        }
        if std::mem::replace(&mut self.watched_memos, memos) != memos {
            self.watcher = None;
        }
        // Only a small cursor sampler is active while the strip sleeps.
        // It never reads note content or mutates a window from its thread.
        // It looks at the monitors as well: the program itself draws nothing
        // while nothing happens.
        if self.watcher.is_none() {
            let screens = self.screens.clone();
            let watch_front = self.watch_front.clone();
            let (tx, rx) = mpsc::channel();
            if std::thread::Builder::new()
                .name("edge-wake".into())
                .spawn(move || {
                    let mut previous = None;
                    let mut was_inside = false;
                    let mut front = native::front();
                    let mut looked = Instant::now();
                    while let Err(mpsc::RecvTimeoutError::Timeout) =
                        rx.recv_timeout(Duration::from_millis(32))
                    {
                        // A memo hides once another window has the keyboard.
                        let now = native::front();
                        let other = std::mem::replace(&mut front, now) != now;
                        if other && watch_front.load(Relaxed) {
                            crate::wake::now();
                        }
                        let pos = crate::system::cursor_pos();
                        if previous != pos {
                            previous = pos;
                            let inside = pos.is_some_and(|(x, y)| {
                                let p = Pos2::new(x as f32, y as f32);
                                let reach = f32::from(reach);
                                screens.iter().any(|s| {
                                    (memos && s.zone(p, reach).is_some())
                                        || s.panel_zone(p, reach).is_some()
                                })
                            });
                            // Report departure too: re-entering at the exact same
                            // pixel after a blocked click is a fresh visit.
                            if inside || was_inside {
                                crate::wake::now();
                            }
                            was_inside = inside;
                        }
                        // Until the program has taken them over, which starts
                        // another thread in place of this one.
                        if looked.elapsed().as_secs_f64() >= SCREENS {
                            looked = Instant::now();
                            if !same_screens(&native::screens(), &screens) {
                                crate::wake::now();
                            }
                        }
                    }
                })
                .is_ok()
            {
                self.watcher = Some(tx);
            }
        }
        if self.watcher.is_none() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }
}

/// Windows tells of the same monitors, or of none at all for a moment;
/// whatever is switched off on them.
fn same_screens(now: &[Screen], known: &[Screen]) -> bool {
    let same = |(now, known): (&Screen, &Screen)| {
        let (off, panel) = (known.off, known.panel.clone());
        Screen {
            off,
            panel,
            ..now.clone()
        } == *known
    };
    now.is_empty() || (now.len() == known.len() && now.iter().zip(known).all(same))
}

/// The monitors, with the sides told apart on which memos are hidden and
/// those of the calendar and the notebook.
fn usable_screens(desktop: &crate::desktop::Desktop) -> Vec<Screen> {
    let off = &desktop.edge_off;
    let mut screens = native::screens();
    for s in &mut screens {
        for side in Side::ALL {
            s.off[side as usize] = off
                .iter()
                .any(|(m, at)| *at == side && (*m == s.id || *m == s.name));
        }
    }
    desktop.panels.mark(&mut screens);
    screens
}

impl App {
    /// Turns hiding on a side of a monitor on or off (설정 › 화면 끝 숨기기).
    fn set_edge_side(&mut self, screen: &Screen, side: Side, on: bool) {
        let off = &mut self.desktop.edge_off;
        off.retain(|(m, at)| *at != side || (*m != screen.id && *m != screen.name));
        if !on {
            off.insert((screen.id.clone(), side));
        }
    }
    /// How many tabs are hidden on a side now.
    fn edge_tabs(&self, screen: &Screen, side: Side) -> usize {
        group(&self.studio.windows, &screen.key(side), None).len()
    }

    pub(super) fn drop_at_edge(&mut self, d: &StickerDrag, p: Pos2) -> bool {
        let cfg = self.desktop.edge;
        if !cfg.enabled
            || d.mode == Mode::Editor
            || d.always_restore
            || !self
                .data
                .notes
                .get(d.note)
                .is_some_and(|n| !n.topmost && !n.locked && self.extra.note_visible(n))
        {
            return false;
        }
        let screens = usable_screens(&self.desktop);
        let Some(w) = self.studio.windows.get_mut(&d.note) else {
            return false;
        };
        if let Some(lane) = target(&screens, p, cfg.drop_px) {
            w.last_pos = Some(d.origin);
            w.place = Some(d.origin);
            w.focus = false;
            w.center = false;
            w.menu = None;
            w.edge_busy = false;
            w.native.cancel();
            w.stay = Stay::default();
            if let Some(d) = &mut w.dock {
                d.at = None;
            }
            commit(&mut self.studio.windows, d.note, &lane, usize::MAX);
            self.studio.edge.dismiss();
            self.studio.edge.blocked_at = Some(p);
            true
        } else {
            if cfg.auto() && w.dock.is_some() {
                w.stay = Stay::moved();
            } else {
                w.leave_edge(false);
            }
            false
        }
    }
    pub(crate) fn memo_in_tab(&self, i: usize) -> bool {
        self.studio
            .windows
            .get(&i)
            .is_some_and(|w| w.open && w.dock.is_some())
    }

    pub(crate) fn toggle_list_edge(
        &mut self,
        ctx: &egui::Context,
        i: usize,
        day: Option<chrono::NaiveDate>,
    ) {
        let take = self.memo_in_tab(i);
        if !take && !self.desktop.edge.enabled {
            self.settings_here(ctx, crate::settings::EDGE);
            return;
        }
        if !take && (self.data.notes[i].topmost || !self.extra.note_visible(&self.data.notes[i])) {
            return;
        }
        self.open_sticker(i, day);
        if let Some(mut w) = self.studio.windows.remove(&i) {
            if take {
                self.take_out_of_tab(&mut w);
            } else {
                self.dock_on_arrange_monitor(&mut w, ctx);
                if w.dock.is_some() {
                    w.put_away(false);
                    w.focus = false;
                }
            }
            self.studio.windows.insert(i, w);
        }
    }

    /// Hides a memo on the nearest side that takes one: on the monitor
    /// chosen for arranging, or the one it is on.
    pub(super) fn dock_on_arrange_monitor(&mut self, w: &mut Window, ctx: &egui::Context) {
        let screens = usable_screens(&self.desktop);
        let wanted = self.arrange_screen(ctx).map(|s| s.id);
        let at = w
            .hwnd
            .and_then(crate::win_style::rect_of)
            .map(|r| r.center());
        let lane = screens
            .iter()
            .filter(|s| Some(&s.id) == wanted.as_ref())
            .chain(&screens)
            .find_map(|s| {
                let from = at.filter(|&p| s.work.contains(p));
                // From another monitor: the first side that takes it.
                let first = || Side::ALL.into_iter().find(|&side| s.takes(side));
                from.map_or_else(first, |p| s.nearest(p))
                    .map(|side| s.key(side))
            });
        let Some(lane) = lane else {
            self.toast = "스티커를 숨길 변이 없어요 · 설정 › 화면 끝 숨기기에서 켜 주세요".into();
            return;
        };
        let order = group(&self.studio.windows, &lane, None)
            .last()
            .and_then(|id| self.studio.windows[id].dock.as_ref())
            .map_or(0, |d| d.order.saturating_add(1));
        w.dock = Some(Dock {
            monitor: lane.monitor,
            side: lane.side,
            order,
            restore: w.last_pos.map(|p| [p.x.round() as i32, p.y.round() as i32]),
            home: None,
            at: None,
            folded: false,
        });
        w.edge_busy = false;
        self.studio.edge.dismiss();
        ctx.request_repaint();
    }
}

impl App {
    pub(super) fn update_edges(&mut self, root: &egui::Context) {
        let cfg = self.desktop.edge;
        let mut state = std::mem::take(&mut self.studio.edge);
        let mut any = false;
        for (&i, w) in &mut self.studio.windows {
            if w.dock.is_none() {
                continue;
            }
            let note = self.data.notes.get(i);
            // Searching hidden projects is not permission to expose a tab
            // title, drag ghost or open preview on the desktop.
            if note.is_none_or(|n| !self.extra.note_visible(n)) {
                w.open = false;
            }
            if !w.open || note.is_some_and(|n| n.locked) {
                w.menu = None;
                w.help = false;
                let owner = super::viewport(i);
                if self.extra.picker.as_ref().is_some_and(|p| p.owner == owner) {
                    self.extra.picker = None;
                }
                if self.extra.scope_owner == owner {
                    self.extra.completion_scope = None;
                }
            }
            let locked = note.is_some_and(|n| n.locked);
            if cfg.auto() && w.open && !locked {
                let dragged = self.studio.drag.as_ref().is_some_and(|d| d.note == i)
                    || self
                        .studio
                        .tab_drag
                        .source
                        .is_some_and(|(note, _)| note == i)
                    || self
                        .studio
                        .tab_drag
                        .target
                        .is_some_and(|slot| slot.note == i);
                let topmost = note.is_some_and(|n| n.topmost);
                w.follow_member(cfg, &state, i, topmost, dragged);
                any |= w.dock.is_some();
                continue;
            }
            let folded = w.dock.as_ref().is_some_and(|d| d.folded);
            let eligible = cfg.enabled
                && w.open
                && w.mode != Mode::Editor
                && !w.stay.out
                && !folded
                && note.is_some_and(|n| !n.topmost && !n.locked);
            if !eligible {
                w.leave_edge(!cfg.enabled || !w.open || folded || w.edge_preview.is_none());
                if cfg.enabled && w.open && note.is_some_and(|n| n.topmost && !n.locked) {
                    // Also handle pinning a folded tab via the main shortcut.
                    w.sticker();
                }
            } else {
                any = true;
            }
        }
        any |= self.any_foldable();
        if cfg.enabled && self.studio.drag.is_some() {
            self.edge_drop_hint(root, &mut state);
        }
        let panels = self.desktop.panels.any();
        if !any && !panels {
            if self.studio.drag.is_some() && cfg.enabled {
                state.dismiss();
                state.watcher = None;
                self.studio.edge = state;
            }
            return;
        }
        let now = root.input(|v| v.time);
        state.refresh(now, &self.desktop);
        if state.screens.is_empty() {
            // A failed initial enumeration must never strand invisible notes.
            for w in self.studio.windows.values_mut() {
                w.leave_edge(true);
            }
            if panels {
                self.follow_monitors(root, &mut state);
                self.studio.edge = state;
            }
            return;
        }
        recover_lanes(
            &mut self.studio.windows,
            &state.screens,
            self.desktop.arrange_monitor,
        );
        state.watch(root, cfg.wake_px, any);
        self.follow_monitors(root, &mut state);
        if let Some(sample) = native::look() {
            if any {
                self.edge_input(root, &mut state, now, sample, native::screen_taken);
            } else {
                state.dismiss();
            }
            if panels {
                self.panel_input(root, &mut state, now, sample);
            }
        } else {
            // Windows may briefly deny access to the pointer (e.g. UAC).
            // Do not destroy the owner of a menu or an in-progress edit.
            state.suspend();
            state.pointer = None;
        }
        // Hidden ones have nothing to do with the keyboard.
        let front = any || Panel::ALL.into_iter().any(|p| self.panel_open(p));
        state.watch_front.store(front, Relaxed);
        self.studio.edge = state;
    }

    fn edge_drop_hint(&self, ctx: &egui::Context, state: &mut Runtime) {
        let Some(d) = &self.studio.drag else {
            return;
        };
        let Some(note) = self.data.notes.get(d.note) else {
            return;
        };
        if d.always_restore
            || note.topmost
            || note.locked
            || d.mode == Mode::Editor
            || !self.extra.note_visible(note)
        {
            return;
        }
        let Some((x, y)) = crate::system::cursor_pos() else {
            return;
        };
        let p = egui::pos2(x as f32, y as f32);
        let now = ctx.input(|v| v.time);
        if self.schedule_target_at(p, now).is_some() {
            return;
        }
        let cfg = self.desktop.edge;
        state.refresh(now, &self.desktop);
        let Some(lane) = target(&state.screens, p, cfg.drop_px) else {
            return;
        };
        let Some(screen) = state.screens.iter().find(|s| s.id == lane.monitor) else {
            return;
        };
        let n = group(&self.studio.windows, &lane, Some(d.note)).len() + 1;
        let Some(layout) = Layout::new(screen, lane.side, cfg, n, ctx.zoom_factor()) else {
            return;
        };
        let rect = layout.slot(layout.count - 1);
        let id = egui::ViewportId::from_hash_of("edge-drop-hint");
        let builder =
            overlay(ctx, id, rect, screen.scale, "가장자리로 숨기기").with_mouse_passthrough(true);
        ctx.show_viewport_immediate(id, builder, |ctx, _| {
            native::place(ctx, rect);
            settings::paint_tab(
                &ctx.layer_painter(egui::LayerId::background()),
                ctx.screen_rect(),
                note.color,
                &note.title,
                cfg.show_title,
                true,
            );
        });
    }

    fn edge_modal(&self) -> bool {
        self.edge_dialog() || (self.desktop.popup && self.alarms.waiting())
    }

    /// A menu or dialog is open: it may belong to a memo of a tab, and would
    /// go with its window.
    fn edge_dialog(&self) -> bool {
        self.studio
            .windows
            .values()
            .any(|w| w.open && (w.menu.is_some() || w.help))
            || self.studio.edge.reveal.current.is_some_and(|i| {
                // Renaming one of its tabs: in a window of its own.
                self.data
                    .notes
                    .get(i)
                    .is_some_and(|n| n.document.rename.is_some())
            })
            || self.catalog.list_name.is_some()
|| self.panel_dialog_open()
            || self.desktop.project_popup
            || self.desktop.schedule.is_some()
            || self.desktop.reminder_target.is_some()
            || self.desktop.purge_target.is_some()
            || self.desktop.lock_target.is_some()
            || self.extra.picker.is_some()
            || self.extra.completion_scope.is_some()
            || self.studio.font_dialog.is_some()
            // Left open beside the program it holds no tab shut.
            || (self.extra.project_manager && self.studio.edge.reveal.current.is_some())
            || self.desktop.monitor_pick
            || self.desktop.size_probe
            || self.desktop.swatch_probe
            || self.desktop.title_probe
            || self.pending_date_drop.is_some()
            || self.extra.tutorial != 0
    }

    fn tab_target(&self, state: &Runtime, drag: &TabDrag, p: Pos2, zoom: f32) -> Option<Lane> {
        let cfg = self.desktop.edge;
        // Moving directly onto another visible tab is a valid reorder even
        // when the configured edge acquisition distance is only one pixel.
        if let Some(lane) = &state.lane {
            if let Some(screen) = state.screens.iter().find(|s| s.id == lane.monitor) {
                let n = self
                    .studio
                    .windows
                    .iter()
                    .filter(|(id, w)| {
                        **id != drag.id && w.open && w.dock.as_ref().is_some_and(|d| lane.owns(d))
                    })
                    .count()
                    + 1;
                if Layout::new(screen, lane.side, cfg, n, zoom)
                    .is_some_and(|l| contains_pixel(l.rect, p))
                {
                    return Some(lane.clone());
                }
            }
        }
        target(&state.screens, p, cfg.drop_px)
    }

    fn edge_input(
        &mut self,
        root: &egui::Context,
        state: &mut Runtime,
        now: f64,
        sample: Pointer,
        // Simulated desktops must not depend on a fullscreen window on the real monitor.
        screen_taken: impl FnOnce(Pos2) -> bool,
    ) {
        let cfg = self.desktop.edge;
        self.hide_unused(root, state, now, &sample);
        let Pointer {
            pos: p, down, hit, ..
        } = sample;
        let modal = self.edge_modal();
        if std::mem::take(&mut state.still) {
            // It was there until now, although nobody looked.
            state.touched = now;
            state.reveal.touched = now;
        }
        let body = state
            .reveal
            .current
            .and_then(|i| self.studio.windows.get(&i))
            .filter(|w| w.open && w.dock.is_some());
        if state.reveal.current.is_some() && body.is_none() {
            state.reveal = Reveal::default();
        }
        let over_body = body.is_some_and(|w| hit.is_some() && w.hwnd == hit);
        let over_memo = over_body
            || hit.is_some_and(|h| state.panels.window(h))
            || self
                .studio
                .windows
                .values()
                .any(|w| w.stay.out && hit.is_some() && w.hwnd == hit);
        let busy = body.is_some_and(|w| w.edge_busy);
        let carrying = self.studio.drag.is_some() || self.drag.is_some();
        let blocked = modal
            || carrying
            || (state.drag.is_none() && (state.main_blocked || state.main_hovered || down));
        // Not over a presentation or a video that fills the screen.
        let wake = target(&state.screens, p, cfg.wake_px)
            .filter(|_| state.lane.is_some() || !screen_taken(p));
        if state.blocked_at.is_some_and(|at| at != p) {
            state.blocked_at = None;
        }
        if blocked || busy {
            state.blocked_at = Some(p);
        }
        let moved = state.pointer.replace(p) != Some(p);
        if modal || carrying || busy {
            // No wheel, drag or tab switch while an editor owns the input.
            // Also retire the old strip HWND during a sticker/calendar drag.
            state.suspend();
            state.reveal.update(None, true, now, cfg);
            state.touched = now;
            return;
        }
        // A preview under an empty part of the band must not wake a new
        // strip, but simply passing over it should not dismiss an active one.
        if (state.main_blocked || (state.main_hovered && state.lane.is_none()))
            && state.drag.is_none()
        {
            state.suspend();
            state.reveal.update(None, over_body, now, cfg);
            if state.reveal.current.is_some() {
                root.request_repaint_after(Duration::from_millis(65));
            }
            return;
        }
        if state.drag.is_none() && !blocked && moved && state.blocked_at.is_none() && !over_memo {
            if let Some(lane) = wake.as_ref() {
                if self
                    .studio
                    .windows
                    .values()
                    .any(|w| w.open && w.dock.as_ref().is_some_and(|d| lane.owns(d)))
                {
                    state.activate(lane.clone(), now);
                }
            }
        }
        if state.lane.is_none() {
            if let Some(w) = body {
                if let Some(d) = &w.dock {
                    state.lane = Some(Lane {
                        monitor: d.monitor.clone(),
                        side: d.side,
                    });
                    state.since = now;
                    state.touched = now;
                }
            } else {
                return;
            }
        }
        if let Some(mut drag) = state.drag.take() {
            if native::escape()
                || !self
                    .studio
                    .windows
                    .get(&drag.id)
                    .is_some_and(|w| w.open && w.dock.as_ref().is_some_and(|d| drag.source.owns(d)))
                || (down && native::capture_lost(drag.owner))
            {
                state.dismiss();
                state.blocked_at = Some(p);
                return;
            }
            drag.started |= p.distance(drag.origin) >= 4.;
            if drag.started {
                let dest = self.tab_target(state, &drag, p, root.zoom_factor());
                if let Some(lane) = &dest {
                    state.activate(lane.clone(), now);
                }
                state.reveal = Reveal::default();
                if !down {
                    if let Some(lane) = dest {
                        let ids = group(&self.studio.windows, &lane, Some(drag.id));
                        if let Some(s) = state.screens.iter().find(|s| s.id == lane.monitor) {
                            if let Some(layout) =
                                Layout::new(s, lane.side, cfg, ids.len() + 1, root.zoom_factor())
                            {
                                let slot = state.scroll + layout.insertion(p, drag.source == lane);
                                commit(&mut self.studio.windows, drag.id, &lane, slot);
                            }
                        }
                    } else {
                        state.activate(drag.source, now);
                    }
                    state.blocked_at = Some(p);
                } else {
                    state.drag = Some(drag);
                }
            } else if down {
                state.drag = Some(drag);
            }
        }
        let Some(lane) = state.lane.clone() else {
            return;
        };
        let Some(s) = state.screens.iter().find(|s| s.id == lane.monitor).cloned() else {
            state.dismiss();
            return;
        };
        let dragging = state.drag.as_ref().filter(|d| d.started).map(|d| d.id);
        let mut ids = group(&self.studio.windows, &lane, dragging);
        ids.retain(|&i| self.visible(i));
        let Some(layout) = Layout::new(
            &s,
            lane.side,
            cfg,
            ids.len() + usize::from(dragging.is_some()),
            root.zoom_factor(),
        ) else {
            state.dismiss();
            return;
        };
        let max_scroll = (ids.len() + usize::from(dragging.is_some())).saturating_sub(layout.count);
        state.scroll = state.scroll.min(max_scroll);
        if let Some(id) = dragging {
            let index = (state.scroll
                + layout.insertion(p, state.drag.as_ref().is_some_and(|d| d.source == lane)))
            .min(ids.len());
            ids.insert(index, id);
        }
        let shown = &ids[state.scroll..state.scroll + layout.count];
        let on_strip = hit.is_some() && state.strip_hwnd == hit && contains_pixel(layout.rect, p);
        let hover = if on_strip
            && !blocked
            && state.blocked_at.is_none()
            && dragging.is_none()
            && (cfg.show_after.is_some() || now - state.since >= 0.1)
        {
            shown
                .iter()
                .enumerate()
                .find_map(|(k, &id)| contains_pixel(layout.slot(k), p).then_some(id))
        } else {
            None
        };
        // The tab of one that is out shows no second one; it keeps it there.
        let hover = hover.filter(|id| {
            let w = self.studio.windows.get_mut(id);
            w.is_some_and(Window::tab_shows)
        });
        let own_tab = hover.is_some() && hover == state.reveal.current;
        let hold = over_body
            || (down && state.reveal.current.is_some() && state.drag.is_none())
            || state.reveal.approached(p, own_tab);
        let old = state.reveal.current;
        state.reveal.update(hover, hold, now, cfg);
        if state.reveal.current != old {
            if let Some(id) = state.reveal.current {
                if let (Some(k), Some(w)) = (
                    shown.iter().position(|&n| n == id),
                    self.studio.windows.get_mut(&id),
                ) {
                    w.begin_preview();
                    let zoom = root.zoom_factor();
                    let own = w.own_place(&state.screens, zoom).filter(|_| cfg.auto());
                    let size = w.sticker_size * s.scale * zoom;
                    let beside = Rect::from_min_size(layout.body(k, size, s.work), size);
                    let rect = own.unwrap_or(beside);
                    let near = layout.slot(k).expand(CORNER).intersects(rect);
                    state.reveal.apart = (!near).then_some((rect, f32::INFINITY));
                    w.place = Some(rect.min);
                    w.center = false;
                    w.reopening = false;
                    w.focus = false;
                    w.fit_place = false;
                    w.applied = None;
                    w.edge_busy = false;
                }
            }
        }
        let on_band = layout.keeps_open(s.work, p, cfg.wake_px);
        if on_band || over_body || state.drag.is_some() || state.reveal.current.is_some() {
            state.touched = now;
        }
        if now - state.touched >= LEAVE {
            state.dismiss();
            return;
        }
        self.paint_strip(root, state, &layout, shown, max_scroll, p, now);
        // Somebody reads the memo, or left the pointer there: whatever comes
        // next comes with an event. A look now and then, should one be lost.
        state.still = !moved
            && !down
            && state.drag.is_none()
            && now - state.since >= 0.2
            && (over_body || (on_band && state.reveal.current == hover));
        root.request_repaint_after(Duration::from_millis(if state.still {
            1000
        } else if state.drag.is_some()
            || now - state.since < 0.2
            || state.reveal.pending.map(|a| a.0) != state.reveal.current
        {
            16
        } else {
            65
        }));
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_strip(
        &self,
        root: &egui::Context,
        state: &mut Runtime,
        layout: &Layout,
        ids: &[usize],
        max_scroll: usize,
        p: Pos2,
        now: f64,
    ) {
        let cfg = self.desktop.edge;
        let side = layout.side;
        let Some(lane) = state.lane.clone() else {
            return;
        };
        let progress = ((now - state.since) / 0.16).clamp(0., 1.) as f32;
        let offset = -side.inward() * layout.depth() * (1. - progress).powi(3);
        let on = |p: Pos2| state.screens.iter().find(|s| s.work.contains(p));
        let scale = on(layout.rect.center()).map_or(1., |s| s.scale);
        let id = egui::ViewportId::from_hash_of("edge-strip");
        let builder = overlay(root, id, layout.rect, scale, "가장자리 탭");
        root.show_viewport_immediate(id, builder, |ctx, _| {
            native::place(ctx, layout.rect);
            state.strip_hwnd = crate::win_style::hwnd(ctx);
            let scale = ctx.pixels_per_point();
            let painter = ctx.layer_painter(egui::LayerId::background());
            let wheel = ctx.input(|i| i.raw_scroll_delta.y + i.raw_scroll_delta.x);
            if wheel != 0. && max_scroll > 0 && state.drag.is_none() {
                state.scroll = state
                    .scroll
                    .saturating_add_signed(if wheel > 0. { -1 } else { 1 })
                    .min(max_scroll);
                state.reveal = Reveal::default();
            }
            for (k, &i) in ids.iter().enumerate() {
                let r = layout.slot(k);
                let start = ctx.animate_value_with_time(
                    egui::Id::new(("edge-slot", &lane.monitor, side as u8, i)),
                    k as f32,
                    0.13,
                );
                let shift = side.along((start - k as f32) * layout.step);
                let local = Rect::from_min_size(
                    ((r.min - layout.rect.min + shift + offset) / scale).to_pos2(),
                    r.size() / scale,
                );
                if state.drag.as_ref().is_some_and(|d| d.started && d.id == i) {
                    painter.rect_filled(local, 4., egui::Color32::from_black_alpha(65));
                } else {
                    let n = &self.data.notes[i];
                    settings::paint_tab(
                        &painter,
                        local,
                        n.color,
                        &n.title,
                        cfg.show_title,
                        state.revealed(i)
                            || self.studio.windows[&i].stay.out
                            || contains_pixel(r, p),
                    );
                }
            }
            if state.drag.is_none() {
                let press = ctx.input(|v| {
                    v.pointer
                        .primary_pressed()
                        .then(|| v.pointer.press_origin())
                        .flatten()
                });
                if let (Some(at), Some(owner)) = (press, state.strip_hwnd) {
                    let pos = layout.rect.min + at.to_vec2() * scale;
                    if let Some(id) = ids
                        .iter()
                        .enumerate()
                        .find_map(|(k, &id)| contains_pixel(layout.slot(k), pos).then_some(id))
                    {
                        state.drag = Some(TabDrag {
                            id,
                            source: lane.clone(),
                            origin: pos,
                            started: false,
                            owner,
                        });
                    }
                }
            }
        });
        if let Some(d) = state.drag.as_ref().filter(|d| d.started) {
            let rect = Rect::from_center_size(p, layout.size);
            let scale = scale_near(&state.screens, rect);
            let id = egui::ViewportId::from_hash_of("edge-carry");
            let builder = overlay(root, id, rect, scale, "탭 이동").with_mouse_passthrough(true);
            root.show_viewport_immediate(id, builder, |ctx, _| {
                native::place(ctx, rect);
                let n = &self.data.notes[d.id];
                settings::paint_tab(
                    &ctx.layer_painter(egui::LayerId::background()),
                    ctx.screen_rect(),
                    n.color,
                    &n.title,
                    cfg.show_title,
                    true,
                );
            });
        }
    }
}

/// The scale of the monitor that has most of `r`: as Windows takes it for a
/// window there, also over the taskbar.
fn scale_near(screens: &[Screen], r: Rect) -> f32 {
    let share = |s: &Screen| {
        let both = s.full.intersect(r);
        if both.is_positive() {
            both.area()
        } else {
            -s.full.distance_to_pos(r.center())
        }
    };
    screens
        .iter()
        .max_by(|a, b| share(a).total_cmp(&share(b)))
        .map_or(1., |s| s.scale)
}
/// A window for `r` (pixels) on a monitor of this scale; `native::place`
/// then keeps it there to the pixel.
impl Runtime {
    /// A passive viewport stays visible between memo windows without
    /// taking the mouse capture or obstructing the insertion marker.
    pub(super) fn show_tab_drag(
        &self,
        root: &egui::Context,
        p: Pos2,
        color: egui::Color32,
        label: &str,
    ) {
        let screen = self.screens.iter().find(|s| s.full.contains(p));
        let dpi = screen.map_or_else(|| root.pixels_per_point() / root.zoom_factor(), |s| s.scale);
        let scale = dpi * root.zoom_factor();
        let size = Vec2::new(136., 30.) * scale;
        let mut at = p + Vec2::new(12., 16.) * scale;
        if let Some(s) = screen {
            if at.x + size.x > s.full.right() {
                at.x = p.x - size.x - 12. * scale;
            }
            if at.y + size.y > s.full.bottom() {
                at.y = p.y - size.y - 16. * scale;
            }
        }
        let rect = Rect::from_min_size(at, size);
        let id = egui::ViewportId::from_hash_of("memo-tab-preview");
        let builder = overlay(root, id, rect, dpi, "본문 탭 이동").with_mouse_passthrough(true);
        root.show_viewport_immediate(id, builder, |ctx, _| {
            native::place(ctx, rect);
            settings::paint_tab(
                &ctx.layer_painter(egui::LayerId::background()),
                ctx.screen_rect(),
                color,
                label,
                true,
                true,
            );
        });
    }
}

/// Locate a detached, click-through notice. Only a maximized window
/// may need the last resort, a strip over the bottom chrome.
fn notice_rect(owner: Rect, work: Rect, size: Vec2, gap: f32) -> Rect {
    let x = (owner.center().x - size.x * 0.5)
        .clamp(work.left(), (work.right() - size.x).max(work.left()));
    let y = (owner.bottom() - size.y).clamp(work.top(), (work.bottom() - size.y).max(work.top()));
    let at = if owner.bottom() + gap + size.y <= work.bottom() {
        egui::pos2(x, owner.bottom() + gap)
    } else if owner.right() + gap + size.x <= work.right() {
        egui::pos2(owner.right() + gap, y)
    } else if owner.left() - gap - size.x >= work.left() {
        egui::pos2(owner.left() - gap - size.x, y)
    } else if owner.top() - gap - size.y >= work.top() {
        egui::pos2(x, owner.top() - gap - size.y)
    } else {
        egui::pos2(x, y)
    };
    Rect::from_min_size(at, size)
}

pub(super) fn memo_notice(ctx: &egui::Context, text: &str) {
    let Some(owner) = crate::win_style::window_rect(ctx) else {
        return;
    };
    let Some(screen) = crate::native_window::screen_at(owner.center()) else {
        return;
    };
    let scale = screen.scale * ctx.zoom_factor();
    let max_w = (owner.width().min(screen.work.width()) / scale).clamp(60., 420.);
    let font = egui::FontId::proportional(13.);
    let ink = egui::Color32::WHITE;
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, ink);
    job.wrap.max_width = max_w - 24.;
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = ctx.fonts(|f| f.layout_job(job));
    let size = Vec2::new(galley.size().x + 24., 28.) * scale;
    let rect = notice_rect(owner, screen.work, size, 5. * scale);
    let id = egui::ViewportId::from_hash_of(("memo-notice", ctx.viewport_id()));
    let builder =
        overlay(ctx, id, rect, screen.scale, "메모 작업 안내").with_mouse_passthrough(true);
    ctx.show_viewport_immediate(id, builder, |child, _| {
        native::place(child, rect);
        let painter = child.layer_painter(egui::LayerId::background());
        let r = child.screen_rect();
        painter.rect_filled(r, 10., egui::Color32::from_rgb(42, 43, 47));
        painter.galley(r.center() - galley.size() * 0.5, galley.clone(), ink);
    });
}

#[test]
fn notice_stays_outside_the_sticker_at_screen_edges() {
    let work = Rect::from_min_size(egui::pos2(-1200., 0.), Vec2::new(1200., 900.));
    for left in [-1200., -750., -320.] {
        for top in [0., 320., 570.] {
            let owner = Rect::from_min_size(egui::pos2(left, top), Vec2::new(320., 330.));
            let r = notice_rect(owner, work, Vec2::new(200., 28.), 5.);
            assert!(work.contains_rect(r) && !owner.intersects(r));
            if top == 0. {
                assert!(r.top() > owner.bottom());
            }
        }
    }
}

fn overlay(
    ctx: &egui::Context,
    id: egui::ViewportId,
    r: Rect,
    scale: f32,
    title: &str,
) -> egui::ViewportBuilder {
    let size = r.size() / (scale * ctx.zoom_factor());
    crate::native_window::put(ctx, id, r.min, Some(size));
    small_window(title)
}
fn small_window(title: &str) -> egui::ViewportBuilder {
    egui::ViewportBuilder::default()
        .with_title(title)
        .with_active(false)
        .with_taskbar(false)
        .with_decorations(false)
        .with_resizable(false)
        .with_transparent(true)
        .with_window_level(egui::WindowLevel::AlwaysOnTop)
}
