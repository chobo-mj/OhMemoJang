//! How the cells of a table look, and the small panels to choose it from.
use super::*;
use crate::table_edit::Rng;

pub(super) type Rgb = [u8; 3];

const fn rgb(c: Color32) -> Rgb {
    [c.r(), c.g(), c.b()]
}

/// Fills: light ones for what is written on in black, and strong ones.
const FILLS: [(&str, Rgb); 12] = [
    ("연회색", [232, 232, 236]),
    ("노랑", rgb(HIGHLIGHTS[1].1)),
    ("연두", rgb(HIGHLIGHTS[2].1)),
    ("하늘", rgb(HIGHLIGHTS[3].1)),
    ("분홍", rgb(HIGHLIGHTS[4].1)),
    ("살구", rgb(HIGHLIGHTS[5].1)),
    ("진회색", [92, 96, 106]),
    ("빨강", rgb(TEXT_COLORS[1].1)),
    ("주황", rgb(TEXT_COLORS[2].1)),
    ("초록", rgb(TEXT_COLORS[3].1)),
    ("파랑", rgb(TEXT_COLORS[4].1)),
    ("보라", rgb(TEXT_COLORS[5].1)),
];
const INKS: [(&str, Rgb); 12] = [
    ("빨강", rgb(TEXT_COLORS[1].1)),
    ("주황", rgb(TEXT_COLORS[2].1)),
    ("초록", rgb(TEXT_COLORS[3].1)),
    ("파랑", rgb(TEXT_COLORS[4].1)),
    ("보라", rgb(TEXT_COLORS[5].1)),
    ("회색", rgb(TEXT_COLORS[6].1)),
    ("검정", [0, 0, 0]),
    ("흰색", [255, 255, 255]),
    ("분홍", [214, 60, 130]),
    ("청록", [0, 128, 128]),
    ("남색", [30, 50, 110]),
    ("갈색", [130, 80, 40]),
];
/// Sizes to choose from, in points.
const SIZES: [f32; 10] = [8., 9., 10., 11., 12., 14., 16., 18., 24., 32.];

/// One change to the look of the selected cells.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Look {
    /// Bold, italic, underline, strike (0 to 3).
    Flag(usize, bool),
    Fill(Option<Rgb>),
    Ink(Option<Rgb>),
    /// In the memo's unit; none follows the memo.
    Size(Option<f32>),
    Align(CellAlign),
}
impl Look {
    pub fn label(self) -> &'static str {
        match self {
            Self::Flag(..) => "셀 서식",
            Self::Fill(_) => "셀 채우기",
            Self::Ink(_) => "셀 글자색",
            Self::Size(_) => "셀 글자 크기",
            Self::Align(_) => "정렬",
        }
    }
    pub fn apply(self, t: &mut Table, rng: Rng) {
        for r in rng.0..=rng.2 {
            for cell in &mut t.cells[r][rng.1..=rng.3] {
                if cell.covered {
                    continue;
                }
                match self {
                    Self::Flag(kind, on) => *flag(&mut cell.format, kind) = on,
                    Self::Fill(c) => cell.fill = c,
                    Self::Ink(c) => cell.text_color = c,
                    Self::Size(s) => cell.size = s,
                    Self::Align(a) => cell.align = a,
                }
            }
        }
    }
    /// Turns a style on, or off where every cell has it.
    pub fn toggle(kind: usize, now: &Looks) -> Self {
        Self::Flag(kind, !*flag(&mut now.format.clone(), kind))
    }
}

/// What the selected cells have in common; `None`: they differ.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Looks {
    /// The styles every cell has.
    pub format: Format,
    pub fill: Option<Option<Rgb>>,
    pub ink: Option<Option<Rgb>>,
    pub size: Option<Option<f32>>,
    pub align: Option<CellAlign>,
}
impl Looks {
    pub fn of(t: &Table, rng: Rng) -> Self {
        let rows = &t.cells[rng.0..=rng.2];
        let mut cells = (rows.iter())
            .flat_map(|row| &row[rng.1..=rng.3])
            .filter(|c| !c.covered);
        // Left is how a cell is written anyway.
        let align = |c: &Cell| match c.align {
            CellAlign::Default => CellAlign::Left,
            a => a,
        };
        let plain = Cell::plain();
        let first = cells.next().unwrap_or(&plain);
        let mut all = Self {
            format: first.format.clone(),
            fill: Some(first.fill),
            ink: Some(first.text_color),
            size: Some(first.size),
            align: Some(align(first)),
        };
        for cell in cells {
            for kind in 0..4 {
                *flag(&mut all.format, kind) &= *flag(&mut cell.format.clone(), kind);
            }
            all.fill = all.fill.filter(|x| *x == cell.fill);
            all.ink = all.ink.filter(|x| *x == cell.text_color);
            all.size = all.size.filter(|x| *x == cell.size);
            all.align = all.align.filter(|x| *x == align(cell));
        }
        all
    }
}

/// The place of a color among those the memo's text can have (0: none).
pub(super) fn index_of(color: Option<Option<Rgb>>, among: &[(&str, Color32)]) -> u8 {
    match color {
        Some(None) => 0,
        Some(Some(c)) => (among.iter().skip(1))
            .position(|&(_, x)| rgb(x) == c)
            .map_or(MIXED, |k| k as u8 + 1),
        None => MIXED,
    }
}
pub(super) fn color_at(index: u8, among: &[(&str, Color32)]) -> Option<Rgb> {
    let k = index as usize;
    among.get(k).filter(|_| k > 0).map(|&(_, c)| rgb(c))
}

const CHIP: f32 = 24.;
/// The width of the panels: seven colors in a row.
pub(super) const PANEL_WIDTH: f32 = 7. * (CHIP + 3.) + 13.;

fn chip(ui: &mut egui::Ui, color: Option<Rgb>, on: bool, name: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(CHIP), Sense::click());
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, on, name));
    let tone = crate::ui::t(ui);
    let square = rect.shrink(2.5);
    let p = ui.painter();
    match color {
        Some([r, g, b]) => {
            p.rect_filled(square, 5., Color32::from_rgb(r, g, b));
        }
        None => {
            let line = Stroke::new(1.5_f32, Color32::from_rgb(214, 48, 49));
            p.line_segment(
                [
                    square.left_bottom() + Vec2::new(3., -3.),
                    square.right_top() + Vec2::new(-3., 3.),
                ],
                line,
            );
        }
    }
    let edge = Stroke::new(1.0_f32, tone.line_strong);
    p.rect_stroke(square, 5., edge, egui::StrokeKind::Inside);
    if on || response.hovered() || response.has_focus() {
        let color = if on {
            crate::ui::accent(ui)
        } else {
            tone.muted
        };
        let ring = Stroke::new(if on { 2.0_f32 } else { 1. }, color);
        p.rect_stroke(rect, 6., ring, egui::StrokeKind::Inside);
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(name)
}

/// What was chosen in a panel, and whether it still moves with the mouse:
/// then all of it is one step to undo.
pub(super) type Picked = Option<(Look, bool)>;

fn colors(
    ui: &mut egui::Ui,
    now: Option<Option<Rgb>>,
    none: &str,
    choice: &[(&str, Rgb)],
    look: fn(Option<Rgb>) -> Look,
) -> Picked {
    let mut picked = None;
    let own = now.flatten().filter(|c| !choice.iter().any(|x| x.1 == *c));
    let key = ui.make_persistent_id(("own_color", none));
    let open = ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(3.);
        if chip(ui, None, now == Some(None), none).clicked() {
            picked = Some((look(None), false));
        }
        for &(name, color) in choice {
            if chip(ui, Some(color), now == Some(Some(color)), name).clicked() {
                picked = Some((look(Some(color)), false));
            }
        }
        let back = own.unwrap_or(rgb(crate::ui::t(ui).field));
        let r = chip(ui, Some(back), own.is_some() || open, "다른 색");
        let ink = cell_colors(
            &Cell {
                fill: Some(back),
                ..Cell::plain()
            },
            Color32::BLACK,
        );
        let plus = Rect::from_center_size(r.rect.center(), Vec2::splat(14.));
        crate::icons::paint_icon(ui.painter(), plus, crate::icons::Icon::Plus, ink.1);
        if r.clicked() {
            ui.data_mut(|d| d.insert_temp(key, !open));
        }
    });
    if open {
        ui.add_space(4.);
        let [r, g, b] = now.flatten().unwrap_or(choice[1].1);
        // The picker thinks in hues, which a gray does not have: it keeps
        // its own state as long as the color is the one it gave.
        let mut color = Color32::from_rgb(r, g, b);
        let picker = ui.scope(|ui| {
            // Its line of numbers is wider than seven colors otherwise.
            let spacing = ui.spacing_mut();
            spacing.slider_width = PANEL_WIDTH - 16.;
            spacing.item_spacing.x = 3.;
            spacing.button_padding.x = 3.;
            spacing.interact_size.x = 20.;
            let opaque = egui::color_picker::Alpha::Opaque;
            egui::color_picker::color_picker_color32(ui, &mut color, opaque)
        });
        if picker.inner {
            picked = Some((look(Some(rgb(color))), true));
        }
    }
    picked
}

pub(super) fn fill_panel(ui: &mut egui::Ui, now: &Looks) -> Picked {
    colors(ui, now.fill, "채우기 없음", &FILLS, Look::Fill)
}
pub(super) fn ink_panel(ui: &mut egui::Ui, now: &Looks) -> Picked {
    colors(ui, now.ink, "기본 글자색", &INKS, Look::Ink)
}

/// Sizes in points, and the memo's own.
pub(super) fn size_panel(ui: &mut egui::Ui, now: &Looks) -> Picked {
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(2.);
        ui.spacing_mut().button_padding = Vec2::new(6., 3.);
        if ui
            .selectable_label(now.size == Some(None), "기본")
            .on_hover_text("메모의 글자 크기")
            .clicked()
        {
            picked = Some((Look::Size(None), false));
        }
        for pt in SIZES {
            let on = (now.size.flatten()).is_some_and(|s| (s * 0.75 - pt).abs() < 0.1);
            if ui.selectable_label(on, format!("{pt:.0}")).clicked() {
                picked = Some((Look::Size(Some(pt / 0.75)), false));
            }
        }
    });
    picked
}

/// Styles, alignment, size and color of the letters.
pub(super) fn text_panel(ui: &mut egui::Ui, now: &Looks) -> Picked {
    use crate::icons::Icon;
    let mut picked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 1.;
        for (kind, icon, name) in [
            (0, Icon::Bold, "굵게"),
            (1, Icon::Italic, "기울임"),
            (2, Icon::Underline, "밑줄"),
            (3, Icon::Strike, "취소선"),
        ] {
            let on = *flag(&mut now.format.clone(), kind);
            if crate::icons::toggle_icon_sized(ui, icon, name, on, CHIP).clicked() {
                picked = Some((Look::toggle(kind, now), false));
            }
        }
        ui.add_space(PANEL_WIDTH - 16. - 7. * (CHIP + 1.));
        for (align, icon, name) in [
            (CellAlign::Left, Icon::AlignLeft, "왼쪽 정렬"),
            (CellAlign::Center, Icon::AlignCenter, "가운데 정렬"),
            (CellAlign::Right, Icon::AlignRight, "오른쪽 정렬"),
        ] {
            let on = now.align == Some(align);
            if crate::icons::toggle_icon_sized(ui, icon, name, on, CHIP).clicked() {
                picked = Some((Look::Align(align), false));
            }
        }
    });
    ui.add_space(4.);
    picked = picked.or(size_panel(ui, now));
    ui.add_space(6.);
    picked.or(ink_panel(ui, now))
}
