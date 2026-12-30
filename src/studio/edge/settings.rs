use super::panel::{Panel, Panels};
use super::{Screen, Side};
use eframe::egui::{self, Color32, Rect, Vec2};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
    pub show_title: bool,
    manual: bool,
    preset: usize,
    sides: [f32; 2],
    ends: [f32; 2],
    pub wake_px: u8,
    pub drop_px: u8,
    /// A memo opened from its tab goes back there once it is not used.
    pub auto_hide: bool,
    /// Folded memos go into tabs by themselves.
    pub hide_folded: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            show_title: true,
            manual: false,
            preset: 1,
            sides: [24., 100.],
            ends: [100., 24.],
            wake_px: 1,
            drop_px: 100,
            auto_hide: true,
            hide_folded: false,
        }
    }
}

impl Settings {
    pub fn normalized(mut self) -> Self {
        self.wake_px = self.wake_px.clamp(1, 100);
        self.drop_px = self.drop_px.clamp(1, 100);
        self.preset = self.preset.min(2);
        for dim in self.sides.iter_mut().chain(&mut self.ends) {
            *dim = if dim.is_finite() {
                dim.round().clamp(16., 240.)
            } else {
                24.
            };
        }
        self
    }
    pub(in crate::studio) fn auto(self) -> bool {
        self.enabled && self.auto_hide
    }
    pub(super) fn folded(self) -> bool {
        self.auto() && self.hide_folded
    }
    pub(super) fn size(self, side: Side) -> Vec2 {
        if self.manual {
            return if side.vertical() {
                self.sides
            } else {
                self.ends
            }
            .into();
        }
        let thickness = [16., 24., 32.][self.preset];
        let length = if self.show_title { 100. } else { 36. };
        if side.vertical() {
            egui::vec2(thickness, length)
        } else {
            egui::vec2(length, thickness)
        }
    }
    /// How the tabs look and how near the pointer has to come.
    pub(super) fn details(&mut self, ui: &mut egui::Ui) {
        crate::ui::toggle_row(ui, &mut self.show_title, "탭에 제목 표시", "");
        crate::ui::setting(ui, "탭 두께", "", |ui| {
            let mut option = if self.manual { 3 } else { self.preset };
            if crate::ui::segmented(ui, &mut option, &["얇게", "보통", "두껍게", "직접"]) {
                self.manual = option == 3;
                if !self.manual {
                    self.preset = option;
                }
            }
        });
        if self.manual {
            let width = ui.available_width();
            let sample = |ui: &mut egui::Ui, title: &str, dims: &mut [f32; 2]| {
                ui.push_id(title, |ui| {
                    ui.label(egui::RichText::new(title).strong());
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.;
                        for (idx, dim) in dims.iter_mut().enumerate() {
                            if idx == 1 {
                                ui.label("×");
                            }
                            ui.add(
                                egui::DragValue::new(dim)
                                    .speed(1.)
                                    .range(16.0..=240.)
                                    .fixed_decimals(0)
                                    .suffix(" pt"),
                            );
                        }
                    });
                    let (canvas, _) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 260.),
                        egui::Sense::hover(),
                    );
                    ui.painter()
                        .rect_filled(canvas, 6., ui.visuals().faint_bg_color);
                    let rect = Rect::from_min_size(canvas.min + Vec2::splat(9.), (*dims).into());
                    paint_tab(
                        ui.painter(),
                        rect,
                        Color32::from_rgb(255, 231, 148),
                        "오늘 할 일",
                        self.show_title,
                        false,
                    );
                    let grip = ui
                        .interact(
                            Rect::from_center_size(rect.max, Vec2::splat(20.)),
                            ui.id().with("grip"),
                            egui::Sense::drag(),
                        )
                        .on_hover_cursor(egui::CursorIcon::ResizeNwSe);
                    // A press and a long pointer move from the previous control can
                    // share a frame. Anchor to this grip's press, never the last frame.
                    let key = grip.id.with("size_at_press");
                    if grip.drag_started() {
                        ui.data_mut(|d| d.insert_temp(key, rect.size()));
                    }
                    if grip.dragged() || grip.drag_stopped() {
                        let start = ui.data(|d| d.get_temp::<Vec2>(key)).unwrap_or(rect.size());
                        if let Some((at, origin)) = grip
                            .interact_pointer_pos()
                            .zip(ui.input(|i| i.pointer.press_origin()))
                        {
                            *dims = (start + (at - origin))
                                .round()
                                .clamp(Vec2::splat(16.), Vec2::splat(240.))
                                .into();
                            ui.ctx().request_repaint();
                        }
                    }
                    ui.painter()
                        .circle_filled(rect.max, 5., crate::ui::accent(ui));
                });
            };
            if width >= 530. {
                ui.columns(2, |cols| {
                    sample(&mut cols[0], "왼쪽 · 오른쪽", &mut self.sides);
                    sample(&mut cols[1], "위쪽 · 아래쪽", &mut self.ends);
                });
            } else {
                sample(ui, "왼쪽 · 오른쪽", &mut self.sides);
                sample(ui, "위쪽 · 아래쪽", &mut self.ends);
            }
        }
        for (label, explain, dim) in [
            (
                "펼치는 거리",
                "마우스가 화면 끝에서 이만큼 안으로 오면 탭이 나타나요",
                &mut self.wake_px,
            ),
            (
                "숨기는 거리",
                "스티커나 탭을 끌어 화면 끝에서 이만큼 안에 놓으면 숨어요",
                &mut self.drop_px,
            ),
        ] {
            crate::ui::setting(ui, label, explain, |ui| {
                ui.add(egui::Slider::new(dim, 1..=100).suffix(" px"));
            });
        }
        if ui.button("처음 값으로").clicked() {
            *self = Self {
                enabled: self.enabled,
                auto_hide: self.auto_hide,
                hide_folded: self.hide_folded,
                ..Self::default()
            };
        }
    }
}

/// Whose places the page shows: 0 the memos, then those of [`Panel::ALL`].
fn whose() -> egui::Id {
    egui::Id::new("edge_whose")
}

impl crate::App {
    /// 설정 › 화면 끝 숨기기: what hides at which edge of the screen, and how.
    pub(crate) fn edge_settings(&mut self, ui: &mut egui::Ui) {
        use crate::settings::group;
        group(ui, "숨길 자리", |ui| self.edge_places(ui));
        group(ui, "스티커", |ui| {
            let edge = &mut self.desktop.edge;
            crate::ui::toggle_row(
                ui,
                &mut edge.enabled,
                "화면 끝에 숨기기",
                "스티커를 화면 끝으로 끌어 놓으면 탭으로 접혀요.\n탭에 마우스를 올리면 펼쳐지고, 메뉴의 ‘탭에서 꺼내기’로 다시 창이 돼요.",
            );
            // What there is to it can be seen before it is switched on.
            ui.add_enabled_ui(edge.enabled, |ui| edge.hiding(ui));
        });
        let [calendar, notebook] = Panel::ALL.map(|p| self.panel_hides(p));
        group(ui, "캘린더와 수첩", |ui| {
            ui.add_enabled_ui(calendar || notebook, |ui| {
                self.desktop.panels.options(ui, calendar);
            });
        });
        // The tabs of all three look alike.
        if self.desktop.edge.enabled || calendar || notebook {
            group(ui, "탭", |ui| self.desktop.edge.details(ui));
        }
    }

    /// The same page over the window of a panel, for its place.
    pub(crate) fn edge_settings_here(&mut self, ctx: &egui::Context, panel: Panel) {
        ctx.data_mut(|d| d.insert_temp(whose(), 1 + panel as usize));
        self.settings_here(ctx, crate::settings::EDGE);
    }

    /// Whose places are chosen, and the picture they are chosen in.
    fn edge_places(&mut self, ui: &mut egui::Ui) {
        let key = whose();
        let mut whose = ui.data(|d| d.get_temp::<usize>(key)).unwrap_or(0);
        let names = ["스티커", Panel::Calendar.name(), Panel::Notebook.name()];
        if crate::ui::segmented(ui, &mut whose, &names) {
            ui.data_mut(|d| d.insert_temp(key, whose));
        }
        let panel = whose.checked_sub(1).map(|k| Panel::ALL[k]);
        let on = self.desktop.edge.enabled;
        crate::ui::hint(
            ui,
            match panel {
                None if on => "변을 누르면 켜고 꺼요".to_owned(),
                None => "꺼져 있어요 · 변을 누르면 켜져요".to_owned(),
                Some(p) if self.panel_hides(p) => {
                    "화면 끝에 마우스를 대면 나와요 · 다시 누르면 꺼내요".to_owned()
                }
                Some(p) => format!("왼쪽이나 오른쪽 변을 누르면 {} 거기 숨어요", p.subject()),
            },
        );
        let screens = self.edge_screens();
        let look = Look {
            panel,
            stickers: on,
            colors: Panel::ALL.map(|p| self.panel_color(p)),
        };
        let pressed = sides_map(ui, &screens, look, |s, side| self.edge_tabs(s, side));
        let Some((k, side)) = pressed else {
            return;
        };
        let screen = &screens[k];
        match panel {
            None => {
                let turned_on = !on || screen.off[side as usize];
                self.desktop.edge.enabled = true;
                self.set_edge_side(screen, side, turned_on);
            }
            Some(p) => {
                let own = self.panel_at(screen, side) == Some(p);
                if let Err(why) = self.set_panel_edge(p, (!own).then_some((screen, side))) {
                    self.toast = why;
                }
            }
        }
        ui.ctx().request_repaint();
    }
}

impl Settings {
    fn hiding(&mut self, ui: &mut egui::Ui) {
        crate::ui::toggle_row(
            ui,
            &mut self.auto_hide,
            "자동 숨기기",
            "탭에서 꺼내 옮기거나 쓰던 메모가, 다 쓰면 제 탭으로 돌아가요.\n압정으로 고정한 동안에는 숨지 않아요.",
        );
        if self.auto_hide {
            crate::ui::toggle_row(
                ui,
                &mut self.hide_folded,
                "접은 메모도 숨기기",
                "제목 한 줄이나 색상 상자로 접은 메모가 가까운 화면 끝에 숨어요.\n탭에 마우스를 올리면 펼쳐진 크기로 보여요.",
            );
        }
    }
}

impl Panels {
    /// How the calendar and the notebook come and go; one set for both.
    /// `calendar`: that one hides at an edge.
    fn options(&mut self, ui: &mut egui::Ui, calendar: bool) {
        use crate::ui::setting;
        let choice = |ui: &mut egui::Ui, name, tip, on: &mut bool, labels: [&str; 2]| {
            setting(ui, name, tip, |ui| {
                let mut k = usize::from(*on);
                if crate::ui::segmented(ui, &mut k, &labels) {
                    *on = k == 1;
                }
            });
        };
        choice(
            ui,
            "가장자리에 대면",
            "‘탭 보이기’는 나온 탭에 마우스를 올려야 펼쳐져요",
            &mut self.at_once,
            ["탭 보이기", "바로 펼치기"],
        );
        choice(ui, "높이", "", &mut self.full, ["원래 크기", "화면에 맞춤"]);
        for (name, tip, value, range) in [
            (
                "나오는 시간",
                "마우스가 이만큼 머물면 나와요",
                &mut self.show_after,
                Self::SHOW,
            ),
            (
                "숨는 시간",
                "마우스가 떠나고 이만큼 지나면 숨어요",
                &mut self.hide_after,
                Self::HIDE,
            ),
        ] {
            setting(ui, name, tip, |ui| {
                let slider = egui::Slider::new(value, range).step_by(0.1);
                ui.add(slider.fixed_decimals(1).suffix("초"));
            });
        }
        ui.add_enabled_ui(calendar, |ui| {
            crate::ui::toggle_row(
                ui,
                &mut self.drag_opens,
                "메모를 끌면 캘린더 펼치기",
                "메모를 캘린더가 숨은 변으로 끌고 가면 펼쳐져서 날짜에 놓을 수 있어요",
            );
        });
    }
}

/// What [`sides_map`] shows.
#[derive(Clone, Copy)]
pub(super) struct Look {
    /// Whose edge is chosen; `None`: those of the memos.
    pub panel: Option<Panel>,
    /// Memos are hidden at all.
    pub stickers: bool,
    /// The tabs of the calendar and the notebook.
    pub colors: [Color32; 2],
}

/// The monitors as Windows arranges them; each side can be pressed. Returns
/// the one that was. `tabs` tells how many memos a side holds.
pub(super) fn sides_map(
    ui: &mut egui::Ui,
    screens: &[Screen],
    look: Look,
    tabs: impl Fn(&Screen, Side) -> usize,
) -> Option<(usize, Side)> {
    let tone = crate::ui::t(ui);
    let accent = crate::ui::accent(ui);
    let all = screens
        .iter()
        .fold(Rect::NOTHING, |all, s| all.union(s.full));
    if !all.is_positive() {
        crate::ui::hint(ui, "모니터를 찾지 못했어요");
        return None;
    }
    let room = Vec2::new(ui.available_width().min(620.), 230.);
    let scale = (room.x / all.width()).min(room.y / all.height());
    let (canvas, _) = ui.allocate_exact_size(all.size() * scale, egui::Sense::hover());
    let mut clicked = None;
    for (k, s) in screens.iter().enumerate() {
        let min = canvas.min + (s.full.min - all.min) * scale;
        let r = Rect::from_min_size(min, s.full.size() * scale).shrink(5.);
        ui.painter().rect_filled(r, 8., tone.field);
        ui.painter().text(
            r.center(),
            egui::Align2::CENTER_CENTER,
            (k + 1).to_string(),
            egui::FontId::proportional((r.height() * 0.34).clamp(18., 54.)),
            tone.faint,
        );
        // How far from a side it can be hit: less on a small picture. Where
        // only left and right count they have more room.
        let reach = Vec2::new(
            if look.panel.is_some() {
                (r.width() * 0.4).min(44.)
            } else {
                (r.width() * 0.3).min(24.)
            },
            (r.height() * 0.3).min(24.),
        );
        for side in Side::ALL {
            // A part of the side: so deep, and so long.
            let at = |depth: f32, long: f32| {
                let edge = match side {
                    Side::Left => r.left_center(),
                    Side::Right => r.right_center(),
                    Side::Top => r.center_top(),
                    Side::Bottom => r.center_bottom(),
                };
                let size = if side.vertical() {
                    Vec2::new(depth, long)
                } else {
                    Vec2::new(long, depth)
                };
                Rect::from_center_size(edge + side.inward() * depth * 0.5, size)
            };
            let (bar, hit) = if side.vertical() {
                let corners = if look.panel.is_some() { 0. } else { reach.y };
                let long = r.height() - 2. * corners;
                (at(8., r.height() * 0.62), at(reach.x, long))
            } else {
                let long = r.width() - 2. * reach.x;
                (at(8., r.width() * 0.62), at(reach.y, long))
            };
            let name = format!("모니터 {} {}", k + 1, side.name());
            let here = s.panel[side as usize];
            let n = tabs(s, side);
            // Whether it is on, whether a press does something, and why.
            let (on, can, mut tip) = match (look.panel, here) {
                (Some(p), Some((q, _))) if p == q => (true, true, format!("{name}\n누르면 꺼내요")),
                (_, Some((q, _))) => (false, false, format!("{} 숨는 자리예요", q.subject())),
                (Some(_), _) if !side.vertical() => {
                    (false, false, "왼쪽과 오른쪽에만 숨겨요".to_owned())
                }
                (Some(_), _) if !s.long_enough(side) => {
                    (false, false, "너무 짧아서 숨길 수 없어요".to_owned())
                }
                (Some(p), _) => {
                    let mut tip = format!("{name}\n누르면 {} 여기 숨어요", p.subject());
                    if n > 0 {
                        tip.push_str(&format!("\n숨긴 메모 {n}개는 다른 변으로 가요"));
                    }
                    (false, true, tip)
                }
                (None, _) => {
                    let on = !s.off[side as usize];
                    let what = if on && look.stickers {
                        "켜짐 · 누르면 꺼요"
                    } else {
                        "꺼짐 · 누르면 켜요"
                    };
                    let mut tip = format!("{name} · {what}");
                    if n > 0 {
                        tip.push_str(&format!("\n숨긴 메모 {n}개"));
                    }
                    (on, true, tip)
                }
            };
            if here.is_some_and(|(_, guest)| guest) {
                tip.push_str("\n빠진 모니터를 다시 연결하면 제자리로 가요");
            }
            let sense = if can {
                egui::Sense::click()
            } else {
                egui::Sense::hover()
            };
            let id = ui.id().with(("edge_side", k, side as u8));
            let response = ui.interact(hit, id, sense);
            response.widget_info(|| {
                let whose = here.map_or("", |(p, _)| p.name());
                let name = if whose.is_empty() {
                    name.clone()
                } else {
                    format!("{name} — {whose}")
                };
                egui::WidgetInfo::selected(egui::WidgetType::Checkbox, can, on, name)
            });
            let hovered = can && (response.hovered() || response.has_focus());
            let p = ui.painter();
            if hovered {
                p.rect_filled(hit, 6., accent.gamma_multiply(0.14));
            }
            let outline = |color| {
                let line = egui::Stroke::new(1.2_f32, color);
                p.rect_stroke(bar, 4., line, egui::StrokeKind::Inside);
            };
            // A tab of a panel, as it is at the edge of the screen.
            let chip = at((reach.x * 0.9).min(22.), (r.height() * 0.62).min(40.));
            let icon = |panel: Panel, ink: Color32| {
                let size = (chip.width().min(chip.height()) - 6.).min(16.);
                let place = Rect::from_center_size(chip.center(), Vec2::splat(size));
                crate::icons::paint_icon(p, place, panel.icon(), ink);
            };
            match (look.panel, here) {
                (_, Some((q, _))) => {
                    // The whole side is its own.
                    let color = look.colors[q as usize];
                    let ink = ink_on(color);
                    let edge = egui::Stroke::new(1_f32, ink.gamma_multiply(0.28));
                    let line = if look.panel == Some(q) {
                        egui::Stroke::new(2_f32, accent)
                    } else {
                        edge
                    };
                    for (part, line) in [(bar, edge), (chip, line)] {
                        p.rect_filled(part, 4., color);
                        p.rect_stroke(part, 4., line, egui::StrokeKind::Outside);
                    }
                    icon(q, ink);
                }
                (Some(q), _) if can => {
                    outline(accent);
                    if hovered {
                        p.rect_filled(chip, 4., look.colors[q as usize].gamma_multiply(0.7));
                        icon(q, ink_on(look.colors[q as usize]));
                    }
                }
                (Some(_), _) => {
                    p.rect_filled(bar, 4., tone.line);
                }
                (None, _) if on => {
                    let faint = if look.stickers { 1. } else { 0.3 };
                    p.rect_filled(bar, 4., accent.gamma_multiply(faint));
                }
                (None, _) => outline(tone.line_strong),
            }
            if n > 0 && here.is_none() && !(hovered && look.panel.is_some()) {
                p.text(
                    bar.center() + side.inward() * 14.,
                    egui::Align2::CENTER_CENTER,
                    n.to_string(),
                    egui::FontId::proportional(11.5),
                    tone.muted,
                );
            }
            let cursor = if can {
                egui::CursorIcon::PointingHand
            } else {
                egui::CursorIcon::Default
            };
            if response
                .on_hover_text(tip)
                .on_hover_cursor(cursor)
                .clicked()
            {
                clicked = Some((k, side));
            }
        }
    }
    clicked
}

/// Letters that can be read on a tab of this color.
pub(super) fn ink_on(color: Color32) -> Color32 {
    if color.r() as u32 * 299 + color.g() as u32 * 587 + color.b() as u32 * 114 > 145000 {
        Color32::from_rgb(34, 37, 45)
    } else {
        Color32::WHITE
    }
}

pub(super) fn paint_tab(
    p: &egui::Painter,
    r: Rect,
    color: Color32,
    title: &str,
    show: bool,
    active: bool,
) {
    let ink = ink_on(color);
    p.rect_filled(r, 4., color);
    let line = if active {
        egui::Stroke::new(2_f32, ink)
    } else {
        egui::Stroke::new(1_f32, ink.gamma_multiply(0.28))
    };
    p.rect_stroke(r, 4., line, egui::StrokeKind::Inside);
    if !show {
        return;
    }
    let vertical = r.height() > r.width();
    let font = egui::FontId::proportional((r.width().min(r.height()) - 3.).clamp(9., 14.));
    let p = p.with_clip_rect(r.shrink(1.5));
    let title = if title.trim().is_empty() {
        "새 메모"
    } else {
        title.trim()
    };
    if vertical {
        let advance = font.size + 1.;
        let cap = ((r.height() - 3.) / advance).floor().max(1.) as usize;
        let mut chars = title
            .chars()
            .filter(|c| !c.is_control())
            .take(cap + 1)
            .collect::<Vec<_>>();
        if chars.len() > cap {
            chars.truncate(cap);
            chars[cap - 1] = '…';
        }
        let top = r.center().y - advance * (chars.len() as f32 - 1.) * 0.5;
        for (i, c) in chars.into_iter().enumerate() {
            p.text(
                egui::pos2(r.center().x, top + i as f32 * advance),
                egui::Align2::CENTER_CENTER,
                c,
                font.clone(),
                ink,
            );
        }
    } else {
        let mut job = egui::text::LayoutJob::single_section(
            title.chars().take(128).collect(),
            egui::TextFormat {
                font_id: font,
                color: ink,
                ..Default::default()
            },
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width((r.width() - 6.).max(1.));
        let galley = p.layout_job(job);
        p.galley(r.center() - galley.size() * 0.5, galley, ink);
    }
}
