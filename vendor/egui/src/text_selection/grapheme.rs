//! OhMemoJang: keep egui's scalar offsets for layout, IME and formatting.
//! Only user-facing stops (including selection ends) use extended graphemes.
use super::{text_cursor_state::slice_char_range, CursorRange};
use epaint::text::{cursor::Cursor, Galley};
use unicode_segmentation::GraphemeCursor;

/// At a legal stop both ends equal `index`. Supplying the full string keeps
/// regional-indicator pairs and ZWJ sequences correct even far into a line.
pub(crate) fn bounds(text: &str, index: usize) -> (usize, usize) {
    if index == 0 || index >= text.len() {
        return (index, index);
    }
    let Some((byte, _)) = text.char_indices().nth(index) else {
        return (index, index);
    };
    let make = || GraphemeCursor::new(byte, text.len(), true);
    if make().is_boundary(text, 0) != Ok(false) {
        return (index, index);
    }
    let left = make().prev_boundary(text, 0).unwrap().unwrap_or(0);
    let right = make().next_boundary(text, 0).unwrap().unwrap_or(text.len());
    (
        index - text[left..byte].chars().count(),
        index + text[byte..right].chars().count(),
    )
}

fn set_index(galley: &Galley, mut cursor: Cursor, index: usize) -> Cursor {
    if index != cursor.ccursor.index {
        cursor.ccursor.index = index;
        cursor = galley.from_ccursor(cursor.ccursor);
    }
    cursor
}

/// Only resume at a pending insertion point if the input continues that
/// grapheme and the caret is still at the same visual stop.
pub(crate) fn continues(text: &str, at: usize, caret: usize, input: &str) -> bool {
    let (start, end) = bounds(text, at);
    if start == at || end != caret {
        return false;
    }
    let mut joined = slice_char_range(text, start..at).to_owned();
    let byte = joined.len();
    let Some(next) = input.chars().next() else {
        return false;
    };
    joined.push(next);
    GraphemeCursor::new(byte, joined.len(), true).is_boundary(&joined, 0) == Ok(false)
}

pub(crate) fn snap(galley: &Galley, cursor: Cursor, forward: bool) -> Cursor {
    let (start, end) = bounds(galley.text(), cursor.ccursor.index);
    set_index(galley, cursor, if forward { end } else { start })
}

/// A restored selection can refer to only part of a sequence. A collapsed
/// caret must stay collapsed, even after an edit joins two graphemes.
pub(crate) fn snap_range(galley: &Galley, range: CursorRange) -> CursorRange {
    if range.is_empty() {
        CursorRange::one(snap(galley, range.primary, true))
    } else {
        CursorRange {
            primary: snap(galley, range.primary, !range.is_sorted()),
            secondary: snap(galley, range.secondary, range.is_sorted()),
        }
    }
}

pub(crate) fn at_pos(galley: &Galley, pos: emath::Vec2) -> Cursor {
    let cursor = galley.cursor_from_pos(pos);
    let (start, end) = bounds(galley.text(), cursor.ccursor.index);
    if start == end {
        return cursor;
    }
    let left = set_index(galley, cursor, start);
    let right = set_index(galley, cursor, end);
    let mid = (galley.pos_from_cursor(&left).left() + galley.pos_from_cursor(&right).left()) * 0.5;
    if pos.x < mid {
        left
    } else {
        right
    }
}

/// The ordinary word selection groups symbols with adjacent Korean text.
/// When double-clicking an emoji, select just the cluster under the pointer.
pub(crate) fn emoji_at(galley: &Galley, cursor: Cursor, x: f32) -> Option<CursorRange> {
    let at = cursor.ccursor.index;
    let i = if x < galley.pos_from_cursor(&cursor).left() {
        at.checked_sub(1)?
    } else {
        at
    };
    let start = bounds(galley.text(), i).0;
    let end = bounds(galley.text(), i + 1).1;
    let cluster = slice_char_range(galley.text(), start..end);
    if cluster.is_empty() || !epaint::text::is_emoji(cluster) {
        return None;
    }
    Some(CursorRange::two(
        set_index(galley, cursor, start),
        set_index(galley, cursor, end),
    ))
}
