//! Picking linked models, as Revit picks them: a click in a plan, a section or a 3D view takes the whole link, which Move, Copy,
//! Rotate, Pin and Delete then act on; Tab takes the one element of it under the pointer, whose Properties show and nothing
//! changes: it is its own project's. Select Links, in the Select panel's list, passes links over altogether.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use bimcraft_core::engine::Session;
use bimcraft_core::link::{Origins, is_linked};
use bimcraft_core::model::{Element, Guid, Id, Model};
use bimcraft_i18n::msg;
use egui::{RichText, Ui};

use crate::lang::{self, t, tf};
use crate::{BimApp, pal};

/// What each link builds, by the views' ids, for the origins it was read from.
type Members = (Arc<Origins>, BTreeMap<Id, Arc<HashSet<Id>>>);

/// What picking knows of links.
#[derive(Default)]
pub(crate) struct Linked {
    /// The linked element under the pointer Tab went to, by its id in the views, in a section or a 3D view.
    tab: Option<Id>,
    /// The linked element picked with Tab: its link, and its GUID in the linked file. Never in the selection, so no command that
    /// changes the selection reaches it.
    picked: Option<(Id, Guid)>,
    members: RefCell<Option<Members>>,
}

impl Linked {
    /// What `link` builds, by the views' ids.
    fn members(&self, s: &Session, link: Id) -> Arc<HashSet<Id>> {
        let m = &s.model;
        if !matches!(m.elements.get(link), Some(Element::Link(_))) || m.loaded.is_empty() {
            return Arc::default();
        }
        let origins = s.views.origins(m);
        let mut kept = self.members.borrow_mut();
        if !kept.as_ref().is_some_and(|(of, _)| Arc::ptr_eq(of, &origins)) {
            let mut each: BTreeMap<Id, HashSet<Id>> = BTreeMap::new();
            for (id, (link, _)) in origins.iter() {
                each.entry(*link).or_default().insert(*id);
            }
            *kept = Some((origins, each.into_iter().map(|(l, ids)| (l, Arc::new(ids))).collect()));
        }
        kept.as_ref().and_then(|(_, each)| each.get(&link).cloned()).unwrap_or_default()
    }

    /// `ids` with what the links among them build: what a view lights for them.
    pub(crate) fn with(&self, s: &Session, mut ids: Vec<Id>) -> Vec<Id> {
        if s.model.loaded.is_empty() {
            return ids;
        }
        let links: Vec<Arc<HashSet<Id>>> = ids.iter().map(|id| self.members(s, *id)).filter(|l| !l.is_empty()).collect();
        ids.extend(links.iter().flat_map(|l| l.iter().copied()));
        ids
    }

    /// What Modify takes of `raw`, the element a section or a 3D view shows under the pointer: a linked one's whole link, and after
    /// Tab the element itself, until the pointer leaves it; any other as it is. `pinned`: what is pinned too.
    pub(crate) fn hover(&mut self, m: &Model, origins: &Origins, raw: Option<Id>, tabbed: bool, pinned: bool) -> Option<Id> {
        let link = raw.filter(|id| is_linked(*id)).map(|id| origins.get(&id).map(|(link, _)| *link));
        if link.is_none() || self.tab.is_some_and(|t| Some(t) != raw) {
            self.tab = None;
        }
        match link {
            None => raw,
            // Select Links is off.
            Some(None) => None,
            Some(link) => {
                if tabbed {
                    self.tab = if self.tab.is_some() { None } else { raw };
                }
                self.tab.or(link).filter(|id| pinned || !m.is_pinned(*id))
            }
        }
    }
}

impl BimApp {
    /// Where the elements links build come from ([`Origins`]); empty with Select Links off or while a
    /// group takes picks, so none can be picked.
    pub(crate) fn link_origins(&self) -> Arc<Origins> {
        if !self.select_links || self.group_pick().is_some() || self.session.model.loaded.is_empty() {
            return Arc::default();
        }
        self.session.views.origins(&self.session.model)
    }

    /// What `link` builds, by the views' ids.
    pub(crate) fn link_members(&self, link: Id) -> Arc<HashSet<Id>> {
        self.linked.members(&self.session, link)
    }

    /// `ids` with what the links among them build: what a view lights for them.
    pub(crate) fn with_links(&self, ids: Vec<Id>) -> Vec<Id> {
        self.linked.with(&self.session, ids)
    }

    /// `under`, a plan's own elements under the pointer nearest first, with what links build there (`linked`, nearest first): the
    /// links, before the project's own where they are drawn nearer (`first`), then for Tab each linked element.
    pub(crate) fn links_under(m: &Model, origins: &Origins, mut under: Vec<Id>, linked: &[Id], first: bool, pinned: bool) -> Vec<Id> {
        let mut links: Vec<Id> = Vec::new();
        for (link, _) in linked.iter().filter_map(|id| origins.get(id)) {
            if !links.contains(link) && (pinned || !m.is_pinned(*link)) {
                links.push(*link);
            }
        }
        let own = std::mem::take(&mut under);
        let (a, b) = if first { (links, own) } else { (own, links) };
        a.into_iter().chain(b).chain(linked.iter().copied().filter(|id| origins.contains_key(id))).collect()
    }

    /// A pick that is one linked element, Tab's: it is held apart from the selection, which it empties. Whether it was one; any
    /// other pick lets go of the one held, and keeps no linked id.
    pub(crate) fn linked_pick_up(&mut self, found: &mut Vec<Id>, adding: bool) -> bool {
        let one = found.first().copied().filter(|id| is_linked(*id));
        found.retain(|id| !is_linked(*id));
        if adding && one.is_some() {
            self.status = crate::Status {
                text: t("a linked model's element is picked by itself: it can be read here, and changed in its own project").into(),
                error: false,
            };
            return found.is_empty();
        }
        self.linked.picked = None;
        let Some(origin) = one.filter(|_| found.is_empty()).and_then(|id| self.link_origins().get(&id).copied()) else { return false };
        self.linked.picked = Some(origin);
        self.selection.clear();
        self.raise_context();
        true
    }

    /// The linked element picked: its link, and its GUID in the linked file.
    pub(crate) fn linked_pick(&self) -> Option<(Id, Guid)> {
        self.linked.picked.filter(|_| self.selection.is_empty())
    }

    /// The linked element picked, by its id in the views; none once anything is selected, or its link is gone.
    pub(crate) fn picked_linked(&self) -> Option<Id> {
        let (link, guid) = self.linked.picked.filter(|_| self.selection.is_empty())?;
        let origins = self.link_origins();
        self.link_members(link).iter().copied().find(|id| origins.get(id).is_some_and(|(_, g)| *g == guid))
    }

    /// Whether a linked element is held; let go of, once something is selected in its place.
    pub(crate) fn linked_held(&mut self) -> bool {
        if !self.selection.is_empty() {
            self.linked.picked = None;
        }
        self.linked.picked.is_some()
    }

    pub(crate) fn linked_let_go(&mut self) {
        (self.linked.picked, self.linked.tab) = (None, None);
    }

    /// The Properties of the linked element picked: its link's name, what it is, and its parameters, greyed. Whether one is.
    pub(crate) fn linked_properties(&mut self, ui: &mut Ui) -> bool {
        let Some(id) = self.picked_linked() else { return false };
        let seen = self.session.seen();
        let (Some(e), Some((link, _))) = (seen.elements.get(id), self.linked.picked) else { return false };
        let name = match self.session.model.elements.get(link) {
            Some(Element::Link(l)) => l.name.clone(),
            _ => return false,
        };
        ui.label(format!("{} (1)", lang::category(e.category(), true)));
        if let Some(ty) = bimcraft_core::element_json(&seen, id)["type"].as_str() {
            ui.label(RichText::new(ty).strong());
        }
        ui.add_space(4.0);
        ui.add(
            egui::Label::new(
                RichText::new(tf(
                    "In linked model {}: it can be read here, and changed in its own project. Click it without Tab to select the whole link.",
                    &[&name],
                ))
                .color(pal().muted),
            )
            .wrap(),
        );
        ui.add_space(4.0);
        let category = e.category();
        ui.add_enabled_ui(false, |ui| self.linked_parameters(ui, &seen, id, category));
        true
    }
}

/// Select Links' words in the Select panel's list.
pub(crate) const SELECT_LINKS: &str = msg!("Select Links");
pub(crate) const SELECT_LINKS_TIP: &str =
    msg!("Off, a click or a window passes over linked models, so what is drawn over one can be picked without taking it");
