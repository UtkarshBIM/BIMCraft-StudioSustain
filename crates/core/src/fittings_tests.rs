//! Fittings placed as pipes, ducts and cable trays are drawn, each sized from the runs it joins.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::family::Category;
use crate::geom::P2;
use crate::model::{Element, Id, Model};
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

/// The ends of run `id` in the model, its centre line's.
fn line(s: &Session, id: Id) -> [[f64; 3]; 2] {
    let g = s.model.elements.get(id).and_then(|e| s.model.run_geom(e)).unwrap_or_else(|| panic!("{id} is no run"));
    [g.a, g.b]
}

/// Where fitting `id`'s connectors are.
fn ports(s: &Session, id: Id) -> Vec<[f64; 3]> {
    let Some(Element::Component(c)) = s.model.elements.get(id) else { panic!("{id} is no component") };
    s.model.component_connectors(c).into_iter().filter_map(|(_, at, _)| at).collect()
}

/// How many of fitting `id`'s connectors have the end of a run on them.
fn joined(s: &Session, id: Id) -> usize {
    let ends: Vec<[f64; 3]> = s
        .model
        .elements
        .iter()
        .filter(|(_, e)| e.run().is_some())
        .filter_map(|(_, e)| s.model.run_geom(e))
        .flat_map(|g| [g.a, g.b])
        .collect();
    ports(s, id).iter().filter(|p| ends.iter().any(|q| (0..3).all(|i| (p[i] - q[i]).abs() < 1.0))).count()
}

fn duct(s: &mut Session, points: Value, size: &str, more: Value) -> Value {
    let mut p = json!({"points": points, "type": size, "offset": 3000, "fittings": true});
    for (k, v) in more.as_object().into_iter().flatten() {
        p[k.as_str()] = v.clone();
    }
    run(s, "duct", p)
}

const BIG: &str = "Rectangular 600 x 400";
const SMALL: &str = "Rectangular 400 x 300";

#[test]
fn ducts_drawn_on_in_other_sizes_hung_by_their_tops_join_at_every_corner() {
    let mut s = Session::new();
    let mut all = Vec::new();
    for (points, size) in
        [(json!([[0, 0], [5000, 0]]), BIG), (json!([[5000, 0], [10000, 0]]), SMALL), (json!([[10000, 0], [10000, 5000]]), BIG)]
    {
        let v = duct(&mut s, points, size, json!({"justify": "top"}));
        assert!(v["notes"].as_array().is_none_or(Vec::is_empty), "{v}");
        all.extend(ids(&v, "fittings"));
    }
    assert_eq!(all.len(), 2, "a transition, then an elbow");
    for f in all {
        assert_eq!(joined(&s, f), 2, "{:?}", fitting(&s, f));
    }
}

#[test]
fn a_transition_keeps_the_side_asked_flat_and_changes_after() {
    for (taper, y, z) in
        [("left", 100.0, 0.0), ("right", -100.0, 0.0), ("top", 0.0, 50.0), ("bottom-right", -100.0, -50.0), ("center", 0.0, 0.0)]
    {
        let mut s = Session::new();
        duct(&mut s, json!([[0, 0], [5000, 0]]), BIG, json!({"justify": "centre"}));
        let v = duct(&mut s, json!([[5000, 0], [10000, 0], [10000, 4000]]), SMALL, json!({"justify": "centre", "taper": taper}));
        let f = ids(&v, "fittings");
        assert_eq!(f.len(), 2, "{taper}: {v}");
        assert!(f.iter().all(|f| joined(&s, *f) == 2), "{taper}");
        let at = line(&s, ids(&v, "ids")[0])[0];
        assert!(close(at[1], y) && close(at[2], 3000.0 + z), "{taper}: {at:?}");
        // The next one drawn goes on from where it stands.
        assert!(v["ends"][0]["end"][1].as_f64().is_some_and(|e| close(e, y)), "{v}");
        // Changed after: centred again, the elbow past it still on its ducts.
        run(&mut s, "fittings", json!({"ids": [f[0]], "taper": "center"}));
        assert!(close(line(&s, ids(&v, "ids")[0])[0][1], 0.0), "{taper}");
        assert!(f.iter().all(|f| joined(&s, *f) == 2), "{taper}: {:?}", f.iter().map(|f| fitting(&s, *f).0).collect::<Vec<_>>());
    }
    let mut s = Session::new();
    assert!(s.execute("duct", &json!({"points": [[0, 0], [1, 0]], "fittings": true, "taper": "sideways"})).is_err());
}

#[test]
fn a_smaller_duct_ending_on_anothers_side_gets_a_tap_there_and_the_main_stays_whole() {
    let mut s = Session::new();
    let main = ids(&duct(&mut s, json!([[0, 0], [8000, 0]]), BIG, json!({})), "ids")[0];
    let v = duct(&mut s, json!([[4000, 0], [4000, 4000]]), SMALL, json!({}));
    let f = ids(&v, "fittings");
    assert_eq!(f.len(), 1, "{v}");
    assert!(fitting(&s, f[0]).0.starts_with("Duct Tap 600 x 400 - 400 x 300 × 90°"), "{:?}", fitting(&s, f[0]));
    assert_eq!(s.model.elements.iter().filter(|(_, e)| e.category() == "duct").count(), 2, "the main isn't split");
    assert_eq!((line(&s, main)[0][0], line(&s, main)[1][0]), (0.0, 8000.0));
    // On its one side only: from the main's face out, wider by its shoe toward the main's start.
    let (lo, hi) = extent(&s, f[0]);
    assert!(close(lo[1], 300.0) && close(lo[0], 3650.0) && close(hi[0], 4200.0), "{lo:?} {hi:?}");
    assert_eq!(joined(&s, f[0]), 1);
    // One on the other side is another tap; asked for, a tee.
    let v = duct(&mut s, json!([[4000, -4000], [4000, 0]]), SMALL, json!({}));
    let (lo, hi) = extent(&s, ids(&v, "fittings")[0]);
    assert!(close(hi[1], -300.0) && lo[1] < -400.0, "{lo:?} {hi:?}");
    let v = duct(&mut s, json!([[6500, 0], [6500, 4000]]), SMALL, json!({"branch": "tee"}));
    assert!(fitting(&s, ids(&v, "fittings")[0]).0.starts_with("Duct Tee"), "{v}");
}

#[test]
fn a_smaller_duct_through_a_bigger_one_gets_a_tap_on_each_side() {
    let mut s = Session::new();
    let main = ids(&duct(&mut s, json!([[0, 0], [8000, 0]]), BIG, json!({})), "ids")[0];
    let v = duct(&mut s, json!([[4000, -4000], [4000, 4000]]), SMALL, json!({}));
    let f = ids(&v, "fittings");
    assert_eq!(f.len(), 2, "{v}");
    assert!(f.iter().all(|f| fitting(&s, *f).0.contains(" Tap ") && joined(&s, *f) == 1));
    assert_eq!(line(&s, main)[1][0], 8000.0);
    // The main drawn after its branches gets them too.
    let mut s = Session::new();
    duct(&mut s, json!([[2000, 0], [2000, 4000]]), SMALL, json!({}));
    duct(&mut s, json!([[5000, 0], [5000, -4000]]), SMALL, json!({}));
    let v = duct(&mut s, json!([[0, 0], [8000, 0]]), BIG, json!({}));
    assert_eq!(ids(&v, "fittings").len(), 2, "{v}");
}

#[test]
fn a_tap_follows_its_main_and_its_branch() {
    let mut s = Session::new();
    let main = ids(&duct(&mut s, json!([[0, 0], [8000, 0]]), BIG, json!({})), "ids")[0];
    let v = duct(&mut s, json!([[4000, 0], [4000, 4000]]), SMALL, json!({}));
    let (br, tap) = (ids(&v, "ids")[0], ids(&v, "fittings")[0]);
    run(&mut s, "move", json!({"ids": [br], "by": [1000, 0]}));
    assert!(close(ports(&s, tap)[0][0], 5000.0) && joined(&s, tap) == 1);
    run(&mut s, "move", json!({"ids": [main], "by": [0, 500]}));
    assert!(close(extent(&s, tap).0[1], 800.0) && joined(&s, tap) == 1);
    // Raised, the main takes its branch up with it; wider, its tap stands on its new face.
    run(&mut s, "move", json!({"ids": [main], "by": [0, 0, 700]}));
    assert!(close(line(&s, br)[1][2], line(&s, main)[0][2]) && joined(&s, tap) == 1, "{:?} {:?}", line(&s, br), line(&s, main));
    run(&mut s, "modify", json!({"ids": [main], "width": 1000}));
    assert!(close(extent(&s, tap).0[1], 1000.0) && joined(&s, tap) == 1);
    // The branch raised out of the main has no tap.
    run(&mut s, "move", json!({"ids": [br], "by": [0, 0, 2000]}));
    assert!(s.model.elements.get(tap).is_none());
}

#[test]
fn a_fitting_moved_or_offset_takes_its_ducts_with_it_and_undo_puts_them_back() {
    let mut s = Session::new();
    let v = duct(&mut s, json!([[0, 0], [5000, 0], [5000, 5000], [9000, 5000]]), SMALL, json!({}));
    let (d, f) = (ids(&v, "ids"), ids(&v, "fittings"));
    let before = s.model.to_json();
    run(&mut s, "modify", json!({"ids": [f[0]], "offset": 3500}));
    for id in &d {
        assert!(line(&s, *id).iter().all(|p| close(p[2], 3500.0)), "{id}: {:?}", line(&s, *id));
    }
    assert!(f.iter().all(|f| joined(&s, *f) == 2));
    run(&mut s, "move", json!({"ids": [f[0]], "by": [300, 200]}));
    assert!(f.iter().all(|f| joined(&s, *f) == 2), "{:?}", d.iter().map(|d| line(&s, *d)).collect::<Vec<_>>());
    assert!(close(line(&s, d[0])[0][1], 200.0) && close(line(&s, d[1])[0][0], 5300.0));
    // A duct moved along itself keeps both its fittings.
    run(&mut s, "move", json!({"ids": [d[1]], "by": [0, 400]}));
    assert!(f.iter().all(|f| joined(&s, *f) == 2), "{:?}", d.iter().map(|d| line(&s, *d)).collect::<Vec<_>>());
    for _ in 0..3 {
        run(&mut s, "undo", json!({}));
    }
    assert_eq!(s.model.to_json(), before);
}

#[test]
fn a_fitting_placed_on_a_duct_is_cut_in_and_joined() {
    let mut s = Session::new();
    let place = |s: &mut Session, family: &str, at: [f64; 2]| {
        let v = run(s, "component", json!({"family": family, "at": at, "on_run": true}));
        assert!(v["notes"].is_null(), "{family}: {v}");
        v["id"].as_u64().unwrap()
    };
    // Through it: the duct is cut to each side.
    duct(&mut s, json!([[0, 0], [9000, 0]]), BIG, json!({}));
    let tee = place(&mut s, "Rectangular Tee", [3000.0, 100.0]);
    assert_eq!(joined(&s, tee), 2);
    let t = place(&mut s, "Rectangular Transition", [6500.0, 0.0]);
    assert_eq!(joined(&s, t), 2);
    let sizes: Vec<f64> =
        s.model.elements.iter().filter(|(_, e)| e.category() == "duct").filter_map(|(_, e)| Some(s.model.run_geom(e)?.width)).collect();
    assert_eq!(sizes, [600.0, 600.0, 400.0], "past the transition the duct goes on in the smaller size");
    // At an end: an elbow turned to face it; a duct drawn from its open side joins it.
    let e = place(&mut s, "Rectangular Elbow 90", [8900.0, 50.0]);
    assert_eq!(joined(&s, e), 1);
    let open = ports(&s, e).into_iter().max_by(|a, b| a[1].abs().total_cmp(&b[1].abs())).unwrap();
    run(&mut s, "duct", json!({"points": [[open[0], open[1]], [open[0], open[1] * 6.0]], "connect": true, "fittings": true}));
    assert_eq!(joined(&s, e), 2);
    // Where two ducts end at a corner: to both.
    for turn in [4000.0, -4000.0] {
        let mut s = Session::new();
        let v = run(&mut s, "duct", json!({"points": [[0, 0], [5000, 0], [5000, turn]], "type": SMALL, "offset": 3000}));
        let e = place(&mut s, "Rectangular Elbow 90", [4900.0, 0.0]);
        assert_eq!(joined(&s, e), 2, "{turn}: {:?} {:?}", ports(&s, e), ids(&v, "ids").iter().map(|d| line(&s, *d)).collect::<Vec<_>>());
    }
    // A tee between a main and a branch that stops at it, clicked near where they meet.
    let mut s = Session::new();
    run(&mut s, "duct", json!({"points": [[0, 0], [8000, 0]], "type": SMALL, "offset": 3000}));
    run(&mut s, "duct", json!({"points": [[4000, -300], [4000, -4000]], "type": SMALL, "offset": 3000}));
    let t = place(&mut s, "Rectangular Tee", [4120.0, 0.0]);
    assert_eq!(joined(&s, t), 3, "{:?}", ports(&s, t));
    // Moved after, a placed fitting takes its ducts with it, and goes with a duct moved.
    run(&mut s, "move", json!({"ids": [t], "by": [200, 300]}));
    assert_eq!(joined(&s, t), 3);
    let one = s.model.elements.iter().find(|(_, e)| e.category() == "duct").map(|(id, _)| *id).unwrap();
    run(&mut s, "move", json!({"ids": [one], "by": [0, 150, 100]}));
    assert_eq!(joined(&s, t), 3);
    run(&mut s, "modify", json!({"ids": [one], "width": 700, "height": 400}));
    assert_eq!(joined(&s, t), 3);
}

#[test]
fn an_elbow_moved_in_a_ring_of_ducts_ends_and_what_is_pinned_stays() {
    let mut s = Session::new();
    let v = duct(&mut s, json!([[0, 0], [6000, 0], [6000, 6000], [0, 6000], [0, 0]]), SMALL, json!({}));
    let (d, f) = (ids(&v, "ids"), ids(&v, "fittings"));
    assert_eq!(f.len(), 4, "{v}");
    run(&mut s, "move", json!({"ids": [f[0]], "by": [500, -500, 400]}));
    assert!(f.iter().all(|f| joined(&s, *f) == 2), "{:?}", f.iter().map(|f| joined(&s, *f)).collect::<Vec<_>>());
    let was = line(&s, d[0]);
    run(&mut s, "pin", json!({"ids": [d[0]]}));
    run(&mut s, "move", json!({"ids": [f[0]], "by": [0, 0, 300]}));
    assert_eq!(line(&s, d[0]), was);
}

#[test]
fn a_ducts_fittings_over_the_cut_plane_are_drawn_dashed_as_it_is() {
    let mut s = Session::new();
    let level = s.model.levels().first().map(|(id, _)| *id).expect("a level");
    let v = duct(&mut s, json!([[0, 0], [4000, 0], [4000, 4000]]), SMALL, json!({"offset": 1000}));
    let (d, f) = (ids(&v, "ids")[0], ids(&v, "fittings")[0]);
    let view = crate::render::View { angle: 0.0, scale: 0.05, cx: 2000.0, cy: 1500.0, width: 1000, height: 1000 };
    let dashes = |s: &Session, id: Id| -> Vec<bool> {
        let drawn = crate::render::draw(&s.model, level, view);
        let of = drawn.prims.iter().zip(&drawn.owners).filter(|(_, o)| **o == Some(id));
        of.filter_map(|(p, _)| if let crate::render::Prim::Line { dash, .. } = p { Some(dash.is_some()) } else { None }).collect()
    };
    assert!(!dashes(&s, f).is_empty() && dashes(&s, f).iter().all(|d| !d));
    run(&mut s, "modify", json!({"ids": [f], "offset": 2500}));
    for id in [d, f] {
        assert!(!dashes(&s, id).is_empty() && dashes(&s, id).iter().all(|d| *d), "{id}: {:?}", dashes(&s, id));
    }
}

#[test]
fn a_view_filter_by_system_picks_the_ducts_and_what_is_joined_to_them() {
    let mut s = Session::new();
    let v = duct(&mut s, json!([[0, 0], [5000, 0], [5000, 5000]]), BIG, json!({"system": "Supply Air"}));
    // Drawn on from it, a duct goes on in its system, through a tap too.
    let on = duct(&mut s, json!([[5000, 5000], [9000, 5000]]), SMALL, json!({}));
    let off = duct(&mut s, json!([[2000, 0], [2000, 3000]]), SMALL, json!({}));
    let other = duct(&mut s, json!([[0, 9000], [5000, 9000], [5000, 12000]]), BIG, json!({"system": "Exhaust Air"}));
    let rules = json!([{"field": "System", "op": "equals", "value": "Supply Air"}]);
    run(&mut s, "filter", json!({"name": "Supply", "categories": ["duct", "component"], "rules": rules}));
    let picked = s.model.view_filters["Supply"].matching(&s.model);
    let want: std::collections::BTreeSet<Id> =
        [&v, &on, &off].iter().flat_map(|v| ids(v, "ids").into_iter().chain(ids(v, "fittings"))).collect();
    assert_eq!(picked, want);
    assert!(ids(&other, "fittings").iter().all(|f| !picked.contains(f)));
    assert_eq!(crate::fittings::systems(&s.model).into_iter().collect::<Vec<_>>(), ["Exhaust Air", "Supply Air"]);
}

#[test]
fn an_upright_duct_turns_in_plan_about_its_line() {
    let mut s = Session::new();
    let v = run(&mut s, "duct", json!({"points": [[1000, 0], [1000, 0]], "type": BIG, "offset": 0, "end_offset": 3000}));
    let d = ids(&v, "ids")[0];
    let size = |s: &Session| {
        let b = s.model.run_geom(s.model.elements.get(d).unwrap()).unwrap().footprint();
        let span = |f: fn(&P2) -> f64| b.iter().map(f).fold(f64::MIN, f64::max) - b.iter().map(f).fold(f64::MAX, f64::min);
        (span(|p| p.0), span(|p| p.1))
    };
    assert_eq!(size(&s), (600.0, 400.0));
    run(&mut s, "rotate", json!({"ids": [d], "about": [1000, 0], "angle": 90}));
    let (w, h) = size(&s);
    assert!(close(w, 400.0) && close(h, 600.0), "{w} {h}");
    run(&mut s, "rotate", json!({"ids": [d], "about": [0, 0], "angle": -60}));
    let r = s.model.elements.get(d).unwrap().run().unwrap().clone();
    assert!(close(r.angle, 30.0) && close(r.start.0, 500.0), "{r:?}");
    // Moved, it stays turned; typed in Properties; kept in the file; and the 3D view turns it too.
    run(&mut s, "move", json!({"ids": [d], "by": [123.4, 56.7]}));
    assert_eq!(s.model.elements.get(d).unwrap().run().unwrap().angle, r.angle);
    run(&mut s, "modify", json!({"ids": [d], "angle": 90}));
    assert!(close(size(&s).0, 400.0));
    let kept = Model::read(&s.model.to_json().unwrap()).unwrap().0;
    assert_eq!(kept.elements.get(d).unwrap().run().unwrap().angle, 90.0);
    assert!(s.execute("modify", &json!({"ids": [d], "angle": "x"})).is_err());
}

#[test]
fn ducts_are_trimmed_and_extended_to_a_corner_a_wall_and_each_other() {
    // Two that cross, and two that stop short: to their corner, with its elbow.
    for (a, b, keep) in [
        (json!([[0, 0], [6000, 0]]), json!([[5000, -1000], [5000, 4000]]), json!([[1000, 0], [5000, 3000]])),
        (json!([[0, 0], [3000, 0]]), json!([[5000, 2000], [5000, 4000]]), Value::Null),
    ] {
        let mut s = Session::new();
        let a = ids(&run(&mut s, "duct", json!({"points": a, "type": SMALL, "offset": 3000})), "ids")[0];
        let b = ids(&run(&mut s, "duct", json!({"points": b, "type": SMALL, "offset": 3000})), "ids")[0];
        let v = run(&mut s, "corner", json!({"ids": [a, b], "keep": keep}));
        let f = ids(&v, "fittings");
        assert!(f.len() == 1 && joined(&s, f[0]) == 2 && fitting(&s, f[0]).0.contains(" Elbow "), "{v}");
        assert_eq!((line(&s, a)[0][0], line(&s, b)[1][1]), (0.0, 4000.0));
        assert!(s.execute("corner", &json!({"ids": [a, b]})).is_err(), "joined already");
    }
    // To another duct: a tap, or an elbow at its end; to a wall and a grid: there.
    let mut s = Session::new();
    let main = ids(&run(&mut s, "duct", json!({"points": [[0, 0], [8000, 0]], "type": BIG, "offset": 3000})), "ids")[0];
    let br = ids(&run(&mut s, "duct", json!({"points": [[4000, 2000], [4000, 5000]], "type": SMALL, "offset": 3000})), "ids")[0];
    let wall = run(&mut s, "wall", json!({"points": [[-1000, 9000], [9000, 9000]]}))["ids"][0].as_u64().unwrap();
    let grid = run(&mut s, "grid", json!({"start": [-1000, 7000], "end": [9000, 7000]}))["id"].as_u64().unwrap();
    let v = run(&mut s, "trim_extend", json!({"boundary": main, "ids": [br], "keep": [[4000, 3000]]}));
    let tap = ids(&v, "fittings");
    assert!(tap.len() == 1 && joined(&s, tap[0]) == 1 && fitting(&s, tap[0]).0.contains(" Tap "), "{v}");
    run(&mut s, "trim_extend", json!({"boundary": wall, "ids": [br], "keep": [[4000, 3000]]}));
    assert!(close(line(&s, br)[1][1], 9000.0) && joined(&s, tap[0]) == 1);
    run(&mut s, "trim_extend", json!({"boundary": grid, "ids": [br], "keep": [[4000, 3000]]}));
    assert!(close(line(&s, br)[1][1], 7000.0));
    assert!(s.execute("trim_extend", &json!({"boundary": grid, "ids": [main], "keep": [[100, 0]]})).is_err(), "parallel");
    // An upright one has no line in plan.
    let up = ids(&run(&mut s, "duct", json!({"points": [[0, 500], [0, 500]], "type": BIG, "end_offset": 3000})), "ids")[0];
    assert!(s.execute("corner", &json!({"ids": [up, br]})).is_err());
    // Beams go to their corner too, with no fitting.
    let mut s = Session::new();
    let v = run(&mut s, "beam", json!({"points": [[0, 0], [3000, 0]]}));
    let w = run(&mut s, "beam", json!({"points": [[5000, 1000], [5000, 4000]]}));
    run(&mut s, "corner", json!({"ids": [ids(&v, "ids")[0], ids(&w, "ids")[0]]}));
    assert!(close(line(&s, ids(&v, "ids")[0])[1][0], 5000.0) && close(line(&s, ids(&w, "ids")[0])[0][1], 0.0));
}

/// For the hostile sweep (`tests::hostile_params_never_panic_or_break_the_model`): ducts, a fitting and a linked model made in
/// `base`, and payloads for the commands that draw, join, trim and turn runs, and watch a link's levels.
pub(crate) fn sweep_payloads(base: &mut Session, dir: &std::path::Path) -> Vec<(&'static str, Value)> {
    let first = |v: Result<Value, String>| v.ok().and_then(|v| v["ids"][0].as_u64().or(v["id"].as_u64())).unwrap_or(0);
    let main = first(base.execute("duct", &json!({"points": [[-9000, 20000], [-1000, 20000]], "type": BIG})));
    let branch = first(base.execute("duct", &json!({"points": [[-5000, 22000], [-5000, 25000]], "type": SMALL})));
    let up = first(base.execute("duct", &json!({"points": [[-9500, 25000], [-9500, 25000]], "type": BIG, "end_offset": 3000})));
    let file = dir.join("sweep-link.bimc");
    let _ = Session::new().execute("save", &json!({"path": file}));
    let link = first(base.execute("link", &json!({"path": file})));
    let level = base.model.levels().first().map_or(0, |(id, _)| *id);
    let p = |cmd: &'static str, v: Value| (cmd, v);
    vec![
        p("duct", json!({"points": [[-1000, 20000], [1e300, 20000]], "fittings": true, "taper": "top-left"})),
        p("duct", json!({"points": [[-5000, 15000], [-5000, 24000]], "type": SMALL, "fittings": true, "branch": "tap"})),
        p("duct", json!({"points": [[-1000, 20000], [-999.9, 20000]], "type": SMALL, "fittings": true, "taper": "right", "branch": "tee"})),
        p("duct", json!({"points": [[0, 0], [0, 0]], "type": BIG, "end_offset": 3000, "angle": 1e300})),
        p("fittings", json!({"ids": [main, branch, up], "taper": "nope", "branch": 5})),
        p("modify", json!({"id": up, "angle": 1e300})),
        p("modify", json!({"id": main, "angle": -1e9})),
        p("rotate", json!({"ids": [up], "about": [1e9, 1e9], "angle": 33.3})),
        p("corner", json!({"ids": [main, branch], "keep": [[1e300, 0], [0, -1e300]]})),
        p("corner", json!({"ids": [main, branch]})),
        p("corner", json!({"ids": [main, up]})),
        p("corner", json!({"ids": [main, main]})),
        p("trim_extend", json!({"boundary": main, "ids": [branch], "keep": [[-5000, 24000]]})),
        p("trim_extend", json!({"boundary": main, "ids": [main, up], "keep": [[1e300, 0], [0, 0]]})),
        p("trim_extend", json!({"boundary": branch, "ids": [main], "keep": [[-9000, 20000]], "fittings": "x"})),
        p("copy_monitor", json!({"link": link})),
        p("copy_monitor", json!({"link": link, "offset": 1e300, "prefix": "a"})),
        p("copy_monitor", json!({"link": link, "offset": 9.9e8, "prefix": "x".repeat(100_000)})),
        p("copy_monitor", json!({"link": link, "levels": [5, null], "to": level})),
        p("copy_monitor", json!({"link": level, "to": link, "update": [level], "accept": [1e300], "stop": "all"})),
        p("reload", json!({"ids": [link]})),
    ]
}

#[test]
fn a_run_being_drawn_says_its_angle_from_the_one_before_or_the_main_it_leaves() {
    use crate::runs::before;
    let mut s = Session::new();
    let a = ids(&run(&mut s, "duct", json!({"points": [[0, 0], [4000, 0]], "type": SMALL, "offset": 2600})), "ids")[0];
    let turn = |s: &Session, c: &str, from: P2, to: P2| {
        before(&s.model, c, from, 0.0, 10_000.0).and_then(|b| Some((b.id, b.branch, b.plan_turn(to - from)?)))
    };
    let end = P2(4000.0, 0.0);
    for (to, angle) in [(P2(6000.0, 0.0), 0.0), (P2(5000.0, 1000.0), 45.0), (P2(4000.0, -900.0), 90.0), (P2(0.0, 0.0), 180.0)] {
        assert_eq!(turn(&s, "duct", end, to), Some((a, false, angle)), "{to:?}");
    }
    // From its start it goes on the other way; off its middle, or its side, it is a main.
    assert_eq!(turn(&s, "duct", P2(0.0, 0.0), P2(-1000.0, 0.0)), Some((a, false, 0.0)));
    assert_eq!(turn(&s, "duct", P2(2000.0, 0.0), P2(1000.0, 1000.0)), Some((a, true, 45.0)));
    assert_eq!(turn(&s, "duct", P2(2000.0, 150.0), P2(2000.0, 1000.0)), Some((a, true, 90.0)));
    // Nothing there, nothing of its kind, and nowhere to go.
    assert_eq!(turn(&s, "duct", P2(9000.0, 0.0), end), None);
    assert_eq!(turn(&s, "pipe", end, P2(9000.0, 0.0)), None);
    assert_eq!(turn(&s, "duct", end, end), None);
    // On from the second of a chain, whose elbow cut its start back.
    let v = run(&mut s, "duct", json!({"points": [[4000, 0], [4000, 3000]], "type": SMALL, "offset": 2600, "fittings": true}));
    let b = ids(&v, "ids")[0];
    assert_eq!(turn(&s, "duct", P2(4000.0, 3000.0), P2(4500.0, 3500.0)), Some((b, false, 45.0)));
    // A riser is square to what leaves it; and up from a level one is 90 in space.
    let up = ids(&run(&mut s, "pipe", json!({"points": [[0, 5000], [0, 5000]], "offset": 0, "end_offset": 2600})), "ids")[0];
    assert_eq!(turn(&s, "pipe", P2(0.0, 5000.0), P2(1000.0, 5000.0)), Some((up, false, 90.0)));
    let level = before(&s.model, "duct", P2(4000.0, 3000.0), 2600.0, 1000.0).unwrap();
    assert_eq!(level.turn([0.0, 0.0, 500.0]), Some(90.0));
}
