//! Forms drawn in the project, voids, embedded walls, curtain systems, regions of faces, and the commands that split, divide, merge,
//! spread and lay out many elements: driven as a user's clicks drive them, and looked at in the shapes they make.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::{self, P2};
use crate::made::{Made, Solid};
use crate::model::{Component, Element, Id, Wall};
use crate::view3d;

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

fn refused(s: &mut Session, c: &str, p: Value) -> String {
    match s.execute(c, &p) {
        Ok(v) => panic!("{c} {p} went through: {v}"),
        Err(e) => e,
    }
}

fn ids(v: &Value) -> Vec<Id> {
    v["ids"].as_array().map_or_else(|| v["id"].as_u64().into_iter().collect(), |a| a.iter().filter_map(Value::as_u64).collect())
}

fn one(v: &Value) -> Id {
    let ids = ids(v);
    assert_eq!(ids.len(), 1, "{v}");
    ids[0]
}

fn component(s: &Session, id: Id) -> &Component {
    match s.model.elements.get(id) {
        Some(Element::Component(c)) => c,
        e => panic!("{id} isn't a component: {e:?}"),
    }
}

fn wall(s: &Session, id: Id) -> &Wall {
    s.model.wall(id).expect("a wall")
}

/// The volume of element `id` as the 3D view has it, m³, its faces turned out.
fn volume(s: &Session, id: Id) -> f64 {
    let t: f64 = view3d::element_triangles(&s.model, id)
        .into_iter()
        .map(|([a, b, c], _)| view3d::sub(a, [0.0; 3]).iter().zip(view3d::cross(b, c)).map(|(x, y)| x * y).sum::<f64>() / 6.0)
        .sum();
    t / 1e9
}

fn close(a: f64, b: f64, by: f64) {
    assert!((a - b).abs() <= by, "{a} is not {b}");
}

/// The box round element `id`.
fn reach(s: &Session, id: Id) -> [[f64; 3]; 2] {
    let mut b = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
    for (t, _) in view3d::element_triangles(&s.model, id) {
        for q in t {
            for k in 0..3 {
                b[0][k] = b[0][k].min(q[k]);
                b[1][k] = b[1][k].max(q[k]);
            }
        }
    }
    b
}

const SQUARE: [[f64; 2]; 4] = [[0.0, 0.0], [2000.0, 0.0], [2000.0, 1000.0], [0.0, 1000.0]];

#[test]
fn a_form_of_each_shape_has_the_volume_it_should_and_faces_out() {
    let mut s = Session::new();
    let id = one(&run(&mut s, "model_in_place", json!({"boundary": SQUARE, "height": 3000})));
    close(volume(&s, id), 6.0, 0.001);
    // Drawn the other way round, the same.
    let back: Vec<_> = SQUARE.iter().rev().collect();
    let id = one(&run(
        &mut s,
        "model_in_place",
        json!({"boundary": back, "height": 3000, "holes": [[[500, 250], [1500, 250], [1500, 750], [500, 750]]]}),
    ));
    close(volume(&s, id), 4.5, 0.001);
    let id = one(&run(&mut s, "model_in_place", json!({"shape": "blend", "boundary": SQUARE, "height": 3000, "scale": 0})));
    close(volume(&s, id), 2.0, 0.01);
    let id = one(&run(&mut s, "model_in_place", json!({"shape": "blend", "boundary": SQUARE, "height": 3000, "lean": [1000, 0]})));
    close(volume(&s, id), 6.0, 0.01);
    let id = one(&run(&mut s, "model_in_place", json!({"shape": "blend", "boundary": SQUARE, "height": 3000, "twist": 90})));
    assert!(volume(&s, id) > 4.0 && volume(&s, id) < 6.5, "{}", volume(&s, id));
    let pi = std::f64::consts::PI;
    for (profile, height, want) in
        [("cylinder", 2000, pi * 2.0), ("cone", 3000, pi), ("dome", 1000, pi * 2.0 / 3.0), ("sphere", 1000, pi * 4.0 / 3.0)]
    {
        let id = one(&run(
            &mut s,
            "model_in_place",
            json!({"shape": "revolve", "at": [9000, 0], "profile": profile, "width": 2000, "height": height}),
        ));
        close(volume(&s, id), want, want * 0.03);
    }
    for profile in ["ring", "bowl"] {
        let id = one(&run(
            &mut s,
            "model_in_place",
            json!({"shape": "revolve", "at": [9000, 0], "profile": profile, "height": 1000, "angle": 180}),
        ));
        assert!(volume(&s, id) > 0.05, "{profile} {}", volume(&s, id));
    }
    let id = one(&run(
        &mut s,
        "model_in_place",
        json!({"shape": "sweep", "points": [[0, 0], [3000, 0], [3000, 2000, 500]], "profile": "rectangle", "width": 100, "depth": 200}),
    ));
    close(volume(&s, id), 0.02 * 5.06, 0.004);
    let id = one(&run(
        &mut s,
        "model_in_place",
        json!({"shape": "sweep", "points": [[0, 0], [3000, 0], [3000, 2000], [0, 2000], [0, 0]], "profile": "rectangle", "width": 100, "depth": 200}),
    ));
    close(volume(&s, id), 0.02 * 10.0, 0.002);
    // A circle, as the Draw panel gives it, of many points.
    let ring: Vec<[f64; 2]> = (0..200).map(|i| (f64::from(i) * 1.8).to_radians()).map(|a| [1000.0 * a.cos(), 1000.0 * a.sin()]).collect();
    let id = one(&run(&mut s, "model_in_place", json!({"boundary": ring, "height": 1000})));
    close(volume(&s, id), pi, 0.01);
    run(&mut s, "curtain_system", json!({"ids": [id], "across": 500, "up": 500}));
    run(&mut s, "model_line", json!({"points": ring, "closed": true}));
    assert!(refused(&mut s, "model_in_place", json!({"boundary": [[0, 0], [3000, 1000], [3000, 0], [0, 2000]]})).contains("cross"));
}

#[test]
fn a_form_lists_exports_and_is_read_again() {
    let mut s = Session::new();
    run(&mut s, "model_in_place", json!({"boundary": SQUARE, "class": "column", "name": "Plinth"}));
    let ifc = crate::ifc::export(&s.model);
    assert!(ifc.contains("IFCCOLUMN("), "a column in IFC");
    let v = serde_json::to_value(&s.model).unwrap();
    let back: crate::model::Model = serde_json::from_value(v).unwrap();
    assert_eq!(back, *s.model);
}

#[test]
fn a_void_opens_everything_it_goes_through_until_it_is_deleted() {
    let mut s = Session::new();
    let w = one(&run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]], "height": 3000})));
    let f = one(&run(&mut s, "floor", json!({"boundary": [[0, -3000], [6000, -3000], [6000, 3000], [0, 3000]]})));
    let k = one(&run(&mut s, "structural_column", json!({"at": [5000, 2000], "height": 3000})));
    let b = one(&run(&mut s, "beam", json!({"points": [[0, 1500], [6000, 1500]], "offset": 2500})));
    let was: Vec<f64> = [w, f, k, b].iter().map(|id| volume(&s, *id)).collect();
    let v = one(&run(
        &mut s,
        "cut_openings",
        json!({"ids": [w, f, k, b], "boundary": [[4900, -500], [5500, -500], [5500, 2100], [4900, 2100]]}),
    ));
    for (id, was) in [w, f, k, b].iter().zip(&was) {
        assert!(volume(&s, *id) < was - 0.001 && volume(&s, *id) > 0.0, "{id}: {} of {was}", volume(&s, *id));
    }
    assert_eq!(ids(&run(&mut s, "voids_in", json!({"ids": [w]}))), [v]);
    run(&mut s, "delete", json!({"ids": [v]}));
    for (id, was) in [w, f, k, b].iter().zip(&was) {
        close(volume(&s, *id), *was, 1e-6);
    }
}

#[test]
fn a_niche_is_as_deep_as_asked_and_goes_with_its_wall() {
    let mut s = Session::new();
    let w = one(&run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]], "height": 3000})));
    let was = volume(&s, w);
    let v = one(&run(&mut s, "wall_niche", json!({"id": w, "at": [3000, 0], "width": 1000, "height": 1000, "depth": 50})));
    close(was - volume(&s, w), 0.05, 0.001);
    let at = component(&s, v).at;
    run(&mut s, "move", json!({"ids": [w], "by": [0, 2000]}));
    close(component(&s, v).at.1, at.1 + 2000.0, 0.1);
    close(was - volume(&s, w), 0.05, 0.001);
    assert!(refused(&mut s, "wall_niche", json!({"id": w, "at": [3000, 0], "depth": 5000})).contains("thick"));
}

#[test]
fn openings_in_a_beam_s_web_go_with_the_beam() {
    let mut s = Session::new();
    let b = one(&run(&mut s, "beam", json!({"points": [[0, 0], [6000, 0]], "offset": 3000})));
    let (was, depth) = (volume(&s, b), s.model.run_geom(&s.model.elements[b]).unwrap());
    let v = ids(&run(&mut s, "beam_opening", json!({"ids": [b], "count": 3, "width": 100, "height": 100, "profile": "rectangle"})));
    assert_eq!(v.len(), 3);
    close(was - volume(&s, b), 3.0 * 0.01 * depth.width / 1000.0, 0.0005);
    run(&mut s, "move", json!({"ids": [b], "by": [0, 1000, 500]}));
    close(was - volume(&s, b), 3.0 * 0.01 * depth.width / 1000.0, 0.0005);
    assert!(refused(&mut s, "beam_opening", json!({"ids": [b], "height": 5000})).contains("deep"));
}

#[test]
fn an_embedded_wall_opens_its_host_and_goes_with_it() {
    let mut s = Session::new();
    let host = one(&run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "height": 3000})));
    let was = volume(&s, host);
    let glass = one(&run(&mut s, "wall", json!({"points": [[2000, 0], [5000, 0]], "height": 2400, "type": "Curtain Wall"})));
    run(&mut s, "embed_wall", json!({"ids": [glass]}));
    let t = s.model.thickness(wall(&s, host)) / 1000.0;
    close(was - volume(&s, host), 3.0 * 2.4 * t, 0.01);
    // Longer, the hole is too.
    run(&mut s, "move", json!({"ids": [glass], "by": [1000, 0], "end": "end"}));
    close(was - volume(&s, host), 4.0 * 2.4 * t, 0.01);
    run(&mut s, "move", json!({"ids": [host], "by": [0, 3000]}));
    close(wall(&s, glass).start.1, 3000.0, 0.01);
    close(was - volume(&s, host), 4.0 * 2.4 * t, 0.01);
    assert!(refused(&mut s, "embed_wall", json!({"ids": [glass]})).contains("already"));
    run(&mut s, "delete", json!({"ids": [glass]}));
    close(volume(&s, host), was, 1e-6);
}

#[test]
fn a_curtain_system_covers_the_faces_of_what_it_stands_on_and_follows_it() {
    let mut s = Session::new();
    let form = one(&run(&mut s, "model_in_place", json!({"boundary": SQUARE, "height": 6000})));
    let skin = one(&run(&mut s, "curtain_system", json!({"ids": [form], "across": 1000, "up": 1500})));
    let b = reach(&s, skin);
    assert!(b[0][0] < 0.0 && b[1][0] > 2000.0 && b[1][2] >= 6000.0 - 1.0, "{b:?}");
    let area = component(&s, skin).family.clone();
    let area = s.model.families[&area].parameters.iter().find(|p| p.name == "Area m2").and_then(|p| p.value.as_f64()).unwrap();
    close(area, 36.0, 0.01);
    run(&mut s, "edit_made", json!({"ids": [form], "height": 9000}));
    assert!(reach(&s, skin)[1][2] > 8900.0, "it grew with it");
    run(&mut s, "curtain_system", json!({"ids": [form], "faces": "top", "glass": 0}));
    // Round a curve an upright each spacing, not one on each facet; up a twist they run on, none along its folds.
    let round = one(&run(
        &mut s,
        "model_in_place",
        json!({"shape": "revolve", "at": [20000, 0], "profile": "cylinder", "width": 7000, "height": 9000}),
    ));
    let skin = one(&run(&mut s, "curtain_system", json!({"ids": [round], "across": 1200, "up": 1500})));
    // Eighteen uprights and seven rings.
    let family = &s.model.families[&component(&s, skin).family];
    let all = family.parameters.iter().find(|p| p.name == "Length").and_then(|p| p.value.as_f64()).unwrap();
    close(all, 18.0 * 9000.0 + 7.0 * 7000.0 * std::f64::consts::PI, 400.0);
}

#[test]
fn a_split_face_lies_on_its_wall_open_where_the_wall_is() {
    let mut s = Session::new();
    let w = one(&run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]], "height": 3000})));
    let p = one(&run(&mut s, "split_face", json!({"id": w, "boundary": [[0, 0], [6000, 0], [6000, 1200], [0, 1200]], "thickness": 10})));
    close(volume(&s, p), 6.0 * 1.2 * 0.01, 0.0005);
    run(&mut s, "window", json!({"wall": w, "offset": 3000, "sill": 600}));
    assert!(volume(&s, p) < 6.0 * 1.2 * 0.01 - 0.001, "the window takes its part of it");
    run(&mut s, "split_face", json!({"id": w, "side": "interior", "boundary": [[0, 0], [1000, 0], [1000, 1000], [0, 1000]]}));
}

#[test]
fn a_sub_division_lies_on_the_ground_and_follows_it() {
    let mut s = Session::new();
    let g = one(&run(
        &mut s,
        "toposolid",
        json!({"boundary": [[0, 0], [20000, 0], [20000, 20000], [0, 20000]], "points": [[0, 0, 0], [20000, 0, 2000], [20000, 20000, 2000], [0, 20000, 0]]}),
    ));
    let r = one(&run(
        &mut s,
        "ground_region",
        json!({"boundary": [[5000, 5000], [15000, 5000], [15000, 15000], [5000, 15000]], "thickness": 100}),
    ));
    let b = reach(&s, r);
    close(b[0][2], 500.0, 1.0);
    close(b[1][2], 1600.0, 1.0);
    close(volume(&s, r), 10.0, 0.05);
    run(&mut s, "form_edit", json!({"id": r, "vertex": 0, "at": [2000, 2000]}));
    close(reach(&s, r)[0][0], 2000.0, 1.0);
    run(&mut s, "move", json!({"ids": [g], "by": [0, 0, 1000]}));
    close(reach(&s, r)[1][2], 2600.0, 1.0);
}

#[test]
fn heads_and_plates_stand_on_their_columns_and_beams_and_follow() {
    let mut s = Session::new();
    let k = one(&run(&mut s, "structural_column", json!({"at": [0, 0], "height": 3000})));
    for kind in ["drop", "capital"] {
        let h = one(&run(&mut s, "column_head", json!({"ids": [k], "kind": kind})));
        close(reach(&s, h)[1][2], 3000.0, 0.1);
        assert!(volume(&s, h) > 0.0);
        run(&mut s, "modify", json!({"id": k, "height": 3500}));
        close(reach(&s, h)[1][2], 3500.0, 0.1);
        run(&mut s, "modify", json!({"id": k, "height": 3000}));
    }
    let b = one(&run(&mut s, "beam", json!({"points": [[0, 0], [6000, 0]], "offset": 3000})));
    let p = one(&run(&mut s, "beam_plates", json!({"ids": [b], "ends": true, "spacing": 2000, "thickness": 10, "past": 20})));
    let g = reach(&s, p);
    close(g[0][0], 0.0, 0.1);
    close(g[1][0], 6000.0, 0.1);
    run(&mut s, "move", json!({"ids": [b], "by": [2000, 0], "end": "end"}));
    close(reach(&s, p)[1][0], 8000.0, 0.1);
}

#[test]
fn slanted_columns_downpipes_and_model_lines_go_where_they_are_drawn() {
    let mut s = Session::new();
    let k = one(&run(&mut s, "slanted_column", json!({"from": [0, 0], "to": [1000, 0], "height": 3000, "width": 200})));
    let b = reach(&s, k);
    close(b[1][0], 1100.0, 1.0);
    close(b[1][2], 3000.0, 0.1);
    let d = one(&run(&mut s, "downpipe", json!({"at": [0, 0], "to": [0, -300], "top": 3000, "shoe": 200})));
    let b = reach(&s, d);
    assert!(b[0][1] < -300.0 && b[1][2] > 2990.0 && b[0][2] < 150.0, "{b:?}");
    run(&mut s, "model_line", json!({"points": [[0, 0], [1000, 0], [1000, 1000, 500]]}));
}

#[test]
fn points_of_forms_move_come_and_go() {
    let mut s = Session::new();
    let f = one(&run(&mut s, "model_in_place", json!({"boundary": SQUARE, "height": 1000})));
    run(&mut s, "form_edit", json!({"id": f, "vertex": 2, "at": [3000, 1000]}));
    close(volume(&s, f), 2.5, 0.01);
    run(&mut s, "form_edit", json!({"id": f, "vertex": 0, "at": [1000, -1000], "insert": true}));
    close(volume(&s, f), 3.5, 0.01);
    run(&mut s, "form_edit", json!({"id": f, "vertex": 1, "remove": true}));
    close(volume(&s, f), 2.5, 0.01);
    // Turned, its points are still where they are seen.
    run(&mut s, "rotate", json!({"ids": [f], "about": [0, 0], "angle": 90}));
    run(&mut s, "form_edit", json!({"id": f, "vertex": 0, "at": [0, -500]}));
    close(reach(&s, f)[0][1], -500.0, 1.0);
    let p = one(&run(&mut s, "model_in_place", json!({"shape": "sweep", "points": [[0, 0], [3000, 0]], "width": 100})));
    run(&mut s, "form_edit", json!({"id": p, "vertex": 1, "z": 1000}));
    assert!(reach(&s, p)[1][2] > 1000.0);
}

#[test]
fn walls_and_columns_split_at_levels_with_what_stands_in_them() {
    let mut s = Session::new();
    run(&mut s, "level_system", json!({"heights": "3000, 2*3000", "from": 0}));
    let w = one(&run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]], "height": 8000, "level": "Level 1"})));
    let win = one(&run(&mut s, "window", json!({"wall": w, "offset": 3000, "sill": 4000})));
    let k = one(&run(&mut s, "structural_column", json!({"at": [0, 3000], "height": 9000, "level": "Level 1"})));
    let was = volume(&s, w);
    let made = run(&mut s, "split_at_levels", json!({"ids": [w, k]}));
    assert!(ids(&made).len() >= 5, "{made}");
    let walls: Vec<Id> = ids(&made).into_iter().filter(|id| s.model.wall(*id).is_some()).collect();
    close(walls.iter().map(|id| volume(&s, *id)).sum(), was, 0.01);
    let Element::Window(o) = &s.model.elements[win] else { panic!() };
    assert_ne!(o.host, s.model.guid(w), "it goes with its storey");
    close(o.sill, 4000.0 - s.model.own_base(wall(&s, s.model.elements.id(o.host).unwrap())), 0.1);
    let low = one(&run(&mut s, "wall", json!({"points": [[0, 9000], [6000, 9000]], "height": 1000, "level": "Level 1"})));
    assert_eq!(run(&mut s, "split_at_levels", json!({"ids": [low]}))["whole"], json!([low]));
}

#[test]
fn walls_runs_and_floors_divide_and_merge_again() {
    let mut s = Session::new();
    let w = one(&run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]], "height": 3000})));
    let was = volume(&s, w);
    let parts = ids(&run(&mut s, "divide", json!({"ids": [w], "count": 4})));
    assert_eq!(parts.len(), 4);
    let back = one(&run(&mut s, "merge", json!({"ids": parts})));
    close(volume(&s, back), was, 1e-6);
    assert_eq!(s.model.elements.values().filter(|e| matches!(e, Element::Wall(_))).count(), 1);
    let parts = ids(&run(&mut s, "divide", json!({"ids": [w], "spacing": 2500, "rest": true, "gap": 20})));
    assert_eq!(parts.len(), 3);
    close(wall(&s, parts[0]).end.0, 2490.0, 0.1);
    let b = one(&run(&mut s, "beam", json!({"points": [[0, 2000], [6000, 2000]], "offset": 3000})));
    let parts = ids(&run(&mut s, "divide", json!({"ids": [b], "count": 3})));
    assert_eq!(parts.len(), 3);
    assert_eq!(ids(&run(&mut s, "merge", json!({"ids": parts}))), [b]);
    let f = one(&run(&mut s, "floor", json!({"boundary": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]]})));
    let area = volume(&s, f);
    let panels = ids(&run(&mut s, "divide", json!({"ids": [f], "spacing": 2000, "across": 2000})));
    assert_eq!(panels.len(), 6);
    close(panels.iter().map(|id| volume(&s, *id)).sum(), area, 1e-6);
    let whole = one(&run(&mut s, "merge", json!({"ids": panels})));
    let Element::Floor(f) = &s.model.elements[whole] else { panic!() };
    close(geom::area(&f.boundary).abs(), 24e6, 1.0);
    assert_eq!(f.boundary.len(), 4, "{:?}", f.boundary);
}

#[test]
fn what_does_not_line_up_is_not_merged() {
    let mut s = Session::new();
    let a = one(&run(&mut s, "wall", json!({"points": [[0, 0], [3000, 0]]})));
    let b = one(&run(&mut s, "wall", json!({"points": [[3000, 500], [6000, 500]]})));
    assert!(refused(&mut s, "merge", json!({"ids": [a, b]})).contains("line"));
    let c = one(&run(&mut s, "wall", json!({"points": [[4000, 0], [6000, 0]]})));
    assert!(refused(&mut s, "merge", json!({"ids": [a, c]})).contains("apart"));
}

#[test]
fn elements_are_spread_evenly() {
    let mut s = Session::new();
    let at = [0, 700, 5000, 9000];
    let k: Vec<Id> = at.iter().map(|x| one(&run(&mut s, "structural_column", json!({"at": [x, 0]})))).collect();
    let r = run(&mut s, "distribute", json!({"ids": k}));
    assert_eq!(r["spacing"], json!(3000.0));
    let x = |s: &Session, id: Id| s.model.elements[id].column().unwrap().at.0;
    assert_eq!(k.iter().map(|id| x(&s, *id)).collect::<Vec<_>>(), [0.0, 3000.0, 6000.0, 9000.0]);
    run(&mut s, "distribute", json!({"ids": k, "spacing": 1000}));
    assert_eq!(x(&s, k[3]), 3000.0);
    let w = one(&run(&mut s, "wall", json!({"points": [[0, 5000], [12000, 5000]]})));
    let o = ids(&run(&mut s, "openings_along", json!({"ids": [w], "count": 4})));
    assert_eq!(o.len(), 4);
    run(&mut s, "move", json!({"ids": [o[1]], "by": [300, 0]}));
    run(&mut s, "distribute", json!({"ids": o}));
}

#[test]
fn an_array_follows_its_path_turning_with_it() {
    let mut s = Session::new();
    let k = one(&run(&mut s, "structural_column", json!({"at": [0, 0]})));
    let made = ids(&run(&mut s, "array_path", json!({"ids": [k], "points": [[0, 0], [6000, 0], [6000, 6000]], "count": 5})));
    assert_eq!(made.len(), 4);
    let last = s.model.elements[*made.last().unwrap()].column().unwrap();
    assert!(last.at.dist(P2(6000.0, 6000.0)) < 0.1 && (last.angle.rem_euclid(180.0) - 90.0).abs() < 0.01, "{last:?}");
}

#[test]
fn a_compound_wall_comes_apart_into_its_layers() {
    let mut s = Session::new();
    run(
        &mut s,
        "type",
        json!({"category": "wall", "name": "Three", "layers": [
        {"function": "finish", "material": "Brick", "thickness": 100}, {"function": "structure", "material": "Concrete", "thickness": 150},
        {"function": "finish", "material": "Plaster", "thickness": 15}]}),
    );
    let w = one(&run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]], "height": 3000, "type": "Three"})));
    run(&mut s, "window", json!({"wall": w, "offset": 3000, "sill": 900}));
    let was = volume(&s, w);
    let parts = ids(&run(&mut s, "create_parts", json!({"ids": [w]})));
    assert_eq!(parts.len(), 3);
    assert!(parts.contains(&w));
    close(parts.iter().map(|id| volume(&s, *id)).sum(), was, 0.01);
    close(reach(&s, parts[0])[1][1], 132.5, 0.1);
}

#[test]
fn selections_are_saved_by_name() {
    let mut s = Session::new();
    let k = one(&run(&mut s, "structural_column", json!({"at": [0, 0]})));
    let b = one(&run(&mut s, "structural_column", json!({"at": [3000, 0]})));
    run(&mut s, "selection_set", json!({"name": "Core", "ids": [k, b]}));
    run(&mut s, "delete", json!({"ids": [b]}));
    assert_eq!(ids(&run(&mut s, "selection_set", json!({"name": "Core"}))), [k]);
    run(&mut s, "selection_set", json!({"name": "Core", "rename": "Lift"}));
    assert_eq!(run(&mut s, "selection_set", json!({}))["sets"][0]["name"], "Lift");
    run(&mut s, "selection_set", json!({"name": "Lift", "delete": true}));
    assert!(s.model.selection_sets.is_empty());
}

#[test]
fn grids_and_levels_are_laid_out_from_their_spacings() {
    let mut s = Session::new();
    let r = run(&mut s, "grid_system", json!({"across": "6000, 2*7200", "up": [5000, 5000], "columns": true}));
    assert_eq!((ids(&r).len(), r["columns"].as_array().unwrap().len()), (7, 12));
    let names: Vec<String> =
        s.model.elements.values().filter_map(|e| if let Element::Grid(g) = e { Some(g.name.clone()) } else { None }).collect();
    assert_eq!(names, ["1", "2", "3", "4", "A", "B", "C"]);
    assert!(refused(&mut s, "grid_system", json!({"across": "600000*1"})).contains("mm"));
    let r = run(&mut s, "level_system", json!({"heights": "3600, 2*3000"}));
    assert!(ids(&r).len() == 3, "{r}");
}

#[test]
fn walls_and_railings_go_round_slabs() {
    let mut s = Session::new();
    let f = one(&run(&mut s, "floor", json!({"boundary": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "offset": 3000})));
    let w = ids(&run(&mut s, "edge_barrier", json!({"ids": [f], "height": 900})));
    assert_eq!(w.len(), 4);
    let b = reach(&s, w[0]);
    close(b[0][2], 3000.0, 0.1);
    close(b[1][2], 3900.0, 0.1);
    let (lo, hi) = w.iter().map(|id| reach(&s, *id)).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), r| (a.min(r[0][0]), b.max(r[1][0])));
    close(lo, 0.0, 0.1);
    close(hi, 6000.0, 0.1);
    assert_eq!(ids(&run(&mut s, "edge_barrier", json!({"ids": [f], "kind": "railing", "edges": [0, 1]}))).len(), 2);
    let r = one(&run(
        &mut s,
        "roof",
        json!({"boundary": [[9000, 0], [15000, 0], [15000, 4000], [9000, 4000]], "slope": 0, "level": "Level 1"}),
    ));
    assert_eq!(ids(&run(&mut s, "edge_barrier", json!({"ids": [r]}))).len(), 4);
}

#[test]
fn a_room_is_lined_open_at_its_doors_and_windows() {
    let mut s = Session::new();
    let w = ids(&run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "closed": true, "height": 3000})));
    run(&mut s, "door", json!({"wall": w[0], "offset": 2000}));
    run(&mut s, "window", json!({"wall": w[1], "offset": 2000, "sill": 900}));
    let room = one(&run(&mut s, "room", json!({"point": [3000, 2000]})));
    run(
        &mut s,
        "type",
        json!({"category": "wall", "name": "Tile", "layers": [{"function": "finish", "material": "Plaster", "thickness": 15}]}),
    );
    let f = ids(&run(&mut s, "finish_walls", json!({"ids": [room], "type": "Tile", "height": 2700})));
    assert_eq!(f.len(), 4);
    let open = f.iter().filter(|id| !ids(&run(&mut s.clone(), "voids_in", json!({"ids": [**id]}))).is_empty()).count();
    assert_eq!(open, 2, "one at the door, one at the window");
}

#[test]
fn cut_and_fill_between_two_grounds() {
    let mut s = Session::new();
    let ring = json!([[0, 0], [10000, 0], [10000, 10000], [0, 10000]]);
    let a = one(&run(&mut s, "toposolid", json!({"boundary": ring})));
    let b = one(&run(&mut s, "toposolid", json!({"boundary": ring, "offset": 500})));
    let r = run(&mut s, "cut_and_fill", json!({"existing": a, "proposed": b}));
    close(r["fill_m3"].as_f64().unwrap(), 50.0, 0.5);
    close(r["cut_m3"].as_f64().unwrap(), 0.0, 0.001);
}

#[test]
fn mullions_take_other_sections() {
    let mut s = Session::new();
    let w = one(&run(&mut s, "wall", json!({"points": [[0, 0], [4500, 0]], "height": 3000, "type": "Curtain Wall"})));
    let was = volume(&s, w);
    let mut seen = vec![was];
    for profile in ["round", "bullnose", "tee", "i", "trapezoid"] {
        run(&mut s, "type", json!({"category": "mullion", "name": "50 x 150", "profile": profile}));
        let v = volume(&s, w);
        assert!(v > 0.0 && v < was - 1e-4 && seen.iter().all(|x| (x - v).abs() > 1e-6), "{profile}: {v} of {was}");
        seen.push(v);
        crate::ifc::export(&s.model);
    }
    run(&mut s, "type", json!({"category": "mullion", "name": "50 x 150", "profile": [[0, 0], [10, 0], [0, 10]]}));
    assert!(volume(&s, w) < was);
    run(&mut s, "type", json!({"category": "mullion", "name": "50 x 150", "profile": "rectangle"}));
    close(volume(&s, w), was, 1e-9);
    assert!(
        refused(
            &mut s,
            "type",
            json!({"category": "mullion", "name": "x", "width": 50, "depth": 50, "profile": [[0, 0], [10, 10], [10, 0], [0, 10]]})
        )
        .contains("section")
    );
}

#[test]
fn a_form_s_solid_is_what_a_file_says() {
    let v = json!({"shape": "blend", "ring": [[0, 0], [1000, 0], [0, 1000]], "height": 100});
    let s: Solid = serde_json::from_value(v).unwrap();
    assert_eq!(
        s,
        Solid::Blend {
            ring: vec![P2(0.0, 0.0), P2(1000.0, 0.0), P2(0.0, 1000.0)],
            height: 100.0,
            scale: 1.0,
            twist: 0.0,
            lean: P2(0.0, 0.0)
        }
    );
    assert!(serde_json::from_value::<Made>(json!({"kind": "embed", "host": "x", "wall": "y"})).is_err());
}

/// Drags handle `h` of element `id` by `by` in the 3D view, as the window does.
fn drag(s: &mut Session, id: Id, h: crate::handles::Handle, by: [f64; 3]) {
    use crate::handles;
    let q = handles::of(&s.model, id).into_iter().find(|(x, _)| *x == h).unwrap_or_else(|| panic!("no {h:?} on {id}")).1;
    let (to, z) = (P2(q[0] + by[0], q[1] + by[1]), q[2] + by[2]);
    assert!(!handles::preview(&s.model, id, h, to, z).is_empty(), "{h:?} shows where it would stand");
    let (c, p) = handles::command(&s.model, id, h, to, z).unwrap_or_else(|| panic!("{h:?} of {id} does nothing"));
    run(s, c, p);
}

#[test]
fn points_and_sides_drag_in_the_3d_view_whatever_the_element() {
    use crate::handles::{self, Handle};
    let mut s = Session::new();
    let ring = json!([[0, 0], [6000, 0], [6000, 4000], [0, 4000]]);
    let slab = one(&run(&mut s, "floor", json!({"boundary": ring})));
    let ceiling = one(&run(&mut s, "ceiling", json!({"boundary": ring})));
    let roof = one(&run(&mut s, "roof", json!({"boundary": ring, "slope": 0, "level": "Level 1"})));
    let ground = one(&run(&mut s, "toposolid", json!({"boundary": ring})));
    let mass = one(&run(&mut s, "mass", json!({"boundary": ring, "height": 5000})));
    let shaft = one(&run(&mut s, "shaft", json!({"boundary": ring, "height": 5000})));
    let form = one(&run(&mut s, "model_in_place", json!({"boundary": ring, "height": 5000})));
    run(&mut s, "rotate", json!({"ids": [form], "about": [0, 0], "angle": 90}));
    let spread = |s: &Session, id: Id| {
        let q: Vec<P2> =
            handles::of(&s.model, id).into_iter().filter(|(h, _)| matches!(h, Handle::Vertex(_))).map(|(_, q)| P2(q[0], q[1])).collect();
        geom::area(&q)
    };
    for id in [slab, ceiling, roof, ground, mass, shaft, form] {
        close(spread(&s, id), 24e6, 1.0);
        let side = handles::of(&s.model, id).into_iter().find(|(h, _)| *h == Handle::Face(1)).unwrap().1;
        let out = handles::arrow(&s.model, id, Handle::Face(1)).unwrap();
        drag(&mut s, id, Handle::Face(1), [out[0] * 1000.0, out[1] * 1000.0, 0.0]);
        close(spread(&s, id), 28e6, 1.0);
        assert!(side[2].is_finite());
        drag(&mut s, id, Handle::Vertex(0), [-500.0, -500.0, 0.0]);
        assert!((spread(&s, id) - 28e6).abs() > 1.0, "{id}");
        drag(&mut s, id, Handle::Top, [0.0, 0.0, 700.0]);
    }
    for id in [mass, form] {
        close(reach(&s, id)[1][2], 5700.0, 0.1);
    }
    run(&mut s, "delete", json!({"ids": [shaft]}));
    close(reach(&s, slab)[1][2], 700.0, 0.1);
    let lean = one(&run(&mut s, "slanted_column", json!({"from": [0, 0], "to": [1000, 0], "height": 3000, "width": 200})));
    run(&mut s, "rotate", json!({"ids": [lean], "about": [0, 0], "angle": 90}));
    drag(&mut s, lean, Handle::Head, [500.0, 0.0, 0.0]);
    close(reach(&s, lean)[1][0], 600.0, 1.0);
    let tube = one(&run(&mut s, "model_in_place", json!({"shape": "sweep", "points": [[0, 0], [3000, 0], [3000, 3000]], "width": 100})));
    drag(&mut s, tube, Handle::Rise(2), [0.0, 0.0, 900.0]);
    drag(&mut s, tube, Handle::Vertex(2), [500.0, 0.0, 0.0]);
    assert!(reach(&s, tube)[1][2] > 900.0 && reach(&s, tube)[1][0] > 3400.0);
    let rail = one(&run(&mut s, "railing", json!({"path": [[0, 9000], [3000, 9000], [3000, 12000]]})));
    drag(&mut s, rail, Handle::Vertex(1), [500.0, 0.0, 0.0]);
    drag(&mut s, rail, Handle::Top, [0.0, 0.0, 300.0]);
    let foot = one(&run(&mut s, "footing", json!({"at": [0, 0]})));
    drag(&mut s, foot, Handle::Place, [500.0, 0.0, 0.0]);
    let w = one(&run(&mut s, "wall", json!({"points": [[0, 20000], [6000, 20000]], "height": 3000})));
    let d = one(&run(&mut s, "door", json!({"wall": w, "offset": 2000})));
    drag(&mut s, d, Handle::Place, [800.0, 0.0, 0.0]);
    let Element::Door(o) = &s.model.elements[d] else { panic!() };
    close(o.offset, 2800.0, 1.0);
    // What a room or a stair shapes isn't pulled apart from it.
    assert!(handles::of(&s.model, 1).is_empty());
}

#[test]
fn a_stair_a_ramp_and_a_curtain_wall_s_grid_drag_in_the_3d_view() {
    use crate::handles::{self, Handle};
    let mut s = Session::new();
    let drag = |s: &mut Session, id: Id, h: Handle, by: [f64; 3]| {
        let q = handles::of(&s.model, id).into_iter().find(|(x, _)| *x == h).unwrap_or_else(|| panic!("{h:?}")).1;
        let (to, z) = (P2(q[0] + by[0], q[1] + by[1]), q[2] + by[2]);
        assert!(!handles::preview(&s.model, id, h, to, z).is_empty(), "{h:?}");
        let (c, p) = handles::command(&s.model, id, h, to, z).unwrap_or_else(|| panic!("{h:?}"));
        run(s, c, p);
    };
    let stair = one(&run(&mut s, "stair", json!({"start": [0, 0], "angle": 0, "height": 3000, "width": 1000})));
    let of = |s: &Session| match s.model.elements.get(stair) {
        Some(Element::Stair(st)) => st.clone(),
        other => panic!("{other:?}"),
    };
    // Its foot, its left side and its top, the last at the height it climbs to.
    let handles = handles::of(&s.model, stair);
    assert_eq!((handles.first().unwrap().1[2], handles.last().unwrap().1[2]), (0.0, 3000.0));
    drag(&mut s, stair, Handle::Stair(0), [500.0, 200.0, 0.0]);
    assert_eq!(of(&s).start, P2(500.0, 200.0));
    drag(&mut s, stair, Handle::Stair(1), [0.0, 100.0, 0.0]);
    close(of(&s).width, 1200.0, 1.0);
    let ramp = one(&run(&mut s, "ramp", json!({"start": [0, 5000], "angle": 0, "height": 500, "width": 1500})));
    drag(&mut s, ramp, Handle::Place, [100.0, 0.0, 0.0]);
    assert!(matches!(s.model.elements.get(ramp), Some(Element::Ramp(r)) if r.start == P2(100.0, 5000.0)));
    let wall = one(&run(&mut s, "wall", json!({"points": [[0, 9000], [9000, 9000]], "height": 4000, "type": "Curtain Wall"})));
    let lines = |s: &Session, way: &str| -> Vec<f64> {
        let l = crate::curtain::layout(&s.model, s.model.wall(wall).unwrap());
        let of = if way == "vertical" { l.columns } else { l.rows };
        of.iter().skip(1).map(|x| x.from).collect()
    };
    let (up, across) = (lines(&s, "vertical"), lines(&s, "horizontal"));
    assert!(!up.is_empty() && !across.is_empty(), "{up:?} {across:?}");
    drag(&mut s, wall, Handle::Column(0), [200.0, 0.0, 0.0]);
    close(lines(&s, "vertical")[0], up[0] + 200.0, 1.0);
    // Moved again, by hand now.
    drag(&mut s, wall, Handle::Column(0), [-100.0, 0.0, 0.0]);
    close(lines(&s, "vertical")[0], up[0] + 100.0, 1.0);
    drag(&mut s, wall, Handle::Row(0), [0.0, 0.0, 150.0]);
    close(lines(&s, "horizontal")[0], across[0] + 150.0, 1.0);
}

#[test]
fn a_turned_or_staggered_curtain_wall_has_points_to_drag() {
    use crate::curtain::{CurtainLayout, Direction, layout};
    use crate::handles::{self, Handle};
    let mut s = Session::new();
    // Diamonds, and a brick bond.
    for (name, angle, rows) in
        [("Diamond", 45.0, json!({"segments": [1000.0]})), ("Brick", 0.0, json!({"segments": [1000.0, 1000.0], "offsets": [0.0, 500.0]}))]
    {
        let l: CurtainLayout = s.model.types.wall["Curtain Wall"].curtain.clone().unwrap();
        let mut v = serde_json::to_value(&l).unwrap();
        let d = serde_json::to_value(Direction { segments: vec![1000.0], ..l.columns.clone() }).unwrap();
        v["columns"] = d.clone();
        v["rows"] = d;
        for (k, x) in rows.as_object().unwrap() {
            v["rows"][k] = x.clone();
        }
        let n = v["rows"]["segments"].as_array().unwrap().len();
        v["angle"] = json!(angle);
        let panel = l.panels.iter().flatten().flatten().next().unwrap();
        let pick = serde_json::to_value(l.vertical.iter().flatten().flatten().next().unwrap()).unwrap();
        v["panels"] = json!(vec![json!([panel]); n]);
        v["vertical"] = json!(vec![json!([pick]); n]);
        v["horizontal"] = json!(vec![json!([pick]); n]);
        run(&mut s, "type", json!({"category": "wall", "name": name, "curtain": v}));
        let wall = one(&run(&mut s, "wall", json!({"points": [[0, 9000], [9000, 9000]], "height": 6000, "type": name})));
        let made = |s: &Session| layout(&s.model, s.model.wall(wall).unwrap());
        assert!(made(&s).free);
        let parts = made(&s).parts.len();
        let held = handles::of(&s.model, wall);
        for h in [Handle::Column(0), Handle::Row(0), Handle::PatternAlong, Handle::PatternUp, Handle::PatternTurn] {
            assert!(held.iter().any(|(x, _)| *x == h), "{name}: {h:?}");
        }
        // A line goes as far square to itself as it is dragged, and the rest stay.
        let (k, line) = made(&s).columns.iter().enumerate().skip(1).map(|(k, x)| (k, x.index)).nth(2).unwrap();
        let was = made(&s).columns[k].from;
        let on = handles::line_of(&s.model, s.model.wall(wall).unwrap(), line, true).unwrap();
        drag(&mut s, wall, on, [200.0, 0.0, 200.0]);
        let now: Vec<f64> = made(&s).columns.iter().map(|x| x.from).collect();
        let want = was + if angle == 0.0 { 200.0 } else { 200.0 * 0.5_f64.sqrt() };
        assert!(now.iter().any(|x| (x - want).abs() < 1.5), "{name}: {was} to {want}: {now:?}");
        // The whole pattern goes on with its hold, and back.
        drag(&mut s, wall, Handle::PatternAlong, [300.0, 0.0, 0.0]);
        drag(&mut s, wall, Handle::PatternUp, [0.0, 0.0, 250.0]);
        let moved = s.model.wall(wall).unwrap().curtain.as_ref().unwrap().pattern.unwrap();
        let (sin, cos) = f64::to_radians(angle).sin_cos();
        close(moved.columns, 300.0 * cos + 250.0 * sin, 1.0);
        close(moved.rows, -300.0 * sin + 250.0 * cos, 1.0);
        assert!(made(&s).parts.len() > parts / 2);
        drag(&mut s, wall, Handle::PatternTurn, [0.0, 0.0, 200.0]);
        let turned = made(&s).turn.to_degrees();
        // Its hold is 1000 mm out on the line nearest level: a diamond's goes down to the right.
        close(turned, if angle == 0.0 { 11.5 } else { 54.5 }, 0.1);
        run(&mut s, "curtain_pattern", json!({"wall": wall, "reset": true}));
        close(made(&s).turn.to_degrees(), angle, 1e-9);
        // Its glass and its bars cover it as they did, whatever was moved.
        assert!(s.execute("curtain_pattern", &json!({"wall": wall, "angle": 1e9})).is_err());
    }
    let plain = one(&run(&mut s, "wall", json!({"points": [[0, 0], [9000, 0]], "height": 6000, "type": "Curtain Wall"})));
    assert!(s.execute("curtain_pattern", &json!({"wall": plain, "angle": 10})).is_err());
}

fn parameter(s: &Session, id: Id, name: &str) -> f64 {
    s.model.families[&component(s, id).family].parameters.iter().find(|p| p.name == name).and_then(|p| p.value.as_f64()).unwrap()
}

#[test]
fn a_cladding_is_panels_with_open_joints_that_meet_at_corners_and_leave_openings() {
    let mut s = Session::new();
    let w = one(&run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]], "height": 3000})));
    let k = one(&run(&mut s, "cladding", json!({"ids": [w], "across": 1000, "up": 500, "joint": 10, "thickness": 20, "out": 60})));
    close(parameter(&s, k, "Panels"), 36.0, 0.1);
    // Six by six, 10 mm between two.
    close(parameter(&s, k, "Area m2"), (6.0 - 0.05) * (3.0 - 0.05), 0.001);
    close(volume(&s, k), (6.0 - 0.05) * (3.0 - 0.05) * 0.02, 0.0005);
    let (own, b) = (reach(&s, w), reach(&s, k));
    close(b[1][1] - own[1][1], 70.0, 0.1);
    close(b[0][1] - own[1][1], 50.0, 0.1);
    let whole = volume(&s, k);
    run(&mut s, "window", json!({"wall": w, "offset": 3000, "sill": 900}));
    assert!(volume(&s, k) < whole - 0.01, "open where the window is");
    run(&mut s, "edit_made", json!({"ids": [k], "stagger": 0.5}));
    run(&mut s, "modify", json!({"id": w, "height": 4000}));
    close(reach(&s, k)[1][2], 4000.0, 0.1);
    // Round a box its panels meet at the corners, half a joint short of it on either side.
    let form =
        one(&run(&mut s, "model_in_place", json!({"boundary": [[20000, 0], [22000, 0], [22000, 2000], [20000, 2000]], "height": 3000})));
    let k = one(&run(&mut s, "cladding", json!({"ids": [form], "across": 0, "up": 0, "joint": 10, "thickness": 20, "out": 60})));
    close(parameter(&s, k, "Panels"), 4.0, 0.1);
    let b = reach(&s, k);
    close(b[0][0], 20000.0 - 70.0, 0.1);
    close(volume(&s, k), 4.0 * 3.0 * 0.02 * (2.0 - 0.01) * (2.12 / 2.0), 0.003);
    let round = one(&run(
        &mut s,
        "model_in_place",
        json!({"shape": "revolve", "at": [30000, 0], "profile": "cylinder", "width": 7000, "height": 3000}),
    ));
    let k = one(&run(&mut s, "cladding", json!({"ids": [round], "across": 1200, "up": 1000})));
    assert!(parameter(&s, k, "Area m2") > 60.0);
}

#[test]
fn spiders_stand_behind_the_crossings_of_the_glass_they_hold() {
    let mut s = Session::new();
    let w = one(&run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]], "height": 4000})));
    let bare = one(&run(&mut s, "cladding", json!({"ids": [w], "across": 2000, "up": 2000, "out": 200})));
    let k = one(&run(&mut s, "cladding", json!({"ids": [w], "across": 2000, "up": 2000, "out": 200, "spiders": true})));
    let forms = |id| s.model.families[&component(&s, id).family].forms.len();
    assert_eq!((forms(bare), forms(k)), (1, 2));
    let b = reach(&s, k);
    assert!(b[0][1] < reach(&s, bare)[0][1] - 50.0, "{b:?}");
    let e = refused(&mut s, "cladding", json!({"ids": [w], "stagger": 2}));
    assert!(e.contains("stagger"), "{e}");
}

#[test]
fn a_mesh_lies_in_its_slab_clear_of_its_faces_and_openings() {
    let mut s = Session::new();
    let f = one(&run(&mut s, "floor", json!({"boundary": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]]})));
    let slab = reach(&s, f);
    let made = ids(&run(&mut s, "reinforcement_mesh", json!({"ids": [f], "face": "both", "wires": 10, "spacing": 200, "cover": 30})));
    assert_eq!(made.len(), 2);
    for id in &made {
        let b = reach(&s, *id);
        assert!(b[0][2] > slab[0][2] + 29.0 && b[1][2] < slab[1][2] - 29.0, "{b:?} in {slab:?}");
        close(b[0][0], 30.0, 0.2);
        close(b[1][1], 2970.0, 0.2);
    }
    // 15 wires 3.94 m long and 20 of 2.94 m, 0.617 kg/m.
    close(parameter(&s, made[0], "Weight kg"), (15.0 * 3.94 + 20.0 * 2.94) * 0.6165, 0.5);
    run(&mut s, "edit_made", json!({"ids": [made[0]], "spacing": 100}));
    assert!(parameter(&s, made[0], "Weight kg") > 140.0);
    let w = one(&run(&mut s, "wall", json!({"points": [[0, 9000], [4000, 9000]], "height": 3000})));
    let m = ids(&run(&mut s, "reinforcement_mesh", json!({"ids": [w], "wires": [8, 6], "spacing": [200, 300]})));
    assert_eq!(m.len(), 2);
    let own = reach(&s, w);
    for id in m {
        let b = reach(&s, id);
        assert!(b[0][1] > own[0][1] && b[1][1] < own[1][1], "{b:?} in {own:?}");
    }
    let e = refused(&mut s, "reinforcement_mesh", json!({"ids": [w], "face": "top"}));
    assert!(e.contains("exterior"), "{e}");
}

#[test]
fn a_steel_connection_stands_on_the_face_of_the_column_its_beam_runs_into() {
    let mut s = Session::new();
    let k = one(&run(&mut s, "structural_column", json!({"at": [0, 0], "height": 4000})));
    let b = one(&run(&mut s, "beam", json!({"points": [[0, 0], [6000, 0]], "offset": 3000})));
    let face = reach(&s, k)[1][0];
    for (kind, _) in crate::made::JOININGS {
        let j = one(&run(&mut s, "steel_connection", json!({"ids": [b], "kind": kind, "end": "start"})));
        assert!(volume(&s, j) > 0.0, "{kind}");
        if kind == "end_plate" {
            let Some(Made::Joint { support, .. }) = component(&s, j).made.as_deref() else { panic!() };
            assert_eq!(support.and_then(|g| s.model.elements.id(g)), Some(k));
            close(component(&s, j).at.0, face, 0.1);
            run(&mut s, "edit_made", json!({"ids": [j], "thickness": 25, "rows": 3}));
            run(&mut s, "delete", json!({"ids": [k]}));
            close(component(&s, j).at.0, 0.0, 0.1);
            run(&mut s, "undo", json!({}));
            close(component(&s, j).at.0, face, 0.1);
        }
    }
    let both = ids(&run(&mut s, "steel_connection", json!({"ids": [b]})));
    assert_eq!(both.len(), 2);
    run(&mut s, "delete", json!({"ids": [b]}));
    assert!(both.iter().all(|id| s.model.elements.get(*id).is_none()), "they go with their beam");
}

#[test]
fn a_path_over_the_ground_lies_on_it_with_its_kerbs() {
    let mut s = Session::new();
    run(
        &mut s,
        "toposolid",
        json!({"boundary": [[0, 0], [20000, 0], [20000, 20000], [0, 20000]], "points": [[0, 0, 0], [20000, 0, 2000], [20000, 20000, 2000], [0, 20000, 0]]}),
    );
    let made = ids(&run(
        &mut s,
        "path",
        json!({"points": [[2000, 5000], [12000, 5000], [12000, 15000]], "width": 2000, "ground": true, "kerb_width": 100}),
    ));
    assert_eq!(made.len(), 3);
    let b = reach(&s, made[0]);
    close(b[0][2], 200.0, 1.0);
    close(b[1][2], 1380.0, 1.0);
    let e = refused(&mut s, "path", json!({"points": [[50000, 5000], [60000, 5000]], "ground": true}));
    assert!(e.contains("toposolid"), "{e}");
}

#[test]
fn a_wall_type_s_sweeps_run_along_every_wall_of_it() {
    let mut s = Session::new();
    let walls = ids(&run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0], [6000, 4000]], "height": 3000, "type": "Generic - 200mm"})));
    let r = run(&mut s, "wall_sweep", json!({"ids": [walls[0]], "width": 30, "depth": 100, "height": 1000, "in_type": true}));
    assert_eq!(r["types"], json!(["Generic - 200mm"]));
    let sweeps = |s: &Session| -> Vec<Id> {
        s.model.elements.iter().filter(|(_, e)| matches!(e, Element::Component(c) if c.made.is_some())).map(|(id, _)| *id).collect()
    };
    let all = sweeps(&s);
    assert_eq!(all.len(), 1);
    let hosts = |s: &Session| component(s, sweeps(s)[0]).made.as_deref().unwrap().hosts().len();
    assert_eq!(hosts(&s), 2);
    run(&mut s, "wall", json!({"points": [[0, 9000], [6000, 9000]], "height": 3000, "type": "Generic - 200mm"}));
    assert_eq!((sweeps(&s).len(), hosts(&s)), (1, 3), "a wall drawn since has it too");
    // Changed anywhere it is changed in the type; deleted, it is off the type.
    run(&mut s, "edit_made", json!({"ids": [all[0]], "height": 2000}));
    assert_eq!(s.model.types.wall["Generic - 200mm"].sweeps[0].height, 2000.0);
    close(reach(&s, sweeps(&s)[0])[0][2], 2000.0, 0.1);
    run(&mut s, "wall_reveal", json!({"ids": [walls[0]], "height": 500, "in_type": true}));
    assert_eq!(sweeps(&s).len(), 2);
    run(&mut s, "modify", json!({"ids": [walls[1]], "type": "Exterior - 300mm"}));
    assert_eq!(hosts(&s), 2);
    run(&mut s, "delete", json!({"ids": [all[0]]}));
    assert_eq!(s.model.types.wall["Generic - 200mm"].sweeps.len(), 1);
    assert_eq!(sweeps(&s).len(), 1);
    run(&mut s, "undo", json!({}));
    assert_eq!(sweeps(&s).len(), 2);
    run(&mut s, "type", json!({"category": "wall", "name": "Generic - 200mm", "sweeps": null}));
    assert!(sweeps(&s).is_empty());
}

#[test]
fn a_mullion_type_takes_the_section_lines_draw() {
    let mut s = Session::new();
    let lines = ids(&run(
        &mut s,
        "detail_line",
        json!({"view": "Level 1", "points": [[0, 0], [60, 0], [60, 100], [30, 150], [0, 100]], "closed": true}),
    ));
    let r = run(&mut s, "mullion_profile", json!({"ids": lines, "name": "Fin"}));
    assert_eq!((r["width"].as_f64(), r["depth"].as_f64()), (Some(60.0), Some(150.0)));
    let Some(crate::curtain::Section::Drawn(ring)) = s.model.types.mullion["Fin"].section() else { panic!("not drawn") };
    assert_eq!(ring.len(), 5);
    // Drawn a line at a time, the same.
    let mut each = Vec::new();
    for (a, b) in [([0, 0], [60, 0]), ([60, 0], [60, 100]), ([60, 100], [0, 100]), ([0, 100], [0, 0])] {
        each.extend(ids(&run(&mut s, "detail_line", json!({"view": "Level 1", "points": [a, b]}))));
    }
    let r = run(&mut s, "mullion_profile", json!({"ids": each, "corner": true}));
    assert_eq!((r["category"].as_str(), r["width"].as_f64()), (Some("cornermullion"), Some(60.0)));
    let open = ids(&run(&mut s, "detail_line", json!({"view": "Level 1", "points": [[0, 0], [60, 0], [60, 100]]})));
    let e = refused(&mut s, "mullion_profile", json!({"ids": open}));
    assert!(e.contains("don't close"), "{e}");
}

#[test]
fn a_curtain_system_s_grid_slants_or_turns_and_cladding_turns_on_flat_faces() {
    let mut s = Session::new();
    let form = one(&run(&mut s, "model_in_place", json!({"boundary": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "height": 3000})));
    let grid = one(&run(&mut s, "curtain_system", json!({"ids": [form], "faces": "top", "across": 1000, "up": 1000, "glass": 0})));
    let section = 0.05 * 0.15;
    // The edges, 5 bars of 4 m and 3 of 6 m.
    close(volume(&s, grid) / section, 20.0 + 20.0 + 18.0, 0.1);
    run(&mut s, "edit_made", json!({"id": grid, "pattern": "diagrid"}));
    // Diamonds 1 m wide and high: lines 0.7071 m apart over 24 m2, each way, less what lies within a mullion of the corners.
    close(volume(&s, grid) / section, 20.0 + 2.0 * 24.0 / 0.5f64.sqrt(), 3.0);
    run(&mut s, "edit_made", json!({"id": grid, "pattern": "grid", "angle": 30}));
    close(volume(&s, grid) / section, 20.0 + 2.0 * 24.0, 5.0);
    run(&mut s, "edit_made", json!({"id": grid, "angle": 0}));
    close(volume(&s, grid) / section, 58.0, 0.1);
    let clad = one(&run(&mut s, "cladding", json!({"ids": [form], "faces": "top", "across": 1000, "up": 500, "joint": 0})));
    close(volume(&s, clad), 24.0 * 0.02, 0.001);
    run(&mut s, "edit_made", json!({"id": clad, "angle": 45}));
    close(volume(&s, clad), 24.0 * 0.02, 0.001);
    // Round a curve they stay upright.
    let round = one(&run(
        &mut s,
        "model_in_place",
        json!({"shape": "revolve", "at": [20000, 0], "profile": "cylinder", "width": 6000, "height": 4000}),
    ));
    assert!(refused(&mut s, "curtain_system", json!({"ids": [round], "pattern": "diagrid"})).contains("curved"));
    assert!(refused(&mut s, "cladding", json!({"ids": [round], "faces": "sides", "angle": 10})).contains("curved"));
}

#[test]
fn a_beam_is_coped_round_the_one_it_runs_into() {
    let mut s = Session::new();
    run(&mut s, "type", json!({"category": "beam", "name": "I", "width": 200, "depth": 400, "shape": "i", "web": 10, "flange": 16}));
    let main = one(&run(&mut s, "beam", json!({"points": [[0, -2000], [0, 2000]], "type": "I", "offset": 3000})));
    let cut = one(&run(&mut s, "beam", json!({"points": [[0, 0], [4000, 0]], "type": "I", "offset": 3000})));
    let far = one(&run(&mut s, "beam", json!({"points": [[0, 6000], [4000, 6000]], "type": "I", "offset": 3000})));
    let (was, other) = (volume(&s, cut), volume(&s, main));
    let made = one(&run(&mut s, "cope", json!({"ids": [cut], "by": main, "gap": 10})));
    // Each flange 110 mm back from the middle line, the web 15 in it and 110 for 10 mm past the flanges.
    let flanges = 2.0 * 0.2 * 0.016 * 0.110;
    let web = 0.01 * ((0.4 - 0.032 - 0.02) * 0.015 + 0.02 * 0.110);
    // It runs on to the middle line, where a joint stopped it at the other's flanges.
    let whole = 4.0 * (2.0 * 0.2 * 0.016 + 0.01 * (0.4 - 0.032));
    let coped = volume(&s, cut);
    close(whole - coped, flanges + web, 1e-5);
    close(volume(&s, main), other, 1e-9);
    // The IFC file has the cut as openings in the coped beam alone.
    let ifc = crate::ifc::export(&s.model);
    let beam =
        ifc.lines().find(|l| l.contains("=IFCBEAM(") && l.contains(&format!("'{cut}'"))).unwrap().split('=').next().unwrap().to_string();
    let voids: Vec<&str> = ifc.lines().filter(|l| l.contains("=IFCRELVOIDSELEMENT(")).collect();
    assert!(voids.len() == 1 && voids[0].contains(&format!(",{beam},")), "{beam} {voids:?}");
    // It goes with the beam it is cut by, and closes when it is deleted.
    run(&mut s, "edit_made", json!({"ids": [made], "gap": 30}));
    assert!(coped - volume(&s, cut) > 1e-4);
    run(&mut s, "delete", json!({"ids": [made]}));
    close(volume(&s, cut), was, 1e-9);
    assert!(refused(&mut s, "cope", json!({"ids": [far], "by": main})).contains("don't meet"));
    assert!(refused(&mut s, "cope", json!({"ids": [cut], "by": cut})).contains("itself"));
}

#[test]
fn a_slab_divided_through_its_openings_keeps_them_as_notches() {
    let mut s = Session::new();
    let slab = json!({"boundary": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]],
        "openings": [[[2500, 1000], [3500, 1000], [3500, 2000], [2500, 2000]], [[4000, 500], [5000, 500], [5000, 1500], [4000, 1500]]]});
    let area = |s: &Session, id: Id| match s.model.elements.get(id) {
        Some(Element::Floor(f)) => {
            crate::geom::area(&f.boundary).abs() - f.openings.iter().map(|h| crate::geom::area(h).abs()).sum::<f64>()
        }
        _ => panic!(),
    };
    // Through the middle of the one, and along the side of the other.
    for (count, most) in [(2, 11_500_000.0), (3, 8_000_000.0)] {
        let id = one(&run(&mut s, "floor", slab.clone()));
        let parts = ids(&run(&mut s, "divide", json!({"ids": [id], "count": count})));
        assert_eq!(parts.len(), count);
        let areas: Vec<f64> = parts.iter().map(|p| area(&s, *p)).collect();
        close(areas.iter().sum::<f64>(), 22_000_000.0, 1.0);
        assert!(areas.iter().all(|a| *a <= most + 1.0), "{areas:?}");
        close(parts.iter().map(|p| volume(&s, *p)).sum::<f64>(), 22.0 * 0.2, 1e-6);
        run(&mut s, "delete", json!({"ids": parts}));
    }
    // An opening whose legs cross the line twice is refused, with the reason.
    let u = json!({"boundary": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "openings":
        [[[1000, 1000], [5000, 1000], [5000, 3000], [4000, 3000], [4000, 1500], [2000, 1500], [2000, 3000], [1000, 3000]]]});
    let id = one(&run(&mut s, "floor", u));
    assert!(refused(&mut s, "split", json!({"id": id, "at": [0, 2000], "to": [6000, 2000]})).contains("more than once"));
}
