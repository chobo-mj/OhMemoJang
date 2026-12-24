use super::Side;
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
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        crate::ui::toggle_row(
            ui, &mut self.enabled, "가장자리 자동 숨김",
            "스티커나 접힌 메모를 화면 가장자리로 끌어 놓으세요. 압정으로 고정하면 탭에서 꺼냅니다.",
        );
        ui.add_space(8.);
        crate::ui::toggle_row(
            ui,
            &mut self.show_title,
            "탭에 제목 표시",
            "탭이 세로로 길면 제목도 세로로 표시합니다.",
        );
        ui.add_space(12.);
        crate::ui::caption(ui, "탭 크기");
        let mut option = if self.manual { 3 } else { self.preset };
        if crate::ui::segmented(
            ui,
            &mut option,
            &["슬림 16", "기본 24", "넓게 32", "직접 조절"],
        ) {
            self.manual = option == 3;
            if !self.manual {
                self.preset = option;
            }
        }
        ui.add_space(8.);
        if self.manual {
            crate::ui::hint(
                ui,
                "두 탭의 오른쪽 아래 모서리를 각각 끌어 너비와 높이를 정하세요.",
            );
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
        ui.add_space(12.);
        crate::ui::caption(ui, "마우스 감응 영역");
        for (label, dim) in [
            ("탭 깨우기", &mut self.wake_px),
            ("탭 옮기기", &mut self.drop_px),
        ] {
            ui.horizontal_wrapped(|ui| {
                ui.label(label);
                ui.add(egui::Slider::new(dim, 1..=100).suffix(" px"));
            });
        }
        crate::ui::hint(ui,"각 변의 양 끝 60 px는 비워 둡니다. 탭을 끌어 순서와 모니터를 바꾸고 Esc로 취소할 수 있습니다.");
        if ui.button("기본값으로 되돌리기").clicked() {
            *self = Self {
                enabled: self.enabled,
                ..Self::default()
            };
        }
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
    let ink = if color.r() as u32 * 299 + color.g() as u32 * 587 + color.b() as u32 * 114 > 145000 {
        Color32::from_rgb(34, 37, 45)
    } else {
        Color32::WHITE
    };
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
