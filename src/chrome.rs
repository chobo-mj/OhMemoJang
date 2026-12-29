//! What a window without a Windows frame needs of its own: a place to move
//! it by, its buttons, and to stay with the window it belongs to.
use crate::win_style;
use eframe::egui::{
    self, Color32, CursorIcon, Id, PointerButton, Pos2, Rect, Response, Sense, Shape, Stroke,
    StrokeKind, Ui, Vec2, ViewportCommand, ViewportId, WidgetInfo, WidgetType,
};

/// Height of the bar with the main window's title and buttons.
pub const BAR: f32 = 46.;
const BUTTON: Vec2 = Vec2::new(44., BAR);

/// The window moves with the pointer where nothing else is in `rect`. With
/// `maximize`, a double click makes it fill the screen and back. Call before
/// the widgets that go on top.
pub fn drag_area(ui: &mut Ui, rect: Rect, maximize: bool) -> Response {
    let r = ui.interact(
        rect,
        ui.id().with("window_bar"),
        if maximize {
            Sense::click_and_drag()
        } else {
            Sense::drag()
        },
    );
    if r.drag_started_by(PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    if maximize && r.double_clicked() {
        toggle_maximized(ui.ctx());
    }
    r
}

fn maximized(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().maximized == Some(true))
}
fn toggle_maximized(ctx: &egui::Context) {
    let on = maximized(ctx);
    ctx.send_viewport_cmd(ViewportCommand::Maximized(!on));
}

#[derive(Clone, Copy, PartialEq)]
enum Glyph {
    Minimize,
    Maximize,
    Restore,
    Close,
}

fn button(ui: &mut Ui, rect: Rect, glyph: Glyph, name: &str) -> Response {
    let r = ui.interact(rect, ui.id().with(("caption", name)), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name));
    let dark = ui.visuals().dark_mode;
    let mut ink = ui.visuals().text_color().gamma_multiply(0.8);
    if r.hovered() || r.has_focus() {
        let fill = if glyph == Glyph::Close {
            ink = Color32::WHITE;
            Color32::from_rgb(214, 69, 58)
        } else if dark {
            Color32::from_white_alpha(22)
        } else {
            Color32::from_black_alpha(14)
        };
        ui.painter().rect_filled(rect, 0., fill);
    }
    paint(ui.painter(), rect.center(), glyph, ink);
    r.on_hover_text(name)
}

fn paint(p: &egui::Painter, c: Pos2, glyph: Glyph, ink: Color32) {
    let stroke = Stroke::new(1.1_f32, ink);
    let s = 4.8;
    let line = |a: Vec2, b: Vec2| {
        p.line_segment([c + a, c + b], stroke);
    };
    let square = |r: Rect| {
        p.rect_stroke(r, 1.5, stroke, StrokeKind::Middle);
    };
    match glyph {
        Glyph::Minimize => line(Vec2::new(-s, 0.5), Vec2::new(s, 0.5)),
        Glyph::Maximize => square(Rect::from_center_size(c, Vec2::splat(2. * s))),
        Glyph::Restore => {
            let side = 2. * s - 2.;
            square(Rect::from_min_size(
                c + Vec2::new(-s, 2. - s),
                Vec2::splat(side),
            ));
            let (l, t, r, b) = (c.x + 2. - s, c.y - s, c.x + s, c.y + s - 2.);
            p.add(Shape::line(
                vec![
                    Pos2::new(l, t + 2.),
                    Pos2::new(l, t),
                    Pos2::new(r, t),
                    Pos2::new(r, b),
                    Pos2::new(r - 2., b),
                ],
                stroke,
            ));
        }
        Glyph::Close => {
            line(Vec2::new(-s, -s), Vec2::new(s, s));
            line(Vec2::new(s, -s), Vec2::new(-s, s));
        }
    }
}

/// The minimize, maximize and close buttons in the right top corner `at`.
/// Returns whether the window should close, and where the buttons begin.
pub fn main_buttons(ui: &mut Ui, at: Pos2) -> (bool, f32) {
    let slot = |k: f32| Rect::from_min_size(at - Vec2::new(BUTTON.x * (k + 1.), 0.), BUTTON);
    let ctx = ui.ctx().clone();
    let close = button(ui, slot(0.), Glyph::Close, "닫기").clicked();
    let (glyph, name) = if maximized(&ctx) {
        (Glyph::Restore, "이전 크기로")
    } else {
        (Glyph::Maximize, "최대화")
    };
    win_style::maximize_button(&ctx, slot(1.));
    if button(ui, slot(1.), glyph, name).clicked() {
        toggle_maximized(&ctx);
    }
    if button(ui, slot(2.), Glyph::Minimize, "최소화").clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
    }
    (close, slot(2.).left())
}

/// A small round close button for dialogs and panels.
pub fn close_button(ui: &mut Ui, center: Pos2) -> Response {
    let rect = Rect::from_center_size(center, Vec2::splat(28.));
    let r = ui.interact(rect, ui.id().with("close_window"), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "닫기"));
    let ink = ui.visuals().text_color();
    if r.hovered() || r.has_focus() {
        ui.painter()
            .circle_filled(center, 13., ink.gamma_multiply(0.1));
    }
    let strength = if r.hovered() { 1. } else { 0.65 };
    paint(
        ui.painter(),
        center,
        Glyph::Close,
        ink.gamma_multiply(strength),
    );
    r.on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("닫기 (Esc)")
}

/// The window the user is working in: dialogs open over it and stay with it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Host {
    pub viewport: ViewportId,
    pub hwnd: isize,
}

fn host_key() -> Id {
    Id::new("chrome_host")
}
fn owner_key() -> Id {
    Id::new("chrome_owner")
}
/// Called by the main window, the calendar and every memo as they are drawn:
/// the one with the focus, or clicked last, is where the user is.
pub fn note_host(ctx: &egui::Context) {
    // The calendar on the desktop never has the focus: after a click there
    // the window that has it counts again once something is done in it.
    let still = host(ctx).is_some_and(|h| win_style::takes_no_keys(h.hwnd));
    let (pressed, focused, used) = ctx.input(|i| {
        let used = |e: &egui::Event| {
            matches!(e, egui::Event::WindowFocused(true)) || crate::storage::may_change(e)
        };
        (
            i.pointer.any_pressed(),
            i.viewport().focused == Some(true),
            i.events.iter().any(used),
        )
    });
    if !pressed && !focused {
        return;
    }
    if let Some(hwnd) = win_style::hwnd(ctx) {
        let host = Host {
            viewport: ctx.viewport_id(),
            hwnd,
        };
        ctx.data_mut(|d| {
            d.insert_temp(owner_key(), host);
            if pressed || !still || used {
                d.insert_temp(host_key(), host);
            }
        });
    }
}
/// The window a dialog belongs to: the keyboard goes back there from it. For
/// one of the calendar on the desktop, which takes none, that is the window
/// of the program that had it.
pub fn owner(ctx: &egui::Context) -> Option<isize> {
    ctx.data(|d| d.get_temp::<Host>(owner_key()))
        .map(|h| h.hwnd)
        .filter(|h| win_style::alive(*h))
}
/// The window the user worked in last, if it is still there.
pub fn host(ctx: &egui::Context) -> Option<Host> {
    ctx.data(|d| d.get_temp::<Host>(host_key()))
        .filter(|h| win_style::alive(h.hwnd))
}
