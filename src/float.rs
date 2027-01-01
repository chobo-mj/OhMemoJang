//! Right-click menus and small popups shown in their own borderless,
//! always-on-top window, so a short sticker, a dialog or the calendar window
//! never clips them: they may reach past the window they belong to.
use eframe::egui::{self, Id, Pos2, Rect, Vec2};

/// An open floating menu, kept in the context's temporary data.
#[derive(Clone, Copy, Debug)]
struct Open {
    /// What it hangs from, in pixels of the whole desktop (a point for a
    /// right click).
    anchor: Rect,
    /// Open above the anchor (a toolbar at the bottom of its window).
    above: bool,
    width: f32,
    seen_focus: bool,
    away_since: Option<f64>,
    /// Opened this frame: the click that opened it may still read as a press.
    fresh: bool,
}

fn state(id: Id) -> Id {
    id.with("float_menu")
}

/// A point of the current window (points) on the desktop (pixels).
pub fn to_screen(ctx: &egui::Context, p: Pos2) -> Pos2 {
    let origin = crate::win_style::window_rect(ctx).map_or(Pos2::ZERO, |r| r.min);
    origin + p.to_vec2() * ctx.pixels_per_point()
}

/// Open the menu `id` at a point of the current window, `width` wide.
pub fn open_at(ctx: &egui::Context, id: Id, at: Pos2, width: f32) {
    let at = Rect::from_min_size(to_screen(ctx, at), Vec2::ZERO);
    open(ctx, id, at, false, width);
}

fn open(ctx: &egui::Context, id: Id, anchor: Rect, above: bool, width: f32) {
    ctx.data_mut(|d| {
        d.insert_temp(
            state(id),
            Open {
                anchor,
                above,
                width,
                seen_focus: false,
                away_since: None,
                fresh: true,
            },
        )
    });
}

/// Marks that the window `ctx` is drawing has one of these menus open.
fn note_open(ctx: &egui::Context) {
    let key = open_in_key(ctx);
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| {
        d.insert_temp(key, true);
        d.insert_temp(key.with("pass"), pass);
    });
}

/// Whether one of these menus was shown for the window `ctx` draws in its
/// previous frame, whoever took [`was_open_in`].
#[cfg(feature = "catalog-revamp")]
pub fn open_now(ctx: &egui::Context) -> bool {
    let key = open_in_key(ctx).with("pass");
    let shown = ctx.data(|d| d.get_temp::<u64>(key));
    shown.is_some_and(|pass| ctx.cumulative_pass_nr() <= pass + 1)
}
/// Read before taking the context's data: asking for the viewport inside
/// `data_mut` would wait on the lock it holds.
fn open_in_key(ctx: &egui::Context) -> Id {
    Id::new("float_open_in").with(ctx.viewport_id())
}

/// Whether the window `ctx` is drawing showed one of these menus in its
/// previous frame (and forget it). A menu is a window of its own: while the
/// pointer is on it, the window it belongs to must still show the toolbar the
/// menu hangs from, or the menu goes with it and comes back, again and again.
pub fn was_open_in(ctx: &egui::Context) -> bool {
    let key = open_in_key(ctx);
    ctx.data_mut(|d| d.remove_temp::<bool>(key))
        .unwrap_or(false)
}

/// Like [`was_open_in`], without forgetting it.
pub fn shown_in(ctx: &egui::Context) -> bool {
    let key = open_in_key(ctx);
    ctx.data(|d| d.get_temp::<bool>(key)).unwrap_or(false)
}

pub fn close(ctx: &egui::Context, id: Id) {
    ctx.data_mut(|d| d.remove::<Open>(state(id)));
}

pub fn is_open(ctx: &egui::Context, id: Id) -> bool {
    ctx.data(|d| d.get_temp::<Open>(state(id)).is_some())
}

/// Keep the menu open after the click that is being handled (a row that
/// unfolds more rows, for instance).
pub fn keep_open(ui: &egui::Ui) {
    ui.ctx()
        .data_mut(|d| d.insert_temp(Id::new("float_keep_open"), true));
}

/// Give a menu's keyboard back only when no destination asked for it this
/// frame. Commands for different windows run in viewport order, so sending
/// both Focus commands can bury the new window behind the menu's owner.
#[derive(Clone, Copy, Default)]
enum Focus {
    Return(egui::ViewportId),
    #[default]
    Claimed,
}

fn focus_key() -> Id {
    Id::new("menu_focus")
}

pub(crate) fn return_focus(ctx: &egui::Context) {
    let owner = ctx.viewport_id();
    ctx.data_mut(|d| {
        d.get_temp_mut_or_insert_with(focus_key(), || Focus::Return(owner));
    });
}

pub(crate) fn focus(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(focus_key(), Focus::Claimed));
    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
}

pub(crate) fn finish_focus(ctx: &egui::Context) {
    if let Some(Focus::Return(owner)) = ctx.data_mut(|d| d.remove_temp::<Focus>(focus_key())) {
        ctx.send_viewport_cmd_to(owner, egui::ViewportCommand::Focus);
    }
}

/// Draw the menu `id` when it is open. A `menu` closes after any click on
/// it (except into a text box or a row that called [`keep_open`]); a popup
/// closes when its content closes the egui popup `popup` (as
/// `ui.memory_mut(|m| m.close_popup())` does). Both close on Escape, on a
/// click back in the window they belong to (outside `exempt`, the button
/// that toggles it), and when the focus has gone elsewhere.
fn show(
    ctx: &egui::Context,
    id: Id,
    menu: bool,
    popup: Option<Id>,
    exempt: Option<Rect>,
    add: impl FnOnce(&mut egui::Ui),
) {
    let Some(mut o) = ctx.data(|d| d.get_temp::<Open>(state(id))) else {
        return;
    };
    note_open(ctx);
    if !std::mem::take(&mut o.fresh) {
        let press = ctx.input(|v| {
            v.pointer.any_pressed()
                && v.pointer
                    .interact_pos()
                    .is_some_and(|p| !exempt.is_some_and(|r| r.contains(p)))
        });
        if press {
            close(ctx, id);
            return;
        }
    }
    let keep = Id::new("float_keep_open");
    let mut done = false;
    let shown = crate::studio::menu_window(
        ctx,
        egui::ViewportId::from_hash_of(state(id)),
        o.anchor,
        o.above,
        o.width,
        None,
        |ui| {
            if let Some(p) = popup {
                ui.memory_mut(|m| m.open_popup(p));
            }
            add(ui);
            let ctx = ui.ctx();
            if let Some(p) = popup {
                if ui.memory(|m| m.is_popup_open(p)) {
                    ui.memory_mut(|m| m.close_popup());
                } else {
                    done = true;
                }
            }
            let kept = ctx.data_mut(|d| d.remove_temp::<bool>(keep).unwrap_or(false));
            if menu && ctx.input(|v| v.pointer.any_click()) && !kept {
                let typing = ctx
                    .memory(|m| m.focused())
                    .is_some_and(|f| egui::TextEdit::load_state(ctx, f).is_some());
                done |= !typing;
            }
        },
    );
    let now = ctx.input(|v| v.time);
    if shown.focused {
        o.seen_focus = true;
        o.away_since = None;
    } else if o.seen_focus {
        let since = *o.away_since.get_or_insert(now);
        done |= now - since > 0.3;
        // Nothing else may wake the program for it.
        ctx.request_repaint_after(std::time::Duration::from_millis(120));
    }
    if done || shown.escape {
        close(ctx, id);
        let quiet = crate::win_style::hwnd(ctx).is_some_and(crate::win_style::takes_no_keys);
        if shown.focused && !quiet {
            return_focus(ctx);
        }
    } else {
        ctx.data_mut(|d| d.insert_temp(state(id), o));
    }
}

/// Like `response.context_menu`, in a window of its own at the pointer.
pub fn context_menu(response: &egui::Response, width: f32, add: impl FnOnce(&mut egui::Ui)) {
    let ctx = &response.ctx;
    let id = response.id;
    if response.secondary_clicked() {
        if let Some(p) = ctx.input(|v| v.pointer.interact_pos()) {
            open_at(ctx, id, p, width);
            let key = claimed_key(ctx);
            let pass = ctx.cumulative_pass_nr();
            ctx.data_mut(|d| d.insert_temp(key, pass));
        }
    }
    show(ctx, id, true, None, None, add);
}

fn claimed_key(ctx: &egui::Context) -> Id {
    Id::new("float_right_click_claimed").with(ctx.viewport_id())
}

/// Whether a widget's own menu ([`context_menu`]) took this frame's right
/// click in the window `ctx` draws: a menu for the whole window stays shut.
pub fn right_click_claimed(ctx: &egui::Context) -> bool {
    let key = claimed_key(ctx);
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<u64>(key)) == Some(pass)
}

/// A menu opened with [`open_at`] (a right click the caller noticed).
pub fn menu(ctx: &egui::Context, id: Id, add: impl FnOnce(&mut egui::Ui)) {
    show(ctx, id, true, None, None, add);
}

/// Like `egui::popup_below_widget` (or above, for a widget in the lower half
/// of its window), in a window of its own. The caller opens and closes it
/// with egui's popup memory as before (`toggle_popup(popup_id)` /
/// `close_popup()`).
pub fn popup(
    ui: &egui::Ui,
    popup_id: Id,
    anchor: &egui::Response,
    width: f32,
    add: impl FnOnce(&mut egui::Ui),
) {
    let ctx = ui.ctx();
    if ui.memory(|m| m.is_popup_open(popup_id)) {
        ui.memory_mut(|m| m.close_popup());
        if is_open(ctx, popup_id) {
            close(ctx, popup_id);
        } else {
            let above = anchor.rect.center().y > ctx.screen_rect().center().y;
            let rect = Rect::from_min_max(
                to_screen(ctx, anchor.rect.min),
                to_screen(ctx, anchor.rect.max),
            );
            open(ctx, popup_id, rect, above, width);
        }
    }
    show(ctx, popup_id, false, Some(popup_id), Some(anchor.rect), add);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_menu_opens_once_and_closes() {
        let ctx = egui::Context::default();
        let id = Id::new("m");
        assert!(!is_open(&ctx, id));
        open_at(&ctx, id, Pos2::new(10., 10.), 200.);
        assert!(is_open(&ctx, id));
        close(&ctx, id);
        assert!(!is_open(&ctx, id));
    }
    /// Its size is that of its content, which takes a few frames to know: a
    /// list in it takes the height it needs only when there is room.
    #[test]
    fn a_menu_is_not_seen_before_its_size_is_right() {
        let ctx = egui::Context::default();
        let id = Id::new("m");
        open_at(&ctx, id, Pos2::new(10., 10.), 200.);
        let mut seen = vec![];
        for _ in 0..8 {
            let mut height = 0.;
            let drawn = crate::ui::tests::windows_drawn(&ctx, |ctx| {
                menu(ctx, id, |ui| {
                    let table = egui::Grid::new("t");
                    table.show(ui, |ui| ui.label("표"));
                    egui::ScrollArea::vertical()
                        .max_height(300.)
                        .show(ui, |ui| {
                            for n in 0..12 {
                                ui.label(format!("줄 {n}"));
                            }
                        });
                    height = ui.min_rect().height();
                });
            });
            let (kept, text) = &drawn[0];
            assert!(*kept || text.contains("줄 3"), "{text}");
            seen.push((!kept).then_some(height.round()));
        }
        assert_eq!(seen[0], None);
        let shown: Vec<_> = seen.iter().flatten().collect();
        assert!(shown.len() >= 4, "{seen:?}");
        assert!(shown.iter().all(|h| *h == shown[0]), "{seen:?}");
    }
    #[test]
    fn the_window_of_an_open_menu_hears_of_it_once() {
        let ctx = egui::Context::default();
        let id = Id::new("m");
        let mut seen = Vec::new();
        for frame in 0..3 {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                seen.push(was_open_in(ctx));
                if frame == 0 {
                    open_at(ctx, id, Pos2::new(10., 10.), 200.);
                }
                if frame < 2 {
                    menu(ctx, id, |ui| {
                        ui.label("x");
                    });
                }
                if frame == 1 {
                    close(ctx, id);
                }
            });
        }
        // Shown in frames 0 and 1; not shown (closed) in frame 2.
        assert_eq!(seen, [false, true, true]);
        assert!(!was_open_in(&ctx));
    }
    #[test]
    fn a_widget_menu_claims_its_right_click_for_that_frame_only() {
        let ctx = egui::Context::default();
        let p = Pos2::new(20., 20.);
        let press = |pressed| egui::Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Default::default(),
        };
        let mut claimed = Vec::new();
        for events in [
            vec![egui::Event::PointerMoved(p)],
            vec![press(true)],
            vec![press(false)],
            vec![],
        ] {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::splat(60.));
                    let r = ui.allocate_rect(rect, egui::Sense::click());
                    context_menu(&r, 100., |ui| {
                        ui.label("x");
                    });
                });
                claimed.push(right_click_claimed(ctx));
            });
        }
        // The release completes the right click; the next frame is free.
        assert_eq!(claimed, [false, false, true, false]);
    }
}
