//! A sticker made of something the clipboard history kept: a table stays a
//! table, a picture a picture, everything else is text.
use crate::clipboard_history::Copied;
use crate::composer::{Document, Picture, Table};
use crate::table_edit::{Piece, MAX_COLS, MAX_ROWS};
use crate::*;

/// Content is given at most this much room (points).
const ROOM: Vec2 = Vec2::new(600., 520.);
/// What a sticker has around its content: the title, the tools, margins.
const AROUND: Vec2 = Vec2::new(36., 120.);

/// The text and tables of a copy, as pasting it into a memo gives them.
fn pieces(copy: &Copied) -> Vec<Piece> {
    let text = copy.text.clone().unwrap_or_default().replace("\r\n", "\n");
    // One that is full may have had more: rather its text than a part of it.
    let full = |p: &Piece| match p {
        Piece::Table(t) => t.cells.len() >= MAX_ROWS || t.cells[0].len() >= MAX_COLS,
        Piece::Text(_) => false,
    };
    let more = || {
        let rows = table_edit::parse_tsv(text.trim_end_matches('\n'));
        rows.len() > MAX_ROWS || rows.iter().any(|r| r.len() > MAX_COLS)
    };
    match with_tables(copy, &text) {
        Some(pieces) if !(pieces.iter().any(full) && more()) => pieces,
        _ => vec![Piece::Text(text)],
    }
}

fn with_tables(copy: &Copied, text: &str) -> Option<Vec<Piece>> {
    if copy.kind == "table" {
        let html = copy.html.as_deref();
        if let Some(pieces) = html.and_then(table_edit::pieces_from_html) {
            return Some(pieces);
        }
        let more = |t: &Table| t.cells.len() * t.cells[0].len() > 1;
        let table = html.and_then(Table::from_html).filter(more);
        let table = table.or_else(|| text.contains('\t').then(|| Table::from_tsv(text)));
        if let Some(table) = table {
            return Some(vec![Piece::Table(table)]);
        }
    }
    None
}

/// Puts a copy into an empty document. Returns the room it would like.
fn fill(doc: &mut Document, copy: Copied, scale: f32) -> Vec2 {
    let (part, fit) = (doc.image_scale, doc.image_fit);
    let tab = &mut doc.tabs[0];
    if let Some((size, pixels)) = copy.picture {
        let natural = Vec2::new(size[0] as f32, size[1] as f32) / scale.max(0.5);
        let picture = Picture::from_rgba(0, "복사한 이미지".into(), pixels, size, part, fit);
        tab.insert_picture(0..0, picture);
        tab.body.push('\n');
        let k = (ROOM / natural.max(Vec2::splat(1.))).min_elem().min(1.);
        return natural * k;
    }
    let mut room = Vec2::ZERO;
    let mut after_table = false;
    for piece in pieces(&copy) {
        match piece {
            Piece::Text(text) => {
                // The letters that stand for pictures and tables come only
                // from those put in here.
                tab.body.push_str(&composer::strip_pictures(&text));
                after_table = false;
            }
            Piece::Table(table) => {
                if after_table {
                    tab.body.push('\n');
                }
                let gaps = 4. * table.col_widths.len() as f32;
                room.x = room.x.max(table.col_widths.iter().sum::<f32>() + gaps);
                room.y += table.row_height * table.cells.len() as f32;
                let end = tab.body.chars().count();
                tab.insert_table(end..end, table);
                after_table = true;
            }
        }
    }
    if after_table {
        tab.body.push('\n');
    }
    room.min(ROOM)
}

/// The size of a sticker with that room for its content, whole on a monitor
/// that leaves windows `work` points: with its tools and its corner.
fn around(room: Vec2, work: Vec2) -> Vec2 {
    (room + AROUND).min(work - Vec2::splat(28.))
}

impl App {
    /// The items chosen with "스티커로 띄우기" have been read.
    pub(crate) fn stickers_from_copies(&mut self) {
        for copy in self.clipboard.take_copied() {
            self.sticker_from_copy(copy);
        }
    }
    fn sticker_from_copy(&mut self, copy: Copied) -> usize {
        let i = self.new_sticker();
        // A text gets its first line for a title, as every sticker does; the
        // other kinds have none.
        let title = match copy.kind.as_str() {
            "table" | "image" => shorten(copy.summary.trim_matches([' ', '|']), 40),
            _ => String::new(),
        };
        let n = &mut self.data.notes[i];
        let screen = studio::edge::screens().into_iter().next();
        let scale = screen.as_ref().map_or(1., |s| s.scale);
        let room = fill(&mut n.document, copy, scale);
        n.body = n.document.tabs[0].body.clone();
        n.has_image = n.document.has_images();
        n.title = title;
        let end = n.body.chars().count();
        n.document.requested_selection = Some(end..end);
        if let Some(w) = self.studio.windows.get_mut(&i) {
            let work = screen.map_or(Vec2::INFINITY, |s| s.work.size() / s.scale);
            w.sticker_size = w.sticker_size.max(around(room, work));
        }
        i
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::composer::Block;
    fn app() -> App {
        App::sample(NaiveDate::from_ymd_opt(2026, 12, 27).unwrap())
    }
    fn copied(kind: &str, summary: &str, text: &str) -> Copied {
        Copied {
            kind: kind.into(),
            summary: summary.into(),
            text: Some(text.into()),
            html: None,
            picture: None,
        }
    }

    #[test]
    fn a_text_becomes_the_text_of_a_new_sticker() {
        let mut a = app();
        let before = a.data.notes.len();
        let i = a.sticker_from_copy(copied("text", "첫 줄", "첫 줄\r\n둘째\t줄"));
        assert_eq!(i, before);
        let n = &a.data.notes[i];
        assert_eq!(n.body, "첫 줄\n둘째\t줄");
        assert_eq!(n.document.tabs[0].body, n.body);
        assert!(
            n.document.tabs[0].blocks.is_empty(),
            "a tab alone is no table"
        );
        assert_eq!(n.document.requested_selection, Some(8..8));
        assert!(a.studio.windows[&i].open);
        assert!(!a.is_blank(i));
        a.name_by_first_line(i);
        assert_eq!(a.data.notes[i].title, "첫 줄");
    }

    #[test]
    fn a_table_keeps_its_cells_and_the_text_around_it() {
        let mut a = app();
        let mut copy = copied("table", "이름 | 값", "이름\t값\r\n가\t1");
        let i = a.sticker_from_copy(copy);
        let n = &a.data.notes[i];
        let [Block::Table(t)] = &n.document.tabs[0].blocks[..] else {
            panic!("one table");
        };
        assert_eq!(t.cells[1][0].text, "가");
        assert!(t.positioned);
        assert_eq!(n.title, "이름 | 값");
        assert_eq!(n.body.chars().count(), 2, "its place, and a line after it");

        copy = copied("table", " | ", "앞 이름 값 뒤");
        copy.html =
            Some("<p>앞</p><table><tr><td>이름</td><td>값</td></tr></table><p>뒤</p>".to_owned());
        let i = a.sticker_from_copy(copy);
        let n = &a.data.notes[i];
        assert_eq!(n.document.tabs[0].blocks.len(), 1);
        let text = composer::strip_pictures(&n.body);
        assert!(text.contains('앞') && text.contains('뒤'), "{text:?}");
        assert!(n.title.is_empty(), "an empty first row names nothing");

        // Symbol fonts use the letters that stand for blocks in a memo.
        let stray = composer::placeholder(0);
        copy = copied("table", "", "");
        copy.html = Some(format!(
            "<p>{stray} 앞</p><table><tr><td>이름</td><td>값</td></tr></table>"
        ));
        let i = a.sticker_from_copy(copy);
        let marks = a.data.notes[i].body.matches(stray).count();
        assert_eq!(marks, 1, "the table shows once, in its own place");
    }

    #[test]
    fn a_picture_gets_a_sticker_it_fits_in() {
        let mut a = app();
        let mut big = copied("image", "이미지 1600×400", "");
        big.picture = Some(([1600, 400], vec![200; 1600 * 400 * 4]));
        let i = a.sticker_from_copy(big);
        let n = &a.data.notes[i];
        assert!(n.has_image && n.document.has_images());
        assert_eq!(n.title, "이미지 1600×400");
        let size = a.studio.windows[&i].sticker_size;
        assert!(size.x > 500. && size.x < 700., "{size}");
        assert!(size.y <= ROOM.y + AROUND.y, "{size}");
        // One that could not be read leaves its text.
        let i = a.sticker_from_copy(copied("image", "이미지", "https://a.b/c.png"));
        assert_eq!(a.data.notes[i].body, "https://a.b/c.png");
    }

    #[test]
    fn its_sticker_is_whole_on_a_small_screen() {
        // 1366 x 768 with letters at 125%.
        let size = around(ROOM, Vec2::new(1092., 566.));
        assert_eq!(size, Vec2::new(ROOM.x + AROUND.x, 538.));
        assert_eq!(around(ROOM, Vec2::INFINITY), ROOM + AROUND);
    }

    /// A table of a memo has 100 rows and 20 columns at most.
    #[test]
    fn nothing_of_a_large_sheet_is_left_out() {
        let sheet = |rows: usize, cols: usize| {
            let cell = |r: usize, c: usize| format!("r{r}c{c}");
            let row = |r| (0..cols).map(|c| cell(r, c)).collect::<Vec<_>>();
            let text: String = (0..rows).map(|r| row(r).join("\t") + "\r\n").collect();
            let html: String = (0..rows)
                .map(|r| format!("<tr><td>{}</td></tr>", row(r).join("</td><td>")))
                .collect();
            (text, format!("<table>{html}</table>"))
        };
        for (rows, cols, table) in [
            (100, 20, true),
            (101, 3, false),
            (3, 21, false),
            (150, 1, false),
        ] {
            for with_html in [true, false] {
                let (text, html) = sheet(rows, cols);
                let mut copy = copied("table", "", &text);
                copy.html = with_html.then_some(html);
                let mut a = app();
                let i = a.sticker_from_copy(copy);
                let tab = &a.data.notes[i].document.tabs[0];
                let last = format!("r{}c{}", rows - 1, cols - 1);
                assert_eq!(tab.blocks.len(), usize::from(table), "{rows} x {cols}");
                if table {
                    let Block::Table(t) = &tab.blocks[0] else {
                        panic!("a table");
                    };
                    assert_eq!(t.cells[rows - 1][cols - 1].text, last);
                } else {
                    assert!(tab.body.contains(&last), "{rows} x {cols}");
                }
            }
        }
    }

    /// Pictures of stickers made from a text, a table and a picture.
    #[test]
    #[ignore]
    fn clipboard_sticker_pictures() {
        use crate::picture::Camera;
        let mut a = app();
        let excel = "<table><tr style='background:#d9ead3'><td>부서</td><td>담당</td>\
                     <td>일정</td></tr><tr><td>기획</td><td>김민지</td><td>12월 30일</td></tr>\
                     <tr><td>개발</td><td>이준호</td><td>1월 4일</td></tr></table>";
        let mut table = copied("table", "부서 | 담당 | 일정", "");
        table.html = Some(excel.into());
        let mut photo = copied("image", "이미지 900×600", "");
        let pixel = |k: usize| [(k % 900 / 4) as u8, (k / 900 / 3) as u8, 160, 255];
        let pixels = (0..900 * 600).flat_map(pixel).collect();
        photo.picture = Some(([900, 600], pixels));
        let text = "회의에서 정한 것\n1. 다음 주까지 초안\n2. 자료는 공유 폴더에";
        let ids = [table, photo, copied("text", "회의", text)].map(|c| a.sticker_from_copy(c));
        let mut cam = Camera::new(Vec2::new(400., 300.));
        for _ in 0..8 {
            cam.frame(vec![], |ctx| a.detached_note(ctx));
        }
        for (k, i) in ids.into_iter().enumerate() {
            let title = a.data.notes[i].title.clone();
            cam.save(&title, &format!("clip_sticker_{k}"));
        }
    }
}
