//! OhMemoJang: the parts of a window without a Windows frame that Windows should still treat as
//! parts of one. The program keeps them with the window (`SetPropW`, `src/win_style.rs`):
//!
//! * `OhMemoJang.ResizeEdges`: how many pixels from its edges the window can be resized.
//! * `OhMemoJang.FixedEdges`: the sides that stay where they are (1 left, 2 top, 4 right,
//!   8 bottom).
//! * `OhMemoJang.MaximizeButton`: where the program draws its maximize button, as four 16-bit
//!   numbers (left, top, right, bottom in client pixels).

use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetPropW, GetWindowRect, IsZoomed, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTLEFT, HTMAXBUTTON,
    HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT,
};

unsafe fn property(window: HWND, name: &str) -> isize {
    let name: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    unsafe { GetPropW(window, name.as_ptr()) as isize }
}

/// The part of the frame at `point` (on the screen), if the program told of any.
pub(crate) unsafe fn hit_test(window: HWND, point: (i32, i32)) -> Option<u32> {
    let edges = unsafe { property(window, "OhMemoJang.ResizeEdges") } as i32;
    if edges > 0 && unsafe { IsZoomed(window) } == 0 {
        let mut r: RECT = unsafe { std::mem::zeroed() };
        if unsafe { GetWindowRect(window, &mut r) } != 0 {
            let fixed = unsafe { property(window, "OhMemoJang.FixedEdges") } as u8;
            let rect = (r.left, r.top, r.right, r.bottom);
            if let Some(edge) = edge_at(rect, point, edges, fixed) {
                return Some(edge);
            }
        }
    }
    let button = unsafe { property(window, "OhMemoJang.MaximizeButton") } as u64;
    if button != 0 {
        let mut p = POINT { x: point.0, y: point.1 };
        unsafe { ScreenToClient(window, &mut p) };
        if in_button(button, p.x, p.y) {
            return Some(HTMAXBUTTON);
        }
    }
    None
}

fn in_button(packed: u64, x: i32, y: i32) -> bool {
    let part = |k: u32| ((packed >> (48 - 16 * k)) & 0xffff) as i32;
    x >= part(0) && x < part(2) && y >= part(1) && y < part(3)
}

fn edge_at(
    (left, top, right, bottom): (i32, i32, i32, i32),
    (x, y): (i32, i32),
    edge: i32,
    fixed: u8,
) -> Option<u32> {
    if x < left || x >= right || y < top || y >= bottom {
        return None;
    }
    // Corners reach a little further: they are hard to hit otherwise.
    let corner = 2 * edge;
    let across = |reach: i32| {
        (x - left < reach && fixed & 1 == 0, right - 1 - x < reach && fixed & 4 == 0)
    };
    let along = |reach: i32| {
        (y - top < reach && fixed & 2 == 0, bottom - 1 - y < reach && fixed & 8 == 0)
    };
    let ((l, r), (t, b)) = (across(edge), along(edge));
    if !(l || r || t || b) {
        return None;
    }
    let ((cl, cr), (ct, cb)) = (across(corner), along(corner));
    Some(match (cl, cr, ct, cb) {
        (true, _, true, _) => HTTOPLEFT,
        (_, true, true, _) => HTTOPRIGHT,
        (true, _, _, true) => HTBOTTOMLEFT,
        (_, true, _, true) => HTBOTTOMRIGHT,
        _ if l => HTLEFT,
        _ if r => HTRIGHT,
        _ if t => HTTOP,
        _ => HTBOTTOM,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_and_corners_are_told_apart() {
        let w = (100, 200, 500, 600);
        let at = |x, y| edge_at(w, (x, y), 6, 0);
        assert_eq!(at(102, 400), Some(HTLEFT));
        assert_eq!(at(499, 400), Some(HTRIGHT));
        assert_eq!(at(300, 200), Some(HTTOP));
        assert_eq!(at(300, 595), Some(HTBOTTOM));
        assert_eq!(at(101, 209), Some(HTTOPLEFT));
        assert_eq!(at(490, 201), Some(HTTOPRIGHT));
        assert_eq!(at(108, 598), Some(HTBOTTOMLEFT));
        assert_eq!(at(499, 590), Some(HTBOTTOMRIGHT));
        assert_eq!(at(300, 400), None);
        assert_eq!(at(109, 209), None, "inside, though near a corner");
        assert_eq!(at(500, 400), None, "already outside");
        // Held at its left side, as high as the screen.
        let at = |x, y| edge_at(w, (x, y), 6, 1 | 2 | 8);
        assert_eq!(at(102, 400), None);
        assert_eq!(at(101, 209), None);
        assert_eq!(at(495, 201), Some(HTRIGHT));
    }

    #[test]
    fn the_button_is_unpacked_as_it_was_packed() {
        let packed = [40u64, 0, 86, 34].iter().fold(0, |all, v| (all << 16) | v);
        assert!(in_button(packed, 40, 0));
        assert!(in_button(packed, 85, 33));
        assert!(!in_button(packed, 86, 10));
        assert!(!in_button(packed, 39, 10));
    }
}
