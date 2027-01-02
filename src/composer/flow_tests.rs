//! `flow` against `epaint`, which lays the whole text out with a section for
//! every character.
use super::flow::{self, Flow, Look};
use super::*;
use eframe::egui::{
    epaint::text::{Glyph, Row},
    pos2,
    text::Fonts,
    Event, Galley, Pos2, Rangef, Rect,
};
use eframe::soft::{Canvas, Shown, Textures};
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
    let bold = FontFamily::Name("맑은 고딕 Bold".into());
    let bold = Some(bold).filter(|bold| fonts.families().contains(bold));
    Look {
        zoom: 1.,
        spans: vec![],
        font: FontId::proportional(14.),
        bold_font: FontId::new(14., bold.unwrap_or_default()),
        color: Color32::from_rgb(20, 30, 40),
        pictures: vec![],
        tables: vec![],
        spacer: Some(family),
        space_ratio: wide.max(1.) / 100.,
    }
}

thread_local! {
    /// The editor uses egui's own layout, to be compared with.
    pub(super) static BY_EGUI: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// What egui makes of it.
pub(super) fn reference(fonts: &Fonts, text: &str, look: &Look, width: f32) -> Arc<Galley> {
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

#[test]
fn repeated_emoji_keep_their_neighbours_after_editing_a_long_memo() {
    let fonts = fonts(1.25);
    fonts.set_emoji_scale(100);
    let look = look(&fonts);
    let mut flow = Flow::default();
    let paragraph = "메모 👩🏽‍💻👍🏽👍🏻👩🏼‍💻🇰🇷 1️⃣ ❤️\n";
    let mut text = paragraph.repeat(500);
    for width in [200., 85., 510.] {
        let galley = flow.galley(&fonts, &text, &look, width);
        assert_eq!(galley.text(), text);
        assert!(galley
            .rows
            .iter()
            .all(|r| r.glyphs.first().is_none_or(|g| g.emoji_len != u8::MAX)));
        let (visible, _) = flow.painted(Rangef::new(2000., 2500.));
        assert!(visible.rows.len() < 100);
        assert!(visible.rows.iter().any(|r| r.text().contains("👩🏽‍💻")));
        drop(galley);
        text.insert_str(paragraph.len() * 250, "👨‍👩‍👦");
    }
}

#[test]
fn emoji_occupy_one_cell_through_styles_resize_and_setting_changes() {
    let family = "👨‍👩‍👧‍👦";
    let text = format!("앞{family}👍🏿👍🏻👩🏽‍💻❤️1️⃣\n{family}끝");
    for ppp in [1., 1.25, 1.5, 2.] {
        let fonts = fonts(ppp);
        let mut look = look(&fonts);
        let mut flow = Flow::default();
        look.spans.push(Span {
            range: 1..4,
            format: Format {
                size_pt: 18,
                highlight: 1,
                ..Default::default()
            },
        });
        for percent in [100, 150, 80, 0, 100] {
            fonts.set_emoji_scale(percent);
            for width in [500., 63., 8., 120., 25.] {
                check(&mut flow, &fonts, &text, &look, width);
                let galley = flow.galley(&fonts, &text, &look, width);
                assert_eq!(galley.text(), text);
                if percent > 0 {
                    assert_eq!(
                        galley
                            .rows
                            .iter()
                            .filter(|r| r.text().contains(family))
                            .count(),
                        2
                    );
                    for r in &galley.rows {
                        assert!(r.glyphs.first().is_none_or(|g| g.emoji_len != u8::MAX));
                    }
                }
            }
        }
    }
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
                size_pt: 0,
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
fn inline_point_sizes_survive_zoom_and_reflow() {
    let fonts = fonts(1.);
    let mut look = look(&fonts);
    look.spans.push(Span {
        range: 1..3,
        format: Format {
            size_pt: 18,
            ..Default::default()
        },
    });
    let mut flow = Flow::default();
    for z in [1., 2., 0.75] {
        look.zoom = z;
        look.font.size = 14. * z;
        let g = flow.galley(&fonts, "가나다라", &look, 200.);
        assert_eq!(g.job.sections[0].format.font_id.size, 14. * z);
        assert_eq!(g.job.sections[1].format.font_id.size, 24. * z);
    }
}

#[test]
fn rows_and_letters_are_where_egui_puts_them() {
    let rounds = if cfg!(debug_assertions) { 500 } else { 12_000 };
    let made: Vec<_> = [1., 1.25, 1.5, 2.].map(fonts).into_iter().collect();
    let mut rng = Rng(3);
    for round in 0..rounds {
        let mut fonts = &made[round % made.len()];
        let mut look = look(fonts);
        let pieces = rng.of(&[1, 3, 12, 40]);
        let mut text = some_text(&mut rng, pieces);
        let mut width = some_width(&mut rng);
        some_blocks(&mut rng, &mut look);
        let mut flow = Flow::default();
        for _ in 0..12 {
            match rng.next(13) {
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
                // The window went to a monitor of another scale.
                11 => fonts = &made[rng.next(made.len())],
                _ => width += rng.of(&[-9., -1., -0.3, 0.3, 1., 9.]),
            }
            check(&mut flow, fonts, &text, &look, width);
        }
    }
}

#[test]
fn unusual_texts_are_laid_out_as_egui_does() {
    let fonts = fonts(1.5);
    let look = look(&fonts);
    let mut flow = Flow::default();
    let huge = "긴 문단 하나 long paragraph ".repeat(400);
    let windows = "첫 줄\r\n둘째 줄\r\n\r\n".repeat(20);
    let empty = "\n".repeat(10_000);
    let word = "가".repeat(3000);
    for text in ["", "\n", " ", &huge, "", &windows, &empty, &word, "\n끝"] {
        for width in [300., 301., 120., 0., -5., 1e30, f32::NAN, 300.] {
            let got = flow.galley(&fonts, text, &look, width);
            let want = reference(&fonts, text, &look, width);
            // A width that is no number is not even equal to itself.
            if !width.is_nan() {
                assert_same(&mut flow, &got, &want, &format!("{width} wide"));
            }
        }
    }
}

/// The same when a new picture of all letters is started: the old places in
/// it are gone, whatever else is unchanged.
#[test]
fn new_fonts_give_a_new_layout() {
    let first = fonts(1.);
    let look = look(&first);
    let mut flow = Flow::default();
    let text = "가나다 abc";
    check(&mut flow, &first, text, &look, 200.);
    let second = fonts(1.);
    // Other letters come first there, and take the places.
    second.layout_job(LayoutJob::simple(
        "zyx 하파타".into(),
        look.font.clone(),
        look.color,
        200.,
    ));
    drop(first);
    check(&mut flow, &second, text, &look, 200.);
}

#[test]
fn a_layout_is_kept_while_nothing_changes() {
    let fonts = fonts(1.);
    let look = look(&fonts);
    let mut flow = Flow::default();
    let text = "한 줄\n".repeat(500);
    let first = flow.galley(&fonts, &text, &look, 200.);
    let again = flow.galley(&fonts, &text, &look, 200.);
    assert!(Arc::ptr_eq(&first, &again));
    // Only what can be seen is painted, and the same picture as before.
    let (rows, from) = flow.painted(Rangef::new(1000., 1200.));
    assert!(
        from > 10 && rows.rows.len() < 30,
        "{from} {}",
        rows.rows.len()
    );
    assert!(rows.rows[0].min_y() < 1000. && rows.rows.last().unwrap().max_y() > 1200.);
    let (same, _) = flow.painted(Rangef::new(1000., 1200.));
    assert!(Arc::ptr_eq(&rows, &same));
}

#[test]
fn the_characters_in_view_are_known() {
    let fonts = fonts(1.);
    let mut look = look(&fonts);
    let mut rng = Rng(5);
    for _ in 0..40 {
        some_blocks(&mut rng, &mut look);
        let text = some_text(&mut rng, 60);
        let galley = Flow::default().galley(&fonts, &text, &look, 150.);
        let top = rng.next(300) as f32 - 20.5;
        let y = Rangef::new(top, top + rng.next(200) as f32);
        let seen = flow::chars_between(&galley, y);
        let boxes = flow::checks(&galley, y);
        for (index, c) in text.chars().enumerate() {
            let at = galley.pos_from_ccursor(CCursor {
                index,
                prefer_next_row: true,
            });
            let inside = at.min.y <= y.max && at.max.y >= y.min;
            assert_eq!(seen.contains(&index), inside, "{index} {y:?} {text:?}");
            let shown = boxes.contains(&(index, c));
            assert_eq!(shown, inside && c == '☐', "{index} {y:?} {text:?}");
        }
    }
}

#[test]
fn a_memo_not_drawn_for_a_while_gives_its_layout_back() {
    let ctx = egui::Context::default();
    let at = |time| egui::RawInput {
        time: Some(time),
        ..Default::default()
    };
    let (open, closed) = (Id::new("open"), Id::new("closed"));
    let mut kept = vec![];
    let _ = ctx.run(at(0.), |ctx| {
        kept = vec![
            Arc::downgrade(&flow::of(ctx, open)),
            Arc::downgrade(&flow::of(ctx, closed)),
        ];
    });
    let _ = ctx.run(at(50.), |ctx| {
        flow::of(ctx, open);
        flow::release(ctx);
    });
    assert!(kept.iter().all(|flow| flow.upgrade().is_some()));
    let _ = ctx.run(at(70.), flow::release);
    assert!(kept[0].upgrade().is_some() && kept[1].upgrade().is_none());
}

/// An editor in a window that is never shown.
struct Editor {
    ctx: egui::Context,
    textures: Textures,
    shown: Shown,
    pixels: Vec<u32>,
    size: Vec2,
    by_egui: bool,
    doc: Document,
    body: String,
}

impl Editor {
    fn new(doc: Document, by_egui: bool) -> Self {
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::program_fonts());
        Self {
            ctx,
            textures: Textures::default(),
            shown: Shown::default(),
            pixels: vec![],
            size: Vec2::ZERO,
            by_egui,
            body: doc.tabs[0].body.clone(),
            doc,
        }
    }
    fn frame(&mut self, time: f64, size: Vec2, ppp: f32, dark: bool, events: Vec<Event>) {
        BY_EGUI.set(self.by_egui);
        let modifiers = events.iter().rev().find_map(|e| match e {
            Event::Key { modifiers, .. } | Event::PointerButton { modifiers, .. } => {
                Some(*modifiers)
            }
            _ => None,
        });
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            time: Some(time),
            modifiers: modifiers.unwrap_or_default(),
            events,
            ..Default::default()
        };
        let window = input.viewports.entry(egui::ViewportId::ROOT).or_default();
        window.native_pixels_per_point = Some(ppp);
        self.ctx.set_theme(if dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        });
        let out = self.ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                content(ui, &mut self.body, &mut self.doc, "editor");
            });
        });
        self.textures.update(&out.textures_delta, ppp);
        let (w, h) = ((size.x * ppp) as usize, (size.y * ppp) as usize);
        let fresh = self.size != size * ppp;
        if fresh {
            self.pixels = vec![0; w * h];
            self.size = size * ppp;
        }
        let mut canvas = Canvas {
            pixels: &mut self.pixels,
            stride: w,
            width: w as i32,
            height: h as i32,
        };
        self.shown.draw(
            &self.ctx,
            &self.textures,
            &mut canvas,
            out.shapes,
            ppp,
            Color32::WHITE,
            fresh,
        );
        self.textures.free(&out.textures_delta);
        BY_EGUI.set(false);
    }
}

fn some_events(rng: &mut Rng, size: Vec2, mouse: &mut Pos2) -> Vec<Vec<Event>> {
    let key = |key, modifiers| Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    };
    let button = |pos, pressed, modifiers| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers,
    };
    let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
    let place = |rng: &mut Rng| {
        pos2(
            rng.next(size.x as usize) as f32,
            rng.next(size.y as usize) as f32,
        )
    };
    let some = rng.of(&[Modifiers::NONE, Modifiers::NONE, Modifiers::SHIFT]);
    match rng.next(16) {
        0 | 1 => {
            // One to three clicks, or a stretch selected with the mouse.
            *mouse = place(rng);
            let mut out = vec![vec![Event::PointerMoved(*mouse)]];
            for _ in 0..1 + rng.next(3) {
                out.push(vec![button(*mouse, true, some)]);
                if rng.next(4) == 0 {
                    *mouse = place(rng);
                    out.push(vec![Event::PointerMoved(*mouse)]);
                }
                out.push(vec![button(*mouse, false, some)]);
            }
            out
        }
        2 | 3 => {
            let arrows = [
                Key::ArrowUp,
                Key::ArrowDown,
                Key::ArrowLeft,
                Key::ArrowRight,
            ];
            let arrow = rng.of(&arrows);
            vec![vec![key(arrow, some)]; 1 + rng.next(4)]
        }
        4 => {
            let of = rng.of(&[Key::Home, Key::End]);
            vec![vec![key(of, rng.of(&[some, ctrl | some]))]]
        }
        5 | 6 => {
            let text = rng.of(&["가", "x", " ", "긴 word ", "漢", "http://a.b "]);
            vec![vec![Event::Text(text.into())]]
        }
        7 => vec![vec![key(Key::Enter, Modifiers::NONE)]],
        8 => vec![vec![key(
            rng.of(&[Key::Backspace, Key::Delete]),
            Modifiers::NONE,
        )]],
        9 => {
            let ime = |e| vec![Event::Ime(e)];
            vec![
                ime(egui::ImeEvent::Enabled),
                ime(egui::ImeEvent::Preedit("하".into())),
                ime(egui::ImeEvent::Preedit("한".into())),
                ime(egui::ImeEvent::Commit("한".into())),
            ]
        }
        10 => vec![vec![key(rng.of(&[Key::Z, Key::Y]), ctrl)]],
        11 => vec![vec![key(rng.of(&[Key::B, Key::I, Key::U]), ctrl)]],
        12 => vec![vec![key(Key::A, ctrl)]],
        13 => vec![vec![Event::Cut], vec![Event::Paste("붙인\r\n글\n".into())]],
        _ => {
            let delta = Vec2::new(0., rng.of(&[-300., -40., 40., 300.]));
            let wheel = Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta,
                modifiers: Modifiers::NONE,
            };
            vec![vec![wheel], vec![], vec![]]
        }
    }
}

/// Everything done to a memo, at all widths, with this layout and with that
/// of egui: the same pixels, the same text, formats and selection.
#[test]
fn a_memo_looks_and_behaves_as_with_the_layout_of_egui() {
    let (runs, steps) = if cfg!(debug_assertions) {
        (3, 60)
    } else {
        (40, 200)
    };
    for run in 0..runs {
        let mut rng = Rng(100 + run);
        let mut doc = Document::default();
        for _ in 0..12 {
            let mut more = some_text(&mut rng, 12);
            more.retain(|c| picture_id(c).is_none());
            doc.tabs[0].body.push_str(&more);
            doc.tabs[0].body.push('\n');
        }
        let chars = doc.tabs[0].body.chars().count();
        doc.tabs[0].spans = some_spans(&mut rng, chars);
        if run % 3 > 0 {
            let px = vec![120; 60 * 40 * 4];
            let picture = Picture::from_rgba(0, "p".into(), px, [60, 40], 1., run % 2 == 0);
            doc.tabs[0].insert_picture(chars / 2..chars / 2, picture);
            doc.tabs[0].insert_table(9..9, Table::new(2, 3));
        }
        let mut editors = [Editor::new(doc.clone(), false), Editor::new(doc, true)];
        let (mut size, mut ppp, mut dark) = (Vec2::new(260., 240.), 1.5, false);
        let (mut time, mut mouse) = (0., pos2(50., 50.));
        for step in 0..steps {
            let mut zoom = None;
            match rng.next(16) {
                0..=5 => size.x = 120. + rng.next(300) as f32,
                6 => size.y = 100. + rng.next(200) as f32,
                7 => ppp = rng.of(&[1., 1.25, 1.5, 2.]),
                8 => dark = !dark,
                9 => zoom = Some(rng.of(&[0.5, 1., 1.3])),
                _ => {}
            }
            let events = some_events(&mut rng, size, &mut mouse);
            for events in events.into_iter().chain([vec![]]) {
                time += rng.of(&[0.02, 0.05, 0.4]);
                let what = format!("run {run}, step {step}, {size}, {events:?}");
                for editor in &mut editors {
                    editor.doc.zoom = zoom.unwrap_or(editor.doc.zoom);
                    // As with the find bar open.
                    let body = &editor.doc.tabs[0].body;
                    let found = &mut editor.doc.found;
                    found.ranges = crate::catalog::find_ranges(body, "가");
                    found.follow = step % 9 == 0;
                    editor.frame(time, size, ppp, dark, events.clone());
                }
                let [a, b] = &editors;
                assert_eq!(a.body, b.body, "{what}");
                assert_eq!(a.doc.tabs[0].spans, b.doc.tabs[0].spans, "{what}");
                assert_eq!(a.doc.selection, b.doc.selection, "{what}");
                let differ = (a.pixels.iter().zip(&b.pixels)).position(|(a, b)| a != b);
                let at = differ.map(|k| (k % a.size.x as usize, k / a.size.x as usize));
                assert_eq!(at, None, "{what}");
            }
        }
    }
}

/// `cargo test --offline a_long_memo_at_two_widths -- --ignored`: to look at.
#[test]
#[ignore]
fn a_long_memo_at_two_widths() {
    let mut doc = Document::default();
    let line = "회의에서 나온 이야기를 정리하면 다음 주까지 plan B도 준비한다. ";
    let link = "https://example.com/plan 참고, ☐ 초안 만들기 ☑ 자료 모으기\n";
    doc.tabs[0].body = [&line.repeat(3), "\n", link, "\n"].concat().repeat(60);
    let chars = doc.tabs[0].body.chars().count();
    for (n, at) in (0..chars - 20).step_by(31).enumerate() {
        let format = Format {
            size_pt: 0,
            bold: n % 3 == 0,
            italic: n % 4 == 1,
            underline: n % 3 == 1,
            strike: n % 5 == 2,
            highlight: (n % 5) as u8,
            color: (n % 7) as u8,
        };
        doc.tabs[0].spans.push(Span {
            range: at..at + 9,
            format,
        });
    }
    let picture = Picture::from_rgba(0, "p".into(), vec![170; 90 * 50 * 4], [90, 50], 1., false);
    doc.tabs[0].insert_picture(60..60, picture);
    let mut body = doc.tabs[0].body.clone();
    for width in [420., 260.] {
        let mut cam = crate::picture::Camera::new(Vec2::new(width, 460.));
        if let Block::Picture(p) = &mut doc.tabs[0].blocks[0] {
            // It was given to the window before.
            p.texture = None;
        }
        for selected in [None, None, Some(30..240), None] {
            doc.requested_selection = selected.or(doc.requested_selection.take());
            cam.frame(vec![], |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    content(ui, &mut body, &mut doc, "picture");
                });
            });
        }
        cam.save("", &format!("flow_{width}"));
    }
}

/// Bytes a letter takes while its memo is shown: with this layout, and with
/// that of egui (a section for each, and a mesh for all of them).
#[test]
fn a_layout_takes_less_room_than_that_of_egui() {
    let fonts = fonts(1.5);
    let look = look(&fonts);
    let text = resize_bench::SENTENCE.repeat(1000);
    let letters = text.chars().count();
    let mut flow = Flow::default();
    for width in [300., 900., 200., 900., 200., 400.] {
        flow.galley(&fonts, &text, &look, width);
    }
    let ours = flow.bytes() / letters;
    let egui = reference(&fonts, &text, &look, 400.);
    let rows = egui.rows.iter().map(|r| {
        r.glyphs.capacity() * size_of::<Glyph>()
            + r.visuals.mesh.vertices.capacity() * size_of::<egui::epaint::Vertex>()
            + r.visuals.mesh.indices.capacity() * size_of::<u32>()
    });
    let sections = egui.job.sections.capacity() * size_of::<egui::text::LayoutSection>();
    let theirs = (rows.sum::<usize>() + sections) / letters;
    println!("{ours} instead of {theirs} bytes a letter");
    assert!(ours * 2 < theirs, "{ours} {theirs}");
}

#[test]
fn formats_move_with_the_text_in_the_frame_it_is_typed() {
    let mut doc = Document::default();
    doc.tabs[0].body = "보통 굵게 보통".into();
    let format = Format {
        highlight: 1,
        ..Default::default()
    };
    doc.tabs[0].spans = vec![Span {
        range: 3..5,
        format,
    }];
    doc.requested_selection = Some(0..0);
    let mut editor = Editor::new(doc, false);
    let mut frame = |events| {
        editor.frame(1., Vec2::new(300., 100.), 1., false, events);
        editor.pixels.clone()
    };
    frame(vec![]);
    frame(vec![]);
    let typed = frame(vec![Event::Text("가".into())]);
    assert!(typed == frame(vec![]), "another picture a frame later");
}

#[test]
fn a_check_box_that_begins_a_wrapped_row_is_clicked_where_it_is() {
    let mut doc = Document::default();
    doc.tabs[0].body = "가나다라마바사아 ☐ 할 일".into();
    let mut editor = Editor::new(doc, false);
    let size = Vec2::new(150., 200.);
    editor.frame(0., size, 1., false, vec![]);
    let ticked = (10..90).step_by(4).any(|y| {
        for events in crate::picture::Camera::click(pos2(20., y as f32)) {
            editor.frame(y as f64, size, 1., false, events);
        }
        editor.body.contains('☑')
    });
    assert!(ticked);
}

/// Letters stand on the bottom of a row that a picture makes high.
#[test]
fn a_check_box_beside_a_picture_is_clicked_where_it_is() {
    let mut doc = Document::default();
    doc.tabs[0].body = "☐ ".into();
    let px = vec![9; 40 * 120 * 4];
    let picture = Picture::from_rgba(0, "p".into(), px, [40, 120], 1., false);
    doc.tabs[0].insert_picture(2..2, picture);
    let mut editor = Editor::new(doc, false);
    let size = Vec2::new(200., 200.);
    editor.frame(0., size, 1., false, vec![]);
    let mut ticked = vec![];
    for y in (4..180).step_by(4) {
        let before = editor.body.clone();
        for events in crate::picture::Camera::click(pos2(18., y as f32)) {
            editor.frame(y as f64, size, 1., false, events);
        }
        if editor.body != before {
            ticked.push(y);
        }
    }
    let bottom = 8 + 2 + 124;
    let on_the_box = |y: &i32| (bottom - 20..=bottom).contains(y);
    assert!(
        ticked.len() > 2 && ticked.iter().all(on_the_box),
        "{ticked:?}"
    );
}
