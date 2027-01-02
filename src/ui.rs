//! Shared visual language: colors, type scale, compact controls and
//! dialogs that open as real windows instead of being clipped by a parent.
use crate::icons::{paint_icon, Icon};
use eframe::egui::{
    self, Color32, CornerRadius, FontId, Id, Pos2, Rect, Response, RichText, Sense, Stroke,
    StrokeKind, Ui, Vec2, ViewportBuilder, ViewportClass, ViewportId,
};
use std::hash::Hash;

/// Text in the middle of `rect`, cut with "…". Returns whether it was cut.
pub(crate) fn one_line(ui: &egui::Ui, rect: Rect, text: RichText) -> bool {
    let galley = egui::WidgetText::from(text).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        rect.width().max(8.),
        egui::TextStyle::Body,
    );
    let cut = galley.elided;
    let at = Pos2::new(rect.left(), rect.center().y - galley.size().y / 2.);
    ui.painter().galley(at, galley, t(ui).ink);
    cut
}

pub const ACCENT: Color32 = Color32::from_rgb(91, 89, 204);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(228, 229, 253);
pub const BLUE: Color32 = Color32::from_rgb(71, 100, 201);
const CORAL: Color32 = Color32::from_rgb(217, 87, 56);

pub const MEMO_YELLOW: Color32 = Color32::from_rgb(255, 218, 95);
const OCHRE: Color32 = Color32::from_rgb(117, 79, 10);
/// Red days where the accent is another color.
const RED: Color32 = Color32::from_rgb(204, 62, 56);

/// The colors of a window: those of the program, or of its own theme (the
/// calendar's).
#[derive(Clone, Copy, PartialEq)]
pub struct Palette {
    pub tone: Tone,
    pub accent: Color32,
    /// Links, Saturdays.
    pub blue: Color32,
    /// Sundays and holidays.
    pub red: Color32,
    /// Behind groups of settings and other quiet areas.
    pub faint_bg: Color32,
    pub dark: bool,
    /// Which light design: 0 paper, 1 coral, 2 indigo.
    pub variant: usize,
}
impl Palette {
    pub fn dark(brighter: bool) -> Self {
        Self {
            tone: theme_tone(true, brighter),
            accent: CORAL,
            blue: Color32::from_rgb(56, 110, 196),
            red: CORAL,
            faint_bg: if brighter {
                Color32::from_rgb(54, 54, 52)
            } else {
                Color32::from_rgb(35, 35, 34)
            },
            dark: true,
            variant: 1,
        }
    }
    pub fn light(variant: usize) -> Self {
        let variant = variant.min(2);
        Self {
            tone: light_tone(variant),
            accent: accent_for(variant),
            blue: if variant < 2 {
                Color32::from_rgb(56, 110, 196)
            } else {
                BLUE
            },
            red: if variant == 1 { CORAL } else { RED },
            faint_bg: match variant {
                0 => Color32::WHITE,
                1 => Color32::from_rgb(250, 250, 248),
                _ => Color32::from_rgb(241, 244, 251),
            },
            dark: false,
            variant,
        }
    }
}

/// The palette last installed for this window, or the program's.
fn palette(ui: &Ui) -> Palette {
    let own = Id::new(("palette", ui.ctx().viewport_id()));
    let p = ui.data(|d| {
        d.get_temp::<Palette>(own)
            .or_else(|| d.get_temp(Id::new("palette")))
    });
    let dark = ui.visuals().dark_mode;
    match p {
        Some(p) if p.dark == dark => p,
        // The paper of a memo is light in a dark program too.
        _ if dark => Palette::dark(false),
        _ => Palette::light(1),
    }
}
pub fn variant(ui: &Ui) -> usize {
    palette(ui).variant
}
/// The yellow paper design.
pub fn paper(ui: &Ui) -> bool {
    variant(ui) == 0
}
pub fn accent(ui: &Ui) -> Color32 {
    palette(ui).accent
}
pub fn blue(ui: &Ui) -> Color32 {
    palette(ui).blue
}
pub fn red(ui: &Ui) -> Color32 {
    palette(ui).red
}
pub fn t(ui: &Ui) -> Tone {
    palette(ui).tone
}

/// Fill for selected controls on the main workspace.
pub fn workspace_highlight(ui: &Ui) -> Color32 {
    if paper(ui) {
        MEMO_YELLOW
    } else {
        t(ui).accent_soft
    }
}
pub fn accent_for(variant: usize) -> Color32 {
    match variant {
        0 => OCHRE,
        2 => ACCENT,
        _ => CORAL,
    }
}

/// What the program looks like: the colors and the font of all its windows.
#[derive(Clone, PartialEq)]
pub struct Look {
    pub dark: bool,
    pub brighter: bool,
    /// The light design (see [`Palette::light`]).
    pub light: usize,
    pub font: String,
    /// In points, as in a word processor.
    pub font_size: f32,
}
impl Look {
    pub fn palette(&self) -> Palette {
        if self.dark {
            Palette::dark(self.brighter)
        } else {
            Palette::light(self.light)
        }
    }
    /// Installs the look for the window `ctx` draws.
    pub fn apply(&self, ctx: &egui::Context) {
        self.apply_with(ctx, self.palette());
    }
    /// The same with other colors.
    pub fn apply_with(&self, ctx: &egui::Context, palette: Palette) {
        let selected = egui::FontFamily::Name(self.font.clone().into());
        let family = if ctx.fonts(|f| {
            f.lock()
                .fonts
                .definitions()
                .families
                .contains_key(&selected)
        }) {
            selected
        } else {
            egui::FontFamily::Proportional
        };
        apply(ctx, palette, family, self.font_size * 4. / 3.);
    }
    /// Makes this the look of every window that does not install its own
    /// ([`in_program_look`]).
    pub fn set_for_program(&self, ctx: &egui::Context) {
        let palette = self.palette();
        ctx.data_mut(|d| {
            d.insert_temp(Id::new("palette"), palette);
            d.insert_temp(Id::new("program_look"), self.clone());
        });
        self.apply(ctx);
    }
}

type Applied = (Palette, egui::FontFamily, u32);
fn applied_key() -> Id {
    Id::new("ui-applied")
}
/// Draws a dialog or a menu in the program's own look, whatever the window
/// around it looks like, which goes on in its look afterwards.
pub fn in_program_look<R>(ctx: &egui::Context, draw: impl FnOnce() -> R) -> R {
    let look = ctx.data(|d| d.get_temp::<Look>(Id::new("program_look")));
    let Some(look) = look else {
        return draw();
    };
    let applied = |ctx: &egui::Context| ctx.data(|d| d.get_temp::<Applied>(applied_key()));
    let before = (ctx.style(), applied(ctx));
    look.apply(ctx);
    let out = draw();
    if let (style, Some(was)) = before {
        if applied(ctx).as_ref() != Some(&was) {
            ctx.set_style(style);
            ctx.data_mut(|d| d.insert_temp(applied_key(), was));
        }
    }
    out
}

/// Color tokens resolved for the current light or dark theme.
#[derive(Clone, Copy, PartialEq)]
pub struct Tone {
    pub bg: Color32,
    pub sidebar: Color32,
    pub field: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub line: Color32,
    pub line_strong: Color32,
    pub ink: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub accent_soft: Color32,
}
pub fn tone(dark: bool) -> Tone {
    if dark {
        Tone {
            bg: Color32::from_rgb(30, 30, 29),
            sidebar: Color32::from_rgb(25, 25, 24),
            field: Color32::from_rgb(43, 43, 41),
            hover: Color32::from_rgb(50, 50, 48),
            pressed: Color32::from_rgb(60, 60, 57),
            line: Color32::from_rgb(52, 52, 50),
            line_strong: Color32::from_rgb(70, 70, 67),
            ink: Color32::from_rgb(234, 233, 229),
            muted: Color32::from_rgb(158, 157, 152),
            faint: Color32::from_rgb(110, 109, 105),
            accent_soft: Color32::from_rgb(70, 42, 34),
        }
    } else {
        Tone {
            bg: Color32::from_rgb(248, 249, 253),
            sidebar: Color32::from_rgb(235, 238, 248),
            field: Color32::from_rgb(234, 237, 248),
            hover: Color32::from_rgb(225, 229, 245),
            pressed: Color32::from_rgb(211, 216, 238),
            line: Color32::from_rgb(222, 226, 238),
            line_strong: Color32::from_rgb(200, 207, 225),
            ink: Color32::from_rgb(36, 43, 69),
            muted: Color32::from_rgb(102, 114, 143),
            faint: Color32::from_rgb(139, 150, 174),
            accent_soft: ACCENT_SOFT,
        }
    }
}

/// Paper, coral, and indigo workspace palettes.
pub fn light_tone(variant: usize) -> Tone {
    if variant == 0 {
        Tone {
            bg: Color32::from_rgb(250, 249, 244),
            sidebar: Color32::from_rgb(244, 241, 229),
            field: Color32::from_rgb(239, 237, 225),
            hover: Color32::from_rgb(244, 238, 209),
            pressed: Color32::from_rgb(237, 223, 166),
            line: Color32::from_rgb(223, 221, 206),
            line_strong: Color32::from_rgb(196, 191, 169),
            ink: Color32::from_rgb(47, 48, 36),
            muted: Color32::from_rgb(94, 95, 77),
            faint: Color32::from_rgb(109, 109, 91),
            accent_soft: Color32::from_rgb(255, 238, 171),
        }
    } else if variant == 2 {
        tone(false)
    } else {
        Tone {
            bg: Color32::WHITE,
            sidebar: Color32::from_rgb(248, 247, 245),
            field: Color32::from_rgb(242, 241, 238),
            hover: Color32::from_rgb(235, 234, 231),
            pressed: Color32::from_rgb(225, 224, 220),
            line: Color32::from_rgb(234, 233, 230),
            line_strong: Color32::from_rgb(214, 213, 209),
            ink: Color32::from_rgb(44, 43, 40),
            muted: Color32::from_rgb(120, 119, 115),
            faint: Color32::from_rgb(166, 165, 160),
            accent_soft: Color32::from_rgb(252, 237, 231),
        }
    }
}
const BRIGHTER_DARK_BG: Color32 = Color32::from_rgb(48, 48, 46);

pub fn theme_tone(dark: bool, brighter: bool) -> Tone {
    let base = tone(dark);
    if dark && brighter {
        Tone {
            bg: BRIGHTER_DARK_BG,
            sidebar: Color32::from_rgb(41, 41, 39),
            field: Color32::from_rgb(60, 60, 57),
            hover: Color32::from_rgb(68, 68, 65),
            pressed: Color32::from_rgb(78, 78, 75),
            line: Color32::from_rgb(68, 68, 65),
            line_strong: Color32::from_rgb(87, 87, 83),
            muted: Color32::from_rgb(176, 175, 169),
            faint: Color32::from_rgb(138, 137, 131),
            accent_soft: Color32::from_rgb(88, 54, 45),
            ..base
        }
    } else {
        base
    }
}

/// Installs colors, spacing and text sizes for the window `ctx` draws. `body`
/// is the size of ordinary text in points of the screen.
pub fn apply(ctx: &egui::Context, palette: Palette, family: egui::FontFamily, body: f32) {
    let own = Id::new(("palette", ctx.viewport_id()));
    ctx.data_mut(|d| d.insert_temp(own, palette));
    // Every window asks for its look every frame; the style is shared, so
    // build and install it only when what it is made of has changed.
    let want: Applied = (palette, family.clone(), body.to_bits());
    if ctx.data(|d| d.get_temp::<Applied>(applied_key())).as_ref() == Some(&want) {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(applied_key(), want));
    let (c, dark) = (palette.tone, palette.dark);
    let mut v = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    v.panel_fill = c.bg;
    v.window_fill = c.bg;
    v.faint_bg_color = palette.faint_bg;
    v.extreme_bg_color = c.field;
    v.code_bg_color = c.field;
    v.override_text_color = Some(c.ink);
    v.hyperlink_color = palette.blue;
    // Late memos, things that went wrong.
    v.error_fg_color = if dark {
        Color32::from_rgb(243, 132, 118)
    } else {
        Color32::from_rgb(196, 55, 45)
    };
    v.selection.bg_fill = c.accent_soft;
    v.selection.stroke = Stroke::new(1.0_f32, palette.accent);
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(8);
    v.window_stroke = Stroke::new(1.0_f32, c.line);
    v.window_shadow = egui::epaint::Shadow {
        offset: [0, 6],
        blur: 22,
        spread: 0,
        color: Color32::from_black_alpha(if dark { 90 } else { 28 }),
    };
    v.popup_shadow = egui::epaint::Shadow {
        offset: [0, 4],
        blur: 14,
        spread: 0,
        color: Color32::from_black_alpha(if dark { 90 } else { 24 }),
    };
    // A blinking caret would redraw (and present) its window about ten times
    // a second for as long as it is there; a steady caret costs nothing.
    v.text_cursor.blink = false;
    v.striped = false;
    v.slider_trailing_fill = true;
    v.handle_shape = egui::style::HandleShape::Circle;
    let radius = CornerRadius::same(6);
    let w = &mut v.widgets;
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, c.line);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, c.ink);
    w.noninteractive.corner_radius = radius;
    for (state, fill) in [
        (&mut w.inactive, c.field),
        (&mut w.hovered, c.hover),
        (&mut w.active, c.pressed),
        (&mut w.open, c.hover),
    ] {
        state.weak_bg_fill = fill;
        state.bg_fill = fill;
        state.bg_stroke = Stroke::NONE;
        state.corner_radius = radius;
        state.expansion = 0.;
        state.fg_stroke = Stroke::new(1.2_f32, c.ink);
    }
    w.inactive.bg_fill = c.line_strong;
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = Vec2::new(6., 6.);
        s.spacing.button_padding = Vec2::new(9., 4.);
        s.spacing.interact_size = Vec2::new(28., 26.);
        s.spacing.icon_width = 15.;
        s.spacing.icon_width_inner = 8.;
        s.spacing.icon_spacing = 6.;
        s.spacing.menu_margin = egui::Margin::same(6);
        s.spacing.window_margin = egui::Margin::same(14);
        s.spacing.combo_width = 120.;
        s.spacing.menu_width = 190.;
        s.spacing.indent = 16.;
        s.spacing.slider_width = 160.;
        s.spacing.scroll = egui::style::ScrollStyle::floating();
        s.spacing.scroll.bar_width = 8.;
        s.spacing.scroll.floating_allocated_width = 0.;
        s.spacing.scroll.dormant_handle_opacity = 0.;
        s.spacing.scroll.dormant_background_opacity = 0.;
        // Not a black bar under the pointer.
        s.spacing.scroll.active_handle_opacity = 0.35;
        s.spacing.scroll.interact_handle_opacity = 0.5;
        s.interaction.selectable_labels = false;
        // A tooltip shows only once the pointer has rested on a widget
        // (tooltip_delay). With egui's grace time, the tooltip of each icon
        // the pointer passed over popped up and went again at once, so
        // sweeping over a sticker's toolbar redrew the window on every frame.
        s.interaction.show_tooltips_only_when_still = false;
        s.interaction.tooltip_grace_time = 0.;
        let sizes = [
            (egui::TextStyle::Small, body * 0.86),
            (egui::TextStyle::Body, body),
            (egui::TextStyle::Button, body),
            (egui::TextStyle::Heading, body * 1.5),
            (egui::TextStyle::Monospace, body * 0.92),
        ];
        for (style, size) in sizes {
            s.text_styles.insert(
                style.clone(),
                FontId::new(
                    size,
                    if style == egui::TextStyle::Monospace {
                        egui::FontFamily::Monospace
                    } else {
                        family.clone()
                    },
                ),
            );
        }
    });
}

/// Muted helper text.
pub fn hint(ui: &mut Ui, text: impl Into<String>) -> Response {
    let c = t(ui).muted;
    ui.label(RichText::new(text.into()).small().color(c))
}

/// Small uppercase-style group label used in the sidebar and settings.
pub fn caption(ui: &mut Ui, text: &str) -> Response {
    let c = t(ui).faint;
    ui.label(RichText::new(text).size(11.5).color(c).strong())
}

/// Filled accent button for the single primary action of a view.
pub fn primary(ui: &mut Ui, text: &str) -> Response {
    let (fill, ink) = if paper(ui) {
        (MEMO_YELLOW, t(ui).ink)
    } else {
        (accent(ui), Color32::WHITE)
    };
    ui.add(
        egui::Button::new(RichText::new(text).color(ink).strong())
            .fill(fill)
            .corner_radius(6.),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Menu opened from an icon-only button.
pub fn icon_menu(ui: &mut Ui, icon: Icon, tooltip: &str, add: impl FnOnce(&mut Ui)) -> Response {
    let button = egui::Button::new(RichText::new("  ").size(12.))
        .frame(false)
        .min_size(Vec2::splat(28.));
    let r = egui::menu::menu_custom_button(ui, button, add).response;
    if r.hovered() {
        ui.painter().rect_filled(
            r.rect,
            6.,
            if ui.visuals().dark_mode {
                Color32::from_white_alpha(18)
            } else {
                Color32::from_black_alpha(10)
            },
        );
    }
    let color = ui
        .visuals()
        .text_color()
        .gamma_multiply(if r.hovered() { 1. } else { 0.78 });
    paint_icon(ui.painter(), r.rect.shrink(5.5), icon, color);
    r.on_hover_text(tooltip)
}

/// iOS-like segmented control. Returns true when the value changed.
pub fn segmented(ui: &mut Ui, value: &mut usize, labels: &[&str]) -> bool {
    let c = t(ui);
    let font = FontId::new(
        ui.style().text_styles[&egui::TextStyle::Button].size * 0.95,
        ui.style().text_styles[&egui::TextStyle::Button]
            .family
            .clone(),
    );
    let galleys: Vec<_> = labels
        .iter()
        .map(|l| {
            ui.painter()
                .layout_no_wrap((*l).into(), font.clone(), c.ink)
        })
        .collect();
    let text_width: f32 = galleys.iter().map(|g| g.size().x).sum();
    let padding =
        ((ui.available_width() - text_width - 5.) / labels.len().max(1) as f32).clamp(8., 22.);
    let widths: Vec<f32> = galleys.iter().map(|g| g.size().x + padding).collect();
    let height = 28.;
    let base = ui.next_auto_id();
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(widths.iter().sum::<f32>() + 4., height),
        Sense::hover(),
    );
    ui.painter().rect_filled(rect, 7., c.field);
    let mut x = rect.left() + 2.;
    let mut changed = false;
    for (i, (galley, w)) in galleys.into_iter().zip(widths).enumerate() {
        let r = Rect::from_min_size(Pos2::new(x, rect.top() + 2.), Vec2::new(w, height - 4.));
        let resp = ui
            .interact(r, base.with(("seg", i)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let selected = *value == i;
        if selected {
            ui.painter().rect_filled(
                r.translate(Vec2::new(0., 1.)),
                6.,
                Color32::from_black_alpha(14),
            );
            ui.painter().rect_filled(
                r,
                6.,
                if ui.visuals().dark_mode {
                    c.pressed
                } else if paper(ui) {
                    MEMO_YELLOW
                } else {
                    Color32::WHITE
                },
            );
        } else if resp.hovered() {
            ui.painter().rect_filled(r, 6., c.hover);
        }
        ui.painter().galley(
            r.center() - galley.size() / 2.,
            galley,
            if selected { c.ink } else { c.muted },
        );
        if resp.clicked() && !selected {
            *value = i;
            changed = true;
        }
        x += w;
    }
    changed
}

/// File-folder tabs size to their labels and flow onto another line at narrow widths.
pub fn workspace_tabs(ui: &mut Ui, selected: &mut usize, entries: &[(&str, Icon)]) {
    let c = t(ui);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(4., 3.);
        let font = egui::TextStyle::Button.resolve(ui.style());
        for (i, &(label, icon)) in entries.iter().enumerate() {
            let active = *selected == i;
            let ink = if active { c.ink } else { c.muted };
            let title = ui
                .painter()
                .layout_no_wrap(label.to_owned(), font.clone(), ink);
            let (rect, response) = ui.allocate_exact_size(
                Vec2::new(title.size().x + 40., title.size().y + 17.),
                Sense::click(),
            );
            let fill = if active {
                workspace_highlight(ui)
            } else if response.hovered() {
                c.hover
            } else {
                c.field
            };
            let radius = CornerRadius {
                nw: 8,
                ne: 8,
                sw: 1,
                se: 1,
            };
            ui.painter().rect_filled(rect, radius, fill);
            if active || response.has_focus() {
                ui.painter().line_segment(
                    [rect.left_bottom(), rect.right_bottom()],
                    Stroke::new(2_f32, if active { c.ink } else { accent(ui) }),
                );
            }
            paint_icon(
                ui.painter(),
                Rect::from_center_size(rect.left_center() + Vec2::new(15., 0.), Vec2::splat(15.)),
                icon,
                ink,
            );
            ui.painter().galley(
                Pos2::new(rect.left() + 28., rect.center().y - title.size().y * 0.5),
                title,
                ink,
            );
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, active, label)
            });
            if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                *selected = i;
            }
        }
    });
}

/// Text tabs with an accent underline for the selected one.
#[allow(dead_code)]
pub fn tabs(ui: &mut Ui, value: &mut usize, labels: &[&str]) -> bool {
    let c = t(ui);
    let mut changed = false;
    let base = ui.next_auto_id();
    let (bar, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.), Sense::hover());
    ui.painter().line_segment(
        [bar.left_bottom(), bar.right_bottom()],
        Stroke::new(1.0_f32, c.line),
    );
    let font = egui::TextStyle::Button.resolve(ui.style());
    let mut x = bar.left();
    for (i, label) in labels.iter().enumerate() {
        let selected = *value == i;
        let galley = ui.painter().layout_no_wrap(
            (*label).into(),
            font.clone(),
            if selected { c.ink } else { c.muted },
        );
        let r = Rect::from_min_size(
            Pos2::new(x, bar.top()),
            Vec2::new(galley.size().x + 20., 34.),
        );
        let resp = ui
            .interact(r, base.with(("tab", i)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if resp.hovered() && !selected {
            ui.painter()
                .rect_filled(r.shrink2(Vec2::new(2., 4.)), 6., c.hover);
        }
        ui.painter()
            .galley(r.center() - galley.size() / 2., galley, c.ink);
        if selected {
            ui.painter().line_segment(
                [
                    Pos2::new(r.left() + 6., r.bottom() - 1.),
                    Pos2::new(r.right() - 6., r.bottom() - 1.),
                ],
                Stroke::new(2.0_f32, accent(ui)),
            );
        }
        if resp.clicked() && !selected {
            *value = i;
            changed = true;
        }
        x = r.right() + 4.;
    }
    changed
}

/// A compact on/off switch.
pub fn switch(ui: &mut Ui, on: &mut bool) -> Response {
    let size = Vec2::new(32., 18.);
    let (rect, mut r) = ui.allocate_exact_size(size, Sense::click());
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    let how_on = ui.ctx().animate_bool_responsive(r.id, *on);
    let c = t(ui);
    ui.painter()
        .rect_filled(rect, 9., lerp_color(c.line_strong, accent(ui), how_on));
    let x = egui::lerp((rect.left() + 9.)..=(rect.right() - 9.), how_on);
    ui.painter()
        .circle_filled(Pos2::new(x, rect.center().y), 7., Color32::WHITE);
    r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, *on, ""));
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A small "?" that explains something when the pointer rests on it.
pub fn tip(ui: &mut Ui, text: &str) {
    if text.is_empty() {
        return;
    }
    let c = t(ui);
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(16.), Sense::hover());
    let ink = if r.hovered() { c.ink } else { c.faint };
    ui.painter()
        .circle_stroke(rect.center(), 6.5, Stroke::new(1.0_f32, ink));
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        "?",
        FontId::proportional(9.5),
        ink,
    );
    r.on_hover_text(text);
}

/// Width of the names in a list of settings.
const SETTING_NAME: f32 = 150.;

/// A setting: its name (and a "?" that explains it) on the left, its
/// control beside it.
pub fn setting(ui: &mut Ui, label: &str, explain: &str, add: impl FnOnce(&mut Ui)) {
    let name_width = (ui.available_width() - 240.).clamp(118., SETTING_NAME);
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(name_width, 28.),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_size(Vec2::new(name_width, 28.));
                ui.label(label);
                tip(ui, explain);
            },
        );
        ui.vertical(add);
    });
}

/// A setting that is on or off: its name on the left (a "?" explains it),
/// the switch at the right end. The name can be clicked as well.
pub fn toggle_row(ui: &mut Ui, on: &mut bool, label: &str, explain: &str) -> Response {
    let mut out = None;
    let mut name = None;
    ui.horizontal(|ui| {
        ui.set_min_height(26.);
        name = Some(ui.add(egui::Label::new(label).sense(Sense::click())));
        tip(ui, explain);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut r = switch(ui, on);
            if name.take().is_some_and(|n| n.clicked()) && ui.is_enabled() {
                *on = !*on;
                r.mark_changed();
            }
            out = Some(r);
        });
    });
    out.unwrap()
}

/// Round task checkbox in the style of to-do apps.
pub fn round_check(ui: &mut Ui, checked: &mut bool, tint: Option<Color32>) -> Response {
    let (rect, mut r) = ui.allocate_exact_size(Vec2::splat(20.), Sense::click());
    if r.clicked() {
        *checked = !*checked;
        r.mark_changed();
    }
    let c = t(ui);
    let color = tint.unwrap_or(c.faint);
    let center = rect.center();
    if *checked {
        ui.painter().circle_filled(center, 8., accent(ui));
        check_mark(ui.painter(), center, Color32::WHITE);
    } else {
        ui.painter()
            .circle_stroke(center, 7.5, Stroke::new(1.4_f32, color));
        if r.hovered() {
            check_mark(ui.painter(), center, color);
        }
    }
    r.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, *checked, "완료")
    });
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}
fn check_mark(p: &egui::Painter, c: Pos2, color: Color32) {
    p.add(egui::Shape::line(
        vec![
            c + Vec2::new(-3.6, 0.2),
            c + Vec2::new(-1., 2.8),
            c + Vec2::new(3.8, -2.4),
        ],
        Stroke::new(1.6_f32, color),
    ));
}

/// Small pill used for project tags and meta information.
pub fn chip(ui: &mut Ui, text: &str, fill: Color32, color: Color32) -> Response {
    let font = FontId::proportional(11.5);
    let galley = ui.painter().layout_no_wrap(text.into(), font, color);
    let (rect, r) = ui.allocate_exact_size(galley.size() + Vec2::new(14., 6.), Sense::hover());
    ui.painter().rect_filled(rect, 9., fill);
    ui.painter()
        .galley(rect.center() - galley.size() / 2., galley, color);
    r
}

/// Selectable pill for filter toggles.
pub fn pill(ui: &mut Ui, selected: bool, text: &str) -> Response {
    let c = t(ui);
    let font = FontId::new(
        ui.style().text_styles[&egui::TextStyle::Button].size * 0.93,
        ui.style().text_styles[&egui::TextStyle::Button]
            .family
            .clone(),
    );
    let galley = ui.painter().layout_no_wrap(
        text.into(),
        font,
        if selected { accent(ui) } else { c.muted },
    );
    let (rect, r) = ui.allocate_exact_size(galley.size() + Vec2::new(20., 10.), Sense::click());
    let fill = if selected {
        c.accent_soft
    } else if r.hovered() {
        c.hover
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 14., fill);
    if !selected {
        ui.painter().rect_stroke(
            rect,
            14.,
            Stroke::new(1.0_f32, c.line_strong),
            StrokeKind::Inside,
        );
    }
    ui.painter()
        .galley(rect.center() - galley.size() / 2., galley, c.ink);
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Heading of a list section: icon, title and an optional count.
pub fn section_header(ui: &mut Ui, icon: Icon, title: &str, count: Option<usize>) {
    let c = t(ui);
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.), Sense::hover());
        paint_icon(ui.painter(), rect, icon, c.muted);
        ui.label(RichText::new(title).size(13.).strong().color(c.ink));
        if let Some(n) = count {
            ui.label(RichText::new(n.to_string()).size(12.).color(c.faint));
        }
    });
    ui.add_space(4.);
}

/// A rounded card that groups a list.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let c = t(ui);
    egui::Frame::NONE
        .fill(if paper(ui) { Color32::WHITE } else { c.bg })
        .stroke(Stroke::new(1.0_f32, c.line))
        .corner_radius(if paper(ui) { 6. } else { 10. })
        .inner_margin(egui::Margin::symmetric(8, 8))
        .show(ui, add)
        .inner
}

/// Fonts of a `list_row_with` row. The default is `list_row`'s look.
#[derive(Clone, Debug, PartialEq)]
pub struct RowText {
    pub title: FontId,
    pub meta: FontId,
    /// Draw the title twice, a little apart: emphasis where the font has
    /// no bold face.
    pub faux_bold: bool,
    /// A title color chosen by the user (already readable on the row).
    pub color: Option<Color32>,
}

impl Default for RowText {
    fn default() -> Self {
        Self {
            title: FontId::proportional(13.5),
            meta: FontId::proportional(11.5),
            faux_bold: false,
            color: None,
        }
    }
}

/// One full-width list row: a color dot, the title and right-aligned meta
/// text. The row is clickable and draggable.
pub fn list_row(
    ui: &mut Ui,
    id: Id,
    selected: bool,
    dot: Option<Color32>,
    title: &str,
    meta: &str,
    height: f32,
) -> Response {
    list_row_with(
        ui,
        id,
        selected,
        dot,
        title,
        meta,
        height,
        &RowText::default(),
    )
}

/// `list_row` with its own fonts.
#[allow(clippy::too_many_arguments)]
pub fn list_row_with(
    ui: &mut Ui,
    id: Id,
    selected: bool,
    dot: Option<Color32>,
    title: &str,
    meta: &str,
    height: f32,
    text: &RowText,
) -> Response {
    let c = t(ui);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let r = ui.interact(rect, id, Sense::click_and_drag());
    if selected {
        ui.painter().rect_filled(rect, 7., c.accent_soft);
    } else if r.hovered() {
        ui.painter().rect_filled(rect, 7., c.hover);
    }
    let mut x = rect.left() + 10.;
    if let Some(color) = dot {
        ui.painter()
            .circle_filled(egui::pos2(x + 4., rect.center().y), 4.5, color);
        x += 16.;
    }
    let meta_galley = ui
        .painter()
        .layout_no_wrap(meta.into(), text.meta.clone(), c.faint);
    let meta_w = if meta.is_empty() {
        0.
    } else {
        meta_galley.size().x + 12.
    };
    let room = (rect.right() - 10. - meta_w - x).max(10.);
    let ink = if selected {
        accent(ui)
    } else {
        text.color.unwrap_or(c.ink)
    };
    // A long title ends in … rather than in half a letter.
    let mut job = egui::text::LayoutJob::simple_singleline(title.into(), text.title.clone(), ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(room);
    let title_galley = ui.fonts(|f| f.layout_job(job));
    let clip = egui::Rect::from_min_max(
        egui::pos2(x, rect.top()),
        egui::pos2(x + room, rect.bottom()),
    );
    let at = egui::pos2(x, rect.center().y - title_galley.size().y / 2.);
    if text.faux_bold {
        ui.painter().with_clip_rect(clip).galley(
            at + Vec2::new(0.6, 0.),
            title_galley.clone(),
            c.ink,
        );
    }
    ui.painter()
        .with_clip_rect(clip)
        .galley(at, title_galley, c.ink);
    if !meta.is_empty() {
        ui.painter().galley(
            egui::pos2(
                rect.right() - 10. - meta_galley.size().x,
                rect.center().y - meta_galley.size().y / 2.,
            ),
            meta_galley,
            c.faint,
        );
    }
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, title));
    r
}

/// A folder row in a tree: chevron, folder icon, title and a count.
/// Returns the row response and whether the chevron was clicked.
pub fn tree_row(
    ui: &mut Ui,
    id: Id,
    selected: bool,
    open: Option<bool>,
    icon: Icon,
    title: &str,
    count: usize,
) -> (Response, bool) {
    let c = t(ui);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.), Sense::hover());
    let r = ui.interact(rect, id, Sense::click_and_drag());
    if selected {
        ui.painter().rect_filled(rect, 7., c.accent_soft);
    } else if r.hovered() {
        ui.painter().rect_filled(rect, 7., c.hover);
    }
    let chevron = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 13., rect.center().y),
        Vec2::splat(18.),
    );
    if let Some(open) = open {
        paint_icon(
            ui.painter(),
            chevron.shrink(4.),
            if open {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            },
            c.muted,
        );
    }
    paint_icon(
        ui.painter(),
        egui::Rect::from_center_size(
            egui::pos2(rect.left() + 34., rect.center().y),
            Vec2::splat(15.),
        ),
        icon,
        if selected { accent(ui) } else { c.muted },
    );
    let title_galley = ui.painter().layout_no_wrap(
        title.into(),
        FontId::proportional(13.5),
        if selected { accent(ui) } else { c.ink },
    );
    let clip = egui::Rect::from_min_max(
        egui::pos2(rect.left() + 48., rect.top()),
        egui::pos2(rect.right() - 34., rect.bottom()),
    );
    ui.painter().with_clip_rect(clip).galley(
        egui::pos2(
            rect.left() + 48.,
            rect.center().y - title_galley.size().y / 2.,
        ),
        title_galley,
        c.ink,
    );
    if count > 0 {
        ui.painter().text(
            egui::pos2(rect.right() - 10., rect.center().y),
            egui::Align2::RIGHT_CENTER,
            count.to_string(),
            FontId::proportional(11.5),
            c.faint,
        );
    }
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, title));
    let toggled = open.is_some()
        && r.clicked()
        && r.interact_pointer_pos()
            .is_some_and(|p| chevron.expand(4.).contains(p));
    (r, toggled)
}

/// A quiet, centered placeholder for an empty list.
pub fn empty_state(ui: &mut Ui, icon: Icon, title: &str, hint_text: &str) {
    let c = t(ui);
    ui.vertical_centered(|ui| {
        ui.add_space(18.);
        if paper(ui) {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(40.), Sense::hover());
            let fold = 9.;
            let p = rect.right_top();
            let a = p - Vec2::new(fold, 0.);
            let b = p + Vec2::new(0., fold);
            ui.painter().add(egui::Shape::convex_polygon(
                vec![
                    rect.left_top(),
                    a,
                    b,
                    rect.right_bottom(),
                    rect.left_bottom(),
                ],
                c.accent_soft,
                Stroke::NONE,
            ));
            ui.painter().add(egui::Shape::convex_polygon(
                vec![a, b, a + Vec2::new(0., fold)],
                MEMO_YELLOW,
                Stroke::NONE,
            ));
            paint_icon(ui.painter(), rect.shrink(10.), icon, OCHRE);
        } else {
            let side = if ui.ctx().viewport_id() == crate::main_viewport() {
                40.
            } else {
                26.
            };
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
            paint_icon(
                ui.painter(),
                Rect::from_center_size(rect.center(), Vec2::splat(26.)),
                icon,
                c.faint,
            );
        }
        ui.add_space(6.);
        ui.label(RichText::new(title).size(13.).color(c.muted));
        if !hint_text.is_empty() {
            ui.label(RichText::new(hint_text).size(11.5).color(c.faint));
        }
        ui.add_space(18.);
    });
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        l(a.r(), b.r()),
        l(a.g(), b.g()),
        l(a.b(), b.b()),
        l(a.a(), b.a()),
    )
}
/// Scrolls up and down with the bar in the margin at the right, not over
/// what is scrolled.
pub fn scroll_beside<R>(ui: &mut Ui, area: egui::ScrollArea, add: impl FnOnce(&mut Ui) -> R) -> R {
    let rect = ui.available_rect_before_wrap();
    let wide = rect.with_max_x(rect.right() + 12.);
    let layout = egui::Layout::top_down(egui::Align::LEFT);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(wide).layout(layout));
    let shown = area.auto_shrink([false, true]).show(&mut child, |ui| {
        ui.set_max_width(rect.width());
        add(ui)
    });
    ui.allocate_rect(rect, Sense::hover());
    shown.inner
}

/// A word is written over right away, as when a file is renamed.
pub fn select_all(ui: &Ui, mut field: egui::text_edit::TextEditOutput, text: &str) {
    field.response.request_focus();
    let all = egui::text::CCursorRange::two(
        egui::text::CCursor::new(0),
        egui::text::CCursor::new(text.chars().count()),
    );
    field.state.cursor.set_char_range(Some(all));
    field.state.store(ui.ctx(), field.response.id);
}

/// A name being written in its place, `fresh` in the first frame. Tells where
/// it is and whether it is done: Escape and an empty name leave the old one.
pub fn rename_field(ui: &mut Ui, name: &mut String, fresh: &mut bool, width: f32) -> (Rect, bool) {
    let field = egui::TextEdit::singleline(name).desired_width(width);
    let out = field.show(ui);
    let (rect, id) = (out.response.rect, out.response.id);
    let was = id.with("name_before");
    if std::mem::take(fresh) {
        ui.data_mut(|d| d.insert_temp(was, name.clone()));
        select_all(ui, out, name);
        return (rect, false);
    }
    let done = out.response.lost_focus();
    if done {
        let was = ui.data_mut(|d| d.remove_temp::<String>(was));
        let escaped = ui.input(|i| i.key_pressed(egui::Key::Escape));
        *name = match was {
            Some(was) if escaped || name.trim().is_empty() => was,
            _ => name.trim().to_owned(),
        };
    }
    (rect, done)
}

/// What is taken hold of to share the width between the panes beside it. A
/// double click (`double_clicked`) is for the usual share.
pub fn pane_handle(ui: &mut egui::Ui, handle: egui::Rect, id: egui::Id, tip: &str) -> Response {
    let r = ui
        .interact(handle, id, egui::Sense::click_and_drag())
        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
        .on_hover_text(format!("{tip} · 더블클릭하면 기본값"));
    if r.hovered() || r.dragged() {
        ui.painter().line_segment(
            [handle.center_top(), handle.center_bottom()],
            egui::Stroke::new(2.0_f32, accent(ui).gamma_multiply(0.6)),
        );
    }
    r
}

/// The line between the folders and the memos without one below them, to be
/// dragged up and down. `share` is the folders' part of the height of `both`;
/// 0 is the usual one, which a double click brings back.
pub fn shelf_border(ui: &mut egui::Ui, both: egui::Rect, border: egui::Rect, share: &mut f32) {
    let r = ui
        .interact(
            border,
            ui.id().with("shelf_border"),
            egui::Sense::click_and_drag(),
        )
        .on_hover_cursor(egui::CursorIcon::ResizeVertical)
        .on_hover_text("드래그해서 폴더와 미분류 메모의 높이 조절 · 더블클릭하면 기본값");
    r.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Other, true, "폴더와 미분류 경계")
    });
    let color = if r.hovered() || r.dragged() {
        accent(ui)
    } else {
        t(ui).line
    };
    let line = egui::Stroke::new(1.0_f32, color);
    ui.painter()
        .hline(border.x_range(), border.center().y, line);
    let height = both.height() - border.height();
    if r.double_clicked() {
        *share = 0.;
    } else if r.dragged() && height > 0. {
        // Held where it was taken, also when the pointer comes back from
        // beyond the least height of a side.
        let grip = r.id.with("grip");
        let (from, at) = ui.input(|i| (i.pointer.press_origin(), i.pointer.interact_pos()));
        if let Some(from) = from.filter(|_| r.drag_started()) {
            ui.data_mut(|d| d.insert_temp(grip, from.y - border.top()));
        }
        if let Some((at, grip)) = at.zip(ui.data(|d| d.get_temp::<f32>(grip))) {
            *share = ((at.y - grip - both.top()) / height).clamp(0.05, 0.95);
        }
    }
}

/// A thin full-width divider.
pub fn divider(ui: &mut Ui) {
    let c = t(ui).line;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.), Sense::hover());
    ui.painter().line_segment(
        [rect.left_center(), rect.right_center()],
        Stroke::new(1.0_f32, c),
    );
}

pub fn weekday(d: chrono::NaiveDate) -> &'static str {
    use chrono::Datelike;
    ["일", "월", "화", "수", "목", "금", "토"][d.weekday().num_days_from_sunday() as usize]
}

pub fn main_viewport() -> ViewportId {
    ViewportId::from_hash_of("ohmemojang_main")
}

/// The window lost the keyboard since its last frame.
pub fn keyboard_left(ctx: &egui::Context) -> bool {
    ctx.input(|i| {
        i.events
            .iter()
            .any(|e| matches!(e, egui::Event::WindowFocused(false)))
    })
}

/// Nothing is drawn for the window this frame: it keeps its last picture, and
/// one that has none yet stays unseen.
pub fn keep_picture(ctx: &egui::Context) {
    let rest = Id::new("eframe_rest").with(ctx.viewport_id());
    ctx.data_mut(|d| d.insert_temp(rest, true));
}

fn raise_key(vid: ViewportId) -> Id {
    Id::new(("dialog_raise", vid))
}
/// Bring the dialog `id` (as passed to [`dialog`]) in front of other windows
/// the next time it is shown, e.g. when its button is pressed while it is
/// already open behind the main window.
pub fn raise(ctx: &egui::Context, id: impl Hash) {
    let vid = ViewportId::from_hash_of(("dialog", id));
    ctx.data_mut(|d| d.insert_temp(raise_key(vid), true));
}
/// The monitor a dialog comes up on.
#[cfg(not(test))]
fn dialog_screen(over: Pos2) -> Option<crate::studio::edge::Screen> {
    crate::native_window::screen_at(over)
}
/// Tests have one of their own: what they look at is the same wherever they
/// run, also on a small screen.
#[cfg(test)]
fn dialog_screen(_: Pos2) -> Option<crate::studio::edge::Screen> {
    let work = Rect::from_min_size(Pos2::ZERO, Vec2::new(2560., 1400.));
    Some(crate::studio::edge::Screen::sample(work, 1.))
}
/// Where it is noted when a dialog of this window was there last.
pub fn dialog_of(owner: isize) -> Id {
    Id::new(("dialog_of", owner))
}
/// A dialog that was opened from this window is there.
pub fn has_dialog(ctx: &egui::Context, owner: isize) -> bool {
    let pass = ctx.cumulative_pass_nr_for(ViewportId::ROOT);
    ctx.data(|d| d.get_temp::<u64>(dialog_of(owner)))
        .is_some_and(|last| pass <= last.saturating_add(1))
}
/// How much more room than usual a window of a fixed size gives to the
/// letters of the program: they can be chosen as large as 16 points.
fn room_for_letters(ctx: &egui::Context) -> f32 {
    let look = ctx.data(|d| d.get_temp::<Look>(Id::new("program_look")));
    let letters = look.map_or(1., |look| look.font_size / 10.);
    1. + 0.2 * (letters - 1.).max(0.)
}
/// Show `add` in a separate native window, so it is never limited to the
/// bounds of the window that opened it. Closing the window clears `open`.
/// `size` is that for letters of the usual size.
pub fn dialog<R>(
    ctx: &egui::Context,
    id: impl Hash,
    title: &str,
    size: [f32; 2],
    on_top: bool,
    open: &mut bool,
    add: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    if !*open {
        return None;
    }
    let vid = ViewportId::from_hash_of(("dialog", id));
    let key = Id::new(("dialog_shown", vid));
    // The size asked for is that of the content.
    let wanted = Vec2::from(size) * room_for_letters(ctx) + Vec2::new(0., DIALOG_BAR);
    // It belongs to the window it was asked for in and opens over it. One
    // that was not there in the last frame was closed since, by its own
    // buttons say, and opens anew.
    let pass = ctx.cumulative_pass_nr_for(ViewportId::ROOT);
    let shown = ctx
        .data(|d| d.get_temp::<DialogShown>(key))
        .filter(|s| pass <= s.pass + 1);
    let first = shown.is_none();
    let shown = shown.unwrap_or_else(|| {
        let host = crate::chrome::host(ctx);
        let over = host
            .and_then(|h| crate::win_style::rect_of(h.hwnd))
            .map(|r| r.center())
            .or_else(|| crate::system::cursor_pos().map(|(x, y)| Pos2::new(x as f32, y as f32)))
            .unwrap_or_default();
        let mut size = wanted;
        if let Some(screen) = dialog_screen(over) {
            size = size.min(screen.work.size() / screen.scale - Vec2::splat(24.));
            let at = over - size * screen.scale * 0.5;
            let at = crate::native_window::fit_position(at, size * screen.scale, screen.work);
            crate::native_window::put(ctx, vid, at, Some(size));
        }
        let keys = ctx.data(|d| d.get_temp::<DialogKeys>(keys_key()));
        DialogShown {
            size,
            owner: crate::chrome::owner(ctx),
            from: keys
                .map(|k| k.dialog)
                .filter(|d| *d != vid && dialog_there(ctx, *d, pass)),
            pass,
        }
    });
    ctx.data_mut(|d| {
        d.insert_temp(key, DialogShown { pass, ..shown });
        if let Some(owner) = shown.owner {
            d.insert_temp(dialog_of(owner), pass);
        }
    });
    let cramped = shown.size.y + 1. < wanted.y;
    let on_top = on_top || shown.owner.is_some_and(crate::win_style::on_top);
    let builder = ViewportBuilder::default()
        .with_title(title)
        .with_inner_size(shown.size)
        .with_min_inner_size([220., 120.])
        .with_decorations(false)
        .with_taskbar(false)
        .with_window_level(if on_top {
            egui::WindowLevel::AlwaysOnTop
        } else {
            egui::WindowLevel::Normal
        });
    let mut add = Some(add);
    let mut out = None;
    let mut close = false;
    let mut list_open = false;
    let mut raise = ctx.data_mut(|d| d.remove_temp::<bool>(raise_key(vid)).unwrap_or(false));
    // One opened from this one was closed: the keyboard comes back here, not
    // to the window behind both.
    let keys = ctx.data(|d| d.get_temp::<DialogKeys>(keys_key()));
    if keys.is_some_and(|k| k.from == Some(vid) && !dialog_there(ctx, k.dialog, pass)) {
        ctx.data_mut(|d| d.remove::<DialogKeys>(keys_key()));
        raise = true;
    }
    if first {
        // Once more in the next frame: what opened it (a menu that closes)
        // may still give the keyboard to another window in this one.
        ctx.data_mut(|d| d.insert_temp(raise_key(vid), true));
        ctx.request_repaint();
    }
    ctx.show_viewport_immediate(vid, builder, |ctx, class| {
        in_program_look(ctx, || {
            crate::tutorial::mark(ctx, crate::tutorial::Spot::Popup, ctx.screen_rect());
            if ctx.input(|i| i.viewport().focused == Some(true)) {
                let keys = DialogKeys {
                    dialog: vid,
                    from: shown.from,
                };
                ctx.data_mut(|d| d.insert_temp(keys_key(), keys));
            } else if keys.is_some_and(|k| k.dialog == vid) {
                ctx.data_mut(|d| d.remove::<DialogKeys>(keys_key()));
            }
            if raise {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                crate::float::focus(ctx);
            }
            if class == ViewportClass::Embedded {
                let mut keep = true;
                egui::Window::new(title)
                    .id(Id::new(("embedded_dialog", vid)))
                    .open(&mut keep)
                    .default_width(wanted.x)
                    .show(ctx, |ui| {
                        if let Some(f) = add.take() {
                            out = Some(f(ui));
                        }
                    });
                close = !keep;
                return;
            }
            if first {
                if let Some((hwnd, owner)) = crate::win_style::hwnd(ctx).zip(shown.owner) {
                    crate::win_style::own(hwnd, owner);
                }
            }
            crate::win_style::shape(ctx, 1.);
            crate::win_style::resize_edges(ctx, 5.);
            // Escape closes a list that is open in the dialog first.
            list_open = ctx.memory(|m| m.any_popup_open());
            let fill = ctx.style().visuals.window_fill;
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(fill).inner_margin(egui::Margin {
                    left: 20,
                    right: 20,
                    top: 0,
                    bottom: 18,
                }))
                .show(ctx, |ui| {
                    close |= dialog_bar(ui, title);
                    let mut content = |ui: &mut Ui| match add.take() {
                        Some(f) => out = Some(f(ui)),
                        None => second_layout(ui.ctx()),
                    };
                    if cramped {
                        // The screen is too low for all of it.
                        egui::ScrollArea::vertical()
                            .auto_shrink(false)
                            .show(ui, content);
                    } else {
                        content(ui);
                    }
                });
            let escape = |ctx: &egui::Context| {
                ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
            };
            if ctx.input(|i| i.viewport().close_requested()) || (escape(ctx) && !list_open) {
                close = true;
            }
        });
    });
    if close {
        *open = false;
    }
    if !*open {
        ctx.data_mut(|d| d.remove::<DialogShown>(key));
    }
    out
}
/// The buttons of a dialog whose content may not fit: at its lower edge,
/// whatever is above. Call it before the content. `why`: what is missing
/// while it cannot be confirmed. Returns the answer.
#[cfg_attr(not(feature = "catalog-revamp"), allow(dead_code))]
pub fn dialog_footer(ui: &mut Ui, confirm: &str, ok: bool, why: &str) -> Option<bool> {
    let mut answer = None;
    egui::TopBottomPanel::bottom(ui.id().with("dialog_footer"))
        .frame(egui::Frame::NONE.inner_margin(egui::Margin {
            top: 10,
            ..Default::default()
        }))
        .show_separator_line(false)
        .resizable(false)
        .show_inside(ui, |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let r = ui.add_enabled_ui(ok, |ui| primary(ui, confirm)).inner;
                if r.on_disabled_hover_text(why).clicked() {
                    answer = Some(true);
                }
                if ui.button("취소").clicked() {
                    answer = Some(false);
                }
                if !ok {
                    hint(ui, why);
                }
            });
        });
    answer
}
/// Escape was pressed for the dialog itself, not to close a list or a menu
/// that is open in it. Taken: nothing else sees it.
pub fn escape_pressed(ui: &Ui) -> bool {
    !ui.memory(|m| m.any_popup_open())
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
}
/// egui lays a window out twice in the frame in which a new table comes. What
/// draws its content once only has nothing to draw then: rather than an empty
/// window, the next frame shows it.
pub fn second_layout(ctx: &egui::Context) {
    keep_picture(ctx);
    ctx.request_repaint();
}
/// The window being drawn, if it is a dialog.
pub fn dialog_window(ctx: &egui::Context) -> Option<isize> {
    let key = Id::new(("dialog_shown", ctx.viewport_id()));
    ctx.data(|d| d.get_temp::<DialogShown>(key))
        .and_then(|_| crate::win_style::hwnd(ctx))
}
/// How a dialog was opened.
#[derive(Clone, Copy)]
struct DialogShown {
    size: Vec2,
    owner: Option<isize>,
    /// The dialog it was opened from.
    from: Option<ViewportId>,
    /// The last frame in which it was there.
    pass: u64,
}
/// The dialog that has the keyboard, and the one it was opened from.
#[derive(Clone, Copy)]
struct DialogKeys {
    dialog: ViewportId,
    from: Option<ViewportId>,
}
fn keys_key() -> Id {
    Id::new("dialog_with_the_keyboard")
}
/// The dialog was shown in the frame before `pass`, or already in it.
fn dialog_there(ctx: &egui::Context, dialog: ViewportId, pass: u64) -> bool {
    let key = Id::new(("dialog_shown", dialog));
    ctx.data(|d| d.get_temp::<DialogShown>(key))
        .is_some_and(|s| pass <= s.pass + 1)
}
/// Height of the bar with a dialog's name and its close button.
const DIALOG_BAR: f32 = 48.;

/// The top of a dialog: its name, the button to close it, and the place to
/// move it by. Returns whether it should close.
fn dialog_bar(ui: &mut Ui, title: &str) -> bool {
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), DIALOG_BAR), Sense::hover());
    let whole = Rect::from_min_max(
        Pos2::new(ui.ctx().screen_rect().left(), rect.top()),
        Pos2::new(ui.ctx().screen_rect().right(), rect.bottom()),
    );
    crate::chrome::drag_area(ui, whole, false);
    let font = egui::TextStyle::Body.resolve(ui.style());
    ui.painter().text(
        Pos2::new(rect.left(), rect.center().y),
        egui::Align2::LEFT_CENTER,
        title,
        FontId::new(font.size * 1.12, font.family),
        t(ui).ink,
    );
    let at = Pos2::new(whole.right() - 24., rect.center().y);
    crate::chrome::close_button(ui, at).clicked()
}

/// Rounded search field with a magnifier icon.
pub fn search_field(
    ui: &mut Ui,
    text: &mut String,
    id: impl Hash,
    hint: &str,
    width: f32,
) -> Response {
    let c = t(ui);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 30.), Sense::hover());
    let edit_id = Id::new(("search_field", id));
    let focused = ui.memory(|m| m.has_focus(edit_id));
    ui.painter().rect_filled(rect, 7., c.field);
    if focused {
        ui.painter().rect_stroke(
            rect,
            7.,
            Stroke::new(1.0_f32, accent(ui).gamma_multiply(0.7)),
            StrokeKind::Inside,
        );
    }
    paint_icon(
        ui.painter(),
        Rect::from_center_size(rect.left_center() + Vec2::new(15., 0.), Vec2::splat(15.)),
        Icon::Search,
        c.muted,
    );
    let inner = Rect::from_min_max(rect.min + Vec2::new(26., 0.), rect.max - Vec2::new(6., 0.));
    // In a child: what comes next goes beside the whole field, not beside
    // the text in it.
    let layout = egui::Layout::centered_and_justified(egui::Direction::TopDown);
    let mut field = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
    field.add(
        egui::TextEdit::singleline(text)
            .id(edit_id)
            .frame(false)
            .vertical_align(egui::Align::Center)
            .hint_text(hint)
            .desired_width(inner.width()),
    )
}

/// Goes down to a dialog's last row, which stands at its lower edge.
#[cfg_attr(not(feature = "catalog-revamp"), allow(dead_code))]
pub fn to_last_row(ui: &mut Ui) {
    let row = ui.spacing().interact_size.y + 6.;
    ui.add_space((ui.available_height() - row).clamp(8., 600.));
}

/// "취소" and the word that does it, at the right end of a dialog's last row
/// (in a layout from the right). `tip` is what the word means, `why` why it
/// cannot be pressed now. Returns (confirm, cancel).
#[cfg_attr(not(feature = "catalog-revamp"), allow(dead_code))]
pub fn answers(ui: &mut Ui, word: &str, tip: &str, why: Option<&str>) -> (bool, bool) {
    let button = ui.add_enabled_ui(why.is_none(), |ui| primary(ui, word));
    let button = match why {
        None => button.inner.on_hover_text(tip),
        Some(why) => button.inner.on_disabled_hover_text(why),
    };
    (button.clicked(), ui.button("취소").clicked())
}

/// Two buttons aligned right at the bottom of a dialog. Returns (confirm, cancel).
pub fn dialog_buttons(ui: &mut Ui, confirm: &str, cancel: &str) -> (bool, bool) {
    let mut out = (false, false);
    ui.add_space(8.);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        out.0 = primary(ui, confirm).clicked();
        if !cancel.is_empty() {
            out.1 = ui.button(cancel).clicked();
        }
    });
    out
}

/// The head of a dialog about a memo. A title longer than the dialog is cut:
/// it would make all of the dialog wider than its window.
pub fn memo_head(ui: &mut Ui, icon: Icon, title: &str) {
    ui.horizontal(|ui| {
        let place = Rect::from_min_size(ui.cursor().min, Vec2::splat(20.));
        crate::icons::paint_icon(ui.painter(), place, icon, accent(ui));
        ui.add_space(26.);
        let title = if title.is_empty() {
            "새 메모"
        } else {
            title
        };
        let title = RichText::new(title).strong().size(15.);
        ui.add(egui::Label::new(title).truncate());
    });
}

/// What stands at the right end of a row, and `rest` in the room it leaves:
/// a long name there is cut and does not run under the buttons.
pub fn row_ends(ui: &mut Ui, end: impl FnOnce(&mut Ui), rest: impl FnOnce(&mut Ui)) {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        end(ui);
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), rest);
    });
}
/// A name in the rest of its row, but for `after` points; cut if it is longer.
pub fn cut_name(ui: &mut Ui, name: RichText, after: f32) -> Response {
    let room = (ui.available_width() - after).max(20.);
    ui.scope(|ui| {
        ui.set_max_width(room);
        ui.add(egui::Label::new(name).truncate())
    })
    .inner
}

/// Label + control on one aligned row.
pub fn field(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let c = t(ui).muted;
        ui.add_sized([96., 26.], egui::Label::new(RichText::new(label).color(c)));
        add(ui);
    });
}

/// A compact month grid used by the date and alarm dialogs.
pub fn month_grid(ui: &mut Ui, month: &mut chrono::NaiveDate, day: &mut chrono::NaiveDate) {
    use chrono::{Datelike, Duration};
    let c = t(ui);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(month.format("%Y년 %-m월").to_string())
                .strong()
                .size(15.),
        );
        ui.add_space(4.);
        if crate::icons::icon_button(ui, Icon::ChevronLeft, "이전 달").clicked() {
            *month = (*month - Duration::days(1)).with_day(1).unwrap();
        }
        if crate::icons::icon_button(ui, Icon::ChevronRight, "다음 달").clicked() {
            *month = (*month + Duration::days(32)).with_day(1).unwrap();
        }
    });
    ui.add_space(4.);
    // The grid spans the window width; rows keep a compact height.
    let cell_w = (ui.available_width() / 7.).max(34.);
    let cell_h = 34.;
    let (head, _) = ui.allocate_exact_size(Vec2::new(cell_w * 7., 20.), Sense::hover());
    for (i, s) in ["일", "월", "화", "수", "목", "금", "토"]
        .iter()
        .enumerate()
    {
        ui.painter().text(
            Pos2::new(head.left() + cell_w * (i as f32 + 0.5), head.center().y),
            egui::Align2::CENTER_CENTER,
            *s,
            FontId::proportional(11.5),
            match i {
                0 => red(ui),
                6 => blue(ui),
                _ => c.faint,
            },
        );
    }
    let offset = month.weekday().num_days_from_sunday() as i64;
    let today = chrono::Local::now().date_naive();
    let (grid, _) = ui.allocate_exact_size(Vec2::new(cell_w * 7., cell_h * 6.), Sense::hover());
    for slot in 0..42 {
        let d = *month + Duration::days(slot - offset);
        if d.month() != month.month() {
            continue;
        }
        let r = Rect::from_min_size(
            grid.min + Vec2::new((slot % 7) as f32 * cell_w, (slot / 7) as f32 * cell_h),
            Vec2::new(cell_w, cell_h),
        )
        .shrink(2.);
        let resp = ui
            .interact(r, ui.id().with(("month_grid", d)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let selected = *day == d;
        if selected {
            ui.painter().circle_filled(r.center(), 14., accent(ui));
        } else if resp.hovered() {
            ui.painter().circle_filled(r.center(), 14., c.hover);
        } else if d == today {
            ui.painter()
                .circle_stroke(r.center(), 13.5, Stroke::new(1.0_f32, accent(ui)));
        }
        let wd = d.weekday().num_days_from_sunday();
        let names = crate::holidays::day(d);
        let told = names.names();
        if !told.is_empty() {
            resp.clone().on_hover_text(told);
        }
        ui.painter().text(
            r.center(),
            egui::Align2::CENTER_CENTER,
            d.day().to_string(),
            FontId::proportional(13.),
            if selected {
                Color32::WHITE
            } else if wd == 0 || names.holiday.is_some() {
                red(ui)
            } else if wd == 6 || names.blue {
                blue(ui)
            } else {
                c.ink
            },
        );
        if names.vacation.is_some() {
            let line =
                Rect::from_center_size(r.center_bottom() - Vec2::new(0., 2.), Vec2::new(14., 2.5));
            ui.painter().rect_filled(line, 1.5, crate::vacation::GREEN);
        }
        if resp.clicked() {
            *day = d;
        }
    }
}

/// Hour and minute steppers in one row.
pub fn time_row(ui: &mut Ui, hour: &mut u32, minute: &mut u32) {
    ui.horizontal(|ui| {
        let c = t(ui).muted;
        ui.label(RichText::new("시간").color(c));
        ui.add_space(8.);
        time_input(ui, "time_row", hour, minute);
    });
}

/// Step a time by `delta` minutes, wrapping around midnight.
pub fn step_minutes(hour: u32, minute: u32, delta: i32) -> (u32, u32) {
    let total = (hour as i32 * 60 + minute as i32 + delta).rem_euclid(24 * 60);
    ((total / 60) as u32, (total % 60) as u32)
}

/// Hour and minute boxes. A click opens a picker of whole hours and
/// 5-minute steps; the arrows beside the minutes step by one minute.
pub fn time_input(ui: &mut Ui, id: impl Hash, hour: &mut u32, minute: &mut u32) {
    let c = t(ui);
    let popup = ui.make_persistent_id(("time_input", id));
    let height = 28.;
    ui.spacing_mut().item_spacing.x = 0.;
    let field = |ui: &mut Ui, text: String| {
        let (rect, r) = ui.allocate_exact_size(Vec2::new(38., height), Sense::click());
        let fill = if r.hovered() { c.hover } else { c.field };
        ui.painter().rect_filled(rect, 6., fill);
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            text,
            FontId::monospace(14.),
            c.ink,
        );
        r.on_hover_cursor(egui::CursorIcon::PointingHand)
    };
    let h = field(ui, format!("{:02}", *hour));
    ui.add_sized([12., height], egui::Label::new(RichText::new(":").strong()));
    let m = field(ui, format!("{:02}", *minute));
    // Two half-height arrows stuck to the minute box: ±1 minute.
    let (spin, _) = ui.allocate_exact_size(Vec2::new(18., height), Sense::hover());
    for (k, up) in [(0., true), (1., false)] {
        let r = Rect::from_min_size(
            spin.min + Vec2::new(1., k * height / 2.),
            Vec2::new(17., height / 2.),
        );
        let resp = ui
            .interact(r, popup.with(("spin", up)), Sense::click())
            .on_hover_text(if up {
                "1분 늘리기"
            } else {
                "1분 줄이기"
            });
        ui.painter().rect_filled(
            r.shrink(0.5),
            3.,
            if resp.hovered() { c.hover } else { c.field },
        );
        crate::icons::paint_icon(
            ui.painter(),
            Rect::from_center_size(r.center(), Vec2::splat(9.)),
            if up {
                Icon::ChevronUp
            } else {
                Icon::ChevronDown
            },
            c.muted,
        );
        if resp.clicked() {
            (*hour, *minute) = step_minutes(*hour, *minute, if up { 1 } else { -1 });
        }
    }
    if h.clicked() || m.clicked() {
        ui.memory_mut(|mem| mem.toggle_popup(popup));
    }
    let anchor = h.union(m);
    crate::float::popup(ui, popup, &anchor, 6. * 38. + 14., |ui| {
        ui.set_width(6. * 38.);
        ui.spacing_mut().item_spacing = Vec2::new(2., 2.);
        caption(ui, "시");
        let mut close = false;
        egui::Grid::new(popup.with("hours"))
            .spacing([2., 2.])
            .show(ui, |ui| {
                for v in 0..24u32 {
                    if pick_cell(ui, v == *hour, format!("{v:02}")).clicked() {
                        *hour = v;
                    }
                    if v % 6 == 5 {
                        ui.end_row();
                    }
                }
            });
        ui.add_space(6.);
        caption(ui, "분");
        egui::Grid::new(popup.with("minutes"))
            .spacing([2., 2.])
            .show(ui, |ui| {
                for k in 0..12u32 {
                    let v = k * 5;
                    if pick_cell(ui, v == *minute, format!("{v:02}")).clicked() {
                        *minute = v;
                        close = true;
                    }
                    if k % 6 == 5 {
                        ui.end_row();
                    }
                }
            });
        if close {
            ui.memory_mut(|mem| mem.close_popup());
        }
    });
}
fn pick_cell(ui: &mut Ui, selected: bool, text: String) -> Response {
    let c = t(ui);
    let (rect, r) = ui.allocate_exact_size(Vec2::new(36., 26.), Sense::click());
    let fill = if selected {
        accent(ui)
    } else if r.hovered() {
        c.hover
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 6., fill);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        FontId::monospace(13.),
        if selected { Color32::WHITE } else { c.ink },
    );
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The OhMemoJang banner picture (`assets/banner.png`).
const BANNER_PNG: &[u8] = include_bytes!("../assets/banner.png");
/// Width / height of the banner picture, kept whatever the width it is drawn at.
pub fn banner_ratio() -> f32 {
    banner_size().map_or(2., |[w, h]| w as f32 / h as f32)
}
fn banner_size() -> Option<[usize; 2]> {
    use image::ImageDecoder;
    let d = image::codecs::png::PngDecoder::new(std::io::Cursor::new(BANNER_PNG)).ok()?;
    let (w, h) = d.dimensions();
    Some([w as usize, h as usize])
}
/// The banner, `width` wide and as high as the picture's proportions make it.
pub fn banner(ui: &mut Ui, width: f32) -> Response {
    let size = Vec2::new(width, width / banner_ratio());
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    paint_banner(ui, rect, 1.);
    response
}
pub fn paint_banner(ui: &Ui, rect: Rect, opacity: f32) {
    let key = Id::new("ohmemojang_banner_texture");
    let texture = ui
        .ctx()
        .data_mut(|d| d.get_temp::<egui::TextureHandle>(key));
    let texture = texture.or_else(|| {
        let img = image::load_from_memory(BANNER_PNG).ok()?.to_rgba8();
        let color = egui::ColorImage::from_rgba_unmultiplied(
            [img.width() as usize, img.height() as usize],
            img.as_raw(),
        );
        let t = ui
            .ctx()
            .load_texture("ohmemojang_banner", color, egui::TextureOptions::LINEAR);
        ui.ctx().data_mut(|d| d.insert_temp(key, t.clone()));
        Some(t)
    });
    if let Some(t) = texture {
        ui.painter().image(
            t.id(),
            rect,
            egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
            Color32::WHITE.gamma_multiply(opacity),
        );
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Two rows clicked one after the other, however fast, are two clicks. In
    /// one place they are a double click, and a third one makes it three.
    #[test]
    fn clicks_in_different_places_are_no_double_click() {
        let ctx = egui::Context::default();
        let mut time = 10.;
        let mut frame = |events: Vec<egui::Event>| {
            time += 0.02;
            let input = egui::RawInput {
                time: Some(time),
                events,
                ..Default::default()
            };
            let mut count = 0;
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let r = ui.interact(ui.max_rect(), ui.id().with("all"), Sense::click());
                    let kinds = [r.clicked(), r.double_clicked(), r.triple_clicked()];
                    count = kinds.iter().rposition(|&k| k).map_or(0, |k| k + 1);
                });
            });
            count
        };
        frame(vec![]);
        let mut click = |x: f32, y: f32| {
            let [press, release] = crate::picture::Camera::click(Pos2::new(x, y));
            frame(press) + frame(release)
        };
        let rows = [40., 70., 70., 70.].map(|y| click(40., y));
        assert_eq!(rows, [1, 1, 2, 3]);
        let near = [(40., 40.), (43., 41.), (40., 70.)].map(|(x, y)| click(x, y));
        assert_eq!(near, [1, 2, 1]);
    }

    /// Most dialogs end with a button of their own: the caller then no longer
    /// calls [`dialog`]. The next time it is a new one, which has to be put
    /// over the window it is asked for in, and given to it.
    #[test]
    fn a_dialog_that_was_away_opens_anew() {
        let ctx = egui::Context::default();
        let vid = ViewportId::from_hash_of(("dialog", "asked"));
        let opened = |shown: bool| {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                let mut open = true;
                if shown {
                    dialog(ctx, "asked", "?", [200., 80.], false, &mut open, |ui| {
                        ui.label("?");
                    });
                }
            });
            // It asks to be raised once more in the frame after its first.
            ctx.data(|d| d.get_temp::<bool>(raise_key(vid)).is_some())
        };
        assert!(opened(true));
        for _ in 0..5 {
            assert!(!opened(true), "it stays the same one");
        }
        opened(false);
        assert!(opened(true), "a new one");
        assert!(!opened(true));
    }
    thread_local! {
        static DRAWN: std::cell::RefCell<Vec<(bool, String)>> = const { std::cell::RefCell::new(vec![]) };
    }
    /// One frame in which windows are windows: for each, whether it kept its
    /// last picture, and the text that was drawn.
    pub(crate) fn windows_drawn(
        ctx: &egui::Context,
        run: impl FnMut(&egui::Context),
    ) -> Vec<(bool, String)> {
        ctx.set_embed_viewports(false);
        egui::Context::set_immediate_viewport_renderer(|ctx, window| {
            let id = window.ids.this;
            let mut draw = window.viewport_ui_cb;
            let mut input = egui::RawInput {
                viewport_id: id,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(400., 500.))),
                ..Default::default()
            };
            input.viewports.entry(id).or_default();
            let out = ctx.run(input, |ctx| draw(ctx));
            let rest = Id::new("eframe_rest").with(id);
            let kept = ctx.data_mut(|d| d.remove_temp::<bool>(rest)).is_some();
            let text = out.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
                _ => None,
            });
            let text = text.collect::<Vec<_>>().join("|");
            DRAWN.with(|d| d.borrow_mut().push((kept, text)));
        });
        let _ = ctx.run(egui::RawInput::default(), run);
        DRAWN.with(|d| d.take())
    }

    /// Texts and where they are.
    type Texts = Vec<(String, Rect)>;
    thread_local! {
        static SEEN: std::cell::RefCell<Vec<(Vec2, Texts)>> =
            const { std::cell::RefCell::new(vec![]) };
    }
    /// The windows `run` opens, each at the size it asks for: that size, and
    /// where its texts are once it has settled.
    pub(crate) fn windows_with_texts(
        ctx: &egui::Context,
        run: impl FnMut(&egui::Context),
    ) -> Vec<(Vec2, Vec<(String, Rect)>)> {
        sized_windows_with_texts(ctx, None, run)
    }
    /// The texts of the one window `run` opens, made as large as `size`.
    pub(crate) fn window_with_texts(
        ctx: &egui::Context,
        size: Vec2,
        run: impl FnMut(&egui::Context),
    ) -> Vec<(String, Rect)> {
        let mut windows = sized_windows_with_texts(ctx, Some(size), run);
        assert_eq!(windows.len(), 1);
        windows.remove(0).1
    }
    fn sized_windows_with_texts(
        ctx: &egui::Context,
        given: Option<Vec2>,
        mut run: impl FnMut(&egui::Context),
    ) -> Vec<(Vec2, Vec<(String, Rect)>)> {
        ctx.set_embed_viewports(false);
        egui::Context::set_immediate_viewport_renderer(move |ctx, window| {
            let id = window.ids.this;
            let asked = window.builder.inner_size.unwrap_or(Vec2::splat(400.));
            let size = given.unwrap_or(asked);
            let mut draw = window.viewport_ui_cb;
            let mut input = egui::RawInput {
                viewport_id: id,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                ..Default::default()
            };
            input.viewports.entry(id).or_default();
            let out = ctx.run(input, |ctx| draw(ctx));
            let mut texts = crate::date_line::tests::texts(&out);
            texts.retain(|(_, ink)| ink.is_positive());
            SEEN.with(|s| s.borrow_mut().push((size, texts)));
        });
        for _ in 0..3 {
            SEEN.with(|s| s.take());
            let _ = ctx.run(egui::RawInput::default(), &mut run);
        }
        SEEN.with(|s| s.take())
    }

    /// No two of the texts lie on one another, and none leaves `width`.
    pub(crate) fn assert_apart(texts: &[(String, Rect)], width: f32) {
        for (k, (a, at)) in texts.iter().enumerate() {
            assert!(
                at.right() <= width,
                "{a:?} ends at {} of {width}",
                at.right()
            );
            for (b, other) in &texts[..k] {
                assert!(!at.intersects(*other), "{b:?} {other:?} and {a:?} {at:?}");
            }
        }
    }

    /// A new table is laid out twice in its first frame, and the second time
    /// there was nothing to draw: the dialog opened empty.
    #[test]
    fn a_dialog_with_a_table_never_shows_empty() {
        let ctx = egui::Context::default();
        for frame in 0..4 {
            let drawn = windows_drawn(&ctx, |ctx| {
                let mut open = true;
                dialog(ctx, "table", "표", [200., 80.], false, &mut open, |ui| {
                    // Another one comes later on.
                    for id in 0..=usize::from(frame > 1) {
                        egui::Grid::new(id).show(ui, |ui| ui.label("내용"));
                    }
                });
            });
            let (kept, text) = &drawn[0];
            assert!(*kept || text.contains("내용"), "frame {frame}: {text}");
            assert_eq!(*kept, frame == 0 || frame == 2, "frame {frame}");
        }
    }
    #[test]
    fn light_design_switch_updates_palette_and_accent() {
        let ctx = egui::Context::default();
        for viewport in [
            crate::main_viewport(),
            egui::ViewportId::from_hash_of("calendar"),
        ] {
            for variant in [0, 1, 2, 0] {
                let mut input = egui::RawInput {
                    viewport_id: viewport,
                    ..Default::default()
                };
                input.viewports.entry(viewport).or_default();
                let _ = ctx.run(input, |ctx| {
                    apply(
                        ctx,
                        Palette::light(variant),
                        egui::FontFamily::Proportional,
                        14.,
                    );
                    egui::CentralPanel::default().show(ctx, |ui| {
                        assert_eq!(super::variant(ui), variant);
                        assert_eq!(paper(ui), variant == 0);
                        assert_eq!(t(ui).bg, light_tone(variant).bg);
                        assert_eq!(accent(ui), accent_for(variant));
                        assert_eq!(ui.visuals().selection.stroke.color, accent_for(variant));
                    });
                });
            }
        }
    }

    #[test]
    fn a_dialog_has_the_programs_look_and_leaves_that_of_its_window_alone() {
        let ctx = egui::Context::default();
        let look = Look {
            dark: true,
            brighter: false,
            light: 1,
            font: "없는 글꼴".into(),
            font_size: 10.5,
        };
        let own = Palette::light(2);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            look.set_for_program(ctx);
            look.apply_with(ctx, own);
            let before = ctx.style();
            let mut inside = None;
            in_program_look(ctx, || inside = Some(ctx.style().visuals.panel_fill));
            assert_eq!(inside, Some(tone(true).bg));
            assert_eq!(ctx.style(), before);
            // And installing the window's own look again still works.
            look.apply_with(ctx, own);
            assert_eq!(ctx.style().visuals.panel_fill, own.tone.bg);
        });
    }

    #[test]
    fn the_banner_keeps_the_pictures_proportions_at_any_width() {
        let ctx = egui::Context::default();
        let ratio = banner_ratio();
        assert!(
            (ratio - 2.0).abs() < 0.01,
            "the picture is twice as wide as high: {ratio}"
        );
        for width in [120., 190., 400.] {
            let mut size = Vec2::ZERO;
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    size = banner(ui, width).rect.size();
                });
            });
            assert!((size.x / size.y - ratio).abs() < 0.01, "{size:?}");
        }
    }

    #[test]
    fn sweeping_over_a_toolbar_pops_no_tooltips_until_the_pointer_rests() {
        let ctx = egui::Context::default();
        apply(&ctx, Palette::light(1), egui::FontFamily::Proportional, 14.);
        let i = ctx.style().interaction.clone();
        assert!(!i.show_tooltips_only_when_still);
        assert_eq!(i.tooltip_grace_time, 0.);
        assert!(i.tooltip_delay > 0.);
        // Two buttons side by side; (rect, tooltip open) of each.
        let frame = |ctx: &egui::Context, input: egui::RawInput| {
            let mut seen = Vec::new();
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        for label in ["a", "b"] {
                            let r = ui.button(label).on_hover_text("tip");
                            seen.push((r.rect, r.is_tooltip_open()));
                        }
                    });
                });
            });
            seen
        };
        let at = |t: f64, p: Option<egui::Pos2>| egui::RawInput {
            time: Some(t),
            events: p.map(egui::Event::PointerMoved).into_iter().collect(),
            ..Default::default()
        };
        let mut seen = frame(&ctx, at(0., None));
        let (a, b) = (seen[0].0.center(), seen[1].0.center());
        // Resting on "a" shows its tooltip.
        let mut t = 1.;
        let _ = frame(&ctx, at(t, Some(a)));
        while t < 2. {
            t += 0.05;
            seen = frame(&ctx, at(t, None));
        }
        assert!(seen[0].1, "the tooltip of a resting pointer shows");
        // Passing on to "b" does not show its tooltip right away.
        let _ = frame(&ctx, at(t + 0.016, Some(b)));
        for k in 2..6 {
            seen = frame(&ctx, at(t + 0.016 * f64::from(k), None));
            assert!(!seen[1].1, "no tooltip while passing over");
        }
        // It shows once the pointer has rested there.
        let mut u = t + 0.1;
        while u < t + 1.2 {
            u += 0.05;
            seen = frame(&ctx, at(u, None));
        }
        assert!(seen[1].1);
    }
}
