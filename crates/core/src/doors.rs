//! Generated closed equipment for project-owned industrial door types, and the glass doors of curtain walls. Authored families keep their own geometry.
//! Pieces are the existing family representation, shared by plans, sections, 3D and IFC; Operation remains in the model.
use crate::family::{Frame, Mark, Piece, Tagged, sweep};
use crate::geom::P2;
use crate::geom::Region;
use crate::model::Operation;

pub(crate) fn pieces(operation: Operation, width: f64, height: f64, face: f64, material: &str) -> Result<Vec<Piece>, String> {
    let half = width / 2.0;
    let mut boxes = Vec::new();
    match operation {
        Operation::Sectional => {
            // Roughly 600 mm panels; bound the derived mesh even for the largest permitted type.
            let n = (height / 600.0).round().clamp(1.0, 256.0) as usize;
            let each = height / n as f64;
            let gap = (each * 0.02).min(5.0);
            for i in 0..n {
                boxes.push(((-half - 40.0, half + 40.0), (face + 20.0, face + 65.0), (i as f64 * each + gap, (i + 1) as f64 * each - gap)));
            }
            for along in [(-half - 100.0, -half - 40.0), (half + 40.0, half + 100.0)] {
                boxes.push((along, (face, face + 80.0), (0.0, height + 100.0)));
                boxes.push((along, (face + 80.0, face + 80.0 + height), (height + 50.0, height + 100.0)));
            }
        }
        Operation::Roller => {
            boxes.push(((-half - 30.0, half + 30.0), (face + 30.0, face + 45.0), (0.0, height)));
            for along in [(-half - 100.0, -half - 30.0), (half + 30.0, half + 100.0)] {
                boxes.push((along, (face, face + 80.0), (0.0, height)));
            }
            boxes.push(((-half - 100.0, half + 100.0), (face, face + 450.0), (height, height + 450.0)));
        }
        _ => {}
    }
    boxes.into_iter().map(|b| boxed(b, material)).collect()
}

/// How far a box reaches along the wall, across it and up.
type Reach = ((f64, f64), (f64, f64), (f64, f64));

fn boxed(((a, b), (c, d), (bottom, top)): Reach, material: &str) -> Result<Piece, String> {
    let outline = vec![P2(a, c), P2(b, c), P2(b, d), P2(a, d)];
    let (tris, caps) = sweep(&[Region { outer: outline.clone(), holes: Vec::new() }], bottom, top, &Frame::LEVEL)?;
    Ok(Piece { tris, caps, outline, holes: Vec::new(), bottom, top, material: material.into(), round: false, vis: None })
}

/// How deep a glass door's leaf is, mm, and how wide its stiles and its top rail are; its bottom rail is twice that.
const LEAF: f64 = 45.0;
const STILE: f64 = 60.0;
/// What is left round a leaf so it moves.
const GAP: f64 = 4.0;

/// A glass door `size` wide and high standing on the plane `across` from the middle of its wall, closed, in `frame` and `pane`:
/// its leaves' pieces, and what a plan draws of how it opens. Its hinge is toward the wall's start and it opens to the wall's left
/// until it is flipped.
pub(crate) fn glass(
    operation: Operation,
    (width, height): (f64, f64),
    across: f64,
    frame: &str,
    pane: &str,
) -> Result<(Vec<Piece>, Vec<Tagged>), String> {
    let half = width / 2.0;
    let mut out = Vec::new();
    // A leaf between `a` and `b` along the wall, its middle `off` from the plane, with a pull bar at each of `pulls`.
    let mut leaf = |a: f64, b: f64, off: f64, pulls: &[f64]| -> Result<(), String> {
        let (a, b, bottom, top) = (a + GAP / 2.0, b - GAP / 2.0, GAP, height - GAP);
        let stile = STILE.min((b - a) / 4.0).min((top - bottom) / 8.0);
        if stile <= 0.0 {
            return Ok(());
        }
        let (y, thin) = (across + off, 6.0);
        let deep = (y - LEAF / 2.0, y + LEAF / 2.0);
        for piece in [
            ((a, a + stile), deep, (bottom, top)),
            ((b - stile, b), deep, (bottom, top)),
            ((a + stile, b - stile), deep, (bottom, bottom + 2.0 * stile)),
            ((a + stile, b - stile), deep, (top - stile, top)),
        ] {
            out.push(boxed(piece, frame)?);
        }
        out.push(boxed(((a + stile, b - stile), (y - thin, y + thin), (bottom + 2.0 * stile, top - stile)), pane)?);
        // A pull bar on each side, centred where a hand is, or in the middle of a low door.
        let (hand, reach) = ((height / 2.0).min(1050.0), (height / 6.0).min(300.0));
        for x in pulls {
            for side in [-1.0, 1.0] {
                let from = y + side * (LEAF / 2.0 + 20.0);
                let to = from + side * 25.0;
                out.push(boxed(((x - 12.5, x + 12.5), (from.min(to), from.max(to)), (hand - reach, hand + reach)), frame)?);
            }
        }
        Ok(())
    };
    let grip = STILE / 2.0;
    let mut marks: Vec<Tagged> = Vec::new();
    let mut mark = |pts: Vec<P2>| marks.push((Mark::Line(pts), Some("dooropening"), None));
    // A leaf `long` hinged at `x`, swinging open square to the wall from the side `way` along it.
    let mut swing = |x: f64, long: f64, way: f64| {
        let pivot = P2(x, across + LEAF / 2.0);
        mark(vec![pivot, pivot + P2(0.0, long)]);
        let step = std::f64::consts::FRAC_PI_2 / 24.0;
        mark((0..=24).map(|i| f64::from(i) * step).map(|t| pivot + P2(way * long * t.sin(), long * t.cos())).collect());
    };
    match operation {
        Operation::DoubleSwing => {
            leaf(-half, 0.0, 0.0, &[-grip - GAP])?;
            leaf(0.0, half, 0.0, &[grip + GAP])?;
            swing(-half, half, 1.0);
            swing(half, half, -1.0);
        }
        Operation::Sliding | Operation::Folding => {
            // A fixed leaf, and one before it that slides over it, the two meeting at the middle.
            leaf(-half, STILE / 2.0, -LEAF / 2.0 - 2.0, &[])?;
            leaf(-STILE / 2.0, half, LEAF / 2.0 + 2.0, &[half - grip - GAP])?;
            slide(&mut mark, across + LEAF + 60.0, half / 2.0, -half / 2.0, half / 8.0);
        }
        Operation::DoubleSliding => {
            let quarter = half / 2.0;
            leaf(-half, -quarter + STILE / 2.0, -LEAF / 2.0 - 2.0, &[])?;
            leaf(quarter - STILE / 2.0, half, -LEAF / 2.0 - 2.0, &[])?;
            leaf(-quarter - STILE / 2.0, 0.0, LEAF / 2.0 + 2.0, &[-grip - GAP])?;
            leaf(0.0, quarter + STILE / 2.0, LEAF / 2.0 + 2.0, &[grip + GAP])?;
            slide(&mut mark, across + LEAF + 60.0, -quarter / 2.0, -half + quarter / 2.0, quarter / 4.0);
            slide(&mut mark, across + LEAF + 60.0, quarter / 2.0, half - quarter / 2.0, quarter / 4.0);
        }
        Operation::Fixed => leaf(-half, half, 0.0, &[])?,
        _ => {
            leaf(-half, half, 0.0, &[half - grip - GAP])?;
            swing(-half, width, 1.0);
        }
    }
    Ok((out, marks))
}

/// The arrow a plan draws beside a leaf that slides from `from` to `to` along the wall.
fn slide(mark: &mut dyn FnMut(Vec<P2>), y: f64, from: f64, to: f64, head: f64) {
    let (tip, back) = (P2(to, y), head.min(120.0) * (from - to).signum());
    mark(vec![P2(from, y), tip]);
    mark(vec![tip + P2(back, back.abs() / 3.0), tip, tip + P2(back, -back.abs() / 3.0)]);
}
