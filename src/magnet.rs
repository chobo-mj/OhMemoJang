//! Folded memo windows (title lines and color boxes) snap to each other's
//! edges while one of them is dragged, like magnets.

/// Default snap distance (points).
pub const SNAP: f32 = 12.;
/// The range the snap distance can be set in (points).
pub const SNAP_MIN: f32 = 4.;
pub const SNAP_MAX: f32 = 40.;

/// A screen rectangle in physical pixels: left, top, right, bottom.
pub type Px = [i32; 4];

/// `moving` shifted, by at most `reach` px on each axis, so that one of its
/// edges meets an edge of a rectangle of `others` it is near: side by side
/// (left to right, top to bottom) or lined up (left with left, top with top).
/// On each axis the shortest such shift wins; with none in reach that axis
/// stays as it is.
pub fn snap(moving: Px, others: &[Px], reach: i32) -> Px {
    fn closer(best: &mut Option<i32>, d: i32, reach: i32) {
        if d.abs() <= reach && best.is_none_or(|b| d.abs() < b.abs()) {
            *best = Some(d);
        }
    }
    let [l, t, r, b] = moving;
    let (mut dx, mut dy) = (None, None);
    for &[ol, ot, or, ob] in others {
        // Only a window this one touches or nearly touches pulls it.
        let near = l <= or + reach && r >= ol - reach && t <= ob + reach && b >= ot - reach;
        if !near {
            continue;
        }
        for d in [or - l, ol - r, ol - l, or - r] {
            closer(&mut dx, d, reach);
        }
        for d in [ob - t, ot - b, ot - t, ob - b] {
            closer(&mut dy, d, reach);
        }
    }
    let (dx, dy) = (dx.unwrap_or(0), dy.unwrap_or(0));
    [l + dx, t + dy, r + dx, b + dy]
}

/// Turn the magnets on or off and set their reach (points). Cheap: called
/// every frame.
pub fn configure(on: bool, reach: f32) {
    #[cfg(windows)]
    imp::configure(on, reach);
    #[cfg(not(windows))]
    let _ = (on, reach);
}

/// Says whether the window `hwnd` is folded (a title line or a color box)
/// now. A folded window is pulled to the other folded windows while it is
/// dragged, and pulls them.
pub fn track(hwnd: isize, folded: bool) {
    #[cfg(windows)]
    imp::track(hwnd, folded);
    #[cfg(not(windows))]
    let _ = (hwnd, folded);
}

/// Where the window `hwnd`, dragged to `at` (its left top corner, in
/// pixels), goes: onto the edge of another folded memo that is near, if it is
/// folded itself and the magnets are on.
pub fn pull(hwnd: isize, at: eframe::egui::Pos2) -> eframe::egui::Pos2 {
    #[cfg(windows)]
    return imp::pull(hwnd, at);
    #[cfg(not(windows))]
    {
        let _ = hwnd;
        at
    }
}

#[cfg(windows)]
mod imp {
    use super::Px;
    use eframe::egui::Pos2;
    use std::sync::Mutex;

    struct Magnets {
        on: bool,
        reach: f32,
        /// Folded windows now.
        folded: Vec<isize>,
    }
    static STATE: Mutex<Magnets> = Mutex::new(Magnets {
        on: true,
        reach: super::SNAP,
        folded: Vec::new(),
    });

    fn state() -> std::sync::MutexGuard<'static, Magnets> {
        STATE.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn configure(on: bool, reach: f32) {
        let mut s = state();
        s.on = on;
        s.reach = reach.clamp(super::SNAP_MIN, super::SNAP_MAX);
    }

    pub fn track(hwnd: isize, folded: bool) {
        let mut s = state();
        let listed = s.folded.contains(&hwnd);
        if folded && !listed && hwnd != 0 {
            s.folded.push(hwnd);
        } else if !folded && listed {
            s.folded.retain(|&h| h != hwnd);
        }
    }

    pub fn pull(hwnd: isize, at: Pos2) -> Pos2 {
        let (others, reach) = {
            let mut s = state();
            s.folded.retain(|&h| crate::win_style::alive(h));
            if !s.on || !s.folded.contains(&hwnd) {
                return at;
            }
            let others: Vec<isize> = s.folded.iter().copied().filter(|&h| h != hwnd).collect();
            (others, s.reach)
        };
        let px = |r: eframe::egui::Rect| -> Px {
            [r.min.x, r.min.y, r.max.x, r.max.y].map(|v| v.round() as i32)
        };
        let Some(size) = crate::win_style::rect_of(hwnd).map(|r| r.size()) else {
            return at;
        };
        let others: Vec<Px> = others
            .into_iter()
            .filter_map(|h| crate::win_style::rect_of(h).map(px))
            .collect();
        let reach = (reach * crate::win_style::scale_of(hwnd)).round() as i32;
        let moving = px(eframe::egui::Rect::from_min_size(at, size));
        let [x, y, ..] = super::snap(moving, &others, reach);
        Pos2::new(x as f32, y as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_line_dropped_near_another_lines_up_beneath_it() {
        let other = [100, 100, 400, 144];
        // 10 px below and 7 px to the right: sits right under it, edges lined up.
        assert_eq!(
            snap([107, 154, 407, 198], &[other], 12),
            [100, 144, 400, 188]
        );
        // Beside it, a little lower: joins its right edge, tops lined up.
        assert_eq!(
            snap([409, 105, 457, 153], &[other], 12),
            [400, 100, 448, 148]
        );
    }
    #[test]
    fn nothing_moves_out_of_reach_or_far_away_on_the_other_axis() {
        let other = [100, 100, 400, 144];
        // 13 px below with a 12 px reach.
        assert_eq!(
            snap([100, 157, 400, 201], &[other], 12),
            [100, 157, 400, 201]
        );
        // Its left edge is near the other's right edge, but it is far below.
        assert_eq!(
            snap([405, 400, 453, 448], &[other], 12),
            [405, 400, 453, 448]
        );
        assert_eq!(snap([1, 2, 3, 4], &[], 12), [1, 2, 3, 4]);
    }
    #[test]
    fn the_nearest_edge_wins_on_each_axis() {
        let a = [0, 0, 100, 40];
        let b = [0, 60, 100, 100];
        // Between the two: 5 px from a's bottom, 8 px from b's top.
        assert_eq!(snap([3, 45, 103, 52], &[a, b], 12), [0, 40, 100, 47]);
    }
}
