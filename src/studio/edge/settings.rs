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
    /// None preserves the original dwell, switching and travel delays.
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::storage::lenient"
    )]
    pub(super) show_after: Option<f64>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::storage::lenient"
    )]
    pub(super) preview_hide_after: Option<f64>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::storage::lenient"
    )]
    pub(super) edit_hide_after: Option<f64>,
}

const WAKE_MAX: u8 = 100;
const DROP_MAX: u8 = 200;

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
            show_after: None,
            preview_hide_after: None,
            edit_hide_after: None,
        }
    }
}

impl Settings {
    const SHOW: std::ops::RangeInclusive<f64> = 0.0..=1.;
    const HIDE: std::ops::RangeInclusive<f64> = 0.2..=3.;
    const EDIT_HIDE: std::ops::RangeInclusive<f64> = 0.2..=10.;
    pub fn normalized(mut self) -> Self {
        for (delay, range) in [
            (&mut self.show_after, Self::SHOW),
            (&mut self.preview_hide_after, Self::HIDE),
            (&mut self.edit_hide_after, Self::EDIT_HIDE),
        ] {
            *delay = delay
                .filter(|d| d.is_finite())
                .map(|d| d.clamp(*range.start(), *range.end()));
        }
        self.wake_px = self.wake_px.clamp(1, WAKE_MAX);
        self.drop_px = self.drop_px.clamp(1, DROP_MAX);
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
        crate::settings::toggle_row(ui, &mut self.show_title, "탭에 제목 표시", "");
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
        for (label, explain, dim, max) in [
            (
                "펼치는 거리",
                "마우스가 화면 끝에서 이만큼 안으로 오면 탭이 나타나요",
                &mut self.wake_px,
                WAKE_MAX,
            ),
            (
                "숨기는 거리",
                "스티커나 탭을 끌어 화면 끝에서 이만큼 안에 놓으면 숨어요",
                &mut self.drop_px,
                DROP_MAX,
            ),
        ] {
            crate::ui::setting(ui, label, explain, |ui| {
                ui.add(egui::Slider::new(dim, 1..=max).suffix(" px"));
            });
        }
        if ui.button("처음 값으로").clicked() {
            *self = Self {
                enabled: self.enabled,
                auto_hide: self.auto_hide,
                hide_folded: self.hide_folded,
                show_after: self.show_after,
                preview_hide_after: self.preview_hide_after,
                edit_hide_after: self.edit_hide_after,
                ..Self::default()
            };
        }
    }
}

impl crate::App {
    /// 설정 › 화면 끝 숨기기: what hides at which edge of the screen, and how.
    pub(crate) fn edge_settings(&mut self, ui: &mut egui::Ui) {
        use crate::settings::group;
        crate::settings::group_with_tip(ui, "숨길 자리",
            "왼쪽이나 오른쪽 아이콘을 누르면 탭이 배치되고, 다시 누르면 해제돼요.\n맨 아래의 겹친 아이콘으로 세 탭을 한꺼번에 배치하거나 해제할 수 있어요.\n바깥 선은 스티커를 숨길 변이에요. 패널이 있는 변은 제외돼요.",
            |ui| self.edge_places(ui));
        group(ui, "스티커", |ui| {
            let edge = &mut self.desktop.edge;
            crate::settings::toggle_row(
                ui,
                &mut edge.enabled,
                "화면 끝에 숨기기",
                "스티커를 화면 끝으로 끌어 놓으면 탭으로 접혀요.\n탭에 마우스를 올리면 펼쳐지고, 메뉴의 ‘탭에서 꺼내기’로 다시 창이 돼요.",
            );
            // What there is to it can be seen before it is switched on.
            ui.add_enabled_ui(edge.enabled, |ui| edge.hiding(ui));
        });
        let any = self.desktop.panels.any();
        group(ui, "캘린더 · 수첩 · 폴더", |ui| {
            ui.add_enabled_ui(any, |ui| {
                let shared = Panels::shared(&self.edge_screens());
                self.desktop.panels.options(ui, shared);
            });
        });
        if self.desktop.edge.enabled || any {
            group(ui, "탭", |ui| self.desktop.edge.details(ui));
        }
    }

    /// The same page over the window of a panel, for its place.
    pub(crate) fn edge_settings_here(&mut self, ctx: &egui::Context, panel: Panel) {
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("edge_highlight"), panel));
        self.settings_here(ctx, crate::settings::EDGE);
    }

    fn edge_places(&mut self, ui: &mut egui::Ui) {
        let on = self.desktop.edge.enabled;
        let screens = self.edge_screens();
        let look = Look {
            highlight: self
                .desktop
                .settings_dialog
                .and_then(|_| ui.data(|d| d.get_temp(egui::Id::new("edge_highlight")))),
            stickers: on,
            colors: Panel::ALL.map(|p| self.panel_color(p)),
        };
        let pressed = sides_map(ui, &screens, look, |s, side| self.edge_tabs(s, side));
        let Some((k, side, target)) = pressed else {
            return;
        };
        let screen = &screens[k];
        match target {
            Target::Stickers => {
                let turned_on = !on || screen.off[side as usize];
                self.desktop.edge.enabled = true;
                self.set_edge_side(screen, side, turned_on);
            }
            Target::One(_) | Target::All => {
                let remove = match target {
                    Target::One(p) => screen.side_of(p) == Some(side),
                    _ => screen.panel[side as usize].len() == Panel::ALL.len(),
                };
                for p in Panel::ALL {
                    if target != Target::All && target != Target::One(p) {
                        continue;
                    }
                    if !remove && screen.side_of(p) == Some(side) {
                        continue;
                    }
                    if let Err(why) = self.set_panel_edge(p, (!remove).then_some((screen, side))) {
                        self.toast = why;
                        break;
                    }
                }
            }
        }
        ui.ctx().request_repaint();
    }
}

impl Settings {
    fn hiding(&mut self, ui: &mut egui::Ui) {
        crate::settings::toggle_row(
            ui,
            &mut self.auto_hide,
            "자동 숨기기",
            "탭에서 꺼내 옮기거나 쓰던 메모가, 다 쓰면 제 탭으로 돌아가요.\n압정으로 고정한 동안에는 숨지 않아요.",
        );
        if self.auto_hide {
            crate::settings::toggle_row(
                ui,
                &mut self.hide_folded,
                "접은 메모도 숨기기",
                "제목 한 줄이나 색상 상자로 접은 메모가 가까운 화면 끝에 숨어요.\n탭에 마우스를 올리면 펼쳐진 크기로 보여요.",
            );
        }
        let seconds = |ui: &mut egui::Ui,
                       label: &str,
                       tip: &str,
                       delay: &mut Option<f64>,
                       default: f64,
                       range: std::ops::RangeInclusive<f64>| {
            crate::ui::setting(ui, label, tip, |ui| {
                let width = (ui.available_width() - 78.).max(75.);
                ui.spacing_mut().slider_width = ui.spacing().slider_width.min(width);
                let mut value = delay.unwrap_or(default);
                if ui
                    .add(
                        egui::Slider::new(&mut value, range)
                            .step_by(0.1)
                            .fixed_decimals(1)
                            .suffix("초"),
                    )
                    .changed()
                {
                    *delay = Some(value);
                }
            });
        };
        seconds(
            ui,
            "나오는 시간",
            "탭에 마우스를 올리면 이 시간이 지난 뒤 펼쳐요. 0초면 바로 펼쳐요.",
            &mut self.show_after,
            0.1,
            Self::SHOW,
        );
        seconds(
            ui,
            "미리보기 숨김",
            "스티커를 클릭하지 않고 마우스를 떼면 이 시간이 지난 뒤 숨겨요.",
            &mut self.preview_hide_after,
            0.5,
            Self::HIDE,
        );
        ui.add_enabled_ui(self.auto_hide, |ui| {
            seconds(
                ui,
                "편집 후 숨김",
                "편집하거나 옮긴 스티커에서 마우스와 키보드 포커스가 모두 떠난 뒤부터 세요.",
                &mut self.edit_hide_after,
                super::auto::AWAY,
                Self::EDIT_HIDE,
            );
        });
        if (self.show_after.is_some()
            || self.preview_hide_after.is_some()
            || self.edit_hide_after.is_some())
            && ui.button("스티커 시간 초기화").clicked()
        {
            self.show_after = None;
            self.preview_hide_after = None;
            self.edit_hide_after = None;
        }
    }
}

impl Panels {
    fn options(&mut self, ui: &mut egui::Ui, shared: bool) {
        use crate::ui::setting;
        let choice = |ui: &mut egui::Ui, name, tip, on: &mut bool, labels: [&str; 2]| {
            setting(ui, name, tip, |ui| {
                let mut k = usize::from(*on);
                if crate::ui::segmented(ui, &mut k, &labels) {
                    *on = k == 1;
                }
            });
        };
        let tip = if shared && self.at_once {
            "여러 탭이 한쪽에 있어 ‘바로 펼치기’를 잠시 껐어요. 각 변에 탭이 하나씩만 남으면 다시 켜져요."
        } else if shared {
            "같은 변에 여러 탭이 있으면 원하는 탭에 마우스를 올려 펼쳐요."
        } else {
            "‘바로 펼치기’는 한 변에 탭이 하나일 때 사용할 수 있어요."
        };
        setting(ui, "가장자리에 대면", tip, |ui| {
            let mut mode = usize::from(!shared && self.at_once);
            ui.add_enabled_ui(!shared, |ui| {
                if crate::ui::segmented(ui, &mut mode, &["탭 보이기", "바로 펼치기"]) {
                    self.at_once = mode == 1;
                }
            })
            .response
            .on_hover_text(tip);
        });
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
        crate::settings::toggle_row(
            ui,
            &mut self.drag_opens,
            "메모를 끌면 패널 펼치기",
            "스티커를 탭으로 끌어 날짜, 프로젝트 또는 폴더에 놓으세요",
        );
    }
}

/// What [`sides_map`] shows.
#[derive(Clone, Copy)]
pub(super) struct Look {
    pub highlight: Option<Panel>,
    pub stickers: bool,
    pub colors: [Color32; Panel::ALL.len()],
}

/// Keep the Windows layout when it leaves room for separate hit targets.
/// Otherwise wrap monitors instead of shrinking buttons below a usable size.
fn monitor_rects(ui: &mut egui::Ui, screens: &[Screen]) -> Vec<Rect> {
    let all = screens.iter().fold(Rect::NOTHING, |r, s| r.union(s.full));
    if !all.is_positive() {
        crate::ui::hint(ui, "모니터를 찾지 못했어요");
        return Vec::new();
    }
    let width = ui.available_width().min(700.);
    let scale = (width / all.width()).min(230. / all.height());
    if screens
        .iter()
        .all(|s| s.full.width() * scale >= 164. && s.full.height() * scale >= 194.)
    {
        let size = all.size() * scale;
        let (canvas, _) = ui.allocate_exact_size(Vec2::new(width, size.y), egui::Sense::hover());
        let start = canvas.center() - size * 0.5;
        return screens
            .iter()
            .map(|s| {
                Rect::from_min_size(
                    start + (s.full.min - all.min) * scale,
                    s.full.size() * scale,
                )
                .shrink(4.)
            })
            .collect();
    }
    let columns = ((width / 164.).floor() as usize).max(1).min(screens.len());
    let cell = Vec2::new(width / columns as f32, 196.);
    let size = Vec2::new(width, cell.y * screens.len().div_ceil(columns) as f32);
    let (canvas, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let mut order: Vec<_> = (0..screens.len()).collect();
    order.sort_by_key(|&i| (screens[i].full.left() as i32, screens[i].full.top() as i32));
    let mut rects = vec![Rect::NOTHING; screens.len()];
    for (k, i) in order.into_iter().enumerate() {
        let at = canvas.min + cell * Vec2::new((k % columns) as f32, (k / columns) as f32);
        rects[i] = Rect::from_min_size(at, cell).shrink(4.);
    }
    rects
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Stickers,
    One(Panel),
    All,
}

/// Each panel has a direct toggle inside both sides of the monitor.
/// The four outside strips are only for stickers.
pub(super) fn sides_map(
    ui: &mut egui::Ui,
    screens: &[Screen],
    look: Look,
    tabs: impl Fn(&Screen, Side) -> usize,
) -> Option<(usize, Side, Target)> {
    let tone = crate::ui::t(ui);
    let accent = crate::ui::accent(ui);
    let mut clicked = None;
    let rects = monitor_rects(ui, screens);
    for (k, (s, r)) in screens.iter().zip(rects).enumerate() {
        let p = ui.painter();
        p.rect_filled(r, 10., tone.field);
        p.rect_stroke(
            r,
            10.,
            egui::Stroke::new(1_f32, tone.line),
            egui::StrokeKind::Inside,
        );
        let number = p.text(
            r.center(),
            egui::Align2::CENTER_CENTER,
            (k + 1).to_string(),
            egui::FontId::proportional((r.width() * 0.13).clamp(20., 34.)),
            tone.muted,
        );
        let display = if s.primary {
            "주 모니터"
        } else {
            "모니터"
        };
        ui.interact(number, ui.id().with(("display", k)), egui::Sense::hover())
            .on_hover_text(format!(
                "{display} {} · {} × {}",
                k + 1,
                s.full.width(),
                s.full.height()
            ));
        for side in Side::ALL {
            let edge = match side {
                Side::Left => r.left_center(),
                Side::Right => r.right_center(),
                Side::Top => r.center_top(),
                Side::Bottom => r.center_bottom(),
            };
            let vertical = side.vertical();
            let span = if vertical { r.height() } else { r.width() };
            let strip = |depth: f32, length: f32| {
                let size = if vertical {
                    Vec2::new(depth, length)
                } else {
                    Vec2::new(length, depth)
                };
                Rect::from_center_size(edge + side.inward() * depth * 0.5, size)
            };
            let peers = &s.panel[side as usize];
            let n = tabs(s, side);
            let can = peers.is_empty() && s.long_enough(side);
            let enabled = can && look.stickers && !s.off[side as usize];
            let name = format!("모니터 {} {}", k + 1, side.name());
            let hit = strip(20., span - 42.);
            let response = ui.interact(
                hit,
                ui.id().with(("edge_side", k, side as u8)),
                if can {
                    egui::Sense::click()
                } else {
                    egui::Sense::hover()
                },
            );
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::Checkbox, can, enabled, &name)
            });
            let color = if enabled || (can && (response.hovered() || response.has_focus())) {
                accent
            } else if can {
                tone.line_strong
            } else {
                tone.line
            };
            let bar = strip(7., (span - 48.).min(132.)).translate(side.inward() * 5.);
            p.rect_filled(bar, 4., color);
            let tip = if !can {
                "패널이 있거나 너무 짧은 변에는 스티커를 숨길 수 없어요".into()
            } else {
                format!(
                    "{name} · 스티커 {}개 · 누르면 {}",
                    n,
                    if enabled { "꺼요" } else { "켜요" }
                )
            };
            if response
                .on_hover_text(tip)
                .on_hover_cursor(if can {
                    egui::CursorIcon::PointingHand
                } else {
                    egui::CursorIcon::Default
                })
                .clicked()
                && can
            {
                clicked = Some((k, side, Target::Stickers));
            }
            if n > 0 && can {
                let at = edge + side.inward() * 9.;
                p.circle_filled(at, 9., color);
                p.text(
                    at,
                    egui::Align2::CENTER_CENTER,
                    n.to_string(),
                    egui::FontId::proportional(11.),
                    ink_on(color),
                );
            }
            if !vertical {
                continue;
            }
            let width = ((r.width() - 76.) * 0.5).clamp(28., 38.);
            let column = edge + side.inward() * (22. + width * 0.5);
            let available = s.long_enough(side);
            if available {
                let all = peers.len() == Panel::ALL.len();
                let title = if all {
                    "모두 해제"
                } else {
                    "모두 배치"
                };
                let button =
                    Rect::from_center_size(column + Vec2::new(0., 56.), Vec2::new(width, 27.));
                let r = ui.interact(
                    button,
                    ui.id().with(("panel_all", k, side as u8)),
                    egui::Sense::click(),
                );
                let label = format!("{name} {title}");
                r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
                if r.hovered() || r.has_focus() {
                    p.rect_filled(button, 6., tone.hover);
                }
                let layers = button.center() - Vec2::new(2., 0.);
                crate::icons::paint_icon(
                    p,
                    Rect::from_center_size(layers, Vec2::splat(19.)),
                    crate::icons::Icon::Preset,
                    tone.muted,
                );
                let badge = layers + Vec2::new(9., 5.);
                p.circle_filled(badge, 5.5, accent);
                let sign = if all {
                    crate::icons::Icon::Minus
                } else {
                    crate::icons::Icon::Plus
                };
                crate::icons::paint_icon(
                    p,
                    Rect::from_center_size(badge, Vec2::splat(11.)),
                    sign,
                    ink_on(accent),
                );
                let tip = if all {
                    "이쪽에 배치한 세 탭을 모두 해제해요".to_owned()
                } else if n > 0 {
                    format!("세 탭을 이쪽으로 모아요. 숨긴 스티커 {n}개는 다른 변으로 가요")
                } else {
                    "캘린더, 수첩, 폴더를 이쪽으로 모아요".to_owned()
                };
                if r.on_hover_text(format!("{label}\n{tip}"))
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    clicked = Some((k, side, Target::All));
                }
            }
            for (i, panel) in Panel::ALL.into_iter().enumerate() {
                let rect = Rect::from_center_size(
                    column + Vec2::new(0., (i as f32 - 1.) * 36. - 16.),
                    Vec2::new(width, 31.),
                );
                let active = s.side_of(panel) == Some(side);
                let label = format!("{name} {}", panel.name());
                let response = ui.interact(
                    rect,
                    ui.id().with(("panel_side", k, side as u8, i)),
                    if available {
                        egui::Sense::click()
                    } else {
                        egui::Sense::hover()
                    },
                );
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::Checkbox,
                        available,
                        active,
                        &label,
                    )
                });
                let hover = response.hovered() || response.has_focus();
                let fill = if active {
                    look.colors[i]
                } else if hover {
                    tone.hover
                } else {
                    tone.bg
                };
                let ink = if active {
                    ink_on(fill)
                } else if available {
                    tone.ink
                } else {
                    tone.faint
                };
                let line = if hover || look.highlight == Some(panel) {
                    accent
                } else {
                    tone.line
                };
                p.rect_filled(rect, 7., fill);
                p.rect_stroke(
                    rect,
                    7.,
                    egui::Stroke::new(if hover { 2_f32 } else { 1_f32 }, line),
                    egui::StrokeKind::Inside,
                );
                if active {
                    // Mark the choice even when the calendar color matches the theme.
                    let badge = rect.right_top() + Vec2::new(-4., 4.);
                    p.circle_filled(badge, 6., ink);
                    crate::icons::paint_icon(
                        p,
                        Rect::from_center_size(badge, Vec2::splat(10.)),
                        crate::icons::Icon::Check,
                        fill,
                    );
                }
                crate::icons::paint_icon(
                    p,
                    Rect::from_center_size(rect.center(), Vec2::splat(19.)),
                    panel.icon(),
                    ink,
                );
                let mut tip = if active {
                    format!("{label} · 누르면 해제해요")
                } else {
                    format!("{label} · 누르면 이쪽에 배치해요")
                };
                if !available {
                    tip = "너무 짧아서 숨길 수 없어요".into();
                } else if peers.contains(&(panel, true)) {
                    tip.push_str("\n빠진 모니터를 다시 연결하면 제자리로 가요");
                } else if n > 0 {
                    tip.push_str(&format!("\n숨긴 스티커 {n}개는 다른 변으로 가요"));
                }
                if response
                    .on_hover_text(tip)
                    .on_hover_cursor(if available {
                        egui::CursorIcon::PointingHand
                    } else {
                        egui::CursorIcon::Default
                    })
                    .clicked()
                    && available
                {
                    clicked = Some((k, side, Target::One(panel)));
                }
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
        use unicode_segmentation::UnicodeSegmentation;
        let mut chars = title
            .graphemes(true)
            .filter(|s| !s.chars().any(char::is_control))
            .take(cap + 1)
            .collect::<Vec<_>>();
        if chars.len() > cap {
            chars.truncate(cap);
            chars[cap - 1] = "…";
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
            crate::whole_prefix(title, 128).to_owned(),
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
