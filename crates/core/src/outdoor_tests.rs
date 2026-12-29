//! The Facade and the Landscape tabs' commands and families, driven as an agent would.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
use crate::model::{Element, Id};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn ids(v: &Value) -> Vec<Id> {
    v["ids"].as_array().unwrap().iter().map(|i| i.as_u64().unwrap()).collect()
}

fn components(s: &Session, made: &[Id]) -> Vec<(P2, f64, f64)> {
    made.iter()
        .map(|id| match s.model.elements.get(*id) {
            Some(Element::Component(c)) => (c.at, c.angle, c.offset),
            other => panic!("{other:?}"),
        })
        .collect()
}

/// How far a component's solid reaches: its least and its greatest corner.
fn reach(s: &Session, id: Id) -> ([f64; 3], [f64; 3]) {
    let mut out = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for q in crate::view3d::solids(&s.model).iter().filter(|x| x.owner() == id).flat_map(|x| x.corners()) {
        for k in 0..3 {
            out.0[k] = out.0[k].min(q[k]);
            out.1[k] = out.1[k].max(q[k]);
        }
    }
    out
}

#[test]
fn the_landscape_and_facade_sets_load_once_with_their_materials() {
    let mut s = Session::default();
    assert!(!s.model.families.contains_key("Broadleaf Tree"), "a project of neither doesn't list them");
    let r = run(&mut s, "symbol_set", json!({"set": "landscape"}));
    assert_eq!(r["loaded"].as_array().unwrap().len(), 11, "{r}");
    assert!(s.model.materials.contains_key("Foliage"));
    let r = run(&mut s, "symbol_set", json!({"set": "landscape"}));
    assert_eq!((r["loaded"].as_array().unwrap().len(), r["kept"].as_array().unwrap().len()), (0, 11));
    run(&mut s, "symbol_set", json!({"set": "facade"}));
    // Each type of each builds, stands on the ground and is as high as it says.
    let families: Vec<(String, Vec<String>)> = s
        .model
        .families
        .iter()
        .filter(|(_, f)| matches!(serde_json::to_value(f.category).unwrap().as_str(), Some("planting" | "siteitem" | "shading")))
        .map(|(n, f)| (n.clone(), f.types.keys().cloned().collect()))
        .collect();
    assert_eq!(families.len(), 11, "{families:?}");
    for (family, types) in families {
        for ty in types {
            let c = run(&mut s, "component", json!({"family": family, "type": ty, "at": [0, 0]}));
            let id = c["id"].as_u64().unwrap();
            let (lo, hi) = reach(&s, id);
            assert!(lo[2].abs() < 0.1 && hi[2] > 250.0, "{family}: {ty}: {lo:?} {hi:?}");
        }
    }
}

#[test]
fn a_path_is_a_floor_as_wide_as_it_says_with_a_kerb_each_side() {
    let mut s = Session::default();
    let r = run(&mut s, "path", json!({"points": [[0, 0], [10000, 0], [10000, 8000]], "width": 2000, "kerb_width": 100}));
    let Some(Element::Floor(f)) = s.model.elements.get(r["id"].as_u64().unwrap()) else { panic!("{r}") };
    // Two legs of 10 and 8 m along the middle, 2 m wide, mitred: what the corner takes off one side the other has.
    assert!((crate::geom::area(&f.boundary).abs() - 36e6).abs() < 1.0, "{}", crate::geom::area(&f.boundary));
    let kerb = r["kerb"][0].as_u64().unwrap();
    let Some(Element::Component(k)) = s.model.elements.get(kerb) else { panic!("no kerb") };
    let form = &s.model.families[&k.family].forms;
    // Up 100 over the path along its sides, and none over its ends.
    let pts: Vec<[f64; 3]> = form.iter().flat_map(|f| f.mesh.iter().flatten().copied()).collect();
    let world = |q: &[f64; 3]| (q[0] + k.at.0, q[1] + k.at.1);
    assert!(pts.iter().all(|q| world(q).0 > -0.01), "nothing before its start: it is open there");
    let (lo, hi) = pts.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| (a.min(q[2]), b.max(q[2])));
    assert!((hi - lo - 300.0).abs() < 0.1, "{lo} to {hi}");
    // Closed, it goes round: a ring with a hole in it.
    let r = run(
        &mut s,
        "path",
        json!({"points": [[0, 20000], [10000, 20000], [10000, 30000], [0, 30000], [0, 20000]], "width": 1000, "kerb_width": 100}),
    );
    let Some(Element::Floor(f)) = s.model.elements.get(r["id"].as_u64().unwrap()) else { panic!("{r}") };
    assert_eq!(f.openings.len(), 1);
    assert!((crate::geom::area(&f.boundary).abs() - 121e6).abs() < 1.0);
    let e = s.execute("path", &json!({"points": [[0, 0]]})).unwrap_err();
    assert!(e.contains("2 points"), "{e}");
}

#[test]
fn trees_stand_evenly_along_a_line_and_turn_with_it() {
    let mut s = Session::default();
    run(&mut s, "symbol_set", json!({"set": "landscape"}));
    let line = json!([[0, 0], [10000, 0], [10000, 10000]]);
    let r = run(&mut s, "place_along", json!({"family": "Shrub: 600", "points": line, "spacing": 6000}));
    let at = components(&s, &ids(&r));
    assert_eq!(r["spacing"], json!(5000.0));
    assert_eq!(
        at.iter().map(|c| (c.0.0, c.0.1)).collect::<Vec<_>>(),
        [(0.0, 0.0), (5000.0, 0.0), (10000.0, 0.0), (10000.0, 5000.0), (10000.0, 10000.0)]
    );
    assert_eq!((at[1].1, at[3].1), (0.0, 90.0));
    // So many, beside the line to its right; and round a closed one, none twice.
    let r = run(&mut s, "place_along", json!({"family": "Bollard", "points": [[0, 0], [9000, 0]], "count": 4, "side": 500, "group": true}));
    assert_eq!(
        components(&s, &ids(&r)).iter().map(|c| (c.0.0, c.0.1)).collect::<Vec<_>>(),
        [(0.0, -500.0), (3000.0, -500.0), (6000.0, -500.0), (9000.0, -500.0)]
    );
    assert!(r["group"].is_u64());
    let r =
        run(&mut s, "place_along", json!({"family": "Bench", "points": [[0, 0], [4000, 0], [4000, 4000], [0, 4000], [0, 0]], "count": 4}));
    assert_eq!(ids(&r).len(), 4);
    let e = s.execute("place_along", &json!({"family": "Bench", "points": [[0, 0], [1000000, 0]], "spacing": 50})).unwrap_err();
    assert!(e.contains("5000"), "{e}");
}

#[test]
fn fins_and_louvres_stand_out_from_the_exterior_face() {
    let mut s = Session::default();
    // Drawn west to east, a wall's exterior is on its left: north.
    let w = ids(&run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]], "height": 3000})))[0];
    let (_, high) = reach(&s, w);
    let r = run(&mut s, "sunshade", json!({"ids": [w], "spacing": 1000, "depth": 400, "out": 100, "group": true}));
    let fins = ids(&r);
    assert_eq!(fins.len(), 7);
    assert!(r["group"].is_u64());
    for id in &fins {
        let (lo, hi) = reach(&s, *id);
        assert!((lo[1] - high[1] - 100.0).abs() < 0.1 && (hi[1] - high[1] - 500.0).abs() < 0.1, "{lo:?} {hi:?} off {high:?}");
        assert!(lo[2].abs() < 0.1 && (hi[2] - 3000.0).abs() < 0.1);
    }
    let r = run(&mut s, "sunshade", json!({"ids": [w], "kind": "louvres", "spacing": 500, "from": 1000, "to": 2200, "group": true}));
    let louvres = ids(&r);
    assert_eq!(louvres.len(), 3, "1000, 1500 and 2000");
    let (lo, hi) = reach(&s, louvres[0]);
    assert!((lo[2] - 1000.0).abs() < 0.1 && (hi[2] - 1050.0).abs() < 0.1 && (hi[1] - high[1] - 300.0).abs() < 0.1, "{lo:?} {hi:?}");
    // One size of fin is one type, made once; an unlike material is another.
    run(&mut s, "sunshade", json!({"ids": [w], "spacing": 2000, "depth": 400}));
    assert_eq!(s.model.families["Vertical Fin"].types.len(), 2);
    let e = s.execute("sunshade", &json!({"ids": [w], "from": 4000})).unwrap_err();
    assert!(e.contains("3000 mm high"), "{e}");
}

#[test]
fn a_coping_caps_the_wall_past_both_faces_and_follows_it() {
    let mut s = Session::default();
    let w = ids(&run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]], "height": 1000})))[0];
    let (wl, wh) = reach(&s, w);
    let c = ids(&run(&mut s, "coping", json!({"ids": [w], "overhang": 50, "thickness": 80})))[0];
    let (lo, hi) = reach(&s, c);
    assert!((wl[1] - lo[1] - 50.0).abs() < 0.1 && (hi[1] - wh[1] - 50.0).abs() < 0.1, "{lo:?} {hi:?} on {wl:?} {wh:?}");
    assert!((lo[2] - 1000.0).abs() < 0.1 && (hi[2] - 1080.0).abs() < 0.1);
    run(&mut s, "modify", json!({"id": w, "height": 1200}));
    assert!((reach(&s, c).0[2] - 1200.0).abs() < 0.1, "raised, it takes its coping up");
}

#[test]
fn the_window_wall_ratio_counts_glass_by_the_way_a_wall_looks() {
    let mut s = Session::default();
    let north = ids(&run(&mut s, "wall", json!({"points": [[0, 0], [10000, 0]], "height": 3000})))[0];
    let east = ids(&run(&mut s, "wall", json!({"points": [[20000, 10000], [20000, 0]], "height": 3000})))[0];
    let win = run(&mut s, "window", json!({"wall": north, "offset": 5000}));
    let size = s.model.opening_dims(s.model.elements.get(win["id"].as_u64().unwrap()).unwrap()).unwrap();
    let glass = size.width * size.height / 1e6;
    let r = run(&mut s, "window_wall_ratio", json!({"ids": [north, east]}));
    assert!((r["north"]["glass_m2"].as_f64().unwrap() - glass).abs() < 0.01, "{r}");
    assert_eq!(
        (r["north"]["wall_m2"].as_f64(), r["east"]["wall_m2"].as_f64(), r["wall_m2"].as_f64()),
        (Some(30.0), Some(30.0), Some(60.0)),
        "{r}"
    );
    assert_eq!((r["east"]["percent"].as_f64(), r["south"]["wall_m2"].as_f64()), (Some(0.0), Some(0.0)));
    assert!((r["percent"].as_f64().unwrap() - glass / 60.0 * 100.0).abs() < 0.02, "{r}");
}

#[test]
fn a_survey_s_points_make_the_ground_near_the_project_s_zero() {
    let mut s = Session::default();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("survey.csv");
    // Numbered, headed, coded, and in a national grid's metres.
    std::fs::write(&path, "Point,E,N,Z,Code\n1,500000.5,2100000.0,100.0,GL\n2,500040.5,2100000.0,101.0,GL\n3,500040.5,2100030.0,103.5,GL\n4,500000.5,2100030.0,102.0,GL\n5,500020.5,2100015.0,104.0,GL\n").unwrap();
    let r = run(&mut s, "survey_terrain", json!({"path": path.to_string_lossy()}));
    assert_eq!((r["points"].as_u64(), r["read"].as_u64()), (Some(5), Some(5)), "{r}");
    assert_eq!(r["origin"], json!([500000.0, 2100000.0]));
    assert_eq!((r["low"].as_f64(), r["high"].as_f64(), r["area_m2"].as_f64()), (Some(100_000.0), Some(104_000.0), Some(1200.0)));
    let Some(Element::Toposolid(t)) = s.model.elements.get(r["id"].as_u64().unwrap()) else { panic!("{r}") };
    assert_eq!(s.model.toposolid_range(t), (100_000.0, 104_000.0));
    // Many are thinned, their outline kept.
    let many: Vec<[f64; 3]> =
        (0..100).flat_map(|i| (0..100).map(move |j| [i as f64 * 1000.0, j as f64 * 1000.0, (i + j) as f64])).collect();
    let r = run(&mut s, "survey_terrain", json!({"points": many}));
    assert!(r["points"].as_u64().is_some_and(|n| (500..=1500).contains(&n)), "{r}");
    assert_eq!(r["area_m2"].as_f64(), Some(9801.0));
    // Northing first; and a file of nothing, points in a line, said.
    std::fs::write(&path, "0 0 0\n0 10 0\n20 10 1\n20 0 1\n").unwrap();
    let r = run(&mut s, "survey_terrain", json!({"path": path.to_string_lossy(), "order": "yxz"}));
    let Some(Element::Toposolid(t)) = s.model.elements.get(r["id"].as_u64().unwrap()) else { panic!("{r}") };
    assert!(t.boundary.iter().all(|q| q.0 <= 10_000.0) && t.boundary.iter().any(|q| q.1 == 20_000.0));
    std::fs::write(&path, "nothing here").unwrap();
    assert!(s.execute("survey_terrain", &json!({"path": path.to_string_lossy()})).unwrap_err().contains("0 points"));
    assert!(s.execute("survey_terrain", &json!({"points": [[0, 0, 0], [1000, 0, 0], [2000, 0, 5]]})).unwrap_err().contains("one line"));
}

#[test]
fn the_plant_schedule_counts_plants_and_nothing_else() {
    let mut s = Session::default();
    run(&mut s, "symbol_set", json!({"set": "landscape"}));
    for x in 0..3 {
        run(&mut s, "component", json!({"family": "Broadleaf Tree", "type": "6 m", "at": [x * 5000, 0]}));
    }
    run(&mut s, "component", json!({"family": "Shrub", "type": "900", "at": [0, 5000]}));
    run(&mut s, "component", json!({"family": "Bench", "at": [0, 9000]}));
    let r = run(&mut s, "schedule", json!({"template": "plants"}));
    let rows = r["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2, "{r}");
    let text = r.to_string();
    assert!(text.contains("Botanical Name") && text.contains("Crown Spread") && !text.contains("Bench"), "{r}");
    assert!(rows[0].to_string().contains('3'), "{r}");
}

#[test]
fn plants_stand_on_the_ground_under_them() {
    let mut s = Session::default();
    run(&mut s, "symbol_set", json!({"set": "landscape"}));
    // A slope of 1 in 10, up to the east.
    run(&mut s, "survey_terrain", json!({"points": [[0, 0, 0], [20000, 0, 2000], [20000, 10000, 2000], [0, 10000, 0]]}));
    let r = run(
        &mut s,
        "place_along",
        json!({"family": "Shrub", "type": "600", "points": [[5000, 5000], [15000, 5000]], "count": 3, "ground": true}),
    );
    let made = ids(&r);
    let up: Vec<f64> = components(&s, &made).iter().map(|c| c.2).collect();
    assert!(up.iter().zip([500.0, 1000.0, 1500.0]).all(|(a, b)| (a - b).abs() < 0.1), "{up:?}");
    run(&mut s, "move", json!({"ids": [made[0]], "by": [4000, 0]}));
    let away = run(&mut s, "component", json!({"family": "Bench", "at": [50000, 0]}))["id"].as_u64().unwrap();
    let r = run(&mut s, "drop_to_ground", json!({"ids": [made[0], away]}));
    assert_eq!((ids(&r), r["off_the_ground"][0].as_u64()), (vec![made[0]], Some(away)));
    assert!((components(&s, &made)[0].2 - 900.0).abs() < 0.1);
    assert!(s.execute("drop_to_ground", &json!({"ids": [away]})).unwrap_err().contains("no toposolid"));
}

#[test]
fn a_kerb_round_a_corner_is_drawn_along_its_path_alone() {
    let mut s = Session::default();
    let r = run(&mut s, "path", json!({"points": [[0, 0], [10000, 0], [10000, 8000]], "width": 2000, "kerb_width": 100}));
    let Some(Element::Component(k)) = s.model.elements.get(r["kerb"][0].as_u64().unwrap()) else { panic!("{r}") };
    let f = &s.model.families[&k.family];
    // Two sides, each its two lines of two steps and its two ends; its mesh, whose hull goes across the corner, stays out of plans.
    assert_eq!(f.symbols.len(), 12);
    assert!(f.forms.iter().all(|f| f.visibility.as_ref().is_some_and(|v| !v.plan)));
}
