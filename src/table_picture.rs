//! A table as a picture for the clipboard: drawn as in the memo, with the
//! program's own renderer, but in no window.
use crate::composer::{table_view, Document, Table};
use eframe::egui::{self, Color32, Context, FontDefinitions, Pos2, Rect, Vec2, ViewportId};
use eframe::soft::{self, Canvas, Shown, Textures};

/// Letters are twice as sharp as on an ordinary screen, unless the picture
/// gets too large for that.
const SCALE: f32 = 2.;
const MAX_SIDE: f32 = 8192.;
const MAX_PIXELS: f32 = 32e6;

fn scale_for(size: Vec2) -> Option<f32> {
    let scale = SCALE
        .min(MAX_SIDE / size.max_elem())
        .min((MAX_PIXELS / size.x / size.y).sqrt());
    (scale >= 0.5).then_some(scale)
}

/// The table on white paper, whatever the look of the program.
pub fn draw(
    table: &Table,
    doc: &Document,
    fonts: FontDefinitions,
) -> Result<image::RgbaImage, String> {
    let ctx = Context::default();
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Light);
    ctx.all_styles_mut(|s| s.visuals.override_text_color = Some(Color32::from_gray(44)));
    let mut textures = Textures::default();
    let mut frame = |size: Vec2, scale: f32| {
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            ..Default::default()
        };
        let window = input.viewports.entry(ViewportId::ROOT).or_default();
        window.native_pixels_per_point = Some(scale);
        let mut seen = Vec2::ZERO;
        let out = ctx.run(input, |ctx| {
            let page = egui::CentralPanel::default().frame(egui::Frame::NONE);
            page.show(ctx, |ui| {
                let drawn = ui.scope(|ui| table_view(ui, table, doc));
                seen = drawn.response.rect.size();
            });
        });
        textures.update(&out.textures_delta, out.pixels_per_point);
        textures.free(&out.textures_delta);
        (seen, out)
    };
    // Its size is known once its text is laid out, at the scale it is drawn.
    let mut size = frame(Vec2::splat(100.), 1.).0;
    let too_large = "표가 너무 커요. 표로 복사해 주세요";
    let scale = scale_for(size).ok_or(too_large)?;
    size = frame(size, scale).0;
    let (_, out) = frame(size, scale);
    let [w, h] = [size.x, size.y].map(|side| (side * scale).ceil().max(1.) as usize);
    let mut pixels = vec![0; w * h];
    let mut canvas = Canvas {
        pixels: &mut pixels,
        stride: w,
        width: w as i32,
        height: h as i32,
    };
    let (shapes, white) = (out.shapes, Color32::WHITE);
    let mut shown = Shown::default();
    shown.draw(&ctx, &textures, &mut canvas, shapes, scale, white, true);
    let bytes = (soft::image(&canvas).pixels.iter())
        .flat_map(|c| c.to_array())
        .collect();
    image::RgbaImage::from_raw(w as u32, h as u32, bytes).ok_or_else(|| too_large.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(t: &Table) -> image::RgbaImage {
        draw(t, &Document::default(), crate::program_fonts()).unwrap()
    }

    #[test]
    fn a_picture_shows_the_cells_as_the_memo_does() {
        let mut t = Table::new(2, 3);
        t.col_widths = vec![60., 100., 40.];
        t.row_manual[1] = 50.;
        t.cells[0][0].fill = Some([10, 120, 200]);
        assert!(crate::table_edit::merge_range(&mut t, (0, 0, 0, 1)));
        t.cells[1][2].fill = Some([250, 200, 10]);
        let p = picture(&t);
        assert_eq!(p.dimensions(), (2 * (200 + 3), 2 * (32 + 50 + 2)));
        // The middle of the merged cell: no line, its color all over.
        assert_eq!(p.get_pixel(121, 20).0, [10, 120, 200, 255]);
        assert_eq!(p.get_pixel(360, 120).0, [250, 200, 10, 255]);
        assert_eq!(p.get_pixel(200, 120).0, [255, 255, 255, 255]);
        // Text of its own color and size.
        let red = |t: &Table| {
            let red = |p: &&image::Rgba<u8>| p[0] > 180 && p[1] < 60;
            picture(t).pixels().filter(red).count()
        };
        t.cells[1][1].text = "글".into();
        assert_eq!(red(&t), 0);
        t.cells[1][1].text_color = Some([214, 48, 49]);
        let small = red(&t);
        t.cells[1][1].size = Some(30.);
        assert!(small > 0 && red(&t) > 2 * small);
    }

    #[test]
    fn a_large_table_is_drawn_smaller_and_a_huge_one_refused() {
        let mut t = Table::new(100, 20);
        let p = picture(&t);
        assert!(
            p.width() <= 8192 && p.height() <= 8192,
            "{:?}",
            p.dimensions()
        );
        t.col_widths = vec![2000.; 20];
        assert!(draw(&t, &Document::default(), crate::program_fonts()).is_err());
    }

    /// A table with looks, as a picture and in 모아보기 › 표.
    #[test]
    #[ignore]
    fn table_pictures() {
        let mut t = Table::new(3, 3);
        let texts = "담당|할 일|기한|민수|초안을 정리해서 모두에게 보내기|12/30|합친 칸";
        for (k, text) in texts.split('|').enumerate() {
            t.cells[k / 3][k % 3].text = text.into();
        }
        for c in &mut t.cells[0] {
            c.fill = Some([35, 100, 210]);
            c.format.bold = true;
            c.align = crate::composer::CellAlign::Center;
        }
        t.cells[1][0].format.italic = true;
        t.cells[1][1].format.underline = true;
        t.cells[1][2].format.strike = true;
        t.cells[2][0].size = Some(24.);
        crate::table_edit::merge_range(&mut t, (2, 0, 2, 1));
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/pictures");
        std::fs::create_dir_all(&dir).unwrap();
        picture(&t).save(dir.join("table_picture.png")).unwrap();
        for dark in [false, true] {
            let mut a = crate::App::sample(chrono::Local::now().date_naive());
            a.dark = dark;
            a.page = 6;
            a.extra.utilities_tab = 1;
            a.data.notes[0].document.tabs[0].insert_table(0..0, t.clone());
            let mut cam = crate::picture::Camera::new(egui::vec2(1000., 460.));
            for _ in 0..5 {
                cam.frame(vec![], |ctx| {
                    a.theme(ctx);
                    a.main_ui(ctx);
                });
            }
            cam.save("", if dark { "tables_dark" } else { "tables" });
        }
    }
}
