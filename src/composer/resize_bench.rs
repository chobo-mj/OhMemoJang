//! What a frame of a long memo costs, above all while its window is made
//! narrower and wider. Run by hand:
//! `cargo test --release resize_frame_time -- --ignored --nocapture`
use super::*;
use eframe::soft::{Canvas, Shown, Textures};
use std::time::Instant;

pub(super) const SENTENCE: &str =
    "회의에서 나온 이야기를 정리하면 다음 주까지 초안을 만들고, 팀별 검토를 거쳐 plan B도 준비한다. ";

/// About `kb` KB of text: paragraphs of one sentence, or of a hundred.
fn text(kb: usize, long: bool) -> String {
    let mut out = String::new();
    let mut n = 0;
    while out.len() < kb * 1024 {
        out.push_str(SENTENCE);
        n += 1;
        if !long || n % 100 == 0 {
            out.push('\n');
        }
    }
    out
}

/// The memo of a case: with `rich`, a formatted stretch in every sentence,
/// a table and pictures in between.
fn memo(kb: usize, long: bool, rich: bool) -> (Document, String) {
    let mut doc = Document::default();
    doc.tabs[0].body = text(kb, long);
    if rich {
        let chars = doc.tabs[0].body.chars().count();
        for (n, at) in (0..chars.saturating_sub(20)).step_by(60).enumerate() {
            let format = Format {
                bold: n % 3 == 0,
                underline: n % 3 == 1,
                highlight: (n % 5) as u8,
                color: (n % 7) as u8,
                ..Default::default()
            };
            let range = at..at + 12;
            doc.tabs[0].spans.push(Span { range, format });
        }
        for k in 1..4 {
            let at = chars / 4 * k;
            let px = vec![200; 300 * 200 * 4];
            let picture = Picture::from_rgba(0, "p".into(), px, [300, 200], 1., k == 1);
            doc.tabs[0].insert_picture(at..at, picture);
        }
        let mut table = Table::new(12, 5);
        for (r, row) in table.cells.iter_mut().enumerate() {
            for (c, cell) in row.iter_mut().enumerate() {
                cell.text = format!("{r}행 {c}열");
            }
        }
        doc.tabs[0].insert_table(30..30, table);
    }
    let body = doc.tabs[0].body.clone();
    (doc, body)
}

struct Window {
    ctx: egui::Context,
    textures: Textures,
    shown: Shown,
    time: f64,
}
impl Window {
    /// Runs and draws one frame as the program does: (all, layout) in ms.
    fn frame(
        &mut self,
        doc: &mut Document,
        body: &mut String,
        width: f32,
        events: Vec<egui::Event>,
    ) -> (f64, f64) {
        let size = Vec2::new(width, 560.);
        let ppp = 1.5;
        self.time += 0.016;
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            time: Some(self.time),
            max_texture_side: Some(8192),
            events,
            ..Default::default()
        };
        let window = input.viewports.entry(egui::ViewportId::ROOT).or_default();
        window.native_pixels_per_point = Some(ppp);
        let start = Instant::now();
        let out = self.ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                content(ui, body, doc, "bench");
            });
        });
        let layout = start.elapsed();
        self.textures.update(&out.textures_delta, ppp);
        let (w, h) = ((size.x * ppp) as usize, (size.y * ppp) as usize);
        let mut pixels = vec![0; w * h];
        let mut canvas = Canvas {
            pixels: &mut pixels,
            stride: w,
            width: w as i32,
            height: h as i32,
        };
        let base = Color32::WHITE;
        self.shown.draw(
            &self.ctx,
            &self.textures,
            &mut canvas,
            out.shapes,
            ppp,
            base,
            false,
        );
        self.textures.free(&out.textures_delta);
        let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.;
        (ms(start.elapsed()), ms(layout))
    }
}

fn median(mut of: Vec<(f64, f64)>) -> String {
    let mut pick = |k: fn(&(f64, f64)) -> f64| {
        of.sort_by(|a, b| k(a).total_cmp(&k(b)));
        (k(&of[of.len() / 2]), k(&of[of.len() - 1]))
    };
    let ((all, worst), (layout, _)) = (pick(|x| x.0), pick(|x| x.1));
    format!("{all:6.2} ms (max {worst:6.2}, layout {layout:6.2})")
}

#[test]
#[ignore]
fn resize_frame_time() {
    for (long, rich, name) in [
        (false, false, "short"),
        (true, false, "long"),
        (false, true, "rich short"),
        (true, true, "rich long"),
    ] {
        for kb in [2, 20, 100, 300] {
            let (mut doc, mut body) = memo(kb, long, rich);
            let ctx = egui::Context::default();
            ctx.set_fonts(crate::program_fonts());
            let mut window = Window {
                ctx,
                textures: Textures::default(),
                shown: Shown::default(),
                time: 0.,
            };
            let first = window.frame(&mut doc, &mut body, 360., vec![]).0;
            // The caret where text is typed, near the top.
            doc.requested_selection = Some(20..20);
            for _ in 0..4 {
                window.frame(&mut doc, &mut body, 360., vec![]);
            }
            let mut run = |n: usize, f: &dyn Fn(usize) -> (f32, Vec<egui::Event>)| {
                let frames = (0..n).map(|i| {
                    let (width, events) = f(i);
                    window.frame(&mut doc, &mut body, width, events)
                });
                median(frames.collect())
            };
            let resize = run(24, &|i| (300. + 9. * ((i * 7) % 24) as f32, vec![]));
            run(3, &|_| (360., vec![]));
            let still = run(12, &|_| (360., vec![]));
            let typing = run(12, &|_| (360., vec![egui::Event::Text("가".into())]));
            let wheel = egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0., -120.),
                modifiers: Modifiers::NONE,
            };
            let over = egui::Event::PointerMoved(egui::pos2(150., 200.));
            let scroll = run(40, &|_| (360., vec![over.clone(), wheel.clone()]));
            let all = egui::Event::Key {
                key: Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::CTRL | Modifiers::COMMAND,
            };
            run(2, &|_| (360., vec![all.clone()]));
            let selected = run(12, &|_| (360., vec![]));
            println!("{name} {kb} KB: first {first:.1} ms");
            println!("   new width {resize}");
            println!("   still     {still}");
            println!("   typing    {typing}");
            println!("   scrolling {scroll}");
            println!("   selected  {selected}");
        }
    }
}
