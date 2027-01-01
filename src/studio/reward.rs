//! A short, non-interactive layer inside a sticker, never a separate window.
use eframe::egui::{self, Color32, Pos2, Rect, Vec2};
use std::f32::consts::TAU;

const LENGTH: f64 = 2.2;
#[derive(Clone, Copy)]
enum Theme {
    Gold,
    Soft,
    Bright,
    Cute,
}

struct Badge {
    name: &'static str,
    bytes: &'static [u8],
    caption: &'static str,
    theme: Theme,
}

macro_rules! reward {
    ($name:literal,$text:literal,$theme:ident) => {
        Badge {
            name: $name,
            bytes: include_bytes!(concat!("../../assets/rewards/", $name, ".png")),
            caption: $text,
            theme: Theme::$theme,
        }
    };
}

const BADGES: &[Badge] = &[
    reward!("thumbs_up", "역시 넌 최고야!", Bright),
    reward!("crown", "오늘의 업무왕!", Gold),
    reward!("trophy", "정말 훌륭해!", Gold),
    reward!("happy_star", "오늘도 빛나는 너!", Gold),
    reward!("heart", "오늘도 고생했어.", Soft),
    reward!("applause", "박수를 보냅니다!", Bright),
    reward!("cheer_mascot", "해냈구나! 멋져!", Cute),
    reward!("medal", "하나의 성취를 추가했어!", Gold),
    reward!("strong_arm", "조금만 더 힘내자!", Bright),
    reward!("party_popper", "업무 완료 축하해!", Gold),
    reward!("gift", "스스로에게 작은 보상을!", Soft),
    reward!("rocket", "멋진 속도로 해냈어!", Bright),
    reward!("target", "목표 달성! 최고야!", Gold),
    reward!("checklist", "할 일 하나 완료!", Bright),
    reward!("idea", "좋은 아이디어였어!", Bright),
    reward!("sprout", "꾸준함이 큰 성과를 만든다!", Soft),
    reward!("books", "오늘도 한 걸음 성장했어!", Soft),
    reward!("coffee", "잠깐의 휴식도 필요해.", Soft),
    reward!("cat", "오늘도 수고했냥!", Cute),
    reward!("dog", "아주 잘했어!", Cute),
    reward!("penguin", "최고야! 하이파이브!", Cute),
    reward!("bunny", "끝까지 해냈어!", Cute),
    reward!("panda", "정말 대단해!", Cute),
    reward!("frog", "이번에도 멋진 성과!", Cute),
    reward!("rainbow", "좋은 일이 계속될 거야!", Soft),
    reward!("sun", "오늘도 밝게 빛났어!", Soft),
    reward!("clover", "행운이 함께하길!", Soft),
    reward!("diamond", "값진 성과야!", Gold),
    reward!("mountain_flag", "또 하나의 목표를 향해!", Gold),
    reward!("megaphone", "이 기세로 계속 가보자!", Bright),
];

pub(super) struct Reward {
    started: f64,
    duration: f64,
    badge: &'static Badge,
    pub(super) close_after: bool,
}

impl Reward {
    pub(super) fn new(now: f64, index: usize, close_after: bool, length: usize) -> Self {
        Self {
            started: now,
            duration: [1.1, LENGTH, 3.3].get(length).copied().unwrap_or(LENGTH),
            badge: &BADGES[index % BADGES.len()],
            close_after,
        }
    }

    pub(super) fn finished(&self, now: f64) -> bool {
        now - self.started >= self.duration
    }

    fn texture(&self, ctx: &egui::Context) -> egui::TextureHandle {
        let key = egui::Id::new(("completion_art", self.badge.name));
        if let Some(tex) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key)) {
            return tex;
        }
        let rgba = image::load_from_memory(self.badge.bytes)
            .expect("bundled reward PNG")
            .to_rgba8();
        let pixels = egui::ColorImage::from_rgba_unmultiplied(
            [rgba.width() as usize, rgba.height() as usize],
            rgba.as_raw(),
        );
        let tex = ctx.load_texture(self.badge.name, pixels, egui::TextureOptions::LINEAR);
        ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
        tex
    }

    // The second set of stickers has larger margins and occasional fragments
    // of adjacent artwork. Sample just the sprite from the original 256px PNG.
    fn sprite(&self, p: &egui::Painter, rect: Rect) {
        let texture = self.texture(p.ctx()).id();
        // Pixel bounds and, where needed, a notch in the upper left margin.
        let [left, top, right, bottom, x, y] = match self.badge.name {
            "gift" => [52, 72, 193, 208, 0, 0],
            "rocket" => [50, 61, 200, 210, 0, 0],
            "target" => [48, 62, 208, 206, 98, 74],
            "checklist" => [60, 66, 197, 208, 94, 75],
            "idea" => [55, 58, 200, 206, 93, 72],
            "sprout" => [63, 78, 192, 199, 0, 0],
            "books" => [53, 76, 199, 193, 0, 0],
            "coffee" => [57, 61, 187, 205, 0, 0],
            "cat" => [54, 58, 206, 202, 99, 77],
            "dog" => [62, 70, 205, 204, 98, 80],
            "penguin" => [53, 79, 203, 204, 0, 0],
            "bunny" => [47, 55, 208, 206, 96, 80],
            "panda" => [59, 56, 197, 204, 0, 0],
            "frog" => [57, 60, 197, 202, 0, 0],
            "rainbow" => [52, 70, 209, 186, 98, 92],
            "sun" => [54, 71, 207, 197, 95, 94],
            "clover" => [75, 80, 204, 196, 96, 95],
            "diamond" => [68, 70, 204, 192, 141, 91],
            "mountain_flag" => [51, 77, 201, 190, 97, 96],
            "megaphone" => [55, 75, 202, 196, 96, 94],
            _ => {
                p.image(
                    texture,
                    rect,
                    Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 1.)),
                    Color32::WHITE,
                );
                return;
            }
        };
        let source = Rect::from_min_max(
            egui::pos2(left as f32, top as f32),
            egui::pos2(right as f32, bottom as f32),
        );
        let scale = rect.width() * 0.8 / source.size().max_elem();
        let part = |src: Rect| {
            let pos = rect.center() + (src.center() - source.center()) * scale;
            p.image(
                texture,
                Rect::from_center_size(pos, src.size() * scale),
                src * (1. / 256.),
                Color32::WHITE,
            );
        };
        if x == 0 {
            part(source);
        } else {
            part(Rect::from_min_max(
                egui::pos2(x as f32, source.top()),
                egui::pos2(source.right(), y as f32),
            ));
            part(Rect::from_min_max(
                egui::pos2(source.left(), y as f32),
                source.max,
            ));
        }
    }

    pub(super) fn draw(&self, ctx: &egui::Context, now: f64) {
        let t = ((now - self.started).max(0.) * LENGTH / self.duration) as f32;
        let screen = ctx.screen_rect();
        let mut p = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("sticker_reward"),
        ));
        let fade = smooth((LENGTH as f32 - t) / 0.4);
        p.set_opacity(fade);
        let compact = screen.height() < 148.;
        let scale = (screen.height() / 300.)
            .min(screen.width() / 290.)
            .clamp(0.65, 1.);
        let diameter = if compact {
            (screen.height() - 6.).clamp(18., 40.)
        } else {
            96. * scale
        };
        let center = screen.center() + Vec2::new(0., if compact { 0. } else { -12. * scale });
        let pop = 1.15 * smooth((t - 0.08) / 0.12) - 0.15 * smooth((t - 0.20) / 0.20);
        let (colors, ink) = self.badge.theme.colors();
        let progress = smooth((t - 0.25) / 0.17);
        let mut font_size = if compact { 13. } else { 18. * scale };
        let text_width = (screen.width() - if compact { diameter + 36. } else { 44. }).max(50.);
        let mut label = p.layout_no_wrap(
            self.badge.caption.into(),
            egui::FontId::proportional(font_size),
            ink,
        );
        if label.size().x > text_width {
            font_size *= text_width / label.size().x;
            label = p.layout_no_wrap(
                self.badge.caption.into(),
                egui::FontId::proportional(font_size),
                ink,
            );
        }
        let size = label.size()
            + Vec2::new(
                if compact { 14. } else { 28. * scale },
                if compact { 8. } else { 14. * scale },
            );
        let picture = if compact {
            center - Vec2::new(size.x / 2. + 2., 0.)
        } else {
            center
        };
        let label_pos = if compact {
            center + Vec2::new(diameter * 0.5 + 2., 0.)
        } else {
            center
                + Vec2::new(
                    0.,
                    diameter * 0.5 + 8. * scale + size.y / 2. + 10. * (1. - progress),
                )
        };
        for (burst, delay) in [0., 0.13, 0.23].into_iter().enumerate() {
            let origin = center
                + Vec2::new(
                    [0., -0.22, 0.22][burst] * screen.width().min(450.),
                    [0., -12., -21.][burst] * scale,
                );
            fireworks(
                &p,
                origin,
                t - delay,
                burst,
                if compact { 0.36 } else { scale },
                colors,
                self.badge.theme,
            );
        }
        if pop > 0. {
            let rect = Rect::from_center_size(picture, Vec2::splat(diameter * pop));
            self.sprite(&p, rect);
        }
        if progress > 0. {
            p.set_opacity(fade * progress);
            let bubble = Rect::from_center_size(label_pos, size);
            let radius = (size.y * 0.5) as u8;
            p.rect_filled(
                bubble.translate(Vec2::new(0., 2.)),
                radius,
                Color32::from_black_alpha(30),
            );
            p.rect(
                bubble,
                radius,
                Color32::from_rgb(255, 254, 247),
                egui::Stroke::new(1.4_f32, colors[0]),
                egui::StrokeKind::Inside,
            );
            let at = label_pos - label.size() / 2.;
            p.galley(at, label.clone(), ink);
            p.galley(at + Vec2::new(0.45, 0.), label, ink);
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
    }
}

impl Theme {
    fn colors(self) -> (&'static [Color32], Color32) {
        use Color32 as C;
        const GOLD: [C; 3] = [
            C::from_rgb(255, 212, 72),
            C::from_rgb(255, 173, 53),
            C::from_rgb(255, 241, 160),
        ];
        const SOFT: [C; 3] = [
            C::from_rgb(255, 159, 189),
            C::from_rgb(233, 167, 223),
            C::from_rgb(255, 211, 181),
        ];
        const BRIGHT: [C; 4] = [
            C::from_rgb(89, 201, 245),
            C::from_rgb(255, 201, 65),
            C::from_rgb(255, 114, 158),
            C::from_rgb(140, 219, 135),
        ];
        const CUTE: [C; 3] = [
            C::from_rgb(255, 181, 205),
            C::from_rgb(200, 176, 244),
            C::from_rgb(165, 228, 209),
        ];
        match self {
            Self::Gold => (&GOLD, C::from_rgb(97, 60, 16)),
            Self::Soft => (&SOFT, C::from_rgb(126, 52, 75)),
            Self::Bright => (&BRIGHT, C::from_rgb(28, 79, 107)),
            Self::Cute => (&CUTE, C::from_rgb(86, 57, 109)),
        }
    }
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    x * x * (3. - 2. * x)
}

fn fireworks(
    p: &egui::Painter,
    origin: Pos2,
    t: f32,
    burst: usize,
    scale: f32,
    colors: &[Color32],
    theme: Theme,
) {
    if !(0.0..1.9).contains(&t) {
        return;
    }
    let energy = match theme {
        Theme::Soft => 0.83,
        Theme::Bright => 1.12,
        _ => 1.,
    };
    let drag = (1. - (-3.9 * t).exp()) * scale * energy;
    for j in 0..40 {
        // A fixed trajectory per particle, independent of the frame rate.
        let seed = j * 37 + burst * 29;
        let lifetime = 1.05 + (seed % 17) as f32 * 0.05;
        if t >= lifetime {
            continue;
        }
        let angle = TAU * (j as f32 / 40. + burst as f32 * 0.09);
        let dir = Vec2::angled(angle);
        let radius = 64. + (seed % 81) as f32;
        let at = origin
            + dir * (radius * drag)
            + Vec2::new(12. * (t * 4. + seed as f32).sin(), (73. * t - 27.) * t) * scale;
        let color = colors[seed % colors.len()].gamma_multiply(smooth((lifetime - t) / 0.48));
        let s = (2. + (seed % 5) as f32 * 0.63) * scale;
        let kind = (seed + burst) % 8;
        if kind == 0 || (matches!(theme, Theme::Soft | Theme::Cute) && kind == 1) {
            let r = 0.63 * s;
            let a = at - Vec2::new(0.48 * s, 0.);
            let b = at + Vec2::new(0.48 * s, 0.);
            p.circle_filled(a, r, color);
            p.circle_filled(b, r, color);
            p.add(egui::Shape::convex_polygon(
                vec![
                    a - Vec2::new(r * 0.84, -r * 0.54),
                    at + Vec2::new(0., 1.5 * s),
                    b + Vec2::new(r * 0.84, r * 0.54),
                ],
                color,
                egui::Stroke::NONE,
            ));
        } else if kind < 4 {
            let r = s * (1.55 + 0.45 * (13. * t + angle).sin());
            for axis in [Vec2::X, Vec2::Y] {
                let v = axis * r;
                let h = axis.rot90() * r * 0.28;
                p.add(egui::Shape::convex_polygon(
                    vec![at + v, at + h, at - v, at - h],
                    color,
                    egui::Stroke::NONE,
                ));
            }
        } else {
            let v = Vec2::angled(angle + t * (4. + (j % 4) as f32)) * s;
            p.line_segment([at - v, at + v], egui::Stroke::new(0.85 * s, color));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{program_tests::Program, studio::viewport, App};

    fn sticker(close: bool, enabled: bool) -> (Program, usize) {
        let mut app = App::sample(chrono::Local::now().date_naive());
        app.extra.tutorial = 0;
        app.main_open = false;
        app.studio.windows.clear();
        app.prefs.completion_effect = enabled;
        app.prefs.close_completed_sticker = close;
        app.desktop.auto_toolbar = false;
        let i = app.new_sticker();
        app.data.notes[i].title = "보고서".into();
        let mut p = Program::new(app);
        p.settle(0.4);
        (p, i)
    }
    #[test]
    fn reward_plays_before_close_and_stops_on_undo() {
        let (mut p, i) = sticker(true, true);
        let id = viewport(i);
        p.press(id, "완료");
        p.settle(0.45);
        assert!(p.app.data.notes[i].done);
        assert!(p.text(id, BADGES[0].caption).is_some());
        p.press(id, "완료");
        assert!(!p.app.data.notes[i].done);
        p.settle(2.5);
        assert!(p.app.sticker_seen(i));
        assert!(p.app.studio.windows[&i].reward.is_none());
        p.press(id, "완료");
        p.settle(1.);
        assert!(p.app.sticker_seen(i));
        p.settle(1.5);
        assert!(!p.app.sticker_seen(i));
    }
    #[test]
    fn selected_duration_controls_when_stickers_close() {
        for (length, seconds) in [1.1, 2.2, 3.3].into_iter().enumerate() {
            let (mut p, i) = sticker(true, true);
            p.app.prefs.completion_length = length;
            p.press(viewport(i), "완료");
            p.settle(seconds - 0.3);
            assert!(p.app.sticker_seen(i));
            p.settle(0.6);
            assert!(!p.app.sticker_seen(i));
        }
    }
    #[test]
    fn reward_obeys_both_switches() {
        for (close, enabled) in [(false, true), (true, false), (false, false)] {
            let (mut p, i) = sticker(close, enabled);
            p.press(viewport(i), "완료");
            assert_eq!(p.app.sticker_seen(i), !close);
            assert_eq!(p.app.studio.windows[&i].reward.is_some(), enabled);
            p.settle(2.6);
            assert!(p.app.studio.windows[&i].reward.is_none());
            assert_eq!(p.app.sticker_seen(i), !close);
        }
    }
    #[test]
    fn all_thirty_badges_decode_and_fit() {
        assert_eq!(BADGES.len(), 30);
        for b in BADGES {
            let image = image::load_from_memory(b.bytes).unwrap();
            assert_eq!((image.width(), image.height()), (256, 256));
            assert!(image.color().has_alpha() && !b.caption.trim().is_empty());
        }
    }
    #[test]
    #[ignore]
    fn reward_frames() {
        let (mut p, i) = sticker(false, true);
        let id = viewport(i);
        let sz = egui::vec2(340., 292.);
        p.resize(id, sz);
        p.settle(0.2);
        let at = p.find(id, "완료").unwrap();
        let title = p.app.data.notes[i].title.clone();
        p.app.data.notes[i].body = "자료 정리와 검토 완료".into();
        let mut cam = crate::picture::Camera::new(Vec2::splat(100.));
        cam.size_of(&title, sz);
        let mut frame = |cam: &mut crate::picture::Camera| {
            cam.frame(vec![], |ctx| {
                p.app.theme(ctx);
                p.app.render_note_windows(ctx);
                p.app.finish_completed_stickers(ctx);
            });
        };
        for _ in 0..4 {
            frame(&mut cam);
        }
        for events in crate::picture::Camera::click(at) {
            cam.send(&title, events);
            frame(&mut cam);
        }
        assert!(p.app.data.notes[i].done);
        for k in 0..46 {
            cam.save(&title, &format!("completion-{k:02}"));
            cam.frame(vec![], |ctx| {
                p.app.theme(ctx);
                p.app.render_note_windows(ctx);
                p.app.finish_completed_stickers(ctx);
            });
        }
    }

    #[test]
    #[ignore]
    fn reward_pictures() {
        let (p, _) = sticker(false, true);
        let mut grid = crate::picture::Camera::new(egui::vec2(600., 500.));
        grid.frame(vec![], |ctx| {
            p.app.theme(ctx);
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(Color32::from_rgb(243, 236, 213)))
                .show(ctx, |ui| {
                    for k in 0..BADGES.len() {
                        let at =
                            egui::pos2(50. + 100. * (k % 6) as f32, 50. + 100. * (k / 6) as f32);
                        let e = Reward::new(0., k, false, 1);
                        e.sprite(ui.painter(), Rect::from_center_size(at, Vec2::splat(96.)));
                    }
                });
        });
        grid.save("", "reward-sheet");
        for (k, name) in [(0, "thumb"), (2, "trophy"), (17, "coffee"), (18, "cat")] {
            let mut cam = crate::picture::Camera::new(egui::vec2(340., 292.));
            let effect = Reward::new(0., k, false, 1);
            for _ in 0..3 {
                cam.frame(vec![], |ctx| {
                    p.app.theme(ctx);
                    egui::CentralPanel::default()
                        .frame(
                            egui::Frame::NONE
                                .fill(Color32::from_rgb(255, 245, 195))
                                .inner_margin(16),
                        )
                        .show(ctx, |ui| {
                            ui.strong("오늘의 업무");
                            ui.separator();
                            ui.label("✓   자료 정리");
                            ui.label("✓   보고서 작성");
                        });
                    effect.draw(ctx, 0.56);
                });
            }
            cam.save("", &format!("reward-{name}"));
        }
    }
}
