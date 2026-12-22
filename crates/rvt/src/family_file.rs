//! A Revit family file (`.rfa`) read as a BIMCraft family: the solids its elements draw, as Revit's own graphics hold them, made
//! mesh forms, one for each of its elements and material they are drawn in; its category, types and their parameters' values
//! as its Atom entry (`PartAtom`) lists them, each value in BIMCraft's units (a length in mm, a yes/no true or false; a value of a
//! kind BIMCraft has none of, as the words Revit shows). Its reference planes, dimensions and formulas are not read, so a value
//! changed drives nothing: what comes in is the shape it was saved with, and the notes say so.
//!
//! A family file keeps an element's graphics (a tree whose root is of the schema's `GElement`) as a project does, but frames it
//! another way: the element's id is the root's first value, two bytes past the class, and the same id stands twelve bytes before
//! the class (a project's stands at ten past, and as a 64-bit value sixteen before: `graphics::roots`). Both are looked for, the
//! tree read from two bytes past the class either way. The trees of the families nested in it (`GInstance`) are found the same way,
//! by the symbols they place, and drawn in where they are placed; a symbol so placed is not drawn again at its own origin.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use bimcraft_core::family::{Category, Family, Form, Kind, MAX_BUILT, MAX_FORMS, MAX_PARAMETERS, MAX_TRIANGLES, MAX_TYPES, Parameter};
use serde_json::Value;

use crate::atom::{Atom, PartParam};

use crate::container::{Limits, Revit};
use crate::graphics::Layouts;
use crate::inventory::Wants;
use crate::shapes::{Drawing, Shape};

/// Elements' graphics one family file is read for: past this many, the rest are left out and a note says so.
const MAX_TREES: usize = 20_000;

/// A family file read: the name it comes in by (its title, else the one given), the family, and what was not read or how it was.
#[derive(Debug)]
pub struct FamilyRead {
    pub name: String,
    pub family: Family,
    pub notes: Vec<String>,
}

/// The type a family read from a file has: its shape is the one the file was saved with.
pub const TYPE: &str = "Default";

/// Reads the family file at `path`, named `name` where the file has no title, as a BIMCraft family; or why it holds nothing to
/// bring in.
pub fn read_family(path: &Path, name: &str) -> Result<FamilyRead, String> {
    let mut revit = Revit::open(path, Limits::default()).map_err(|e| e.to_string())?;
    read(&mut revit, name)
}

/// [`read_family`] of a file's bytes.
pub fn read_family_bytes(bytes: &[u8], name: &str) -> Result<FamilyRead, String> {
    let mut revit = Revit::from_bytes(bytes.to_vec(), Limits::default()).map_err(|e| e.to_string())?;
    read(&mut revit, name)
}

fn read(revit: &mut Revit, name: &str) -> Result<FamilyRead, String> {
    let e = |e: crate::Error| e.to_string();
    let survey = revit.survey(&|_| false).map_err(e)?;
    let atom = revit.document_atom().ok().flatten().unwrap_or_default();
    let title = atom.title.clone().filter(|t| !t.trim().is_empty());
    let name = crate::import::clip(title.as_deref().unwrap_or(name));
    let schema = revit.schema().map_err(e)?;
    let layouts = Layouts::of(&schema).ok_or("its schema has no graphics classes: the file holds no shape the reader can find")?;
    let every: BTreeSet<u32> = survey.ids.iter().copied().collect();
    // Each element's tree, by the newest partition that holds one: which partition, and where its root starts.
    let partitions: Vec<String> = {
        let mut p: Vec<(u32, String)> = revit
            .stream_names()
            .into_iter()
            .filter(|n| n.starts_with("Partitions/"))
            .map(|n| (n.rsplit('/').next().and_then(|k| k.parse().ok()).unwrap_or(0), n.to_string()))
            .collect();
        p.sort();
        p.into_iter().map(|(_, n)| n).collect()
    };
    let mut bufs: Vec<Vec<u8>> = Vec::new();
    let mut trees: BTreeMap<u32, (usize, usize)> = BTreeMap::new();
    for name in &partitions {
        let buf = revit.inflate_all(name).map_err(e)?.bytes;
        let k = bufs.len();
        for (id, at) in roots(&buf, &layouts, &every) {
            trees.insert(id, (k, at));
        }
        bufs.push(buf);
    }
    let mut notes = Vec::new();
    if trees.len() > MAX_TREES {
        notes.push(format!("{} elements' graphics left out: a family is read for up to {MAX_TREES}", trees.len() - MAX_TREES));
    }
    let tree_of = |id: u32| -> Option<(&[u8], usize)> {
        let (k, at) = trees.get(&id)?;
        Some((bufs.get(*k)?.as_slice(), *at))
    };
    // What each element draws; then the symbols those place, a round for each depth of nesting.
    let mut drawn: BTreeMap<u32, Drawing> = BTreeMap::new();
    let mut unread: BTreeMap<String, usize> = BTreeMap::new();
    for &id in trees.keys().take(MAX_TREES) {
        let Some((buf, at)) = tree_of(id) else { continue };
        match crate::graphics::read(buf, at, &layouts).and_then(|t| crate::shapes::drawing(&t, &layouts)) {
            Ok(d) => {
                drawn.insert(id, d);
            }
            // Its lines, reference planes and the like: nothing solid, and nothing missed.
            Err(why) if why.starts_with(crate::shapes::NO_SOLID) => {}
            Err(why) => *unread.entry(crate::generic::short(&why).to_string()).or_default() += 1,
        }
    }
    let mut shapes: BTreeMap<u32, std::result::Result<Shape, String>> = BTreeMap::new();
    let mut symbols: BTreeSet<u32> = drawn.values().flat_map(|d| d.placed.iter().map(|(s, _)| *s)).collect();
    for _ in 0..=crate::shapes::MAX_NESTING {
        for symbol in std::mem::take(&mut symbols) {
            let shape = match tree_of(symbol) {
                Some((buf, at)) => crate::graphics::read(buf, at, &layouts).and_then(|t| crate::shapes::shape(&t, &layouts)),
                None => Err("the file holds no graphics of the family it nests".to_string()),
            };
            shapes.insert(symbol, shape);
        }
        symbols = shapes
            .values()
            .filter_map(|s| s.as_ref().ok())
            .flat_map(|s| s.placed.iter().map(|(n, _)| *n))
            .filter(|n| !shapes.contains_key(n))
            .collect();
        if symbols.is_empty() {
            break;
        }
    }
    crate::shapes::nest(&mut shapes);
    // The triangles, each with its material, of the elements not placed by another as its nested family.
    let mut tris: Vec<[[f64; 3]; 3]> = Vec::new();
    let mut materials: Vec<Option<u32>> = Vec::new();
    // Which of its elements drew each triangle.
    let mut owners: Vec<u32> = Vec::new();
    let mut elements = 0;
    for (id, d) in &drawn {
        if shapes.contains_key(id) {
            continue;
        }
        let before = tris.len();
        if let Some(b) = &d.body {
            tris.extend(b.triangles.iter().copied());
            materials.extend(b.materials.iter().copied());
            materials.resize(tris.len(), None);
        }
        let mut marks = Vec::new();
        for (symbol, t) in &d.placed {
            match shapes.get(symbol) {
                Some(Ok(shape)) => {
                    if let Err(why) = crate::shapes::place(shape, t, &mut tris, &mut marks, &mut materials) {
                        *unread.entry(crate::generic::short(&why).to_string()).or_default() += 1;
                    }
                }
                Some(Err(why)) if why.starts_with(crate::shapes::NO_SOLID) => {}
                Some(Err(why)) => *unread.entry(format!("a family it nests is not read: {}", crate::generic::short(why))).or_default() += 1,
                None => {}
            }
            materials.resize(tris.len(), None);
        }
        owners.resize(tris.len(), *id);
        if tris.len() > before {
            elements += 1;
        }
    }
    for (why, n) in unread {
        let what = if n == 1 { "element" } else { "elements" };
        notes.push(format!("{n} {what} left out, {why}"));
    }
    if tris.is_empty() {
        let why = if notes.is_empty() { String::new() } else { format!(" ({})", notes.join("; ")) };
        return Err(format!("it draws no solid the reader can find: a profile or an annotation family has none{why}"));
    }
    // The materials' names, where the file gives each its own.
    let mut wants = Wants::default();
    wants.materials.extend(survey.types.iter().filter(|t| t.category == crate::import::OST_MATERIALS).map(|t| t.id));
    let names = revit.gather(survey.release, &survey.tags, &survey.ids, &wants).map(|g| g.materials).unwrap_or_default();
    let mut family = forms(&tris, &materials, &owners, &names, &mut notes);
    let built: usize = family.forms.iter().map(|f| f.mesh.len()).sum();
    let shape = family.clone();
    typed(&mut family, &atom, &mut notes);
    if let Some(c) = category_of(&atom) {
        family.category = c;
    }
    // What a family may not be (a category's rules, a parameter's), it comes in without: first as a generic model, then
    // with its shape alone.
    if let Err(why) = family.check(&|_| true) {
        let mut generic = Family { category: Category::Generic, ..family.clone() };
        if generic.check(&|_| true).is_ok() {
            notes.push(format!("it comes in as a generic model: as a {:?} {why}", family.category));
            family = generic;
        } else {
            generic = shape;
            notes.push(format!("its types and parameters are left out: {why}"));
            family = generic;
        }
    }
    notes.insert(
        0,
        format!(
            "{elements} of its elements came in as their shape ({built} triangles, {} forms), with {} types and {} parameters; \
             its reference planes, dimensions and formulas are not read, so a value changed drives nothing",
            family.forms.len(),
            family.types.len(),
            family.parameters.len()
        ),
    );
    Ok(FamilyRead { name, family, notes })
}

/// The family's types and parameters from its Atom entry: the parameters its types and features set that are its own (custom and
/// shared; Revit's system parameters are Revit's), each of the kind Revit says where every value of it reads as one, else words,
/// and a type for each `<A:part>`, with its values. How many types and parameters it has now.
fn typed(family: &mut Family, atom: &Atom, notes: &mut Vec<String>) -> (usize, usize) {
    let own = |p: &&PartParam| matches!(p.origin.as_str(), "custom" | "shared") && !p.name.trim().is_empty();
    let every = || atom.types.iter().flat_map(|t| t.params.iter()).chain(atom.features.iter()).filter(own);
    let mut order: Vec<&PartParam> = Vec::new();
    for p in every() {
        if !order.iter().any(|q| q.name == p.name) {
            order.push(p);
        }
    }
    if order.len() > MAX_PARAMETERS {
        notes.push(format!("{} of its parameters left out: a family holds {MAX_PARAMETERS}", order.len() - MAX_PARAMETERS));
        order.truncate(MAX_PARAMETERS);
    }
    // Each one's kind and the name BIMCraft gives it, by its name in the file.
    let mut kinds: BTreeMap<String, (Kind, String)> = BTreeMap::new();
    let mut words = 0;
    for p in &order {
        let Some(name) = parameter_name(&p.name).filter(|n| !kinds.values().any(|(_, k)| k == n)) else { continue };
        let said = kind_of(&p.kind);
        let kind = if every().filter(|q| q.name == p.name).all(|q| value(said, q).is_some()) { said } else { Kind::Text };
        if kind == Kind::Text && said != Kind::Text {
            words += 1;
        }
        kinds.insert(p.name.clone(), (kind, name.clone()));
        family.parameters.push(Parameter { name, kind, value: value(kind, p).unwrap_or(Value::Null), ..Parameter::default() });
    }
    if words > 0 {
        notes.push(format!("{words} parameters of kinds BIMCraft has none of (a voltage, a flow…) come in as the words Revit shows"));
    }
    if !atom.types.is_empty() {
        family.types.clear();
        if atom.types.len() > MAX_TYPES {
            notes.push(format!("{} of its types left out: a family holds {MAX_TYPES}", atom.types.len() - MAX_TYPES));
        }
        for t in atom.types.iter().take(MAX_TYPES) {
            let name = if t.name.trim().is_empty() { TYPE.to_string() } else { crate::import::clip(&t.name) };
            let values = t
                .params
                .iter()
                .filter_map(|q| {
                    let (kind, name) = kinds.get(&q.name)?;
                    Some((name.clone(), value(*kind, q)?))
                })
                .collect();
            family.types.insert(name, values);
        }
    }
    (family.types.len(), family.parameters.len())
}

/// The name a Revit parameter takes in BIMCraft, where a name starts with a letter (or `_`) and holds letters, digits, `_` and
/// spaces: brackets dropped (`Weight Net (Kg)`: `Weight Net Kg`), any other mark made `_` (`Uniclass 2.0`: `Uniclass 2_0`), and
/// `_` before one that starts with a digit (`42 Circuit Height`: `_42 Circuit Height`). None where nothing is left.
fn parameter_name(revit: &str) -> Option<String> {
    let kept: String = revit
        .chars()
        .filter(|c| !matches!(c, '(' | ')' | '[' | ']' | '<' | '>' | '{' | '}'))
        .map(|c| if c.is_alphanumeric() || c == '_' || c == ' ' { c } else { '_' })
        .collect();
    let mut name = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.chars().next().is_some_and(|c| !(c.is_alphabetic() || c == '_')) {
        name.insert(0, '_');
    }
    let name: String = name.chars().take(200).collect::<String>().trim_end().to_string();
    bimcraft_core::family::nameable(&name).then_some(name)
}

/// BIMCraft's kind of a Revit parameter's `typeOfParameter`: words for a kind it has none of. A material's is words too, since
/// the project may have no material of that name.
fn kind_of(revit: &str) -> Kind {
    match revit {
        "Length" => Kind::Length,
        "Number" => Kind::Number,
        "Integer" => Kind::Integer,
        "Angle" => Kind::Angle,
        "Yes/No" => Kind::YesNo,
        _ => Kind::Text,
    }
}

/// A value as BIMCraft holds one of `kind`: a length in mm, an angle in degrees, a number, true or false, or the words; none
/// where it doesn't read as one.
fn value(kind: Kind, p: &PartParam) -> Option<Value> {
    let v = p.value.trim();
    let finite = |x: f64| (x.is_finite() && x.abs() <= 1e9).then_some(x);
    Some(match kind {
        Kind::Length => Value::from(finite(length(v, &p.units)?)?),
        Kind::Angle => Value::from(finite(v.trim_end_matches('°').trim().parse().ok()?)?),
        Kind::Number => Value::from(finite(v.parse().ok()?)?),
        Kind::Integer => Value::from(v.parse::<i64>().ok()?),
        Kind::YesNo => Value::Bool(match v {
            "Yes" => true,
            "No" => false,
            _ => return None,
        }),
        // Words on one line: a value of several lines has them joined.
        _ => Value::String(v.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("; ").chars().take(250).collect()),
    })
}

/// A length as Revit shows one, in mm: feet and inches (`1' - 2 3/8"`, `6"`), or a number and its unit (`150 mm`, `0.15 m`), a
/// bare number in `units` (mm where none is said).
pub fn length(text: &str, units: &str) -> Option<f64> {
    let t = text.trim();
    let (negative, t) = match t.strip_prefix('-') {
        Some(rest) => (true, rest.trim()),
        None => (false, t),
    };
    let mm = if t.contains('\'') || t.ends_with('"') {
        let (feet, inches) = match t.split_once('\'') {
            Some((f, rest)) => (f.trim().parse::<f64>().ok()?, rest.trim().trim_start_matches('-').trim()),
            None => (0.0, t),
        };
        let inches = inches.trim_end_matches('"').trim();
        let mut sum = 0.0;
        for part in inches.split_whitespace() {
            sum += match part.split_once('/') {
                Some((a, b)) => a.parse::<f64>().ok()? / b.parse::<f64>().ok().filter(|b| *b != 0.0)?,
                None => part.parse::<f64>().ok()?,
            };
        }
        (feet * 12.0 + sum) * 25.4
    } else {
        let split = t.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ',')).unwrap_or(t.len());
        let number: f64 = t[..split].replace(',', "").parse().ok()?;
        let unit = t[split..].trim();
        let unit = if unit.is_empty() { units.trim() } else { unit };
        number
            * match unit {
                "" | "mm" => 1.0,
                "cm" => 10.0,
                "m" => 1000.0,
                "in" | "\"" => 25.4,
                "ft" | "'" => 304.8,
                _ => return None,
            }
    };
    Some(if negative { -mm } else { mm })
}

/// BIMCraft's category of a family whose Atom entry files it under a Revit category it has (`Pipe Fittings`); none for the
/// others, which come in as generic models. Doors and windows too: a BIMCraft door's or window's family cuts its wall by its
/// own parameters, which a family read from a file doesn't have.
fn category_of(atom: &Atom) -> Option<Category> {
    atom.categories.iter().find_map(|c| {
        Some(match c.as_str() {
            "Furniture" | "Furniture Systems" => Category::Furniture,
            "Casework" => Category::Casework,
            "Plumbing Fixtures" => Category::Plumbing,
            "Pipe Fittings" => Category::PipeFitting,
            "Pipe Accessories" => Category::PipeAccessory,
            "Air Terminals" => Category::DuctTerminal,
            "Duct Fittings" => Category::DuctFitting,
            "Cable Tray Fittings" => Category::CableTrayFitting,
            "Mechanical Equipment" => Category::MechanicalEquipment,
            "Electrical Equipment" => Category::Equipment,
            "Electrical Fixtures" => Category::Outlet,
            "Lighting Fixtures" => Category::Lighting,
            "Lighting Devices" => Category::Switch,
            "Data Devices" => Category::DataOutlet,
            "Communication Devices" | "Telephone Devices" => Category::VoiceOutlet,
            "Generic Models" => Category::Generic,
            _ => return None,
        })
    })
}

/// The roots of the element trees in a partition: as a family frames them ([the module's notes](self)), and as a project does.
fn roots(bytes: &[u8], layouts: &Layouts, ids: &BTreeSet<u32>) -> Vec<(u32, usize)> {
    let tag = layouts.element.to_le_bytes();
    let u32_at = |at: usize| bytes.get(at..at.checked_add(4)?).and_then(|b| b.try_into().ok()).map(u32::from_le_bytes);
    let mut out = crate::graphics::roots(bytes, layouts, ids);
    let known: BTreeSet<usize> = out.iter().map(|(_, at)| *at).collect();
    for p in memchr::memmem::find_iter(bytes, &tag) {
        let (Some(before), Some(id)) = (p.checked_sub(12).and_then(u32_at), u32_at(p + 2)) else { continue };
        if before == id && ids.contains(&id) && !known.contains(&(p + 2)) {
            out.push((id, p + 2));
        }
    }
    out
}

/// The family of these triangles: a form for each of its elements (`owners`) and material, the material named as `names` names
/// the file's (one it has no name for: the family's own), each within a form's triangles and all within what a family may build;
/// a form for each material where its elements are more than a family holds forms.
fn forms(
    tris: &[[[f64; 3]; 3]],
    materials: &[Option<u32>],
    owners: &[u32],
    names: &BTreeMap<u32, String>,
    notes: &mut Vec<String>,
) -> Family {
    let material_of = |k: usize| materials.get(k).copied().flatten().and_then(|m| names.get(&m)).cloned().unwrap_or_default();
    let pieces: BTreeSet<(u32, String)> = (0..tris.len()).map(|k| (owners.get(k).copied().unwrap_or(0), material_of(k))).collect();
    let apart = pieces.len() <= MAX_FORMS;
    let mut by: BTreeMap<(u32, String), Vec<[[f64; 3]; 3]>> = BTreeMap::new();
    let micron = |v: f64| (v * 1000.0).round() / 1000.0 + 0.0;
    let (mut kept, mut dropped) = (0, 0);
    for (k, t) in tris.iter().enumerate() {
        if !t.iter().flatten().all(|v| v.is_finite() && v.abs() < 1e7) {
            dropped += 1;
            continue;
        }
        let name = material_of(k);
        let owner = if apart { owners.get(k).copied().unwrap_or(0) } else { 0 };
        let key = (owner, name);
        let key = if by.contains_key(&key) || by.len() < MAX_FORMS { key } else { (0, String::new()) };
        let list = by.entry(key).or_default();
        if list.len() >= MAX_TRIANGLES || kept >= MAX_BUILT {
            dropped += 1;
            continue;
        }
        list.push(t.map(|p| p.map(micron)));
        kept += 1;
    }
    if dropped > 0 {
        notes.push(format!("{dropped} triangles left out, past what a family holds ({MAX_TRIANGLES} a form, {MAX_BUILT} in all)"));
    }
    let forms = by.into_iter().map(|((_, material), mesh)| Form { mesh: Arc::new(mesh), material, ..Form::default() }).collect();
    let mut family = Family { category: Category::Generic, forms, ..Family::default() };
    family.types.insert(TYPE.to_string(), BTreeMap::new());
    family
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    /// The family files `BIMCRAFT_RFA` names (parted like a `PATH`): each reads, and checks as a family. Autodesk's files are never
    /// committed, and a user's own are read only where they say, so this skips without it.
    #[test]
    fn the_family_files_named_read_as_families_that_check() {
        let Some(paths) = std::env::var_os("BIMCRAFT_RFA") else { return };
        for p in std::env::split_paths(&paths) {
            match super::read_family(&p, "Family") {
                Ok(read) => {
                    let tris: usize = read.family.forms.iter().map(|f| f.mesh.len()).sum();
                    eprintln!("{}: {} forms, {tris} triangles; {:?}", p.display(), read.family.forms.len(), read.notes);
                    read.family.check(&|_| true).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
                    // Where `BIMCRAFT_RFA_PNG` names a folder, a picture of each, to look at.
                    if let Some(dir) = std::env::var_os("BIMCRAFT_RFA_PNG") {
                        let mut s = bimcraft_core::engine::Session::new();
                        s.model_mut().families.insert(read.name.clone(), read.family.clone());
                        let png = std::path::Path::new(&dir).join(format!("{}.png", read.name));
                        let r = s.execute("render", &serde_json::json!({"family": read.name, "mode": "3d", "path": png.to_string_lossy()}));
                        eprintln!("  picture: {:?}", r.map(|_| png));
                    }
                }
                Err(e) => eprintln!("{}: {e}", p.display()),
            }
        }
    }

    #[test]
    fn a_file_that_isnt_a_family_says_why_and_never_panics() {
        assert!(super::read_family_bytes(b"not a revit file", "X").is_err());
        assert!(super::read_family_bytes(&[], "X").is_err());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod value_tests {
    use super::length;

    #[test]
    fn lengths_read_in_feet_and_inches_and_in_metric_units() {
        let near = |a: Option<f64>, b: f64| a.is_some_and(|a| (a - b).abs() < 1e-6);
        assert!(near(length("0' - 1 11/16\"", ""), (1.0 + 11.0 / 16.0) * 25.4));
        assert!(near(length("1' - 0\"", ""), 304.8));
        assert!(near(length("6\"", ""), 152.4));
        assert!(near(length("-0' - 0 1/2\"", ""), -12.7));
        assert!(near(length("150 mm", ""), 150.0));
        assert!(near(length("0.15 m", ""), 150.0));
        assert!(near(length("15", "cm"), 150.0));
        assert!(near(length("1,200", ""), 1200.0));
        assert_eq!(length("Use Radius", ""), None);
        assert_eq!(length("1/0\"", ""), None);
    }

    #[test]
    fn revit_parameter_names_are_made_names_a_family_takes() {
        let n = |s: &str| super::parameter_name(s);
        assert_eq!(n("Weight Net (Kg)").as_deref(), Some("Weight Net Kg"));
        assert_eq!(n("Uniclass 2.0 Description").as_deref(), Some("Uniclass 2_0 Description"));
        assert_eq!(n("42 Circuit Height").as_deref(), Some("_42 Circuit Height"));
        assert_eq!(n("Wymiar G (ØG)").as_deref(), Some("Wymiar G ØG"));
        assert_eq!(n("()"), None);
    }
}
