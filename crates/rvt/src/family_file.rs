//! A Revit family file (`.rfa`) read as a BIMCraft family: the solids its elements draw, as Revit's own graphics hold them, made
//! mesh forms, one for each material they are drawn in. Its parameters, reference planes, types and formulas are not read: what
//! comes in is the shape it was saved with, and the notes say so.
//!
//! A family file keeps an element's graphics (a tree whose root is of the schema's `GElement`) as a project does, but frames it
//! another way: the element's id is the root's first value, two bytes past the class, and the same id stands twelve bytes before
//! the class (a project's stands at ten past, and as a 64-bit value sixteen before: `graphics::roots`). Both are looked for, the
//! tree read from two bytes past the class either way. The trees of the families nested in it (`GInstance`) are found the same way,
//! by the symbols they place, and drawn in where they are placed; a symbol so placed is not drawn again at its own origin.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use bimcraft_core::family::{Category, Family, Form, MAX_BUILT, MAX_FORMS, MAX_TRIANGLES};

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
    let title = revit.document_atom().ok().flatten().and_then(|a| a.title).filter(|t| !t.trim().is_empty());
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
    let family = forms(&tris, &materials, &names, &mut notes);
    let built: usize = family.forms.iter().map(|f| f.mesh.len()).sum();
    notes.insert(
        0,
        format!(
            "{elements} of its elements came in as their shape ({built} triangles); its parameters, reference planes and types are not read"
        ),
    );
    Ok(FamilyRead { name, family, notes })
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

/// The family of these triangles: a form for each material, named as `names` names the file's (one it has no name for: the
/// family's own), each within a form's triangles and all within what a family may build.
fn forms(tris: &[[[f64; 3]; 3]], materials: &[Option<u32>], names: &BTreeMap<u32, String>, notes: &mut Vec<String>) -> Family {
    let mut by: BTreeMap<String, Vec<[[f64; 3]; 3]>> = BTreeMap::new();
    let micron = |v: f64| (v * 1000.0).round() / 1000.0 + 0.0;
    let (mut kept, mut dropped) = (0, 0);
    for (k, t) in tris.iter().enumerate() {
        if !t.iter().flatten().all(|v| v.is_finite() && v.abs() < 1e7) {
            dropped += 1;
            continue;
        }
        let name = materials.get(k).copied().flatten().and_then(|m| names.get(&m)).cloned().unwrap_or_default();
        let name = if by.contains_key(&name) || by.len() < MAX_FORMS { name } else { String::new() };
        let list = by.entry(name).or_default();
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
    let forms = by.into_iter().map(|(material, mesh)| Form { mesh: Arc::new(mesh), material, ..Form::default() }).collect();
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
