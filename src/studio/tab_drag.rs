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
    pub(super) preview: Option<usize>,
    scrolling: Option<(usize, bool, f64)>,
    pressed: Option<(usize, u64, Pos2)>,
    local_drop: Option<(usize, u64, usize)>,
    released: Option<(f64, Pos2, bool)>,
    copy_on_release: Option<bool>,
    pub(super) release_point: Option<(usize, Pos2)>,
}

impl Runtime {
    pub(super) fn clear(&mut self) {
        self.source = None;
        self.pressed = None;
        self.released = None;
        self.copy_on_release = None;
        self.release_point = None;
        self.local_drop = None;
        self.target = None;
        self.preview = None;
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
        // A remote or very quick drag may have no sampled async button
        // state. A captured WM_LBUTTONUP still gives the exact drop point.
        if let Some(p) = ui.input(|v| {
            v.events.iter().rev().find_map(|ev| match ev {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    ..
                } => Some(*pos),
                _ => None,
            })
        }) {
            let sticker = self
                .studio
                .drag
                .as_mut()
                .filter(|d| d.note == i && !d.always_restore);
            if sticker.is_some()
                || state.source.is_some_and(|(n, _)| n == i)
                || state.pressed.is_some_and(|(n, _, _)| n == i)
            {
                if let Some(r) = crate::win_style::window_rect(ctx) {
                    state.release_point = Some((i, r.min + p.to_vec2() * ctx.pixels_per_point()));
                    if let Some(d) = sticker {
                        d.saw_down = true;
                    }
                    ctx.request_repaint_of(egui::ViewportId::ROOT);
                }
            }
        }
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
                    state.copy_on_release = Some(
                        ui.input(|v| {
                            v.events
                                .iter()
                                .find_map(|event| match event {
                                    egui::Event::PointerButton {
                                        button: egui::PointerButton::Primary,
                                        pressed: false,
                                        modifiers,
                                        ..
                                    } => Some(modifiers.ctrl),
                                    _ => None,
                                })
                                .unwrap_or(v.modifiers.ctrl)
                        }) || crate::system::ctrl_down(),
                    );
                    if let Some(slot) = strip.slot(p) {
                        state.local_drop = Some((note, id, slot));
                    } else if !ui.ctx().screen_rect().contains(p) {
                        state.source = Some((note, id));
                    } else {
                        state.clear();
                    }
                    ctx.request_repaint_of(egui::ViewportId::ROOT);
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
            let copy = state.copy_on_release.unwrap_or(false);
            state.clear();
            if self.tab_window(note) {
                self.drop_tab(note, id, Slot { note, index }, copy, ctx.input(|v| v.time));
            }
            ctx.request_repaint();
            return;
        }
        state.target = None;
        state.preview = None;
        let drag = state.source;
        let carried = self.studio.drag.as_ref().filter(|d| {
            !d.always_restore
                && (d.carry.is_some() || state.release_point.is_some_and(|(i, _)| i == d.note))
        });
        if drag.is_none() && carried.is_none() {
            state.scrolling = None;
            state.release_point = None;
            return;
        }
        let down = crate::system::left_button_down();
        let Some((x, y)) = crate::system::cursor_pos() else {
            if !down {
                state.clear();
            }
            return;
        };
        let mut p = Pos2::new(x as f32, y as f32);
        let mut copy = drag.is_some() && crate::system::ctrl_down();
        if drag.is_some() && !down {
            let now = ctx.input(|v| v.time);
            let &(when, pos, ctrl) = &*state.released.get_or_insert((now, p, copy));
            if now - when < 0.045 {
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
                return;
            }
            p = pos;
            copy = state.copy_on_release.unwrap_or(ctrl);
        }
        if !down {
            if let Some((_, point)) = state.release_point.take().filter(|(n, _)| {
                drag.is_some_and(|(i, _)| i == *n) || carried.is_some_and(|d| d.note == *n)
            }) {
                p = point;
            }
        }
        let skip = carried.and_then(|d| {
            d.carry
                .as_ref()
                .map(|c| c.hwnd)
                .or_else(|| self.studio.windows.get(&d.note)?.hwnd)
        });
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
            let source = drag.map(|(i, id)| (i, Some(id))).or_else(|| {
                carried
                    .filter(|_| target.is_some() || scroll.is_some())
                    .map(|d| (d.note, None))
            });
            if let Some((i, id)) = source {
                if let Some(n) = self
                    .data
                    .notes
                    .get(i)
                    .filter(|n| !n.locked && !n.deleted && !n.purged)
                {
                    let label = if let Some(id) = id {
                        n.document
                            .tabs
                            .iter()
                            .find(|t| t.id == id)
                            .map(|t| t.title.clone())
                    } else if !n.close_locked {
                        let title = if n.title.trim().is_empty() {
                            "새 메모"
                        } else {
                            n.title.as_str()
                        };
                        Some(if n.document.tabs.len() > 1 {
                            format!("{}개 · {title}", n.document.tabs.len())
                        } else {
                            title.into()
                        })
                    } else {
                        None
                    };
                    if let Some(label) = label {
                        let label = if copy { format!("+  {label}") } else { label };
                        self.studio.tab_drag.preview = Some(i);
                        self.studio.edge.show_tab_drag(ctx, p, n.color, &label);
                    }
                }
            }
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
            self.drop_tab(i, id, slot, copy, now);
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
            self.detach_tab(i, id, p, ctx.zoom_factor(), now, copy);
        }
        ctx.request_repaint();
    }

    fn drop_tab(&mut self, src: usize, id: u64, dest: Slot, copy: bool, now: f64) -> bool {
        if !copy {
            return self.move_tabs(src, Some(id), dest, now);
        }
        let Slot { note: dst, index } = dest;
        if [src, dst].into_iter().any(|i| {
            self.data
                .notes
                .get(i)
                .is_none_or(|n| n.deleted || n.locked || n.purged)
        }) || index > self.data.notes[dst].document.tabs.len()
        {
            return false;
        }
        let n = &mut self.data.notes[src];
        n.document.prepare_tabs(&mut n.body, now);
        let Some(tab) = n
            .document
            .tabs
            .iter()
            .find(|t| t.id == id && !t.hidden)
            .cloned()
        else {
            return false;
        };
        let n = &mut self.data.notes[dst];
        n.document.prepare_tabs(&mut n.body, now);
        n.document.copy_tab_at(index, &tab, now);
        n.body.clone_from(&n.document.tabs[0].body);
        n.has_image = n.document.has_images();
        n.has_table = n.document.has_tables();
        if let Some(w) = self.studio.windows.get_mut(&dst) {
            w.focus = true;
        }
        self.save_soon();
        true
    }

    fn detach_tab(&mut self, src: usize, id: u64, p: Pos2, zoom: f32, now: f64, copy: bool) {
        let n = &self.data.notes[src];
        let tabs = &n.document.tabs;
        if (tabs.len() < 2 && !copy) || n.deleted || n.locked || n.purged {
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
        self.drop_tab(
            src,
            id,
            Slot {
                note: dest,
                index: 0,
            },
            copy,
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
