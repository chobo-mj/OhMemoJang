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
                "마우스가 화면 끝에서 이만큼 안으로 오면 숨긴 탭이 나타나요",
                &mut self.wake_px,
            ),
            (
                "숨기는 거리",
                "스티커를 끌어 화면 끝에서 이만큼 안에 놓으면 탭으로 숨겨요",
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

impl crate::App {
    /// 설정 › 실험실: hiding memos at the edges of the screen.
    pub(crate) fn edge_settings(&mut self, ui: &mut egui::Ui) {
        crate::ui::toggle_row(
            ui,
            &mut self.desktop.edge.enabled,
            "화면 끝에 메모 숨기기",
            "스티커를 화면 끝으로 끌어 놓으면 탭으로 접혀요.\n탭에 마우스를 올리면 펼쳐지고, 메뉴의 ‘탭에서 꺼내기’로 다시 창이 돼요.",
        );
        if !self.desktop.edge.enabled {
            // What there is to it can be seen before it is switched on.
            ui.add_enabled_ui(false, |ui| self.desktop.edge.hiding(ui));
            return;
        }
        // The monitors first: where, then how.
        crate::ui::hint(ui, "변을 누르면 그쪽에 숨기기를 켜고 꺼요");
        let screens = super::usable_screens(&self.desktop);
        if let Some((k, side)) = sides_map(ui, &screens, |s, side| self.edge_tabs(s, side)) {
            let on = screens[k].off[side as usize];
            self.set_edge_side(&screens[k], side, on);
            ui.ctx().request_repaint();
        }
        ui.add_space(6.);
        self.desktop.edge.hiding(ui);
        self.desktop.edge.details(ui);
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

/// The monitors as Windows arranges them; each side can be clicked. Returns
/// the one that was. `tabs` tells how many memos a side holds.
pub(super) fn sides_map(
    ui: &mut egui::Ui,
    screens: &[Screen],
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
        for side in Side::ALL {
            let on = !s.off[side as usize];
            // A bar along the side, and more room than that to hit it.
            let (long, thick, reach) = (0.62, 8., 24.);
            let (bar, hit) = if side.vertical() {
                let x = if side == Side::Left {
                    r.left()
                } else {
                    r.right()
                };
                let dir = if side == Side::Left { 1. } else { -1. };
                let h = r.height() * long;
                let at = |depth: f32, h: f32| {
                    Rect::from_center_size(
                        egui::pos2(x + dir * depth * 0.5, r.center().y),
                        Vec2::new(depth, h),
                    )
                };
                (at(thick, h), at(reach, r.height() - 2. * reach))
            } else {
                let y = if side == Side::Top {
                    r.top()
                } else {
                    r.bottom()
                };
                let dir = if side == Side::Top { 1. } else { -1. };
                let w = r.width() * long;
                let at = |depth: f32, w: f32| {
                    Rect::from_center_size(
                        egui::pos2(r.center().x, y + dir * depth * 0.5),
                        Vec2::new(w, depth),
                    )
                };
                (at(thick, w), at(reach, r.width() - 2. * reach))
            };
            let name = format!("모니터 {} {}", k + 1, side.name());
            let response = ui.interact(
                hit,
                ui.id().with(("edge_side", k, side as u8)),
                egui::Sense::click(),
            );
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, on, &name)
            });
            let hovered = response.hovered() || response.has_focus();
            if hovered {
                ui.painter()
                    .rect_filled(hit, 6., accent.gamma_multiply(0.14));
            }
            if on {
                ui.painter().rect_filled(bar, 4., accent);
            } else {
                ui.painter().rect_stroke(
                    bar,
                    4.,
                    egui::Stroke::new(1.2_f32, tone.line_strong),
                    egui::StrokeKind::Inside,
                );
            }
            let n = tabs(s, side);
            let mut tip = format!(
                "{name} · {}",
                if on {
                    "켜짐 · 누르면 꺼요"
                } else {
                    "꺼짐 · 누르면 켜요"
                }
            );
            if n > 0 {
                tip.push_str(&format!("\n숨긴 메모 {n}개"));
                let at = match side {
                    Side::Left => bar.right_center() + Vec2::new(10., 0.),
                    Side::Right => bar.left_center() - Vec2::new(10., 0.),
                    Side::Top => bar.center_bottom() + Vec2::new(0., 10.),
                    Side::Bottom => bar.center_top() - Vec2::new(0., 10.),
                };
                ui.painter().text(
                    at,
                    egui::Align2::CENTER_CENTER,
                    n.to_string(),
                    egui::FontId::proportional(11.5),
                    tone.muted,
                );
            }
            if response
                .on_hover_text(tip)
                .on_hover_cursor(egui::CursorIcon::PointingHand)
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
