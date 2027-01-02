//! A beam's Cross-Section Rotation: its section turned about its line, in 3D, in plan, in its quantities and through IFC.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::ids::Id;
use crate::model::Element;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// A beam of `ty` from the origin to `to`.
fn beam(s: &mut Session, ty: &str, to: [f64; 2], roll: f64) -> Id {
    beam_at(s, ty, 0.0, to, roll)
}

/// One `north` of the origin, apart from the others: beams that meet are joined, and move together.
fn beam_at(s: &mut Session, ty: &str, north: f64, to: [f64; 2], roll: f64) -> Id {
    run(s, "beam", json!({"points": [[0.0, north], [to[0], north + to[1]]], "type": ty, "offset": 3000, "roll": roll}))["ids"][0]
        .as_u64()
        .unwrap()
}

fn types(s: &mut Session) {
    run(s, "type", json!({"category": "beam", "name": "R", "width": 200, "depth": 500}));
    run(s, "type", json!({"category": "beam", "name": "L", "shape": "L", "width": 100, "depth": 150, "thickness": 12}));
}

/// The extents of beam `id` in 3D, and its volume, mm³.
fn built(s: &Session, id: Id) -> ([[f64; 3]; 2], f64) {
    let (mut lo, mut hi, mut volume) = ([f64::MAX; 3], [f64::MIN; 3], 0.0);
    for solid in crate::view3d::solids(&s.model).iter().filter(|x| x.owner() == id) {
        for t in solid.triangles() {
            for p in t {
                for i in 0..3 {
                    (lo[i], hi[i]) = (lo[i].min(p[i]), hi[i].max(p[i]));
                }
            }
            volume += crate::view3d::dot(t[0], crate::view3d::cross(t[1], t[2])) / 6.0;
        }
    }
    ([lo, hi], volume)
}

fn near(a: f64, b: f64, by: f64) {
    assert!((a - b).abs() <= by, "{a} isn't {b}");
}

#[test]
fn a_quarter_turn_lays_a_beam_on_its_side_under_its_line() {
    let mut s = Session::new();
    types(&mut s);
    let b = beam(&mut s, "R", [6000.0, 0.0], 90.0);
    let ([lo, hi], volume) = built(&s, b);
    near(hi[2], 3000.0, 1e-6);
    near(lo[2], 2800.0, 1e-6);
    near(hi[1] - lo[1], 500.0, 1e-6);
    near(volume, 6000.0 * 200.0 * 500.0, 10.0);
    assert_eq!(s.model.run_geom(s.model.elements.get(b).unwrap()).unwrap().footprint()[0].1, -250.0);
}

#[test]
fn any_turn_keeps_the_section_and_its_volume() {
    let mut s = Session::new();
    types(&mut s);
    for (ty, north, to) in [("R", 0.0, [6000.0, 0.0]), ("R", 20000.0, [3000.0, 4000.0]), ("L", 40000.0, [6000.0, 0.0])] {
        let (flat, turned) = (beam_at(&mut s, ty, north + 10000.0, to, 0.0), beam_at(&mut s, ty, north, to, 30.0));
        let ((_, v0), ([lo, hi], v1)) = (built(&s, flat), built(&s, turned));
        near(v1, v0, v0.abs() * 1e-6);
        if ty == "R" {
            let (sin, cos) = 30f64.to_radians().sin_cos();
            near(hi[2], 3000.0, 1e-6);
            near(hi[2] - lo[2], 200.0 * sin + 500.0 * cos, 1e-6);
            let take = |id: Id| crate::element_json(&s.model, id)["volume_m3"].as_f64().unwrap();
            near(take(turned), take(flat), 1e-6);
        }
    }
}

#[test]
fn two_turned_beams_meet_at_a_corner_as_closed_solids() {
    let mut s = Session::new();
    types(&mut s);
    let a = beam(&mut s, "R", [6000.0, 0.0], 30.0);
    let b = run(&mut s, "beam", json!({"points": [[6000, 0], [6000, 5000]], "type": "R", "offset": 3000, "roll": 30}))["ids"][0]
        .as_u64()
        .unwrap();
    for (id, length) in [(a, 6000.0), (b, 5000.0)] {
        let ([lo, hi], volume) = built(&s, id);
        // Mitred or butted, a beam is as long as its line give or take half a width at the corner.
        near(volume / (200.0 * 500.0), length, 300.0);
        near((hi[0] - lo[0]).max(hi[1] - lo[1]), length, 600.0);
    }
}

#[test]
fn turning_is_clockwise_looking_along_and_a_mirror_turns_it_back() {
    let mut s = Session::new();
    types(&mut s);
    let b = beam(&mut s, "R", [6000.0, 0.0], 30.0);
    // Its width ran to the left (north); clockwise from behind, the left goes up.
    let g = s.model.run_geom(s.model.elements.get(b).unwrap()).unwrap();
    assert!(g.across()[1] > 0.0 && g.across()[2] > 0.0, "{:?}", g.across());
    let copy = run(&mut s, "mirror", json!({"ids": [b], "axis": [[0, 1000], [1000, 1000]], "copy": true}));
    let copy = copy["ids"][0].as_u64().unwrap();
    assert!(matches!(s.model.elements.get(copy), Some(Element::Beam(r)) if r.roll == -30.0));
    run(&mut s, "modify", json!({"id": b, "roll": 45}));
    assert!(matches!(s.model.elements.get(b), Some(Element::Beam(r)) if r.roll == 45.0));
    assert!(s.execute("modify", &json!({"id": b, "roll": 1000})).is_err());
    assert!(s.execute("pipe", &json!({"points": [[0, 0], [1000, 0]], "roll": 20})).is_err());
}

#[test]
fn a_turned_beam_comes_back_from_ifc() {
    let path = std::env::temp_dir().join(format!("bimcraft-roll-{}.ifc", std::process::id()));
    let mut s = Session::new();
    types(&mut s);
    let mut want = Vec::new();
    for (i, (ty, to, roll)) in
        [("R", [6000.0, 0.0], 30.0), ("R", [0.0, 5000.0], 90.0), ("R", [-4000.0, 1000.0], 20.0), ("L", [3000.0, 3000.0], 45.0)]
            .into_iter()
            .enumerate()
    {
        let id = beam_at(&mut s, ty, 10000.0 * i as f64, to, roll);
        want.push(built(&s, id));
    }
    run(&mut s, "export", json!({"path": path, "format": "ifc"}));
    let mut back = Session::new();
    run(&mut back, "open", json!({"path": path}));
    let _ = std::fs::remove_file(&path);
    let got: Vec<_> =
        back.model.elements.iter().filter(|(_, e)| matches!(e, Element::Beam(r) if r.roll != 0.0)).map(|(id, _)| *id).collect();
    assert_eq!(got.len(), 4);
    for id in got {
        let ([lo, hi], v) = built(&back, id);
        let same = |([a, b], w): &([[f64; 3]; 2], f64)| {
            (0..3).all(|i| (a[i] - lo[i]).abs() < 0.1 && (b[i] - hi[i]).abs() < 0.1) && (w - v).abs() < w.abs() * 1e-4
        };
        assert!(want.iter().any(same), "{id}: {lo:?} {hi:?} {v}, of {want:?}");
    }
}

#[test]
fn bars_follow_a_turned_beam() {
    let mut s = Session::new();
    types(&mut s);
    let b = beam(&mut s, "R", [6000.0, 0.0], 90.0);
    run(
        &mut s,
        "reinforce",
        json!({"host": b, "cover": 25, "top": {"count": 2, "diameter": 12}, "bottom": {"count": 2, "diameter": 16}, "stirrup": {"diameter": 8, "spacing": 200}}),
    );
    let ([lo, hi], _) = built(&s, b);
    for (_, e) in s.model.elements.iter() {
        if let Element::Rebar(r) = e {
            for p in &r.path {
                assert!((0..3).all(|i| p[i] > lo[i] && p[i] < hi[i]), "{p:?} is outside {lo:?} {hi:?}");
            }
        }
    }
}
