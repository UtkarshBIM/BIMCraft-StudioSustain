use super::*;
use serde_json::json;

/// Whether every side of a mesh's triangles is shared by another the other way round: it is closed.
fn closed(tris: &[Tri]) -> bool {
    let key = |p: P3| p.map(|v| (v * 1e3).round() as i64);
    let mut sides = std::collections::HashMap::new();
    for t in tris {
        for (a, b) in [(0, 1), (1, 2), (2, 0)] {
            *sides.entry((key(t[a]), key(t[b]))).or_insert(0i32) += 1;
            *sides.entry((key(t[b]), key(t[a]))).or_insert(0i32) -= 1;
        }
    }
    sides.values().all(|n| *n == 0)
}

/// Six times the volume a closed mesh facing out holds.
fn volume(tris: &[Tri]) -> f64 {
    let det =
        |[a, b, c]: &Tri| a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0]);
    tris.iter().map(det).sum::<f64>() / 6.0
}

fn reach(tris: &[Tri]) -> [P3; 2] {
    crate::view3d::bounds(tris.iter().flatten().copied()).expect("it has points")
}

fn straight(w: f64, d: f64, l: f64) -> Geom {
    Geom { a: [0.0, 0.0, 1000.0], b: [l, 0.0, 1000.0], width: w, depth: d, round: false, turn: 0.0, roll: None }
}

#[test]
fn each_kind_is_a_closed_shape_that_fills_its_size_and_is_mostly_open() {
    for kind in [Kind::Ladder, Kind::Perforated] {
        for (w, d) in [(100.0, 50.0), (300.0, 100.0), (900.0, 150.0)] {
            let g = straight(w, d, 3000.0);
            let (tris, swept) = run(&g, &Tray::new(kind), [None, None]);
            assert!(swept.is_empty() && closed(&tris), "{kind:?} {w}");
            assert_eq!(reach(&tris), [[0.0, -w / 2.0, 1000.0 - d / 2.0], [3000.0, w / 2.0, 1000.0 + d / 2.0]], "{kind:?} {w}");
            let v = volume(&tris);
            assert!(v > 0.0 && v < 0.2 * w * d * 3000.0, "{kind:?} {w}: {v}");
        }
    }
}

#[test]
fn a_ladder_has_a_rung_every_spacing_and_a_long_tray_is_capped() {
    let t = Tray::new(Kind::Ladder);
    assert_eq!(t.steps(3000.0, RUNG.0, MAX_RUNGS).len(), 10);
    assert_eq!(t.steps(1e6, RUNG.0, MAX_RUNGS).len(), MAX_RUNGS);
    assert!(t.steps(10.0, RUNG.0, MAX_RUNGS).is_empty());
    let (tris, _) = run(&straight(300.0, 50.0, 1e6), &Tray::new(Kind::Perforated), [None, None]);
    assert!(tris.len() < 20_000, "{}", tris.len());
}

#[test]
fn fittings_of_trays_are_closed_and_meet_their_runs() {
    for kind in [Kind::Ladder, Kind::Perforated] {
        let t = Tray::new(kind);
        for open in [Open::Z, Open::Y(true), Open::Y(false)] {
            let e = elbow(&t, (300.0, 100.0), (300.0, 100.0), 90.0, 300.0, open);
            assert!(closed(&e) && volume(&e) > 0.0, "{kind:?} {open:?}");
            let [lo, hi] = reach(&e);
            assert!((lo[0] + 300.0).abs() < 0.01 && (hi[1] - 300.0).abs() < 0.01, "{lo:?} {hi:?}");
            let x = transition(&t, (300.0, 100.0), (200.0, 100.0), 400.0, (50.0, 0.0), open);
            assert!(closed(&x) && volume(&x) > 0.0, "{kind:?} {open:?}");
        }
        for angle in [45.0, 90.0, 120.0] {
            for through in [false, true] {
                let b = branched(&t, (300.0, 100.0), (200.0, 100.0), angle, 500.0, 500.0, through);
                assert!(closed(&b) && volume(&b) > 0.0, "{kind:?} {angle}");
            }
        }
    }
}

fn exec(s: &mut crate::engine::Session, c: &str, p: serde_json::Value) -> serde_json::Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c}: {e}"))
}

#[test]
fn a_project_starts_with_both_kinds_and_a_type_takes_a_shape() {
    let mut s = crate::engine::Session::default();
    let types = &s.model.types.runs["cabletray"];
    for k in [Kind::Ladder, Kind::Perforated] {
        assert!(types.values().filter(|t| t.tray.is_some_and(|t| t.kind == k)).count() >= 8);
    }
    exec(
        &mut s,
        "type",
        json!({"category": "cabletray", "name": "Mine", "width": 400, "depth": 80, "material": "Metal", "tray": "ladder"}),
    );
    exec(&mut s, "type", json!({"category": "cabletray", "name": "Mine", "tray": {"spacing": 250}}));
    assert_eq!(s.model.types.runs["cabletray"]["Mine"].tray, Some(Tray { spacing: 250.0, ..Tray::new(Kind::Ladder) }));
    for bad in [
        json!({"tray": "wicker"}),
        json!({"tray": {"spacing": 1}}),
        json!({"tray": {"kind": "ladder", "thickness": 90}}),
        json!({"round": true}),
    ] {
        let mut p = json!({"category": "cabletray", "name": "Mine"});
        for (k, v) in bad.as_object().unwrap() {
            p[k] = v.clone();
        }
        assert!(s.execute("type", &p).is_err(), "{bad}");
    }
    assert!(s.execute("type", &json!({"category": "duct", "name": "D", "width": 400, "depth": 80, "tray": "ladder"})).is_err());
}

#[test]
fn trays_drawn_with_fittings_get_ones_of_their_kind_and_a_riser_opens_as_its_elbow() {
    let mut s = crate::engine::Session::default();
    exec(
        &mut s,
        "cable_tray",
        json!({"points": [[0, 0], [4000, 0], [4000, 4000]], "type": "Ladder 300 x 100", "offset": 2800, "fittings": true}),
    );
    exec(&mut s, "cable_tray", json!({"points": [[2000, 3000], [2000, 0]], "type": "Ladder 200 x 100", "offset": 2800, "fittings": true}));
    let names: Vec<&String> = s.model.families.keys().filter(|k| k.starts_with("Cable Tray ") && k.contains("Ladder")).collect();
    assert!(names.iter().any(|n| n.contains("Elbow")) && names.iter().any(|n| n.contains("Tee")), "{names:?}");
    let r = exec(&mut s, "cable_tray", json!({"points": [[9000, 0], [12000, 0]], "type": "Perforated 300 x 50", "offset": 500}));
    let up = exec(
        &mut s,
        "cable_tray",
        json!({"points": [[12000, 0], [12000, 0]], "type": "Perforated 300 x 50", "offset": 500, "end_offset": 2500}),
    );
    let ids: Vec<serde_json::Value> = [&r, &up].iter().map(|v| v["ids"][0].clone()).collect();
    let made = exec(&mut s, "fittings", json!({"ids": ids}));
    assert_eq!(made["fittings"].as_array().map(Vec::len), Some(1), "{made}");
}

#[test]
fn a_trays_shape_goes_out_to_ifc_and_comes_back() {
    let mut s = crate::engine::Session::default();
    exec(&mut s, "cable_tray", json!({"points": [[0, 0], [4000, 0]], "type": "Ladder 300 x 100", "offset": 2800}));
    exec(&mut s, "cable_tray", json!({"points": [[0, 2000], [0, 2500]], "type": "Perforated 600 x 100", "offset": 2800}));
    let text = crate::ifc::export(&s.model);
    assert!(text.contains(".CABLELADDERSEGMENT.") && text.contains(".CABLETRAYSEGMENT."));
    let back = crate::import::ifc(text.as_bytes(), "back").expect("it reads").model;
    let mut trays: Vec<(f64, f64, Option<Tray>)> = back
        .elements
        .iter()
        .filter(|(_, e)| e.category() == "cabletray")
        .filter_map(|(_, e)| back.run_type(e))
        .map(|t| (t.width, t.depth, t.tray))
        .collect();
    trays.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(trays, [(300.0, 100.0, Some(Tray::new(Kind::Ladder))), (600.0, 100.0, Some(Tray::new(Kind::Perforated)))]);
}
