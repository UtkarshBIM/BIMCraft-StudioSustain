//! Copy/Monitor for levels, as Revit's: a level of this project that watches one of a linked model. It keeps which one, how far
//! over it it stands and what it was called; nothing of the link is copied but the level itself. [`review`] is the Coordination
//! Review: each such level beside where its link has it now, read from the loaded file. The command is `copy_monitor`.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::ids::{Guid, Id};
use crate::model::{Element, MAX_COORD, Model, TOL};

/// The level of a linked model that a level of this project watches.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Monitor {
    /// The link, an element of this project.
    pub link: Guid,
    /// The level, by its GUID in the linked file: no element of this project.
    pub level: Guid,
    /// How far over it this project's stands, mm.
    #[serde(default, skip_serializing_if = "crate::scope_box::is_zero")]
    pub offset: f64,
    /// What the link called it when it was last looked at.
    #[serde(default)]
    pub name: String,
}

/// A level of a linked model: its GUID there, its name, how high it stands in this project, and this project's level that
/// watches it.
#[derive(Clone, Debug, PartialEq)]
pub struct Theirs {
    pub guid: Guid,
    pub name: String,
    pub elevation: f64,
    pub watched_by: Option<Id>,
}

/// A level that watches one of a link: itself, the link's name, what the link's level was called and is called now, and how
/// high this one would stand by it (none: the link isn't loaded, or has it no more).
#[derive(Clone, Debug, PartialEq)]
pub struct Watched {
    pub id: Id,
    pub name: String,
    pub elevation: f64,
    pub link: Id,
    pub link_name: String,
    pub was: String,
    pub theirs: Option<String>,
    pub expected: Option<f64>,
    pub loaded: bool,
}

impl Watched {
    /// Whether the link has its level elsewhere now, under another name, or no more.
    pub fn changed(&self) -> bool {
        matches!(self.status(), "changed" | "gone")
    }

    pub fn status(&self) -> &'static str {
        match (self.loaded, self.expected, &self.theirs) {
            (false, ..) => "not loaded",
            (_, Some(at), Some(name)) if (at - self.elevation).abs() <= TOL && *name == self.was => "same",
            (_, Some(_), Some(_)) => "changed",
            _ => "gone",
        }
    }

    pub fn json(&self) -> Value {
        json!({
            "id": self.id, "name": self.name, "elevation": self.elevation, "link": self.link_name,
            "level": self.theirs, "status": self.status(), "expected": self.expected, "was": self.was,
        })
    }
}

/// The levels of link `link`, lowest first. An error where it is no link, or isn't loaded.
pub fn levels_of(m: &Model, link: Id) -> Result<Vec<Theirs>, String> {
    let Some(Element::Link(l)) = m.elements.get(link) else { return Err(format!("{link} is no linked model")) };
    let from = m.loaded.get(&l.path).filter(|_| !l.unloaded).ok_or_else(|| format!("link `{}` isn't loaded: reload it first", l.name))?;
    let up = crate::link::placement(m, l, from).2;
    let guid = m.guid(link);
    let here = m.levels();
    Ok(from
        .levels()
        .into_iter()
        .map(|(id, lv)| {
            let theirs = from.guid(id);
            let watches = |w: &Monitor| w.link == guid && w.level == theirs;
            Theirs {
                guid: theirs,
                name: lv.name.clone(),
                elevation: ((lv.elevation + up) * 100.0).round() / 100.0 + 0.0,
                watched_by: here.iter().find(|(_, h)| h.monitors.as_ref().is_some_and(watches)).map(|(id, _)| *id),
            }
        })
        .collect())
}

/// Every level that watches one of a link, lowest first.
pub fn review(m: &Model) -> Vec<Watched> {
    let mut read: std::collections::BTreeMap<Id, Option<Vec<Theirs>>> = Default::default();
    m.levels()
        .into_iter()
        .filter_map(|(id, l)| {
            let w = l.monitors.as_ref()?;
            let link = m.elements.id(w.link)?;
            let theirs = read.entry(link).or_insert_with(|| levels_of(m, link).ok());
            let found = theirs.as_ref().and_then(|t| t.iter().find(|t| t.guid == w.level));
            Some(Watched {
                id,
                name: l.name.clone(),
                elevation: l.elevation,
                link,
                link_name: if let Some(Element::Link(k)) = m.elements.get(link) { k.name.clone() } else { String::new() },
                was: w.name.clone(),
                theirs: found.map(|t| t.name.clone()),
                expected: found.map(|t| t.elevation + w.offset),
                loaded: theirs.is_some(),
            })
        })
        .collect()
}

/// Whether what level `l` watches is sound: a link of the project, a height and a name of a size.
pub(crate) fn check(m: &Model, l: &crate::model::Level) -> Result<(), String> {
    let Some(w) = &l.monitors else { return Ok(()) };
    if !m.elements.id(w.link).is_some_and(|id| matches!(m.elements.get(id), Some(Element::Link(_)))) {
        return Err(format!("level `{}` monitors a level of a link the project hasn't", l.name));
    }
    if !w.offset.is_finite() || w.offset.abs() > MAX_COORD {
        return Err(format!("level `{}` monitors one {} mm under it, past what a model holds", l.name, w.offset));
    }
    if w.name.len() > crate::model::MAX_TEXT {
        return Err(format!("level `{}`: the name of the level it monitors is too long", l.name));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Session;

    fn run(s: &mut Session, id: &str, p: Value) -> Value {
        s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
    }

    #[test]
    fn a_links_levels_are_copied_watched_and_brought_up_to_date() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("arch.bimc");
        let file = json!(path.to_string_lossy());
        let mut a = Session::new();
        run(&mut a, "level", json!({"name": "Roof", "elevation": 7000}));
        run(&mut a, "save", json!({"path": file}));

        // Level 1 and Level 2 stand where this project's own do: matched. Roof is copied.
        let mut s = Session::new();
        let link = run(&mut s, "link", json!({"path": file}))["id"].as_u64().unwrap();
        let v = run(&mut s, "copy_monitor", json!({"link": link}));
        assert_eq!((v["matched"].as_array().unwrap().len(), v["copied"].as_array().unwrap().len()), (2, 1), "{v}");
        let roof = v["copied"][0].as_u64().unwrap();
        assert!(v["levels"].as_array().unwrap().iter().all(|l| l["status"] == "same"), "{v}");
        // Again, nothing more.
        let v = run(&mut s, "copy_monitor", json!({"link": "arch"}));
        assert_eq!((v["matched"].as_array().unwrap().len(), v["copied"].as_array().unwrap().len()), (0, 0), "{v}");
        // It is kept in the file.
        let kept = Model::read(&s.model.to_json().unwrap()).unwrap().0;
        assert!(kept.levels().iter().all(|(_, l)| l.monitors.is_some()));

        // The architect raises and renames the roof: the reload says so, and update follows it.
        let theirs = a.model.levels().into_iter().find(|(_, l)| l.name == "Roof").unwrap().0;
        run(&mut a, "modify", json!({"id": theirs, "elevation": 7600, "name": "Terrace"}));
        run(&mut a, "save", json!({"path": file}));
        let v = run(&mut s, "reload", json!({}));
        assert_eq!(v["monitored_changes"].as_array().map(Vec::len), Some(1), "{v}");
        assert_eq!((&v["monitored_changes"][0]["expected"], &v["monitored_changes"][0]["level"]), (&json!(7600.0), &json!("Terrace")));
        let mut other = s.clone();
        run(&mut s, "copy_monitor", json!({"update": [roof]}));
        let at =
            |s: &Session| s.model.levels().into_iter().find(|(id, _)| *id == roof).map(|(_, l)| (l.name.clone(), l.elevation)).unwrap();
        assert_eq!(at(&s), ("Terrace".to_string(), 7600.0));
        assert!(!review(&s.model).iter().any(Watched::changed));
        // Or the difference is kept.
        run(&mut other, "copy_monitor", json!({"accept": [roof]}));
        assert_eq!(at(&other), ("Roof".to_string(), 7000.0));
        assert!(!review(&other.model).iter().any(Watched::changed));

        // Gone there; stopped here; and the link deleted lets the others go.
        run(&mut a, "delete", json!({"ids": [theirs]}));
        run(&mut a, "save", json!({"path": file}));
        run(&mut s, "reload", json!({}));
        assert_eq!(review(&s.model).iter().filter(|w| w.status() == "gone").count(), 1);
        assert!(s.execute("copy_monitor", &json!({"update": [roof]})).is_err());
        run(&mut s, "copy_monitor", json!({"stop": [roof]}));
        assert_eq!(review(&s.model).len(), 2);
        run(&mut s, "delete", json!({"ids": [link]}));
        assert!(review(&s.model).is_empty() && s.model.levels().iter().all(|(_, l)| l.monitors.is_none()));
    }

    #[test]
    fn a_level_is_matched_with_one_at_another_height_or_copied_with_an_offset_and_a_prefix() {
        let dir = tempfile::tempdir().unwrap();
        let file = json!(dir.path().join("arch.bimc").to_string_lossy());
        run(&mut Session::new(), "save", json!({"path": file}));
        let mut s = Session::new();
        let link = run(&mut s, "link", json!({"path": file}))["id"].as_u64().unwrap();
        let mine = s.model.levels()[0].0;
        let (one, two) = (s.model.levels()[0].1.name.clone(), s.model.levels()[1].1.name.clone());
        run(&mut s, "copy_monitor", json!({"link": link, "levels": [two], "to": mine}));
        assert_eq!(review(&s.model).iter().map(|w| (w.id, w.status())).collect::<Vec<_>>(), [(mine, "same")]);
        let v = run(&mut s, "copy_monitor", json!({"link": link, "levels": [one], "offset": -150, "prefix": "STR "}));
        let made = s.model.levels()[0].1;
        assert_eq!((made.name.as_str(), made.elevation), (format!("STR {one}").as_str(), -150.0), "{v}");
        assert!(s.execute("copy_monitor", &json!({"link": link, "levels": ["No such"]})).is_err());
        assert!(s.execute("copy_monitor", &json!({"link": mine})).is_err());
        assert!(s.execute("copy_monitor", &json!({"stop": [link]})).is_err());
    }
}
