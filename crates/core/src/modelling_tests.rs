//! The modelling commands, driven as a user's clicks drive them: arrays, runs beside runs, caps, connections, hangers, insulation,
//! flexible runs, sweeps, beam systems, braces, trusses, joins, gaps, stacked walls and model text.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::{self, P2};
use crate::made::Made;
use crate::model::{Component, Element, Id};

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

fn ids(v: &Value) -> Vec<Id> {
    v["ids"].as_array().map_or_else(|| v["id"].as_u64().into_iter().collect(), |a| a.iter().filter_map(Value::as_u64).collect())
}

fn component(s: &Session, id: Id) -> &Component {
    match s.model.elements.get(id) {
        Some(Element::Component(c)) => c,
        e => panic!("{id} isn't a component: {e:?}"),
    }
}

fn made(s: &Session, id: Id) -> &Made {
    component(s, id).made.as_deref().expect("it is made")
}

/// The box round element `id` in 3D.
fn reach(s: &Session, id: Id) -> [[f64; 3]; 2] {
    crate::view3d::bounds(crate::view3d::element_triangles(&s.model, id).into_iter().flat_map(|(t, _)| t)).expect("it is drawn")
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.6
}

fn count(s: &Session, category: &str) -> usize {
    s.model.elements.values().filter(|e| e.category() == category).count()
}

fn same(at: &str, a: &Value, b: &Value) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) if x.len() == y.len() => x.iter().for_each(|(k, v)| same(&format!("{at}.{k}"), v, &y[k])),
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            x.iter().zip(y).enumerate().for_each(|(i, (v, w))| same(&format!("{at}[{i}]"), v, w));
        }
        _ => assert_eq!(a, b, "{at}"),
    }
}

/// Every project comes back from its file as it was.
fn saved(s: &Session) {
    let text = serde_json::to_string(&*s.model).unwrap();
    let (back, left) = crate::model::Model::read(&text).unwrap_or_else(|e| panic!("{e}"));
    same("", &serde_json::to_value(&*s.model).unwrap(), &serde_json::to_value(&back).unwrap());
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn an_array_repeats_in_a_line_and_round_a_point() {
    let mut s = Session::default();
    let col = ids(&run(&mut s, "structural_column", json!({"at": [0, 0]})))[0];
    let out = run(&mut s, "array", json!({"ids": [col], "count": 4, "by": [3000, 0]}));
    let at = |s: &Session, id: Id| s.model.elements.get(id).and_then(Element::column).map(|c| (c.at.0, c.at.1)).unwrap();
    assert_eq!(ids(&out).iter().map(|i| at(&s, *i)).collect::<Vec<_>>(), [(3000.0, 0.0), (6000.0, 0.0), (9000.0, 0.0)]);
    let out = run(&mut s, "array", json!({"ids": [col], "count": 5, "by": [0, 8000], "last": true}));
    assert_eq!(ids(&out).iter().map(|i| at(&s, *i).1).collect::<Vec<_>>(), [2000.0, 4000.0, 6000.0, 8000.0]);
    let out = run(&mut s, "array", json!({"ids": [col], "mode": "radial", "count": 4, "about": [0, -5000], "angle": 360, "last": true}));
    let p: Vec<_> = ids(&out).iter().map(|i| at(&s, *i)).collect();
    assert!(p.len() == 3 && near(p[0].0, -5000.0) && near(p[0].1, -5000.0) && near(p[1].1, -10000.0), "{p:?}");
    // Grouped first, each copy is a group of the same type.
    let out = run(&mut s, "array", json!({"ids": [col], "count": 3, "by": [500, 0], "group": true}));
    assert!(out["group"].is_u64() && ids(&out).len() == 2, "{out}");
    for bad in
        [json!({"ids": [col], "count": 1, "by": [1, 0]}), json!({"ids": [col], "count": 3}), json!({"ids": [], "count": 3, "by": [9, 9]})]
    {
        assert!(s.execute("array", &bad).is_err(), "{bad}");
    }
}

#[test]
fn parallel_runs_turn_their_corners_with_fittings_of_their_own() {
    let mut s = Session::default();
    let out = run(
        &mut s,
        "cable_tray",
        json!({"points": [[0, 0], [5000, 0], [5000, 5000]], "offset": 2800, "type": "Ladder 300 x 100", "fittings": true}),
    );
    let out = run(&mut s, "parallel_runs", json!({"ids": ids(&out), "count": 3, "spacing": 600}));
    assert_eq!(ids(&out).len(), 4, "{out}");
    assert_eq!(out["fittings"].as_array().map(Vec::len), Some(2), "{out}");
    assert_eq!(count(&s, "cabletray"), 6);
    // To the right of the way they run: below, then outside the corner.
    let ys: Vec<f64> =
        ids(&out).iter().filter_map(|i| s.model.run_of(*i)).filter(|r| near(r.start.1, r.end.1)).map(|r| r.start.1).collect();
    assert_eq!(ys, [-600.0, -1200.0]);
    let up = run(&mut s, "pipe", json!({"points": [[0, 9000], [4000, 9000]], "offset": 1000}));
    let out =
        run(&mut s, "parallel_runs", json!({"ids": ids(&up), "count": 2, "spacing": 200, "rows": 2, "row_spacing": 300, "side": "left"}));
    let mut at: Vec<(f64, f64)> = ids(&out).iter().filter_map(|i| s.model.run_of(*i)).map(|r| (r.start.1, r.offset)).collect();
    at.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert_eq!(at, [(9000.0, 1300.0), (9200.0, 1000.0), (9200.0, 1300.0)]);
}

#[test]
fn caps_close_open_ends_and_go_with_their_run() {
    let mut s = Session::default();
    let runs = ids(&run(&mut s, "duct", json!({"points": [[0, 0], [5000, 0], [5000, 5000]], "offset": 2800, "fittings": true})));
    let caps = ids(&run(&mut s, "cap_open_ends", json!({"ids": runs})));
    assert_eq!(caps.len(), 2, "the elbow's ends aren't open");
    assert!(s.execute("cap_open_ends", &json!({"ids": runs})).is_err(), "they are capped now");
    let before = component(&s, caps[0]).family.clone();
    let types: Vec<String> = s.model.types.runs["duct"].keys().cloned().collect();
    let other = types.iter().find(|t| **t != s.model.run_of(runs[0]).unwrap().type_name).unwrap().clone();
    run(&mut s, "modify", json!({"id": runs[0], "type": other}));
    assert_ne!(component(&s, caps[0]).family, before, "made again at its size");
    assert!(!s.model.families.contains_key(&before) || component(&s, caps[1]).family == before);
    run(&mut s, "delete", json!({"ids": [runs[0]]}));
    assert!(s.model.elements.get(caps[0]).is_none(), "gone with its run");
    saved(&s);
}

#[test]
fn a_fixture_connects_into_a_main() {
    let mut s = Session::default();
    let duct = ids(&run(&mut s, "duct", json!({"points": [[0, 0], [6000, 0]], "offset": 3900})))[0];
    run(&mut s, "level", json!({"name": "Up", "elevation": 5000}));
    let family = s
        .model
        .families
        .iter()
        .find(|(_, f)| f.category == crate::family::Category::DuctTerminal && !f.connectors.is_empty())
        .map(|(n, _)| n.clone());
    let Some(family) = family else { panic!("no air terminal has a connector") };
    let t = run(&mut s, "component", json!({"family": family, "at": [3000, 2000]}));
    let t = t["id"].as_u64().or_else(|| ids(&t).first().copied()).unwrap();
    let out = run(&mut s, "connect_into", json!({"id": t, "run": duct}));
    assert!(!ids(&out).is_empty() && out["fittings"].as_array().is_some_and(|f| f.len() >= 2), "{out}");
}

#[test]
fn hangers_go_up_to_the_slab_and_follow_run_and_slab() {
    let mut s = Session::default();
    run(&mut s, "floor", json!({"boundary": [[-1000, -1000], [9000, -1000], [9000, 3000], [-1000, 3000]], "offset": 3500}));
    let slab = s.model.elements.iter().find(|(_, e)| e.category() == "floor").map(|(i, _)| i.to_owned()).unwrap();
    let pipe = ids(&run(&mut s, "pipe", json!({"points": [[0, 0], [6000, 0]], "offset": 2500})))[0];
    let out = run(&mut s, "hanger", json!({"ids": [pipe], "spacing": 2000}));
    let h = ids(&out);
    assert_eq!(h.len(), 4, "300, 2100, 3900, 5700: {out}");
    let under = reach(&s, slab)[0][2];
    assert!(near(reach(&s, h[0])[1][2], under), "{:?} to {under}", reach(&s, h[0]));
    assert!(matches!(made(&s, h[0]), Made::Hanger { shape: crate::made::Hanging::Clevis, .. }));
    // The pipe goes down: so do they, their rods longer.
    run(&mut s, "move", json!({"ids": [pipe], "by": [0, 500, -300]}));
    let r = reach(&s, h[0]);
    assert!(near(r[1][2], under) && near((r[0][1] + r[1][1]) / 2.0, 500.0), "{r:?}");
    // The slab goes up: their rods with it.
    run(&mut s, "move", json!({"ids": [slab], "by": [0, 0, 200]}));
    assert!(near(reach(&s, h[0])[1][2], under + 200.0));
    // Dragged, one slides along its run.
    run(&mut s, "move", json!({"ids": [h[1]], "by": [100, 700]}));
    assert_eq!(component(&s, h[1]).at.0, 2200.0);
    assert_eq!(component(&s, h[1]).at.1, 500.0);
    run(&mut s, "edit_made", json!({"ids": [h[1]], "shape": "trapeze", "rod": 12}));
    assert!(component(&s, h[1]).family.contains("Trapeze") && component(&s, h[1]).family.contains("M12"));
    saved(&s);
    run(&mut s, "delete", json!({"ids": [pipe]}));
    assert!(h.iter().all(|i| s.model.elements.get(*i).is_none()));
    assert!(!s.model.families.keys().any(|k| k.starts_with("Hanger ")), "nor their families");
    s.execute("undo", &json!({})).unwrap();
    assert!(h.iter().all(|i| s.model.elements.get(*i).is_some()));
}

#[test]
fn a_run_copied_with_its_hangers_has_its_own() {
    let mut s = Session::default();
    let pipe = ids(&run(&mut s, "pipe", json!({"points": [[0, 0], [3000, 0]], "offset": 2500})))[0];
    let mut all = ids(&run(&mut s, "hanger", json!({"ids": [pipe]})));
    all.push(pipe);
    let copies = ids(&run(&mut s, "copy", json!({"ids": all, "by": [0, 1000]})));
    assert_eq!(copies.len(), all.len());
    let run2 = *copies.iter().find(|i| s.model.run_of(**i).is_some()).unwrap();
    for c in copies.iter().filter(|i| **i != run2) {
        assert!(matches!(made(&s, *c), Made::Hanger { run, .. } if s.model.same(*run, run2)));
        assert_eq!(component(&s, *c).at.1, 1000.0);
    }
    // Copied alone, it hangs the same run, further along.
    let one = ids(&run(&mut s, "copy", json!({"ids": [all[0]], "by": [500, 0]})))[0];
    assert!(matches!(made(&s, one), Made::Hanger { run, .. } if s.model.same(*run, pipe)));
    assert_eq!(component(&s, one).at.0, 800.0);
}

#[test]
fn insulation_goes_round_runs_and_the_fittings_between_them() {
    let mut s = Session::default();
    let runs = ids(&run(&mut s, "duct", json!({"points": [[0, 0], [5000, 0], [5000, 5000]], "offset": 2800, "fittings": true})));
    let bare = reach(&s, runs[0]);
    run(&mut s, "insulation", json!({"ids": runs, "thickness": 25, "lining": 10}));
    let r = reach(&s, runs[0]);
    assert!(near(r[1][2] - bare[1][2], 25.0) && near(bare[0][2] - r[0][2], 25.0), "{bare:?} {r:?}");
    assert!(
        s.model.elements.values().any(|e| matches!(e, Element::Component(c) if c.family.contains("Insulation 25"))),
        "{:?}",
        s.model.families.keys()
    );
    let text = crate::ifc::export(&s.model);
    let back = crate::import::ifc(text.as_bytes(), "back").unwrap().model;
    let i = back.elements.values().filter_map(|e| e.run()?.insulation.clone()).collect::<Vec<_>>();
    assert!(i.len() == 2 && i.iter().all(|i| i.thickness == 25.0 && i.lining == 10.0), "{i:?}");
    saved(&s);
    run(&mut s, "insulation", json!({"ids": runs, "thickness": 0, "lining": 0}));
    assert!(s.model.run_of(runs[0]).unwrap().insulation.is_none());
    assert!(!s.model.elements.values().any(|e| matches!(e, Element::Component(c) if c.family.contains("Insulation"))));
    let tray = ids(&run(&mut s, "cable_tray", json!({"points": [[0, 9000], [5000, 9000]]})))[0];
    assert!(s.execute("insulation", &json!({"ids": [tray], "thickness": 25})).is_err());
    assert!(s.execute("insulation", &json!({"ids": [runs[0]], "thickness": 5000})).is_err());
    assert!(s.execute("insulation", &json!({"ids": [runs[0]], "thickness": 25, "material": "Nothing"})).is_err());
}

#[test]
fn a_flexible_duct_joins_a_ducts_end_and_follows_it() {
    let mut s = Session::default();
    let round = s.model.types.runs["duct"].iter().find(|(_, t)| t.round).map(|(n, t)| (n.clone(), t.width)).expect("a round duct");
    let duct = ids(&run(&mut s, "duct", json!({"points": [[0, 0], [3000, 0]], "offset": 2800, "type": round.0})))[0];
    let out = run(&mut s, "flex_duct", json!({"points": [[3000, 0], [4000, 500], [4500, 1500]], "offset": 2600}));
    assert_eq!(out["diameter"], json!(round.1), "it takes the duct's size: {out}");
    let f = ids(&out)[0];
    let port = |s: &Session| s.model.component_connectors(component(s, f))[0].1.unwrap();
    let p = port(&s);
    assert!(near(p[0], 3000.0) && near(p[1], 0.0), "{p:?}");
    run(&mut s, "move", json!({"ids": [duct], "by": [0, -200]}));
    assert!(near(port(&s)[1], -200.0), "{:?}", port(&s));
    let far = s.model.component_connectors(component(&s, f))[1].1.unwrap();
    assert!(near(far[0], 4500.0) && near(far[1], 1500.0), "its other end stays: {far:?}");
    saved(&s);
    run(&mut s, "delete", json!({"ids": [duct]}));
    assert!(matches!(made(&s, f), Made::Flex { ends: [None, None], .. }), "it is left where it was");
    run(&mut s, "flex_pipe", json!({"points": [[0, 0, 500], [500, 500, 900]], "diameter": 20}));
    assert!(s.execute("flex_pipe", &json!({"points": [[0, 0]], "diameter": 20})).is_err());
}

#[test]
fn a_wall_sweep_goes_round_a_room_stops_at_doors_and_follows() {
    let mut s = Session::default();
    let walls = ids(&run(&mut s, "wall", json!({"points": [[0, 0], [0, 4000], [5000, 4000], [5000, 0]], "closed": true})));
    let sweep = ids(&run(&mut s, "wall_sweep", json!({"ids": walls, "side": "interior", "width": 15, "depth": 100})));
    assert_eq!(sweep.len(), 1);
    let r = reach(&s, sweep[0]);
    assert!(near(r[0][2], 0.0) && near(r[1][2], 100.0) && r[0][0] > 0.0 && r[1][0] < 5000.0, "inside, at the foot: {r:?}");
    let length = |s: &Session| {
        s.model.families[&component(s, sweep[0]).family].parameters.iter().find(|p| p.name == "Length").map(|p| p.value.clone()).unwrap()
    };
    let before = serde_json::to_value(length(&s)).unwrap().as_f64().unwrap();
    run(&mut s, "door", json!({"wall": walls[0], "offset": 2000}));
    let after = serde_json::to_value(length(&s)).unwrap().as_f64().unwrap();
    assert!((700.0..1200.0).contains(&(before - after)), "{before} {after}");
    run(&mut s, "move", json!({"ids": [walls[2]], "by": [1000, 0]}));
    assert!(near(reach(&s, sweep[0])[1][0], r[1][0] + 1000.0), "{:?}", reach(&s, sweep[0]));
    // A cornice under the walls' top, outside.
    let top = ids(&run(
        &mut s,
        "wall_sweep",
        json!({"ids": walls, "profile": "cornice", "width": 80, "depth": 120, "height": -120, "from_top": true}),
    ));
    let (w, t) = (reach(&s, walls[0]), reach(&s, top[0]));
    assert!(near(t[1][2], w[1][2]) && t[0][0] < w[0][0], "{w:?} {t:?}");
    run(&mut s, "edit_made", json!({"ids": top, "depth": 60, "height": -60}));
    let t = reach(&s, top[0]);
    assert!(near(t[1][2] - t[0][2], 60.0), "{t:?}");
    run(&mut s, "edit_made", json!({"ids": top, "profile": [[0, 0], [30, 0], [0, 40]]}));
    saved(&s);
    run(&mut s, "delete", json!({"ids": walls}));
    assert!(s.model.elements.get(sweep[0]).is_none() && s.model.elements.get(top[0]).is_none());
}

#[test]
fn slab_edges_fascias_and_gutters_run_along_their_hosts() {
    let mut s = Session::default();
    let ring = json!([[0, 0], [6000, 0], [6000, 4000], [0, 4000]]);
    let floor = run(&mut s, "floor", json!({"boundary": ring}))["id"].as_u64().unwrap();
    let edge = ids(&run(&mut s, "slab_edge", json!({"ids": [floor]})));
    let (f, e) = (reach(&s, floor), reach(&s, edge[0]));
    assert!(near(e[1][2], f[1][2]) && near(e[0][2], f[1][2] - 300.0) && near(e[0][0], -150.0) && near(e[1][0], 6150.0), "{f:?} {e:?}");
    let one = ids(&run(&mut s, "slab_edge", json!({"ids": [floor], "edges": [0]})));
    let o = reach(&s, one[0]);
    assert!(near(o[1][0] - o[0][0], 6000.0) || near(o[1][1] - o[0][1], 6000.0) || near(o[1][1] - o[0][1], 150.0), "{o:?}");
    assert!(s.execute("slab_edge", &json!({"ids": [floor], "edges": [99]})).is_err());
    let roof = run(&mut s, "roof", json!({"boundary": ring, "slope": 30, "base_offset": 3000}));
    let roof = roof["id"].as_u64().or_else(|| ids(&roof).first().copied()).unwrap();
    let g = ids(&run(&mut s, "gutter", json!({"ids": [roof]})));
    let b = ids(&run(&mut s, "fascia", json!({"ids": [roof]})));
    let (r, g, b) = (reach(&s, roof), reach(&s, g[0]), reach(&s, b[0]));
    assert!(g[0][0] < r[0][0] - 100.0 && b[0][0] < r[0][0] - 10.0, "{r:?} {g:?} {b:?}");
    saved(&s);
}

#[test]
fn beam_systems_braces_and_trusses_are_beams() {
    let mut s = Session::default();
    let out =
        run(&mut s, "beam_system", json!({"boundary": [[0, 0], [9000, 0], [9000, 6000], [0, 6000]], "spacing": 1500, "offset": 3000}));
    let b = ids(&out);
    assert_eq!(b.len(), 5, "{out}");
    assert!(b.iter().all(|i| s.model.run_of(*i).is_some_and(|r| near(r.start.dist(r.end), 6000.0))), "across the short way");
    let out = run(
        &mut s,
        "beam_system",
        json!({"boundary": [[0, 0], [9000, 0], [9000, 6000], [0, 6000]], "count": 3, "direction": 0, "group": true}),
    );
    assert!(ids(&out).len() == 3 && out["group"].is_u64());
    let cols: Vec<Id> =
        [[20000, 0], [24000, 0]].iter().map(|at| run(&mut s, "structural_column", json!({"at": at}))).map(|v| ids(&v)[0]).collect();
    let out = run(&mut s, "brace", json!({"columns": cols, "cross": true}));
    let r: Vec<_> = ids(&out).iter().map(|i| s.model.run_of(*i).unwrap().clone()).collect();
    assert!(r.len() == 2 && r[0].start == r[1].end && r[0].end_offset.is_some(), "{r:?}");
    for (shape, bars) in [("pratt", 2 + 4 + 5), ("howe", 2 + 4 + 5), ("warren", 2 + 4 + 2)] {
        let out = run(
            &mut s,
            "truss",
            json!({"start": [0, 20000], "end": [12000, 20000], "height": 1500, "panels": 4, "shape": shape, "offset": 6000}),
        );
        assert_eq!(ids(&out).len(), bars, "{shape}");
    }
    let out =
        run(&mut s, "truss", json!({"start": [0, 30000], "end": [12000, 30000], "height": 500, "rise": 2000, "panels": 6, "offset": 6000}));
    let top = ids(&out).iter().map(|i| reach(&s, *i)[1][2]).fold(0.0, f64::max);
    assert!(top > 8400.0 && top < 8900.0, "{top}");
    saved(&s);
}

#[test]
fn joined_geometry_cuts_the_weaker_and_turns_round() {
    let mut s = Session::default();
    let wall = ids(&run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]]})))[0];
    let col = ids(&run(&mut s, "structural_column", json!({"at": [2500, 0]})))[0];
    let out = run(&mut s, "join_geometry", json!({"ids": [col, wall]}));
    assert_eq!(out["joined"], json!([[wall, col]]));
    run(&mut s, "switch_join_order", json!({"ids": [col, wall]}));
    assert!(s.model.cuts.contains(&[s.model.guid(col), s.model.guid(wall)]) && s.model.cuts.len() == 1);
    run(&mut s, "unjoin_geometry", json!({"ids": [wall]}));
    assert!(s.model.cuts.is_empty());
    assert!(s.execute("unjoin_geometry", &json!({"ids": [wall]})).is_err());
}

#[test]
fn a_split_with_a_gap_leaves_it_open() {
    let mut s = Session::default();
    let wall = ids(&run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]]})))[0];
    let door = run(&mut s, "door", json!({"wall": wall, "offset": 5000}));
    let door = door["id"].as_u64().or_else(|| ids(&door).first().copied()).unwrap();
    let was = reach(&s, door);
    let out = ids(&run(&mut s, "split_with_gap", json!({"id": wall, "at": [3000, 0], "gap": 20})));
    let (a, b) = (s.model.wall(out[0]).unwrap(), s.model.wall(out[1]).unwrap());
    assert_eq!((a.end.0, b.start.0), (2990.0, 3010.0));
    assert!(near(reach(&s, door)[0][0], was[0][0]), "the door stands where it stood");
    for c in ["duct", "pipe", "cable_tray", "conduit", "beam"] {
        let id = ids(&run(&mut s, c, json!({"points": [[0, 3000], [6000, 3000]], "offset": 2500})))[0];
        let n = s.model.elements.len();
        let out = ids(&run(&mut s, "split_with_gap", json!({"id": id, "at": [2000, 3000], "gap": 100})));
        let ends = [s.model.run_of(out[0]).unwrap().end.0, s.model.run_of(out[1]).unwrap().start.0];
        assert_eq!(ends, [1950.0, 2050.0], "{c}");
        assert_eq!(s.model.elements.len(), n + 1, "{c}: nothing joins them");
    }
}

#[test]
fn a_stacked_wall_is_walls_one_on_another() {
    let mut s = Session::default();
    let out = run(
        &mut s,
        "stacked_wall",
        json!({"points": [[0, 0], [5000, 0], [5000, 3000]], "parts": [{"type": "Exterior - 300mm", "height": 900}, {"type": "Generic - 200mm"}], "group": true}),
    );
    let w = ids(&out);
    assert_eq!(w.len(), 4);
    let r: Vec<_> = w.iter().map(|i| reach(&s, *i)).collect();
    assert!(near(r[0][0][2], 0.0) && near(r[0][1][2], 900.0) && near(r[2][0][2], 900.0) && near(r[2][1][2], 3000.0), "{r:?}");
    assert!(s.execute("stacked_wall", &json!({"points": [[0, 0], [5000, 0]], "parts": [{"height": 900}]})).is_err());
}

#[test]
fn model_text_is_solid_letters_that_read_as_typed_and_copies_have_their_own() {
    let mut s = Session::default();
    let t = ids(&run(&mut s, "model_text", json!({"text": "BLOCK A", "at": [1000, 2000], "offset": 500, "size": 400, "depth": 80})))[0];
    let r = reach(&s, t);
    assert!(near(r[1][1] - r[0][1], 80.0) && near(r[0][2], 500.0) && (250.0..420.0).contains(&(r[1][2] - r[0][2])), "{r:?}");
    let copy = ids(&run(&mut s, "copy", json!({"ids": [t], "by": [0, 3000]})))[0];
    run(&mut s, "edit_made", json!({"ids": [copy], "text": "B"}));
    assert_ne!(component(&s, t).family, component(&s, copy).family);
    assert!(near(reach(&s, t)[1][0], r[1][0]), "the first is as it was");
    assert!(reach(&s, copy)[1][0] < r[1][0]);
    run(&mut s, "rotate", json!({"ids": [copy], "about": [1000, 5000], "angle": 90}));
    let q = reach(&s, copy);
    assert!(near(q[1][0] - q[0][0], 80.0), "{q:?}");
    assert!(s.execute("model_text", &json!({"text": " ", "at": [0, 0]})).is_err());
    saved(&s);
}

#[test]
fn a_trusss_uprights_are_columns_of_its_beams_section() {
    let mut s = Session::default();
    let out = ids(&run(&mut s, "truss", json!({"start": [0, 0], "end": [0, 8000], "height": 1000, "panels": 4, "offset": 3000})));
    let posts: Vec<Id> =
        out.iter().copied().filter(|i| s.model.elements.get(*i).is_some_and(|e| e.category() == "structuralcolumn")).collect();
    assert_eq!(posts.len(), 5);
    let r = reach(&s, posts[0]);
    assert!(near(r[0][2], 3000.0) && near(r[1][2], 4000.0), "{r:?}");
}

#[test]
fn runs_open_the_walls_and_slabs_they_pass_through_once() {
    let mut s = Session::default();
    run(&mut s, "level", json!({"name": "Up", "elevation": 4000}));
    let wall = ids(&run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]]})))[0];
    let floor = ids(&run(&mut s, "floor", json!({"boundary": [[0, -5000], [8000, -5000], [8000, 5000], [0, 5000]], "offset": 0})))[0];
    // Through it, two of them side by side, one along it, and one that stops short.
    for (x, z) in [(2000, 2500), (2150, 2500), (6000, 2000)] {
        run(&mut s, "pipe", json!({"points": [[x, -2000], [x, 2000]], "offset": z, "diameter": 50}));
    }
    run(&mut s, "pipe", json!({"points": [[4000, -2000], [4000, -500]], "offset": 2500, "diameter": 50}));
    run(&mut s, "pipe", json!({"points": [[3000, 3000], [3000, 3000]], "offset": -500, "end_offset": 3000, "diameter": 100}));
    let out = run(&mut s, "run_openings", json!({}));
    let (holes, shafts) = (out["openings"].as_array().unwrap().clone(), out["shafts"].as_array().unwrap().clone());
    assert_eq!((holes.len(), shafts.len()), (2, 1), "{out}");
    let at: Vec<_> = holes
        .iter()
        .map(|i| {
            let e = s.model.elements.get(i.as_u64().unwrap()).unwrap();
            let Element::Window(o) = e else { panic!("{e:?}") };
            crate::walls::hole(&s.model, s.model.wall(wall).unwrap(), e, o).unwrap()
        })
        .collect();
    let both = at.iter().find(|h| h.s0 < 3000.0).unwrap();
    assert!(near(both.s0, 1925.0) && near(both.s1, 2225.0) && near(both.bottom, 2425.0) && near(both.top, 2575.0), "{both:?}");
    let Some(Element::Shaft(sh)) = s.model.elements.get(shafts[0].as_u64().unwrap()) else { panic!() };
    let w = sh.boundary.iter().map(|q| (q.0 - 3000.0).abs()).fold(0.0, f64::max);
    assert!((99.0..102.0).contains(&w), "{w}");
    let hole = s
        .model
        .less_shafts(
            &s.model.floor_slabs(match s.model.elements.get(floor) {
                Some(Element::Floor(f)) => f,
                _ => panic!(),
            })[0]
                .0,
            100.0,
        )
        .1;
    assert_eq!(hole.len(), 1, "the shaft goes through the floor");
    // Again: every one has its opening.
    let n = s.model.elements.len();
    let out = run(&mut s, "run_openings", json!({}));
    assert!(s.model.elements.len() == n && out["already"] == json!(3), "{out}");
    // A duct through a wall slantwise takes more of it.
    let duct =
        ids(&run(&mut s, "duct", json!({"points": [[4000, 2000], [8000, -2000]], "offset": 2600, "type": "Rectangular 600 x 400"})))[0];
    let out = run(&mut s, "run_openings", json!({"ids": [duct], "clearance": 0}));
    let e = s.model.elements.get(out["openings"][0].as_u64().unwrap()).unwrap();
    let Element::Window(o) = e else { panic!("{out}") };
    let h = crate::walls::hole(&s.model, s.model.wall(wall).unwrap(), e, o).unwrap();
    let t = s.model.thickness(s.model.wall(wall).unwrap());
    assert!((h.s1 - h.s0 - 600.0 * std::f64::consts::SQRT_2 - t).abs() < 11.0, "{h:?} {t}");
    saved(&s);
}

#[test]
fn runs_are_cut_to_the_lengths_they_come_in() {
    let mut s = Session::default();
    let pipe = ids(&run(&mut s, "pipe", json!({"points": [[0, 0], [14000, 0]], "offset": 2500, "end_offset": 2360})))[0];
    let out = run(&mut s, "cut_to_lengths", json!({"ids": [pipe], "length": 6000}));
    let l: Vec<f64> = ids(&out).iter().map(|i| s.model.run_geom(s.model.elements.get(*i).unwrap()).unwrap().length()).collect();
    assert!(l.len() == 3 && ids(&out)[0] == pipe && l[2] < 2100.0, "{l:?} {out}");
    assert_eq!(out["fittings"].as_array().map(Vec::len), Some(2), "a union between each two: {out}");
    let r: Vec<_> = ids(&out).iter().map(|i| s.model.run_of(*i).unwrap().clone()).collect();
    assert!(r[0].offset == 2500.0 && r[2].end_offset == Some(2360.0));
    let riser = ids(&run(&mut s, "pipe", json!({"points": [[0, 5000], [0, 5000]], "offset": 0, "end_offset": 7000})))[0];
    assert_eq!(ids(&run(&mut s, "cut_to_lengths", json!({"ids": [riser], "length": 3000, "fittings": false}))).len(), 3);
    assert!(s.execute("cut_to_lengths", &json!({"ids": [pipe]})).is_err());
    assert!(ids(&run(&mut s, "cut_to_lengths", json!({"ids": [pipe], "length": 6000}))).is_empty(), "short enough already");
}

#[test]
fn a_route_goes_between_two_ends_in_square_turns() {
    let mut s = Session::default();
    let duct = |s: &mut Session, a: [f64; 2], b: [f64; 2], z: f64| {
        ids(&run(s, "duct", json!({"points": [a, b], "offset": z, "type": "Rectangular 600 x 400"})))[0]
    };
    // Round a corner: one elbow, and both grow to it.
    let (a, b) = (duct(&mut s, [0.0, 0.0], [3000.0, 0.0], 3000.0), duct(&mut s, [8000.0, 4000.0], [8000.0, 9000.0], 3000.0));
    let out = run(&mut s, "route", json!({"from": a, "to": b}));
    assert!(ids(&out).is_empty() && out["fittings"].as_array().is_some_and(|f| f.len() == 1), "{out}");
    // Past each other at two heights: over, up and on.
    let (a, b) = (duct(&mut s, [0.0, 20000.0], [3000.0, 20000.0], 3000.0), duct(&mut s, [12000.0, 23000.0], [15000.0, 23000.0], 5000.0));
    let out = run(&mut s, "route", json!({"from": a, "to": b}));
    assert_eq!(out["fittings"].as_array().map(Vec::len), Some(ids(&out).len() + 1), "{out}");
    assert_eq!(out["notes"], json!([]), "{out}");
    // Straight on: one duct between, or the one grown to the other.
    let (a, b) = (duct(&mut s, [0.0, 40000.0], [3000.0, 40000.0], 3000.0), duct(&mut s, [9000.0, 40000.0], [12000.0, 40000.0], 3000.0));
    run(&mut s, "route", json!({"from": a, "to": b}));
    let g = s.model.run_geom(s.model.elements.get(a).unwrap()).unwrap();
    assert!((8500.0..=9000.0).contains(&g.b[0]), "{g:?}");
    // Equipment to a duct.
    let ahu = run(&mut s, "component", json!({"family": "Fan Coil Unit", "at": [0, 60000]}))["id"].as_u64().unwrap();
    let main = duct(&mut s, [4000.0, 50000.0], [9000.0, 50000.0], 3400.0);
    let out = run(&mut s, "route", json!({"from": ahu, "to": main}));
    assert!(!ids(&out).is_empty(), "{out}");
    assert!(s.execute("route", &json!({"from": a, "to": a})).is_err());
    saved(&s);
}

#[test]
fn fixtures_are_laid_out_evenly_over_a_room() {
    let mut s = Session::default();
    run(&mut s, "wall", json!({"points": [[0, 0], [0, 6000], [9000, 6000], [9000, 0]], "closed": true}));
    let room = run(&mut s, "room", json!({"point": [4000, 3000]}))["id"].as_u64().unwrap();
    let out = run(&mut s, "lay_out", json!({"family": "Square Ceiling Diffuser", "room": room, "rows": 2, "columns": 3}));
    let at: Vec<_> = ids(&out).iter().map(|i| component(&s, *i).at).collect();
    assert_eq!(at.len(), 6);
    let step = at[1].dist(at[0]);
    assert!(near(step, 2.0 * (at[0].0 - (9000.0 - 3.0 * step) / 2.0)), "half as far from the wall: {at:?}");
    let out = run(
        &mut s,
        "lay_out",
        json!({"family": "Square Ceiling Diffuser", "boundary": [[0, 0], [10000, 0], [10000, 4000], [4000, 4000], [4000, 8000], [0, 8000]], "spacing": 2000}),
    );
    assert_eq!((out["rows"].clone(), out["columns"].clone(), ids(&out).len()), (json!(4), json!(5), 14), "{out}");
    assert!(s.execute("lay_out", &json!({"family": "Nothing", "room": room})).is_err());
}

#[test]
fn columns_stand_and_beams_span_on_the_grids() {
    let mut s = Session::default();
    for (i, x) in [0, 6000, 12000].into_iter().enumerate() {
        run(&mut s, "grid", json!({"name": format!("{}", i + 1), "start": [x, -1000], "end": [x, 7000]}));
    }
    for (n, y) in [("A", 0), ("B", 6000)] {
        run(&mut s, "grid", json!({"name": n, "start": [-1000, y], "end": [13000, y]}));
    }
    let out = run(&mut s, "columns_at_grids", json!({}));
    assert_eq!(ids(&out).len(), 6, "{out}");
    assert!(s.execute("columns_at_grids", &json!({})).is_err(), "they stand");
    let out = run(&mut s, "beams_on_grids", json!({"offset": 3000}));
    assert_eq!(ids(&out).len(), 7, "{out}");
    assert!(s.execute("beams_on_grids", &json!({"offset": 3000})).is_err());
}

#[test]
fn a_pad_is_levelled_in_a_slope_with_banks_to_the_ground() {
    let mut s = Session::new();
    let topo = ids(&run(
        &mut s,
        "toposolid",
        json!({"boundary": [[0, 0], [40000, 0], [40000, 40000], [0, 40000]],
               "points": [[0, 0, 0], [40000, 0, 0], [40000, 40000, 4000], [0, 40000, 4000], [20000, 20000, 2000]]}),
    ))[0];
    let v = run(
        &mut s,
        "graded_region",
        json!({"id": topo, "boundary": [[15000, 15000], [25000, 15000], [25000, 25000], [15000, 25000]], "elevation": 2000}),
    );
    let Some(Element::Toposolid(t)) = s.model.elements.get(topo) else { panic!() };
    let f = s.model.toposolid_as_floor(t);
    let at = |x: f64, y: f64| s.model.floor_top(&f).at(P2(x, y)) + s.model.shape_height(&f, P2(x, y));
    for (x, y) in [(15100.0, 15100.0), (20000.0, 20000.0), (24900.0, 24900.0)] {
        assert!((at(x, y) - 2000.0).abs() < 0.1, "level on the pad: {}", at(x, y));
    }
    assert!((at(5000.0, 5000.0) - 500.0).abs() < 1.0 && (at(35000.0, 35000.0) - 3500.0).abs() < 1.0, "the ground round it as it was");
    // 1500 deep at 45°: the ground falls away as the bank does, so the foot is a little further out.
    let reach = v["banks_to"].as_f64().unwrap();
    assert!(reach > 500.0 && reach < 1500.0, "{v}");
    assert!(v["net_m3"].as_f64().unwrap().abs() < 5.0, "cut and fill even: {v}");
    let e = s.execute(
        "graded_region",
        &json!({"id": topo, "boundary": [[1000, 1000], [9000, 1000], [9000, 9000], [1000, 9000]], "elevation": 9000}),
    );
    assert!(e.unwrap_err().contains("runs off the toposolid"));
}

#[test]
fn a_soffit_goes_under_the_eaves() {
    let mut s = Session::new();
    let roof =
        ids(&run(&mut s, "roof", json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": 30, "overhang": 500})))[0];
    let Some(Element::Roof(r)) = s.model.elements.get(roof) else { panic!() };
    let (eave, area) = (s.model.roof_eave_height(r), geom::area(&r.boundary).abs());
    let made = ids(&run(&mut s, "soffit", json!({"id": roof})));
    let Some(Element::Ceiling(x)) = s.model.elements.get(made[0]) else { panic!() };
    let top = s.model.elevation(x.level) + x.offset + s.model.types.ceiling[&x.type_name].thickness;
    assert!((top - eave).abs() < 0.01, "its top at the eaves: {top} {eave}");
    let hole = geom::area(&x.openings[0]).abs();
    assert!((geom::area(&x.boundary).abs() - area).abs() < 1.0 && hole < area && hole > area * 0.6);
    let bare =
        ids(&run(&mut s, "roof", json!({"boundary": [[20000, 0], [28000, 0], [28000, 6000], [20000, 6000]], "slope": 30, "overhang": 0})))
            [0];
    assert!(s.execute("soffit", &json!({"id": bare})).unwrap_err().contains("overhang"));
}

#[test]
fn conduits_get_wide_bends_couplings_and_caps() {
    let mut s = Session::default();
    let out =
        run(&mut s, "conduit", json!({"points": [[0, 0], [3000, 0], [3000, 3000]], "offset": 2700, "diameter": 25, "fittings": true}));
    let runs = ids(&out);
    let bends: Vec<&Component> = s
        .model
        .elements
        .values()
        .filter_map(|e| match e {
            Element::Component(c) if c.family.starts_with("Conduit Elbow") => Some(c),
            _ => None,
        })
        .collect();
    assert_eq!(bends.len(), 1, "{out}");
    assert_eq!(s.model.families[&bends[0].family].category, crate::family::Category::ConduitFitting);
    let cut = 3000.0 - s.model.run_geom(s.model.elements.get(runs[0]).unwrap()).unwrap().length();
    assert!(cut > 100.0, "six diameters round, not a pipe's one and a half: {cut}");
    let cut = run(&mut s, "cut_to_lengths", json!({"ids": [runs[1]], "length": 1500}));
    assert_eq!(cut["fittings"].as_array().map(Vec::len), Some(1), "a coupling: {cut}");
    let caps = ids(&run(&mut s, "cap_open_ends", json!({"ids": [runs[0]]})));
    assert_eq!(caps.len(), 1);
    // A starter junction box takes the conduits at its sides.
    let boxed = ids(&run(&mut s, "component", json!({"family": "Conduit Junction Box", "at": [6000, 0], "offset": 2700})))[0];
    let end = ids(&run(&mut s, "conduit", json!({"points": [[8000, 0], [9000, 0]], "offset": 2700, "diameter": 25})))[0];
    let joined = run(&mut s, "route", json!({"from": boxed, "to": end}));
    assert!(ids(&joined).iter().all(|i| s.model.elements.get(*i).unwrap().category() == "conduit"), "{joined}");
    let g = s.model.run_geom(s.model.elements.get(end).unwrap()).unwrap();
    assert!(near(g.a[0].min(g.b[0]), 6050.0), "it grows to the box: {g:?}");
    saved(&s);
}
