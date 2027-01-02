//! Area plans, colour plans and revisions.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::ids::Id;
use crate::model::Element;
use crate::render::{Prim, Rgb};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}
fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.011
}
/// Two rooms side by side, 4 by 5 m and 6 by 5 m to centre lines, in 200 mm walls.
fn flat() -> (Session, Vec<Id>) {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0,0],[10000,0],[10000,5000],[0,5000]], "closed": true, "type": "Generic - 200mm"}));
    run(&mut s, "wall", json!({"points": [[4000,0], [4000,5000]], "type": "Generic - 200mm"}));
    let a = run(&mut s, "room", json!({"point": [1000,1000], "name": "Kitchen"}));
    let b = run(&mut s, "room", json!({"point": [8000,1000], "name": "Living"}));
    let ids = [&a, &b].iter().filter_map(|v| v["id"].as_u64()).collect();
    (s, ids)
}
fn drawn(s: &Session, view: Id) -> crate::render::Drawing {
    crate::render::draw(&s.model, view, crate::render::plan_fit(&s.model, view, 1200, 800, false))
}
fn fills(s: &Session, view: Id) -> Vec<Rgb> {
    let d = drawn(s, view);
    d.prims.iter().filter_map(|p| if let Prim::Fill { color, .. } = p { Some(*color) } else { None }).collect()
}
fn words(d: &crate::render::Drawing) -> usize {
    d.prims.len()
}

#[test]
fn an_area_is_measured_as_its_scheme_says() {
    let (mut s, rooms) = flat();
    let area = |s: &mut Session, p: Value| run(s, "area", p)["area_m2"].as_f64().unwrap_or(-1.0);
    // Both rooms to their finish faces, 3.8 and 5.8 by 4.8, with the 0.2 wall between them: 9.8 by 4.8.
    assert!(near(area(&mut s, json!({"rooms": rooms, "scheme": "Carpet Area"})), 9.8 * 4.8));
    run(&mut s, "area_scheme", json!({"name": "Net", "measure": "finish", "partitions": false}));
    assert!(near(area(&mut s, json!({"rooms": rooms, "scheme": "Net"})), 9.6 * 4.8));
    // One room built-up: to the outer faces, and the middle of the wall it shares.
    assert!(near(area(&mut s, json!({"at": [1000,1000], "scheme": "Built-up Area"})), 4.1 * 5.2));
    assert!(near(area(&mut s, json!({"at": [8000,1000], "scheme": "Built-up Area"})), 6.1 * 5.2));
    assert!(near(area(&mut s, json!({"at": [8000,1000], "scheme": "Gross Building"})), 10.2 * 5.2));
    run(&mut s, "area_scheme", json!({"name": "Axes", "measure": "centre"}));
    assert!(near(area(&mut s, json!({"rooms": rooms, "scheme": "Axes"})), 50.0));
    assert!(near(area(&mut s, json!({"boundary": [[0,0],[2000,0],[2000,1000],[0,1000]], "scheme": "Axes"})), 2.0));
    // In the open it has none, and says so.
    let out = run(&mut s, "area", json!({"at": [30000, 0], "scheme": "Axes"}));
    assert_eq!(out["area_m2"], json!(0.0));
    assert!(out["warning"].is_string());
}

#[test]
fn an_area_follows_its_walls_and_gains_and_loses_spaces() {
    let (mut s, _) = flat();
    let id = run(&mut s, "area", json!({"at": [1000,1000]}))["id"].as_u64().unwrap();
    let size = |s: &Session| {
        crate::schedule::field_value_with(&s.model, id, "Area", &crate::rooms::Rooms::new(&s.model))
            .and_then(|v| v.1.as_f64())
            .unwrap_or(-1.0)
    };
    assert!(near(size(&s), 3.8 * 4.8));
    run(&mut s, "area", json!({"id": id, "at": [8000,1000]}));
    assert!(near(size(&s), 9.8 * 4.8));
    let wall = s.model.elements.iter().filter(|(_, e)| matches!(e, Element::Wall(_))).map(|(id, _)| *id).next_back().unwrap();
    run(&mut s, "area", json!({"id": id, "remove": [[7000,3000]]}));
    run(&mut s, "move", json!({"ids": [wall], "by": [1000, 0]}));
    assert!(near(size(&s), 4.8 * 4.8));
    assert!(s.execute("area", &json!({"id": id, "remove": [[1000,1000]]})).is_err());
    // It comes back from a file as it was.
    let text = s.model.to_json().unwrap();
    let (m, left) = crate::model::Model::read(&text).unwrap();
    assert!(left.is_empty(), "{left:?}");
    assert_eq!(m.elements.get(id), s.model.elements.get(id));
    assert_eq!(m.area_schemes, s.model.area_schemes);
}

#[test]
fn an_area_plan_shows_its_own_scheme_only() {
    let (mut s, _) = flat();
    let out = run(&mut s, "area_plan", json!({"scheme": "Built-up Area", "areas": "rooms", "colours": true}));
    let view = out["id"].as_u64().unwrap();
    assert_eq!(out["areas"].as_array().map(Vec::len), Some(2));
    assert!(out["name"].as_str().is_some_and(|n| n.contains("Built-up Area")), "{out}");
    let told = run(&mut s, "colour_plan", json!({"view": view}));
    assert_eq!(told["of"], "area");
    let legend = told["legend"].as_array().unwrap().clone();
    assert_eq!(legend.iter().map(|l| l["value"].as_str().unwrap()).collect::<Vec<_>>(), ["Kitchen", "Living"]);
    let painted = fills(&s, view);
    for l in &legend {
        let [r, g, b]: [u8; 3] = serde_json::from_value(l["colour"].clone()).unwrap();
        assert!(painted.contains(&Rgb(r, g, b)), "{l}");
    }
    // The level's own plan shows none of it.
    let level = *s.model.elements.iter().find(|(_, e)| matches!(e, Element::Level(_))).unwrap().0;
    let d = drawn(&s, level);
    let before = words(&d);
    run(&mut s, "area", json!({"rooms": [], "at": [1000, 1000], "scheme": "Carpet Area"}));
    assert_eq!(words(&drawn(&s, level)), before);
    // A scheme in use stays; its name changes everywhere.
    assert!(s.execute("area_scheme", &json!({"name": "Built-up Area", "delete": true})).is_err());
    run(&mut s, "area_scheme", json!({"name": "Built-up Area", "rename": "BUA"}));
    assert_eq!(fills(&s, view), painted);
}

#[test]
fn a_plan_colours_its_rooms_by_a_field() {
    let (mut s, rooms) = flat();
    let level = *s.model.elements.iter().find(|(_, e)| matches!(e, Element::Level(_))).unwrap().0;
    let told = run(&mut s, "colour_plan", json!({"view": level, "by": "Name", "colours": {"Living": "#102030"}}));
    assert_eq!(told["legend"][1], json!({"value": "Living", "colour": [16, 32, 48]}));
    assert!(fills(&s, level).contains(&Rgb(16, 32, 48)));
    // By size, in bands.
    let told = run(&mut s, "colour_plan", json!({"view": level, "by": "Area", "bands": [25]}));
    assert_eq!(told["legend"].as_array().map(Vec::len), Some(2));
    assert!(told["legend"][0]["value"].as_str().is_some_and(|v| v.starts_with('<')), "{told}");
    // Its legend keeps up with it.
    let legend = run(&mut s, "colour_legend", json!({"view": level, "at": [12000, 5000]}));
    assert_eq!(legend["rows"].as_array().map(Vec::len), Some(2));
    run(&mut s, "modify", json!({"id": rooms[0], "name": "Living"}));
    run(&mut s, "colour_plan", json!({"view": level, "by": "Name"}));
    let id = legend["id"].as_u64().unwrap();
    let Some(Element::Table(t)) = s.model.elements.get(id) else { panic!("no legend") };
    assert_eq!(crate::table::shown(&s.model, t).rows, [["Living"]]);
    for wrong in [
        json!({"view": level, "by": "Colour of its door"}),
        json!({"view": level, "by": "Name", "bands": [1]}),
        json!({"view": level, "by": "Area", "bands": [3, 2]}),
    ] {
        assert!(s.execute("colour_plan", &wrong).is_err(), "{wrong}");
    }
    // On a sheet it says which plan, and goes with it.
    run(&mut s, "sheet", json!({"name": "Plans"}));
    assert!(s.execute("colour_legend", &json!({"sheet": "A101", "at": [20, 200]})).is_err());
    run(&mut s, "colour_legend", json!({"sheet": "A101", "at": [30, 200], "of": level}));
    run(&mut s, "colour_plan", json!({"view": level, "off": true}));
    assert!(!fills(&s, level).contains(&Rgb(16, 32, 48)));
}

#[test]
fn revisions_go_on_clouds_sheets_and_title_blocks() {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}));
    let level = *s.model.elements.iter().find(|(_, e)| matches!(e, Element::Level(_))).unwrap().0;
    let sheet = run(&mut s, "sheet", json!({"name": "Plans"}))["id"].as_u64().unwrap();
    run(&mut s, "place", json!({"sheet": "A101", "view": level}));
    let plain = crate::sheet::draw(&s.model, sheet).unwrap().prims.len();
    let first = run(&mut s, "revision", json!({"description": "For approval", "date": "2027-01-04"}));
    assert_eq!(first["number"], "1");
    assert!(first["id"].is_u64(), "{first}");
    run(&mut s, "revision", json!({"description": "Kitchen moved", "issued_by": "AB"}));
    run(&mut s, "revision", json!({"add": true}));
    // Its clouds say which a sheet carries.
    let cloud = |r: &str| json!({"view": level, "cloud": 400, "revision": r, "points": [[1000,1000],[3000,1000],[3000,2000],[1000,2000],[1000,1000]]});
    run(&mut s, "detail_line", cloud("2"));
    let on = run(&mut s, "revision", json!({"sheet": "A101"}));
    assert_eq!(on["revisions"].as_array().map(|a| a.iter().map(|r| r["number"].as_str().unwrap()).collect::<Vec<_>>()), Some(vec!["2"]));
    run(&mut s, "revision", json!({"number": "1", "sheet": "A101"}));
    let values = crate::sheet::title_values(&s.model, sheet);
    assert_eq!((values["REVISION"].as_str(), values["REVISION_DESCRIPTION"].as_str()), ("2", "Kitchen moved"));
    assert!(crate::sheet::draw(&s.model, sheet).unwrap().prims.len() > plain + 20, "its table over the title box");
    // Placed as a table of its own.
    let t = run(&mut s, "revision_table", json!({"sheet": "A101", "at": [30, 280]}));
    assert_eq!(t["rows"][0][1], "For approval");
    // Issued, it stays as it is.
    run(&mut s, "revision", json!({"number": "2", "issued": true}));
    assert!(s.execute("revision", &json!({"number": "2", "description": "x"})).is_err());
    assert!(s.execute("detail_line", &cloud("2")).is_err());
    assert!(s.execute("revision", &json!({"number": "2", "delete": true})).is_err());
    run(&mut s, "revision", json!({"number": "2", "issued": false, "rename": "B"}));
    assert_eq!(crate::sheet::title_values(&s.model, sheet)["REVISION"], "B");
    // Moved ahead of another.
    run(&mut s, "revision", json!({"number": "3", "before": "1"}));
    let all = run(&mut s, "revision", json!({}));
    assert_eq!(all["revisions"].as_array().unwrap().iter().map(|r| r["number"].as_str().unwrap()).collect::<Vec<_>>(), ["3", "1", "B"]);
    let text = s.model.to_json().unwrap();
    let (m, left) = crate::model::Model::read(&text).unwrap();
    assert!(left.is_empty(), "{left:?}");
    assert_eq!((m.revisions.len(), crate::sheet::title_values(&m, sheet)["REVISION"].as_str()), (3, "B"));
}

#[test]
fn revision_numbers_go_on_from_the_last() {
    use crate::revisions::after;
    assert_eq!(
        [None, Some("9"), Some("P09"), Some("A"), Some("Z"), Some("AZ"), Some("?")].map(after),
        ["1", "10", "P10", "B", "AA", "BA", "? 2"]
    );
}

/// A table on a plan is lettered as large as its rows are ruled, whatever the picture's size: its words stay in their cells.
#[test]
fn a_legend_s_words_stay_in_its_frame_at_any_size_of_the_picture() {
    let (mut s, _) = flat();
    let level = s.model.levels()[0].0;
    run(&mut s, "colour_plan", json!({"view": level, "by": "Name"}));
    let id = run(&mut s, "colour_legend", json!({"view": level, "at": [12000, 5000]}))["id"].as_u64().unwrap();
    for (width, height) in [(300, 200), (1200, 800), (3600, 2400)] {
        let d = crate::render::draw(&s.model, level, crate::render::plan_fit(&s.model, level, width, height, false));
        let of = d.prims.iter().zip(&d.owners).filter(|(_, o)| **o == Some(id)).map(|(p, _)| p);
        let (mut frame, mut words) = (Vec::new(), Vec::new());
        for p in of {
            // The frame and the rows' rules are two points long and level or upright across the table; letters are the rest.
            let pts = p.points();
            let wide = pts.iter().map(|q| q.0).fold(f32::MIN, f32::max) - pts.iter().map(|q| q.0).fold(f32::MAX, f32::min);
            words.extend(pts.iter().map(|q| q.0));
            if pts.len() == 2 && pts[0].1 == pts[1].1 {
                frame.push((wide, pts[0].0.min(pts[1].0)));
            }
        }
        let (wide, left) = frame.into_iter().max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
        for x in words {
            assert!(x >= left - 1.0 && x <= left + wide + 1.0, "{width}: {x} outside {left}..{}", left + wide);
        }
    }
}
