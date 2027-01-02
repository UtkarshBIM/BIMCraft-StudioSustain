//! Find (Ctrl+K in both profiles, and the Find button on BIMCraft's title bar): every command a shortcut can be given
//! (`shortcuts::registry`), every tool on the tabs and every choice a tool drops down (gathered from the tabs themselves when Find
//! opens, `ribbon::gather`, so a new button needs no line here), the File menu's, Settings' pages and every view the Project
//! Browser opens, found by the words typed. The names that start with them come first; Enter takes the first, a click the one
//! clicked; Escape or a click elsewhere closes it. On a family tab it lists what the family document does, its tabs' tools and
//! its own views, and runs them on the document (`family_find_actions`, `family_gather`): never the project's tools, which would
//! change the project out of sight.

use std::collections::{BTreeSet, HashMap, HashSet};

use egui::{Align2, Area, Context, Frame, Id as UiId, Key, Order, RichText, Sense, TextEdit, WidgetInfo, WidgetType, vec2};

use bimcraft_core::model::Id;

use crate::lang::{t, tf};
use crate::ribbon::Offered;
use crate::style::pal;
use crate::{BimApp, Sheet, Status, TABS, Tab};

/// The most rows Find lists, and how many show before it scrolls.
const MOST: usize = 300;
const SHOWN: f32 = 14.0;
/// How high a row is.
const ROW: f32 = 26.0;

/// The tab a tool is on: the project's or the family document's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum On {
    Project(Tab),
    Family(crate::editor::DocTab),
}

impl On {
    fn name(self) -> &'static str {
        match self {
            On::Project(tab) => TABS.iter().find(|(t, ..)| *t == tab).map_or("", |(_, label, _)| t(label)),
            On::Family(crate::editor::DocTab::Context) => t("Modify"),
            On::Family(tab) => t(tab.key()),
        }
    }
}

/// A tool gathered from a tab.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Tool {
    pub(crate) on: On,
    pub(crate) tool: Offered,
}

/// The File menu's items that are no command: the menu each is in and its name.
const FILE: [(&str, &str); 5] =
    [("New", "Family…"), ("Open", "Family…"), ("Save As", "Template…"), ("Export", "Export…"), ("Export", "Print Set…")];

/// What a row of Find does.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Found {
    /// A tool or command, by its stable action id.
    Action(crate::shortcuts::ActionId),
    /// A family document's own command, by its English name.
    FamilyAction(&'static str),
    View(Sheet),
    /// A 3D view: the default `{3D}` when none.
    View3D(Option<Id>),
    /// A view of the active family document: none, its {3D}.
    FamilyView(Option<bimcraft_core::family::views::Which>),
    /// A function a plugin registered, by its command id (`plugin:<plugin>:<function>`), run as its ribbon button runs it.
    Plugin(String),
    /// A tool on a tab, or a choice it drops down, run by its button.
    Tool(Tool),
    /// An item of the File menu, by its place in `FILE`.
    File(usize),
    Settings(crate::settings::Page),
}

impl Found {
    /// Whether it can be used now: a greyed button's tool is listed, after the others.
    fn usable(&self) -> bool {
        !matches!(self, Found::Tool(t) if !t.tool.enabled)
    }
}

/// How well `label` answers `query`, the best first: the same, starting with it, or only holding its words.
fn rank(label: &str, query: &str) -> u8 {
    let (label, query) = (label.to_lowercase(), query.trim().to_lowercase());
    match () {
        _ if label == query => 0,
        _ if label.starts_with(&query) => 1,
        _ if matches(&label, &query) => 2,
        _ => 3,
    }
}

/// The rows in the order Find shows them: what can be used first, then by `rank`, else as they came; `MOST` at most.
fn ordered(mut rows: Vec<(String, Option<String>, Found)>, query: &str) -> Vec<(String, Option<String>, Found)> {
    rows.sort_by_key(|(label, _, f)| (!f.usable(), rank(label, query)));
    rows.truncate(MOST);
    rows
}

/// Whether `label` has every word of `query` in it, whatever their case. Nothing typed matches nothing.
pub(crate) fn matches(label: &str, query: &str) -> bool {
    let label = label.to_lowercase();
    let mut words = query.split_whitespace().peekable();
    words.peek().is_some() && words.all(|w| label.contains(&w.to_lowercase()))
}

/// The Find button on BIMCraft's title bar: a search icon, its name, and Ctrl K.
pub(crate) fn button(ui: &mut egui::Ui) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(vec2(96.0, 24.0), Sense::click());
    let name = t("Find");
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name));
    let p = ui.painter();
    let (ink, ground) = crate::style::icon_inks();
    p.rect_filled(rect, 6.0, if r.hovered() { ground } else { pal().app_bar_hover.gamma_multiply(0.6) });
    if r.has_focus() {
        p.rect_stroke(rect, 6.0, crate::style::focus_ring(), egui::StrokeKind::Inside);
    }
    let icon = egui::Rect::from_center_size(rect.left_center() + vec2(14.0, 0.0), vec2(15.0, 15.0));
    crate::icons::paint(p, crate::icons::Icon::Search, icon, ink);
    let font = egui::FontId::proportional(12.5);
    let said = p.text(rect.left_center() + vec2(28.0, 0.0), Align2::LEFT_CENTER, name, font.clone(), ink);
    // Its shortcut where a language's word leaves it room.
    let hint = p.layout_no_wrap("Ctrl K".to_string(), font, pal().app_bar_muted);
    if said.right() + 4.0 + hint.size().x <= rect.right() - 6.0 {
        p.galley(egui::pos2(rect.right() - 6.0 - hint.size().x, rect.center().y - hint.size().y / 2.0), hint, pal().app_bar_muted);
    }
    r.on_hover_text(t("Find a tool, a view or a setting (Ctrl+K)"))
}

impl BimApp {
    /// Gathers the tools of every tab, as Find opens: the open project's, or the family document's on a family tab.
    fn gather_tools(&mut self, ctx: &Context) {
        self.find_tools = if self.active_family().is_some() {
            self.family_gather(ctx, None).into_iter().map(|(tab, tool)| Tool { on: On::Family(tab), tool }).collect()
        } else {
            let mut all = Vec::new();
            for (tab, ..) in TABS {
                let found = crate::ribbon::gather(ctx, None, |ui| self.tab_content(ui, tab));
                all.extend(found.into_iter().map(|tool| Tool { on: On::Project(tab), tool }));
            }
            all
        };
    }

    /// The commands `listed` (their names, bindings and what they run) and the tools gathered, each once. Tools of one name that
    /// do different things (Manage's Materials and Structure's) are each listed, with their tabs, in the command's stead.
    fn with_tools(&self, listed: Vec<(String, Option<String>, Found)>) -> Vec<(String, Option<String>, Found)> {
        let mut commands: Vec<(String, Option<String>, Found)> = Vec::new();
        let mut places: HashMap<String, usize> = HashMap::new();
        for row in listed {
            // A command two actions run (Phasing) is one row: the one with bindings.
            match places.get(&row.0.to_lowercase()).and_then(|i| commands.get_mut(*i)) {
                Some(had) if had.1.is_none() => *had = row,
                Some(_) => {}
                None => {
                    places.insert(row.0.to_lowercase(), commands.len());
                    commands.push(row);
                }
            }
        }
        let mut tips: HashMap<String, BTreeSet<&str>> = HashMap::new();
        for f in &self.find_tools {
            tips.entry(f.tool.label().to_lowercase()).or_default().insert(&f.tool.tip);
        }
        let several = |name: &str| tips.get(name).is_some_and(|t| t.len() > 1);
        let mut rows = Vec::new();
        let mut seen: HashSet<(String, String)> = HashSet::new();
        for f in &self.find_tools {
            let (label, name) = (f.tool.label(), f.tool.name.to_lowercase());
            let lower = label.to_lowercase();
            let command = places.get(&name).and_then(|i| commands.get(*i));
            // A tool, or a choice (Line Styles), that is a command already is that command.
            if command.is_some() && !several(&lower) {
                continue;
            }
            if !seen.insert((lower, f.tool.tip.clone())) {
                continue;
            }
            let on = f.on.name().to_string();
            let keys = match command.and_then(|c| c.1.as_deref()) {
                Some(keys) => format!("{keys} · {on}"),
                None => on,
            };
            rows.push((label, Some(keys), Found::Tool(f.clone())));
        }
        commands.retain(|(label, ..)| !several(&label.to_lowercase()));
        commands.extend(rows);
        commands
    }

    /// Does what the button of `found` does, on its tab; one greyed now opens its tab and says what it is for.
    fn press_tool(&mut self, ctx: &Context, found: Tool) {
        let Tool { on, tool } = found;
        if !tool.enabled {
            let text = tf("{} can't be used now: it needs something selected, or another view open. {}", &[&tool.label(), &tool.tip]);
            self.status = Status { text, error: true };
        }
        match on {
            On::Project(tab) => {
                // Modify's own tools are on the contextual tab too, which stays.
                if tab != Tab::Modify || self.tab != Tab::Context {
                    self.tab = tab;
                }
                if tool.enabled {
                    crate::ribbon::gather(ctx, Some(tool), |ui| self.tab_content(ui, tab));
                }
            }
            On::Family(tab) if tool.enabled => {
                self.family_gather(ctx, Some((tab, tool)));
            }
            On::Family(tab) => {
                if let Some(ed) = self.active_family_mut() {
                    ed.doc_tab = tab;
                }
            }
        }
    }

    /// The File menu's item `FILE[i]`, as the menu does it.
    fn file_item(&mut self, ctx: &Context, i: usize) {
        match i {
            0 => self.new_family_dialog = Some(bimcraft_core::family::Category::Generic),
            1 => self.open_family(ctx),
            2 => self.save_as_template(ctx),
            3 => self.open_export(None),
            _ => self.open_print_sets(None),
        }
    }

    /// What Find lists for `query`: the commands, the tabs' tools, the File menu, Settings and the views; each with its bindings or
    /// the tab it's on.
    pub(crate) fn find_matches(&self, query: &str) -> Vec<(String, Option<String>, Found)> {
        if self.active_family().is_some() {
            return self.family_find_matches(query);
        }
        let actions = crate::shortcuts::registry().actions().iter().filter(|a| a.kind.bindable()).map(|a| {
            let label = t(a.label).to_string();
            let keys = self.shortcuts.hints(&a.id, 2).join(", ");
            (label, if keys.is_empty() { None } else { Some(keys) }, Found::Action(a.id.clone()))
        });
        let tools = self.with_tools(actions.collect());
        let file = FILE
            .iter()
            .enumerate()
            .map(|(i, (menu, item))| (format!("{}: {}", t(menu), t(item)), Some(t("File").to_string()), Found::File(i)));
        let settings =
            crate::settings::Page::ALL.into_iter().map(|p| (format!("{}: {}", t("Settings"), t(p.name())), None, Found::Settings(p)));
        let views = self.openable().into_iter().map(|(label, f)| (label, None, f));
        // The plugins' functions, as their ribbon tabs and the Tools palette list them.
        let owners = self.plugins.owners();
        let plugin_commands = self.plugins.plugins.iter().filter(|p| p.status.is_loaded()).flat_map(|p| {
            p.manifest
                .functions
                .iter()
                .filter_map(|f| {
                    let id = format!("plugin:{}:{}", p.manifest.id, f.id);
                    let owner = owners.get(&id)?;
                    Some((format!("{} · {}", f.label, owner), None, Found::Plugin(id)))
                })
                .collect::<Vec<_>>()
        });
        let rows = tools
            .into_iter()
            .chain(file)
            .chain(settings)
            .chain(plugin_commands)
            .chain(views)
            .filter(|(label, keys, found)| {
                let all_bindings = match found {
                    Found::Action(id) => {
                        self.shortcuts.bindings(id).iter().map(|b| crate::shortcuts::display_binding(*b)).collect::<Vec<_>>().join(" ")
                    }
                    _ => String::new(),
                };
                matches(label, query)
                    || matches(keys.as_deref().unwrap_or(""), query)
                    || matches(&all_bindings, query)
                    || matches(
                        match found {
                            Found::Action(id) => id,
                            _ => "",
                        },
                        query,
                    )
            })
            .collect();
        ordered(rows, query)
    }

    /// What Find lists on a family tab: the family document's commands, then its views.
    fn family_find_matches(&self, query: &str) -> Vec<(String, Option<String>, Found)> {
        use bimcraft_core::family::views::{Side, Which};
        let actions = self.family_find_actions().into_iter().map(|a| (t(a).to_string(), None, Found::FamilyAction(a))).collect();
        let tools = self.with_tools(actions);
        let views = [None, Some(Which::Plan), Some(Which::Ceiling)]
            .into_iter()
            .chain(Side::ALL.iter().map(|s| Some(Which::Elevation(*s))))
            .map(|w| (crate::editor::views::view_title(w), None, Found::FamilyView(w)));
        ordered(tools.into_iter().chain(views).filter(|(label, ..)| matches(label, query)).collect(), query)
    }

    /// Find, while it's open: a field across the top of the window, and under it what matches.
    pub(crate) fn find_window(&mut self, ctx: &Context) {
        // Whether it was open last frame: the click that opened it (its button's) is no click beside it.
        let was_open = UiId::new("find-was-open");
        let Some(mut query) = self.find.take() else {
            ctx.data_mut(|d| d.insert_temp(was_open, false));
            return;
        };
        // The start page has no tabs to gather from.
        if ctx.data(|d| d.get_temp::<bool>(was_open)) != Some(true) {
            self.find_tools.clear();
            if !self.home.shown {
                self.gather_tools(ctx);
            }
        }
        let found = self.find_matches(&query);
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut run = None;
        let shown = Area::new(UiId::new("find")).order(Order::Foreground).anchor(Align2::CENTER_TOP, vec2(0.0, 52.0)).show(ctx, |ui| {
            Frame::popup(ui.style()).fill(pal().surface).show(ui, |ui| {
                ui.set_width(460.0);
                let field = ui.add(
                    TextEdit::singleline(&mut query)
                        .hint_text(t("Find a tool, a view or a setting"))
                        .desired_width(f32::INFINITY)
                        .font(egui::TextStyle::Heading),
                );
                if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    run = found.first().map(|(.., f)| f.clone());
                }
                field.request_focus();
                if !found.is_empty() {
                    ui.add_space(4.0);
                }
                // As high as its rows, up to `SHOWN` and the window: an area is else no higher than it was when last drawn.
                let high = (SHOWN * (ROW + ui.spacing().item_spacing.y)).min(ui.ctx().content_rect().height() - 140.0).max(ROW);
                egui::ScrollArea::vertical().max_height(high).min_scrolled_height(high).show(ui, |ui| {
                    for (label, key, f) in &found {
                        let (rect, row) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
                        row.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
                        if row.hovered() {
                            ui.painter().rect_filled(rect, 4.0, pal().hover_fill);
                        }
                        // One that can't be used now is greyed, as its button is.
                        let ink = if f.usable() { pal().text } else { pal().muted };
                        let font = egui::FontId::proportional(13.0);
                        ui.painter().text(rect.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, label, font.clone(), ink);
                        if let Some(key) = key {
                            ui.painter().text(rect.right_center() - vec2(8.0, 0.0), Align2::RIGHT_CENTER, key.as_str(), font, pal().muted);
                        }
                        if row.clicked() {
                            run = Some(f.clone());
                        }
                    }
                });
                if found.is_empty() && !query.trim().is_empty() {
                    ui.label(RichText::new(t("Nothing by that name")).color(pal().muted));
                }
            });
        });
        // A click beside it closes it, as a menu's does.
        let (clicked, at) = ctx.input(|i| (i.pointer.primary_clicked(), i.pointer.interact_pos()));
        if clicked && at.is_some_and(|p| !shown.response.rect.contains(p)) && ctx.data(|d| d.get_temp::<bool>(was_open)) == Some(true) {
            close = true;
        }
        ctx.data_mut(|d| d.insert_temp(was_open, run.is_none() && !close));
        match run {
            // On a family tab, the family document's own (Find lists nothing else there).
            Some(Found::Action(a)) if self.active_family().is_some() => {
                if let Some(def) = crate::shortcuts::registry().get(&a) {
                    self.family_find_action(def.label);
                }
            }
            Some(Found::FamilyAction(a)) => {
                self.family_find_action(a);
            }
            Some(Found::Action(a)) => {
                // A command its tab's button alone can start is started by it.
                if !self.execute_action(ctx, &a)
                    && let Some(def) = crate::shortcuts::registry().get(&a)
                    && let Some(tool) = self.find_tools.iter().find(|f| f.tool.label() == t(def.label)).cloned()
                {
                    self.press_tool(ctx, tool);
                }
            }
            Some(Found::FamilyView(which)) => {
                if let Some(ed) = self.active_family_mut() {
                    ed.views.show(which);
                }
            }
            Some(Found::Tool(tool)) => self.press_tool(ctx, tool),
            Some(Found::File(i)) => self.file_item(ctx, i),
            Some(Found::Settings(page)) => self.settings_page = Some(page),
            Some(Found::View(sheet)) => self.open_sheet(sheet),
            Some(Found::View3D(id)) => self.open_3d(id),
            Some(Found::Plugin(id)) => {
                let label = self.plugins.owners().get(id.as_str()).cloned().unwrap_or_else(|| id.clone());
                self.run_plugin_function(&id, label, ctx);
            }
            None if !close => self.find = Some(query),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn every_word_typed_is_in_the_label_whatever_its_case_and_order() {
        assert!(matches("Floor Plan: Level 2", "level 2 plan"));
        assert!(matches("Wall", "WA"));
        assert!(!matches("Ceiling", "wall"));
        assert!(!matches("Wall", ""), "nothing typed lists nothing");
    }
}
