//! Calendar, notebook and folders can share a left or right edge in tab mode.
//! When a panel is assigned to an edge, no memo
//! hides there then. Hidden, such a window does not exist. A tab of its own
//! brings it out beside itself; it goes back once nobody uses it.
use super::settings::{ink_on, paint_tab};
use super::{
    contains_pixel, native, overlay, scale_near, small_window, usable_screens, Lane, Layout,
    Pointer, Relaxed, Runtime, Screen, Settings, Side, CORNER, LEAVE,
};
use crate::calendar_dock::DockState;
use crate::icons::{self, Icon};
use crate::App;
use eframe::egui::{self, Color32, Pos2, Rect, Vec2, ViewportId};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// The tab is seen this long before it opens, unless "나오는 시간" is 0.
const SEEN: f64 = 0.1;
/// So many pixels its bar has to be dragged before the window goes along.
const BAR: f32 = 32.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Panel {
    Calendar,
    Notebook,
    Folders,
}
impl Panel {
    pub(crate) const ALL: [Self; 3] = [Self::Calendar, Self::Notebook, Self::Folders];
    pub(crate) fn name(self) -> &'static str {
        ["캘린더", "수첩", "폴더"][self as usize]
    }
    /// With the object particle.
    fn object(self) -> &'static str {
        ["캘린더를", "수첩을", "폴더를"][self as usize]
    }
    pub(crate) fn icon(self) -> Icon {
        [Icon::Calendar, Icon::Book, Icon::Folder][self as usize]
    }
    pub(crate) fn viewport(self) -> ViewportId {
        match self {
            Self::Calendar => ViewportId::from_hash_of("calendar"),
            Self::Notebook => crate::project_dock::viewport(),
            Self::Folders => ViewportId::from_hash_of("edge-folders"),
        }
    }
    /// The size of its window the first time, and the least, in points.
    pub(crate) fn sizes(self) -> (Vec2, Vec2) {
        match self {
            Self::Calendar => (Vec2::new(860., 720.), Vec2::new(480., 420.)),
            Self::Folders => (Vec2::new(340., 560.), Vec2::new(230., 200.)),
            Self::Notebook => (Vec2::new(390., 610.), Vec2::new(320., 400.)),
        }
    }
}

/// Where a panel hides, and how large it is when it comes out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Place {
    monitor: String,
    side: Side,
    /// How far along the edge its tab is, from 0 to 1.
    #[serde(default, deserialize_with = "crate::storage::lenient")]
    along: f32,
    /// In points.
    #[serde(default, deserialize_with = "crate::storage::lenient")]
    size: Option<[f32; 2]>,
    /// How far above its tab the window begins, in points.
    #[serde(default, deserialize_with = "crate::storage::lenient")]
    above: f32,
    /// It was open when it was put here: taken away from here, it is again.
    #[serde(default, deserialize_with = "crate::storage::lenient")]
    open: bool,
}

/// Slots saved when a panel leaves an edge, indexed by its monitor and side.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct SavedSlot {
    panel: Panel,
    monitor: String,
    side: Side,
    along: f32,
}

/// The places of the panels and how they come and go. Kept with the settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Panels {
    calendar: Option<Place>,
    notebook: Option<Place>,
    #[serde(skip_serializing_if = "Option::is_none")]
    folders: Option<Place>,
    #[serde(
        default,
        deserialize_with = "crate::storage::lenient_list",
        skip_serializing_if = "Vec::is_empty"
    )]
    previous: Vec<SavedSlot>,
    /// The user preference. Sharing a side suspends immediate opening without overwriting it.
    pub at_once: bool,
    /// 높이: 화면에 맞춤, else its own.
    pub full: bool,
    /// 나오는 시간 and 숨는 시간, in seconds.
    pub show_after: f32,
    pub hide_after: f32,
    /// 메모를 끌면 패널 펼치기.
    pub drag_opens: bool,
}
impl Default for Panels {
    fn default() -> Self {
        Self {
            calendar: None,
            notebook: None,
            folders: None,
            previous: Vec::new(),
            at_once: false,
            full: false,
            show_after: 0.1,
            hide_after: 0.5,
            drag_opens: true,
        }
    }
}

impl Panels {
    pub(crate) const SHOW: std::ops::RangeInclusive<f32> = 0.0..=1.;
    pub(crate) const HIDE: std::ops::RangeInclusive<f32> = 0.2..=3.;

    /// As it can be used, whatever was saved. A place that makes no sense is
    /// none: the window is an ordinary one then.
    pub(crate) fn normalized(mut self) -> Self {
        self.previous.retain(|s| {
            !s.monitor.is_empty() && s.side.vertical() && (0.0..=1.).contains(&s.along)
        });
        self.previous.truncate(Self::SAVED_SLOTS);
        let usual = Self::default();
        let within = |v: f32, range: std::ops::RangeInclusive<f32>, usual: f32| {
            if v.is_finite() {
                v.clamp(*range.start(), *range.end())
            } else {
                usual
            }
        };
        self.show_after = within(self.show_after, Self::SHOW, usual.show_after);
        self.hide_after = within(self.hide_after, Self::HIDE, usual.hide_after);
        for panel in Panel::ALL {
            let slot = self.slot(panel);
            slot.take_if(|p| p.monitor.is_empty() || !p.side.vertical());
            if let Some(p) = slot {
                p.along = within(p.along, 0.0..=1., 0.5);
                p.above = within(p.above, -4000.0..=4000., 0.);
                let good = |v: &f32| (100. ..=20_000.).contains(v);
                p.size.take_if(|s| !s.iter().all(good));
            }
        }
        self
    }
    const SAVED_SLOTS: usize = 24;
    fn remember(&mut self, panel: Panel) {
        let Some(p) = self.place(panel) else { return };
        let saved = SavedSlot {
            panel,
            monitor: p.monitor.clone(),
            side: p.side,
            along: p.along,
        };
        self.previous
            .retain(|s| s.panel != panel || s.monitor != saved.monitor || s.side != saved.side);
        if saved.along != 0.5 {
            self.previous.insert(0, saved);
            self.previous.truncate(Self::SAVED_SLOTS);
        }
    }

    fn slot(&mut self, panel: Panel) -> &mut Option<Place> {
        match panel {
            Panel::Calendar => &mut self.calendar,
            Panel::Notebook => &mut self.notebook,
            Panel::Folders => &mut self.folders,
        }
    }
    fn place(&self, panel: Panel) -> Option<&Place> {
        match panel {
            Panel::Calendar => self.calendar.as_ref(),
            Panel::Notebook => self.notebook.as_ref(),
            Panel::Folders => self.folders.as_ref(),
        }
    }
    /// One of them has a place at an edge.
    pub(super) fn any(&self) -> bool {
        Panel::ALL.into_iter().any(|p| self.place(p).is_some())
    }
    pub(super) fn same_edges(&self, other: &Self) -> bool {
        Panel::ALL.into_iter().all(|p| {
            fn edge(p: Option<&Place>) -> Option<(&str, Side)> {
                p.map(|p| (&*p.monitor, p.side))
            }
            edge(self.place(p)) == edge(other.place(p))
        })
    }

    /// Resolve actual monitors first: an old device name and its current id
    /// may refer to the same side. A missing monitor borrows another one.
    pub(super) fn mark(&self, screens: &mut [Screen]) {
        for s in screens.iter_mut() {
            s.panel = Default::default();
        }
        for panel in Panel::ALL {
            let Some(p) = self.place(panel) else { continue };
            if !p.side.vertical() {
                continue;
            }
            let home = |s: &Screen| s.id == p.monitor || s.name == p.monitor;
            let target = screens
                .iter_mut()
                .filter(|s| s.long_enough(p.side))
                .min_by_key(|s| (!home(s), !s.primary));
            if let Some(s) = target {
                let guest = !home(s);
                s.panel[p.side as usize].push((panel, guest));
            }
        }
    }

    pub(super) fn shared(screens: &[Screen]) -> bool {
        screens
            .iter()
            .any(|s| s.panel.iter().any(|peers| peers.len() > 1))
    }

    pub(super) fn opens_immediately(&self, screens: &[Screen]) -> bool {
        self.at_once && !Self::shared(screens)
    }
}

impl Screen {
    pub(super) fn side_of(&self, panel: Panel) -> Option<Side> {
        let here = |side: &Side| self.panel[*side as usize].iter().any(|p| p.0 == panel);
        Side::ALL.into_iter().find(here)
    }
    /// The side with a panel that the pointer has come to.
    pub(super) fn panel_zone(&self, p: Pos2, reach: f32) -> Option<Side> {
        let r = self.work;
        let up = (p.y - r.top()).min(r.bottom() - 1. - p.y);
        if !contains_pixel(r, p) || up < CORNER {
            return None;
        }
        [Side::Left, Side::Right]
            .into_iter()
            .find(|&side| !self.panel[side as usize].is_empty() && self.gap(side, p) < reach)
    }
    /// Pixels between a point on this monitor and its left or right side.
    fn gap(&self, side: Side, p: Pos2) -> f32 {
        if side == Side::Left {
            p.x - self.work.left()
        } else {
            self.work.right() - 1. - p.x
        }
    }
    /// Where the tab of a panel is, `along` from 0 to 1.
    pub(super) fn tab(&self, side: Side, along: f32, cfg: Settings, zoom: f32) -> Option<Rect> {
        let tab = Layout::new(self, side, cfg, 1, zoom)?.slot(0);
        Some(tab.translate(side.along((self.travel(side, tab) * along).round())))
    }
    /// The same physical rectangle is used for painting, hover, drops and
    /// window placement. Keep preferred positions intact when neighbours move.
    pub(super) fn panel_tab(
        &self,
        side: Side,
        panel: Panel,
        along: f32,
        panels: &Panels,
        cfg: Settings,
        zoom: f32,
    ) -> Option<Rect> {
        let peers = &self.panel[side as usize];
        if peers.is_empty() || (peers.len() == 1 && peers[0].0 == panel) {
            return self.tab(side, along, cfg, zoom);
        }
        // Include an incoming tab in the preview even before its place is saved.
        let mut order: Vec<_> = peers
            .iter()
            .filter(|p| p.0 != panel)
            .map(|&(p, _)| (p, panels.place(p).map_or(0.5, |p| p.along)))
            .collect();
        order.push((panel, along));
        order.sort_by(|a, b| {
            a.1.total_cmp(&b.1)
                .then((a.0 as usize).cmp(&(b.0 as usize)))
        });
        let n = order.len();
        let layout = Layout::new(self, side, cfg, n, zoom)?;
        let mut tab = layout.slot(0);
        let span = self.work.height() - 2. * CORNER;
        let step = if layout.count < n {
            let step = (span / n as f32).floor();
            tab.max.y = tab.top() + step;
            step
        } else {
            layout.step
        };
        let travel = (span - tab.height()).max(0.);
        // Subtract the minimum spacing first. Ordered offsets then represent
        // every valid layout. Pool conflicting neighbours at their mean, so
        // equal preferences straddle the centre instead of pushing downwards.
        let mut blocks: Vec<(f32, usize)> = Vec::with_capacity(n);
        for (i, &(_, preferred)) in order.iter().enumerate() {
            let mut sum = preferred * travel - i as f32 * step;
            let mut count = 1;
            while let Some(&(prev, len)) = blocks.last() {
                if prev * count as f32 <= sum * len as f32 {
                    break;
                }
                blocks.pop();
                sum += prev;
                count += len;
            }
            blocks.push((sum, count));
        }
        let limit = (travel - (n - 1) as f32 * step).max(0.);
        let index = order.iter().position(|&(p, _)| p == panel)?;
        let mut end = 0;
        for (sum, count) in blocks {
            end += count;
            if index < end {
                let offset = (sum / count as f32).clamp(0., limit).round();
                return Some(tab.translate(Vec2::new(0., offset + index as f32 * step)));
            }
        }
        None
    }

    /// Freeze the slots on the screen at drag start. A stored preference of
    /// 0.5 can refer to three different physical positions on a shared side.
    fn pin_slots(
        &self,
        side: Side,
        panels: &mut Panels,
        cfg: Settings,
        zoom: f32,
    ) -> Vec<(Panel, Rect)> {
        let slots: Vec<_> = self.panel[side as usize]
            .iter()
            .filter_map(|&(panel, _)| {
                let along = panels.place(panel)?.along;
                Some((
                    panel,
                    self.panel_tab(side, panel, along, panels, cfg, zoom)?,
                ))
            })
            .collect();
        for &(panel, tab) in &slots {
            if let Some(place) = panels.slot(panel) {
                let travel = self.travel(side, tab);
                if travel > 0. {
                    place.along = ((tab.top() - self.work.top() - CORNER) / travel).clamp(0., 1.);
                }
            }
        }
        slots
    }
    /// How far such a tab can be moved.
    fn travel(&self, side: Side, tab: Rect) -> f32 {
        let span = side.axis(self.work.max) - side.axis(self.work.min) - 2. * CORNER;
        (span - side.axis(tab.size().to_pos2())).max(0.)
    }
}

/// How the window of a panel was made, and what Windows was told since: some
/// of it cannot be changed without making the window anew.
#[derive(Default)]
pub(crate) struct Made {
    pass: Option<u64>,
    taskbar: bool,
    shown: bool,
}
impl Made {
    /// Call it once a frame while the window is there. `tab`: it is at an
    /// edge, and not in the taskbar. Returns whether the window is new.
    pub fn look(&mut self, root: &egui::Context, tab: bool) -> bool {
        let pass = root.cumulative_pass_nr_for(ViewportId::ROOT);
        let new = self
            .pass
            .replace(pass)
            .is_none_or(|last| pass > last + 1 || pass < last);
        if new {
            (self.taskbar, self.shown) = (!tab, !tab);
        }
        new
    }
    pub fn taskbar(&self) -> bool {
        self.taskbar
    }
    /// The window is an ordinary one again.
    pub fn show_in_taskbar(&mut self, ctx: &egui::Context) {
        if let Some(hwnd) = crate::win_style::hwnd(ctx).filter(|_| !self.shown) {
            crate::win_style::taskbar_button(hwnd, true);
            self.shown = true;
        }
    }
}

/// A panel's window while it is out.
#[derive(Clone, Default)]
struct Out {
    /// Opened by a command, not by the pointer: it has the keyboard, and
    /// stays until another window has it.
    asked: bool,
    /// It has had the pointer or the keyboard since.
    used: bool,
    /// 열어 두기.
    keep: bool,
    /// Since when nobody uses it.
    idle: Option<f64>,
    /// What it told when it was drawn last: something of it is open or being
    /// written in, and there is something Escape closes first.
    busy: bool,
    inner: bool,
    hwnd: Option<isize>,
    /// The window that had the keyboard before.
    back: Option<isize>,
    /// Where it was put: pixels, and its size in points.
    put: Option<(Pos2, Vec2)>,
}

#[derive(Clone, Copy)]
struct Tab {
    since: f64,
    touched: f64,
    /// Since when the pointer rests where that opens the window.
    rests: Option<f64>,
    hwnd: Option<isize>,
    /// Where its window was put.
    put: Option<Rect>,
}

/// A panel on its way to another place, held by its tab or by its bar.
#[derive(Clone, Copy)]
struct Carry {
    panel: Panel,
    origin: Pos2,
    /// By its bar: that is pressed for other reasons, too, and has to be
    /// dragged a little way.
    bar: bool,
    /// Fraction of the tab height grabbed, also valid at another DPI.
    grab: f32,
    swap: Option<Panel>,
    started: bool,
    owner: Option<isize>,
}

/// What the panels do, only while the program runs.
#[derive(Default)]
pub(super) struct Run {
    out: [Out; Panel::ALL.len()],
    tab: [Option<Tab>; Panel::ALL.len()],
    carry: Option<Carry>,
    /// Whether each has an edge now; `None`: not looked at yet.
    at: [Option<bool>; Panel::ALL.len()],
    pointer: Option<Pos2>,
    blocked_at: Option<Pos2>,
    /// The pointer lay still on something until now.
    still: bool,
    /// Where the message about one that has just hidden is shown.
    said: Option<(String, Rect, f32)>,
}

/// Where a panel's window is at its edge.
#[derive(Clone, Copy)]
pub(crate) struct Spot {
    /// The sides that cannot be pulled, as for `win_style::resize_edges`.
    pub fixed: u8,
    /// The least size it can be pulled to: less on a small monitor.
    pub least: Vec2,
    size: Vec2,
    beside: Beside,
}

/// What the place of a window beside its tab depends on.
#[derive(Clone, Copy)]
pub(super) struct Beside {
    tab: Rect,
    side: Side,
    work: Rect,
    /// Pixels in a point.
    scale: f32,
    /// As high as the work area.
    full: bool,
}
impl Beside {
    /// What there is for the window, in points.
    fn room(&self) -> Vec2 {
        (self.work.size() - Vec2::new(self.tab.width(), 0.)) / self.scale
    }
    /// Where the window goes, and its size in points.
    pub(super) fn window(&self, panel: Panel, place: &Place) -> (Pos2, Vec2) {
        let (usual, least) = panel.sizes();
        let room = self.room();
        let mut size = place.size.map_or(usual, Vec2::from).max(least);
        if self.full {
            size.y = room.y;
        }
        let size = size.min(room);
        let left = match self.side {
            Side::Left => self.tab.right(),
            _ => self.tab.left() - (size.x * self.scale).round(),
        };
        let lowest = self.work.bottom() - (size.y * self.scale).round();
        let top = (self.tab.top() - place.above * self.scale).round();
        let at = Pos2::new(left, top.min(lowest).max(self.work.top()));
        (at, size)
    }
    /// The user has pulled it to this size, and its top is there now.
    pub(super) fn pulled(&self, panel: Panel, place: &mut Place, size: Vec2, top: Option<f32>) {
        let own = place.size.map_or(panel.sizes().0.y, |s| s[1]);
        place.size = Some([size.x, if self.full { own } else { size.y }]);
        if let Some(top) = top.filter(|_| !self.full) {
            place.above = (self.tab.top() - top) / self.scale;
        }
    }
}

/// A button for the edges in a panel's bar was pressed.
#[derive(Clone, Copy)]
pub(crate) enum Act {
    /// With where the window is now.
    Hide(Option<Rect>),
    TakeOut,
    Keep,
    /// Its bar is dragged from this point of the desktop.
    Carry(Pos2, Option<isize>),
}

/// How a panel was before it was put at an edge.
pub struct PanelWas {
    panel: Panel,
    place: Option<Place>,
    state: Was,
}
#[derive(Clone, Copy, PartialEq)]
enum Was {
    Closed,
    Window,
    Desktop,
    Box,
}

impl Runtime {
    fn edge_of(&self, panel: Panel) -> Option<(&Screen, Side)> {
        let mut all = self.screens.iter();
        all.find_map(|s| s.side_of(panel).map(|side| (s, side)))
    }
}

/// For the settings page, and for everything that puts a panel somewhere.
impl App {
    /// The monitors, with what hides at their sides.
    pub(crate) fn edge_screens(&self) -> Vec<Screen> {
        usable_screens(&self.desktop)
    }
    /// The panel has a place at an edge, whether its monitor is there or not.
    pub(crate) fn panel_hides(&self, panel: Panel) -> bool {
        self.desktop.panels.place(panel).is_some()
    }
    /// Memos may hide there: the side is on, long enough, and has no panel.
    #[cfg(test)]
    pub(crate) fn memos_may_hide(&self, screen: &Screen, side: Side) -> bool {
        screen.takes(side)
    }
    /// Puts a panel at a side of a monitor, where it hides at once, or with
    /// `None` takes it away: then it is a window again if it was one before.
    /// An error tells why it cannot be there.
    pub(crate) fn set_panel_edge(
        &mut self,
        panel: Panel,
        at: Option<(&Screen, Side)>,
    ) -> Result<(), String> {
        let Some((screen, side)) = at else {
            let was = self.desktop.panels.place(panel).map(|p| p.open);
            if let Some(open) = was {
                let open = open || self.panel_open(panel);
                self.take_from_edge(panel);
                self.set_panel_open(panel, open);
            }
            return Ok(());
        };
        if !side.vertical() {
            return Err("왼쪽과 오른쪽에만 숨길 수 있어요".into());
        }
        // As it is now: `screen` may be from before.
        let now = self.edge_screens();
        let screen = now.iter().find(|s| s.id == screen.id).unwrap_or(screen);
        if !screen.long_enough(side) {
            return Err("여기는 너무 짧아서 숨길 수 없어요".into());
        }
        self.hide_panel_at(panel, &screen.key(side));
        Ok(())
    }

    fn hide_panel_at(&mut self, panel: Panel, lane: &Lane) {
        let state = self.panel_state(panel);
        self.desktop.panels.remember(panel);
        let old = self.desktop.panels.place(panel).cloned();
        let along = self
            .desktop
            .panels
            .previous
            .iter()
            .find(|s| s.panel == panel && s.side == lane.side && s.monitor == lane.monitor)
            .map_or(0.5, |s| s.along);
        let size = match panel {
            Panel::Calendar => self.cal.ordinary().map(|p| p.1),
            Panel::Folders => None,
            Panel::Notebook => (self.project_dock.prefs.at).map(|p| Vec2::new(p[2], p[3])),
        };
        let place = Place {
            monitor: lane.monitor.clone(),
            side: lane.side,
            along,
            size: old.as_ref().map_or(size.map(Into::into), |p| p.size),
            above: old.as_ref().map_or(0., |p| p.above),
            open: old.map_or(state != Was::Closed, |p| p.open),
        };
        *self.desktop.panels.slot(panel) = Some(place);
        match panel {
            Panel::Calendar => self.cal.leave_desktop_quietly(),
            Panel::Notebook => self.project_dock.leave_desktop_quietly(),
            Panel::Folders => (),
        }
        if self.panel_state(panel) == Was::Box {
            self.cal.state = DockState::Hidden;
        }
        self.panels_moved();
        self.hide_panel(panel);
    }
    /// The panel has no edge any more, and is a window if it is open.
    fn take_from_edge(&mut self, panel: Panel) {
        if panel == Panel::Folders {
            self.studio.folders_open = false;
        }
        self.desktop.panels.remember(panel);
        *self.desktop.panels.slot(panel) = None;
        self.panels_moved();
        self.panel_goes_home(panel);
        self.studio.edge.panels.forget(panel);
    }
    /// The edges are others now: all that goes by them hears of it at once.
    fn panels_moved(&mut self) {
        let mut state = std::mem::take(&mut self.studio.edge);
        self.edges_changed(&mut state);
        self.studio.edge = state;
    }
    fn edges_changed(&self, state: &mut Runtime) {
        state.dismiss();
        state.screens = self.edge_screens();
        state.watcher = None;
        state.last_panels.clone_from(&self.desktop.panels);
        crate::storage::INPUT.store(true, Relaxed);
        // The pictures of windows that rest are old.
        crate::lists::CHANGES.fetch_add(1, Relaxed);
    }
    fn panel_goes_home(&mut self, panel: Panel) {
        match panel {
            Panel::Calendar => self.cal.goes_home(),
            Panel::Notebook => self.project_dock.goes_home(),
            Panel::Folders => (),
        }
    }

    fn panel_state(&self, panel: Panel) -> Was {
        match panel {
            Panel::Calendar => match self.cal.state {
                DockState::Hidden => Was::Closed,
                DockState::Box => Was::Box,
                DockState::Window if self.cal.stands() => Was::Desktop,
                DockState::Window => Was::Window,
            },
            Panel::Folders => Was::Closed,
            Panel::Notebook => match &self.project_dock.prefs {
                p if !p.open => Was::Closed,
                p if p.pinned => Was::Desktop,
                _ => Was::Window,
            },
        }
    }
    /// Its window is there.
    pub(in crate::studio) fn panel_open(&self, panel: Panel) -> bool {
        match panel {
            Panel::Calendar => self.cal.state == DockState::Window,
            Panel::Notebook => self.project_dock.prefs.open,
            Panel::Folders => self.studio.folders_open,
        }
    }
    fn set_panel_open(&mut self, panel: Panel, open: bool) {
        if open == self.panel_open(panel) {
            return;
        }
        match panel {
            Panel::Calendar if open => self.cal.state = DockState::Window,
            Panel::Calendar => self.cal.hide(),
            Panel::Notebook if open => self.project_dock.prefs.open = true,
            Panel::Notebook => self.hide_project_dock(),
            Panel::Folders => self.studio.folders_open = open && self.panel_hides(panel),
        }
    }

    /// The message's 되돌리기: as it was before.
    pub(crate) fn take_back_panel(&mut self, was: PanelWas) {
        let PanelWas {
            panel,
            place,
            state,
        } = was;
        if place.is_some() {
            *self.desktop.panels.slot(panel) = place;
            self.desktop.panels = std::mem::take(&mut self.desktop.panels).normalized();
            self.panels_moved();
            return;
        }
        self.take_from_edge(panel);
        self.set_panel_open(panel, state != Was::Closed);
        match (panel, state) {
            (Panel::Calendar, Was::Box) => self.cal.state = DockState::Box,
            (Panel::Calendar, Was::Desktop) => self.cal.stand_soon(),
            (Panel::Notebook, Was::Desktop) => self.project_dock.prefs.pinned = true,
            _ => {}
        }
    }

    /// Read from a file: what hides at an edge starts hidden.
    pub(crate) fn hide_panels_at_start(&mut self) {
        for panel in Panel::ALL {
            if self.panel_hides(panel) {
                match panel {
                    Panel::Calendar => {
                        self.cal.stay_window();
                        self.cal.state = DockState::Hidden;
                    }
                    Panel::Notebook => {
                        let prefs = &mut self.project_dock.prefs;
                        (prefs.open, prefs.pinned) = (false, false);
                    }
                    Panel::Folders => self.studio.folders_open = false,
                }
            }
        }
    }
}

/// Coming out and hiding.
impl App {
    /// The sticker temporarily joins the topmost window group. Its normal
    /// window level is restored by the viewport builder when the drag ends.
    pub(in crate::studio) fn over_filing_panel(&self, note: usize) -> bool {
        self.studio.drag.as_ref().is_some_and(|d| d.note == note)
            && [Panel::Notebook, Panel::Folders].into_iter().any(|p| {
                self.panel_has_edge(p)
                    && (self.panel_open(p) || self.studio.edge.panels.tab[p as usize].is_some())
            })
    }

    /// The panel hides at an edge that is there: its window is at that edge.
    pub(crate) fn panel_has_edge(&self, panel: Panel) -> bool {
        self.panel_hides(panel) && self.studio.edge.edge_of(panel).is_some()
    }
    /// A command shows the panel: it comes out at its edge with the keyboard.
    /// `false`: it is an ordinary window.
    pub(crate) fn panel_comes_out(&mut self, panel: Panel) -> bool {
        if self.panel_hides(panel) && self.studio.edge.screens.is_empty() {
            // Before the first look at the monitors.
            self.studio.edge.screens = self.edge_screens();
        }
        if !self.panel_has_edge(panel) {
            return false;
        }
        let open = self.panel_open(panel);
        self.set_panel_open(panel, true);
        let front = native::front();
        let out = &mut self.studio.edge.panels.out[panel as usize];
        if !open {
            *out = Out::default();
        }
        if !open || out.back.is_none() {
            out.back = front.filter(|f| Some(*f) != out.hwnd);
        }
        (out.asked, out.used, out.idle) = (true, false, None);
        true
    }
    /// The same command again hides what it has brought out.
    pub(crate) fn panel_hides_again(&mut self, panel: Panel) -> bool {
        let asked = self.studio.edge.panels.out[panel as usize].asked;
        let again = asked && self.panel_open(panel) && self.panel_has_edge(panel);
        if again {
            self.hide_panel(panel);
        }
        again
    }
    /// Its window goes. The keyboard goes back to where it came from.
    fn hide_panel(&mut self, panel: Panel) {
        let run = &mut self.studio.edge.panels;
        let out = std::mem::take(&mut run.out[panel as usize]);
        run.tab[panel as usize] = None;
        run.blocked_at = run.pointer;
        self.panel_goes(panel, out, native::front());
    }
    fn panel_goes(&mut self, panel: Panel, out: Out, front: Option<isize>) {
        if !self.panel_open(panel) {
            return;
        }
        self.set_panel_open(panel, false);
        if let Some(back) = out.back.filter(|_| out.hwnd.is_some() && out.hwnd == front) {
            crate::win_style::give_keys(back);
        }
    }

    pub(super) fn beside_tab(&self, panel: Panel, place: &Place, zoom: f32) -> Option<Beside> {
        let (screen, side) = self.studio.edge.edge_of(panel)?;
        Some(Beside {
            tab: screen.panel_tab(
                side,
                panel,
                place.along,
                &self.desktop.panels,
                self.desktop.edge,
                zoom,
            )?,
            side,
            work: screen.work,
            scale: screen.scale * zoom,
            full: self.desktop.panels.full,
        })
    }

    /// Where the panel's window is at its edge; `None`: it is an ordinary
    /// window. Call it before the window is shown: it is put there.
    pub(crate) fn place_panel(
        &mut self,
        root: &egui::Context,
        panel: Panel,
        new: bool,
    ) -> Option<Spot> {
        let place = self.desktop.panels.place(panel)?;
        let beside = self.beside_tab(panel, place, root.zoom_factor())?;
        let (side, full) = (beside.side, beside.full);
        let (at, size) = beside.window(panel, place);
        let out = &mut self.studio.edge.panels.out[panel as usize];
        if new || out.put != Some((at, size)) {
            crate::native_window::put(root, panel.viewport(), at, Some(size));
            out.put = Some((at, size));
        }
        // The side with the tab stays where it is.
        let fixed = if side == Side::Left { 1 } else { 4 } | if full { 2 | 8 } else { 0 };
        Some(Spot {
            fixed,
            least: panel.sizes().1.min(beside.room()),
            size,
            beside,
        })
    }

    /// Escape was pressed in the panel's window, with nothing else to close.
    /// Ask before its content is drawn: that may take the key.
    pub(crate) fn panel_escaped(&self, ctx: &egui::Context, panel: Panel) -> bool {
        let out = &self.studio.edge.panels.out[panel as usize];
        ctx.input(|i| i.key_pressed(egui::Key::Escape) && i.modifiers.is_none())
            && !out.inner
            && !self.panel_inner(ctx, panel)
    }
    fn panel_inner(&self, ctx: &egui::Context, panel: Panel) -> bool {
        let here = panel.viewport();
        crate::float::shown_in(ctx)
            || ctx.memory(|m| m.focused().is_some() || m.any_popup_open())
            || self.drag.is_some()
            || self.band_resize.is_some()
            || self.range_drag.is_some()
            || self.extra.vacations.busy(here)
            || self.extra.picker.as_ref().is_some_and(|p| p.owner == here)
            || (self.extra.scope_owner == here && self.extra.completion_scope.is_some())
            || (panel == Panel::Notebook && self.dock_takes_escape())
    }
    /// The panel's window at its edge was drawn: what keeps it there, and
    /// the size the user gave it.
    pub(crate) fn note_panel(&mut self, ctx: &egui::Context, panel: Panel, spot: Spot) {
        let inner = self.panel_inner(ctx, panel);
        let busy = crate::float::shown_in(ctx)
            || ctx.has_child_viewports()
            || ctx.memory(|m| m.any_popup_open())
            || (ctx.input(|v| v.focused) && ctx.wants_keyboard_input());
        let out = &mut self.studio.edge.panels.out[panel as usize];
        (out.busy, out.inner) = (busy, inner);
        out.hwnd = native::window(ctx);
        // A newly opened panel can come above a sticker that was already
        // pinned. Do not activate it or change the memo's pin preference.
        #[cfg(windows)]
        if panel != Panel::Calendar {
            let carried = self.studio.drag.as_ref().and_then(|d| d.carry.as_ref());
            if let (Some(carry), Some(hwnd)) = (carried, out.hwnd) {
                crate::win_style::keep_above_panel(carry.hwnd, hwnd);
            }
        }
        let known = ctx.input(|i| {
            let v = i.viewport();
            let usual = v.maximized != Some(true) && v.minimized != Some(true);
            v.inner_rect.filter(|_| usual).map(|r| r.size())
        });
        let Some(size) = known.filter(|s| (*s - spot.size).abs().max_elem() > 1.) else {
            return;
        };
        let top = crate::win_style::window_rect(ctx).map(|r| r.top());
        if let Some(p) = self.desktop.panels.slot(panel) {
            let before = p.clone();
            spot.beside.pulled(panel, p, size, top);
            // It is where the user has it: nothing is asked of the window.
            out.put = Some(spot.beside.window(panel, p));
            if *p != before {
                crate::storage::INPUT.store(true, Relaxed);
            }
        }
    }
}

/// The buttons in the bars.
impl App {
    /// How many buttons [`Self::edge_buttons`] has now.
    pub(crate) fn edge_button_count(&self, panel: Panel) -> usize {
        match (cfg!(windows), self.panel_has_edge(panel)) {
            (false, _) => 0,
            (_, false) => 1,
            (_, true) => 2,
        }
    }
    /// From right to left, beside the other buttons of a panel's bar.
    pub(crate) fn edge_buttons(&self, ui: &mut egui::Ui, panel: Panel) -> Option<Act> {
        if !cfg!(windows) {
            return None;
        }
        if !self.panel_has_edge(panel) {
            return icons::icon_button_sized(ui, Icon::EdgeIn, "화면 끝에 숨기기", 32.)
                .clicked()
                .then(|| Act::Hide(crate::win_style::window_rect(ui.ctx())));
        }
        let keep = self.studio.edge.panels.out[panel as usize].keep;
        let icon = match self.studio.edge.edge_of(panel) {
            Some((_, Side::Left)) => Icon::EdgeOutLeft,
            _ => Icon::EdgeOut,
        };
        let out = icons::icon_button_sized(ui, icon, "화면 끝에서 꺼내기", 32.);
        let kept = icons::toggle_icon_sized(ui, Icon::Pin, "열어 두기", keep, 32.);
        if out.clicked() {
            Some(Act::TakeOut)
        } else {
            kept.clicked().then_some(Act::Keep)
        }
    }
    /// The bar of a panel at its edge: dragged, it goes elsewhere, as by its
    /// tab.
    pub(crate) fn panel_bar(&self, ui: &mut egui::Ui, rect: Rect) -> Option<Act> {
        let r = ui.interact(
            rect,
            ui.id().with("edge_bar"),
            egui::Sense::click_and_drag(),
        );
        let from = r
            .drag_started_by(egui::PointerButton::Primary)
            .then(|| ui.input(|i| i.pointer.press_origin()))??;
        let at = crate::float::to_screen(ui.ctx(), from);
        Some(Act::Carry(at, native::window(ui.ctx())))
    }
    pub(crate) fn panel_act(&mut self, ctx: &egui::Context, panel: Panel, act: Act) {
        ctx.request_repaint();
        match act {
            Act::Hide(rect) => self.hide_at_nearest(panel, rect),
            Act::TakeOut => {
                self.take_from_edge(panel);
            }
            Act::Keep => {
                let out = &mut self.studio.edge.panels.out[panel as usize];
                out.keep = !out.keep;
            }
            Act::Carry(origin, owner) => {
                self.studio.edge.panels.carry = Some(Carry {
                    panel,
                    origin,
                    bar: true,
                    grab: 0.5,
                    swap: None,
                    started: false,
                    owner,
                });
            }
        }
    }
    /// 닫기, 최소화 and Escape at an edge.
    pub(crate) fn put_panel_away(&mut self, ctx: &egui::Context, panel: Panel) {
        self.hide_panel(panel);
        ctx.request_repaint();
    }
    /// 바탕화면에 고정 at an edge: it leaves that first, and stands from the
    /// next frame on.
    pub(crate) fn panel_from_edge_to_desktop(&mut self, ctx: &egui::Context, panel: Panel) {
        self.take_from_edge(panel);
        match panel {
            Panel::Calendar => self.cal.stand_soon(),
            Panel::Notebook => self.project_dock.prefs.pinned = true,
            Panel::Folders => (),
        }
        ctx.request_repaint();
    }

    /// Hides it at the left or right side of its monitor nearest to its
    /// window, and tells where.
    fn hide_at_nearest(&mut self, panel: Panel, rect: Option<Rect>) {
        let screens = self.edge_screens();
        let known = || match panel {
            Panel::Calendar => self.cal.ordinary(),
            Panel::Folders => None,
            Panel::Notebook => {
                (self.project_dock.prefs.at).map(|[x, y, w, h]| (Pos2::new(x, y), Vec2::new(w, h)))
            }
        };
        let rect = rect.or_else(|| known().map(|(at, size)| Rect::from_min_size(at, size)));
        let away = |s: &Screen| rect.map_or(0., |r| s.work.distance_sq_to_pos(r.center()));
        let screen = screens
            .iter()
            .min_by(|a, b| away(a).total_cmp(&away(b)))
            .cloned();
        let gap = |s: &Screen, side: Side| match (rect, side) {
            (None, Side::Right) => 0.,
            (None, _) => 1.,
            (Some(r), Side::Left) => r.left() - s.work.left(),
            (Some(r), _) => s.work.right() - r.right(),
        };
        let found = screen.and_then(|s| {
            let side = [Side::Right, Side::Left]
                .into_iter()
                .filter(|&side| s.long_enough(side))
                .min_by(|&a, &b| gap(&s, a).total_cmp(&gap(&s, b)))?;
            Some((s, side))
        });
        let Some((screen, side)) = found else {
            self.toast = "숨길 곳을 찾지 못했어요".into();
            return;
        };
        let was = PanelWas {
            panel,
            place: self.desktop.panels.place(panel).cloned(),
            state: self.panel_state(panel),
        };
        self.hide_panel_at(panel, &screen.key(side));
        let text = format!("{} 화면 {} 끝에 숨겼어요", panel.object(), side.name());
        self.studio.edge.panels.said = Some((text.clone(), screen.work, screen.scale));
        self.say_undoable(text, crate::message::Undo::Panel(Box::new(was)));
    }
    /// Where a message is shown whose window has just hidden.
    pub(crate) fn said_at(&self) -> Option<(Rect, f32)> {
        let (text, work, scale) = self.studio.edge.panels.said.as_ref()?;
        (*text == self.toast).then_some((*work, *scale))
    }
}

#[cfg(test)]
impl Panels {
    pub(super) fn place_along(&mut self, panel: Panel, along: f32) -> Place {
        let place = self.slot(panel).as_mut().unwrap();
        place.along = along;
        place.clone()
    }
    pub(super) fn along_of(&self, panel: Panel) -> f32 {
        self.place(panel).unwrap().along
    }
    pub(super) fn calendar_at(&mut self, monitor: &str) {
        self.calendar.as_mut().unwrap().monitor = monitor.into();
    }
}
#[cfg(test)]
impl Run {
    pub(super) fn back(&self, panel: Panel) -> Option<isize> {
        self.out[panel as usize].back
    }
    pub(super) fn held(&self) -> Option<Pos2> {
        self.carry.map(|c| c.origin)
    }
    pub(super) fn put_at(&self, panel: Panel) -> Option<(Pos2, Vec2)> {
        self.out[panel as usize].put
    }
}

impl Run {
    /// The window of one of them.
    pub(super) fn window(&self, hwnd: isize) -> bool {
        self.out.iter().any(|o| o.hwnd == Some(hwnd))
    }
    fn forget(&mut self, panel: Panel) {
        self.out[panel as usize] = Out::default();
        self.tab[panel as usize] = None;
        self.carry.take_if(|c| c.panel == panel);
    }
}

/// The pointer at the edges.
impl App {
    /// A panel whose edge is gone, and there is no other for it, is a window
    /// until there is one again.
    pub(super) fn follow_monitors(&mut self, root: &egui::Context, state: &mut Runtime) {
        for panel in Panel::ALL {
            let k = panel as usize;
            let mut now = self
                .panel_hides(panel)
                .then(|| state.edge_of(panel).is_some());
            if state.panels.at[k] == Some(false) {
                // What was done to the window without an edge.
                match self.panel_state(panel) {
                    // It has its place on the desktop.
                    Was::Desktop => {
                        self.desktop.panels.remember(panel);
                        *self.desktop.panels.slot(panel) = None;
                        self.edges_changed(state);
                        now = None;
                    }
                    Was::Box if now == Some(true) => self.cal.state = DockState::Hidden,
                    _ => {}
                }
            }
            let before = std::mem::replace(&mut state.panels.at[k], now);
            match (before, now) {
                (None | Some(true), Some(false)) => {
                    state.panels.forget(panel);
                    self.panel_goes_home(panel);
                    self.set_panel_open(panel, panel != Panel::Folders);
                }
                (Some(false), Some(true)) => self.set_panel_open(panel, false),
                _ => continue,
            }
            root.request_repaint();
        }
    }

    pub(super) fn panel_input(
        &mut self,
        root: &egui::Context,
        state: &mut Runtime,
        now: f64,
        s: Pointer,
    ) {
        let mut run = std::mem::take(&mut state.panels);
        let modal = self.edge_modal();
        let carrying = self.studio.drag.is_some() || self.drag.is_some() || state.drag.is_some();
        let using = state.main_blocked || state.main_hovered || s.down;
        let blocked = modal || carrying || (run.carry.is_none() && using);
        run.blocked_at.take_if(|at| *at != s.pos);
        if blocked {
            run.blocked_at = Some(s.pos);
        }
        let moved = run.pointer.replace(s.pos) != Some(s.pos);
        if std::mem::take(&mut run.still) {
            // It was there until now, although nobody looked.
            for tab in run.tab.iter_mut().flatten() {
                tab.touched = now;
            }
        }
        self.carry_panel(root, state, &mut run, now, &s);
        let look = Look {
            at_once: self.desktop.panels.opens_immediately(&state.screens),
            s,
            now,
            modal,
            blocked,
            moved,
        };
        let mut wait = f64::INFINITY;
        for panel in Panel::ALL {
            let edge = state.edge_of(panel);
            let place = self.desktop.panels.place(panel);
            let Some((along, (screen, side))) = place.map(|p| p.along).zip(edge) else {
                run.forget(panel);
                continue;
            };
            let tab = screen.panel_tab(
                side,
                panel,
                along,
                &self.desktop.panels,
                self.desktop.edge,
                root.zoom_factor(),
            );
            if let Some(tab) = tab {
                let at = Edge { screen, side, tab };
                wait = wait.min(self.panel_step(root, &mut run, panel, &at, &look));
            }
        }
        state.panels = run;
        if wait.is_finite() {
            root.request_repaint_after(Duration::from_secs_f64(wait.max(0.016)));
        }
    }

    /// One panel; returns when to look again if nothing happens.
    fn panel_step(
        &mut self,
        root: &egui::Context,
        run: &mut Run,
        panel: Panel,
        at: &Edge<'_>,
        look: &Look,
    ) -> f64 {
        let k = panel as usize;
        let Look { s, now, .. } = *look;
        let set = &self.desktop.panels;
        let (show, hide) = (f64::from(set.show_after), f64::from(set.hide_after));
        let (at_once, drag_opens) = (look.at_once, set.drag_opens);
        let wake = f32::from(self.desktop.edge.wake_px);
        let depth = at.tab.width().max(wake);
        let band = contains_pixel(at.screen.work, s.pos) && at.screen.gap(at.side, s.pos) < depth;
        let mut open = self.panel_open(panel);
        let carried = run.carry.is_some_and(|c| c.started && c.panel == panel);

        // On a shared side reveal all the tabs, but only open the target.
        // A carried sticker can be above the tab in the native window stack.
        let peers = &at.screen.panel[at.side as usize];
        let dragging = (self.studio.drag.is_some()
            || (panel == Panel::Calendar
                && self.drag.as_ref().is_some_and(|d| d.carried().is_some())))
            && drag_opens
            && !look.modal
            && at.screen.panel_zone(s.pos, depth) == Some(at.side);
        // Siblings and potential targets must stay visible even during
        // a slow drag. Showing their tabs must not open the panels.
        let arranging = run.carry.is_some_and(|c| {
            c.started
                && (peers.iter().any(|&(id, _)| id == c.panel)
                    || at
                        .screen
                        .panel_zone(s.pos, f32::from(self.desktop.edge.drop_px).max(depth * 1.5))
                        == Some(at.side))
        });
        let brings = dragging && (peers.len() == 1 || contains_pixel(at.tab, s.pos));

        if run.tab[k].is_none() {
            let covers = |hwnd: Option<isize>| hwnd.is_some() && hwnd == s.hit;
            let mut memos = self.studio.windows.values();
            let wakes = !look.blocked
                && look.moved
                && run.blocked_at.is_none()
                && run.carry.is_none()
                && at.screen.panel_zone(s.pos, wake) == Some(at.side)
                && !run.out.iter().any(|o| covers(o.hwnd))
                && !memos.any(|w| w.stay.out && covers(w.hwnd))
                && !native::screen_taken(s.pos);
            if !open && !wakes && !dragging && !arranging {
                return f64::INFINITY;
            }
            run.tab[k] = Some(Tab {
                since: now,
                touched: now,
                rests: None,
                hwnd: None,
                put: None,
            });
        }
        let Some(tab) = &mut run.tab[k] else {
            return f64::INFINITY;
        };
        let on_tab = tab.hwnd.is_some() && tab.hwnd == s.hit && contains_pixel(at.tab, s.pos);
        let mut wait = f64::INFINITY;
        // A look now and then, should an event be lost: seldom, once it has been
        // out for long.
        let patience = ((now - tab.since) / 8.).clamp(1., 20.);

        let free = !look.blocked && run.blocked_at.is_none() && run.carry.is_none();
        let rests = !open && (brings || (free && if at_once { band } else { on_tab }));
        if rests {
            let since = *tab.rests.get_or_insert(now);
            let seen = if show > 0. { tab.since + SEEN } else { now };
            let left = (since + show).max(seen) - now;
            if left <= 0. {
                for &(other, _) in peers {
                    let out = &mut run.out[other as usize];
                    if other != panel && self.panel_open(other) && !out.keep && !out.busy {
                        self.panel_goes(other, std::mem::take(out), s.front);
                    }
                }
                self.set_panel_open(panel, true);
                run.out[k] = Out {
                    back: s.front,
                    ..Out::default()
                };
                open = true;
                root.request_repaint();
            } else {
                wait = wait.min(left);
            }
        } else {
            tab.rests = None;
        }

        // A window somebody works in: no menu, dialog or tab of the program.
        let user = s.front.is_some_and(|f| {
            !native::ours(f)
                || self.solid.values().any(|(_, hwnd)| *hwnd == f)
                || self.studio.windows.values().any(|w| w.hwnd == Some(f))
        });
        let mut near = on_tab || (at_once && band && !look.blocked);
        if open && !carried {
            let out = &mut run.out[k];
            let over = out.hwnd.is_some() && out.hwnd == s.hit;
            let keys = out.hwnd.is_some() && out.hwnd == s.front;
            if let Some(front) = s.front.filter(|_| !keys && user) {
                out.back = Some(front);
            }
            out.used |= over || keys;
            near |= over;
            let held = out.keep
                || self.drag.is_some()
                || self.studio.drag.is_some()
                || self.edge_dialog()
                || self.jobs.asking();
            let asked = out.asked && (keys || !out.used);
            let dialog = out.hwnd.is_some_and(|h| crate::ui::has_dialog(root, h));
            if dialog {
                // Its end brings a frame as a rule.
                out.idle = None;
                wait = wait.min(patience);
            } else if held || near || asked || out.hwnd.is_none() {
                out.idle = None;
            } else if s.down || out.busy {
                out.idle = None;
                if s.down || !keys {
                    // Nobody tells when the button is let go elsewhere, nor
                    // when what it told last is over.
                    wait = wait.min(0.1);
                }
            } else {
                let left = *out.idle.get_or_insert(now) + hide - now;
                if left > 0. {
                    wait = wait.min(left + 0.01);
                } else {
                    let out = std::mem::take(out);
                    self.panel_goes(panel, out, s.front);
                    root.request_repaint();
                    open = false;
                }
            }
        }
        if open || carried || arranging || dragging || (band && !look.blocked) {
            tab.touched = now;
        }
        let gone = now - tab.touched >= LEAVE || (look.modal && !open);
        if gone && !carried {
            run.tab[k] = None;
            return wait;
        }
        let tab = *tab;
        if now - tab.since < 0.2 {
            wait = wait.min(0.016);
        } else if !open && !band {
            wait = wait.min(0.065);
        } else if near || band {
            // Whatever comes next comes with an event, but beside the tab.
            let still = near || !look.moved;
            wait = wait.min(if still { patience } else { 0.065 });
            run.still |= still;
        }
        self.paint_panel_tab(root, run, panel, at, tab, look);
        wait
    }

    fn paint_panel_tab(
        &self,
        root: &egui::Context,
        run: &mut Run,
        panel: Panel,
        at: &Edge<'_>,
        tab: Tab,
        look: &Look,
    ) {
        let r = at.tab;
        let progress = ((look.now - tab.since) / 0.16).clamp(0., 1.) as f32;
        let slide = -at.side.inward() * r.width() * (1. - progress).powi(3);
        let carried = run.carry.is_some_and(|c| c.started && c.panel == panel);
        let active = self.panel_open(panel) || contains_pixel(r, look.s.pos);
        let id = ViewportId::from_hash_of(("edge-panel", panel as usize));
        let title = format!("{} 탭", panel.name());
        let builder = if tab.put == Some(r) {
            small_window(&title)
        } else {
            overlay(root, id, r, at.screen.scale, &title)
        };
        root.show_viewport_immediate(id, builder, |ctx, _| {
            native::place(ctx, r);
            let hwnd = native::window(ctx);
            if let Some(tab) = &mut run.tab[panel as usize] {
                (tab.hwnd, tab.put) = (hwnd, Some(r));
            }
            let painter = ctx.layer_painter(egui::LayerId::background());
            let place = ctx.screen_rect().translate(slide / ctx.pixels_per_point());
            if carried {
                if let Some(other) = run.carry.and_then(|c| c.swap) {
                    self.paint_panel(&painter, place, other, false);
                } else {
                    painter.rect_filled(place, 4., Color32::from_black_alpha(65));
                }
            } else if let Some(c) = run.carry.filter(|c| c.swap == Some(panel)) {
                self.paint_panel(&painter, place, c.panel, true);
            } else {
                self.paint_panel(&painter, place, panel, active);
            }
            let pressed = ctx.input(|v| v.pointer.primary_pressed());
            if pressed && run.carry.is_none() {
                run.carry = Some(Carry {
                    panel,
                    origin: look.s.pos,
                    bar: false,
                    grab: ((look.s.pos.y - r.top()) / r.height().max(1.)).clamp(0., 1.),
                    swap: None,
                    started: false,
                    owner: hwnd,
                });
                ctx.request_repaint_of(ViewportId::ROOT);
            }
        });
    }
    pub(super) fn panel_color(&self, panel: Panel) -> Color32 {
        match panel {
            Panel::Calendar => self.cal.box_color,
            Panel::Notebook => crate::project_dock::COVER,
            Panel::Folders => Color32::from_rgb(240, 183, 73),
        }
    }
    /// A panel's tab: like that of a memo, with an icon.
    fn paint_panel(&self, p: &egui::Painter, r: Rect, panel: Panel, active: bool) {
        let color = self.panel_color(panel);
        let title = self.desktop.edge.show_title;
        paint_tab(p, r, color, "", false, active);
        let ink = ink_on(color);
        let thick = r.width().min(r.height());
        let side = (thick - 6.).clamp(9., 18.);
        if !title {
            let place = Rect::from_center_size(r.center(), Vec2::splat(side));
            icons::paint_icon(p, place, panel.icon(), ink);
            return;
        }
        let font = egui::FontId::proportional((thick - 3.).clamp(9., 14.));
        let p = p.with_clip_rect(r.shrink(1.5));
        let upright = r.height() > r.width();
        let step = if upright { font.size + 1. } else { font.size };
        let letters: Vec<char> = panel.name().chars().collect();
        // The icon, a gap and the letters, in the middle together.
        let long = side + 4. + step * letters.len() as f32;
        let along = if upright { Vec2::DOWN } else { Vec2::RIGHT };
        let start = r.center() - along * long * 0.5;
        let place = Rect::from_center_size(start + along * side * 0.5, Vec2::splat(side));
        icons::paint_icon(&p, place, panel.icon(), ink);
        for (i, c) in letters.into_iter().enumerate() {
            let at = start + along * (side + 4. + step * (i as f32 + 0.5));
            p.text(at, egui::Align2::CENTER_CENTER, c, font.clone(), ink);
        }
    }

    /// A panel is dragged by its tab or its bar: to an edge, or away from
    /// all of them. A press on the tab without moving opens it.
    fn carry_panel(
        &mut self,
        root: &egui::Context,
        state: &mut Runtime,
        run: &mut Run,
        now: f64,
        s: &Pointer,
    ) {
        let Some(mut carry) = run.carry.take() else {
            return;
        };
        let (p, panel) = (s.pos, carry.panel);
        let lost = s.down && carry.owner.is_some_and(native::capture_lost);
        if native::escape() || lost {
            run.blocked_at = Some(p);
            return;
        }
        carry.started |= p.distance(carry.origin) >= if carry.bar { BAR } else { 4. };
        if !carry.started {
            if s.down {
                run.carry = Some(carry);
                root.request_repaint_after(Duration::from_millis(30));
                return;
            }
            if carry.bar {
                return;
            }
            // The tab has the keyboard now: the window is to have it.
            if !self.panel_open(panel) {
                run.out[panel as usize] = Out::default();
                self.set_panel_open(panel, true);
            }
            let out = &mut run.out[panel as usize];
            (out.asked, out.used, out.idle) = (true, false, None);
            self.panel_takes_keys(panel);
            root.request_repaint();
            return;
        }
        let (cfg, zoom) = (self.desktop.edge, root.zoom_factor());
        let to = self.panel_goes_to(state, carry, p, zoom);
        if s.down {
            carry.swap = to.as_ref().and_then(|d| d.swap);
            run.carry = Some(carry);
            let spot = match &to {
                Some(drop) => Some(drop.tab),
                _ => state
                    .edge_of(panel)
                    .and_then(|(s, side)| s.tab(side, 0., cfg, zoom))
                    .map(|tab| {
                        Rect::from_center_size(
                            p + Vec2::new(0., (0.5 - carry.grab) * tab.height()),
                            tab.size(),
                        )
                    }),
            };
            if let Some(rect) = spot {
                let scale = scale_near(&state.screens, rect);
                let id = ViewportId::from_hash_of("edge-panel-carry");
                let builder =
                    overlay(root, id, rect, scale, "탭 이동").with_mouse_passthrough(true);
                root.show_viewport_immediate(id, builder, |ctx, _| {
                    native::place(ctx, rect);
                    let painter = ctx.layer_painter(egui::LayerId::background());
                    self.paint_panel(&painter, ctx.screen_rect(), panel, true);
                });
            }
            root.request_repaint_after(Duration::from_millis(16));
            return;
        }
        run.blocked_at = Some(p);
        root.request_repaint();
        match to {
            Some(drop) => {
                self.desktop.panels = drop.panels;
                self.saving.request();
                let out = &mut run.out[panel as usize];
                if !out.keep {
                    let out = std::mem::take(out);
                    self.panel_goes(panel, out, s.front);
                }
                if let Some(tab) = &mut run.tab[panel as usize] {
                    (tab.since, tab.touched, tab.rests) = (now, now, None);
                }
            }
            None if panel == Panel::Folders => {
                self.toast = "폴더 탭은 왼쪽과 오른쪽으로 옮길 수 있어요".into();
                return;
            }
            None => {
                let size = match panel {
                    Panel::Calendar => self.cal.ordinary().map(|p| p.1),
                    Panel::Folders => None,
                    Panel::Notebook => (self.project_dock.prefs.at).map(|p| Vec2::new(p[2], p[3])),
                };
                let size = size.unwrap_or(panel.sizes().0);
                let screen = crate::native_window::screen_at(p);
                let scale = screen.as_ref().map_or(1., |s| s.scale) * zoom;
                // Held by the middle of its bar.
                let at = p - Vec2::new(size.x * 0.5, 22.) * scale;
                let fit = |s: Screen| crate::native_window::fit_position(at, size * scale, s.work);
                let at = screen.map_or(at, fit);
                match panel {
                    Panel::Calendar => self.cal.set_place(at, size),
                    Panel::Folders => return,
                    Panel::Notebook => {
                        self.project_dock.prefs.at = Some([at.x, at.y, size.x, size.y]);
                    }
                }
                self.desktop.panels.remember(panel);
                *self.desktop.panels.slot(panel) = None;
                run.forget(panel);
                self.panel_goes_home(panel);
                self.set_panel_open(panel, true);
            }
        }
        self.edges_changed(state);
    }
    fn panel_takes_keys(&mut self, panel: Panel) {
        match panel {
            Panel::Calendar => self.cal.take_keys(),
            Panel::Notebook => self.project_dock.take_keys(),
            Panel::Folders => (),
        }
    }

    /// Compute a proposal from the last committed positions, for both the
    /// preview and the button release. Never feed a preview into the next one.
    fn panel_goes_to(
        &self,
        state: &Runtime,
        carry: Carry,
        p: Pos2,
        zoom: f32,
    ) -> Option<PanelDrop> {
        let cfg = self.desktop.edge;
        let panel = carry.panel;
        let screen = state.screens.iter().find(|s| contains_pixel(s.work, p))?;
        let side = [Side::Left, Side::Right]
            .into_iter()
            .min_by(|&a, &b| screen.gap(a, p).total_cmp(&screen.gap(b, p)))?;
        let first = screen.tab(side, 0., cfg, zoom)?;
        let reach = f32::from(cfg.drop_px).max(first.width() * 1.5);
        if screen.gap(side, p) >= reach || !screen.long_enough(side) {
            return None;
        }
        let (source, from) = state.edge_of(panel)?;
        let same = screen.id == source.id && side == from;
        let mut panels = self.desktop.panels.clone();
        let slots = screen.pin_slots(side, &mut panels, cfg, zoom);
        let original = slots.iter().find(|(id, _)| *id == panel).map(|s| s.1);
        let shape = original.unwrap_or(first);
        let travel = screen.travel(side, shape);
        let top = (p.y - carry.grab * shape.height() - first.top())
            .clamp(0., travel)
            .round();
        let candidate = Rect::from_min_size(first.min + Vec2::new(0., top), shape.size());
        let distance = |r: Rect| (r.center().y - candidate.center().y).abs();
        let overlap = slots
            .iter()
            .copied()
            .filter(|&(id, r)| id != panel && candidate.intersect(r).height() > 0.)
            // Across monitors an incoming tab may be larger due to DPI.
            // Keep a near miss a move to that side, not a monitor exchange.
            .filter(|&(_, r)| {
                same || r.y_range().contains(p.y) || r.y_range().contains(candidate.center().y)
            })
            .min_by(|a, b| {
                let hit = |r: Rect| r.y_range().contains(p.y);
                hit(b.1)
                    .cmp(&hit(a.1))
                    .then_with(|| distance(a.1).total_cmp(&distance(b.1)))
            });
        if let Some((other, target)) = overlap {
            // A small movement inside the source tab must not immediately
            // exchange it with its closest neighbour.
            if original
                .is_some_and(|r| !target.y_range().contains(p.y) && distance(r) < distance(target))
            {
                return Some(PanelDrop {
                    // Follow the grab point until crossing into the next slot.
                    tab: candidate,
                    panels: self.desktop.panels.clone(),
                    swap: None,
                });
            }
            if !same {
                source.pin_slots(from, &mut panels, cfg, zoom);
                panels.remember(panel);
                panels.remember(other);
            }
            let src = panels.place(panel)?.clone();
            let dest = panels.place(other)?.clone();
            for (id, slot) in [(panel, dest), (other, src)] {
                let place = panels.slot(id).as_mut()?;
                if !same {
                    place.monitor = slot.monitor;
                    place.side = slot.side;
                }
                place.along = slot.along;
                place.above = 0.;
            }
            return Some(PanelDrop {
                tab: target,
                panels,
                swap: Some(other),
            });
        }
        if !same {
            source.pin_slots(from, &mut panels, cfg, zoom);
            panels.remember(panel);
        }
        // Snap to the neighbour's gap instead of nudging it a pixel or two
        // each time the user drops a tab flush against it.
        let count = slots.len() + usize::from(!same);
        let layout = Layout::new(screen, side, cfg, count, zoom)?;
        let mut low = 0_f32;
        let mut high = travel;
        for &(id, r) in &slots {
            if id == panel {
                continue;
            }
            let y = r.top() - first.top();
            if y < top {
                low = low.max(y + layout.step);
            } else {
                high = high.min(y - layout.step);
            }
        }
        let top = if low <= high {
            top.clamp(low, high)
        } else {
            top
        };
        let place = panels.slot(panel).as_mut()?;
        if !same {
            place.monitor.clone_from(&screen.id);
            place.side = side;
        }
        place.along = if travel > 0. { top / travel } else { 0.5 };
        place.above = 0.;
        let along = place.along;
        let tab = screen.panel_tab(side, panel, along, &panels, cfg, zoom)?;
        Some(PanelDrop {
            tab,
            panels,
            swap: None,
        })
    }
}

/// An edge with the tab of a panel, in pixels.
struct Edge<'a> {
    screen: &'a Screen,
    side: Side,
    tab: Rect,
}
/// Where a panel is let go.
struct PanelDrop {
    tab: Rect,
    panels: Panels,
    swap: Option<Panel>,
}
/// This frame, shared by all panels.
#[derive(Clone, Copy)]
struct Look {
    at_once: bool,
    s: Pointer,
    now: f64,
    modal: bool,
    blocked: bool,
    moved: bool,
}
