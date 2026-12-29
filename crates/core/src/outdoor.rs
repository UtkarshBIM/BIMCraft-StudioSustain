//! The families the Facade and the Landscape tabs place, BIMCraft's own drawings, loaded on demand by `symbol_set` (`facade`,
//! `landscape`) so that a project of neither doesn't list them: trees and shrubs with the data a plant schedule reads, site
//! furniture, and the fins that shade a facade. Each stands on its origin; what has a front faces -y, as the furniture does.

use bimcraft_i18n::msg;
use serde_json::{Value, json};

use crate::family::Family;
use crate::language::Language;

/// The materials they are made of that a project may not have, each with its colour.
pub const MATERIALS: &[(&str, &str)] =
    &[(msg!("Foliage"), "#5d8a4a"), (msg!("Dark Foliage"), "#3f6b45"), (msg!("Bark"), "#7a5c43"), (msg!("Painted Steel"), "#4a5056")];

fn length(name: &str, value: f64) -> Value {
    json!({"name": name, "value": value})
}

fn words(name: &str, value: &str) -> Value {
    json!({"name": name, "kind": "text", "value": value})
}

fn made_of(name: &str, value: &str) -> Value {
    json!({"name": name, "kind": "material", "value": value})
}

/// A solid turned all the way round the z axis: `half`, its points out from the axis and up.
fn turned(half: &[[String; 2]], material: &str) -> Value {
    json!({"plane": "xz", "profile": half, "axis": [[0, 0], [0, 1]], "from": 0, "to": 360, "material": material})
}

fn block(x: [&str; 2], y: [&str; 2], z: [&str; 2], material: &str) -> Value {
    json!({"profile": [[x[0], y[0]], [x[1], y[0]], [x[1], y[1]], [x[0], y[1]]], "from": z[0], "to": z[1], "material": material})
}

fn post(at: [&str; 2], radius: &str, z: [&str; 2], material: &str) -> Value {
    json!({"circle": {"centre": at, "radius": radius}, "from": z[0], "to": z[1], "material": material})
}

/// The families of set `set`, named in `language`; none for a set that isn't one of these.
pub fn families(set: &str, language: Language) -> Vec<(String, Family)> {
    let made = match set {
        "landscape" => landscape(language),
        "facade" => facade(language),
        _ => Vec::new(),
    };
    made.into_iter().filter_map(|(name, v)| Some((name, serde_json::from_value(v).ok()?))).collect()
}

/// A plant's family: its size and what a plant schedule lists of it, and `types` of sizes, each its height and its spread.
fn plant(language: Language, types: &[(&str, f64, f64)], trunk: Option<f64>, foliage: &str, forms: Vec<Value>) -> Value {
    let w = |s: &str| language.word(s).to_string();
    let (height, spread) = (w("Height"), w(msg!("Crown Spread")));
    let first = types.first().map_or((3000.0, 2000.0), |t| (t.1, t.2));
    let mut parameters = vec![length(&height, first.0), length(&spread, first.1)];
    parameters.extend(trunk.map(|d| length(&w(msg!("Trunk Diameter")), d)));
    parameters.extend([
        words(&w(msg!("Botanical Name")), ""),
        words(&w(msg!("Common Name")), ""),
        made_of(&w(msg!("Foliage Material")), &w(foliage)),
    ]);
    let types: serde_json::Map<String, Value> =
        types.iter().map(|(n, h, s)| ((*n).to_string(), json!({height.as_str(): h, spread.as_str(): s}))).collect();
    // In plan, its spread and where its stem stands.
    let radius = format!("{spread} / 2");
    let symbols = json!([
        {"arc": {"centre": [0, 0], "radius": radius, "from": 0, "to": 360}},
        {"line": [[format!("-({spread}) / 12"), 0], [format!("{spread} / 12"), 0]]},
        {"line": [[0, format!("-({spread}) / 12")], [0, format!("{spread} / 12")]]}
    ]);
    json!({"category": "planting", "parameters": parameters, "types": types, "forms": forms, "symbols": symbols})
}

fn landscape(language: Language) -> Vec<(String, Value)> {
    let w = |s: &str| language.word(s).to_string();
    let (h, s, d) = (w("Height"), w("Crown Spread"), w("Trunk Diameter"));
    let (width, depth, wood, metal, concrete) = (w("Width"), w("Depth"), w("Wood"), w("Painted Steel"), w("Concrete"));
    let (green, bark) = (w("Foliage Material"), w("Bark"));
    // A crown's outline: how far out and how far up, as shares of the spread's half and of the height.
    let crown = |shape: &[(f64, f64)]| -> Vec<[String; 2]> {
        shape.iter().map(|(r, z)| [if *r == 0.0 { "0".into() } else { format!("{s} * {}", r / 2.0) }, format!("{h} * {z}")]).collect()
    };
    let round = crown(&[(0.0, 0.32), (0.62, 0.36), (0.94, 0.5), (1.0, 0.66), (0.82, 0.84), (0.45, 0.96), (0.0, 1.0)]);
    let cone = crown(&[(0.0, 0.12), (1.0, 0.14), (0.62, 0.42), (0.7, 0.44), (0.36, 0.7), (0.42, 0.72), (0.0, 1.0)]);
    let fan = crown(&[(0.0, 0.88), (0.6, 0.86), (1.0, 0.78), (0.9, 0.87), (0.5, 0.97), (0.0, 1.0)]);
    let low = crown(&[(0.0, 0.0), (0.7, 0.0), (0.96, 0.3), (1.0, 0.55), (0.75, 0.86), (0.35, 1.0), (0.0, 1.0)]);
    let radius = format!("{d} / 2");
    let trunk = |top: f64| post(["0", "0"], &radius, ["0", &format!("{h} * {top}")], &bark);
    let (hw, hd) = (format!("{width} / 2"), format!("{depth} / 2"));
    let (nw, nd) = (format!("-({width}) / 2"), format!("-({depth}) / 2"));
    let item = |parameters: Value, types: Value, forms: Value| json!({"category": "siteitem", "parameters": parameters, "types": types, "forms": forms});
    vec![
        (
            w(msg!("Broadleaf Tree")),
            plant(
                language,
                &[("4 m", 4000.0, 3000.0), ("6 m", 6000.0, 4500.0), ("9 m", 9000.0, 7000.0), ("12 m", 12000.0, 9000.0)],
                Some(200.0),
                "Foliage",
                vec![trunk(0.4), turned(&round, &green)],
            ),
        ),
        (
            w(msg!("Conifer")),
            plant(
                language,
                &[("4 m", 4000.0, 1800.0), ("7 m", 7000.0, 3000.0), ("10 m", 10000.0, 4000.0)],
                Some(180.0),
                "Dark Foliage",
                vec![trunk(0.2), turned(&cone, &green)],
            ),
        ),
        (
            w(msg!("Palm")),
            plant(
                language,
                &[("5 m", 5000.0, 3500.0), ("8 m", 8000.0, 4500.0)],
                Some(250.0),
                "Foliage",
                vec![trunk(0.9), turned(&fan, &green)],
            ),
        ),
        (
            w(msg!("Shrub")),
            plant(
                language,
                &[("600", 600.0, 600.0), ("900", 900.0, 900.0), ("1200", 1200.0, 1200.0), ("300 Groundcover", 300.0, 500.0)],
                None,
                "Foliage",
                vec![turned(&low, &green)],
            ),
        ),
        (
            w(msg!("Hedge")),
            json!({
                "category": "planting",
                "parameters": [length(&w("Length"), 1000.0), length(&depth, 500.0), length(&h, 1200.0), words(&w("Botanical Name"), ""),
                    words(&w("Common Name"), ""), made_of(&green, &w("Dark Foliage"))],
                "types": {"500 x 900": {h.as_str(): 900}, "500 x 1200": {h.as_str(): 1200}, "600 x 1800": {depth.as_str(): 600, h.as_str(): 1800}},
                "forms": [block([&format!("-({}) / 2", w("Length")), &format!("{} / 2", w("Length"))], [&nd, &hd], ["0", &h], &green)]
            }),
        ),
        (
            w(msg!("Bench")),
            item(
                json!([length(&width, 1800.0), length(&depth, 450.0)]),
                json!({"1500": {width.as_str(): 1500}, "1800": {width.as_str(): 1800}, "2400": {width.as_str(): 2400}}),
                json!([
                    block([&nw, &hw], [&nd, &hd], ["400", "450"], &wood),
                    block(
                        [&format!("{nw} + 150"), &format!("{nw} + 230")],
                        [&format!("{nd} + 30"), &format!("{hd} - 30")],
                        ["0", "400"],
                        &metal
                    ),
                    block(
                        [&format!("{hw} - 230"), &format!("{hw} - 150")],
                        [&format!("{nd} + 30"), &format!("{hd} - 30")],
                        ["0", "400"],
                        &metal
                    ),
                    block([&nw, &hw], [&format!("{hd} - 40"), &hd], ["520", "820"], &wood),
                    block([&format!("{nw} + 170"), &format!("{nw} + 210")], [&format!("{hd} - 40"), &hd], ["450", "520"], &metal),
                    block([&format!("{hw} - 210"), &format!("{hw} - 170")], [&format!("{hd} - 40"), &hd], ["450", "520"], &metal)
                ]),
            ),
        ),
        (
            w(msg!("Bollard")),
            item(
                json!([length(&h, 1000.0), length(&w("Diameter"), 150.0)]),
                json!({"900": {h.as_str(): 900}, "1000": {h.as_str(): 1000}}),
                json!([post(["0", "0"], &format!("{} / 2", w("Diameter")), ["0", &h], &metal)]),
            ),
        ),
        (
            w(msg!("Litter Bin")),
            item(
                json!([length(&h, 900.0), length(&w("Diameter"), 450.0)]),
                json!({"60 L": {}, "100 L": {h.as_str(): 1000, w("Diameter").as_str(): 550}}),
                json!([
                    post(["0", "0"], &format!("{} / 2", w("Diameter")), ["50", &format!("{h} - 150")], &metal),
                    post(["0", "0"], "40", ["0", &h], &metal),
                    post(["0", "0"], &format!("{} / 2 + 20", w("Diameter")), [&format!("{h} - 30"), &h], &metal)
                ]),
            ),
        ),
        (
            w(msg!("Planter")),
            item(
                json!([length(&width, 1200.0), length(&depth, 600.0), length(&h, 600.0)]),
                json!({"1200 x 600": {}, "1000 x 1000": {width.as_str(): 1000, depth.as_str(): 1000}, "2400 x 800": {width.as_str(): 2400, depth.as_str(): 800}}),
                json!([
                    block([&nw, &hw], [&nd, &format!("{nd} + 60")], ["0", &h], &concrete),
                    block([&nw, &hw], [&format!("{hd} - 60"), &hd], ["0", &h], &concrete),
                    block([&nw, &format!("{nw} + 60")], [&format!("{nd} + 60"), &format!("{hd} - 60")], ["0", &h], &concrete),
                    block([&format!("{hw} - 60"), &hw], [&format!("{nd} + 60"), &format!("{hd} - 60")], ["0", &h], &concrete),
                    block(
                        [&format!("{nw} + 60"), &format!("{hw} - 60")],
                        [&format!("{nd} + 60"), &format!("{hd} - 60")],
                        ["0", &format!("{h} - 60")],
                        &bark
                    )
                ]),
            ),
        ),
        (
            w(msg!("Cycle Stand")),
            item(
                json!([length(&width, 750.0), length(&h, 850.0)]),
                json!({"750": {}}),
                json!([
                    block([&nw, &format!("{nw} + 50")], ["-25", "25"], ["0", &h], &metal),
                    block([&format!("{hw} - 50"), &hw], ["-25", "25"], ["0", &h], &metal),
                    block([&format!("{nw} + 50"), &format!("{hw} - 50")], ["-25", "25"], [&format!("{h} - 50"), &h], &metal)
                ]),
            ),
        ),
        (
            w(msg!("Garden Light")),
            json!({
                "category": "lighting",
                "parameters": [length(&h, 4000.0)],
                "types": {"Path 800": {h.as_str(): 800}, "Column 4000": {h.as_str(): 4000}, "Column 6000": {h.as_str(): 6000}},
                "forms": [
                    post(["0", "0"], "100", ["0", "20"], &metal),
                    post(["0", "0"], "45", ["20", &format!("{h} - 150")], &metal),
                    post(["0", "0"], "160", [&format!("{h} - 150"), &h], &metal)
                ]
            }),
        ),
    ]
}

fn facade(language: Language) -> Vec<(String, Value)> {
    let w = |s: &str| language.word(s).to_string();
    let (width, depth, height, mat, metal) = (w("Width"), w("Depth"), w("Height"), w("Material"), w("Painted Steel"));
    let (hw, nw) = (format!("{width} / 2"), format!("-({width}) / 2"));
    // A fin with its back on the face it stands on, out toward -y.
    vec![(
        fin(language),
        json!({
            "category": "shading",
            "parameters": [length(&width, 50.0), length(&depth, 300.0), length(&height, 3000.0), made_of(&mat, &metal)],
            "types": {"50 x 300 x 3000": {}},
            "forms": [block([&nw, &hw], [&format!("-({depth})"), "0"], ["0", &height], &mat)]
        }),
    )]
}

/// What the fins' family is called.
pub fn fin(language: Language) -> String {
    language.word(msg!("Vertical Fin")).to_string()
}
