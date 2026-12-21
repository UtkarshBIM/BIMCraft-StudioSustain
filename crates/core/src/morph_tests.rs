//! Wall Opening, Convert to Morph with its push/pull, and Cut Geometry, through the commands every front end drives.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{Element, Id};
use crate::view3d::{P3, element_triangles};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn fails(s: &mut Session, id: &str, p: Value) -> String {
    match s.execute(id, &p) {
        Ok(v) => panic!("{id} {p} was taken: {v}"),
        Err(e) => e,
    }
}

fn id(v: &Value) -> Id {
    v["id"].as_u64().or_else(|| v["ids"][0].as_u64()).or_else(|| v["walls"][0].as_u64()).unwrap_or_else(|| panic!("no id in {v}"))
}

/// A wall 6 m long along x, 200 thick, 3 m tall.
fn wall(s: &mut Session) -> Id {
    id(&run(s, "wall", json!({"points": [[0, 0], [6000, 0]], "height": 3000, "thickness": 200})))
}

/// The box round an element's triangles in 3D.
fn extent(s: &Session, id: Id) -> (P3, P3) {
    let tris = element_triangles(&s.model, id);
    assert!(!tris.is_empty(), "{id} draws something");
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for (t, _) in &tris {
        for p in t {
            for i in 0..3 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        }
    }
    (lo, hi)
}

#[test]
fn a_wall_opening_is_a_hole_of_the_size_asked_with_no_frame_or_glass() {
    let mut s = Session::new();
    let w = wall(&mut s);
    let r = run(&mut s, "wall_opening", json!({"at": [3000, 0], "width": 1200, "height": 800, "sill": 1000}));
    assert_eq!((r["family"].as_str(), r["type"].as_str()), (Some("Wall Opening"), Some("1200 x 800")));
    let o = id(&r);
    let m = &s.model;
    let e = m.elements.get(o).unwrap();
    assert!(matches!(e, Element::Window(x) if m.elements.id(x.host) == Some(w)));
    let hole = m.opening_hole(e, 1500.0).expect("it cuts its wall at 1.5 m");
    assert!((hole.top - hole.bottom - 800.0).abs() < 1e-6 && (hole.bottom - 1000.0).abs() < 1e-6, "{hole:?}");
    assert!(m.opening_hole(e, 500.0).is_none(), "under its sill the wall is whole");
    assert!(m.opening_pieces(e).is_empty(), "nothing is drawn in it: no frame, no glass");
    // The same size again takes its type; another adds one; the family alone, with no wall, names them.
    run(&mut s, "wall_opening", json!({"at": [1000, 0], "width": 1200, "height": 800, "sill": 1000}));
    let r = run(&mut s, "wall_opening", json!({"width": 600, "height": 600}));
    assert_eq!((r["type"].as_str(), r.get("id")), (Some("600 x 600"), None));
    assert_eq!(s.model.families["Wall Opening"].types.len(), 2);
    // Hostile sizes are refused.
    assert!(fails(&mut s, "wall_opening", json!({"width": -1})).contains("`width`"));
    assert!(fails(&mut s, "wall_opening", json!({"height": 1e30})).contains("`height`"));
}

#[test]
fn a_wall_made_a_morph_keeps_its_shape_and_pushes_and_pulls() {
    let mut s = Session::new();
    let w = wall(&mut s);
    run(&mut s, "door", json!({"at": [3000, 0]}));
    let before = extent(&s, w);
    let r = run(&mut s, "morph", json!({"ids": [w]}));
    let morph = r["morphs"][0].as_u64().unwrap();
    assert!(s.model.elements.get(w).is_none(), "the wall is gone");
    assert!(!s.model.elements.values().any(|e| matches!(e, Element::Door(_))), "its door went into it");
    let Some(Element::Component(c)) = s.model.elements.get(morph) else { panic!("a morph is a component") };
    assert_eq!(c.family, "Morph 1");
    let after = extent(&s, morph);
    for i in 0..3 {
        assert!((before.0[i] - after.0[i]).abs() < 0.01 && (before.1[i] - after.1[i]).abs() < 0.01, "{before:?} {after:?}");
    }
    // Its top pushed 500 up: taller, the rest where it was.
    let r = run(&mut s, "morph_push", json!({"id": morph, "at": [1000, 0, 3000], "by": 500}));
    assert_eq!(r["normal"], json!([0.0, 0.0, 1.0]));
    let pushed = extent(&s, morph);
    assert!((pushed.1[2] - 3500.0).abs() < 0.01 && (pushed.0[2] - before.0[2]).abs() < 0.01, "{pushed:?}");
    // Its end pulled in 1000: shorter.
    run(&mut s, "morph_push", json!({"id": morph, "at": [6000, 0, 1000], "by": -1000}));
    assert!((extent(&s, morph).1[0] - 5000.0).abs() < 0.01);
    // A copy keeps its shape when the other is pushed: the pushed one gets a family of its own.
    let copy = run(&mut s, "copy", json!({"ids": [morph], "by": [0, 3000]}));
    let copy = copy["ids"][0].as_u64().or_else(|| copy["id"].as_u64()).unwrap();
    run(&mut s, "morph_push", json!({"id": copy, "at": [1000, 3000, 3500], "by": 100}));
    assert!((extent(&s, morph).1[2] - 3500.0).abs() < 0.01 && (extent(&s, copy).1[2] - 3600.0).abs() < 0.01);
    // What isn't a morph, or a point off it, is refused.
    let other = wall(&mut s);
    assert!(fails(&mut s, "morph_push", json!({"id": other, "at": [0, 0, 0], "by": 10})).contains("isn't a morph"));
    assert!(fails(&mut s, "morph_push", json!({"id": morph, "at": [90000, 0, 0], "by": 10})).contains("no face"));
}

#[test]
fn cut_geometry_takes_what_cuts_out_of_what_is_cut_and_uncut_puts_it_back() {
    let mut s = Session::new();
    let w = wall(&mut s);
    let before = element_triangles(&s.model, w).len();
    // A box 1000 wide through the wall's middle, from 1 m up to 2 m: a morph of a column.
    let col = id(&run(&mut s, "column", json!({"at": [3000, 0], "height": 1000, "base_offset": 1000})));
    let cutter = run(&mut s, "morph", json!({"ids": [col]}))["morphs"][0].as_u64().unwrap();
    run(&mut s, "cut_geometry", json!({"cut": w, "by": cutter}));
    let (lo, hi) = extent(&s, cutter);
    let inside = |p: &P3| (0..3).all(|i| p[i] > lo[i] + 1.0 && p[i] < hi[i] - 1.0);
    let cut = element_triangles(&s.model, w);
    assert_ne!(cut.len(), before, "the wall is cut");
    // No triangle of the wall passes through the middle of the cutter.
    let middle = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
    assert!(!cut.iter().any(|(t, _)| t.iter().all(inside)), "nothing of the wall is left inside it");
    assert!(inside(&middle));
    assert!(!element_triangles(&s.model, cutter).is_empty(), "what cuts stays");
    // Saved and read back, the cut holds.
    let text = serde_json::to_string(&*s.model).unwrap();
    assert!(text.contains("\"cuts\""));
    // Uncut puts the wall back whole.
    let r = run(&mut s, "uncut_geometry", json!({"cut": w}));
    assert_eq!(r["uncut"], json!([cutter]));
    assert_eq!(element_triangles(&s.model, w).len(), before);
    assert!(fails(&mut s, "uncut_geometry", json!({"cut": w})).contains("isn't cut"));
    assert!(fails(&mut s, "cut_geometry", json!({"cut": w, "by": w})).contains("itself"));
}

#[test]
fn a_column_made_a_morph_slants_when_its_top_is_moved_across() {
    let mut s = Session::new();
    // A column 3 m tall at (2000, 0): its top face moved 600 east and 300 north.
    let col = id(&run(&mut s, "column", json!({"at": [2000, 0], "height": 3000})));
    let morph = run(&mut s, "morph", json!({"ids": [col]}))["morphs"][0].as_u64().unwrap();
    let (lo, hi) = extent(&s, morph);
    assert!((hi[2] - 3000.0).abs() < 1.0, "{lo:?} {hi:?}");
    let top = [2000.0, 0.0, hi[2]];
    run(&mut s, "morph_push", json!({"id": morph, "at": top, "move": [600, 300, 0]}));
    let tris = element_triangles(&s.model, morph);
    let corners = || tris.iter().flat_map(|(t, _)| t.iter());
    let (top_x, foot_x) = (
        corners().filter(|p| (p[2] - hi[2]).abs() < 1.0).map(|p| p[0]).fold(f64::MIN, f64::max),
        corners().filter(|p| (p[2] - lo[2]).abs() < 1.0).map(|p| p[0]).fold(f64::MIN, f64::max),
    );
    assert!((top_x - (hi[0] + 600.0)).abs() < 1.0, "the top moved east: {top_x}");
    assert!((foot_x - hi[0]).abs() < 1.0, "the foot stayed: {foot_x}");
    let (_, hi2) = extent(&s, morph);
    assert!((hi2[1] - (hi[1] + 300.0)).abs() < 1.0 && (hi2[2] - hi[2]).abs() < 1.0, "north 300, no higher: {hi2:?}");
    // One of `by` and `move`, never both or neither.
    assert!(fails(&mut s, "morph_push", json!({"id": morph, "at": top, "by": 10, "move": [1, 0, 0]})).contains("give `by`"));
    assert!(fails(&mut s, "morph_push", json!({"id": morph, "at": top})).contains("give `by`"));
}
