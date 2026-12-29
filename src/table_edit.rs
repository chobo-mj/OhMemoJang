//! Pure table editing and Excel-format clipboard text. Nothing here touches
//! egui or the clipboard, so every rule is unit-tested.
//!
//! A merged region is one *logical cell*: the owner (top-left) cell carries
//! `row_span`/`col_span`, the grid positions it covers are `covered` cells.
//! Row/column edits go through the logical cells so a merge grows, shrinks or
//! moves instead of being cleared.
use crate::composer::{Cell, CellAlign, Format, Table, FONT_SIZES};
use eframe::egui::Color32;
use std::collections::HashMap;

pub const MAX_ROWS: usize = 100;
pub const MAX_COLS: usize = 20;

/// Inclusive rectangle: (row0, col0, row1, col1).
pub type Rng = (usize, usize, usize, usize);

pub fn normalize(a: (usize, usize), b: (usize, usize)) -> Rng {
    (a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1))
}

pub fn rows(t: &Table) -> usize {
    t.cells.len()
}
pub fn cols(t: &Table) -> usize {
    t.cells.first().map_or(0, Vec::len)
}

/// The cell that owns grid position (r, c): itself, or the merge covering it.
pub fn owner_of(t: &Table, r: usize, c: usize) -> (usize, usize) {
    if !t.cells[r][c].covered {
        return (r, c);
    }
    for rr in (0..=r).rev() {
        for cc in (0..=c).rev() {
            let cell = &t.cells[rr][cc];
            if !cell.covered && rr + cell.row_span > r && cc + cell.col_span > c {
                return (rr, cc);
            }
        }
    }
    (r, c)
}

/// The grid area of the logical cell at (r, c), clipped to the table.
pub fn span_rect(t: &Table, r: usize, c: usize) -> Rng {
    let (or, oc) = owner_of(t, r, c);
    let cell = &t.cells[or][oc];
    (
        or,
        oc,
        (or + cell.row_span.max(1) - 1).min(rows(t) - 1),
        (oc + cell.col_span.max(1) - 1).min(cols(t) - 1),
    )
}

/// Grows the rectangle until no merged cell is cut by its edge.
#[allow(clippy::mut_range_bound)]
pub fn expand(t: &Table, rng: Rng) -> Rng {
    let (mut r0, mut c0, mut r1, mut c1) = rng;
    r1 = r1.min(rows(t) - 1);
    c1 = c1.min(cols(t) - 1);
    loop {
        let before = (r0, c0, r1, c1);
        for r in r0..=r1 {
            for c in c0..=c1 {
                let s = span_rect(t, r, c);
                r0 = r0.min(s.0);
                c0 = c0.min(s.1);
                r1 = r1.max(s.2);
                c1 = c1.max(s.3);
            }
        }
        if before == (r0, c0, r1, c1) {
            return before;
        }
    }
}

/// The logical cell next to (r, c): 0 up, 1 down, 2 left, 3 right. Stays
/// put at the table edge; a merge is crossed as one cell.
pub fn step(t: &Table, from: (usize, usize), dir: u8) -> (usize, usize) {
    let (r, c) = owner_of(t, from.0, from.1);
    let cell = &t.cells[r][c];
    match dir {
        0 if r > 0 => owner_of(t, r - 1, c),
        1 if r + cell.row_span.max(1) < rows(t) => owner_of(t, r + cell.row_span.max(1), c),
        2 if c > 0 => owner_of(t, r, c - 1),
        3 if c + cell.col_span.max(1) < cols(t) => owner_of(t, r, c + cell.col_span.max(1)),
        _ => (r, c),
    }
}

/// Tab order: along the row, then the start of the next row.
pub fn next_cell(t: &Table, from: (usize, usize), back: bool) -> (usize, usize) {
    let (r, c) = owner_of(t, from.0, from.1);
    let side = step(t, (r, c), if back { 2 } else { 3 });
    if side != (r, c) {
        return side;
    }
    if back {
        if r == 0 {
            return (r, c);
        }
        owner_of(t, r - 1, cols(t) - 1)
    } else {
        let below = r + t.cells[r][c].row_span.max(1);
        if below >= rows(t) {
            (r, c)
        } else {
            owner_of(t, below, 0)
        }
    }
}

// ------------------------------------------------------------ copy text ----

/// One cell's text for the clipboard: Excel quotes a value holding a tab,
/// line break or quote, and doubles the quotes inside.
pub fn tsv_quote(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    if text.contains(['\t', '\n', '"']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text
    }
}

pub fn grid_tsv(grid: &[Vec<String>]) -> String {
    let mut out = String::new();
    for row in grid {
        out.push_str(
            &row.iter()
                .map(|c| tsv_quote(c))
                .collect::<Vec<_>>()
                .join("\t"),
        );
        out.push_str("\r\n");
    }
    out
}

/// Texts of a range; merge-covered positions are empty, as in Excel.
pub fn range_grid(t: &Table, rng: Rng) -> Vec<Vec<String>> {
    (rng.0..=rng.2)
        .map(|r| {
            (rng.1..=rng.3)
                .map(|c| {
                    let cell = &t.cells[r][c];
                    if cell.covered {
                        String::new()
                    } else {
                        cell.text.clone()
                    }
                })
                .collect()
        })
        .collect()
}

pub fn range_tsv(t: &Table, rng: Rng) -> String {
    grid_tsv(&range_grid(t, rng))
}

pub fn table_tsv(t: &Table) -> String {
    range_tsv(t, (0, 0, rows(t) - 1, cols(t) - 1))
}

/// The range as a table of its own, looks and sizes included.
pub fn sub_table(t: &Table, rng: Rng) -> Table {
    let (r0, c0, r1, c1) = rng;
    let mut part = Table::new(1, 1);
    part.cells = (r0..=r1)
        .map(|r| {
            (c0..=c1)
                .map(|c| {
                    let mut cell = t.cells[r][c].clone();
                    cell.row_span = cell.row_span.clamp(1, r1 + 1 - r);
                    cell.col_span = cell.col_span.clamp(1, c1 + 1 - c);
                    cell
                })
                .collect()
        })
        .collect();
    part.col_widths = t.col_widths[c0..=c1].to_vec();
    part.row_height = t.row_height;
    part.row_manual = (r0..=r1)
        .map(|r| t.row_manual.get(r).copied().unwrap_or(0.))
        .collect();
    part
}

/// Text Excel would turn into a number or a formula: marked as text.
fn needs_text_format(s: &str) -> bool {
    let digits = !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    s.starts_with(['=', '@', '+'])
        || (digits && s.len() > 1 && s.starts_with('0'))
        || (digits && s.len() >= 12)
}

pub fn html_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// A cell's text as Excel writes it: line breaks stay inside the cell
/// (`mso-data-placement:same-cell`), and spaces that HTML would drop (at a
/// line's start or end, or two in a row) are written as Excel does, a
/// `mso-spacerun` span of non-breaking spaces.
fn html_cell(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::new();
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push_str("<br style='mso-data-placement:same-cell;'>");
        }
        let chars: Vec<char> = line.chars().collect();
        let mut j = 0;
        while j < chars.len() {
            if chars[j] == ' ' {
                let mut k = j;
                while k < chars.len() && chars[k] == ' ' {
                    k += 1;
                }
                let n = k - j;
                if n >= 2 || j == 0 || k == chars.len() {
                    out.push_str("<span style='mso-spacerun:yes'>");
                    for x in 0..n {
                        out.push_str(if x % 2 == 0 { "&nbsp;" } else { " " });
                    }
                    out.push_str("</span>");
                } else {
                    out.push(' ');
                }
                j = k;
            } else {
                out.push_str(&html_escape(&chars[j].to_string()));
                j += 1;
            }
        }
    }
    out
}

fn hex(c: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

/// The cell's look as an inline style (single-quoted in the tag, so a
/// double quote may appear inside): black border, fill, text color,
/// alignment, emphasis, and "keep as text" for values Excel would convert.
fn cell_css(cell: &Cell) -> String {
    let mut st = String::from("border:.5pt solid black;");
    if let Some(f) = cell.fill {
        st.push_str(&format!("background:{};mso-pattern:black none;", hex(f)));
    }
    // The letters as they are seen: white on a dark fill, and not white on
    // the white paper of the other program.
    let (_, ink) = crate::composer::cell_colors(cell, Color32::BLACK);
    if cell.text_color.is_some() || ink != Color32::BLACK {
        st.push_str(&format!("color:{};", hex([ink.r(), ink.g(), ink.b()])));
    }
    match cell.align {
        CellAlign::Left => st.push_str("text-align:left;"),
        CellAlign::Center => st.push_str("text-align:center;"),
        CellAlign::Right => st.push_str("text-align:right;"),
        CellAlign::Default => {}
    }
    if cell.format.bold {
        st.push_str("font-weight:700;");
    }
    if cell.format.italic {
        st.push_str("font-style:italic;");
    }
    match (cell.format.underline, cell.format.strike) {
        (true, true) => st.push_str("text-decoration:underline line-through;"),
        (true, false) => st.push_str("text-decoration:underline;"),
        (false, true) => st.push_str("text-decoration:line-through;"),
        _ => {}
    }
    if let Some(size) = cell.size {
        st.push_str(&format!("font-size:{}pt;", points(size)));
    }
    if needs_text_format(&cell.text) {
        st.push_str("mso-number-format:\"\\@\";");
    }
    st
}

/// A size of the memo in points, as CSS writes it.
fn points(size: f32) -> f32 {
    (size * 75.).round() / 100.
}

/// The attribute that holds the whole table as the memo keeps it. What reads
/// HTML (Excel, Word, a mail) goes by the markup; a memo gets back exactly
/// the table that was copied.
const WHOLE: &str = "data-ohmemojang";

fn whole_json(t: &Table) -> Option<String> {
    let mut rec = crate::storage::table_rec(t);
    if let crate::storage::BlockRec::TableV2 { id, positioned, .. } = &mut rec {
        (*id, *positioned) = (0, false);
    }
    serde_json::to_string(&rec).ok()
}

/// The table written in [`WHOLE`], unless the markup around it (`read`) says
/// something else by now: another program may have edited that.
fn whole_from(table: scraper::ElementRef, read: &Table) -> Option<Table> {
    let json = table.value().attr(WHOLE)?;
    let t = crate::storage::table_from(&serde_json::from_str(json).ok()?);
    let letters = |c: &Cell| -> String {
        let seen = |c: &char| !c.is_whitespace() && !c.is_control();
        c.text.chars().filter(seen).collect()
    };
    let same = |a: &Cell, b: &Cell| {
        (a.covered, a.row_span, a.col_span) == (b.covered, b.row_span, b.col_span)
            && letters(a) == letters(b)
    };
    let all = |(a, b): (&Vec<Cell>, &Vec<Cell>)| {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
    };
    let whole = rows(&t) == rows(read) && t.cells.iter().zip(&read.cells).all(all);
    whole.then_some(t)
}

/// HTML for the range, the way Excel writes a cell: quotes escaped, a line
/// break kept inside its cell with `mso-data-placement:same-cell`, text
/// marked for values that must not become numbers or formulas.
pub fn range_html(t: &Table, rng: Rng) -> String {
    let part = sub_table(t, rng);
    let mut out = String::from("<table border=0 cellpadding=0 cellspacing=0");
    if let Some(json) = whole_json(&part) {
        out.push_str(&format!(" {WHOLE}=\"{}\"", html_escape(&json)));
    }
    out.push_str(" style='border-collapse:collapse;'>");
    for w in &part.col_widths {
        let style = format!("width:{}pt", points(*w));
        out.push_str(&format!("<col width={} style='{style}'>", w.round()));
    }
    for (r, manual) in (rng.0..=rng.2).zip(&part.row_manual) {
        let height = if *manual > 0. { *manual } else { t.row_height };
        let style = format!("height:{}pt", points(height));
        out.push_str(&format!("<tr height={} style='{style}'>", height.round()));
        for c in rng.1..=rng.3 {
            let cell = &t.cells[r][c];
            if cell.covered {
                continue;
            }
            out.push_str("<td");
            let cs = cell.col_span.min(rng.3 - c + 1);
            let rs = cell.row_span.min(rng.2 - r + 1);
            if cs > 1 {
                out.push_str(&format!(" colspan=\"{cs}\""));
            }
            if rs > 1 {
                out.push_str(&format!(" rowspan=\"{rs}\""));
            }
            out.push_str(&format!(" style='{}'", cell_css(cell)));
            out.push('>');
            out.push_str(&html_cell(&cell.text));
            out.push_str("</td>");
        }
        out.push_str("</tr>");
    }
    out.push_str("</table>");
    out
}

pub fn table_html(t: &Table) -> String {
    range_html(t, (0, 0, rows(t) - 1, cols(t) - 1))
}

/// A cell's visible text: runs of spaces and line breaks in the markup
/// collapse to one space (as a browser shows them), `<br>` and block ends
/// are real line breaks, `&nbsp;` counts as a space. Scripts and styles are
/// ignored; nothing is loaded.
/// Stand for non-breaking spaces while a cell's text is collapsed: one
/// Excel wrote on purpose (`mso-spacerun`), and one that is just `&nbsp;`.
const NBSP: char = '\u{e001}';
const NBSP_PLAIN: char = '\u{e002}';

fn html_cell_text(cell: scraper::ElementRef) -> String {
    use scraper::Node;
    fn walk(node: ego_tree::NodeRef<Node>, out: &mut String) {
        match node.value() {
            Node::Text(t) => {
                let mut prev_space = out.ends_with(' ') || out.ends_with('\n') || out.is_empty();
                for ch in t.chars() {
                    if ch == '\u{a0}' {
                        // A non-breaking space is a real, kept space (Excel
                        // writes leading and repeated spaces this way); one
                        // at the end of a line is only padding.
                        out.push(NBSP_PLAIN);
                        prev_space = false;
                    } else if ch == '\t' && prev_space {
                        // What the markup is indented with.
                    } else if matches!(ch, ' ' | '\n' | '\r') {
                        if !prev_space {
                            out.push(' ');
                        }
                        prev_space = true;
                    } else {
                        out.push(ch);
                        prev_space = false;
                    }
                }
            }
            Node::Element(e) => {
                let name = e.name();
                if matches!(name, "script" | "style" | "head" | "title") {
                    return;
                }
                // Excel's own marker for spaces it wrote on purpose: every
                // character in it is one space.
                if e.attr("style")
                    .is_some_and(|st| st.contains("mso-spacerun:yes"))
                {
                    for child in node.children() {
                        if let Node::Text(t) = child.value() {
                            out.extend(
                                t.chars()
                                    .filter(|c| matches!(c, ' ' | '\u{a0}'))
                                    .map(|_| NBSP),
                            );
                        }
                    }
                    return;
                }
                if name == "br" {
                    out.push('\n');
                    return;
                }
                if matches!(name, "td" | "th") && !out.is_empty() && !out.ends_with(['\n', ' ']) {
                    out.push(' ');
                }
                let block = matches!(
                    name,
                    "p" | "div" | "li" | "tr" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
                );
                if block && !out.is_empty() && !out.ends_with('\n') {
                    out.push('\n');
                }
                for child in node.children() {
                    walk(child, out);
                }
                if block && !out.ends_with('\n') {
                    out.push('\n');
                }
            }
            _ => {
                for child in node.children() {
                    walk(child, out);
                }
            }
        }
    }
    let mut out = String::new();
    for child in cell.children() {
        walk(child, &mut out);
    }
    out.lines()
        .map(|l| {
            l.trim_start_matches(' ')
                .trim_end_matches([' ', '\t', NBSP_PLAIN])
        })
        .collect::<Vec<_>>()
        .join("\n")
        .trim_matches('\n')
        .replace([NBSP, NBSP_PLAIN], " ")
}

/// `property:value` pairs, names and values lower-cased.
type Decls = Vec<(String, String)>;

fn parse_decls(s: &str) -> Decls {
    s.split(';')
        .filter_map(|d| {
            let (k, v) = d.split_once(':')?;
            let k = k.trim().to_ascii_lowercase();
            let v = v.trim().to_ascii_lowercase();
            let v = v.trim_end_matches("!important").trim_end();
            (!k.is_empty()).then(|| (k, v.to_owned()))
        })
        .collect()
}

/// The `<style>` rules Excel writes: `.xl65 { ... }` classes and the
/// defaults for `td`. Nothing is loaded and nothing is executed.
struct Css {
    classes: HashMap<String, Decls>,
    td: Decls,
}

fn parse_css(html: &str) -> Css {
    let mut css = Css {
        classes: HashMap::new(),
        td: vec![],
    };
    let lower = html.to_ascii_lowercase();
    let mut from = 0;
    while let Some(a) = lower[from..].find("<style") {
        let a = from + a;
        let Some(gt) = lower[a..].find('>') else {
            break;
        };
        let start = a + gt + 1;
        let Some(end) = lower[start..].find("</style") else {
            break;
        };
        let end = start + end;
        let text = html[start..end].replace("<!--", "").replace("-->", "");
        for rule in text.split('}') {
            let Some((selectors, body)) = rule.split_once('{') else {
                continue;
            };
            let decls = parse_decls(body);
            for sel in selectors.split(',') {
                let sel = sel.trim().to_ascii_lowercase();
                if sel.starts_with('@') {
                    continue;
                }
                match sel.rsplit_once('.') {
                    Some((_, class)) if !class.is_empty() => css
                        .classes
                        .entry(class.to_owned())
                        .or_default()
                        .extend(decls.clone()),
                    _ if sel == "td" || sel == "th" => css.td.extend(decls.clone()),
                    _ => {}
                }
            }
        }
        from = end;
    }
    css
}

/// The names CSS has for colors.
const COLOR_NAMES: &str = "\
    aliceblue f0f8ff antiquewhite faebd7 aqua 00ffff aquamarine 7fffd4 azure f0ffff beige \
    f5f5dc bisque ffe4c4 black 000000 blanchedalmond ffebcd blue 0000ff blueviolet 8a2be2 \
    brown a52a2a burlywood deb887 cadetblue 5f9ea0 chartreuse 7fff00 chocolate d2691e coral \
    ff7f50 cornflowerblue 6495ed cornsilk fff8dc crimson dc143c cyan 00ffff darkblue 00008b \
    darkcyan 008b8b darkgoldenrod b8860b darkgray a9a9a9 darkgreen 006400 darkgrey a9a9a9 \
    darkkhaki bdb76b darkmagenta 8b008b darkolivegreen 556b2f darkorange ff8c00 darkorchid \
    9932cc darkred 8b0000 darksalmon e9967a darkseagreen 8fbc8f darkslateblue 483d8b \
    darkslategray 2f4f4f darkslategrey 2f4f4f darkturquoise 00ced1 darkviolet 9400d3 deeppink \
    ff1493 deepskyblue 00bfff dimgray 696969 dimgrey 696969 dodgerblue 1e90ff firebrick b22222 \
    floralwhite fffaf0 forestgreen 228b22 fuchsia ff00ff gainsboro dcdcdc ghostwhite f8f8ff \
    gold ffd700 goldenrod daa520 gray 808080 green 008000 greenyellow adff2f grey 808080 \
    honeydew f0fff0 hotpink ff69b4 indianred cd5c5c indigo 4b0082 ivory fffff0 khaki f0e68c \
    lavender e6e6fa lavenderblush fff0f5 lawngreen 7cfc00 lemonchiffon fffacd lightblue add8e6 \
    lightcoral f08080 lightcyan e0ffff lightgoldenrodyellow fafad2 lightgray d3d3d3 lightgreen \
    90ee90 lightgrey d3d3d3 lightpink ffb6c1 lightsalmon ffa07a lightseagreen 20b2aa \
    lightskyblue 87cefa lightslategray 778899 lightslategrey 778899 lightsteelblue b0c4de \
    lightyellow ffffe0 lime 00ff00 limegreen 32cd32 linen faf0e6 magenta ff00ff maroon 800000 \
    mediumaquamarine 66cdaa mediumblue 0000cd mediumorchid ba55d3 mediumpurple 9370db \
    mediumseagreen 3cb371 mediumslateblue 7b68ee mediumspringgreen 00fa9a mediumturquoise \
    48d1cc mediumvioletred c71585 midnightblue 191970 mintcream f5fffa mistyrose ffe4e1 \
    moccasin ffe4b5 navajowhite ffdead navy 000080 oldlace fdf5e6 olive 808000 olivedrab \
    6b8e23 orange ffa500 orangered ff4500 orchid da70d6 palegoldenrod eee8aa palegreen 98fb98 \
    paleturquoise afeeee palevioletred db7093 papayawhip ffefd5 peachpuff ffdab9 peru cd853f \
    pink ffc0cb plum dda0dd powderblue b0e0e6 purple 800080 rebeccapurple 663399 red ff0000 \
    rosybrown bc8f8f royalblue 4169e1 saddlebrown 8b4513 salmon fa8072 sandybrown f4a460 \
    seagreen 2e8b57 seashell fff5ee sienna a0522d silver c0c0c0 skyblue 87ceeb slateblue \
    6a5acd slategray 708090 slategrey 708090 snow fffafa springgreen 00ff7f steelblue 4682b4 \
    tan d2b48c teal 008080 thistle d8bfd8 tomato ff6347 turquoise 40e0d0 violet ee82ee wheat \
    f5deb3 white ffffff whitesmoke f5f5f5 yellow ffff00 yellowgreen 9acd32";

/// The first color in a value (`background` holds other things as well), or
/// none if what it paints is not seen.
fn parse_color(v: &str) -> Option<[u8; 3]> {
    let mut rest = v.trim_start();
    while !rest.is_empty() {
        // A word, or a function with all that stands in its brackets.
        let end = rest.find(|c: char| c.is_whitespace() || c == '(');
        let (word, after) = rest.split_at(end.unwrap_or(rest.len()));
        let args = after
            .strip_prefix('(')
            .map(|a| a.split_once(')').unwrap_or((a, "")));
        let color = match (word, args) {
            ("transparent", _) => return None,
            ("rgb" | "rgba", Some((args, _))) => rgb_color(args),
            (word, None) => hex_color(word).or_else(|| {
                let mut names = COLOR_NAMES.split(' ');
                names.position(|name| name == word)?;
                hex_color(names.next()?)
            }),
            _ => None,
        };
        if let Some((color, alpha)) = color {
            // On the white of a page.
            let seen = |c: f32| (255. - (255. - c.clamp(0., 255.)) * alpha).round() as u8;
            return (alpha > 0.).then(|| color.map(seen));
        }
        rest = args.map_or(after, |(_, rest)| rest).trim_start();
    }
    None
}
/// `255, 0, 0`, `255 0 0 / 50%`: the color and how much of it is seen.
fn rgb_color(args: &str) -> Option<([f32; 3], f32)> {
    let number = |part: &str, whole: f32| match part.strip_suffix('%') {
        Some(part) => part.parse::<f32>().ok().map(|n| n / 100. * whole),
        None => part.parse::<f32>().ok(),
    };
    let mut parts = args.split([',', '/', ' ']).filter(|part| !part.is_empty());
    let mut color = [0.; 3];
    for c in &mut color {
        *c = number(parts.next()?, 255.)?;
    }
    let alpha = parts.next().map_or(Some(1.), |part| number(part, 1.))?;
    Some((color, alpha.clamp(0., 1.)))
}
/// `#f00`, `#ff0000`, either with a part for the alpha; an old page may have
/// six digits alone.
fn hex_color(word: &str) -> Option<([f32; 3], f32)> {
    let digits = word.strip_prefix('#').unwrap_or(word);
    let digit = |c: char| c.to_digit(16).map(|d| d as f32);
    let d: Vec<f32> = digits.chars().map(digit).collect::<Option<_>>()?;
    let parts: Vec<f32> = match d.len() {
        3 | 4 if word.starts_with('#') => d.iter().map(|d| d * 17.).collect(),
        6 | 8 => d.chunks(2).map(|d| d[0] * 16. + d[1]).collect(),
        _ => return None,
    };
    let alpha = parts.get(3).map_or(1., |a| a / 255.);
    Some(([parts[0], parts[1], parts[2]], alpha))
}

/// `11.0pt` or `15px`, in the memo's unit.
fn parse_size(v: &str) -> Option<f32> {
    let v = v.trim();
    let size = match v.strip_suffix("pt") {
        Some(pt) => pt.trim().parse::<f32>().ok()? / 0.75,
        None => v.strip_suffix("px")?.trim().parse::<f32>().ok()?,
    };
    size.is_finite()
        .then(|| size.clamp(*FONT_SIZES.start(), *FONT_SIZES.end()))
}

/// Fill, text color, alignment, emphasis and size of one `<td>`, as an empty
/// cell: presentation attributes first, then the `td` defaults, then its
/// classes, then its own `style` (the last one wins). Black and "windowtext"
/// text is the default color, so it stays readable on a dark theme. A size
/// is taken only where the cell differs from the others.
fn cell_look(el: scraper::ElementRef, css: &Css) -> Cell {
    let mut decls: Decls = vec![];
    if let Some(b) = el.value().attr("bgcolor") {
        decls.push(("background-color".into(), b.trim().to_ascii_lowercase()));
    }
    if let Some(a) = el.value().attr("align") {
        decls.push(("text-align".into(), a.trim().to_ascii_lowercase()));
    }
    decls.extend(css.td.iter().cloned());
    for class in el.value().attr("class").unwrap_or("").split_whitespace() {
        if let Some(d) = css.classes.get(&class.to_ascii_lowercase()) {
            decls.extend(d.iter().cloned());
        }
    }
    if let Some(st) = el.value().attr("style") {
        decls.extend(parse_decls(st));
    }
    let get = |k: &str| {
        decls
            .iter()
            .rev()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.as_str())
    };
    // Whichever of the two stands last: a mail has `bgcolor` for old programs
    // and `background` for the others.
    let fill = (decls.iter().rev())
        .find(|(n, _)| n == "background-color" || n == "background")
        .and_then(|(_, v)| parse_color(v));
    let color = get("color")
        .and_then(parse_color)
        .filter(|c| *c != [0, 0, 0]);
    // `text-align:general` is Excel's own value, not CSS: a browser ignores
    // it, so an earlier (or `align=`) value stays.
    let align_value = decls
        .iter()
        .rev()
        .find(|(n, v)| {
            n == "text-align"
                && matches!(
                    v.as_str(),
                    "left" | "center" | "right" | "justify" | "start" | "end"
                )
        })
        .map(|(_, v)| v.as_str());
    let align = match align_value {
        Some("left") => CellAlign::Left,
        Some("center") => CellAlign::Center,
        Some("right") => CellAlign::Right,
        _ => CellAlign::Default,
    };
    let usual = css.td.iter().rev().find(|(n, _)| n == "font-size");
    let size = get("font-size")
        .filter(|v| usual.is_none_or(|(_, u)| u != v))
        .and_then(parse_size);
    let deco = (get("text-decoration-line").or(get("text-decoration"))).unwrap_or("");
    let format = Format {
        bold: get("font-weight").is_some_and(|w| {
            matches!(w, "bold" | "bolder") || w.parse::<u32>().is_ok_and(|n| n >= 600)
        }),
        italic: get("font-style").is_some_and(|v| v.contains("italic") || v.contains("oblique")),
        underline: deco.contains("underline"),
        strike: deco.contains("line-through"),
        ..Default::default()
    };
    Cell {
        fill,
        text_color: color,
        align,
        format,
        size,
        ..Cell::plain()
    }
}

fn html_number(v: Option<&str>) -> Option<usize> {
    v?.trim()
        .trim_end_matches("px")
        .trim()
        .parse::<usize>()
        .ok()
}

/// Reads the table on the clipboard into a table, the way a browser lays
/// it out: each cell goes to the first free column of its row,
/// `colspan`/`rowspan` become real merges, nothing may overlap or leave the
/// table, a cell's own tabs and line breaks stay inside the cell. Column
/// widths come from `<col width>` when present. Rows and columns beyond the
/// limits are cut.
///
/// Copies from mail programs and web pages are rarely as tidy as Excel's:
/// * rows/cells copied without their `<table>` (or without their `<tr>`)
///   are wrapped so they still read as a table;
/// * with several tables (a layout table around the data, a table inside a
///   cell) the one with the most cells is taken; a table left inside a cell
///   of the chosen one becomes that cell's text;
/// * when the copy started in the middle of the first row, that row is
///   shorter than the rest: its missing leading cells are assumed and left
///   empty, so the cells stay in their own columns;
/// * rows that end early are filled up with empty cells.
pub fn table_from_html(html: &str) -> Option<Table> {
    use scraper::{ElementRef, Html, Selector};
    let lower = html.to_ascii_lowercase();
    let wrapped;
    let html = if lower.contains("<table") {
        html
    } else if lower.contains("<tr") {
        wrapped = format!("<table>{html}</table>");
        &wrapped
    } else if lower.contains("<td") || lower.contains("<th") {
        wrapped = format!("<table><tr>{html}</tr></table>");
        &wrapped
    } else {
        return None;
    };
    let css = parse_css(html);
    let doc = Html::parse_fragment(html);
    let table_sel = Selector::parse("table").ok()?;
    let tr_sel = Selector::parse("tr").ok()?;
    let col_sel = Selector::parse("col").ok()?;
    let cell_sel = Selector::parse("td, th").ok()?;
    // The table with the most cells of its own (first one on a tie).
    let own = own_cells(doc.select(&cell_sel));
    let mut table_el = None;
    let mut best = 0;
    for t in doc.select(&table_sel) {
        let n = own.get(&t.id()).copied().unwrap_or(0);
        if n > best {
            best = n;
            table_el = Some(t);
        }
    }
    let table_el = table_el?;
    let tid = table_el.id();
    let trs: Vec<ElementRef> = table_el
        .select(&tr_sel)
        .filter(|tr| nearest_table(*tr) == Some(tid))
        .take(MAX_ROWS)
        .collect();
    let (mut lcs, mut n_rows) = layout_rows(&trs, &css, 0);
    // A first row shorter than the later ones: its leading cells were not copied.
    let row0 = lcs
        .iter()
        .filter(|l| l.r == 0)
        .map(|l| l.c + l.cs)
        .max()
        .unwrap_or(0);
    let later = lcs
        .iter()
        .filter(|l| l.r > 0)
        .map(|l| l.c + l.cs)
        .max()
        .unwrap_or(0);
    // How many later rows reach that width on their own, and whether they
    // do it with plain cells (a single wide merged row proves nothing).
    let full_rows = (1..n_rows)
        .filter(|&r| {
            let mine: Vec<&Lc> = lcs.iter().filter(|l| l.r == r).collect();
            mine.iter().map(|l| l.c + l.cs).max() == Some(later)
                && mine.iter().all(|l| l.cs == 1 && l.rs == 1)
        })
        .count();
    if n_rows > 1 && row0 > 0 && row0 < later && full_rows >= 1 && (full_rows >= 2 || n_rows == 2) {
        (lcs, n_rows) = layout_rows(&trs, &css, (later - row0).min(MAX_COLS - 1));
    }
    let mut widths: Vec<f32> = Vec::new();
    for col in table_el.select(&col_sel) {
        if nearest_table(col) != Some(tid) {
            continue;
        }
        let w = html_number(col.value().attr("width")).map(|w| (w as f32).clamp(60., 400.));
        let span = html_number(col.value().attr("span"))
            .unwrap_or(1)
            .clamp(1, MAX_COLS);
        for _ in 0..span {
            widths.push(w.unwrap_or(120.));
        }
    }
    // A cell may span more columns than there are ("colspan=100"): only
    // those count that a cell begins in, or that have a `<col>`.
    let reach = lcs.iter().map(|l| l.c + l.cs).max().unwrap_or(0);
    let begun = lcs.iter().map(|l| l.c + 1).max().unwrap_or(0);
    let n_cols = begun.max(widths.len().min(reach));
    if n_rows == 0 || n_cols == 0 {
        return None;
    }
    // A page gives every cell the same size: that is the usual one.
    let usual = (lcs.iter().filter_map(|l| l.cell.size))
        .find(|s| 2 * lcs.iter().filter(|l| l.cell.size == Some(*s)).count() > lcs.len());
    for l in &mut lcs {
        l.cell.size = l.cell.size.filter(|s| Some(*s) != usual);
    }
    let mut t = Table::new(1, n_cols);
    rebuild(&mut t, n_rows, n_cols, lcs);
    for (i, w) in t.col_widths.iter_mut().enumerate() {
        *w = widths.get(i).copied().unwrap_or(120.);
    }
    Some(whole_from(table_el, &t).unwrap_or(t))
}

fn nearest_table(e: scraper::ElementRef) -> Option<ego_tree::NodeId> {
    e.ancestors()
        .filter_map(scraper::ElementRef::wrap)
        .find(|a| a.value().name() == "table")
        .map(|a| a.id())
}
/// How many of these cells each table has, not counting those of tables in
/// it.
fn own_cells<'a>(
    cells: impl Iterator<Item = scraper::ElementRef<'a>>,
) -> HashMap<ego_tree::NodeId, usize> {
    let mut own = HashMap::new();
    for cell in cells {
        if let Some(t) = nearest_table(cell) {
            *own.entry(t).or_default() += 1;
        }
    }
    own
}
/// Whether a table only puts what is in it in its place, as in many mails: a
/// table in it has more cells.
fn lays_out(table: scraper::ElementRef) -> bool {
    let cells = scraper::Selector::parse("td, th").expect("a selector");
    let own = own_cells(table.select(&cells));
    let mine = own.get(&table.id()).copied().unwrap_or(0);
    own.values().any(|n| *n > mine)
}

/// Places the cells of the rows on the grid. `first_offset` is where the
/// first row starts (assumed, uncopied cells before it).
fn layout_rows(trs: &[scraper::ElementRef], css: &Css, first_offset: usize) -> (Vec<Lc>, usize) {
    use scraper::ElementRef;
    let mut occupied: Vec<Vec<bool>> = vec![vec![false; MAX_COLS]; trs.len().max(1)];
    let mut lcs: Vec<Lc> = Vec::new();
    for (r, tr) in trs.iter().enumerate() {
        let mut col = if r == 0 { first_offset } else { 0 };
        for cell in tr
            .children()
            .filter_map(ElementRef::wrap)
            .filter(|e| matches!(e.value().name(), "td" | "th"))
        {
            while col < MAX_COLS && occupied[r][col] {
                col += 1;
            }
            if col >= MAX_COLS {
                break;
            }
            let want_cs = html_number(cell.value().attr("colspan"))
                .unwrap_or(1)
                .clamp(1, MAX_COLS - col);
            let want_rs = html_number(cell.value().attr("rowspan"))
                .unwrap_or(1)
                .clamp(1, MAX_ROWS - r);
            let cs = (col..col + want_cs)
                .take_while(|&c| !occupied[r][c])
                .count()
                .max(1);
            if occupied.len() < r + want_rs {
                occupied.resize(r + want_rs, vec![false; MAX_COLS]);
            }
            let mut rs = 1;
            while rs < want_rs && (col..col + cs).all(|c| !occupied[r + rs][c]) {
                rs += 1;
            }
            for row in &mut occupied[r..r + rs] {
                for slot in &mut row[col..col + cs] {
                    *slot = true;
                }
            }
            lcs.push(Lc {
                r,
                c: col,
                rs,
                cs,
                cell: Cell {
                    text: html_cell_text(cell),
                    ..cell_look(cell, css)
                },
            });
            col += cs;
        }
    }
    (lcs, trs.len())
}
/// One part of pasted HTML: running text or a table, in document order.
pub enum Piece {
    Text(String),
    Table(Table),
}
impl std::fmt::Debug for Piece {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Piece::Text(t) => write!(f, "Text({t:?})"),
            Piece::Table(t) => write!(f, "Table({}x{})", t.cells.len(), t.cells[0].len()),
        }
    }
}

/// Clipboard HTML that holds text around its tables (a web page or a
/// document with "text, table, text"), or several of them, split in order.
/// `None` for one table with no text outside, or no table of more than one
/// cell: such a paste is a plain table or plain text.
pub fn pieces_from_html(html: &str) -> Option<Vec<Piece>> {
    use scraper::{node::Node, ElementRef, Html};
    let lower = html.to_ascii_lowercase();
    if !lower.contains("<table") {
        return None;
    }
    // CF_HTML marks the copied part; the rest is page context.
    let fragment = match (
        lower.find("<!--startfragment-->"),
        lower.find("<!--endfragment-->"),
    ) {
        (Some(a), Some(b)) if a + 20 <= b => &html[a + 20..b],
        _ => html,
    };
    // The style block (Excel and Word keep cell looks in classes there).
    let mut style = String::new();
    let mut from = 0;
    while let Some(a) = lower[from..].find("<style") {
        let a = from + a;
        let Some(end) = lower[a..].find("</style>") else {
            break;
        };
        style.push_str(&html[a..a + end + 8]);
        from = a + end + 8;
    }
    struct Walk {
        pieces: Vec<Piece>,
        text: String,
        style: String,
    }
    impl Walk {
        fn line_break(&mut self) {
            if !self.text.is_empty() && !self.text.ends_with('\n') {
                self.text.push('\n');
            }
        }
        fn flush(&mut self) {
            let t = std::mem::take(&mut self.text);
            if !t.trim().is_empty() {
                self.pieces.push(Piece::Text(t));
            }
        }
        fn visit(&mut self, node: ego_tree::NodeRef<Node>) {
            match node.value() {
                Node::Text(t) => {
                    let mut last_space = self.text.is_empty()
                        || self.text.ends_with(' ')
                        || self.text.ends_with('\n');
                    for ch in t.chars() {
                        if ch.is_whitespace() {
                            if !last_space {
                                self.text.push(' ');
                                last_space = true;
                            }
                        } else {
                            self.text.push(ch);
                            last_space = false;
                        }
                    }
                }
                Node::Element(e) => {
                    let name = e.name();
                    match name {
                        "script" | "style" | "head" | "title" | "meta" | "link" => {}
                        "br" => {
                            // Trailing spaces before the break go.
                            while self.text.ends_with(' ') {
                                self.text.pop();
                            }
                            self.text.push('\n');
                        }
                        "table" => {
                            let Some(el) = ElementRef::wrap(node) else {
                                return;
                            };
                            let table = (!lays_out(el))
                                .then(|| table_from_html(&format!("{}{}", self.style, el.html())))
                                .flatten()
                                .filter(|t| t.cells.len() > 1 || t.cells[0].len() > 1);
                            match table {
                                Some(t) => {
                                    self.flush();
                                    self.pieces.push(Piece::Table(t));
                                }
                                // A one-cell (layout) table is only a box of
                                // what is in it.
                                None => node.children().for_each(|c| self.visit(c)),
                            }
                        }
                        _ => {
                            let block = matches!(
                                name,
                                "p" | "div"
                                    | "li"
                                    | "ul"
                                    | "ol"
                                    | "h1"
                                    | "h2"
                                    | "h3"
                                    | "h4"
                                    | "h5"
                                    | "h6"
                                    | "pre"
                                    | "blockquote"
                                    | "section"
                                    | "article"
                                    | "header"
                                    | "footer"
                                    | "tr"
                                    | "td"
                                    | "th"
                                    | "hr"
                            );
                            if block {
                                self.line_break();
                            }
                            node.children().for_each(|c| self.visit(c));
                            if block {
                                self.line_break();
                            }
                        }
                    }
                }
                _ => node.children().for_each(|c| self.visit(c)),
            }
        }
    }
    let doc = Html::parse_fragment(fragment);
    let mut walk = Walk {
        pieces: vec![],
        text: String::new(),
        style,
    };
    walk.visit(doc.tree.root());
    walk.flush();
    let has_table = walk.pieces.iter().any(|p| matches!(p, Piece::Table(_)));
    if !has_table || walk.pieces.len() < 2 {
        return None;
    }
    // Tidy the text: no spaces at line ends, at most one blank line, and a
    // table always on a line of its own.
    let n = walk.pieces.len();
    for (i, p) in walk.pieces.iter_mut().enumerate() {
        if let Piece::Text(t) = p {
            let mut lines: Vec<&str> = t.split('\n').map(|l| l.trim_matches(' ')).collect();
            lines.dedup_by(|a, b| a.is_empty() && b.is_empty());
            let mut s = lines.join("\n").replace('\u{a0}', " ");
            let first = i == 0;
            let last = i + 1 == n;
            let body = s.trim_matches('\n').to_owned();
            s = format!(
                "{}{}{}",
                if first { "" } else { "\n" },
                body,
                if last { "" } else { "\n" }
            );
            *t = s;
        }
    }
    Some(walk.pieces)
}

/// Tab separated text with Excel's quoting. A quoted value may hold tabs,
/// line breaks and doubled quotes. A trailing line break ends the last row.
pub fn parse_tsv(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut chars = text.chars().peekable();
    let mut start = true;
    let mut quoted = false;
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cell.push('"');
                } else {
                    quoted = false;
                }
            } else {
                cell.push(c);
            }
            continue;
        }
        match c {
            '"' if start => {
                quoted = true;
                start = false;
            }
            '\t' => {
                row.push(std::mem::take(&mut cell));
                start = true;
            }
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
                start = true;
            }
            _ => {
                cell.push(c);
                start = false;
            }
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

/// Whether `table` is only a part of the sheet it was made of, whose text is
/// `text`: a memo's table has its limits.
pub fn cut_off(table: &Table, text: &str) -> bool {
    let full = table.cells.len() >= MAX_ROWS || table.cells[0].len() >= MAX_COLS;
    full && beyond(&parse_tsv(text.trim_end_matches(['\r', '\n'])))
}
fn beyond(rows: &[Vec<String>]) -> bool {
    rows.len() > MAX_ROWS || rows.iter().any(|r| r.len() > MAX_COLS)
}
/// Whether `text` is nothing but a sheet that is too large for a table.
pub fn large_sheet(text: &str) -> bool {
    let rows = parse_tsv(text.trim_end_matches(['\r', '\n']));
    let wide = rows.first().map_or(0, Vec::len);
    wide > 1 && rows.iter().all(|r| r.len() == wide) && beyond(&rows)
}
pub fn table_from_grid(grid: Vec<Vec<String>>) -> Table {
    let grid: Vec<Vec<String>> = grid.into_iter().take(MAX_ROWS).collect();
    let n_cols = grid
        .iter()
        .map(Vec::len)
        .max()
        .unwrap_or(1)
        .clamp(1, MAX_COLS);
    let mut t = Table::new(grid.len().max(1), n_cols);
    for (r, row) in grid.into_iter().enumerate() {
        for (c, text) in row.into_iter().take(MAX_COLS).enumerate() {
            t.cells[r][c].text = text;
        }
    }
    t
}

// --------------------------------------------------------------- editing ----

pub fn clear_range(t: &mut Table, rng: Rng) {
    for r in rng.0..=rng.2 {
        for c in rng.1..=rng.3 {
            if !t.cells[r][c].covered {
                t.cells[r][c].text.clear();
            }
        }
    }
}

/// Merge the whole rectangle into its top-left cell. The texts of the other
/// cells are kept, one per line, so nothing is lost. False when the range
/// is a single logical cell.
pub fn merge_range(t: &mut Table, rng: Rng) -> bool {
    let (r0, c0, r1, c1) = expand(t, rng);
    if (r0, c0) == (r1, c1) || span_rect(t, r0, c0) == (r0, c0, r1, c1) {
        return false;
    }
    let mut lines: Vec<String> = Vec::new();
    for r in r0..=r1 {
        for c in c0..=c1 {
            let cell = &mut t.cells[r][c];
            if !cell.covered && !cell.text.is_empty() {
                lines.push(std::mem::take(&mut cell.text));
            }
        }
    }
    let proto = t.cells[r0][c0].clone();
    for r in r0..=r1 {
        for c in c0..=c1 {
            t.cells[r][c] = Cell {
                covered: true,
                ..Cell::plain()
            };
        }
    }
    t.cells[r0][c0] = Cell {
        text: lines.join("\n"),
        col_span: c1 - c0 + 1,
        row_span: r1 - r0 + 1,
        covered: false,
        ..proto
    };
    true
}

/// The merge owned by (r, c) becomes plain cells again.
pub fn unmerge(t: &mut Table, r: usize, c: usize) -> bool {
    let (or, oc) = owner_of(t, r, c);
    let (r0, c0, r1, c1) = span_rect(t, or, oc);
    if (r0, c0) == (r1, c1) {
        return false;
    }
    let like = t.cells[r0][c0].blank_like();
    for rr in r0..=r1 {
        for cc in c0..=c1 {
            if (rr, cc) != (r0, c0) {
                t.cells[rr][cc] = like.clone();
            }
        }
    }
    t.cells[r0][c0].row_span = 1;
    t.cells[r0][c0].col_span = 1;
    true
}

struct Lc {
    r: usize,
    c: usize,
    rs: usize,
    cs: usize,
    cell: Cell,
}

fn logical(t: &Table) -> Vec<Lc> {
    let mut out = vec![];
    for r in 0..rows(t) {
        for c in 0..cols(t) {
            let cell = &t.cells[r][c];
            if !cell.covered {
                out.push(Lc {
                    r,
                    c,
                    rs: cell.row_span.max(1),
                    cs: cell.col_span.max(1),
                    cell: cell.clone(),
                });
            }
        }
    }
    out
}

#[allow(clippy::needless_range_loop)]
fn rebuild(t: &mut Table, n_rows: usize, n_cols: usize, lcs: Vec<Lc>) {
    let mut grid = vec![vec![Cell::plain(); n_cols]; n_rows];
    for lc in lcs {
        if lc.r >= n_rows || lc.c >= n_cols {
            continue;
        }
        let rs = lc.rs.min(n_rows - lc.r);
        let cs = lc.cs.min(n_cols - lc.c);
        for r in lc.r..lc.r + rs {
            for c in lc.c..lc.c + cs {
                grid[r][c] = Cell {
                    covered: true,
                    ..Cell::plain()
                };
            }
        }
        grid[lc.r][lc.c] = Cell {
            row_span: rs,
            col_span: cs,
            covered: false,
            ..lc.cell
        };
    }
    t.cells = grid;
}

/// New row before `at` (`at == rows` appends), looking like the row above
/// it. A merge crossing the new row grows by one row.
pub fn insert_row(t: &mut Table, at: usize) -> bool {
    insert_row_like(t, at, at.saturating_sub(1))
}

/// [`insert_row`], looking like row `like`.
pub fn insert_row_like(t: &mut Table, at: usize, like: usize) -> bool {
    if rows(t) >= MAX_ROWS || at > rows(t) {
        return false;
    }
    let looks: Vec<Cell> = (0..cols(t))
        .map(|c| look_at(t, like.min(rows(t) - 1), c))
        .collect();
    let mut lcs = logical(t);
    for lc in &mut lcs {
        if lc.r >= at {
            lc.r += 1;
        } else if lc.r + lc.rs > at {
            lc.rs += 1;
        }
    }
    let (n_rows, n_cols) = (rows(t) + 1, cols(t));
    rebuild(t, n_rows, n_cols, lcs);
    for (cell, look) in t.cells[at].iter_mut().zip(looks) {
        if !cell.covered {
            *cell = look;
        }
    }
    t.fit_rows();
    t.row_manual.insert(at.min(t.row_manual.len()), 0.);
    t.row_manual.truncate(n_rows);
    true
}

pub fn insert_col(t: &mut Table, at: usize) -> bool {
    insert_col_like(t, at, at.saturating_sub(1))
}

/// [`insert_col`], looking like column `like`.
pub fn insert_col_like(t: &mut Table, at: usize, like: usize) -> bool {
    if cols(t) >= MAX_COLS || at > cols(t) {
        return false;
    }
    let looks: Vec<Cell> = (0..rows(t))
        .map(|r| look_at(t, r, like.min(cols(t) - 1)))
        .collect();
    let mut lcs = logical(t);
    for lc in &mut lcs {
        if lc.c >= at {
            lc.c += 1;
        } else if lc.c + lc.cs > at {
            lc.cs += 1;
        }
    }
    let (n_rows, n_cols) = (rows(t), cols(t) + 1);
    rebuild(t, n_rows, n_cols, lcs);
    for (row, look) in t.cells.iter_mut().zip(looks) {
        if !row[at].covered {
            row[at] = look;
        }
    }
    t.col_widths.insert(at.min(t.col_widths.len()), 120.);
    true
}

/// An empty cell that looks like the one at (r, c), or like the merge there.
fn look_at(t: &Table, r: usize, c: usize) -> Cell {
    let (r, c) = owner_of(t, r, c);
    t.cells[r][c].blank_like()
}

/// Remove rows r0..=r1 (never the last row). A merge loses the rows it had
/// there; one that started inside the band continues below it.
pub fn delete_rows(t: &mut Table, r0: usize, r1: usize) -> bool {
    let n = r1 + 1 - r0;
    if r1 >= rows(t) || n >= rows(t) {
        return false;
    }
    let mut lcs = Vec::new();
    for mut lc in logical(t) {
        let overlap = (lc.r + lc.rs).min(r1 + 1).saturating_sub(lc.r.max(r0));
        let left = lc.rs - overlap;
        if left == 0 {
            continue;
        }
        lc.r = if lc.r < r0 {
            lc.r
        } else if lc.r > r1 {
            lc.r - n
        } else {
            r0
        };
        lc.rs = left;
        lcs.push(lc);
    }
    let (n_rows, n_cols) = (rows(t) - n, cols(t));
    t.fit_rows();
    t.row_manual.drain(r0..=r1);
    rebuild(t, n_rows, n_cols, lcs);
    t.fit_rows();
    true
}

pub fn delete_cols(t: &mut Table, c0: usize, c1: usize) -> bool {
    let n = c1 + 1 - c0;
    if c1 >= cols(t) || n >= cols(t) {
        return false;
    }
    let mut lcs = Vec::new();
    for mut lc in logical(t) {
        let overlap = (lc.c + lc.cs).min(c1 + 1).saturating_sub(lc.c.max(c0));
        let left = lc.cs - overlap;
        if left == 0 {
            continue;
        }
        lc.c = if lc.c < c0 {
            lc.c
        } else if lc.c > c1 {
            lc.c - n
        } else {
            c0
        };
        lc.cs = left;
        lcs.push(lc);
    }
    let (n_rows, n_cols) = (rows(t), cols(t) - n);
    rebuild(t, n_rows, n_cols, lcs);
    for _ in c0..=c1 {
        if c0 < t.col_widths.len() {
            t.col_widths.remove(c0);
        }
    }
    true
}

/// Paste a table at (r, c). The table grows (up to the limits) to hold it,
/// the new rows and columns as high and wide as the copied ones; merges
/// under the pasted area are dissolved first. `text_only`: what is copied
/// has no looks, the cells keep theirs. Returns the area that was filled.
pub fn paste_table(t: &mut Table, r: usize, c: usize, src: &Table, text_only: bool) -> Rng {
    let (old_rows, old_cols) = (rows(t), cols(t));
    while rows(t) < r + rows(src) && insert_row(t, rows(t)) {}
    while cols(t) < c + cols(src) && insert_col(t, cols(t)) {}
    if !text_only {
        for k in old_rows..rows(t) {
            t.row_manual[k] = k
                .checked_sub(r)
                .and_then(|k| src.row_manual.get(k).copied())
                .unwrap_or(0.);
        }
        for k in old_cols..cols(t) {
            if let Some(w) = k.checked_sub(c).and_then(|k| src.col_widths.get(k)) {
                t.col_widths[k] = *w;
            }
        }
    }
    let sr = rows(src).min(rows(t) - r);
    let sc = cols(src).min(cols(t) - c);
    for rr in r..r + sr {
        for cc in c..c + sc {
            let (or, oc) = owner_of(t, rr, cc);
            unmerge(t, or, oc);
        }
    }
    for i in 0..sr {
        for j in 0..sc {
            let mut cell = src.cells[i][j].clone();
            if text_only {
                cell = Cell {
                    text: cell.text,
                    ..t.cells[r + i][c + j].blank_like()
                };
            }
            cell.col_span = cell.col_span.min(sc - j).max(1);
            cell.row_span = cell.row_span.min(sr - i).max(1);
            t.cells[r + i][c + j] = cell;
        }
    }
    (r, c, r + sr - 1, c + sc - 1)
}

/// Checks the invariants: every position belongs to exactly one logical
/// cell, spans stay inside the table.
#[cfg(test)]
#[allow(clippy::needless_range_loop)]
pub fn is_valid(t: &Table) -> bool {
    let (nr, nc) = (rows(t), cols(t));
    if nr == 0 || nc == 0 || t.cells.iter().any(|r| r.len() != nc) || t.col_widths.len() != nc {
        return false;
    }
    let mut owner = vec![vec![0u8; nc]; nr];
    for r in 0..nr {
        for c in 0..nc {
            let cell = &t.cells[r][c];
            if cell.covered {
                continue;
            }
            if cell.row_span < 1
                || cell.col_span < 1
                || r + cell.row_span > nr
                || c + cell.col_span > nc
            {
                return false;
            }
            for rr in r..r + cell.row_span {
                for cc in c..c + cell.col_span {
                    owner[rr][cc] += 1;
                    if (rr, cc) != (r, c) && !t.cells[rr][cc].covered {
                        return false;
                    }
                }
            }
        }
    }
    owner.iter().flatten().all(|&n| n == 1)
}

#[cfg(test)]
mod piece_tests {
    use super::*;
    #[test]
    fn text_table_text_html_splits_in_order() {
        let html = "Version:0.9\r\nStartHTML:1\r\n<html><head><style>td{}</style></head>\
            <body><!--StartFragment--><p>앞  글</p>\
            <table><tr><td>a</td><td>b</td></tr><tr><td>c</td><td>d</td></tr></table>\
            <div>뒤<br>글</div><!--EndFragment--></body></html>";
        let p = pieces_from_html(html).unwrap();
        assert_eq!(p.len(), 3);
        assert!(matches!(&p[0], Piece::Text(t) if t == "앞 글\n"), "{p:?}");
        assert!(matches!(&p[1], Piece::Table(t) if t.cells.len() == 2 && t.cells[0].len() == 2));
        assert!(matches!(&p[2], Piece::Text(t) if t == "\n뒤\n글"), "{p:?}");
    }
    /// What was pasted, tables as the text of their cells.
    fn split(html: &str) -> Vec<String> {
        let one = |piece: Piece| match piece {
            Piece::Text(text) => text,
            Piece::Table(t) => table_tsv(&t).replace("\r\n", "|"),
        };
        let pieces = pieces_from_html(html).unwrap();
        pieces.into_iter().map(one).collect()
    }

    #[test]
    fn several_tables_all_arrive() {
        let mut tables = [Table::new(2, 2), Table::new(3, 1)];
        tables[0].cells[0][0].text = "가".into();
        tables[1].cells[2][0].text = "나".into();
        tables[1].cells[2][0].fill = Some([1, 2, 3]);
        // As 모아보기 › 표 copies those that were ticked.
        let html = tables.each_ref().map(table_html).join("\n");
        assert_eq!(split(&html), ["가\t|\t|", "||나|"]);
        let pieces = pieces_from_html(&html).unwrap();
        for (piece, table) in pieces.iter().zip(&tables) {
            assert!(matches!(piece, Piece::Table(t) if t.cells == table.cells));
        }
    }

    #[test]
    fn a_table_that_only_lays_out_loses_nothing_that_is_in_it() {
        let data = |a: &str| format!("<table><tr><td>{a}1</td><td>{a}2</td></tr></table>");
        let mail = format!(
            "<table><tr><td><p>안녕하세요</p>{}<p>끝</p>{}</td></tr></table>",
            data("a"),
            data("b")
        );
        assert_eq!(
            split(&mail),
            ["안녕하세요\n", "a1\ta2|", "\n끝\n", "b1\tb2|"]
        );
        let side = "<table><tr><td>메뉴</td><td>제목<table><tr><td>1</td><td>2</td><td>3</td></tr></table></td></tr></table>";
        assert_eq!(split(side), ["메뉴\n제목\n", "1\t2\t3|"]);
        // The table itself is what counts here.
        let inside = format!(
            "<table><tr><td>가</td><td>나</td><td>{}</td></tr></table>",
            data("a")
        );
        assert!(pieces_from_html(&inside).is_none());
    }

    #[test]
    fn a_plain_table_or_plain_text_is_not_split() {
        assert!(pieces_from_html("<table><tr><td>a</td><td>b</td></tr></table>").is_none());
        assert!(pieces_from_html("<p>글만</p>").is_none());
        // A one-cell layout table is text.
        assert!(pieces_from_html("<p>x</p><table><tr><td>y</td></tr></table>").is_none());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(rows: usize, cols: usize) -> Table {
        let mut t = Table::new(rows, cols);
        for r in 0..rows {
            for c in 0..cols {
                t.cells[r][c].text = format!("{r}{c}");
            }
        }
        t
    }

    #[test]
    fn tsv_quotes_tabs_newlines_and_quotes_like_excel() {
        assert_eq!(tsv_quote("plain"), "plain");
        assert_eq!(tsv_quote("a\tb"), "\"a\tb\"");
        assert_eq!(tsv_quote("줄1\r\n줄2"), "\"줄1\n줄2\"");
        assert_eq!(
            tsv_quote("그가 \"안녕\" 했다"),
            "\"그가 \"\"안녕\"\" 했다\""
        );
        let g = vec![
            vec!["a".to_string(), "x\ty".into(), "".into()],
            vec!["q\"r\ns".into(), "b".into(), "c".into()],
        ];
        assert_eq!(parse_tsv(&grid_tsv(&g)), g);
    }

    #[test]
    fn excel_tsv_parses_blank_cells_and_trailing_newline() {
        let g = parse_tsv("a\t\tc\r\n\t\t\r\n");
        assert_eq!(g, vec![vec!["a", "", "c"], vec!["", "", ""]]);
        assert_eq!(parse_tsv("\"안\n녕\"\r\n"), vec![vec!["안\n녕"]]);
    }

    #[test]
    fn html_escapes_quotes_and_keeps_line_breaks_in_the_cell() {
        let mut t = Table::new(1, 3);
        t.cells[0][0].text = "He said \"hi\" & <b>".into();
        t.cells[0][1].text = "줄1\n줄2".into();
        t.cells[0][2].text = "007".into();
        let h = table_html(&t);
        assert!(h.contains("He said &quot;hi&quot; &amp; &lt;b&gt;"));
        assert!(h.contains("줄1<br style='mso-data-placement:same-cell;'>줄2"));
        assert!(h.contains("mso-number-format:\"\\@\";'>007</td>"));
        assert!(
            !h.contains("\"hi\""),
            "no raw double quote inside cell text"
        );
    }

    #[test]
    fn copied_html_keeps_leading_and_repeated_spaces_when_read_back() {
        let mut t = Table::new(1, 2);
        t.cells[0][0].text = "병합1\n 줄바꿈 앞 1칸\n  앞 2칸  \n끝 ".into();
        t.cells[0][1].text = "그냥 한 칸".into();
        let html = table_html(&t);
        assert!(html.contains("<span style='mso-spacerun:yes'>&nbsp;</span>줄바꿈 앞 1칸"));
        assert!(
            html.contains("그냥 한 칸"),
            "a single inner space stays a plain space"
        );
        let back = table_from_html(&html).unwrap();
        assert_eq!(back.cells[0][0].text, t.cells[0][0].text);
        assert_eq!(back.cells[0][1].text, "그냥 한 칸");
    }

    #[test]
    fn html_keeps_merges_of_the_copied_range() {
        let mut t = grid(3, 3);
        assert!(merge_range(&mut t, (0, 0, 1, 1)));
        let h = range_html(&t, (0, 0, 2, 2));
        assert!(h.contains("colspan=\"2\" rowspan=\"2\""));
        // copying only a part cuts the merge at the edge, never past it
        let part = expand(&t, (0, 0, 0, 0));
        assert_eq!(part, (0, 0, 1, 1));
    }

    #[test]
    fn merge_keeps_text_and_unmerge_restores_cells() {
        let mut t = grid(3, 3);
        assert!(merge_range(&mut t, (0, 0, 1, 1)));
        assert_eq!(t.cells[0][0].text, "00\n01\n10\n11");
        assert_eq!((t.cells[0][0].row_span, t.cells[0][0].col_span), (2, 2));
        assert!(is_valid(&t));
        assert_eq!(owner_of(&t, 1, 1), (0, 0));
        assert!(unmerge(&mut t, 1, 1));
        assert!(is_valid(&t) && !t.cells[1][1].covered);
        assert!(!merge_range(&mut t, (2, 2, 2, 2)));
    }

    #[test]
    fn range_expands_over_merges() {
        let mut t = grid(4, 4);
        merge_range(&mut t, (1, 1, 2, 2));
        assert_eq!(expand(&t, (0, 0, 1, 1)), (0, 0, 2, 2));
        assert_eq!(expand(&t, (2, 2, 3, 3)), (1, 1, 3, 3));
    }

    #[test]
    fn row_insert_inside_a_merge_grows_it_and_outside_keeps_it() {
        let mut t = grid(4, 3);
        merge_range(&mut t, (1, 0, 2, 1));
        assert!(insert_row(&mut t, 2)); // inside the merge
        assert_eq!(t.cells[1][0].row_span, 3);
        assert!(is_valid(&t));
        assert!(insert_row(&mut t, 0)); // above it
        assert_eq!(t.cells[2][0].row_span, 3);
        assert!(is_valid(&t));
        assert_eq!(rows(&t), 6);
    }

    #[test]
    fn column_insert_and_delete_with_merges_stay_valid() {
        let mut t = grid(3, 4);
        merge_range(&mut t, (0, 1, 1, 2));
        assert!(insert_col(&mut t, 2));
        assert_eq!(t.cells[0][1].col_span, 3);
        assert_eq!(t.col_widths.len(), 5);
        assert!(is_valid(&t));
        assert!(delete_cols(&mut t, 1, 1));
        assert_eq!(t.cells[0][1].col_span, 2);
        assert_eq!(t.col_widths.len(), 4);
        assert!(is_valid(&t));
    }

    #[test]
    fn deleting_the_owner_row_moves_the_merge_down() {
        let mut t = grid(4, 2);
        merge_range(&mut t, (1, 0, 2, 0));
        assert!(delete_rows(&mut t, 1, 1));
        assert_eq!(t.cells[1][0].row_span, 1);
        assert_eq!(t.cells[1][0].text, "10\n20");
        assert!(is_valid(&t));
        assert!(delete_rows(&mut t, 0, 1));
        assert!(is_valid(&t));
        assert!(!delete_rows(&mut t, 0, 1), "the last row cannot be removed");
    }

    #[test]
    fn deleting_the_whole_merge_removes_it() {
        let mut t = grid(4, 3);
        merge_range(&mut t, (1, 1, 2, 2));
        assert!(delete_rows(&mut t, 1, 2));
        assert!(is_valid(&t));
        assert_eq!(rows(&t), 2);
        assert!(t.cells.iter().flatten().all(|c| !c.covered));
    }

    #[test]
    fn paste_grows_the_table_and_dissolves_merges_under_it() {
        let mut t = grid(2, 2);
        merge_range(&mut t, (0, 0, 0, 1));
        let mut src = Table::new(3, 3);
        src.cells[0][0].text = "x".into();
        src.cells[2][2].text = "z".into();
        let area = paste_table(&mut t, 0, 1, &src, false);
        assert_eq!(area, (0, 1, 2, 3));
        assert_eq!((rows(&t), cols(&t)), (3, 4));
        assert_eq!(t.cells[0][1].text, "x");
        assert_eq!(t.cells[2][3].text, "z");
        assert!(is_valid(&t));
        assert_eq!(
            t.cells[0][0].col_span, 1,
            "the merge under the paste was dissolved"
        );
    }

    #[test]
    fn paste_keeps_source_merges_and_respects_limits() {
        let mut t = Table::new(2, 2);
        let mut src = grid(2, 3);
        merge_range(&mut src, (0, 0, 0, 1));
        paste_table(&mut t, 0, 0, &src, false);
        assert_eq!(t.cells[0][0].col_span, 2);
        assert!(is_valid(&t));
        let big = Table::new(100, 20);
        let mut small = Table::new(1, 1);
        paste_table(&mut small, 50, 0, &big, false);
        assert!(rows(&small) <= MAX_ROWS && cols(&small) <= MAX_COLS);
    }

    #[test]
    fn stepping_crosses_merges_and_wraps_tab_order() {
        let mut t = grid(3, 3);
        merge_range(&mut t, (0, 0, 1, 1));
        assert_eq!(step(&t, (1, 1), 3), (0, 2));
        assert_eq!(step(&t, (0, 0), 1), (2, 0));
        assert_eq!(step(&t, (0, 2), 2), (0, 0));
        assert_eq!(step(&t, (0, 0), 0), (0, 0));
        assert_eq!(next_cell(&t, (0, 2), false), (0, 0)); // next row starts inside the merge
        assert_eq!(next_cell(&t, (2, 2), false), (2, 2));
        assert_eq!(next_cell(&t, (2, 0), true), (1, 2));
    }

    #[test]
    fn html_layout_follows_the_browser_algorithm() {
        let h = "<table><col width=64><col width=200><tr><td rowspan=2>가</td><td colspan=2>나</td></tr>\
                 <tr><td>다</td><td>라</td></tr></table>";
        let t = table_from_html(h).unwrap();
        assert_eq!((rows(&t), cols(&t)), (2, 3));
        assert_eq!((t.cells[0][0].row_span, t.cells[0][1].col_span), (2, 2));
        assert_eq!(t.cells[1][1].text, "다");
        assert_eq!(t.cells[1][2].text, "라");
        assert!(is_valid(&t));
        assert_eq!(t.col_widths, vec![64.0, 200.0, 120.0]);
    }

    #[test]
    fn html_cells_collapse_markup_whitespace_but_keep_real_breaks() {
        let h = "<table>\n<tr>\n <td>\n   한 줄\n   이어서&nbsp;쓴다<br style='mso-data-placement:same-cell;'>둘째 줄\n </td>\n<td>가\t나</td></tr></table>";
        let t = table_from_html(h).unwrap();
        assert_eq!(t.cells[0][0].text, "한 줄 이어서 쓴다\n둘째 줄");
        assert_eq!(t.cells[0][1].text, "가\t나");
    }

    #[test]
    fn excel_fragment_without_the_table_tag_is_read_and_spaces_are_kept() {
        // What the clipboard gives: the part after Excel's <table> tag.
        let h = "\r\n <col width=265 style='width:198pt'>\r\n <col width=72 span=3>\r\n <tr>\r\n  <td rowspan=3 class=xl81>병합1<br />\r\n    <span style='mso-spacerun:yes'>&nbsp;</span>줄바꿈 뒤 1칸<br />\r\n    <span style='mso-spacerun:yes'>&nbsp; </span>2칸</td>\r\n  <td>가</td><td>나</td><td rowspan=2>병합3</td>\r\n </tr>\r\n <tr><td>다</td><td>라</td></tr>\r\n <tr><td colspan=2>병합2</td><td>마</td></tr>\r\n</table>";
        let t = table_from_html(h).unwrap();
        assert_eq!((rows(&t), cols(&t)), (3, 4));
        assert!(is_valid(&t));
        assert_eq!(t.cells[0][0].text, "병합1\n 줄바꿈 뒤 1칸\n  2칸");
        assert_eq!(t.cells[0][0].row_span, 3);
        assert_eq!(
            (t.cells[2][1].col_span, t.cells[2][1].text.as_str()),
            (2, "병합2")
        );
        assert_eq!(t.cells[2][3].text, "마");
        assert_eq!(t.col_widths, vec![265.0, 72.0, 72.0, 72.0]);
        assert!(table_from_html("<p>x</p>").is_none());
    }

    #[test]
    fn html_overlapping_or_oversized_spans_are_made_valid() {
        let h =
            "<table><tr><td rowspan=5>a</td><td>b</td></tr><tr><td colspan=9>c</td></tr></table>";
        let t = table_from_html(h).unwrap();
        assert!(is_valid(&t));
        assert_eq!(rows(&t), 2);
        assert_eq!(
            t.cells[0][0].row_span, 2,
            "a rowspan past the last row is cut to the table"
        );
        let nested =
            "<table><tr><td>바깥<table><tr><td>안</td><td>쪽</td></tr></table></td></tr></table>";
        let t = table_from_html(nested).unwrap();
        assert_eq!(
            (rows(&t), cols(&t)),
            (1, 2),
            "the table with more cells is the data"
        );
        assert!(table_from_html("<p>표 아님</p>").is_none());
    }

    #[test]
    fn html_ignores_scripts_and_cuts_to_the_limits() {
        let mut h = String::from("<table>");
        for _ in 0..150 {
            h.push_str("<tr>");
            for _ in 0..30 {
                h.push_str("<td>x<script>alert(1)</script></td>");
            }
            h.push_str("</tr>");
        }
        h.push_str("</table>");
        let t = table_from_html(&h).unwrap();
        assert_eq!((rows(&t), cols(&t)), (MAX_ROWS, MAX_COLS));
        assert_eq!(t.cells[0][0].text, "x");
        assert!(is_valid(&t));
    }

    /// A trimmed copy of what Excel puts on the clipboard: a `<style>` block
    /// with classes, and cells that only name their class.
    const EXCEL_STYLED: &str = "<html><head><style>\r\n<!--table\r\n\t{mso-displayed-decimal-separator:\"\\.\";}\r\n@page\r\n\t{margin:.75in .7in .75in .7in;}\r\ntd\r\n\t{padding-top:1px;color:black;font-weight:400;text-align:general;vertical-align:middle;border:none;white-space:nowrap;}\r\n.xl65\r\n\t{color:black;text-align:center;border-top:.5pt solid windowtext;}\r\n.xl68\r\n\t{color:red;text-align:center;}\r\n.xl71\r\n\t{color:black;text-align:center;background:yellow;mso-pattern:black none;}\r\n.xl73\r\n\t{color:black;font-weight:700;text-align:right;}\r\n.xl75\r\n\t{color:#0070C0;text-decoration:underline;text-underline-style:single;text-align:left;background:#C6E0B4;}\r\n.xl77\r\n\t{font-style:italic;}\r\n-->\r\n</style></head><body><table>\r\n <col width=64>\r\n <tr><td class=xl71>노랑</td><td class=xl68>빨강</td><td class=xl73>굵게 오른쪽</td></tr>\r\n <tr><td class=xl75>파랑 밑줄 초록바탕</td><td class=xl77 style='background:#ff00ff;color:rgb(10,20,30)'>인라인</td><td class=xl65>보통</td></tr>\r\n <tr><td>없음</td><td bgcolor=\"#ABCDEF\" align=right>속성</td><td style='background:none'>none</td></tr>\r\n</table></body></html>";

    #[test]
    fn excel_classes_give_fill_text_color_alignment_and_emphasis() {
        let t = table_from_html(EXCEL_STYLED).unwrap();
        assert!(is_valid(&t));
        let c = |r: usize, k: usize| &t.cells[r][k];
        assert_eq!(
            (c(0, 0).fill, c(0, 0).text_color, c(0, 0).align),
            (Some([255, 255, 0]), None, CellAlign::Center)
        );
        assert_eq!(
            (c(0, 1).fill, c(0, 1).text_color),
            (None, Some([255, 0, 0]))
        );
        assert_eq!(
            (c(0, 2).align, c(0, 2).format.bold),
            (CellAlign::Right, true)
        );
        assert_eq!(c(1, 0).text_color, Some([0x00, 0x70, 0xC0]));
        assert_eq!(c(1, 0).fill, Some([0xC6, 0xE0, 0xB4]));
        assert_eq!(
            (c(1, 0).align, c(1, 0).format.underline),
            (CellAlign::Left, true)
        );
        // inline style beats the class; rgb() works; italic comes from the class
        assert_eq!(
            (c(1, 1).fill, c(1, 1).text_color, c(1, 1).format.italic),
            (Some([255, 0, 255]), Some([10, 20, 30]), true)
        );
        assert_eq!(c(1, 2).align, CellAlign::Center);
        // the td default (text-align:general, black) means no explicit look
        assert_eq!(
            (c(2, 0).fill, c(2, 0).text_color, c(2, 0).align),
            (None, None, CellAlign::Default)
        );
        // presentation attributes, and an explicit "none" background
        assert_eq!(
            (c(2, 1).fill, c(2, 1).align),
            (Some([0xAB, 0xCD, 0xEF]), CellAlign::Right)
        );
        assert_eq!(c(2, 2).fill, None);
    }

    #[test]
    fn copied_html_carries_black_border_fill_color_and_alignment_and_reads_back() {
        let mut t = Table::new(1, 2);
        t.cells[0][0].text = "가".into();
        t.cells[0][0].fill = Some([255, 255, 0]);
        t.cells[0][0].text_color = Some([255, 0, 0]);
        t.cells[0][0].align = CellAlign::Center;
        t.cells[0][0].format.bold = true;
        t.cells[0][1].align = CellAlign::Right;
        let h = table_html(&t);
        assert!(h.contains("border:.5pt solid black;"));
        assert!(h.contains("background:#FFFF00;mso-pattern:black none;color:#FF0000;text-align:center;font-weight:700;"));
        assert!(h.contains("text-align:right;"));
        let back = table_from_html(&h).unwrap();
        assert_eq!(
            (
                back.cells[0][0].fill,
                back.cells[0][0].text_color,
                back.cells[0][0].align
            ),
            (Some([255, 255, 0]), Some([255, 0, 0]), CellAlign::Center)
        );
        assert!(back.cells[0][0].format.bold);
        assert_eq!(back.cells[0][1].align, CellAlign::Right);
    }

    #[test]
    fn letters_can_be_read_in_other_programs_as_they_can_here() {
        let css = |fill, text_color| {
            cell_css(&Cell {
                fill,
                text_color,
                ..Cell::plain()
            })
        };
        let blue = Some([35, 100, 210]);
        assert!(css(blue, None).contains(";color:#FFFFFF;"));
        assert!(css(blue, Some([255, 0, 0])).contains(";color:#FF0000;"));
        assert!(css(Some([255, 236, 100]), None).ends_with("none;"));
        // White without a fill is drawn in the memo's ink.
        assert!(css(None, Some([255, 255, 255])).contains(";color:#000000;"));
        assert_eq!(css(None, None), "border:.5pt solid black;");
    }

    #[test]
    fn merge_keeps_the_owner_cells_look_and_paste_copies_it() {
        let mut t = Table::new(2, 2);
        t.cells[0][0].fill = Some([1, 2, 3]);
        t.cells[0][0].align = CellAlign::Right;
        assert!(merge_range(&mut t, (0, 0, 1, 1)));
        assert_eq!(
            (t.cells[0][0].fill, t.cells[0][0].align),
            (Some([1, 2, 3]), CellAlign::Right)
        );
        let mut dest = Table::new(1, 1);
        paste_table(&mut dest, 0, 0, &t, false);
        assert_eq!(dest.cells[0][0].fill, Some([1, 2, 3]));
    }

    fn texts(t: &Table) -> Vec<Vec<String>> {
        t.cells
            .iter()
            .map(|r| r.iter().map(|c| c.text.clone()).collect())
            .collect()
    }

    #[test]
    fn a_layout_table_around_the_data_table_is_unwrapped() {
        let h = "<table><tr><td>사이드</td><td><table><tr><td>a</td><td>b</td><td>c</td></tr><tr><td>d</td><td>e</td><td>f</td></tr></table></td></tr></table>";
        let t = table_from_html(h).unwrap();
        assert_eq!(texts(&t), vec![vec!["a", "b", "c"], vec!["d", "e", "f"]]);
        assert!(is_valid(&t));
        // a small table inside a cell of the data table stays that cell's text
        let h2 = "<table><tr><td>가</td><td>나</td></tr><tr><td>다</td><td><table><tr><td>안1</td><td>안2</td></tr><tr><td>안3</td><td>안4</td></tr></table></td></tr></table>";
        let t2 = table_from_html(h2).unwrap();
        assert_eq!((rows(&t2), cols(&t2)), (2, 2));
        assert_eq!(t2.cells[1][1].text, "안1 안2\n안3 안4");
        assert!(table_from_html("<table><tr><td>혼자</td></tr></table>").is_some());
    }

    #[test]
    fn a_first_row_missing_its_leading_cells_is_padded_to_its_own_columns() {
        // the copy began in the third column of the first row
        let h = "<table><tr><td>c1</td><td>d1</td></tr><tr><td>a2</td><td>b2</td><td>c2</td><td>d2</td></tr><tr><td>a3</td><td>b3</td><td>c3</td><td>d3</td></tr></table>";
        let t = table_from_html(h).unwrap();
        assert_eq!((rows(&t), cols(&t)), (3, 4));
        assert_eq!(texts(&t)[0], vec!["", "", "c1", "d1"]);
        assert_eq!(texts(&t)[1], vec!["a2", "b2", "c2", "d2"]);
        assert!(is_valid(&t));
        // ragged later rows are filled up at the end, not shifted
        let h2 = "<table><tr><td>a</td><td>b</td><td>c</td></tr><tr><td>d</td></tr></table>";
        assert_eq!(texts(&table_from_html(h2).unwrap())[1], vec!["d", "", ""]);
    }

    #[test]
    fn a_missing_leading_cell_beside_a_row_merge_keeps_the_merge_valid() {
        // first row: only the last two cells, the first of them spans two rows
        let h = "<table><tr><td rowspan=2>c1</td><td>d1</td></tr><tr><td>a2</td><td>b2</td><td>d2</td></tr></table>";
        let t = table_from_html(h).unwrap();
        assert_eq!((rows(&t), cols(&t)), (2, 4));
        assert!(is_valid(&t));
        assert_eq!(
            (t.cells[0][2].text.as_str(), t.cells[0][2].row_span),
            ("c1", 2)
        );
        assert_eq!(t.cells[1][0].text, "a2");
        assert_eq!(t.cells[1][3].text, "d2");
    }

    #[test]
    fn cells_or_rows_without_their_table_are_still_a_table() {
        let t = table_from_html("<tr><td>가</td><td>나</td></tr><tr><td>다</td><td>라</td></tr>")
            .unwrap();
        assert_eq!(texts(&t), vec![vec!["가", "나"], vec!["다", "라"]]);
        let t = table_from_html("<td>가</td><td>나</td>").unwrap();
        assert_eq!(texts(&t), vec![vec!["가", "나"]]);
        assert!(table_from_html("<p>문단</p><div>x</div>").is_none());
    }

    #[test]
    fn mail_style_tables_with_paragraphs_and_header_cells_read_cleanly() {
        let h = "<TABLE class=MsoNormalTable border=1><THEAD><TR><TH><P>이름<o:p></o:p></P></TH><TH>값</TH></TR></THEAD><TBODY><TR><TD><P>가&nbsp;</P><P>나</P></TD><TD><SPAN>1</SPAN></TD></TR></TBODY></TABLE>";
        let t = table_from_html(h).unwrap();
        assert_eq!(texts(&t), vec![vec!["이름", "값"], vec!["가\n나", "1"]]);
    }

    /// A table with something of everything a table can hold.
    fn dressed() -> Table {
        let mut t = grid(4, 4);
        t.col_widths = vec![33.3, 120., 71.25, 402.7];
        t.row_height = 27.5;
        t.row_manual = vec![0., 61.4, 0., 14.];
        for (r, row) in t.cells.iter_mut().enumerate() {
            for (c, cell) in row.iter_mut().enumerate() {
                let n = r * 4 + c;
                cell.format.bold = n % 2 == 0;
                cell.format.italic = n % 3 == 0;
                cell.format.underline = n % 4 == 1;
                cell.format.strike = n % 5 == 0;
                cell.fill = (n % 3 != 1).then_some([n as u8 * 16, 200, 7]);
                cell.text_color = (n % 4 != 2).then_some([0, 0, n as u8 / 5]);
                cell.align = CellAlign::from_u8((n % 4) as u8);
                cell.size = (n % 5 == 2).then_some(13.37 + n as f32);
            }
        }
        t.cells[0][3].text = "\n 앞 <b>&amp; \"따옴표\" 'x'\t탭  두 칸 \n\n".into();
        t.cells[3][0].text = "007".into();
        assert!(merge_range(&mut t, (1, 1, 2, 2)));
        t
    }
    fn assert_same(a: &Table, b: &Table) {
        assert_eq!(a.cells, b.cells);
        assert_eq!(a.col_widths, b.col_widths);
        assert_eq!((a.row_height, &a.row_manual), (b.row_height, &b.row_manual));
        assert!(is_valid(b));
    }

    #[test]
    fn a_copied_table_comes_back_the_same_in_every_detail() {
        let t = dressed();
        // The clipboard wraps the markup, and a mail may put text around it.
        let html = table_html(&t);
        let page = format!(
            "<html>\r\n<body>\r\n<!--StartFragment-->\r\n{html}\r\n<!--EndFragment--></body></html>"
        );
        assert_same(&t, &table_from_html(&page).unwrap());
        let around = format!("<p>앞</p>{html}<p>뒤</p>");
        let pieces = pieces_from_html(&around).unwrap();
        let Piece::Table(back) = &pieces[1] else {
            panic!("{pieces:?}")
        };
        assert_same(&t, back);
        // A part of it, through a merge.
        let part = (1, 1, 3, 3);
        let back = table_from_html(&range_html(&t, part)).unwrap();
        assert_same(&sub_table(&t, part), &back);
        assert_eq!(back.cells[0][0].row_span, 2);
        assert_eq!(back.col_widths, t.col_widths[1..]);
        assert_eq!(back.row_manual, t.row_manual[1..]);
    }

    /// What other programs understand of it.
    #[test]
    fn the_markup_alone_carries_the_looks_too() {
        let t = dressed();
        let html = table_html(&t);
        assert!(
            html.contains("<col width=33 style='width:24.98pt'>"),
            "{html}"
        );
        assert!(
            html.contains("<tr height=61 style='height:46.05pt'>"),
            "{html}"
        );
        let at = html.find(WHOLE).unwrap();
        let end = at + html[at..].find(" style=").unwrap();
        let bare = format!("{}{}", &html[..at], &html[end..]);
        let back = table_from_html(&bare).unwrap();
        for (a, b) in t.cells.iter().flatten().zip(back.cells.iter().flatten()) {
            assert_eq!(
                (a.row_span, a.col_span, a.covered),
                (b.row_span, b.col_span, b.covered)
            );
            assert_eq!((a.fill, &a.format, a.align), (b.fill, &b.format, b.align));
            // The letters look the same, also where they follow the fill.
            // Black is what every cell of Excel says: on a fill the memo's
            // own choice between black and white counts then.
            let ink = |c: &Cell| crate::composer::cell_colors(c, Color32::BLACK).1;
            if a.fill.is_none() || a.text_color != Some([0, 0, 0]) {
                assert_eq!(ink(a), ink(b));
            }
            assert_eq!(
                a.size.map(|s| (s * 10.).round()),
                b.size.map(|s| (s * 10.).round())
            );
        }
    }

    #[test]
    fn a_table_edited_on_its_way_or_broken_is_read_from_its_markup() {
        let t = dressed();
        let edited = table_html(&t).replace(">00<", ">새 글<");
        assert_eq!(table_from_html(&edited).unwrap().cells[0][0].text, "새 글");
        for json in [
            "{",
            "{\"TableV2\":{\"id\":0,\"cells\":[],\"col_widths\":[],\"row_height\":1e300,\"positioned\":false}}",
            "{\"Picture\":{\"id\":0,\"name\":\"\",\"file\":\"\",\"width\":1,\"height\":1,\"scale\":1.0,\"fit\":false}}",
        ] {
            let html = format!(
                "<table {WHOLE}=\"{}\"><tr><td>가</td><td>나</td></tr></table>",
                html_escape(json)
            );
            assert_eq!(texts(&table_from_html(&html).unwrap()), [["가", "나"]]);
        }
    }

    #[test]
    fn new_and_split_cells_look_like_their_neighbours() {
        let mut t = grid(2, 2);
        t.cells[0][0].fill = Some([1, 2, 3]);
        t.cells[1][1].size = Some(20.);
        assert!(insert_row(&mut t, 2));
        assert_eq!(
            (t.cells[2][1].size, t.cells[2][1].text.as_str()),
            (Some(20.), "")
        );
        assert!(insert_row_like(&mut t, 0, 0));
        assert_eq!(t.cells[0][0].fill, Some([1, 2, 3]));
        assert!(insert_col(&mut t, 1));
        assert_eq!(t.cells[1][1].fill, Some([1, 2, 3]));
        assert!(merge_range(&mut t, (0, 0, 1, 1)) && unmerge(&mut t, 0, 0));
        assert_eq!(t.cells[1][1].fill, Some([1, 2, 3]));
        assert!(is_valid(&t));
        // Text without looks leaves those of the cells it lands in.
        let text = table_from_grid(vec![vec!["가".into()]]);
        paste_table(&mut t, 0, 0, &text, true);
        assert_eq!(
            (t.cells[0][0].fill, t.cells[0][0].text.as_str()),
            (Some([1, 2, 3]), "가")
        );
    }

    #[test]
    fn a_size_is_read_where_a_cell_has_one_of_its_own() {
        let h = "<style>td {font-size:11.0pt;} .a {font-size:18.0pt;} .b {font-size:11.0pt;}</style>\
            <table><tr><td class=a>큰</td><td class=b>보통</td><td>보통</td><td style='font-size:900px'>끝</td></tr></table>";
        let t = table_from_html(h).unwrap();
        let sizes: Vec<_> = t.cells[0].iter().map(|c| c.size).collect();
        assert_eq!(sizes, [Some(24.), None, None, Some(64.)]);
    }

    /// The first cell of a table whose cells are written like this.
    fn styled(style: &str) -> Cell {
        let html = format!("<table><tr><td {style}>가</td><td>나</td></tr></table>");
        table_from_html(&html).unwrap().cells[0][0].clone()
    }

    #[test]
    fn colors_are_read_however_a_page_writes_them() {
        for (value, seen) in [
            // Chrome and Edge copy them with spaces.
            ("rgb(255, 255, 0)", Some([255, 255, 0])),
            ("rgb(255,255,0)", Some([255, 255, 0])),
            ("rgb(255 255 0 / 100%)", Some([255, 255, 0])),
            ("rgb(100%, 50%, 0%)", Some([255, 128, 0])),
            ("rgba(255, 0, 0, 0.5)", Some([255, 128, 128])),
            ("rgba(0, 0, 0, 0)", None),
            ("transparent", None),
            ("#FF0", Some([255, 255, 0])),
            ("#ffff00cc", Some([255, 255, 51])),
            ("LightBlue", Some([173, 216, 230])),
            ("whitesmoke !important", Some([245, 245, 245])),
            (
                "url(a.png) no-repeat rgb(238, 238, 238)",
                Some([238, 238, 238]),
            ),
            ("linear-gradient(red, blue)", None),
            ("var(--color)", None),
            ("rgb(1, 2", None),
            ("", None),
        ] {
            for name in ["background", "background-color"] {
                let cell = styled(&format!("style='{name}: {value}'"));
                assert_eq!(cell.fill, seen, "{name}: {value}");
            }
            let cell = styled(&format!("style='color: {value}'"));
            assert_eq!(cell.text_color, seen, "{value}");
        }
        // Of `bgcolor` and a style the style counts, of two the last.
        let both = "bgcolor=ffffff style='background:#FFC000'";
        assert_eq!(styled(both).fill, Some([255, 192, 0]));
        assert_eq!(styled("bgcolor=ffc000").fill, Some([255, 192, 0]));
        let last = "style='background-color: red; background: none'";
        assert_eq!(styled(last).fill, None);
        let line = "style='text-decoration-line: line-through; font-weight: bold !important'";
        let format = styled(line).format;
        assert!(format.strike && format.bold);
        let mut names = COLOR_NAMES.split(' ');
        let (mut count, mut before) = (0, "");
        while let (Some(name), Some(color)) = (names.next(), names.next()) {
            assert!(before < name && hex_color(color).is_some(), "{name}");
            (count, before) = (count + 1, name);
        }
        assert_eq!(count, 148);
    }

    #[test]
    fn a_size_that_every_cell_has_is_the_usual_one() {
        let html =
            "<table><tr><th style='font-size: 18px'>큰</th><th style='font-size: 14px'>a</th></tr>\
            <tr><td style='font-size: 14px'>b</td><td style='font-size: 14px'>c</td></tr></table>";
        let t = table_from_html(html).unwrap();
        let sizes: Vec<_> = t.cells.iter().flatten().map(|c| c.size).collect();
        assert_eq!(sizes, [Some(18.), None, None, None]);
    }

    #[test]
    fn a_cell_across_more_columns_than_there_are_makes_none() {
        let html = "<table><tr><td colspan=100>제목</td></tr>\
            <tr><td>a</td><td>b</td><td>c</td></tr><tr><td colspan=100>끝</td></tr></table>";
        let t = table_from_html(html).unwrap();
        assert_eq!((rows(&t), cols(&t)), (3, 3));
        assert_eq!(t.cells[0][0].col_span, 3);
        assert!(is_valid(&t));
        // Excel lists its columns: those of merged cells alone stay.
        let html = "<table><col width=64 span=3><tr><td>a</td><td colspan=2>b</td></tr></table>";
        let t = table_from_html(html).unwrap();
        assert_eq!((cols(&t), t.cells[0][1].col_span), (3, 2));
    }

    #[test]
    fn a_large_sheet_is_told_by_its_text() {
        let sheet = |rows: usize, cols: usize| {
            let row = vec!["1"; cols].join("\t") + "\r\n";
            row.repeat(rows)
        };
        for (rows, cols, large) in [
            (100, 20, false),
            (101, 2, true),
            (3, 21, true),
            // One column may be the lines of a text.
            (300, 1, false),
        ] {
            assert_eq!(large_sheet(&sheet(rows, cols)), large, "{rows} x {cols}");
        }
        // A page with a table somewhere in it.
        let page = "글\r\n".repeat(200) + &sheet(3, 4) + "끝";
        assert!(!large_sheet(&page) && !large_sheet(""));
    }

    #[test]
    fn what_the_markup_is_indented_with_is_no_text() {
        let html = "<table>\n\t<tr>\n\t\t<td>\n\t\t\t값\n\t\t</td><td>\t둘\t셋\t</td></tr></table>";
        let t = table_from_html(html).unwrap();
        assert_eq!(texts(&t), [["값", "둘\t셋"]]);
    }

    #[test]
    fn clear_keeps_the_merge_and_empties_text() {
        let mut t = grid(2, 2);
        merge_range(&mut t, (0, 0, 0, 1));
        clear_range(&mut t, (0, 0, 1, 1));
        assert_eq!(t.cells[0][0].col_span, 2);
        assert!(t.cells.iter().flatten().all(|c| c.text.is_empty()));
    }
}
