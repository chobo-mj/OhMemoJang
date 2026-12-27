//! Dock membership belongs to the saved window. A single transient strip
//! and at most one revealed sticker belong to the current workspace.
mod native;
pub(super) use native::place as place_revealed;
pub(crate) use native::screens;
mod settings;
#[cfg(test)]
mod tests;
use super::{Mode, StickerDrag, Window};
use crate::App;
use eframe::egui::{self, Pos2, Rect, Vec2};
use serde::{Deserialize, Serialize};
pub use settings::Settings;
use std::{collections::BTreeMap, sync::mpsc, time::Duration};

const CORNER: f32 = 60.;
const LEAVE: f64 = 0.48;
const REVEAL: f64 = 0.095;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
enum Side {
    Left,
    Right,
    Top,
    Bottom,
}
impl Side {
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
}

impl Window {
    pub(super) fn on_desktop(&self) -> bool {
        self.open && self.dock.is_none()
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
        if self.dock.is_none() {
            return;
        }
        if restore {
            self.end_preview();
            self.place = self.last_pos;
            self.fit_place = true;
            self.center = self.place.is_none();
        }
        self.dock = None;
        self.edge_preview = None;
        self.edge_busy = false;
        self.edge_placement = None;
    }
}

/// A monitor; `work` is its area without the taskbar, in physical pixels.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Screen {
    id: String,
    pub(crate) work: Rect,
    pub(crate) scale: f32,
    pub(crate) primary: bool,
}

// Win32 screen rectangles exclude their right and bottom edges. In particular
// the first pixel of a gap belongs to neither tab.
fn contains_pixel(r: Rect, p: Pos2) -> bool {
    r.contains(p) && p.x < r.right() && p.y < r.bottom()
}

impl Screen {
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
            w.dock = Some(Dock {
                monitor: lane.monitor.clone(),
                side: lane.side,
                order,
                restore,
            });
        }
    }
    crate::storage::INPUT.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Keep existing tabs first, then each displaced lane in its original order.
/// Never leave a memo in a lane with no usable pixel between the corners.
fn recover_lanes(
    windows: &mut BTreeMap<usize, Window>,
    screens: &[Screen],
    preferred: Option<usize>,
) {
    let mut moved = BTreeMap::<Lane, Vec<_>>::new();
    for (&id, w) in windows.iter_mut() {
        let Some(d) = &w.dock else { continue };
        let usable = |s: &Screen| d.side.axis(s.work.max) - d.side.axis(s.work.min) > 2. * CORNER;
        if screens.iter().any(|s| s.id == d.monitor && usable(s)) {
            continue;
        }
        if let Some(s) = preferred
            .and_then(|i| screens.get(i))
            .filter(|s| usable(s))
            .or_else(|| screens.iter().find(|s| usable(s)))
        {
            moved
                .entry(s.key(d.side))
                .or_default()
                .push((d.monitor.clone(), d.order, id));
        } else {
            w.leave_edge(true);
        }
    }
    for (lane, mut incoming) in moved {
        incoming.sort_unstable();
        let existing = group(windows, &lane, None);
        for (order, id) in existing
            .into_iter()
            .chain(incoming.into_iter().map(|(_, _, i)| i))
            .enumerate()
        {
            if let Some(d) = windows.get_mut(&id).and_then(|w| w.dock.as_mut()) {
                d.monitor.clone_from(&lane.monitor);
                d.order = order;
            }
        }
        crate::storage::INPUT.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

#[derive(Default)]
struct Reveal {
    pending: Option<(usize, f64)>,
    current: Option<usize>,
    touched: f64,
}
impl Reveal {
    fn update(&mut self, hover: Option<usize>, hold: bool, now: f64) {
        if hold {
            self.touched = now;
            self.pending = None;
            return;
        }
        if self.pending.map(|p| p.0) != hover {
            self.pending = hover.map(|id| (id, now));
        }
        if let Some((id, since)) = self.pending {
            if self.current.is_some() || now - since >= REVEAL {
                self.current = Some(id);
                self.touched = now;
            }
        }
        if now - self.touched >= LEAVE {
            self.current = None;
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
    drag: Option<TabDrag>,
    scroll: usize,
    blocked_at: Option<Pos2>,
    pointer: Option<Pos2>,
    strip_hwnd: Option<isize>,
    last_layout: Option<Settings>,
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
    fn refresh(&mut self, now: f64, settings: Settings) {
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
        if self.checked.is_none_or(|t| now - t >= 2.) {
            self.checked = Some(now);
            let screens = native::screens();
            if !screens.is_empty() && self.screens != screens {
                self.suspend();
                self.screens = screens;
                self.watcher = None;
            }
        }
    }
    fn watch(&mut self, ctx: &egui::Context, reach: u8) {
        // Only a small cursor sampler is active while the strip sleeps.
        // It never reads note content or mutates a window from its thread.
        if self.watcher.is_none() {
            let screens = self.screens.clone();
            let (tx, rx) = mpsc::channel();
            if std::thread::Builder::new()
                .name("edge-wake".into())
                .spawn(move || {
                    let mut previous = None;
                    let mut was_inside = false;
                    while let Err(mpsc::RecvTimeoutError::Timeout) =
                        rx.recv_timeout(Duration::from_millis(32))
                    {
                        let pos = crate::system::cursor_pos();
                        if previous != pos {
                            previous = pos;
                            let inside = pos.is_some_and(|(x, y)| {
                                let p = Pos2::new(x as f32, y as f32);
                                screens.iter().any(|s| s.zone(p, reach.into()).is_some())
                            });
                            // Report departure too: re-entering at the exact same
                            // pixel after a blocked click is a fresh visit.
                            if inside || was_inside {
                                crate::wake::now();
                            }
                            was_inside = inside;
                        }
                    }
                })
                .is_ok()
            {
                self.watcher = Some(tx);
            }
        }
        ctx.request_repaint_after(if self.watcher.is_some() {
            Duration::from_secs(2)
        } else {
            Duration::from_millis(50)
        });
    }
}

impl App {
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
        let screens = native::screens();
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
            commit(&mut self.studio.windows, d.note, &lane, usize::MAX);
            self.studio.edge.dismiss();
            self.studio.edge.blocked_at = Some(p);
            true
        } else {
            w.leave_edge(false);
            false
        }
    }
    pub(super) fn dock_on_arrange_monitor(&mut self, w: &mut Window, ctx: &egui::Context) {
        let screens = native::screens();
        let area = self.arrange_area(ctx);
        let center = area.center() * ctx.pixels_per_point();
        if let Some(s) = screens
            .iter()
            .find(|s| s.work.contains(center))
            .or(screens.first())
        {
            let lane = s.key(Side::Right);
            let order = group(&self.studio.windows, &lane, None)
                .last()
                .and_then(|id| self.studio.windows[id].dock.as_ref())
                .map_or(0, |d| d.order.saturating_add(1));
            w.dock = Some(Dock {
                monitor: s.id.clone(),
                side: lane.side,
                order,
                restore: w.last_pos.map(|p| [p.x.round() as i32, p.y.round() as i32]),
            });
            w.edge_busy = false;
            self.studio.edge.dismiss();
            ctx.request_repaint();
        }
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
            let eligible = cfg.enabled
                && w.open
                && w.mode != Mode::Editor
                && note.is_some_and(|n| !n.topmost && !n.locked);
            if !eligible {
                w.leave_edge(!cfg.enabled || !w.open || w.edge_preview.is_none());
                if cfg.enabled && w.open && note.is_some_and(|n| n.topmost && !n.locked) {
                    // Also handle pinning a folded tab via the main shortcut.
                    w.sticker();
                }
            } else {
                any = true;
            }
        }
        if cfg.enabled && self.studio.drag.is_some() {
            self.edge_drop_hint(root, &mut state);
        }
        if !any {
            if self.studio.drag.is_some() && cfg.enabled {
                state.dismiss();
                state.watcher = None;
                self.studio.edge = state;
            }
            return;
        }
        let now = root.input(|v| v.time);
        state.refresh(now, cfg);
        if state.screens.is_empty() {
            // A failed initial enumeration must never strand invisible notes.
            for w in self.studio.windows.values_mut() {
                w.leave_edge(true);
            }
            return;
        }
        recover_lanes(
            &mut self.studio.windows,
            &state.screens,
            self.desktop.arrange_monitor,
        );
        state.watch(root, cfg.wake_px);
        let p = crate::system::cursor_pos().map(|(x, y)| egui::pos2(x as f32, y as f32));
        if let Some(p) = p {
            let sample = Pointer {
                pos: p,
                down: crate::system::left_button_down(),
                hit: native::under_pointer(p),
            };
            self.edge_input(root, &mut state, now, sample);
        } else {
            // Windows may briefly deny access to the pointer (e.g. UAC).
            // Do not destroy the owner of a menu or an in-progress edit.
            state.suspend();
            state.pointer = None;
        }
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
        state.refresh(now, cfg);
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
        let builder = overlay(ctx, rect, "가장자리로 숨기기").with_mouse_passthrough(true);
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("edge-drop-hint"),
            builder,
            |ctx, _| {
                native::place(ctx, rect);
                settings::paint_tab(
                    &ctx.layer_painter(egui::LayerId::background()),
                    ctx.screen_rect(),
                    note.color,
                    &note.title,
                    cfg.show_title,
                    true,
                );
            },
        );
    }

    fn edge_modal(&self) -> bool {
        self.studio
            .windows
            .values()
            .any(|w| w.open && (w.menu.is_some() || w.help))
            || self.desktop.project_popup
            || self.desktop.schedule.is_some()
            || self.desktop.reminder_target.is_some()
            || self.desktop.purge_target.is_some()
            || self.desktop.lock_target.is_some()
            || self.extra.picker.is_some()
            || self.extra.completion_scope.is_some()
            || self.studio.font_dialog.is_some()
            || self.desktop.monitor_pick
            || self.desktop.size_probe
            || self.desktop.swatch_probe
            || self.desktop.title_probe
            || (self.desktop.popup
                && self
                    .alarms
                    .due
                    .iter()
                    .any(|i| !self.alarms.toasted.contains(i)))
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

    fn edge_input(&mut self, root: &egui::Context, state: &mut Runtime, now: f64, sample: Pointer) {
        let cfg = self.desktop.edge;
        let Pointer { pos: p, down, hit } = sample;
        let modal = self.edge_modal();
        let body = state
            .reveal
            .current
            .and_then(|i| self.studio.windows.get(&i))
            .filter(|w| w.open && w.dock.is_some());
        if state.reveal.current.is_some() && body.is_none() {
            state.reveal = Reveal::default();
        }
        let over_body = body.is_some_and(|w| hit.is_some() && w.hwnd == hit);
        let busy = body.is_some_and(|w| w.edge_busy);
        let carrying = self.studio.drag.is_some() || self.drag.is_some();
        let blocked = modal
            || carrying
            || (state.drag.is_none() && (state.main_blocked || state.main_hovered || down));
        let wake = target(&state.screens, p, cfg.wake_px);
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
            state.reveal.update(None, true, now);
            state.touched = now;
            return;
        }
        // A preview under an empty part of the band must not wake a new
        // strip, but simply passing over it should not dismiss an active one.
        if (state.main_blocked || (state.main_hovered && state.lane.is_none()))
            && state.drag.is_none()
        {
            state.suspend();
            state.reveal.update(None, over_body, now);
            if state.reveal.current.is_some() {
                root.request_repaint_after(Duration::from_millis(65));
            }
            return;
        }
        if state.drag.is_none() && !blocked && moved && state.blocked_at.is_none() && !over_body {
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
            && now - state.since >= 0.1
        {
            shown
                .iter()
                .enumerate()
                .find_map(|(k, &id)| contains_pixel(layout.slot(k), p).then_some(id))
        } else {
            None
        };
        let hold = over_body || (down && state.reveal.current.is_some() && state.drag.is_none());
        let old = state.reveal.current;
        state.reveal.update(hover, hold, now);
        if state.reveal.current != old {
            if let Some(id) = state.reveal.current {
                if let (Some(k), Some(w)) = (
                    shown.iter().position(|&n| n == id),
                    self.studio.windows.get_mut(&id),
                ) {
                    w.begin_preview();
                    let scale = s.scale * root.zoom_factor();
                    let at = layout.body(k, w.sticker_size * scale, s.work) / scale;
                    w.edge_placement =
                        Some(Rect::from_min_size(at * scale, w.sticker_size * scale));
                    w.place = Some(at);
                    w.center = false;
                    w.reopening = false;
                    w.focus = false;
                    w.fit_place = false;
                    w.applied = None;
                    w.edge_busy = false;
                }
            }
        }
        if layout.keeps_open(s.work, p, cfg.wake_px)
            || over_body
            || state.drag.is_some()
            || state.reveal.current.is_some()
        {
            state.touched = now;
        }
        if now - state.touched >= LEAVE {
            state.dismiss();
            return;
        }
        self.paint_strip(root, state, &layout, shown, max_scroll, p, now);
        root.request_repaint_after(Duration::from_millis(
            if state.drag.is_some()
                || now - state.since < 0.2
                || state.reveal.pending.map(|a| a.0) != state.reveal.current
            {
                16
            } else {
                65
            },
        ));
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
        let builder = overlay(root, layout.rect, "가장자리 탭");
        let id = egui::ViewportId::from_hash_of("edge-strip");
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
                        state.revealed(i) || contains_pixel(r, p),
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
            let builder = overlay(root, rect, "탭 이동").with_mouse_passthrough(true);
            root.show_viewport_immediate(
                egui::ViewportId::from_hash_of("edge-carry"),
                builder,
                |ctx, _| {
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
                },
            );
        }
    }
}

fn overlay(ctx: &egui::Context, r: Rect, title: &str) -> egui::ViewportBuilder {
    let scale = ctx.pixels_per_point();
    egui::ViewportBuilder::default()
        .with_title(title)
        .with_position(r.min / scale)
        .with_inner_size(r.size() / scale)
        .with_active(false)
        .with_taskbar(false)
        .with_decorations(false)
        .with_resizable(false)
        .with_transparent(true)
        .with_window_level(egui::WindowLevel::AlwaysOnTop)
}
