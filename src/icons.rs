//! Small vector icons shared by native memo windows and the main application.
use eframe::egui::{
    self, Color32, CursorIcon, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2,
    WidgetInfo, WidgetType,
};

// The palette is intentionally reusable even when a given screen uses only a subset.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Close,
    Help,
    Edit,
    Plus,
    Fold,
    Minus,
    Sticky,
    Search,
    Calendar,
    Folder,
    Settings,
    ChevronLeft,
    ChevronRight,
    Pin,
    Alarm,
    Palette,
    Lock,
    Maximize,
    Restore,
    Star,
    Opacity,
    Menu,
    Sidebar,
    Detach,
    StickyPlus,
    Filter,
    PlusCircle,
    Home,
    Today,
    Upcoming,
    Notes,
    Book,
    Grid,
    More,
    Trash,
    Arrange,
    ChevronDown,
    ChevronUp,
    Check,
    Eye,
    /// Eye with a slash: hide (not delete).
    EyeOff,
    /// Eye in a frame: show everything hidden.
    EyeAll,
    Bell,
    Restore2,
    Stand,
    SplitView,
    /// An arrow to the edge of the screen: hide there; and away from it.
    EdgeIn,
    EdgeOut,
    /// The same at a left edge.
    EdgeOutLeft,
    /// A folder with a plus: new folder / new subfolder.
    FolderPlus,
    /// Lines of falling length beside a down arrow: sort order.
    Sort,
    /// Two ticked boxes: the multiple-selection mode (not completion).
    SelectMulti,
    /// Memos that find their places by themselves.
    AutoSort,
    /// A folder with an arrow: move to a folder.
    MoveFolder,
    Undo,
    Redo,
    /// A broken link: take a memo out of its group.
    Unlink,
    /// A grid with a gear: the project manager.
    ProjectManage,
    ExpandAll,
    CollapseAll,
    /// A clock with a turning arrow: recently opened groups.
    History,
    /// A ticked circle: mark done.
    CircleCheck,
    /// An empty circle: mark not done.
    Circle,
    /// An arrow out of a tray: save as a document.
    Export,
    /// Copy (a path): two sheets.
    #[cfg_attr(not(feature = "catalog-revamp"), allow(dead_code))]
    Copy,
    /// A project status: a flag.
    #[cfg_attr(not(feature = "catalog-revamp"), allow(dead_code))]
    Flag,
    /// View presets: stacked layers.
    #[cfg_attr(not(feature = "catalog-revamp"), allow(dead_code))]
    Preset,
    /// Project cards: two cards with a color edge and lines.
    #[cfg_attr(not(feature = "catalog-revamp"), allow(dead_code))]
    Cards,
    /// Tables: a new row or column, on that side of the cells.
    RowAbove,
    RowBelow,
    ColLeft,
    ColRight,
    RowDelete,
    ColDelete,
    CellsMerge,
    CellsSplit,
    ColsEqual,
    RowsEqual,
    /// A bucket: the color of the cells.
    Fill,
    /// Copy as nothing but text: a sheet with lines.
    CopyText,
    Cut,
    /// A letter over a line: how the text looks.
    TextStyle,
    Bold,
    Italic,
    Underline,
    Strike,
    AlignLeft,
    AlignCenter,
    AlignRight,
}

/// An icon-only control with a consistent hit area, keyboard focus and a spoken label.
pub fn icon_button(ui: &mut Ui, icon: Icon, tooltip: &str) -> Response {
    icon_button_sense(ui, icon, tooltip, Sense::click(), 28.0)
}
/// `icon_button` in a `side` px square, for the icon-only sidebar.
pub fn icon_button_sized(ui: &mut Ui, icon: Icon, tooltip: &str, side: f32) -> Response {
    icon_button_sense(ui, icon, tooltip, Sense::click(), side)
}
/// Like `icon_button`, and it can also be dragged.
pub fn icon_button_drag(ui: &mut Ui, icon: Icon, tooltip: &str) -> Response {
    icon_button_sense(ui, icon, tooltip, Sense::click_and_drag(), 28.0)
}
fn icon_button_sense(ui: &mut Ui, icon: Icon, tooltip: &str, sense: Sense, side: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), sense);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), tooltip));
    if response.hovered() || response.has_focus() {
        let fill = if ui.visuals().dark_mode {
            Color32::from_white_alpha(18)
        } else {
            Color32::from_black_alpha(10)
        };
        ui.painter().rect_filled(rect, 6.0, fill);
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.shrink(0.5),
            5.0,
            Stroke::new(1.0_f32, ui.visuals().selection.stroke.color),
            StrokeKind::Inside,
        );
    }
    let color = if ui.is_enabled() {
        ui.visuals()
            .text_color()
            .gamma_multiply(if response.hovered() { 1.0 } else { 0.78 })
    } else {
        ui.visuals().weak_text_color()
    };
    paint_icon(ui.painter(), rect.shrink(side * 0.2), icon, color);
    response
        .on_hover_cursor(if ui.is_enabled() {
            CursorIcon::PointingHand
        } else {
            CursorIcon::Default
        })
        .on_hover_text(tooltip)
}

/// Icon button that shows a persistent "on" state.
pub fn toggle_icon(ui: &mut Ui, icon: Icon, tooltip: &str, on: bool) -> Response {
    toggle_icon_sized(ui, icon, tooltip, on, 28.0)
}
/// `toggle_icon` in a `side` px square, for the icon-only sidebar.
/// Disabled and focused states are shown, and told, like `icon_button`.
pub fn toggle_icon_sized(ui: &mut Ui, icon: Icon, tooltip: &str, on: bool, side: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::selected(WidgetType::Button, enabled, on, tooltip));
    if on {
        ui.painter()
            .rect_filled(rect, 6.0, ui.visuals().selection.bg_fill);
    } else if response.hovered() {
        ui.painter().rect_filled(rect, 6.0, hover_fill(ui));
    }
    focus_ring(ui, &response, rect, 5.0);
    let color = if !enabled {
        ui.visuals().weak_text_color()
    } else if on {
        crate::ui::accent(ui)
    } else {
        ui.visuals()
            .text_color()
            .gamma_multiply(if response.hovered() { 1.0 } else { 0.7 })
    };
    paint_icon(ui.painter(), rect.shrink(side * 0.2), icon, color);
    response
        .on_hover_cursor(pointer(enabled))
        .on_hover_text(tooltip)
}

/// A 22 px icon button for dense rows.
pub fn small_icon(ui: &mut Ui, icon: Icon, tooltip: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, tooltip));
    if response.hovered() {
        ui.painter().rect_filled(rect, 5.0, hover_fill(ui));
    }
    focus_ring(ui, &response, rect, 4.0);
    let color = if enabled {
        ui.visuals()
            .text_color()
            .gamma_multiply(if response.hovered() { 0.95 } else { 0.55 })
    } else {
        ui.visuals().weak_text_color()
    };
    paint_icon(ui.painter(), rect.shrink(4.0), icon, color);
    response
        .on_hover_cursor(pointer(enabled))
        .on_hover_text(tooltip)
}

fn hover_fill(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_white_alpha(18)
    } else {
        Color32::from_black_alpha(10)
    }
}

fn pointer(enabled: bool) -> CursorIcon {
    if enabled {
        CursorIcon::PointingHand
    } else {
        CursorIcon::Default
    }
}

/// The keyboard focus outline every icon control shares.
fn focus_ring(ui: &Ui, response: &Response, rect: Rect, radius: f32) {
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.shrink(0.5),
            radius,
            Stroke::new(1.0_f32, ui.visuals().selection.stroke.color),
            StrokeKind::Inside,
        );
    }
}

/// A menu command: its icon, then its name. `on` marks a setting that is
/// switched on (a check is drawn at the right end, and it is told).
pub fn menu_item(ui: &mut Ui, icon: Icon, label: &str, on: Option<bool>) -> Response {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let enabled = ui.is_enabled();
    let ink = if enabled {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let galley = ui.painter().layout_no_wrap(label.into(), font, ink);
    let width = (galley.size().x + 56.).max(ui.available_width());
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 26.), Sense::click());
    response.widget_info(|| match on {
        Some(on) => WidgetInfo::selected(WidgetType::Button, enabled, on, label),
        None => WidgetInfo::labeled(WidgetType::Button, enabled, label),
    });
    if enabled && (response.hovered() || response.has_focus()) {
        ui.painter()
            .rect_filled(rect, 4.0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    focus_ring(ui, &response, rect, 4.0);
    paint_icon(
        ui.painter(),
        Rect::from_center_size(
            Pos2::new(rect.left() + 13., rect.center().y),
            Vec2::splat(16.),
        ),
        icon,
        ink,
    );
    ui.painter().galley(
        Pos2::new(rect.left() + 29., rect.center().y - galley.size().y / 2.),
        galley,
        ink,
    );
    if on == Some(true) {
        paint_icon(
            ui.painter(),
            Rect::from_center_size(
                Pos2::new(rect.right() - 12., rect.center().y),
                Vec2::splat(14.),
            ),
            Icon::Check,
            crate::ui::accent(ui),
        );
    }
    response.on_hover_cursor(pointer(enabled))
}

/// A line of a list to choose from: a box with a check, an icon and a name.
#[cfg_attr(not(feature = "catalog-revamp"), allow(dead_code))]
pub fn check_item(ui: &mut Ui, icon: Icon, label: &str, on: bool) -> Response {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let ink = ui.visuals().text_color();
    let galley = ui.painter().layout_no_wrap(label.into(), font, ink);
    let width = (galley.size().x + 62.).max(ui.available_width());
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 26.), Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, enabled, on, label));
    let painter = ui.painter();
    if response.hovered() || response.has_focus() {
        painter.rect_filled(rect, 4.0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    focus_ring(ui, &response, rect, 4.0);
    let at = |x: f32, side: f32| {
        Rect::from_center_size(
            Pos2::new(rect.left() + x, rect.center().y),
            Vec2::splat(side),
        )
    };
    let accent = crate::ui::accent(ui);
    if on {
        painter.rect_filled(at(14., 16.), 4.0, accent);
        paint_icon(painter, at(14., 12.), Icon::Check, Color32::WHITE);
    } else {
        let line = Stroke::new(1.0_f32, ui.visuals().weak_text_color());
        painter.rect_stroke(at(14., 15.), 4.0, line, StrokeKind::Inside);
    }
    paint_icon(painter, at(37., 16.), icon, ink);
    let text = Pos2::new(rect.left() + 52., rect.center().y - galley.size().y / 2.);
    painter.galley(text, galley, ink);
    response.on_hover_cursor(pointer(enabled))
}

/// `menu_item` that opens a menu beside it.
#[cfg_attr(not(feature = "catalog-revamp"), allow(dead_code))]
pub fn menu_more<R>(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    add: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let inner = ui.scope(|ui| {
        ui.spacing_mut().button_padding.x = 29.;
        ui.menu_button(label, add)
    });
    let out = inner.inner;
    let rect = out.response.rect;
    let ink = ui.visuals().text_color();
    let place = Pos2::new(rect.left() + 13., rect.center().y);
    let place = Rect::from_center_size(place, Vec2::splat(16.));
    paint_icon(ui.painter(), place, icon, ink);
    out.inner
}

/// `small_icon` that opens a menu.
#[cfg_attr(not(feature = "catalog-revamp"), allow(dead_code))]
pub fn small_menu(ui: &mut Ui, icon: Icon, tooltip: &str, add: impl FnOnce(&mut Ui)) {
    // No letters: they would make it higher than the other small icons.
    let button = egui::Button::new(egui::RichText::new("").size(1.))
        .frame(false)
        .min_size(Vec2::splat(22.));
    ui.spacing_mut().button_padding = Vec2::ZERO;
    ui.spacing_mut().interact_size.y = 22.;
    let response = egui::menu::menu_custom_button(ui, button, add).response;
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, tooltip));
    let rect = response.rect;
    if response.hovered() {
        ui.painter().rect_filled(rect, 5.0, hover_fill(ui));
    }
    focus_ring(ui, &response, rect, 4.0);
    let color = ui
        .visuals()
        .text_color()
        .gamma_multiply(if response.hovered() { 0.95 } else { 0.55 });
    paint_icon(ui.painter(), rect.shrink(4.0), icon, color);
    response
        .on_hover_cursor(pointer(enabled))
        .on_hover_text(tooltip);
}

/// An icon-only button that opens a menu. Unlike `ui::icon_menu` it tells
/// its name (the tooltip) to assistive technology and shows focus and the
/// disabled state; `why` explains a disabled button.
#[cfg_attr(not(feature = "catalog-revamp"), allow(dead_code))]
pub fn icon_menu_button<R>(
    ui: &mut Ui,
    icon: Icon,
    tooltip: &str,
    enabled: bool,
    why: &str,
    add: impl FnOnce(&mut Ui) -> R,
) -> (Response, Option<R>) {
    let inner = ui.add_enabled_ui(enabled, |ui| {
        let button = egui::Button::new("")
            .frame(false)
            .min_size(Vec2::splat(28.));
        egui::menu::menu_custom_button(ui, button, add)
    });
    let response = inner.inner.response;
    let out = inner.inner.inner;
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, tooltip));
    let rect = response.rect;
    if enabled && (response.hovered() || response.has_focus()) {
        ui.painter().rect_filled(rect, 6.0, hover_fill(ui));
    }
    focus_ring(ui, &response, rect, 5.0);
    let color = if enabled {
        ui.visuals()
            .text_color()
            .gamma_multiply(if response.hovered() { 1. } else { 0.78 })
    } else {
        ui.visuals().weak_text_color()
    };
    paint_icon(ui.painter(), rect.shrink(5.6), icon, color);
    let response = response.on_hover_cursor(pointer(enabled));
    let response = if enabled {
        response.on_hover_text(tooltip)
    } else {
        response.on_disabled_hover_text(format!("{tooltip} — {why}"))
    };
    (response, out)
}

pub fn text_button(ui: &mut Ui, icon: Icon, label: &str, tooltip: &str) -> Response {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let galley = ui
        .painter()
        .layout_no_wrap(label.into(), font, ui.visuals().text_color());
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(galley.size().x + 43., 30.), Sense::click());
    let fill = if response.hovered() {
        ui.visuals().widgets.hovered.weak_bg_fill
    } else {
        ui.visuals().widgets.inactive.weak_bg_fill
    };
    ui.painter().rect_filled(rect, 6., fill);
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            6.,
            Stroke::new(1.0_f32, ui.visuals().selection.stroke.color),
            StrokeKind::Inside,
        );
    }
    paint_icon(
        ui.painter(),
        Rect::from_center_size(
            Pos2::new(rect.left() + 16., rect.center().y),
            Vec2::splat(17.),
        ),
        icon,
        ui.visuals().weak_text_color(),
    );
    ui.painter().galley(
        Pos2::new(rect.left() + 31., rect.center().y - galley.size().y / 2.),
        galley,
        ui.visuals().text_color(),
    );
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
    response
        .on_hover_text(tooltip)
        .on_hover_cursor(CursorIcon::PointingHand)
}

/// Draw an icon into any rectangle. Geometry uses a 24 by 24 design grid.
/// Strokes get round caps and joins (small discs at every vertex) so the
/// line icons read cleanly at 12–20 px; everything is vector, no images.
pub fn paint_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let scale = rect.width().min(rect.height()) / 24.0;
    let origin = rect.center() - Vec2::splat(12.0 * scale);
    let p = |x: f32, y: f32| origin + Vec2::new(x, y) * scale;
    let width = (1.7 * scale).max(1.0);
    let stroke = Stroke::new(width, color);
    let cap = |q: Pos2| {
        painter.circle_filled(q, width / 2., color);
    };
    let line = |a: (f32, f32), b: (f32, f32)| {
        painter.line_segment([p(a.0, a.1), p(b.0, b.1)], stroke);
        cap(p(a.0, a.1));
        cap(p(b.0, b.1));
    };
    let path = |points: &[(f32, f32)]| {
        let pts: Vec<Pos2> = points.iter().map(|&(x, y)| p(x, y)).collect();
        for &q in &pts {
            cap(q);
        }
        painter.add(Shape::line(pts, stroke));
    };
    let smooth = |points: &[(f32, f32)]| {
        let pts = points.iter().map(|&(x, y)| p(x, y)).collect();
        painter.add(Shape::line(pts, stroke));
    };
    let closed = |points: &[(f32, f32)]| {
        let pts: Vec<Pos2> = points.iter().map(|&(x, y)| p(x, y)).collect();
        for &q in &pts {
            cap(q);
        }
        painter.add(Shape::closed_line(pts, stroke));
    };
    let arc = |c: (f32, f32), r: f32, from: f32, to: f32| {
        let n = 18;
        let pts: Vec<Pos2> = (0..=n)
            .map(|k| {
                let a = (from + (to - from) * k as f32 / n as f32).to_radians();
                p(c.0 + r * a.cos(), c.1 + r * a.sin())
            })
            .collect();
        cap(pts[0]);
        cap(pts[n]);
        painter.add(Shape::line(pts, stroke));
    };
    let ring = |c: (f32, f32), r: f32| {
        painter.circle_stroke(p(c.0, c.1), r * scale, stroke);
    };
    let dot = |c: (f32, f32), r: f32| {
        painter.circle_filled(p(c.0, c.1), r * scale, color);
    };
    let rounded = |a: (f32, f32), b: (f32, f32), radius: f32| {
        painter.rect_stroke(
            Rect::from_min_max(p(a.0, a.1), p(b.0, b.1)),
            radius * scale,
            stroke,
            StrokeKind::Middle,
        );
    };
    match icon {
        Icon::Close => {
            line((6.5, 6.5), (17.5, 17.5));
            line((17.5, 6.5), (6.5, 17.5));
        }
        Icon::Plus => {
            line((5.5, 12.), (18.5, 12.));
            line((12., 5.5), (12., 18.5));
        }
        Icon::Minus => line((5.5, 12.), (18.5, 12.)),
        Icon::Check => path(&[(5., 12.5), (9.8, 17.), (19., 7.)]),
        Icon::ChevronDown => path(&[(6., 9.5), (12., 15.5), (18., 9.5)]),
        Icon::ChevronUp => path(&[(6., 14.5), (12., 8.5), (18., 14.5)]),
        Icon::ChevronLeft => path(&[(14.5, 6.), (8.5, 12.), (14.5, 18.)]),
        Icon::ChevronRight => path(&[(9.5, 6.), (15.5, 12.), (9.5, 18.)]),
        Icon::Help => {
            ring((12., 12.), 9.);
            arc((12., 9.6), 2.6, 190., 395.);
            path(&[(13.9, 11.4), (12., 12.8), (12., 13.8)]);
            dot((12., 16.9), 1.05);
        }
        Icon::Edit => {
            closed(&[
                (5., 19.),
                (5.8, 15.2),
                (15.6, 5.4),
                (18.6, 8.4),
                (8.8, 18.2),
            ]);
            line((13.6, 7.4), (16.6, 10.4));
        }
        Icon::Fold => {
            path(&[(7., 8.), (12., 13.), (17., 8.)]);
            line((6., 18.), (18., 18.));
        }
        Icon::Sticky => {
            closed(&[(5., 4.5), (19., 4.5), (19., 14.), (14., 19.5), (5., 19.5)]);
            path(&[(14., 19.5), (14., 14.), (19., 14.)]);
        }
        Icon::StickyPlus => {
            closed(&[(5., 4.5), (19., 4.5), (19., 14.), (14., 19.5), (5., 19.5)]);
            path(&[(14., 19.5), (14., 14.), (19., 14.)]);
            line((9., 9.5), (14., 9.5));
            line((11.5, 7.), (11.5, 12.));
        }
        Icon::Search => {
            ring((10.8, 10.8), 6.3);
            line((15.5, 15.5), (19.5, 19.5));
        }
        Icon::Calendar | Icon::Upcoming | Icon::Today => {
            rounded((4., 5.5), (20., 20.), 2.5);
            line((8.5, 3.5), (8.5, 7.));
            line((15.5, 3.5), (15.5, 7.));
            match icon {
                Icon::Today => {
                    painter.text(
                        p(12., 14.3),
                        egui::Align2::CENTER_CENTER,
                        chrono::Local::now().format("%-d").to_string(),
                        egui::FontId::proportional(8.5 * scale),
                        color,
                    );
                }
                Icon::Upcoming => {
                    line((4., 10.), (20., 10.));
                    path(&[(10.5, 12.5), (13.5, 15.), (10.5, 17.5)]);
                }
                _ => {
                    line((4., 10.), (20., 10.));
                    for (x, y) in [(8.5, 13.8), (12., 13.8), (15.5, 13.8), (8.5, 17.)] {
                        dot((x, y), 0.95);
                    }
                }
            }
        }
        Icon::Folder => {
            closed(&[
                (3.5, 6.5),
                (3.5, 18.5),
                (20.5, 18.5),
                (20.5, 8.5),
                (12., 8.5),
                (10., 5.),
                (4.5, 5.),
            ]);
        }
        Icon::Settings => {
            ring((12., 12.), 2.8);
            ring((12., 12.), 6.6);
            for k in 0..8 {
                let a = (k as f32 * 45.).to_radians();
                line(
                    (12. + 6.6 * a.cos(), 12. + 6.6 * a.sin()),
                    (12. + 8.9 * a.cos(), 12. + 8.9 * a.sin()),
                );
            }
        }
        Icon::Stand => {
            rounded((4.5, 3.5), (19.5, 15.), 2.);
            line((4.5, 7.), (19.5, 7.));
            line((9., 15.), (6.5, 20.5));
            line((15., 15.), (17.5, 20.5));
            line((12., 15.), (12., 20.5));
        }
        Icon::Pin => {
            closed(&[
                (9., 4.),
                (15., 4.),
                (14.2, 9.),
                (17., 12.5),
                (7., 12.5),
                (9.8, 9.),
            ]);
            line((12., 12.5), (12., 20.));
        }
        Icon::Alarm => {
            ring((12., 13.), 7.3);
            path(&[(12., 9.3), (12., 13.), (14.6, 14.6)]);
            line((4.2, 6.2), (6.8, 3.8));
            line((19.8, 6.2), (17.2, 3.8));
        }
        Icon::Palette => {
            ring((12., 12.), 8.8);
            for (x, y) in [(8.3, 9.), (12., 7.2), (15.7, 9.), (8.6, 13.4)] {
                dot((x, y), 1.25);
            }
            ring((14.6, 14.6), 1.9);
        }
        Icon::Lock => {
            rounded((5., 11.), (19., 20.), 2.2);
            arc((12., 8.), 3.8, 180., 360.);
            line((8.2, 8.), (8.2, 11.));
            line((15.8, 8.), (15.8, 11.));
            dot((12., 15.5), 1.2);
        }
        Icon::Maximize => rounded((5., 5.), (19., 19.), 2.2),
        Icon::Restore => {
            rounded((5., 9.), (15., 19.), 2.);
            path(&[
                (9., 6.5),
                (9.5, 5.),
                (17., 5.),
                (19., 7.),
                (19., 14.5),
                (17.5, 15.),
            ]);
        }
        Icon::Star => closed(&[
            (12., 3.8),
            (14.5, 8.9),
            (20., 9.6),
            (16., 13.4),
            (17., 18.9),
            (12., 16.3),
            (7., 18.9),
            (8., 13.4),
            (4., 9.6),
            (9.5, 8.9),
        ]),
        Icon::Opacity => {
            ring((12., 12.), 8.3);
            let half: Vec<Pos2> = (0..=18)
                .map(|k| {
                    let a = (90. + 180. * k as f32 / 18.).to_radians();
                    p(12. + 8.3 * a.cos(), 12. + 8.3 * a.sin())
                })
                .collect();
            painter.add(Shape::convex_polygon(half, color, Stroke::NONE));
        }
        Icon::Menu => {
            line((4.5, 7.), (19.5, 7.));
            line((4.5, 12.), (19.5, 12.));
            line((4.5, 17.), (19.5, 17.));
        }
        Icon::Sidebar => {
            rounded((3.5, 4.5), (20.5, 19.5), 2.5);
            line((9.5, 4.5), (9.5, 19.5));
        }
        Icon::SplitView => {
            rounded((3.5, 4.5), (20.5, 19.5), 2.5);
            line((14.5, 4.5), (14.5, 19.5));
        }
        Icon::EdgeIn => {
            line((19.5, 4.5), (19.5, 19.5));
            line((4.5, 12.), (15., 12.));
            path(&[(11., 7.8), (15.2, 12.), (11., 16.2)]);
        }
        Icon::EdgeOut => {
            line((19.5, 4.5), (19.5, 19.5));
            line((4.8, 12.), (15.2, 12.));
            path(&[(9., 7.8), (4.8, 12.), (9., 16.2)]);
        }
        Icon::EdgeOutLeft => {
            line((4.5, 4.5), (4.5, 19.5));
            line((8.8, 12.), (19.2, 12.));
            path(&[(15., 7.8), (19.2, 12.), (15., 16.2)]);
        }
        Icon::Detach => {
            path(&[(14., 4.), (20., 4.), (20., 10.)]);
            line((20., 4.), (11.5, 12.5));
            path(&[
                (17.5, 13.5),
                (17.5, 18.),
                (16., 19.5),
                (6., 19.5),
                (4.5, 18.),
                (4.5, 8.),
                (6., 6.5),
                (10.5, 6.5),
            ]);
        }
        Icon::Filter => {
            line((4.5, 7.), (19.5, 7.));
            line((7.5, 12.), (16.5, 12.));
            line((10.5, 17.), (13.5, 17.));
        }
        Icon::PlusCircle => {
            painter.circle_filled(p(12., 12.), 9.5 * scale, color);
            let s = Stroke::new((1.8 * scale).max(1.0), Color32::WHITE);
            painter.line_segment([p(8., 12.), p(16., 12.)], s);
            painter.line_segment([p(12., 8.), p(12., 16.)], s);
        }
        Icon::Home => {
            path(&[(4., 11.), (12., 4.5), (20., 11.)]);
            path(&[(6.5, 9.5), (6.5, 19.5), (17.5, 19.5), (17.5, 9.5)]);
            path(&[(10., 19.5), (10., 14.5), (14., 14.5), (14., 19.5)]);
        }
        Icon::Notes => {
            rounded((5., 3.5), (19., 20.5), 2.5);
            line((8.5, 8.5), (15.5, 8.5));
            line((8.5, 12.), (15.5, 12.));
            line((8.5, 15.5), (12.5, 15.5));
        }
        Icon::Book => {
            closed(&[
                (12., 6.5),
                (8.5, 5.),
                (4., 5.),
                (4., 18.),
                (8.5, 18.),
                (12., 19.5),
            ]);
            closed(&[
                (12., 6.5),
                (15.5, 5.),
                (20., 5.),
                (20., 18.),
                (15.5, 18.),
                (12., 19.5),
            ]);
        }
        Icon::Grid => {
            for (x, y) in [(4.5, 4.5), (13., 4.5), (4.5, 13.), (13., 13.)] {
                rounded((x, y), (x + 6.5, y + 6.5), 1.6);
            }
        }
        Icon::More => {
            for x in [6., 12., 18.] {
                dot((x, 12.), 1.55);
            }
        }
        Icon::Trash => {
            line((4.5, 7.), (19.5, 7.));
            path(&[(9.5, 7.), (9.5, 4.5), (14.5, 4.5), (14.5, 7.)]);
            path(&[(6.5, 7.), (7.3, 19.5), (16.7, 19.5), (17.5, 7.)]);
            line((10.3, 11.), (10.3, 16.));
            line((13.7, 11.), (13.7, 16.));
        }
        Icon::Eye | Icon::EyeOff | Icon::EyeAll => {
            // EyeAll draws a smaller eye inside four corner brackets.
            let (half, height) = if icon == Icon::EyeAll {
                (6.5, 4.2)
            } else {
                (9.5, 6.2)
            };
            let lid = |sign: f32| -> Vec<(f32, f32)> {
                (0..=16)
                    .map(|k| {
                        let t = k as f32 / 16.;
                        let x = 12. - half + 2. * half * t;
                        (x, 12. + sign * height * (std::f32::consts::PI * t).sin())
                    })
                    .collect()
            };
            path(&lid(-1.));
            path(&lid(1.));
            ring((12., 12.), if icon == Icon::EyeAll { 2. } else { 2.9 });
            match icon {
                Icon::EyeOff => line((4.5, 4.5), (19.5, 19.5)),
                Icon::EyeAll => {
                    for (x, y, dx, dy) in [
                        (3.5, 3.5, 1., 1.),
                        (20.5, 3.5, -1., 1.),
                        (3.5, 20.5, 1., -1.),
                        (20.5, 20.5, -1., -1.),
                    ] {
                        path(&[(x + 4. * dx, y), (x, y), (x, y + 4. * dy)]);
                    }
                }
                _ => {}
            }
        }
        Icon::Bell => {
            path(&[
                (6., 16.5),
                (6., 11.),
                (7.2, 7.4),
                (9.6, 5.4),
                (12., 4.8),
                (14.4, 5.4),
                (16.8, 7.4),
                (18., 11.),
                (18., 16.5),
            ]);
            line((4.5, 16.5), (19.5, 16.5));
            arc((12., 18.6), 2., 0., 180.);
        }
        Icon::Restore2 => {
            arc((12.5, 12.5), 7.5, 200., 520.);
            path(&[(4.2, 5.5), (4.6, 10.), (9., 9.6)]);
        }
        Icon::Arrange => {
            rounded((4., 4.5), (10.5, 10.5), 1.6);
            rounded((4., 13.5), (10.5, 19.5), 1.6);
            line((14., 7.5), (20., 7.5));
            line((14., 16.5), (20., 16.5));
        }
        Icon::FolderPlus => {
            // The folder outline stays open where the plus sits.
            path(&[
                (12.5, 18.5),
                (3.5, 18.5),
                (3.5, 6.5),
                (4.5, 5.),
                (10., 5.),
                (12., 8.5),
                (20.5, 8.5),
                (20.5, 12.),
            ]);
            line((14., 17.), (21., 17.));
            line((17.5, 13.5), (17.5, 20.5));
        }
        Icon::Sort => {
            line((4., 6.5), (13., 6.5));
            line((4., 12.), (10.5, 12.));
            line((4., 17.5), (8., 17.5));
            line((17., 5.), (17., 19.));
            path(&[(14., 16.), (17., 19.), (20., 16.)]);
        }
        Icon::SelectMulti => {
            rounded((3.5, 3.5), (11.5, 11.5), 2.);
            path(&[(5.6, 7.7), (7.2, 9.3), (9.7, 6.1)]);
            rounded((3.5, 12.5), (11.5, 20.5), 2.);
            path(&[(5.6, 16.7), (7.2, 18.3), (9.7, 15.1)]);
            line((14.5, 7.5), (20.5, 7.5));
            line((14.5, 16.5), (20.5, 16.5));
        }
        Icon::AutoSort => {
            // A wand and what it does.
            line((4.5, 19.5), (13.5, 10.5));
            for (x, y, r) in [(16.5, 7., 3.2), (8.5, 6., 2.1), (19., 15., 2.1)] {
                line((x - r, y), (x + r, y));
                line((x, y - r), (x, y + r));
            }
        }
        Icon::MoveFolder => {
            closed(&[
                (3.5, 6.5),
                (3.5, 18.5),
                (20.5, 18.5),
                (20.5, 8.5),
                (12., 8.5),
                (10., 5.),
                (4.5, 5.),
            ]);
            line((8., 13.5), (15.5, 13.5));
            path(&[(13., 11.), (15.5, 13.5), (13., 16.)]);
        }
        Icon::Undo => {
            path(&[(9., 5.5), (4.5, 10.), (9., 14.5)]);
            line((4.5, 10.), (14., 10.));
            arc((14., 14.5), 4.5, -90., 90.);
            line((14., 19.), (9., 19.));
        }
        Icon::Redo => {
            path(&[(15., 5.5), (19.5, 10.), (15., 14.5)]);
            line((19.5, 10.), (10., 10.));
            arc((10., 14.5), 4.5, 270., 90.);
            line((10., 19.), (15., 19.));
        }
        Icon::Unlink => {
            line((11., 8.), (8., 8.));
            arc((8., 12.), 4., 270., 90.);
            line((8., 16.), (11., 16.));
            line((13., 8.), (16., 8.));
            arc((16., 12.), 4., -90., 90.);
            line((16., 16.), (13., 16.));
            line((12., 3.5), (12., 5.5));
            line((12., 18.5), (12., 20.5));
        }
        Icon::ProjectManage => {
            rounded((4., 4.), (10.5, 10.5), 1.6);
            rounded((13.5, 4.), (20., 10.5), 1.6);
            rounded((4., 13.5), (10.5, 20.), 1.6);
            ring((16.8, 16.8), 2.);
            for k in 0..6 {
                let a = (k as f32 * 60.).to_radians();
                line(
                    (16.8 + 3.2 * a.cos(), 16.8 + 3.2 * a.sin()),
                    (16.8 + 4.4 * a.cos(), 16.8 + 4.4 * a.sin()),
                );
            }
        }
        Icon::ExpandAll => {
            path(&[(6., 6.), (12., 11.), (18., 6.)]);
            path(&[(6., 13.), (12., 18.), (18., 13.)]);
        }
        Icon::CollapseAll => {
            path(&[(6., 11.), (12., 6.), (18., 11.)]);
            path(&[(6., 18.), (12., 13.), (18., 18.)]);
        }
        Icon::History => {
            arc((12.5, 12.), 7.5, 200., 520.);
            path(&[(4.2, 5.), (4.6, 9.5), (9., 9.1)]);
            path(&[(12.5, 8.), (12.5, 12.), (15., 13.6)]);
        }
        Icon::CircleCheck => {
            ring((12., 12.), 8.5);
            path(&[(8., 12.3), (10.9, 15.), (16., 9.3)]);
        }
        Icon::Circle => ring((12., 12.), 8.5),
        Icon::Export => {
            line((12., 4.), (12., 15.));
            path(&[(7.5, 8.5), (12., 4.), (16.5, 8.5)]);
            path(&[(4.5, 14.5), (4.5, 19.5), (19.5, 19.5), (19.5, 14.5)]);
        }
        Icon::Cut => {
            ring((6., 6.), 3.);
            ring((6., 18.), 3.);
            line((8.2, 8.2), (20., 20.));
            line((8.2, 15.8), (20., 4.));
        }
        Icon::Copy => {
            // The back sheet shows only where the front one leaves it.
            path(&[(15.5, 8.), (15.5, 4.5), (4.5, 4.5), (4.5, 15.5), (8., 15.5)]);
            rounded((8.5, 8.5), (19.5, 19.5), 2.);
        }
        Icon::Flag => {
            line((6., 3.5), (6., 20.5));
            closed(&[(6., 4.5), (18.5, 4.5), (15.5, 8.75), (18.5, 13.), (6., 13.)]);
        }
        Icon::Preset => {
            closed(&[(12., 4.), (20., 8.5), (12., 13.), (4., 8.5)]);
            path(&[(4., 12.5), (12., 17.), (20., 12.5)]);
            path(&[(4., 16.), (12., 20.5), (20., 16.)]);
        }
        Icon::Cards => {
            for x in [3.5, 12.5] {
                rounded((x, 5.), (x + 8., 19.), 1.8);
                line((x + 2.5, 9.), (x + 6., 9.));
                line((x + 2.5, 12.5), (x + 6., 12.5));
                line((x + 2.5, 16.), (x + 4.5, 16.));
            }
        }
        Icon::RowAbove => {
            rounded((3.5, 13.), (20.5, 20.), 1.5);
            line((12., 4.), (12., 10.));
            line((9., 7.), (15., 7.));
        }
        Icon::RowBelow => {
            rounded((3.5, 4.), (20.5, 11.), 1.5);
            line((12., 14.), (12., 20.));
            line((9., 17.), (15., 17.));
        }
        Icon::ColLeft => {
            rounded((13., 3.5), (20., 20.5), 1.5);
            line((4., 12.), (10., 12.));
            line((7., 9.), (7., 15.));
        }
        Icon::ColRight => {
            rounded((4., 3.5), (11., 20.5), 1.5);
            line((14., 12.), (20., 12.));
            line((17., 9.), (17., 15.));
        }
        Icon::RowDelete => {
            rounded((3.5, 4.), (20.5, 11.), 1.5);
            line((9.8, 14.8), (14.2, 19.2));
            line((14.2, 14.8), (9.8, 19.2));
        }
        Icon::ColDelete => {
            rounded((4., 3.5), (11., 20.5), 1.5);
            line((14.8, 9.8), (19.2, 14.2));
            line((19.2, 9.8), (14.8, 14.2));
        }
        Icon::CellsMerge => {
            rounded((3., 5.), (21., 19.), 1.5);
            line((5.5, 12.), (10., 12.));
            path(&[(8., 9.8), (10.2, 12.), (8., 14.2)]);
            line((18.5, 12.), (14., 12.));
            path(&[(16., 9.8), (13.8, 12.), (16., 14.2)]);
        }
        Icon::CellsSplit => {
            rounded((3., 5.), (21., 19.), 1.5);
            line((12., 5.), (12., 19.));
            path(&[(8.2, 9.8), (6., 12.), (8.2, 14.2)]);
            path(&[(15.8, 9.8), (18., 12.), (15.8, 14.2)]);
        }
        Icon::ColsEqual => {
            rounded((3., 5.), (21., 19.), 1.5);
            line((9., 5.), (9., 19.));
            line((15., 5.), (15., 19.));
        }
        Icon::RowsEqual => {
            rounded((3., 4.5), (21., 19.5), 1.5);
            line((3., 9.5), (21., 9.5));
            line((3., 14.5), (21., 14.5));
        }
        Icon::Fill => {
            closed(&[(4., 12.), (11., 5.), (18., 12.), (11., 19.)]);
            line((8., 3.), (12.5, 7.5));
            line((4., 12.), (18., 12.));
            dot((20.4, 17.6), 1.7);
        }
        Icon::CopyText => {
            path(&[(15.5, 5.5), (15.5, 3.5), (4., 3.5), (4., 15.), (6., 15.)]);
            rounded((8.5, 8.), (20.5, 20.5), 2.);
            line((11.5, 12.), (17.5, 12.));
            line((11.5, 16.), (15.5, 16.));
        }
        Icon::TextStyle => {
            path(&[(6.5, 16.), (12., 3.5), (17.5, 16.)]);
            line((8.7, 11.5), (15.3, 11.5));
            line((4.5, 20.5), (19.5, 20.5));
        }
        // The letters as at the foot of a memo.
        Icon::Bold => {
            let bow = [(17., 6.), (17., 9.), (13., 12.), (6., 12.)];
            smooth(&[&[(6., 20.), (6., 4.), (13., 4.)], &bow[..]].concat());
            smooth(&[(13., 12.), (18., 14.), (18., 18.), (14., 20.), (6., 20.)]);
        }
        Icon::Italic => {
            smooth(&[(10., 4.), (20., 4.)]);
            smooth(&[(5., 20.), (15., 20.)]);
            smooth(&[(15., 4.), (10., 20.)]);
        }
        Icon::Underline => {
            let bowl = [(6., 4.), (6., 12.), (8., 16.), (12., 17.), (16., 16.)];
            smooth(&[&bowl[..], &[(18., 12.), (18., 4.)]].concat());
            smooth(&[(4., 21.), (20., 21.)]);
        }
        Icon::Strike => {
            let top = [(18., 6.), (15., 3.), (9., 3.), (6., 6.), (7., 9.)];
            let foot = [(16., 15.), (18., 18.), (15., 21.), (9., 21.), (6., 19.)];
            smooth(&[top, foot].concat());
            smooth(&[(3., 12.), (21., 12.)]);
        }
        Icon::AlignLeft | Icon::AlignCenter | Icon::AlignRight => {
            for (y, w) in [(5.5, 17.), (9.8, 10.), (14.2, 17.), (18.5, 10.)] {
                let x = match icon {
                    Icon::AlignLeft => 3.5,
                    Icon::AlignCenter => 12. - w / 2.,
                    _ => 20.5 - w,
                };
                line((x, y), (x + w, y));
            }
        }
    }
}

/// An icon-only button that opens a menu and shows an on state (a filter
/// in use, say): filled like `toggle_icon` and told as selected.
#[cfg_attr(not(feature = "catalog-revamp"), allow(dead_code))]
pub fn icon_menu_toggle<R>(
    ui: &mut Ui,
    icon: Icon,
    tooltip: &str,
    on: bool,
    add: impl FnOnce(&mut Ui) -> R,
) -> (Response, Option<R>) {
    let button = egui::Button::new("")
        .frame(false)
        .min_size(Vec2::splat(28.));
    let inner = egui::menu::menu_custom_button(ui, button, add);
    let response = inner.response;
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::selected(WidgetType::Button, enabled, on, tooltip));
    let rect = response.rect;
    if on {
        ui.painter()
            .rect_filled(rect, 6.0, ui.visuals().selection.bg_fill);
    } else if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 6.0, hover_fill(ui));
    }
    focus_ring(ui, &response, rect, 5.0);
    let color = if on {
        crate::ui::accent(ui)
    } else {
        ui.visuals()
            .text_color()
            .gamma_multiply(if response.hovered() { 1. } else { 0.78 })
    };
    paint_icon(ui.painter(), rect.shrink(5.6), icon, color);
    (
        response
            .on_hover_cursor(pointer(true))
            .on_hover_text(tooltip),
        inner.inner,
    )
}
