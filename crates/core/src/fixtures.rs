//! The fixtures and devices a new project starts with, BIMCraft's own drawings: what the discipline tabs place as components
//! (Plumbing's basins, sinks, showers, drains, fittings and valves, and the other tabs' as they come). Each stands with its
//! back on its x axis and its front toward -y, as the furniture does; a pipe fitting or a valve is centred on its pipe, so
//! placing it at a pipe's height lines them up.

use bimcraft_i18n::msg;

use serde_json::{Value, json};

use crate::language::Language;

/// The starter fixtures, as family definitions by name, in `language`.
pub fn library(language: Language) -> Vec<(String, Value)> {
    let mut out = plumbing(language);
    out.extend(pipework(language));
    out.extend(electrical(language));
    out.extend(lightning(language));
    out.extend(telecom(language));
    out.extend(hvac(language));
    out
}

/// A box from `[x0, y0, x1, y1]` up from `z0` to `z1`, each a number or a formula, of material `m`.
fn block([x0, y0, x1, y1]: [Value; 4], z0: Value, z1: Value, m: &str) -> Value {
    json!({"profile": [[x0, y0], [x1.clone(), y0], [x1, y1.clone()], [x0, y1]], "from": z0, "to": z1, "material": m})
}

/// What a form cuts out of the solids listed before it: the same shape, no material.
fn void(mut form: Value) -> Value {
    if let Some(o) = form.as_object_mut() {
        o.remove("material");
        o.insert("void".into(), json!(true));
    }
    form
}

/// A cylinder standing up from `z0` to `z1`, round (`x`, `y`).
fn post(x: Value, y: Value, r: Value, z0: Value, z1: Value, m: &str) -> Value {
    json!({"circle": {"centre": [x, y], "radius": r}, "from": z0, "to": z1, "material": m})
}

fn size(name: &str, value: f64) -> Value {
    json!({"name": name, "value": value})
}

fn material(name: &str, value: &str) -> Value {
    json!({"name": name, "kind": "material", "value": value})
}

fn f(e: impl Into<String>) -> Value {
    Value::String(e.into())
}

/// A load parameter, in volt-amperes: a number, which each type may set.
fn load(name: &str, value: f64) -> Value {
    json!({"name": name, "kind": "number", "value": value})
}

/// How far into the room, out from the wall's face, a wall device's room calculation point stands, mm.
pub const ROOM_POINT_OUT: f64 = 150.0;

/// A wall device's room calculation point, as Revit's wall-mounted families have one: [`ROOM_POINT_OUT`] in front of the
/// wall's face (its front is toward -y) at `z`, so a device on the face is in the room on its side.
fn room_point(z: Value) -> Value {
    json!([0, -ROOM_POINT_OUT, z])
}

/// A one-pole power connector of 127 V that draws the load `load_va` names (a parameter, or a number), as `classification`.
fn power(load_va: Value, power_factor: f64, classification: &str) -> Value {
    json!({
        "kind": "power", "system": "power-balanced", "poles": 1, "voltage": 127, "load_va": load_va, "power_factor": power_factor,
        "classification": classification
    })
}

/// A pipe connector of `domain` (`cold`, `hot`, `waste`…) and `flow`, at `at` in the family's axes, facing `direction` (the way
/// its pipe leaves it), of nominal diameter `dn` mm.
pub(crate) fn pipe(domain: &str, flow: &str, at: [Value; 3], direction: [f64; 3], dn: f64) -> Value {
    json!({"kind": "pipe", "domain": domain, "flow": flow, "at": at, "direction": direction, "size": dn})
}

/// Sanitary fixtures: a kitchen sink, a shower, a floor drain (the WC, the washbasin and the bathtub are in the furniture's
/// library).
fn plumbing(language: Language) -> Vec<(String, Value)> {
    let w = |s: &str| language.word(s).to_string();
    let (width, depth, height) = (w("Width"), w("Depth"), w("Height"));
    let (metal, porcelain, mat) = (w("Metal"), w("Porcelain"), w("Material"));
    let n = |x: f64| json!(x);
    let (half_w, minus_half_w) = (format!("{width} / 2"), format!("-{width} / 2"));
    let mut out = Vec::new();

    // A kitchen sink on four legs: its steel top, a bowl cut into it with a drainer beside, and a tap at the back.
    let bowl = |inset: f64| {
        block(
            [
                f(format!("-({width}) / 2 + {}", 60.0 + inset)),
                f(format!("-({depth}) + {}", 60.0 + inset)),
                f(format!("{width} / 2 - 300 - {inset}")),
                n(-60.0 - inset),
            ],
            f(format!("{height} - {}", 200.0 - inset)),
            f(height.clone()),
            &metal,
        )
    };
    let leg = |east: bool, north: bool| {
        let x = if east {
            [f(format!("{width} / 2 - 50")), f(format!("{width} / 2 - 10"))]
        } else {
            [f(format!("-({width}) / 2 + 10")), f(format!("-({width}) / 2 + 50"))]
        };
        let y = if north { [n(-50.0), n(-10.0)] } else { [f(format!("-({depth}) + 10")), f(format!("-({depth}) + 50"))] };
        let [x0, x1] = x;
        let [y0, y1] = y;
        block([x0, y0, x1, y1], n(0.0), f(format!("{height} - 40")), &metal)
    };
    // The bowl's middle, whatever the sink's width: its drainer is 300 and its walls 70 wide.
    let tap_x = -120.0;
    let mut forms = vec![
        block(
            [f(minus_half_w.clone()), f(format!("-{depth}")), f(half_w.clone()), n(0.0)],
            f(format!("{height} - 40")),
            f(height.clone()),
            &metal,
        ),
        // The bowl: its walls and floor, then the cut that opens it.
        block(
            [f(format!("-({width}) / 2 + 50")), f(format!("-({depth}) + 50")), f(format!("{width} / 2 - 290")), n(-50.0)],
            f(format!("{height} - 210")),
            f(format!("{height} - 40")),
            &metal,
        ),
    ];
    forms.push(void(bowl(10.0)));
    forms.extend([(true, true), (true, false), (false, true), (false, false)].map(|(e, nn)| leg(e, nn)));
    forms.push(post(n(tap_x), n(-40.0), n(15.0), f(height.clone()), f(format!("{height} + 250")), &metal));
    forms.push(block(
        [n(tap_x - 15.0), n(-220.0), n(tap_x + 15.0), n(-25.0)],
        f(format!("{height} + 220")),
        f(format!("{height} + 250")),
        &metal,
    ));
    out.push((
        w(msg!("Kitchen Sink")),
        json!({
            "category": "plumbing",
            "kind": "sink",
            "parameters": [size(&width, 1200.0), size(&depth, 550.0), size(&height, 900.0), material(&mat, &metal)],
            "types": {"1200 x 550": {}, "800 x 500": {&width: 800, &depth: 500}},
            "forms": forms,
            // Its waste under the bowl and its cold water beside it, both in the wall behind.
            "connectors": [
                pipe("waste", "out", [n(tap_x), n(0.0), f(format!("{height} - 400"))], [0.0, 1.0, 0.0], 50.0),
                pipe("cold", "in", [n(tap_x - 150.0), n(0.0), f(format!("{height} - 300"))], [0.0, 1.0, 0.0], 20.0)
            ]
        }),
    ));

    // A shower: its tray, and the head on an arm from a riser at the wall.
    let hollow = void(block(
        [f(format!("-({width}) / 2 + 60")), f(format!("-({depth}) + 60")), f(format!("{width} / 2 - 60")), n(-60.0)],
        n(25.0),
        n(50.0),
        "",
    ));
    out.push((
        w(msg!("Shower")),
        json!({
            "category": "plumbing",
            "kind": "shower",
            "parameters": [size(&width, 900.0), size(&depth, 900.0)],
            "types": {"900 x 900": {}, "800 x 800": {&width: 800, &depth: 800}},
            "forms": [
                block([f(minus_half_w), f(format!("-{depth}")), f(half_w), n(0.0)], n(0.0), n(50.0), &porcelain),
                hollow,
                post(n(0.0), n(-60.0), n(12.0), n(50.0), n(2100.0), &metal),
                block([n(-12.0), n(-300.0), n(12.0), n(-48.0)], n(2070.0), n(2100.0), &metal),
                post(n(0.0), n(-300.0), n(90.0), n(2040.0), n(2070.0), &metal)
            ],
            // Its waste in the middle of the tray, and the mixer's cold and hot water in the wall.
            "connectors": [
                pipe("waste", "out", [n(0.0), f(format!("-({depth}) / 2")), n(0.0)], [0.0, 0.0, -1.0], 40.0),
                pipe("cold", "in", [n(-100.0), n(0.0), n(1100.0)], [0.0, 1.0, 0.0], 20.0),
                pipe("hot", "in", [n(100.0), n(0.0), n(1100.0)], [0.0, 1.0, 0.0], 20.0)
            ]
        }),
    ));

    // A floor drain: its frame flush with the floor, a round opening, and the slats of its grate.
    let side = &width;
    let opening = void(post(n(0.0), n(0.0), f(format!("({side}) / 2 - 20")), n(-30.0), n(0.0), ""));
    let slat = |at: f64| {
        block([f(format!("-({side}) / 2 + 20")), n(at - 4.0), f(format!("{side} / 2 - 20")), n(at + 4.0)], n(-10.0), n(0.0), &metal)
    };
    out.push((
        w(msg!("Floor Drain")),
        json!({
            "category": "drain",
            "kind": "floor_drain",
            "parameters": [size(&width, 150.0)],
            "types": {"150 x 150": {}, "100 x 100": {&width: 100}},
            "forms": [
                block([f(format!("-({side}) / 2")), f(format!("-({side}) / 2")), f(format!("{side} / 2")), f(format!("{side} / 2"))], n(-50.0), n(0.0), &metal),
                opening,
                slat(-20.0), slat(0.0), slat(20.0)
            ],
            "connectors": [pipe("waste", "out", [n(0.0), n(0.0), n(-50.0)], [0.0, 0.0, -1.0], 40.0)]
        }),
    ));
    out
}

/// Pipe fittings and a valve, centred on the pipe they join (its centre line at their z = 0, along x, and a branch toward +y),
/// with a connector at each end, of their diameter and the domain of the pipe they join.
pub fn pipework(language: Language) -> Vec<(String, Value)> {
    let w = |s: &str| language.word(s).to_string();
    let (diameter, mat) = (w(msg!("Diameter")), w("Material"));
    let (pvc, metal) = (w(msg!("PVC")), w("Metal"));
    let r = format!("{diameter} / 2");
    // A hub's length past the pipe's axis: a pipe's diameter and a half, and 30 mm.
    let hub = format!("{diameter} * 1.5 + 30");
    // A pipe along x from `a` to `b`, and one along y; round, in the sketch planes that sweep along them.
    let along_x =
        |a: &str, b: &str, m: &str| json!({"plane": "yz", "circle": {"centre": [0, 0], "radius": r}, "from": a, "to": b, "material": m});
    let along_y =
        |a: &str, b: &str, m: &str| json!({"plane": "xz", "circle": {"centre": [0, 0], "radius": r}, "from": a, "to": b, "material": m});
    let sizes = |names: &[&str]| -> Value {
        names
            .iter()
            .map(|n| (n.to_string(), json!({&diameter: n.parse::<f64>().unwrap_or(50.0)})))
            .collect::<serde_json::Map<String, Value>>()
            .into()
    };
    let neg = |e: &str| format!("-({e})");
    // An end of it: where its pipe goes in, the way it leaves, its diameter, any domain.
    let end = |at: [Value; 3], direction: [f64; 3]| json!({"kind": "pipe", "at": at, "direction": direction, "size": diameter});
    let zero = || json!(0);
    vec![
        (
            w(msg!("Elbow 90")),
            json!({
                "category": "pipefitting",
                "kind": "bend",
                "parameters": [size(&diameter, 50.0), material(&mat, &pvc)],
                "types": sizes(&["25", "50", "110"]),
                "forms": [along_x(&neg(&hub), &r, &mat), along_y(&neg(&r), &hub, &mat)],
                "connectors": [end([f(neg(&hub)), zero(), zero()], [-1.0, 0.0, 0.0]), end([zero(), f(hub.clone()), zero()], [0.0, 1.0, 0.0])]
            }),
        ),
        (
            w(msg!("Tee")),
            json!({
                "category": "pipefitting",
                "kind": "tee",
                "parameters": [size(&diameter, 50.0), material(&mat, &pvc)],
                "types": sizes(&["25", "50", "110"]),
                "forms": [along_x(&neg(&hub), &hub, &mat), along_y("0", &hub, &mat)],
                "connectors": [
                    end([f(neg(&hub)), zero(), zero()], [-1.0, 0.0, 0.0]),
                    end([f(hub.clone()), zero(), zero()], [1.0, 0.0, 0.0]),
                    end([zero(), f(hub.clone()), zero()], [0.0, 1.0, 0.0])
                ]
            }),
        ),
        (
            w(msg!("Cross")),
            json!({
                "category": "pipefitting",
                "kind": "cross",
                "parameters": [size(&diameter, 50.0), material(&mat, &pvc)],
                "types": sizes(&["25", "50", "110"]),
                "forms": [along_x(&neg(&hub), &hub, &mat), along_y(&neg(&hub), &hub, &mat)],
                "connectors": [
                    end([f(neg(&hub)), zero(), zero()], [-1.0, 0.0, 0.0]),
                    end([f(hub.clone()), zero(), zero()], [1.0, 0.0, 0.0]),
                    end([zero(), f(neg(&hub)), zero()], [0.0, -1.0, 0.0]),
                    end([zero(), f(hub.clone()), zero()], [0.0, 1.0, 0.0])
                ]
            }),
        ),
        (w(msg!("Reducer")), {
            // From its diameter at -x to the second at +x, each half its length, a step where they meet.
            let (d2, length) = (w(msg!("Diameter 2")), w("Length"));
            let r2 = format!("{d2} / 2");
            let half_l = format!("{length} / 2");
            json!({
                "category": "pipefitting",
                "kind": "transition",
                "parameters": [size(&diameter, 110.0), size(&d2, 50.0), size(&length, 150.0), material(&mat, &pvc)],
                "types": {"110 - 50": {}, "50 - 25": {&diameter: 50, &d2: 25, &length: 100}, "110 - 75": {&d2: 75}},
                "forms": [
                    {"plane": "yz", "circle": {"centre": [0, 0], "radius": r}, "from": neg(&half_l), "to": "0", "material": mat},
                    {"plane": "yz", "circle": {"centre": [0, 0], "radius": r2}, "from": "0", "to": half_l, "material": mat}
                ],
                "connectors": [
                    end([f(neg(&half_l)), zero(), zero()], [-1.0, 0.0, 0.0]),
                    {"kind": "pipe", "at": [f(half_l.clone()), zero(), zero()], "direction": [1.0, 0.0, 0.0], "size": d2}
                ]
            })
        }),
        (
            w(msg!("Coupling")),
            json!({
                "category": "pipefitting",
                "kind": "coupling",
                "parameters": [size(&diameter, 50.0), material(&mat, &pvc)],
                "types": sizes(&["25", "50", "110"]),
                "forms": [{"plane": "yz", "circle": {"centre": [0, 0], "radius": format!("{diameter} / 2 + 4")}, "from": neg(&diameter), "to": diameter, "material": mat}],
                "connectors": [end([f(neg(&diameter)), zero(), zero()], [-1.0, 0.0, 0.0]), end([f(diameter.clone()), zero(), zero()], [1.0, 0.0, 0.0])]
            }),
        ),
        (
            w(msg!("Cap")),
            json!({
                "category": "pipefitting",
                "kind": "cap",
                "parameters": [size(&diameter, 50.0), material(&mat, &pvc)],
                "types": sizes(&["25", "50", "110"]),
                "forms": [{"plane": "yz", "circle": {"centre": [0, 0], "radius": format!("{diameter} / 2 + 4")}, "from": "0", "to": format!("{diameter} * 0.6 + 10"), "material": mat}],
                "connectors": [end([zero(), zero(), zero()], [-1.0, 0.0, 0.0])]
            }),
        ),
        (
            w(msg!("Gate Valve")),
            json!({
                "category": "pipeaccessory",
                "parameters": [size(&diameter, 50.0), material(&mat, &metal)],
                "types": sizes(&["25", "50"]),
                "forms": [
                    along_x(&neg(&hub), &hub, &mat),
                    post(json!(0), json!(0), f(format!("{diameter} * 0.7")), f(neg(&r)), f(format!("{diameter} * 0.7")), &mat),
                    post(json!(0), json!(0), f(format!("{diameter} * 0.25")), f(format!("{diameter} * 0.7")), f(format!("{diameter} * 1.6")), &mat),
                    post(json!(0), json!(0), f(format!("{diameter} * 0.8")), f(format!("{diameter} * 1.6")), f(format!("{diameter} * 1.7")), &mat)
                ],
                "connectors": [end([f(neg(&hub)), zero(), zero()], [-1.0, 0.0, 0.0]), end([f(hub.clone()), zero(), zero()], [1.0, 0.0, 0.0])]
            }),
        ),
    ]
}

/// Electrical equipment, luminaires and devices: a distribution board, a ceiling and a recessed luminaire, an outlet and a switch.
/// A wall device stands with its back on its x axis, its front toward -y, at the height its type says (`Mounting Height`: a board's
/// bottom, a device's centre); a luminaire hangs from the height it is given, the underside of the slab by default.
fn electrical(language: Language) -> Vec<(String, Value)> {
    let w = |s: &str| language.word(s).to_string();
    let (width, depth, height, mounting) = (w("Width"), w("Depth"), w("Height"), w(msg!("Mounting Height")));
    let (diameter, mat, metal, plaster, glass) = (w("Diameter"), w("Material"), w("Metal"), w(msg!("Plaster")), w("Glass"));
    let load_name = w(msg!("Load"));
    let n = |x: f64| json!(x);
    let (half_w, minus_half_w) = (format!("{width} / 2"), format!("-({width}) / 2"));
    // The mounting height, and `d` mm over it.
    let up = |d: f64| f(format!("{mounting} + ({d})"));
    let mut out = Vec::new();

    // A distribution board: a box on the wall, its door a little proud of it.
    out.push((
        w(msg!("Distribution Board")),
        json!({
            "category": "equipment",
            "parameters": [size(&width, 400.0), size(&height, 500.0), size(&depth, 120.0), size(&mounting, 1300.0), material(&mat, &metal)],
            "types": {"12 circuits": {}, "24 circuits": {&width: 500, &height: 700}, "36 circuits": {&width: 600, &height: 900}},
            "room_calculation_point": room_point(f(format!("{mounting} + {height} / 2"))),
            "forms": [
                block([f(minus_half_w.clone()), f(format!("-({depth})")), f(half_w.clone()), n(0.0)], f(mounting.clone()), f(format!("{mounting} + {height}")), &mat),
                block(
                    [f(format!("{minus_half_w} + 15")), f(format!("-({depth}) - 12")), f(format!("{half_w} - 15")), f(format!("-({depth})"))],
                    up(15.0),
                    f(format!("{mounting} + {height} - 15")),
                    &mat
                )
            ]
        }),
    ));

    // A ceiling luminaire, round: its body against the slab and its lens under it.
    let r = format!("{diameter} / 2");
    out.push((
        w(msg!("Ceiling Luminaire")),
        json!({
            "category": "lighting",
            "parameters": [size(&diameter, 300.0), size(&mounting, 3000.0), load(&load_name, 12.0)],
            "types": {"300": {}, "400": {&diameter: 400, &load_name: 18}},
            "connectors": [power(f(load_name.clone()), 0.95, "lighting")],
            "forms": [
                post(n(0.0), n(0.0), f(r.clone()), up(-40.0), f(mounting.clone()), &plaster),
                post(n(0.0), n(0.0), f(format!("{r} * 0.9")), up(-60.0), up(-40.0), &glass)
            ]
        }),
    ));

    // A recessed luminaire, square, flush with the ceiling's underside.
    out.push((
        w(msg!("Recessed Luminaire")),
        json!({
            "category": "lighting",
            "parameters": [size(&width, 600.0), size(&depth, 600.0), size(&mounting, 3000.0), load(&load_name, 36.0)],
            "types": {"600 x 600": {}, "1200 x 300": {&width: 1200, &depth: 300, &load_name: 40}},
            "connectors": [power(f(load_name.clone()), 0.95, "lighting")],
            "forms": [
                block([f(minus_half_w.clone()), f(format!("-({depth}) / 2")), f(half_w.clone()), f(format!("{depth} / 2"))], up(-30.0), f(mounting.clone()), &metal),
                block(
                    [f(format!("{minus_half_w} + 15")), f(format!("-({depth}) / 2 + 15")), f(format!("{half_w} - 15")), f(format!("{depth} / 2 - 15"))],
                    up(-35.0),
                    up(-30.0),
                    &glass
                )
            ]
        }),
    ));

    // An outlet and a switch: a 100 mm plate on the wall, centred on the height its type says, a socket cut into the one and a
    // rocker on the other.
    let plate = block([n(-50.0), n(-12.0), n(50.0), n(0.0)], up(-50.0), up(50.0), &plaster);
    let socket = void(json!({"plane": "xz", "circle": {"centre": [0, mounting.clone()], "radius": 25}, "from": -12, "to": -6}));
    out.push((
        w(msg!("Outlet")),
        json!({
            "category": "outlet",
            "parameters": [size(&mounting, 300.0), load(&load_name, 100.0)],
            "types": {"Low 300": {}, "Medium 1100": {&mounting: 1100}, "High 2100": {&mounting: 2100}},
            "connectors": [power(f(load_name.clone()), 0.8, "receptacle")],
            "room_calculation_point": room_point(f(mounting.clone())),
            "forms": [plate.clone(), socket.clone()]
        }),
    ));
    // A three-phase outlet, 220 V between phases: each phase may draw its own load, as its type says.
    let phases = [format!("{load_name} L1"), format!("{load_name} L2"), format!("{load_name} L3")];
    out.push((
        w(msg!("Three-Phase Outlet")),
        json!({
            "category": "outlet",
            "parameters": [size(&mounting, 1100.0), load(&phases[0], 2000.0), load(&phases[1], 2000.0), load(&phases[2], 2000.0)],
            "types": {"Balanced 1100": {}, "Unbalanced 1100": {&phases[0]: 3000, &phases[1]: 2000, &phases[2]: 1000}},
            "connectors": [{
                "kind": "power", "system": "power-unbalanced", "poles": 3, "voltage": 220, "power_factor": 0.8,
                "load_va": phases.iter().map(|p| f(p.clone())).collect::<Vec<_>>(), "classification": "receptacle"
            }],
            "room_calculation_point": room_point(f(mounting.clone())),
            "forms": [plate.clone(), socket]
        }),
    ));
    out.push((
        w(msg!("Switch")),
        json!({
            "category": "switch",
            "parameters": [size(&mounting, 1100.0)],
            "types": {"Medium 1100": {}, "Low 300": {&mounting: 300}},
            "connectors": [{"kind": "switch", "system": "switch", "classification": "switching"}],
            "room_calculation_point": room_point(f(mounting.clone())),
            "forms": [plate, block([n(-12.0), n(-18.0), n(12.0), n(-12.0)], up(-30.0), up(30.0), &plaster)]
        }),
    ));
    out
}

/// Lightning protection (NBR 5419): an air terminal, an earthing electrode and an inspection box. A terminal stands on its base; a
/// rod and an inspection box go down from the level they are placed on, which is where the ground is.
fn lightning(language: Language) -> Vec<(String, Value)> {
    let w = |s: &str| language.word(s).to_string();
    let (height, diameter, mat, metal, concrete) = (w("Height"), w("Diameter"), w("Material"), w("Metal"), w("Concrete"));
    let n = |x: f64| json!(x);
    // Types named by one size each, that parameter set to it.
    let sizes = |name: &str, items: &[(&str, f64)]| -> Value {
        items.iter().map(|(k, v)| (k.to_string(), json!({name: v}))).collect::<serde_json::Map<String, Value>>().into()
    };
    vec![
        // A Franklin air terminal: a rod on a round base, as tall as `Height`.
        (
            w(msg!("Air Terminal")),
            json!({
                "category": "airterminal",
                "parameters": [size(&height, 500.0), size(&diameter, 10.0), material(&mat, &metal)],
                "types": sizes(&height, &[("500", 500.0), ("1000", 1000.0), ("2000", 2000.0)]),
                "forms": [
                    post(n(0.0), n(0.0), n(60.0), n(0.0), n(15.0), &mat),
                    post(n(0.0), n(0.0), f(format!("{diameter} / 2")), n(15.0), f(height.clone()), &mat)
                ]
            }),
        ),
        // An earthing electrode: a rod driven into the ground, its head at the level.
        (
            w(msg!("Earthing Electrode")),
            json!({
                "category": "earthing",
                "parameters": [size(&height, 2400.0), size(&diameter, 16.0), material(&mat, &metal)],
                "types": sizes(&height, &[("2400", 2400.0), ("3000", 3000.0)]),
                "forms": [post(n(0.0), n(0.0), f(format!("{diameter} / 2")), f(format!("-({height})")), n(0.0), &mat)]
            }),
        ),
        // An inspection box: a round box in the ground, open at the top, its rim flush with the level.
        (
            w(msg!("Inspection Box")),
            json!({
                "category": "inspectionbox",
                "parameters": [size(&diameter, 300.0), size(&height, 300.0), material(&mat, &concrete)],
                "types": sizes(&diameter, &[("300", 300.0), ("250", 250.0)]),
                "forms": [
                    post(n(0.0), n(0.0), f(format!("{diameter} / 2")), f(format!("-({height})")), n(0.0), &mat),
                    void(post(n(0.0), n(0.0), f(format!("{diameter} / 2 - 20")), f(format!("-({height}) + 20")), n(0.0), ""))
                ]
            }),
        ),
    ]
}

/// The quarter ring an elbow of a rectangular duct makes in plan, as multiples of its width: its centreline turns from along x
/// (coming from -x) to along y (leaving toward +y) about the corner where the two ducts' axes meet, which is the family's origin,
/// on a radius of one width (the throat half a width, the heel a width and a half).
const ELBOW_RING: [(f64, f64); 14] = [
    (-1.0, -0.5),
    (-0.6118, -0.4489),
    (-0.25, -0.299),
    (0.0607, -0.0607),
    (0.299, 0.25),
    (0.4489, 0.6118),
    (0.5, 1.0),
    (-0.5, 1.0),
    (-0.517, 0.8706),
    (-0.567, 0.75),
    (-0.6464, 0.6464),
    (-0.75, 0.567),
    (-0.8706, 0.517),
    (-1.0, 0.5),
];

/// HVAC: air terminals (a square ceiling diffuser and a return grille) and a rectangular duct elbow. A terminal is flush with the
/// ceiling's underside at the height its type says (`Mounting Height`), its neck going up into the void; an elbow is centred on its
/// duct, so placing it at a duct's mid-height lines them up.
fn hvac(language: Language) -> Vec<(String, Value)> {
    let w = |s: &str| language.word(s).to_string();
    let (width, depth, mounting, neck) = (w("Width"), w("Depth"), w(msg!("Mounting Height")), w(msg!("Neck Size")));
    let (mat, metal) = (w("Material"), w("Metal"));
    let up = |d: f64| f(format!("{mounting} + ({d})"));
    // A size times `k`, the sign written ahead of it.
    let half = |e: &str, k: f64| if k < 0.0 { f(format!("-({e}) * {}", -k)) } else { f(format!("({e}) * {k}")) };
    let mut out = Vec::new();

    // A square ceiling diffuser: its face plate under the ceiling, a smaller core in it, and its square neck above.
    out.push((
        w(msg!("Square Ceiling Diffuser")),
        json!({
            "category": "ductterminal",
            "kind": "diffuser",
            "parameters": [size(&width, 600.0), size(&neck, 300.0), size(&mounting, 3000.0), material(&mat, &metal)],
            "types": {"600 x 600": {}, "450 x 450": {&width: 450, &neck: 250}, "300 x 300": {&width: 300, &neck: 150}},
            "forms": [
                block([half(&width, -0.5), half(&width, -0.5), half(&width, 0.5), half(&width, 0.5)], up(-15.0), f(mounting.clone()), &mat),
                block([half(&width, -0.35), half(&width, -0.35), half(&width, 0.35), half(&width, 0.35)], up(-35.0), up(-15.0), &mat),
                block([half(&neck, -0.5), half(&neck, -0.5), half(&neck, 0.5), half(&neck, 0.5)], f(mounting.clone()), up(200.0), &mat)
            ],
            // Its supply air down into its neck.
            "connectors": [
                {"kind": "duct", "name": w(msg!("Supply Air")), "flow": "in", "at": [json!(0), json!(0), up(200.0)], "direction": [0.0, 0.0, 1.0],
                 "size": f(neck.clone()), "height": f(neck.clone())}
            ]
        }),
    ));

    // A return or exhaust grille: a rectangular face under the ceiling and its neck above, as wide and deep as the face less its
    // border.
    out.push((
        w(msg!("Return Grille")),
        json!({
            "category": "ductterminal",
            "kind": "grille",
            "parameters": [size(&width, 600.0), size(&depth, 300.0), size(&mounting, 3000.0), material(&mat, &metal)],
            "types": {"600 x 300": {}, "900 x 300": {&width: 900}, "1200 x 300": {&width: 1200}},
            "forms": [
                block([half(&width, -0.5), half(&depth, -0.5), half(&width, 0.5), half(&depth, 0.5)], up(-20.0), f(mounting.clone()), &mat),
                block(
                    [f(format!("-({width}) / 2 + 30")), f(format!("-({depth}) / 2 + 30")), f(format!("({width}) / 2 - 30")), f(format!("({depth}) / 2 - 30"))],
                    f(mounting.clone()),
                    up(150.0),
                    &mat
                )
            ],
            "connectors": [
                {"kind": "duct", "name": w(msg!("Return Air")), "flow": "out", "at": [json!(0), json!(0), up(150.0)], "direction": [0.0, 0.0, 1.0],
                 "size": f(format!("({width}) - 60")), "height": f(format!("({depth}) - 60"))}
            ]
        }),
    ));

    out.extend(duct_fittings(language));
    out.extend(cable_tray_fittings(language));
    out.extend(conduit_fittings(language));
    out.extend(mechanical(language));
    out
}

/// Mechanical equipment: an air handling unit standing on the floor and a split unit on the wall. Each stands with its back on its
/// x axis and its front toward -y; the split unit's bottom is at the height its type says (`Mounting Height`).
fn mechanical(language: Language) -> Vec<(String, Value)> {
    let w = |s: &str| language.word(s).to_string();
    let (width, depth, height, mounting) = (w("Width"), w("Depth"), w("Height"), w(msg!("Mounting Height")));
    let (mat, metal, plaster) = (w("Material"), w("Metal"), w(msg!("Plaster")));
    let (half_w, minus_half_w) = (format!("{width} / 2"), format!("-({width}) / 2"));
    let mut out = Vec::new();

    // An air handling unit: its casing on a plinth, and the collar its supply duct leaves from on top.
    out.push((
        w(msg!("Air Handling Unit")),
        json!({
            "category": "mechanicalequipment",
            "kind": "airhandler",
            "parameters": [size(&width, 2000.0), size(&depth, 1000.0), size(&height, 1400.0), material(&mat, &metal)],
            "types": {"2000 x 1000": {}, "3000 x 1200": {&width: 3000, &depth: 1200, &height: 1600}, "4000 x 1500": {&width: 4000, &depth: 1500, &height: 1900}},
            "forms": [
                block([f(format!("{minus_half_w} + 50")), f(format!("-({depth}) + 50")), f(format!("{half_w} - 50")), json!(-50)], json!(0), json!(100), &mat),
                block([f(minus_half_w.clone()), f(format!("-({depth})")), f(half_w.clone()), json!(0)], json!(100), f(height.clone()), &mat),
                block(
                    [f(format!("-({width}) / 4")), f(format!("-({depth}) * 0.75")), f(format!("({width}) / 4")), f(format!("-({depth}) * 0.25"))],
                    f(height.clone()),
                    f(format!("{height} + 150")),
                    &mat
                )
            ],
            // Its supply air up out of the collar, its return air into its left end, and its chilled water in and out and its
            // condensate at its right end.
            "connectors": [
                {"kind": "duct", "name": w(msg!("Supply Air")), "flow": "out", "at": [json!(0), f(format!("-({depth}) / 2")), f(format!("{height} + 150"))],
                 "direction": [0.0, 0.0, 1.0], "size": f(format!("({width}) / 2")), "height": f(format!("({depth}) / 2"))},
                {"kind": "duct", "name": w(msg!("Return Air")), "flow": "in", "at": [f(minus_half_w.clone()), f(format!("-({depth}) / 2")), f(format!("({height}) / 2 + 50"))],
                 "direction": [-1.0, 0.0, 0.0], "size": f(format!("({depth}) * 0.6")), "height": f(format!("({height}) / 2"))},
                {"kind": "pipe", "name": w(msg!("Chilled Water Supply")), "domain": "cold", "flow": "in",
                 "at": [f(half_w.clone()), f(format!("-({depth}) * 0.3")), json!(400)], "direction": [1.0, 0.0, 0.0], "size": 50},
                {"kind": "pipe", "name": w(msg!("Chilled Water Return")), "domain": "cold", "flow": "out",
                 "at": [f(half_w.clone()), f(format!("-({depth}) * 0.7")), json!(400)], "direction": [1.0, 0.0, 0.0], "size": 50},
                {"kind": "pipe", "name": w(msg!("Condensate")), "domain": "waste", "flow": "out",
                 "at": [f(half_w.clone()), f(format!("-({depth}) / 2")), json!(180)], "direction": [1.0, 0.0, 0.0], "size": 32}
            ]
        }),
    ));

    // A wall-mounted split unit: its casing on the wall, its louvre along the bottom of its front.
    out.push((
        w(msg!("Wall Split Unit")),
        json!({
            "category": "mechanicalequipment",
            "kind": "splitsystem",
            "parameters": [size(&width, 800.0), size(&depth, 200.0), size(&height, 300.0), size(&mounting, 2200.0), material(&mat, &plaster)],
            "types": {"800 x 300": {}, "1000 x 320": {&width: 1000, &height: 320, &depth: 230}},
            "room_calculation_point": room_point(f(format!("{mounting} + {height} / 2"))),
            "forms": [
                block([f(minus_half_w.clone()), f(format!("-({depth})")), f(half_w.clone()), json!(0)], f(format!("{mounting} + 40")), f(format!("{mounting} + {height}")), &mat),
                block(
                    [f(format!("{minus_half_w} + 40")), f(format!("-({depth}) * 0.8")), f(format!("{half_w} - 40")), json!(0)],
                    f(mounting.clone()),
                    f(format!("{mounting} + 40")),
                    &mat
                )
            ],
            // Its condensate down out of its right end.
            "connectors": [
                {"kind": "pipe", "name": w(msg!("Condensate")), "domain": "waste", "flow": "out",
                 "at": [f(format!("{half_w} - 60")), f(format!("-({depth}) / 2")), f(mounting.clone())], "direction": [0.0, 0.0, -1.0], "size": 20}
            ]
        }),
    ));

    // A fan coil unit in the ceiling void: its casing hung at its height, its supply air out of its front and its return air
    // into its back, its chilled water and condensate at its right end.
    let (supply_w, supply_h) = (format!("({width}) * 0.7"), format!("({height}) * 0.6"));
    out.push((
        w(msg!("Fan Coil Unit")),
        json!({
            "category": "mechanicalequipment",
            "kind": "airconditioningunit",
            "parameters": [size(&width, 1000.0), size(&depth, 600.0), size(&height, 300.0), size(&mounting, 2800.0), material(&mat, &metal)],
            "types": {"1000 x 600": {}, "1400 x 700": {&width: 1400, &depth: 700, &height: 320}},
            "forms": [block([f(minus_half_w.clone()), f(format!("-({depth})")), f(half_w.clone()), json!(0)], f(mounting.clone()), f(format!("{mounting} + {height}")), &mat)],
            "connectors": [
                {"kind": "duct", "name": w(msg!("Supply Air")), "flow": "out", "at": [json!(0), f(format!("-({depth})")), f(format!("{mounting} + ({height}) / 2"))],
                 "direction": [0.0, -1.0, 0.0], "size": f(supply_w.clone()), "height": f(supply_h.clone())},
                {"kind": "duct", "name": w(msg!("Return Air")), "flow": "in", "at": [json!(0), json!(0), f(format!("{mounting} + ({height}) / 2"))],
                 "direction": [0.0, 1.0, 0.0], "size": f(supply_w), "height": f(supply_h)},
                {"kind": "pipe", "name": w(msg!("Chilled Water Supply")), "domain": "cold", "flow": "in",
                 "at": [f(half_w.clone()), f(format!("-({depth}) * 0.3")), f(format!("{mounting} + ({height}) * 0.6"))], "direction": [1.0, 0.0, 0.0], "size": 20},
                {"kind": "pipe", "name": w(msg!("Chilled Water Return")), "domain": "cold", "flow": "out",
                 "at": [f(half_w.clone()), f(format!("-({depth}) * 0.6")), f(format!("{mounting} + ({height}) * 0.6"))], "direction": [1.0, 0.0, 0.0], "size": 20},
                {"kind": "pipe", "name": w(msg!("Condensate")), "domain": "waste", "flow": "out",
                 "at": [f(half_w.clone()), f(format!("-({depth}) * 0.8")), f(mounting.clone())], "direction": [1.0, 0.0, 0.0], "size": 20}
            ]
        }),
    ));

    // An inline duct fan: a box on its duct's line, centred on it, its duct in at -x and out at +x.
    let (duct_w, duct_h) = (w(msg!("Duct Width")), w(msg!("Duct Height")));
    out.push((
        w(msg!("Inline Duct Fan")),
        json!({
            "category": "mechanicalequipment",
            "parameters": [size(&width, 700.0), size(&height, 500.0), size(&duct_w, 400.0), size(&duct_h, 300.0), size(&mounting, 2800.0), material(&mat, &metal)],
            "types": {"400 x 300": {}, "600 x 400": {&width: 900, &height: 600, &duct_w: 600, &duct_h: 400}},
            "forms": [block(
                [f(format!("-({width}) / 2")), f(format!("-({height}) / 2")), f(format!("({width}) / 2")), f(format!("({height}) / 2"))],
                f(format!("{mounting} - ({height}) / 2")),
                f(format!("{mounting} + ({height}) / 2")),
                &mat
            )],
            "connectors": [
                {"kind": "duct", "flow": "in", "at": [f(format!("-({width}) / 2")), json!(0), f(mounting.clone())], "direction": [-1.0, 0.0, 0.0], "size": duct_w, "height": duct_h},
                {"kind": "duct", "flow": "out", "at": [f(format!("({width}) / 2")), json!(0), f(mounting.clone())], "direction": [1.0, 0.0, 0.0], "size": duct_w, "height": duct_h}
            ]
        }),
    ));
    out
}

/// Data and voice (NBR 14565): outlets, a patch panel and a rack. A wall device stands as an electrical one does, its back on its
/// x axis, at the height its type says, here its bottom.
fn telecom(language: Language) -> Vec<(String, Value)> {
    let w = |s: &str| language.word(s).to_string();
    let (width, depth, height, mounting) = (w("Width"), w("Depth"), w("Height"), w("Mounting Height"));
    let (mat, metal, plaster) = (w("Material"), w("Metal"), w("Plaster"));
    let n = |x: f64| json!(x);
    // The mounting height, and `d` mm over it.
    let up = |d: f64| f(format!("{mounting} + ({d})"));
    let (half_w, minus_half_w) = (format!("{width} / 2"), format!("-({width}) / 2"));
    // A wall plate with a jack opening cut into it for each of `ports`.
    let plate = |ports: usize| {
        let mut forms = vec![block([n(-42.0), n(-12.0), n(42.0), n(0.0)], f(mounting.clone()), up(85.0), &plaster)];
        for k in 0..ports {
            let x = (k as f64 - (ports as f64 - 1.0) / 2.0) * 28.0;
            forms.push(void(block([n(x - 8.0), n(-12.0), n(x + 8.0), n(-5.0)], up(30.0), up(55.0), "")));
        }
        forms
    };
    vec![
        (
            w(msg!("Data Outlet")),
            json!({
                "category": "dataoutlet",
                "parameters": [size(&mounting, 300.0)],
                "types": {"Low 300": {}, "Medium 1100": {&mounting: 1100}},
                "room_calculation_point": room_point(up(42.5)),
                "forms": plate(2)
            }),
        ),
        (
            w(msg!("Voice Outlet")),
            json!({
                "category": "voiceoutlet",
                "parameters": [size(&mounting, 300.0)],
                "types": {"Low 300": {}, "Medium 1100": {&mounting: 1100}},
                "room_calculation_point": room_point(up(42.5)),
                "forms": plate(1)
            }),
        ),
        // A patch panel, 19 inches wide and one unit high, on the wall.
        (
            w(msg!("Patch Panel")),
            json!({
                "category": "patchpanel",
                "parameters": [size(&mounting, 1500.0), material(&mat, &metal)],
                "types": {"24 ports": {}, "48 ports": {}},
                "room_calculation_point": room_point(up(22.0)),
                "forms": [block([n(-241.5), n(-50.0), n(241.5), n(0.0)], f(mounting.clone()), up(44.0), &mat)]
            }),
        ),
        // A floor rack, 19 inches: its frame and its front door.
        (
            w("Rack"),
            json!({
                "category": "rack",
                "parameters": [size(&width, 600.0), size(&depth, 1000.0), size(&height, 2000.0), material(&mat, &metal)],
                "types": {"600 x 1000": {}, "800 x 1000": {&width: 800}, "600 x 800": {&depth: 800}},
                "forms": [
                    block([f(minus_half_w.clone()), f(format!("-({depth})")), f(half_w.clone()), n(0.0)], n(0.0), f(height.clone()), &mat),
                    block(
                        [f(format!("{minus_half_w} + 20")), f(format!("-({depth}) - 25")), f(format!("{half_w} - 20")), f(format!("-({depth})"))],
                        n(60.0),
                        f(format!("{height} - 40")),
                        &plaster
                    )
                ]
            }),
        ),
    ]
}

/// A duct's or a cable tray's connector at `at` facing `direction`, `size` wide and `height` high (none: round, `size` across).
fn sectioned(kind: &str, at: [Value; 3], direction: [f64; 3], size: &str, height: Option<&str>) -> Value {
    match height {
        Some(h) => json!({"kind": kind, "at": at, "direction": direction, "size": size, "height": h}),
        None => json!({"kind": kind, "at": at, "direction": direction, "size": size}),
    }
}

/// Duct fittings, each centred on its duct (so placed at a duct's middle elevation they line up) with a duct connector at each
/// end: rectangular elbows of 90 and 45 degrees, a tee, a cross, a transition and an end cap, and round ones: an elbow, a tee
/// and a reducer. A rectangular one's `Width` lies in plan and its `Depth` is its height.
fn duct_fittings(language: Language) -> Vec<(String, Value)> {
    let w = |s: &str| language.word(s).to_string();
    let (width, depth, diameter, length) = (w("Width"), w("Depth"), w("Diameter"), w("Length"));
    let (width2, depth2, diameter2) = (w(msg!("Width 2")), w(msg!("Depth 2")), w(msg!("Diameter 2")));
    let (mat, metal) = (w("Material"), w("Metal"));
    let k = |e: &str, x: f64| {
        if x == 0.0 {
            json!(0)
        } else if x < 0.0 {
            f(format!("-({e}) * {}", -x))
        } else {
            f(format!("({e}) * {x}"))
        }
    };
    let (zlo, zhi) = (f(format!("-({depth}) / 2")), f(format!("({depth}) / 2")));
    // A box in plan from (x0, y0) to (x1, y1), as multiples of the width, through the duct's depth.
    let bx = |x0: f64, y0: f64, x1: f64, y1: f64| {
        block([k(&width, x0), k(&width, y0), k(&width, x1), k(&width, y1)], zlo.clone(), zhi.clone(), &mat)
    };
    let poly = |pts: &[(f64, f64)]| {
        let profile: Vec<Value> = pts.iter().map(|(x, y)| json!([k(&width, *x), k(&width, *y)])).collect();
        json!({"profile": profile, "from": zlo.clone(), "to": zhi.clone(), "material": mat})
    };
    let rect = |x: f64, y: f64, d: [f64; 3]| sectioned("duct", [k(&width, x), k(&width, y), json!(0)], d, &width, Some(&depth));
    let rect_types = json!({"300 x 200": {}, "600 x 300": {&width: 600, &depth: 300}, "1000 x 400": {&width: 1000, &depth: 400}});
    let rect_params = vec![size(&width, 300.0), size(&depth, 200.0), material(&mat, &metal)];
    let s45 = std::f64::consts::FRAC_1_SQRT_2;
    let mut out = Vec::new();

    // A rectangular elbow, 90 degrees, turning in plan: the quarter ring from its duct's underside to its top.
    let ring: Vec<Value> = ELBOW_RING.iter().map(|(x, y)| json!([k(&width, *x), k(&width, *y)])).collect();
    out.push((
        w(msg!("Rectangular Elbow 90")),
        json!({
            "category": "ductfitting",
            "kind": "bend",
            "parameters": rect_params,
            "types": rect_types,
            "forms": [{"profile": ring, "from": zlo, "to": zhi, "material": mat}],
            "connectors": [rect(-1.0, 0.0, [-1.0, 0.0, 0.0]), rect(0.0, 1.0, [0.0, 1.0, 0.0])]
        }),
    ));
    // A rectangular elbow, 45 degrees: a straight piece in along x, one out at 45° toward +y, and the wedge at the heel.
    let (a, b) = (0.5 * s45, s45 + 0.5 * s45);
    out.push((
        w(msg!("Rectangular Elbow 45")),
        json!({
            "category": "ductfitting",
            "kind": "bend",
            "parameters": rect_params,
            "types": rect_types,
            "forms": [bx(-1.0, -0.5, 0.0, 0.5), poly(&[(a, -a), (b, a), (a, b), (-a, a)]), poly(&[(0.0, -0.5), (a, -a), (0.0, 0.0)])],
            "connectors": [rect(-1.0, 0.0, [-1.0, 0.0, 0.0]), rect(s45, s45, [1.0, 1.0, 0.0])]
        }),
    ));
    // A rectangular tee: its main along x and its branch toward +y, all of its size.
    out.push((
        w(msg!("Rectangular Tee")),
        json!({
            "category": "ductfitting",
            "kind": "tee",
            "parameters": rect_params,
            "types": rect_types,
            "forms": [bx(-1.0, -0.5, 1.0, 0.5), bx(-0.5, 0.0, 0.5, 1.0)],
            "connectors": [rect(-1.0, 0.0, [-1.0, 0.0, 0.0]), rect(1.0, 0.0, [1.0, 0.0, 0.0]), rect(0.0, 1.0, [0.0, 1.0, 0.0])]
        }),
    ));
    // A rectangular cross: two ducts of its size through each other.
    out.push((
        w(msg!("Rectangular Cross")),
        json!({
            "category": "ductfitting",
            "kind": "tee",
            "parameters": rect_params,
            "types": rect_types,
            "forms": [bx(-1.0, -0.5, 1.0, 0.5), bx(-0.5, -1.0, 0.5, 1.0)],
            "connectors": [
                rect(-1.0, 0.0, [-1.0, 0.0, 0.0]),
                rect(1.0, 0.0, [1.0, 0.0, 0.0]),
                rect(0.0, -1.0, [0.0, -1.0, 0.0]),
                rect(0.0, 1.0, [0.0, 1.0, 0.0])
            ]
        }),
    ));
    // A rectangular transition: from its width and depth at -x to the second ones at +x, its sides tapering in plan.
    let half_l = format!("{length} / 2");
    let deepest = format!("if({depth} > {depth2}, {depth}, {depth2}) / 2");
    out.push((
        w(msg!("Rectangular Transition")),
        json!({
            "category": "ductfitting",
            "kind": "transition",
            "parameters": [size(&width, 600.0), size(&depth, 300.0), size(&width2, 400.0), size(&depth2, 300.0), size(&length, 400.0), material(&mat, &metal)],
            "types": {"600 x 300 - 400 x 300": {}, "1000 x 400 - 600 x 300": {&width: 1000, &depth: 400, &width2: 600, &depth2: 300, &length: 600}},
            "forms": [{
                "profile": [
                    [f(format!("-({half_l})")), f(format!("-({width}) / 2"))],
                    [f(half_l.clone()), f(format!("-({width2}) / 2"))],
                    [f(half_l.clone()), f(format!("({width2}) / 2"))],
                    [f(format!("-({half_l})")), f(format!("({width}) / 2"))]
                ],
                "from": f(format!("-({deepest})")),
                "to": f(deepest),
                "material": mat
            }],
            "connectors": [
                sectioned("duct", [f(format!("-({half_l})")), json!(0), json!(0)], [-1.0, 0.0, 0.0], &width, Some(&depth)),
                sectioned("duct", [f(half_l.clone()), json!(0), json!(0)], [1.0, 0.0, 0.0], &width2, Some(&depth2))
            ]
        }),
    ));
    // A rectangular end cap: a plate closing its duct's end.
    out.push((
        w(msg!("Rectangular End Cap")),
        json!({
            "category": "ductfitting",
            "kind": "cap",
            "parameters": rect_params,
            "types": rect_types,
            "forms": [block([json!(0), k(&width, -0.5), json!(25), k(&width, 0.5)], zlo.clone(), zhi.clone(), &mat)],
            "connectors": [rect(0.0, 0.0, [-1.0, 0.0, 0.0])]
        }),
    ));

    // Round ones: legs of its diameter along x and along y, a diameter long each, meeting at its origin.
    let r = format!("{diameter} / 2");
    let neg = |e: &str| format!("-({e})");
    let along_x = |a: &str, b: &str| json!({"plane": "yz", "circle": {"centre": [0, 0], "radius": r}, "from": a, "to": b, "material": mat});
    let along_y = |a: &str, b: &str| json!({"plane": "xz", "circle": {"centre": [0, 0], "radius": r}, "from": a, "to": b, "material": mat});
    let round = |at: [Value; 3], d: [f64; 3]| sectioned("duct", at, d, &diameter, None);
    let round_types = json!({"200": {}, "300": {&diameter: 300}, "500": {&diameter: 500}});
    let round_params = vec![size(&diameter, 200.0), material(&mat, &metal)];
    out.push((
        w(msg!("Round Elbow 90")),
        json!({
            "category": "ductfitting",
            "kind": "bend",
            "parameters": round_params,
            "types": round_types,
            "forms": [along_x(&neg(&diameter), &r), along_y(&neg(&r), &diameter)],
            "connectors": [round([f(neg(&diameter)), json!(0), json!(0)], [-1.0, 0.0, 0.0]), round([json!(0), f(diameter.clone()), json!(0)], [0.0, 1.0, 0.0])]
        }),
    ));
    out.push((
        w(msg!("Round Tee")),
        json!({
            "category": "ductfitting",
            "kind": "tee",
            "parameters": round_params,
            "types": round_types,
            "forms": [along_x(&neg(&diameter), &diameter), along_y("0", &diameter)],
            "connectors": [
                round([f(neg(&diameter)), json!(0), json!(0)], [-1.0, 0.0, 0.0]),
                round([f(diameter.clone()), json!(0), json!(0)], [1.0, 0.0, 0.0]),
                round([json!(0), f(diameter.clone()), json!(0)], [0.0, 1.0, 0.0])
            ]
        }),
    ));
    let r2 = format!("{diameter2} / 2");
    out.push((
        w(msg!("Round Reducer")),
        json!({
            "category": "ductfitting",
            "kind": "transition",
            "parameters": [size(&diameter, 300.0), size(&diameter2, 200.0), size(&length, 300.0), material(&mat, &metal)],
            "types": {"300 - 200": {}, "500 - 300": {&diameter: 500, &diameter2: 300, &length: 400}},
            "forms": [
                {"plane": "yz", "circle": {"centre": [0, 0], "radius": r}, "from": neg(&half_l), "to": "0", "material": mat},
                {"plane": "yz", "circle": {"centre": [0, 0], "radius": r2}, "from": "0", "to": half_l, "material": mat}
            ],
            "connectors": [
                round([f(neg(&half_l)), json!(0), json!(0)], [-1.0, 0.0, 0.0]),
                sectioned("duct", [f(half_l.clone()), json!(0), json!(0)], [1.0, 0.0, 0.0], &diameter2, None)
            ]
        }),
    ));
    out
}

/// Conduit fittings, centred on their conduit, with a conduit connector at each end: an elbow, and a junction box open on four sides.
fn conduit_fittings(language: Language) -> Vec<(String, Value)> {
    let w = |s: &str| language.word(s).to_string();
    let (diameter, width, height, mat, metal) = (w("Diameter"), w("Width"), w("Height"), w("Material"), w("Metal"));
    let r = format!("{diameter} / 2");
    let leg = format!("{diameter} * 4");
    let neg = |e: &str| format!("-({e})");
    let round = |plane: &str, a: &str, b: &str| json!({"plane": plane, "circle": {"centre": [0, 0], "radius": r}, "from": a, "to": b, "material": mat});
    let end = |at: [Value; 3], d: [f64; 3]| sectioned("conduit", at, d, &diameter, None);
    let zero = || json!(0);
    let (half, back) = (format!("{width} / 2"), format!("-({width}) / 2"));
    vec![
        (
            w(msg!("Conduit Elbow 90")),
            json!({
                "category": "conduitfitting",
                "kind": "bend",
                "parameters": [size(&diameter, 25.0), material(&mat, &metal)],
                "types": {"20": {&diameter: 20}, "25": {}, "32": {&diameter: 32}, "50": {&diameter: 50}},
                "forms": [round("yz", &neg(&leg), &r), round("xz", &neg(&r), &leg)],
                "connectors": [end([f(neg(&leg)), zero(), zero()], [-1.0, 0.0, 0.0]), end([zero(), f(leg.clone()), zero()], [0.0, 1.0, 0.0])]
            }),
        ),
        (
            w(msg!("Conduit Junction Box")),
            json!({
                "category": "conduitfitting",
                "parameters": [size(&width, 100.0), size(&height, 50.0), size(&diameter, 25.0), material(&mat, &metal)],
                "types": {"100 x 100 x 50": {}, "150 x 150 x 75": {&width: 150, &height: 75}, "200 x 200 x 100": {&width: 200, &height: 100}},
                "forms": [block(
                    [f(back.clone()), f(back.clone()), f(half.clone()), f(half.clone())],
                    f(format!("-({height}) / 2")),
                    f(format!("({height}) / 2")),
                    &mat
                )],
                "connectors": [
                    end([f(back.clone()), zero(), zero()], [-1.0, 0.0, 0.0]),
                    end([f(half.clone()), zero(), zero()], [1.0, 0.0, 0.0]),
                    end([zero(), f(back.clone()), zero()], [0.0, -1.0, 0.0]),
                    end([zero(), f(half.clone()), zero()], [0.0, 1.0, 0.0])
                ]
            }),
        ),
    ]
}

/// Cable tray fittings, centred on their tray, with a cable tray connector at each end: a horizontal elbow, a tee and a cross.
/// `Width` lies in plan, `Height` is the tray's.
fn cable_tray_fittings(language: Language) -> Vec<(String, Value)> {
    let w = |s: &str| language.word(s).to_string();
    let (width, height, mat, metal) = (w("Width"), w("Height"), w("Material"), w("Metal"));
    let k = |e: &str, x: f64| {
        if x == 0.0 {
            json!(0)
        } else if x < 0.0 {
            f(format!("-({e}) * {}", -x))
        } else {
            f(format!("({e}) * {x}"))
        }
    };
    let (zlo, zhi) = (f(format!("-({height}) / 2")), f(format!("({height}) / 2")));
    let bx = |x0: f64, y0: f64, x1: f64, y1: f64| {
        block([k(&width, x0), k(&width, y0), k(&width, x1), k(&width, y1)], zlo.clone(), zhi.clone(), &mat)
    };
    let end = |x: f64, y: f64, d: [f64; 3]| sectioned("cabletray", [k(&width, x), k(&width, y), json!(0)], d, &width, Some(&height));
    let params = vec![size(&width, 300.0), size(&height, 100.0), material(&mat, &metal)];
    let types = json!({"300 x 100": {}, "450 x 100": {&width: 450}, "600 x 150": {&width: 600, &height: 150}});
    vec![
        (
            w(msg!("Cable Tray Horizontal Elbow 90")),
            json!({
                "category": "cabletrayfitting",
                "kind": "bend",
                "parameters": params,
                "types": types,
                "forms": [bx(-1.0, -0.5, 0.5, 0.5), bx(-0.5, 0.5, 0.5, 1.0)],
                "connectors": [end(-1.0, 0.0, [-1.0, 0.0, 0.0]), end(0.0, 1.0, [0.0, 1.0, 0.0])]
            }),
        ),
        (
            w(msg!("Cable Tray Tee")),
            json!({
                "category": "cabletrayfitting",
                "kind": "tee",
                "parameters": params,
                "types": types,
                "forms": [bx(-1.0, -0.5, 1.0, 0.5), bx(-0.5, 0.5, 0.5, 1.0)],
                "connectors": [end(-1.0, 0.0, [-1.0, 0.0, 0.0]), end(1.0, 0.0, [1.0, 0.0, 0.0]), end(0.0, 1.0, [0.0, 1.0, 0.0])]
            }),
        ),
        (
            w(msg!("Cable Tray Cross")),
            json!({
                "category": "cabletrayfitting",
                "kind": "cross",
                "parameters": params,
                "types": types,
                "forms": [bx(-1.0, -0.5, 1.0, 0.5), bx(-0.5, -1.0, 0.5, -0.5), bx(-0.5, 0.5, 0.5, 1.0)],
                "connectors": [
                    end(-1.0, 0.0, [-1.0, 0.0, 0.0]),
                    end(1.0, 0.0, [1.0, 0.0, 0.0]),
                    end(0.0, -1.0, [0.0, -1.0, 0.0]),
                    end(0.0, 1.0, [0.0, 1.0, 0.0])
                ]
            }),
        ),
    ]
}
