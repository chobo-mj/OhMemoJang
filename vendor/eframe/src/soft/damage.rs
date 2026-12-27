//! What changed between two frames of a window, so that only that part is
//! drawn and shown again.

use super::raster::PxRect;
use egui::{epaint::ClippedShape, Pos2, Rect, Shape, TextureId, Vec2};
use std::sync::Arc;

/// How far ahead a shape missing in one frame is looked for in the other.
const LOOK_AHEAD: usize = 48;
/// More separate parts than this are not worth their own pass.
const MAX_PARTS: usize = 8;

fn same(a: &ClippedShape, b: &ClippedShape) -> bool {
    a.clip_rect == b.clip_rect && same_shape(&a.shape, &b.shape)
}

fn same_shape(a: &Shape, b: &Shape) -> bool {
    match (a, b) {
        (Shape::Text(a), Shape::Text(b)) => {
            a.pos == b.pos
                && a.fallback_color == b.fallback_color
                && a.override_text_color == b.override_text_color
                && a.opacity_factor == b.opacity_factor
                && a.angle == b.angle
                && a.underline == b.underline
                // egui keeps the layout of a text from frame to frame: the
                // same one is almost always literally the same.
                && (Arc::ptr_eq(&a.galley, &b.galley)
                    || (a.galley.job == b.galley.job
                        && a.galley.rect == b.galley.rect
                        && a.galley.mesh_bounds == b.galley.mesh_bounds
                        && a.galley.pixels_per_point == b.galley.pixels_per_point
                        // A selection is painted into the rows of a copy.
                        && a.galley.rows.len() == b.galley.rows.len()
                        && (a.galley.rows.iter().zip(&b.galley.rows))
                            .all(|(a, b)| a.visuals == b.visuals)))
        }
        (Shape::Mesh(a), Shape::Mesh(b)) => Arc::ptr_eq(a, b) || a == b,
        (Shape::Vec(a), Shape::Vec(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_shape(a, b))
        }
        // Painted by the program itself: unknown.
        (Shape::Callback(_), _) | (_, Shape::Callback(_)) => false,
        (a, b) => a == b,
    }
}

/// Whether the shape shows a texture for which `changed` is true.
fn uses(shape: &Shape, changed: &impl Fn(TextureId) -> bool) -> bool {
    match shape {
        Shape::Vec(shapes) => shapes.iter().any(|s| uses(s, changed)),
        Shape::Mesh(_) | Shape::Rect(_) => changed(shape.texture_id()),
        _ => false,
    }
}

fn shape_bounds(shape: &Shape) -> Rect {
    match shape {
        Shape::Vec(shapes) => shapes
            .iter()
            .fold(Rect::NOTHING, |r, s| r.union(shape_bounds(s))),
        Shape::Text(t) => {
            // The rows know about a painted selection, the text does not.
            let own = (t.galley.rows.iter())
                .fold(t.galley.mesh_bounds, |r, row| r.union(row.visuals.mesh_bounds));
            let room = t.underline.width;
            if t.angle == 0. {
                own.translate(t.pos.to_vec2()).expand(room)
            } else {
                // Turned around its corner: anywhere within its reach.
                let reach = [
                    own.left_top(),
                    own.right_top(),
                    own.left_bottom(),
                    own.right_bottom(),
                ]
                .iter()
                .map(|p| p.to_vec2().length())
                .fold(0., f32::max);
                Rect::from_center_size(t.pos, Vec2::splat(2. * (reach + room)))
            }
        }
        shape => shape.visual_bounding_rect(),
    }
}

/// The pixels a shape can touch: its outline, one and a half pixels more for
/// smoothed edges and rounding, cut to its clip rectangle.
pub fn bounds(shape: &ClippedShape, pixels_per_point: f32, window: PxRect) -> PxRect {
    let r = shape_bounds(&shape.shape);
    if !(r.min.x <= r.max.x && r.min.y <= r.max.y) {
        return PxRect::default();
    }
    let out = |p: Pos2, by: f32| (p.to_vec2() * pixels_per_point + Vec2::splat(by)).to_pos2();
    let (min, max) = (out(r.min, -1.5).floor(), out(r.max, 1.5).ceil());
    // Casts stop at the ends of the number range, for shapes without end.
    PxRect::new(min.x as i32, min.y as i32, max.x as i32, max.y as i32).intersect(
        PxRect::from_clip(shape.clip_rect, pixels_per_point, window),
    )
}

/// Separate parts of a window, few enough to be drawn one by one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Parts(pub Vec<PxRect>);

impl Parts {
    fn add(&mut self, mut r: PxRect) {
        if r.is_empty() {
            return;
        }
        // Joined with whatever it costs little to be joined with, again and
        // again as it grows.
        let mut k = 0;
        while k < self.0.len() {
            let whole = self.0[k].union(r);
            let apart = self.0[k].area() + r.area();
            if whole.area() <= apart + apart / 3 + 4096 {
                r = whole;
                self.0.swap_remove(k);
                k = 0;
            } else {
                k += 1;
            }
        }
        if self.0.len() == MAX_PARTS {
            let (k, _) = self
                .0
                .iter()
                .enumerate()
                .min_by_key(|(_, p)| p.union(r).area() - p.area())
                .expect("there are parts");
            r = self.0.swap_remove(k).union(r);
            return self.add(r);
        }
        self.0.push(r);
    }
    pub fn area(&self) -> i64 {
        self.0.iter().map(|r| r.area()).sum()
    }
}

/// The parts of the window in which `new` looks different from `old`.
///
/// Both lists are walked side by side. Shapes found in both, in the same
/// order, leave their pixels as they were; any other shape marks its bounds.
pub fn changes(
    old: &[ClippedShape],
    new: &[ClippedShape],
    pixels_per_point: f32,
    window: PxRect,
    texture_changed: impl Fn(TextureId) -> bool,
) -> Parts {
    let mut parts = Parts::default();
    let mut mark = |s: &ClippedShape| parts.add(bounds(s, pixels_per_point, window));
    let equal = |a: &ClippedShape, b: &ClippedShape| same(a, b);
    let (mut i, mut j) = (0, 0);
    while i < old.len() && j < new.len() {
        if equal(&old[i], &new[j]) {
            if uses(&new[j].shape, &texture_changed) {
                mark(&new[j]);
            }
            i += 1;
            j += 1;
            continue;
        }
        // Where do the two meet again? The nearest of: some shapes gone,
        // some shapes new, as many replaced by others.
        let meet = (1..=LOOK_AHEAD).find_map(|k| {
            if old.get(i + k).is_some_and(|o| equal(o, &new[j])) {
                Some((k, 0))
            } else if new.get(j + k).is_some_and(|n| equal(&old[i], n)) {
                Some((0, k))
            } else if old
                .get(i + k)
                .zip(new.get(j + k))
                .is_some_and(|(o, n)| equal(o, n))
            {
                Some((k, k))
            } else {
                None
            }
        });
        let (gone, added) = meet.unwrap_or((1, 1));
        for s in &old[i..i + gone] {
            mark(s);
        }
        for s in &new[j..j + added] {
            mark(s);
        }
        i += gone;
        j += added;
    }
    for s in old[i..].iter().chain(&new[j..]) {
        mark(s);
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2, Color32, Stroke};

    const WINDOW: PxRect = PxRect::new(0, 0, 1000, 800);

    fn rect(x: f32, y: f32, color: Color32) -> ClippedShape {
        ClippedShape {
            clip_rect: Rect::from_min_size(Pos2::ZERO, vec2(1000., 800.)),
            shape: Shape::rect_filled(Rect::from_min_size(pos2(x, y), vec2(20., 10.)), 2., color),
        }
    }
    fn diff(old: &[ClippedShape], new: &[ClippedShape]) -> Vec<PxRect> {
        changes(old, new, 1., WINDOW, |_| false).0
    }

    #[test]
    fn the_same_frame_changes_nothing() {
        let a: Vec<_> = (0..200)
            .map(|k| rect(5. * k as f32, 3. * k as f32, Color32::RED))
            .collect();
        assert!(diff(&a, &a.clone()).is_empty());
        assert!(diff(&[], &[]).is_empty());
    }

    #[test]
    fn a_shape_added_removed_or_recolored_marks_only_itself() {
        let base: Vec<_> = (0..40)
            .map(|k| rect(24. * k as f32, 300., Color32::RED))
            .collect();
        let mut more = base.clone();
        more.insert(17, rect(500., 100., Color32::BLUE));
        let around = PxRect::new(498, 98, 522, 112);
        for (a, b) in [(&base, &more), (&more, &base)] {
            let d = diff(a, b);
            assert_eq!(d.len(), 1);
            assert_eq!(d[0].union(around), around, "{d:?}");
        }
        let mut other = base.clone();
        other[5] = rect(120., 300., Color32::GREEN);
        let d = diff(&base, &other);
        assert_eq!(d.len(), 1);
        assert!(d[0].x0 >= 118 && d[0].x1 <= 142, "{d:?}");
    }

    #[test]
    fn two_far_changes_stay_two_parts() {
        let base: Vec<_> = (0..30)
            .map(|k| rect(5., 25. * k as f32, Color32::RED))
            .collect();
        let mut other = base.clone();
        other[1] = rect(5., 25., Color32::GREEN);
        other[28] = rect(5., 700., Color32::GREEN);
        other[14] = rect(900., 350., Color32::GREEN);
        let d = diff(&base, &other);
        let area: i64 = d.iter().map(|r| r.area()).sum();
        assert!(d.len() >= 3 && area < 4000, "{d:?}");
    }

    #[test]
    fn a_swap_of_two_shapes_is_noticed() {
        // The order decides what is on top.
        let a = [rect(10., 10., Color32::RED), rect(20., 12., Color32::BLUE)];
        let b = [a[1].clone(), a[0].clone()];
        let d = diff(&a, &b);
        assert!(!d.is_empty());
    }

    #[test]
    fn clipping_and_endless_shapes_stay_inside_the_window() {
        let mut s = rect(0., 0., Color32::RED);
        s.shape = Shape::rect_filled(Rect::EVERYTHING, 0., Color32::RED);
        s.clip_rect = Rect::from_min_max(pos2(10., 20.), pos2(30., 60.));
        assert_eq!(bounds(&s, 2., WINDOW), PxRect::new(20, 40, 60, 120));
        s.shape = Shape::Noop;
        assert!(bounds(&s, 2., WINDOW).is_empty());
        s.shape = Shape::line_segment([pos2(12., 30.), pos2(25., 30.)], Stroke::new(1_f32, Color32::RED));
        let b = bounds(&s, 1., WINDOW);
        assert!(b.x0 <= 11 && b.x1 >= 26 && b.y0 <= 28 && b.y1 >= 32, "{b:?}");
    }

    #[test]
    fn a_new_picture_under_the_same_name_is_shown() {
        let id = TextureId::Managed(9);
        let mut mesh = egui::Mesh::with_texture(id);
        mesh.add_rect_with_uv(
            Rect::from_min_size(pos2(40., 50.), vec2(10., 10.)),
            Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
            Color32::WHITE,
        );
        let shape = ClippedShape {
            clip_rect: Rect::EVERYTHING,
            shape: Shape::mesh(mesh),
        };
        let a = [rect(1., 1., Color32::RED), shape];
        assert!(changes(&a, &a, 1., WINDOW, |t| t != id).0.len() <= 1);
        let d = changes(&a, &a, 1., WINDOW, |t| t == id).0;
        assert_eq!(d.len(), 1);
        assert!(d[0].x0 >= 38 && d[0].y1 <= 62, "{d:?}");
    }

    #[test]
    fn many_scattered_changes_are_gathered_into_a_few_parts() {
        let a: Vec<_> = (0..300)
            .map(|k| rect((k * 37 % 97) as f32 * 10., (k * 53 % 79) as f32 * 10., Color32::RED))
            .collect();
        let b: Vec<_> = (0..300)
            .map(|k| rect((k * 37 % 97) as f32 * 10., (k * 53 % 79) as f32 * 10., Color32::BLUE))
            .collect();
        let d = diff(&a, &b);
        assert!(!d.is_empty() && d.len() <= MAX_PARTS, "{}", d.len());
        for s in a.iter().chain(&b) {
            let r = bounds(s, 1., WINDOW);
            // Every pixel of every changed shape is in some part.
            for (x, y) in [(r.x0, r.y0), (r.x1 - 1, r.y1 - 1)] {
                assert!(d.iter().any(|p| x >= p.x0 && x < p.x1 && y >= p.y0 && y < p.y1));
            }
        }
    }
}
