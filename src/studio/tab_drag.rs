//! A drag begins in a child viewport, but the release can be on another
//! monitor, even outside the app. Resolve it once in root, in screen pixels.
use super::*;
use crate::composer::TabStrip;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Slot {
    pub(super) note: usize,
    index: usize,
}

#[derive(Default)]
pub(super) struct Runtime {
    strips: BTreeMap<usize, (isize, f32, TabStrip)>,
    pub(super) source: Option<(usize, u64)>,
    pub(super) target: Option<Slot>,
    scrolling: Option<(usize, bool, f64)>,
    pressed: Option<(usize, u64, Pos2)>,
    local_drop: Option<(usize, u64, usize)>,
    released: Option<f64>,
}

impl Runtime {
    pub(super) fn clear(&mut self) {
        self.source = None;
        self.pressed = None;
        self.released = None;
        self.local_drop = None;
        self.target = None;
        self.scrolling = None;
    }
}

impl TabStrip {
    fn slot(&self, p: Pos2) -> Option<usize> {
        let &(last, rect) = self.chips.last()?;
        if !(rect.top() - 3.0..=rect.bottom() + 3.0).contains(&p.y)
            || !(self.chips[0].1.left() - 5.0..=self.right).contains(&p.x)
        {
            return None;
        }
        Some(
            self.chips
                .iter()
                .find(|(_, r)| p.x < r.center().x)
                .map_or(last + 1, |(i, _)| *i),
        )
    }
    fn marker(&self, index: usize) -> Option<Rect> {
        let &(_, last) = self.chips.last()?;
        let x = self
            .chips
            .iter()
            .find(|(i, _)| *i >= index)
            .map_or(last.right() + 1.5, |(_, r)| r.left() - 1.5);
        Some(Rect::from_center_size(
            Pos2::new(x, last.center().y),
            Vec2::new(3., last.height()),
        ))
    }
}

impl App {
    pub(super) fn track_tabs(&mut self, ui: &egui::Ui, i: usize, strip: TabStrip) {
        let ctx = ui.ctx();
        let Some(hwnd) = crate::win_style::hwnd(ctx) else {
            return;
        };
        let state = &mut self.studio.tab_drag;
        // Input backends may deliver both movement and release in one
        // frame. Use the actual release point before the cursor moves on.
        if ui.input(|v| v.pointer.primary_pressed()) {
            state.pressed = ui.input(|v| v.pointer.press_origin()).and_then(|p| {
                if !ui.rect_contains_pointer(ui.max_rect()) {
                    return None;
                }
                let &(k, _) = strip.chips.iter().find(|(_, r)| r.contains(p))?;
                Some((i, self.data.notes[i].document.tabs[k].id, p))
            });
        }
        if let Some(id) = strip.dragged {
            self.drag = None;
            state.source = Some((i, id));
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
        if let Some((note, id, start)) = state.pressed.filter(|v| v.0 == i) {
            if ui.input(|v| v.pointer.primary_released()) {
                state.pressed = None;
                if let Some(p) = ui
                    .input(|v| v.pointer.interact_pos())
                    .filter(|p| p.distance(start) > 6.)
                {
                    if let Some(slot) = strip.slot(p) {
                        state.local_drop = Some((note, id, slot));
                        ctx.request_repaint_of(egui::ViewportId::ROOT);
                    }
                }
            }
        }
        if let Some(slot) = state.target.filter(|s| s.note == i) {
            if let Some(marker) = strip.marker(slot.index) {
                let color = ui.visuals().text_color();
                ui.painter().rect_filled(marker, 1.5, color);
                let row =
                    Rect::from_x_y_ranges(strip.chips[0].1.left()..=strip.right, marker.y_range());
                ui.painter()
                    .rect_filled(row, 4., color.gamma_multiply(0.10));
            }
        }
        state
            .strips
            .insert(i, (hwnd, ctx.pixels_per_point(), strip));
    }

    fn tab_window(&self, i: usize) -> bool {
        self.studio.windows.get(&i).is_some_and(|w| {
            w.open
                && w.hwnd.is_some()
                && matches!(w.mode, Mode::Sticker | Mode::Editor)
                && w.menu.is_none()
                && !w.help
                && (w.on_desktop() || self.studio.edge.revealed(i))
        }) && self
            .data
            .notes
            .get(i)
            .is_some_and(|n| !n.locked && !n.deleted && !n.purged)
    }

    pub(super) fn poll_tab_drag(&mut self, ctx: &egui::Context) {
        let state = &mut self.studio.tab_drag;
        if let Some((note, id, index)) = state.local_drop.take() {
            state.clear();
            if self.tab_window(note) {
                self.move_tabs(note, Some(id), Slot { note, index }, ctx.input(|v| v.time));
            }
            ctx.request_repaint();
            return;
        }
        state.target = None;
        let drag = state.source;
        let carried = self
            .studio
            .drag
            .as_ref()
            .filter(|d| !d.always_restore && d.carry.is_some());
        if drag.is_none() && carried.is_none() {
            state.scrolling = None;
            return;
        }
        let down = crate::system::left_button_down();
        if drag.is_some() && !down {
            let now = ctx.input(|v| v.time);
            if now - *state.released.get_or_insert(now) < 0.045 {
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
                return;
            }
        }
        let Some((x, y)) = crate::system::cursor_pos() else {
            if !down {
                state.clear();
            }
            return;
        };
        let p = Pos2::new(x as f32, y as f32);
        let skip = carried.and_then(|d| d.carry.as_ref()).map(|c| c.hwnd);
        #[cfg(windows)]
        let top = crate::win_style::window_under_drag(p, skip);
        #[cfg(not(windows))]
        let top: Option<isize> = skip;
        let now = ctx.input(|v| v.time);
        let mut scroll = None;
        let mut target = None;
        let mut over_memo = false;
        for (&note, w) in &self.studio.windows {
            if !w.open || w.hwnd.is_none() || w.hwnd != top {
                continue;
            }
            over_memo = true;
            if !self.tab_window(note) || carried.is_some_and(|d| d.note == note) {
                break;
            }
            let Some((h, scale, bar)) = self.studio.tab_drag.strips.get(&note) else {
                break;
            };
            if Some(*h) != top {
                break;
            }
            #[cfg(windows)]
            let Some(bounds) = crate::win_style::rect_of(*h) else {
                break;
            };
            #[cfg(not(windows))]
            let bounds = Rect::NOTHING;
            let local = ((p - bounds.min) / *scale).to_pos2();
            if let Some(index) = bar
                .arrows
                .iter()
                .position(|a| a.is_some_and(|r| r.contains(local)))
            {
                scroll = Some((note, index == 1));
            } else {
                target = bar.slot(local).map(|index| Slot { note, index });
            }
            break;
        }
        self.studio.tab_drag.target = target;
        if down {
            let old = self.studio.tab_drag.scrolling;
            self.studio.tab_drag.scrolling = scroll.map(|(i, right)| {
                let mut next = old
                    .filter(|&(n, d, _)| (n, d) == (i, right))
                    .map_or(now + 0.4, |v| v.2);
                if now >= next {
                    self.data.notes[i].document.scroll_tabs(right);
                    next = now + 0.28;
                }
                (i, right, next)
            });
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
            return;
        }
        let Some((i, id)) = drag else {
            return;
        };
        self.studio.tab_drag.clear();
        if !self.tab_window(i) {
            return;
        }
        if let Some(slot) = target {
            self.move_tabs(i, Some(id), slot, now);
        } else if !over_memo {
            // Crossing the border by a few pixels is easy on a low tab row.
            #[cfg(windows)]
            if let Some(r) = self.studio.windows[&i]
                .hwnd
                .and_then(crate::win_style::rect_of)
            {
                if r.expand(12. * ctx.zoom_factor()).contains(p) {
                    return;
                }
            }
            self.detach_tab(i, id, p, ctx.zoom_factor(), now);
        }
        ctx.request_repaint();
    }

    fn detach_tab(&mut self, src: usize, id: u64, p: Pos2, zoom: f32, now: f64) {
        let n = &self.data.notes[src];
        let tabs = &n.document.tabs;
        if tabs.len() < 2 || n.deleted || n.locked || n.purged {
            return;
        }
        let Some(tab) = tabs.iter().find(|t| t.id == id && !t.hidden) else {
            return;
        };
        let title = tab.title.clone();
        let font = n.document.font_name.clone();
        let size = n.document.font_size;
        let dest = self.new_sticker();
        let n = &mut self.data.notes[dest];
        if title != "본문" {
            n.title = title;
        }
        n.document.font_name = font;
        n.document.font_size = size;
        n.document.tabs.clear();
        if let Some(w) = self.studio.windows.get_mut(&dest) {
            w.place = Some(p - Vec2::new(40., 18.) * zoom);
            w.fit_place = true;
        }
        self.move_tabs(
            src,
            Some(id),
            Slot {
                note: dest,
                index: 0,
            },
            now,
        );
    }

    /// None carries a whole sticker. A sole tab also carries its parent title.
    pub(super) fn move_tabs(&mut self, src: usize, id: Option<u64>, dest: Slot, now: f64) -> bool {
        let Slot {
            note: dst,
            index: slot,
        } = dest;
        if [src, dst].into_iter().any(|i| {
            self.data
                .notes
                .get(i)
                .is_none_or(|n| n.deleted || n.purged || n.locked)
        }) || slot > self.data.notes[dst].document.tabs.len()
        {
            return false;
        }
        let n = &self.data.notes[src];
        let tabs = &n.document.tabs;
        let index = tabs
            .iter()
            .position(|t| !t.hidden && id.is_none_or(|id| t.id == id));
        let Some(index) = index else {
            return false;
        };
        let whole = id.is_none() || tabs.len() == 1;
        if src == dst {
            if whole {
                return false;
            }
            let to = slot - usize::from(slot > index);
            if to == index {
                return false;
            }
            let n = &mut self.data.notes[src];
            n.document.prepare_tabs(&mut n.body, now);
            let tab = n.document.tabs.remove(index);
            n.document.tabs.insert(to, tab);
            n.document.finish_tabs(&mut n.body, to);
        } else {
            if whole && n.close_locked {
                self.toast = "닫기 잠금을 푼 뒤 합쳐 주세요.".into();
                return false;
            }
            let n = &mut self.data.notes[src];
            n.document.prepare_tabs(&mut n.body, now);
            let (incoming, active) = if whole {
                // Keep an intact, recoverable original, including note-only
                // fields (alarms, links and comments). Never copy those fields.
                let mut tabs = n.document.tabs.clone();
                tabs[index].prepend_title(&n.title);
                (tabs, index)
            } else {
                let tab = n.document.tabs.remove(index);
                let active = n.document.active - usize::from(index < n.document.active);
                n.document.finish_tabs(&mut n.body, active);
                n.has_image = n.document.has_images();
                n.has_table = n.document.has_tables();
                (vec![tab], 0)
            };
            let old_ids: Vec<_> = incoming.iter().map(|t| t.id).collect();
            let n = &mut self.data.notes[dst];
            n.document.prepare_tabs(&mut n.body, now);
            n.document.import_tabs(slot, incoming);
            n.document.finish_tabs(&mut n.body, slot + active);
            n.has_image = n.document.has_images();
            n.has_table = n.document.has_tables();
            let pins = &mut self.extra.pinned_content;
            let moved: Vec<_> = pins
                .iter()
                .copied()
                .filter(|&(i, t, _, _)| i == src && old_ids.contains(&t))
                .collect();
            for key @ (_, t, b, image) in moved {
                let offset = old_ids.iter().position(|v| *v == t).unwrap();
                if !whole {
                    pins.remove(&key);
                }
                pins.insert((dst, n.document.tabs[slot + offset].id, b, image));
            }
            if whole {
                self.trash_note(src);
                self.undo = None;
                self.toast = "탭을 합쳤어요. 원본은 휴지통에서 복원할 수 있어요.".into();
            }
        }
        if let Some(w) = self.studio.windows.get_mut(&dst) {
            w.focus = true;
        }
        self.save_soon();
        true
    }
}
