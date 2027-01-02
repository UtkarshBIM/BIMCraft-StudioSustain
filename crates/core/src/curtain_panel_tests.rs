//! Curtain panels that aren't flat: the forms a panel type may have and the families it may be modelled as, through the commands,
//! and what the layout, the 3D scene, plans and IFC make of them.

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::curtain::{self, Layout, PartKind, Shape};
use crate::engine::Session;
use crate::model::Element;
use crate::view3d::P3;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn fails(s: &mut Session, id: &str, p: Value) -> String {
    let before = s.model.clone();
    let e = s.execute(id, &p).expect_err(&format!("{id} {p} should fail"));
    assert_eq!(*s.model, *before, "a refused {id} changes nothing");
    e
}

fn panel(s: &mut Session, form: Value) -> Value {
    run(s, "type", json!({"category": "curtainpanel", "name": "P", "form": form}))["type"].clone()
}

/// A wall 3000 by 3000 of cells 1500 by 1000, `extra` over its pattern, no mullions, every panel of type `P`.
fn wall(s: &mut Session, extra: Value) -> u64 {
    let mut c = json!({"columns": {"segments": [1500]}, "rows": {"segments": [1000]}, "panels": [["P"]], "mullion": null});
    for (k, v) in extra.as_object().into_iter().flatten() {
        c[k] = v.clone();
    }
    run(s, "type", json!({"category": "wall", "name": "CW", "curtain": c}));
    run(s, "wall", json!({"points": [[0, 0], [3000, 0]], "type": "CW", "height": 3000}))["ids"][0].as_u64().unwrap()
}

fn layout(s: &Session, id: u64) -> Layout {
    curtain::layout(&s.model, s.model.wall(id).unwrap())
}

fn panels(l: &Layout) -> Vec<&Shape> {
    l.shapes.iter().filter(|s| s.kind == PartKind::Panel).collect()
}

fn volume(tris: &[[P3; 3]]) -> f64 {
    let det =
        |[a, b, c]: &[P3; 3]| a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0]);
    tris.iter().map(det).sum::<f64>() / 6.0
}

/// Every side of a triangle is another's, the other way round: a closed solid.
fn closed(tris: &[[P3; 3]]) {
    let key = |p: P3| p.map(|x| (x * 1000.0).round() as i64);
    let mut seen: HashMap<([i64; 3], [i64; 3]), i32> = HashMap::new();
    for t in tris {
        for i in 0..3 {
            let (a, b) = (key(t[i]), key(t[(i + 1) % 3]));
            *seen.entry(if a < b { (a, b) } else { (b, a) }).or_default() += if a < b { 1 } else { -1 };
        }
    }
    let open = seen.values().filter(|n| **n != 0).count();
    assert_eq!(open, 0, "{open} open sides of {} triangles", tris.len());
}

fn extent(tris: &[[P3; 3]]) -> [[f64; 2]; 3] {
    std::array::from_fn(|k| {
        let v = || tris.iter().flatten().map(|p| p[k]);
        [v().fold(f64::INFINITY, f64::min), v().fold(f64::NEG_INFINITY, f64::max)]
    })
}

fn near(a: f64, b: f64, by: f64) {
    assert!((a - b).abs() <= by, "{a} isn't {b}");
}

/// A cassette: a back sheet of a parameter's width and height, a rib on its front (its -y) at its left, of another material.
fn cassette(s: &mut Session) {
    run(s, "material", json!({"name": "Zinc", "color": [120, 130, 140]}));
    let all = [["-Width / 2", "0"], ["Width / 2", "0"], ["Width / 2", "20"], ["-Width / 2", "20"]];
    let rib = [["-Width / 2", "-80"], ["-Width / 2 + 100", "-80"], ["-Width / 2 + 100", "0"], ["-Width / 2", "0"]];
    run(
        s,
        "family",
        json!({"name": "Cassette", "category": "generic",
            "parameters": [{"name": "Width", "value": 600}, {"name": "Height", "value": 600}],
            "forms": [{"profile": all, "from": 0, "to": "Height"}, {"profile": rib, "from": 0, "to": "Height", "material": "Zinc"}],
            "types": {"Standard": {}}}),
    );
}

#[test]
fn every_form_fills_its_cell_and_is_a_closed_solid() {
    for form in [
        json!("perforated"),
        json!({"form": "perforated", "hole": 30, "length": 90, "spacing": 120, "staggered": true}),
        json!({"form": "perforated", "hole": 50, "spacing": 150, "rise": 200, "margin": 100, "square": true}),
        json!("folded"),
        json!({"form": "folded", "pitch": 250, "flat": 0.5, "sheet": 1, "upright": false}),
        json!("pyramid"),
        json!("louvred"),
        json!({"form": "louvred", "spacing": 150, "sheet": 20, "angle": 45, "upright": true}),
        json!({"form": "louvred", "angle": 80, "spacing": 300}),
    ] {
        let mut s = Session::new();
        let t = panel(&mut s, form.clone());
        let id = wall(&mut s, json!({}));
        let l = layout(&s, id);
        let all = panels(&l);
        assert_eq!(all.len(), 1, "{form}: alike panels are one shape");
        let (shape, tris) = (all[0], all[0].tris());
        closed(&tris);
        let v = volume(&tris);
        let plain = shape.size.iter().product::<f64>();
        assert!(v > 0.0 && v < plain * 0.999, "{form}: {v} of {plain}");
        for (k, size) in [(0, shape.size[0]), (2, shape.size[1]), (1, t["thickness"].as_f64().unwrap())] {
            let [lo, hi] = extent(&tris)[k];
            near(lo, -size / 2.0, 0.01);
            near(hi, size / 2.0, 0.01);
        }
    }
}

#[test]
fn a_perforated_sheet_loses_what_its_holes_take() {
    let mut s = Session::new();
    panel(&mut s, json!({"form": "perforated", "hole": 50, "spacing": 100, "margin": 25, "square": true}));
    let id = wall(&mut s, json!({}));
    let l = layout(&s, id);
    let shape = panels(&l)[0];
    // 15 by 10 holes, 50 square, in 1500 by 1000.
    assert_eq!(shape.size, [1500.0, 1000.0, 3.0]);
    near(volume(&shape.tris()), (1500.0 * 1000.0 - 150.0 * 2500.0) * 3.0, 1.0);
}

#[test]
fn a_louvre_s_blades_fall_toward_the_exterior_and_a_pyramid_rises_to_it() {
    let mut s = Session::new();
    panel(&mut s, json!("louvred"));
    let id = wall(&mut s, json!({}));
    let tris = panels(&layout(&s, id))[0].tris();
    let out = |k: f64| tris.iter().flatten().filter(|p| (p[1] - k).abs() < 0.01).map(|p| p[2]).fold(f64::INFINITY, f64::min);
    assert!(out(37.5) < out(-37.5) - 40.0, "the outer edge is the lower");
    panel(&mut s, json!("pyramid"));
    let tris = panels(&layout(&s, id))[0].tris();
    let tip: Vec<&P3> = tris.iter().flatten().filter(|p| p[1] > 74.9).collect();
    assert!(!tip.is_empty() && tip.iter().all(|p| p[0].abs() < 0.01 && p[2].abs() < 0.01), "its point is over its middle, outside");
}

#[test]
fn a_family_s_panel_follows_each_cell_and_keeps_its_ribs_size() {
    let mut s = Session::new();
    cassette(&mut s);
    let t = panel(&mut s, json!({"form": "family", "family": "Cassette", "type": "Standard"}));
    assert_eq!(t["thickness"], json!(100.0), "as deep as the family is");
    let id = wall(&mut s, json!({}));
    let l = layout(&s, id);
    let shape = panels(&l)[0];
    let groups = shape.groups();
    assert_eq!(groups.iter().map(|g| g.0.as_str()).collect::<Vec<_>>(), ["", "Zinc"]);
    groups.iter().for_each(|g| closed(&g.1));
    let [sheet, rib] = [&groups[0].1, &groups[1].1].map(|t| extent(t));
    assert_eq!((sheet[0], sheet[2]), ([-750.0, 750.0], [-500.0, 500.0]), "it fills the cell");
    // The family's own width, not stretched: the rib is still 100 wide, on the outside, at the left seen from there.
    near(rib[0][0], 650.0, 0.01);
    near(rib[0][1], 750.0, 0.01);
    near(rib[1][1], 50.0, 0.01);
    assert!(sheet[1][1] < rib[1][1] - 79.0);
    // The family changed, the panels with it.
    run(&mut s, "rename", json!({"family": "Cassette", "rename": "Tray"}));
    let form = serde_json::to_value(&s.model.types.curtain_panel["P"].form).unwrap();
    assert_eq!(form, json!({"form": "family", "family": "Tray", "type": "Standard"}));
    assert_eq!(panels(&layout(&s, id))[0].groups().len(), 2);
    run(&mut s, "rename_type", json!({"family": "Tray", "type": "Standard", "name": "Deep"}));
    let form = serde_json::to_value(&s.model.types.curtain_panel["P"].form).unwrap();
    assert_eq!(form, json!({"form": "family", "family": "Tray", "type": "Deep"}));
    // Kept by what uses it, through a file too.
    assert!(fails(&mut s, "delete_type", json!({"family": "Tray"})).contains("used"));
    let back = crate::model::Model::read(&s.model.to_json().unwrap()).unwrap().0;
    assert_eq!(back.types.curtain_panel["P"], s.model.types.curtain_panel["P"]);
}

#[test]
fn what_is_modelled_in_the_project_becomes_a_panel() {
    let mut s = Session::new();
    cassette(&mut s);
    let c = run(&mut s, "component", json!({"family": "Cassette", "type": "Standard", "at": [9000, 9000]}))["id"].clone();
    let made = run(&mut s, "panel_from_model", json!({"ids": [c]}));
    assert_eq!((&made["family"], &made["name"]), (&json!("Cassette"), &json!("Cassette")), "its own family, still editable");
    // Two walls set square, as one shape.
    let a = run(&mut s, "wall", json!({"points": [[5000, 0], [5000, 2000]], "height": 1000}))["ids"][0].clone();
    let made = run(&mut s, "panel_from_model", json!({"ids": [a, c], "name": "Odd", "thickness": 80}));
    assert_eq!((&made["family"], &made["type"], &made["thickness"]), (&json!("Odd"), &json!("Morph"), &json!(80.0)));
    assert!(s.model.types.curtain_panel.contains_key("Odd"));
    assert!(matches!(s.model.elements.get(a.as_u64().unwrap()), Some(Element::Wall(_))), "what it was made of stays");
    let made = run(&mut s, "panel_from_model", json!({"ids": [a], "name": "Slab"}));
    let wide = s.model.types.wall.values().map(|t| t.thickness).collect::<Vec<_>>();
    assert!(wide.contains(&made["thickness"].as_f64().unwrap()), "its wider way runs along the panel: {made}");
    assert!(fails(&mut s, "panel_from_model", json!({"ids": []})).contains("ids"));
}

#[test]
fn a_cell_a_shaped_wall_cuts_keeps_what_of_the_form_is_inside() {
    let gable = json!([[[0, 0], [3000, 0], [3000, 1500], [1500, 3000], [0, 1500]]]);
    for form in [
        json!({"form": "perforated", "hole": 60, "spacing": 150, "margin": 20}),
        json!("folded"),
        json!("pyramid"),
        json!("louvred"),
        json!({"form": "family", "family": "Cassette", "type": "Standard"}),
    ] {
        let mut s = Session::new();
        cassette(&mut s);
        panel(&mut s, form.clone());
        let id = wall(&mut s, json!({}));
        run(&mut s, "modify", json!({"id": id, "profile": gable}));
        let l = layout(&s, id);
        let cut: Vec<&Shape> = panels(&l).into_iter().filter(|s| s.face.is_some()).collect();
        assert!(!cut.is_empty(), "{form}");
        for shape in cut {
            let flat = Shape { modelled: None, ..shape.clone() };
            let (v, whole) = (volume(&shape.tris()), volume(&flat.tris()));
            assert!(v > 0.0 && v < whole * 0.999, "{form}: {v} of {whole}");
            let (e, f) = (extent(&shape.tris()), extent(&flat.tris()));
            for k in 0..3 {
                assert!(e[k][0] >= f[k][0] - 0.1 && e[k][1] <= f[k][1] + 0.1, "{form}: {e:?} past {f:?}");
            }
        }
    }
}

#[test]
fn a_turned_pattern_s_diamonds_take_a_form() {
    let mut s = Session::new();
    panel(&mut s, json!("pyramid"));
    let id = wall(&mut s, json!({"columns": {"segments": [1000]}, "angle": 45}));
    let l = layout(&s, id);
    let all = panels(&l);
    assert!(all.iter().any(|s| s.face.as_ref().is_some_and(|f| f.len() == 4)));
    all.iter().for_each(|s| closed(&s.tris()));
}

#[test]
fn the_3d_scene_the_plan_and_ifc_draw_the_form() {
    let mut s = Session::new();
    cassette(&mut s);
    panel(&mut s, json!({"form": "family", "family": "Cassette", "type": "Standard"}));
    let id = wall(&mut s, json!({}));
    let l = layout(&s, id);
    let drawn = crate::view3d::element_triangles(&s.model, id);
    let want: usize = l.parts.iter().map(|p| l.shapes[p.shape as usize].tris().len()).sum();
    assert_eq!(drawn.len(), want);
    let zinc = drawn.iter().filter(|(_, c)| (c.0, c.1, c.2) == (120, 130, 140)).count();
    assert!(zinc > 0 && zinc < want, "its rib in the material it names");
    // Outside is north of a wall drawn from west to east: the ribs stand there.
    let ys: Vec<f64> = drawn.iter().filter(|(_, c)| c.0 == 120).flat_map(|(t, _)| t.iter().map(|p| p[1])).collect();
    let all: Vec<f64> = drawn.iter().flat_map(|(t, _)| t.iter().map(|p| p[1])).collect();
    near(ys.iter().copied().fold(f64::MIN, f64::max), all.iter().copied().fold(f64::MIN, f64::max), 0.01);
    let ifc = crate::ifc::export(&s.model);
    assert_eq!(ifc.matches("IFCPLATE(").count(), 6);
    assert_eq!(ifc.matches("IFCTRIANGULATEDFACESET(").count(), 2, "its two solids, once for the six alike");
}

#[test]
fn too_much_of_a_form_is_drawn_flat_and_said() {
    let mut s = Session::new();
    panel(&mut s, json!({"form": "perforated", "hole": 4, "spacing": 8, "margin": 0}));
    let id = wall(&mut s, json!({}));
    assert_eq!(layout(&s, id).flat, ["P"]);
    assert!(panels(&layout(&s, id)).iter().all(|s| !s.is_cut()));
    assert!(s.model.warnings().iter().any(|w| w.contains(&id.to_string()) && w.contains("flat")));
    panel(&mut s, json!("perforated"));
    assert!(layout(&s, id).flat.is_empty());
}

#[test]
fn a_form_s_sizes_are_checked_and_flat_takes_it_away() {
    let mut s = Session::new();
    cassette(&mut s);
    for (form, says) in [
        (json!("bent"), "perforated"),
        (json!({"form": "folded", "pich": 3}), "pich"),
        (json!({"form": "folded", "pitch": 0}), "pitch"),
        (json!({"form": "folded", "pitch": 1e300}), "pitch"),
        (json!({"form": "folded", "flat": 1}), "flat"),
        (json!({"form": "perforated", "hole": 50, "spacing": 50}), "touch"),
        (json!({"form": "perforated", "hole": 50, "length": 20}), "length"),
        (json!({"form": "perforated", "hole": 50, "length": 200, "spacing": 90, "rise": 150}), "touch"),
        (json!({"form": "louvred", "angle": 90}), "angle"),
        (json!({"form": "louvred", "sheet": 500}), "sheet"),
        (json!({"form": "family", "family": "Nothing", "type": "Standard"}), "Nothing"),
        (json!({"form": "family", "family": "Cassette", "type": "Large"}), "Standard"),
        (json!(7), "form"),
    ] {
        let e = fails(&mut s, "type", json!({"category": "curtainpanel", "name": "P", "form": form}));
        assert!(e.contains(says), "{form}: {e}");
    }
    panel(&mut s, json!("folded"));
    // Its other sizes change, the form stays; and `flat` takes it away.
    run(&mut s, "type", json!({"category": "curtainpanel", "name": "P", "offset": 20}));
    assert!(s.model.types.curtain_panel["P"].form.is_some());
    panel(&mut s, json!("flat"));
    assert!(s.model.types.curtain_panel["P"].form.is_none());
}

#[test]
fn a_form_comes_along_with_what_is_inserted_from_another_file() {
    let mut from = Session::new();
    cassette(&mut from);
    panel(&mut from, json!({"form": "family", "family": "Cassette", "type": "Standard"}));
    let id = wall(&mut from, json!({}));
    let mut to = Session::new();
    assert!(from.model.wall(id).is_some());
    let path = std::env::temp_dir().join(format!("bimcraft-panel-{}.bimc", std::process::id()));
    run(&mut from, "save", json!({"path": path}));
    run(&mut to, "insert", json!({"path": path}));
    let _ = std::fs::remove_file(&path);
    assert!(to.model.types.curtain_panel["P"].form.is_some() && to.model.families.contains_key("Cassette"));
    let id = *to.model.elements.iter().find(|(_, e)| matches!(e, Element::Wall(_))).unwrap().0;
    assert_eq!(panels(&layout(&to, id))[0].groups().len(), 2);
}
