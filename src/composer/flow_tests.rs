//! `flow` against `epaint`, which lays the whole text out with a section for
//! every character.
use super::flow::{Flow, Look};
use super::*;
use eframe::egui::{epaint::text::Row, text::Fonts, Galley, Rangef};
use std::sync::Arc;

struct Rng(u64);
impl Rng {
    fn next(&mut self, below: usize) -> usize {
        self.0 = (self.0)
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % below.max(1)
    }
    fn of<T: Copy>(&mut self, these: &[T]) -> T {
        these[self.next(these.len())]
    }
}

fn fonts(per_point: f32) -> Fonts {
    Fonts::new(per_point, 8192, crate::program_fonts())
}

fn look(fonts: &Fonts) -> Look {
    let family = FontFamily::Name(SPACER_FONT.into());
    let wide = fonts.glyph_width(&FontId::new(100., family.clone()), '\u{3000}');
    Look {
        spans: vec![],
        font: FontId::proportional(14.),
        bold_font: FontId::new(14., FontFamily::Name("맑은 고딕 Bold".into())),
        color: Color32::from_rgb(20, 30, 40),
        pictures: vec![],
        tables: vec![],
        spacer: Some(family),
        space_ratio: wide.max(1.) / 100.,
    }
}

/// What egui makes of it.
fn reference(fonts: &Fonts, text: &str, look: &Look, width: f32) -> Arc<Galley> {
    let mut job = layout(
        text,
        &look.spans,
        &Format::default(),
        look.font.clone(),
        look.bold_font.clone(),
        look.color,
    );
    inline_pictures(&mut job, &look.pictures, width, look.space_ratio);
    inline_tables(&mut job, &look.tables, width, look.space_ratio);
    if let Some(family) = &look.spacer {
        set_spacer_family(&mut job, family);
    }
    job.wrap.max_width = width;
    fonts.layout_job(job)
}

fn assert_same(flow: &mut Flow, got: &Galley, want: &Galley, what: &str) {
    assert_eq!(got.job.text, want.job.text, "{what}");
    assert_eq!(got.job.wrap, want.job.wrap, "{what}");
    assert_eq!(got.rect, want.rect, "size: {what}");
    assert_eq!(got.pixels_per_point, want.pixels_per_point);
    assert_eq!(got.elided, want.elided);
    assert_eq!(got.rows.len(), want.rows.len(), "rows: {what}");
    let (all, first) = flow.painted(Rangef::EVERYTHING);
    assert_eq!((all.rows.len(), first), (want.rows.len(), 0), "{what}");
    assert_eq!(all.mesh_bounds, want.mesh_bounds, "{what}");
    assert_eq!(all.num_vertices, want.num_vertices, "{what}");
    assert_eq!(all.num_indices, want.num_indices, "{what}");
    let format = |of: &Galley, k: u32| of.job.sections.get(k as usize).map(|s| s.format.clone());
    let style = |of: &Galley, row: &Row| format(of, row.section_index_at_start);
    for (k, (a, b)) in got.rows.iter().zip(&want.rows).enumerate() {
        let what = format!("row {k} of {what}");
        assert_eq!(a.rect, b.rect, "{what}");
        assert_eq!(a.ends_with_newline, b.ends_with_newline, "{what}");
        assert_eq!(a.text(), b.text(), "{what}");
        if !want.job.sections.is_empty() {
            assert_eq!(style(got, a), style(want, b), "{what}");
        }
        for (a, b) in a.glyphs.iter().zip(&b.glyphs) {
            let same = Glyph {
                section_index: b.section_index,
                ..*a
            };
            assert_eq!(same, *b, "{what}");
            let formats = (format(got, a.section_index), format(want, b.section_index));
            assert_eq!(formats.0, formats.1, "{what}");
        }
        assert_eq!(all.rows[k].visuals, b.visuals, "{what}");
        assert_eq!(all.rows[k].rect, b.rect, "{what}");
    }
}
use eframe::egui::epaint::text::Glyph;

fn check(flow: &mut Flow, fonts: &Fonts, text: &str, look: &Look, width: f32) {
    // A picture as wide as a window without end has no place at all.
    let width = if width.is_infinite() && !look.pictures.is_empty() {
        1e5
    } else {
        width
    };
    let got = flow.galley(fonts, text, look, width);
    let want = reference(fonts, text, look, width);
    let what = format!("{width} wide: {text:?} {:?}", look.spans);
    assert_same(flow, &got, &want, &what);
}

const PIECES: [&str; 40] = [
    "한글 메모 ",
    "가나다라마바사아자차카타파하",
    "plain ",
    "supercalifragilisticexpialidocious",
    "https://example.com/a?b=c-d_e ",
    "http://x.kr\n",
    "xhttps://not.a.link ",
    "http",
    "httphttps://a ",
    "https://",
    "\n",
    "\n\n",
    "\r\n",
    "\r",
    "\t",
    " ",
    "    ",
    "\u{A0}",
    "\u{3000}",
    "\u{2009}",
    "\u{200B}",
    "漢字かな交じり文、「括弧」。",
    "カタカナー",
    "word漢",
    "漢word",
    "a-b-c--d",
    "(x);[y],{z}!",
    "☐ 할 일",
    "1. ",
    "  - ",
    "\u{1F642}",
    "\u{1F469}\u{200D}\u{1F4BB}",
    "e\u{301}",
    "\u{FEFF}",
    "\u{E123}",
    "ＷＸＹ",
    "\u{85}",
    "\u{2028}",
    "끝",
    "W",
];

fn some_text(rng: &mut Rng, pieces: usize) -> String {
    let mut text = String::new();
    for _ in 0..rng.next(pieces) {
        text.push_str(rng.of(&PIECES));
        match rng.next(20) {
            0 => text.push(placeholder(1)),
            1 => text.push(placeholder(2)),
            2 => text.push(placeholder(3)),
            _ => {}
        }
    }
    text
}

fn some_spans(rng: &mut Rng, chars: usize) -> Vec<Span> {
    let count = rng.of(&[0, 0, 1, 2, 5, 9]);
    let span = |rng: &mut Rng| {
        // Past the end, empty and reversed ranges are all possible.
        let a = rng.next(chars + 4);
        let b = (a + rng.next(24)).saturating_sub(rng.of(&[0, 0, 0, 5]));
        let bits = rng.next(16);
        Span {
            range: a..b,
            format: Format {
                bold: bits & 1 != 0,
                italic: bits & 2 != 0,
                underline: bits & 4 != 0,
                strike: bits & 8 != 0,
                color: rng.of(&[0, 0, 1, 3, 200]),
                highlight: rng.of(&[0, 0, 1, 2, 99]),
            },
        }
    };
    (0..count).map(|_| span(rng)).collect()
}

fn some_blocks(rng: &mut Rng, look: &mut Look) {
    look.pictures.clear();
    look.tables.clear();
    for key in [placeholder(1), placeholder(2)] {
        if rng.next(4) > 0 {
            look.pictures.push(PictureSize {
                key,
                width: rng.of(&[0.5, 20., 90., 400., 3000.]),
                ratio: rng.of(&[0.01, 0.5, 1.3]),
                fit: rng.next(2) == 0,
            });
        }
    }
    if rng.next(4) > 0 {
        look.tables.push(TableSize {
            key: placeholder(3),
            content: Vec2::new(rng.of(&[30., 180., 900.]), rng.of(&[40., 333.3])),
        });
    }
}

fn some_width(rng: &mut Rng) -> f32 {
    match rng.next(12) {
        0 => rng.of(&[0., 1., 8., f32::INFINITY, 24.49, 1e9]),
        1 => rng.next(3000) as f32,
        _ => 24. + rng.next(4000) as f32 / 10.,
    }
}

fn edit(rng: &mut Rng, text: &mut String) {
    let chars: Vec<char> = text.chars().collect();
    let a = rng.next(chars.len() + 1);
    let b = (a + rng.of(&[0, 0, 0, 1, 1, 3, 40])).min(chars.len());
    let new = match rng.next(4) {
        0 => String::new(),
        1 => some_text(rng, 9),
        _ => rng.of(&["가", " ", "\n", "x", "漢"]).to_owned(),
    };
    *text = chars[..a].iter().collect::<String>() + &new;
    text.extend(&chars[b..]);
}

/// Texts, formats and widths of every kind, changed step by step the way
/// they are while a memo is written and its window is resized.
#[test]
fn rows_and_letters_are_where_egui_puts_them() {
    let rounds = if cfg!(debug_assertions) { 500 } else { 12_000 };
    let made: Vec<_> = [1., 1.25, 1.5, 2.].map(fonts).into_iter().collect();
    let mut rng = Rng(3);
    for round in 0..rounds {
        let fonts = &made[round % made.len()];
        let mut look = look(fonts);
        let pieces = rng.of(&[1, 3, 12, 40]);
        let mut text = some_text(&mut rng, pieces);
        let mut width = some_width(&mut rng);
        some_blocks(&mut rng, &mut look);
        let mut flow = Flow::default();
        for _ in 0..12 {
            match rng.next(12) {
                0..=3 => width = some_width(&mut rng),
                4 | 5 => edit(&mut rng, &mut text),
                6 => look.spans = some_spans(&mut rng, text.chars().count()),
                7 => some_blocks(&mut rng, &mut look),
                8 => look.color = rng.of(&[Color32::BLACK, Color32::WHITE]),
                9 => {
                    let size = rng.of(&[9., 14., 23.7]);
                    (look.font.size, look.bold_font.size) = (size, size);
                }
                // An edit, and the formats that follow it a frame later.
                10 => {
                    edit(&mut rng, &mut text);
                    look.spans = some_spans(&mut rng, text.chars().count());
                }
                _ => width += rng.of(&[-9., -1., -0.3, 0.3, 1., 9.]),
            }
            check(&mut flow, fonts, &text, &look, width);
        }
    }
}
