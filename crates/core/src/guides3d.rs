//! The 3D view's snapping guides: what is drawn, dragged or moved there lines up with the elements round it along the model's
//! own axes, x, y and z.
//!
//! Every element is its box ([`crate::view3d::Scene::guide_boxes`]): its two sides and its middle across x and y, its foot and
//! its top up z. A point drawn, or the box of what is moved, takes along each axis left free the nearest of those within reach;
//! of two as near, the nearer element's. The plan's own guides are [`crate::alignment`]'s.

use crate::ids::Id;
use crate::model::TOL;
use crate::view3d::P3;

/// One axis lined up: how far it moved what was given, the coordinate both share now, and the corner of the element's box it
/// came from, at that coordinate, nearest what was given.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Guide {
    pub axis: usize,
    pub by: f64,
    pub value: f64,
    pub from: P3,
    /// The element lined up with; none for a point picked before.
    pub id: Option<Id>,
}

/// What is lined up, axis by axis.
pub type Guides = [Option<Guide>; 3];

/// How near is near, mm: `reach`, how far a coordinate is from another to line up with it; `window`, how far off an element may
/// be and still lend its own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Near {
    pub reach: f64,
    pub window: f64,
}

/// The coordinates of box `b` along `axis` that line up with another's.
fn lines([lo, hi]: [P3; 2], axis: usize) -> impl Iterator<Item = f64> {
    let (a, b) = (lo[axis], hi[axis]);
    let middle = (axis < 2 && b - a > TOL).then(|| f64::midpoint(a, b));
    [Some(a), (b - a > TOL).then_some(b), middle].into_iter().flatten()
}

/// How `what`, a point (both corners alike) or the box of what is moved, lines up with `others` along the axes `free` leaves it.
pub fn align(others: impl Iterator<Item = (Option<Id>, [P3; 2])>, what: [P3; 2], free: [bool; 3], near: Near) -> Guides {
    let mut best: [Option<(f64, f64, Guide)>; 3] = [None; 3];
    if !what.iter().flatten().all(|v| v.is_finite()) || !(near.reach > 0.0 && near.window > 0.0) {
        return [None; 3];
    }
    for (id, b) in others {
        // How far the two boxes are apart along each axis.
        let gap: P3 = std::array::from_fn(|k| (b[0][k] - what[1][k]).max(what[0][k] - b[1][k]).max(0.0));
        let off = gap.iter().map(|g| g * g).sum::<f64>().sqrt();
        // One that isn't a number is no nearer than any.
        if off.is_nan() || off > near.window {
            continue;
        }
        for axis in (0..3).filter(|k| free[*k]) {
            // Only within reach of it, which most aren't: their lines aren't gone through.
            if gap[axis] > near.reach {
                continue;
            }
            for theirs in lines(b, axis) {
                for ours in lines(what, axis) {
                    let by = theirs - ours;
                    if by.is_nan() || by.abs() > near.reach {
                        continue;
                    }
                    let better = best[axis].is_none_or(|(d, o, _)| by.abs() < d - TOL || (by.abs() <= d + TOL && off < o));
                    if better {
                        let from = std::array::from_fn(|k| {
                            if k == axis { theirs } else { f64::midpoint(what[0][k], what[1][k]).clamp(b[0][k], b[1][k].max(b[0][k])) }
                        });
                        best[axis] = Some((by.abs(), off, Guide { axis, by, value: theirs, from, id }));
                    }
                }
            }
        }
    }
    best.map(|b| b.map(|(.., g)| g))
}

/// How far `guides` move what they line up.
pub fn moved(guides: &Guides) -> P3 {
    guides.map(|g| g.map_or(0.0, |g| g.by))
}

/// The guide as it is drawn: from the element it came from along the axes, one at a time and never along its own, to `to`, the
/// point lined up; each leg with the axis it runs along.
pub fn legs(g: &Guide, to: P3) -> Vec<(usize, [P3; 2])> {
    let mut at = g.from;
    let mut out = Vec::new();
    // Along the ground first, then up.
    for k in (0..3).filter(|k| *k != g.axis) {
        let mut next = at;
        next[k] = to[k];
        if (next[k] - at[k]).abs() > TOL {
            out.push((k, [at, next]));
        }
        at = next;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEAR: Near = Near { reach: 50.0, window: 20_000.0 };

    fn point(p: P3) -> [P3; 2] {
        [p, p]
    }

    #[test]
    fn a_point_lines_up_with_the_sides_and_the_middle_of_what_is_near() {
        let boxes = [(Some(1), [[0.0, 0.0, 0.0], [400.0, 400.0, 3000.0]]), (Some(2), [[5000.0, 0.0, 0.0], [5400.0, 400.0, 2800.0]])];
        let g = align(boxes.into_iter(), point([5210.0, 4010.0, 0.0]), [true, true, false], NEAR);
        // The second's middle; nothing of either is near across y.
        assert_eq!(g[0].map(|g| (g.value, g.id)), Some((5200.0, Some(2))));
        assert_eq!((g[1], g[2]), (None, None));
        assert_eq!(moved(&g), [-10.0, 0.0, 0.0]);
        let Some(x) = g[0] else { panic!("no guide") };
        assert_eq!(legs(&x, [5200.0, 4010.0, 0.0]), vec![(1, [[5200.0, 400.0, 0.0], [5200.0, 4010.0, 0.0]])]);
        // Up: the top of the nearer of the two within reach.
        let g = align(boxes.into_iter(), point([5200.0, 200.0, 2790.0]), [false, false, true], NEAR);
        assert_eq!(g[2].map(|g| (g.value, g.id)), Some((2800.0, Some(2))));
    }

    #[test]
    fn a_box_moved_lines_up_side_to_side_and_the_nearer_of_two_wins() {
        let still = [(Some(1), [[0.0; 3], [1000.0, 1000.0, 1000.0]]), (Some(2), [[0.0, 9000.0, 0.0], [1000.0, 9500.0, 1000.0]])];
        let what = [[980.0, 3000.0, 20.0], [1980.0, 4000.0, 1020.0]];
        let g = align(still.into_iter(), what, [true; 3], NEAR);
        assert_eq!(g[0].map(|g| (g.by, g.id)), Some((20.0, Some(1))));
        assert_eq!(g[2].map(|g| (g.by, g.id)), Some((-20.0, Some(1))));
        // Far off, or no number: nothing.
        assert_eq!(align(still.into_iter(), what, [true; 3], Near { window: 100.0, ..NEAR }), [None; 3]);
        assert_eq!(align(still.into_iter(), [[f64::NAN; 3]; 2], [true; 3], NEAR), [None; 3]);
        assert_eq!(align([(None, [[f64::NAN; 3]; 2])].into_iter(), what, [true; 3], NEAR), [None; 3]);
    }
}
