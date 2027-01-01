//! 자동 숨기기: a memo of a tab can be opened, dragged away and written in.
//! It stays a member of its tab and goes back there once nobody uses it.
//! 접은 메모도 숨기기: folded memos take a tab by themselves, too.
use super::{commit, Lane, Pointer, Reveal, Runtime, Screen, Settings};
use crate::studio::{Mode, Window};
use crate::App;
use chrono::NaiveDate;
use eframe::egui::{self, Pos2, Rect, Vec2};
use std::{sync::atomic::Ordering::Relaxed, time::Duration};

/// How long a memo stays once it is no longer used.
pub(super) const AWAY: f64 = 0.8;
/// Folded memos the program has just laid out are looked at first.
const LINGER: f64 = 4.;

/// How a memo window stands with its tab; kept only while the program runs.
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::studio) struct Stay {
    /// Out of its tab, as a window of its own.
    pub(in crate::studio) out: bool,
    /// It has had the pointer or the keyboard since: until then it waits to
    /// be seen.
    used: bool,
    /// Dragged: it opens there the next time.
    moved: bool,
    /// Since when nobody uses it.
    idle: Option<f64>,
    /// Not hidden before this time.
    until: f64,
}

impl Stay {
    fn out(used: bool) -> Self {
        Self {
            out: true,
            used,
            ..Self::default()
        }
    }
    pub(super) fn moved() -> Self {
        Self {
            moved: true,
            ..Self::out(true)
        }
    }
    pub(in crate::studio) fn linger(&mut self, now: f64) {
        self.until = now + LINGER;
    }
}

fn pixels(p: Pos2) -> [i32; 2] {
    [p.x.round() as i32, p.y.round() as i32]
}

impl Window {
    pub(in crate::studio) fn is_folded(&self) -> bool {
        matches!(self.mode, Mode::Title | Mode::Swatch)
    }

    /// Where the user dragged it to, unless no monitor shows that any more.
    pub(super) fn own_place(&self, screens: &[Screen], zoom: f32) -> Option<Rect> {
        let [x, y] = self.dock.as_ref()?.at?;
        let at = egui::pos2(x as f32, y as f32);
        // The part of the header it is dragged by.
        let seen = |s: &&Screen| s.work.contains(at + Vec2::new(40., 12.) * s.scale);
        let screen = screens.iter().find(seen)?;
        let size = self.sticker_size * screen.scale * zoom;
        let at = crate::native_window::fit_position(at, size, screen.work);
        Some(Rect::from_min_size(at, size))
    }

    /// Shows one that is hidden: where it was dragged to, else where it was
    /// before it was hidden. One that comes back folded (`folded`) has only
    /// the latter: the other is the place it opens at.
    fn put_out(&mut self, screens: &[Screen], folded: bool) {
        let Some(d) = &self.dock else { return };
        // The monitors are not known yet when the program starts.
        let seen = screens.is_empty() || self.own_place(screens, 1.).is_some();
        let own = d.at.filter(|_| seen && !folded).or(d.restore);
        self.place = own
            .map(|[x, y]| egui::pos2(x as f32, y as f32))
            .or(self.last_pos);
        self.last_pos = self.place;
        self.fit_place = true;
        self.center = self.place.is_none();
        self.reopening = false;
    }

    /// What the user did with a memo of a tab since the last frame.
    pub(super) fn follow_member(
        &mut self,
        cfg: Settings,
        state: &Runtime,
        i: usize,
        topmost: bool,
        dragged: bool,
    ) {
        let Some(d) = &mut self.dock else { return };
        if d.folded && !cfg.folded() {
            self.leave_edge(true);
            return;
        }
        let mut shown = self.stay.out || state.revealed(i);
        if topmost {
            if !shown {
                // Pinned from elsewhere, or when the program was closed: that
                // one comes back as it was.
                if state.last_layout.is_some() {
                    self.sticker();
                }
                self.put_out(&state.screens, self.is_folded());
                self.focus = false;
            }
            // As it is now is how the user wants it.
            self.edge_preview = None;
        }
        if !self.stay.out && (topmost || (shown && self.mode == Mode::Editor)) {
            self.stay = Stay::out(true);
            shown = true;
        }
        // Carried to a calendar it only looks folded.
        if !shown || dragged {
            return;
        }
        if self.is_folded() {
            if !cfg.folded() {
                self.leave_edge(false);
                return;
            }
            self.edge_preview = None;
            if !self.stay.out {
                self.stay = Stay::out(true);
            }
        }
        let folded = self.is_folded();
        let unsaved = self.edge_preview.is_none();
        let (mode, moved) = (self.mode, self.stay.moved || topmost);
        let last = self.last_pos.map(pixels);
        let Some(d) = &mut self.dock else { return };
        let before = (d.at, d.restore, d.folded);
        if unsaved {
            d.folded = folded;
        }
        if folded {
            d.restore = last.or(d.restore);
        } else if moved && mode == Mode::Sticker {
            d.at = last.or(d.at);
        }
        if before != (d.at, d.restore, d.folded) {
            crate::storage::INPUT.store(true, Relaxed);
        }
    }

    /// The pointer rests on its tab. Whether that shows it: one that is out
    /// is there already, and stays; only a folded one opens up.
    pub(super) fn tab_shows(&mut self) -> bool {
        if self.stay.out && self.is_folded() {
            self.go_back();
        }
        self.stay.idle = None;
        !self.stay.out
    }

    /// Out of sight: into its tab if it has one, else closed. A pinned one
    /// does not stay in a tab.
    pub(crate) fn put_away(&mut self, pinned: bool) {
        if self.dock.is_some() && !pinned {
            self.go_back();
        } else {
            self.open = false;
        }
    }

    fn go_back(&mut self) {
        if self.edge_preview.is_none() && self.mode == Mode::Editor {
            self.sticker();
        }
        self.stay = Stay::default();
    }
}

impl App {
    /// Opens the window of memo `i`. One of a tab comes out of it, and goes
    /// back there afterwards.
    pub(crate) fn open_window(&mut self, i: usize, occurrence: Option<NaiveDate>) {
        let auto = self.desktop.edge.auto();
        let member = |w: &&mut Window| auto && w.open && w.dock.is_some();
        let Some(w) = self.studio.windows.get_mut(&i).filter(member) else {
            self.studio.open(i, occurrence);
            return;
        };
        if !w.stay.out && !self.studio.edge.revealed(i) {
            w.put_out(&self.studio.edge.screens, false);
        }
        w.edge_preview.get_or_insert((w.mode, w.sticker_preferred));
        w.stay = Stay {
            moved: w.stay.moved,
            ..Stay::out(false)
        };
        w.mode = Mode::Editor;
        w.occurrence = occurrence;
        w.focus = true;
    }

    /// 탭에서 꺼내기: a window like any other again.
    pub(in crate::studio) fn take_out_of_tab(&self, w: &mut Window) {
        if self.desktop.edge.folded() && w.is_folded() {
            // Folded it would only hide again.
            w.sticker();
        }
        w.leave_edge(false);
    }

    /// Some folded memo may have to hide.
    pub(super) fn any_foldable(&self) -> bool {
        self.desktop.edge.folded()
            && self.studio.windows.iter().any(|(&i, w)| {
                w.open
                    && w.dock.is_none()
                    && w.is_folded()
                    && self
                        .data
                        .notes
                        .get(i)
                        .is_some_and(|n| self.may_fold_away(n))
            })
    }
    fn may_fold_away(&self, n: &crate::model::Note) -> bool {
        !n.deleted && !n.topmost && !n.locked && self.extra.note_visible(n)
    }

    /// Hides the memos nobody uses any more: those that came out of a tab,
    /// and the folded ones.
    pub(super) fn hide_unused(
        &mut self,
        root: &egui::Context,
        state: &mut Runtime,
        now: f64,
        s: &Pointer,
    ) {
        let cfg = self.desktop.edge;
        if !cfg.auto() {
            return;
        }
        if let Some(w) = state
            .reveal
            .current
            .and_then(|i| self.studio.windows.get_mut(&i))
        {
            // Clicked, it is not just looked at any more. Its tab is free to
            // show others meanwhile.
            if !w.stay.out && s.front.is_some() && w.hwnd == s.front {
                w.stay = Stay::out(true);
            }
            if w.stay.out {
                state.reveal = Reveal::default();
            }
        }
        // While a button is held something may be on its way to a memo.
        let held = self.drag.is_some()
            || self.edge_dialog()
            || self.desktop.settings_dialog.is_some()
            || self.jobs.asking();
        let mut wait = f64::INFINITY;
        let mut leaving = vec![];
        let ids: Vec<usize> = self.studio.windows.keys().copied().collect();
        for i in ids {
            let w = &self.studio.windows[&i];
            let Some(n) = self.data.notes.get(i).filter(|_| w.open) else {
                continue;
            };
            let folds = w.dock.is_none() && w.is_folded() && cfg.folded() && self.may_fold_away(n);
            let watched = folds || (w.stay.out && !n.topmost);
            let alarm = self.desktop.popup
                && self.alarms.due.contains(&i)
                && !self.alarms.toasted.contains(&i);
            let over = w.hwnd.is_some() && s.hit == w.hwnd;
            let keys = w.hwnd.is_some() && s.front == w.hwnd;
            // Nothing can be written in a folded one.
            let busy = held
                || alarm
                || over
                || (keys && !w.is_folded())
                || w.hwnd.is_none()
                || self.studio.drag.as_ref().is_some_and(|d| d.note == i);
            // What it told when it was last drawn: maybe over by now. Nor does
            // a window of ours hear when the button is let go elsewhere.
            let recheck = s.down || w.edge_busy;
            let stay = &mut self.studio.windows.get_mut(&i).unwrap().stay;
            stay.used |= over || keys;
            if !watched || busy || (stay.out && !stay.used) {
                stay.idle = None;
                continue;
            }
            if recheck {
                stay.idle = None;
                wait = wait.min(0.1);
                continue;
            }
            let since = *stay.idle.get_or_insert(now);
            let delay = if stay.out {
                cfg.edit_hide_after.unwrap_or(AWAY)
            } else {
                AWAY
            };
            let left = (since + delay).max(stay.until) - now;
            if left > 0. {
                wait = wait.min(left);
            } else {
                leaving.push(i);
            }
        }
        if wait.is_finite() {
            root.request_repaint_after(Duration::from_secs_f64(wait + 0.01));
        }
        let mut folding = vec![];
        for i in leaving {
            let w = self.studio.windows.get_mut(&i).unwrap();
            if w.dock.is_some() {
                w.go_back();
            } else if let Some((lane, along)) = nearest(&state.screens, w, root.zoom_factor()) {
                folding.push((lane, along, i));
            } else {
                continue;
            }
            crate::storage::INPUT.store(true, Relaxed);
            root.request_repaint();
        }
        // Side by side as they were on the desktop.
        folding.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        for (lane, _, i) in folding {
            commit(&mut self.studio.windows, i, &lane, usize::MAX);
            let w = self.studio.windows.get_mut(&i).unwrap();
            w.stay = Stay::default();
            if let Some(d) = &mut w.dock {
                d.folded = true;
            }
        }
    }
}

/// The edge a folded memo hides at, and how far along it the memo is.
fn nearest(screens: &[Screen], w: &Window, zoom: f32) -> Option<(Lane, f32)> {
    let at = w.last_pos?;
    let away = |s: &&Screen| s.work.distance_sq_to_pos(at + Vec2::splat(8.) * s.scale);
    let screen = screens.iter().min_by(|a, b| away(a).total_cmp(&away(b)))?;
    let rect = Rect::from_min_size(at, w.size() * screen.scale * zoom);
    let side = screen.nearest_to(rect)?;
    Some((screen.key(side), side.axis(rect.center())))
}
