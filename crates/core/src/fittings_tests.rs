//! Fittings placed as pipes, ducts and cable trays are drawn, each sized from the runs it joins.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::family::Category;
use crate::model::{Element, Id};
use crate::view3d::element_triangles;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn ids(v: &Value, key: &str) -> Vec<Id> {
    v[key].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default()
}

/// The family of fitting `id`, and its category.
fn fitting(s: &Session, id: Id) -> (String, Category) {
    let Some(Element::Component(c)) = s.model.elements.get(id) else { panic!("{id} is no component") };
    let f = &s.model.families[&c.family];
    (c.family.clone(), f.category)
}

fn ends(s: &Session, id: Id) -> ([f64; 2], [f64; 2]) {
    let r = s.model.elements.get(id).and_then(Element::run).unwrap_or_else(|| panic!("{id} is no run"));
    ([r.start.0, r.start.1], [r.end.0, r.end.1])
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.05
}

/// The box round an element's triangles in 3D.
fn extent(s: &Session, id: Id) -> ([f64; 3], [f64; 3]) {
    let tris = element_triangles(&s.model, id);
    assert!(!tris.is_empty(), "{id} draws something");
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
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
fn a_pipe_drawn_round_a_corner_gets_an_elbow_of_its_diameter_and_the_network_runs_through_it() {
    let mut s = Session::new();
    let v = run(&mut s, "pipe", json!({"points": [[0, 0], [4000, 0], [4000, 3000]], "diameter": 150, "offset": 2700, "fittings": true}));
    let (pipes, fittings) = (ids(&v, "ids"), ids(&v, "fittings"));
    assert_eq!((pipes.len(), fittings.len()), (2, 1), "{v}");
    let (name, category) = fitting(&s, fittings[0]);
    assert_eq!(category, Category::PipeFitting);
    assert!(name.contains("Ø150") && name.contains("90°"), "{name}");
    // A long radius elbow, one and a half diameters: each pipe is cut back 225 mm from the corner.
    let (_, first_end) = ends(&s, pipes[0]);
    let (second_start, _) = ends(&s, pipes[1]);
    assert!(close(first_end[0], 3775.0) && close(second_start[1], 225.0), "{first_end:?} {second_start:?}");
    // It fills the corner: 75 out past the corner each way, at the pipes' height.
    let (lo, hi) = extent(&s, fittings[0]);
    assert!(close(hi[0], 4075.0) && close(lo[1], -75.0), "{lo:?} {hi:?}");
    assert!(close(lo[2], 2625.0) && close(hi[2], 2775.0), "{lo:?} {hi:?}");
    // Its connectors join the two pipes: one group, two open ends.
    let n = run(&mut s, "network", json!({}));
    assert_eq!(n["groups"].as_array().map(Vec::len), Some(1), "{n}");
    assert_eq!(n["open"].as_array().map(Vec::len), Some(2), "{n}");
}

#[test]
fn a_duct_going_on_in_a_smaller_size_gets_a_transition_from_the_one_to_the_other() {
    let mut s = Session::new();
    let a = ids(&run(&mut s, "duct", json!({"points": [[0, 0], [4000, 0]], "type": "Rectangular 600 x 400", "offset": 3000})), "ids");
    let v =
        run(&mut s, "duct", json!({"points": [[4000, 0], [8000, 0]], "type": "Rectangular 400 x 300", "offset": 3000, "fittings": true}));
    let fittings = ids(&v, "fittings");
    assert_eq!(fittings.len(), 1, "{v}");
    let (name, category) = fitting(&s, fittings[0]);
    assert_eq!(category, Category::DuctFitting);
    assert_eq!(name, "Duct Transition 600 x 400 - 400 x 300");
    // Its sides taper at 15°: 200 narrower takes 373 mm, half on each duct.
    let half = 100.0 / 15f64.to_radians().tan() / 2.0;
    assert!(close(ends(&s, a[0]).1[0], 4000.0 - half), "{:?}", ends(&s, a[0]));
    let (lo, hi) = extent(&s, fittings[0]);
    assert!(close(hi[1] - lo[1], 600.0) && close(hi[2] - lo[2], 400.0), "the big end: {lo:?} {hi:?}");
}

#[test]
fn a_rectangular_duct_turning_gets_an_elbow_of_its_width_and_depth() {
    let mut s = Session::new();
    let v = run(
        &mut s,
        "duct",
        json!({"points": [[0, 0], [5000, 0], [5000, -4000]], "type": "Rectangular 600 x 400", "offset": 3000, "fittings": true}),
    );
    let fittings = ids(&v, "fittings");
    assert_eq!(fittings.len(), 1, "{v}");
    let (name, _) = fitting(&s, fittings[0]);
    assert!(name.starts_with("Duct Elbow 600 x 400 × 90°"), "{name}");
    // Turning right, it reaches out 300 past the corner and its depth stays upright.
    let (lo, hi) = extent(&s, fittings[0]);
    assert!(close(hi[0], 5300.0) && close(hi[1], 300.0), "{lo:?} {hi:?}");
    assert!(close(hi[2] - lo[2], 400.0), "{lo:?} {hi:?}");
}

#[test]
fn a_cable_tray_ending_on_another_gets_a_tee_and_the_other_is_split_there() {
    let mut s = Session::new();
    let main =
        ids(&run(&mut s, "cable_tray", json!({"points": [[0, 0], [6000, 0]], "type": "Perforated 300 x 100", "offset": 2800})), "ids");
    let v = run(
        &mut s,
        "cable_tray",
        json!({"points": [[3000, 3000], [3000, 0]], "type": "Perforated 200 x 50", "offset": 2800, "fittings": true}),
    );
    let fittings = ids(&v, "fittings");
    assert_eq!(fittings.len(), 1, "{v}");
    let (name, category) = fitting(&s, fittings[0]);
    assert_eq!(category, Category::CableTrayFitting);
    assert!(name.starts_with("Cable Tray Tee 300 x 100 - 200 x 50"), "{name}");
    let trays = s.model.elements.iter().filter(|(_, e)| e.category() == "cabletray").count();
    assert_eq!(trays, 3, "the main split in two at the tee, and the branch");
    let (_, end) = ends(&s, main[0]);
    assert!(end[0] < 3000.0 - 100.0, "the main's first part stops short of the tee: {end:?}");
    let (_, branch_end) = ends(&s, ids(&v, "ids")[0]);
    assert!(branch_end[1] > 150.0 && close(branch_end[0], 3000.0), "the branch stops at the tee's side: {branch_end:?}");
}

#[test]
fn a_sloped_pipe_turning_gets_an_elbow_tilted_with_it() {
    let mut s = Session::new();
    let v = run(
        &mut s,
        "pipe",
        json!({"points": [[0, 0], [4000, 0], [4000, 3000]], "diameter": 110, "offset": 0, "slope": 2, "fittings": true}),
    );
    let fittings = ids(&v, "fittings");
    assert_eq!(fittings.len(), 1, "{v}");
    let Some(Element::Component(c)) = s.model.elements.get(fittings[0]) else { panic!("no elbow") };
    assert!(c.tilt.is_some(), "it leans with the falling pipes");
    let (lo, hi) = extent(&s, fittings[0]);
    // At the corner the pipes are 80 down; the elbow's middle is about there.
    assert!(((lo[2] + hi[2]) / 2.0 + 80.0).abs() < 10.0, "{lo:?} {hi:?}");
}

#[test]
fn fittings_are_placed_on_runs_drawn_without_them_and_refused_on_anything_else() {
    let mut s = Session::new();
    let v = run(&mut s, "pipe", json!({"points": [[0, 0], [3000, 0], [3000, 2000]], "diameter": 50, "offset": 2500}));
    assert!(v.get("fittings").is_none(), "none unless asked: {v}");
    let pipes = ids(&v, "ids");
    let f = run(&mut s, "fittings", json!({"ids": pipes}));
    assert_eq!(ids(&f, "fittings").len(), 1, "{f}");
    // Done again, the pipes no longer meet: nothing more.
    let again = run(&mut s, "fittings", json!({"ids": pipes}));
    assert!(ids(&again, "fittings").is_empty(), "{again}");
    let wall = ids(&run(&mut s, "wall", json!({"points": [[0, 5000], [4000, 5000]]})), "ids");
    let e = s.execute("fittings", &json!({"ids": wall})).expect_err("a wall takes no fittings");
    assert!(e.contains("not a pipe"), "{e}");
}

#[test]
fn a_pipe_too_short_for_an_elbow_gets_none_and_says_why() {
    let mut s = Session::new();
    let v = run(&mut s, "pipe", json!({"points": [[0, 0], [100, 0], [100, 3000]], "diameter": 150, "fittings": true}));
    assert!(ids(&v, "fittings").is_empty(), "{v}");
    assert!(v["notes"][0].as_str().is_some_and(|n| n.contains("too short")), "{v}");
}

#[test]
fn fittings_are_drawn_in_plan_where_their_runs_are() {
    let mut s = Session::new();
    let level = s.model.levels().first().map(|(id, _)| *id).expect("a level");
    let mut drawn = Vec::new();
    for (command, p) in [
        ("pipe", json!({"points": [[0, 0], [4000, 0], [4000, 3000]], "diameter": 150, "offset": 1000, "fittings": true})),
        ("duct", json!({"points": [[0, 5000], [4000, 5000], [4000, 8000]], "offset": 1000, "fittings": true})),
        ("cable_tray", json!({"points": [[0, -5000], [4000, -5000], [4000, -2000]], "offset": 1000, "fittings": true})),
    ] {
        let v = run(&mut s, command, p);
        drawn.push((command, ids(&v, "ids")[0], ids(&v, "fittings")[0]));
    }
    let view = crate::render::View { angle: 0.0, scale: 0.05, cx: 2000.0, cy: 1500.0, width: 1000, height: 1000 };
    let d = crate::render::draw(&s.model, level, view);
    let count = |id: Id| d.owners.iter().filter(|o| **o == Some(id)).count();
    for (command, run, fitting) in drawn {
        assert!(count(run) > 0, "the {command} is drawn");
        assert!(count(fitting) > 0, "its fitting is drawn with it");
    }
}

#[test]
fn two_pipes_crossing_at_one_height_get_a_cross_and_at_two_heights_none() {
    let mut s = Session::new();
    let first = ids(&run(&mut s, "pipe", json!({"points": [[0, 0], [6000, 0]], "diameter": 100, "offset": 2500})), "ids");
    let v = run(&mut s, "pipe", json!({"points": [[3000, -3000], [3000, 3000]], "diameter": 100, "offset": 2500, "fittings": true}));
    let fittings = ids(&v, "fittings");
    assert_eq!(fittings.len(), 1, "{v}");
    let (name, category) = fitting(&s, fittings[0]);
    assert_eq!(category, Category::PipeFitting);
    assert!(name.starts_with("Pipe Cross Ø100 × 90°"), "{name}");
    let pipes = s.model.elements.iter().filter(|(_, e)| e.category() == "pipe").count();
    assert_eq!(pipes, 4, "both split at the cross");
    assert!(ends(&s, first[0]).1[0] < 3000.0 - 50.0, "{:?}", ends(&s, first[0]));
    // One network through it, four open ends.
    let n = run(&mut s, "network", json!({}));
    assert_eq!(n["groups"].as_array().map(Vec::len), Some(1), "{n}");
    assert_eq!(n["open"].as_array().map(Vec::len), Some(4), "{n}");
    // A pipe crossing under another passes it by.
    let v = run(&mut s, "pipe", json!({"points": [[1000, -3000], [1000, 3000]], "diameter": 100, "offset": 1000, "fittings": true}));
    assert!(ids(&v, "fittings").is_empty(), "{v}");
}

#[test]
fn a_duct_crossing_two_others_gets_a_cross_at_each() {
    let mut s = Session::new();
    for y in [0, 3000] {
        run(&mut s, "duct", json!({"points": [[0, y], [8000, y]], "offset": 3000}));
    }
    let v = run(&mut s, "duct", json!({"points": [[4000, -2000], [4000, 5000]], "offset": 3000, "fittings": true}));
    assert_eq!(ids(&v, "fittings").len(), 2, "{v}");
    assert_eq!(s.model.elements.iter().filter(|(_, e)| e.category() == "duct").count(), 7);
}

#[test]
fn a_ducts_end_dragged_onto_anothers_gets_an_elbow() {
    let mut s = Session::new();
    let a = ids(&run(&mut s, "duct", json!({"points": [[0, 0], [4000, 0]], "offset": 3000})), "ids")[0];
    let b = ids(&run(&mut s, "duct", json!({"points": [[4000, 500], [4000, 4000]], "offset": 3000})), "ids")[0];
    let v = run(&mut s, "move", json!({"ids": [b], "by": [0, -500], "end": "start", "fittings": true}));
    let fittings = ids(&v, "fittings");
    assert_eq!(fittings.len(), 1, "{v}");
    assert!(fitting(&s, fittings[0]).0.starts_with("Duct Elbow 400 x 300 × 90°"));
    assert!(ends(&s, a).1[0] < 4000.0 - 100.0, "cut back: {:?}", ends(&s, a));
    // Without it, a drag only moves the end.
    let c = ids(&run(&mut s, "duct", json!({"points": [[0, 8000], [4000, 8000]], "offset": 3000})), "ids")[0];
    let d = ids(&run(&mut s, "duct", json!({"points": [[4000, 8500], [4000, 12000]], "offset": 3000})), "ids")[0];
    let v = run(&mut s, "move", json!({"ids": [d], "by": [0, -500], "end": "start"}));
    assert!(v.get("fittings").is_none(), "{v}");
    let _ = c;
}
