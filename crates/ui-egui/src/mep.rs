//! The discipline tabs after Structure: Plumbing, HVAC, and the Electrical, Lightning Protection and Data tabs to come. A run (a
//! pipe, a conduit) is `Tool::Run` and a standing thing `Tool::Stand`, which the Structure tab built; what these tabs
//! place besides is a fixture or a device, one tool (`Tool::Fixture`) that places the families of the kinds it names. A tab adds
//! a ribbon panel and rows to the tables here, not a tool.

use bimcraft_i18n::msg;

use bimcraft_core::family::Category;
use egui::Ui;

use crate::icons::Icon;
use crate::structure::same_tool;
use crate::{BimApp, Status, Tool, big_button, lang::t, panel};

/// A fixture tool: the families of `kinds` are what it places, listed in its Type Selector, turned by Space.
pub(crate) struct FixtureTool {
    /// What `Tool::Fixture` names it by.
    pub key: &'static str,
    pub kinds: &'static [Category],
    /// Its two-letter shortcut, its button, its contextual tab's title and its tooltip.
    pub letters: &'static str,
    pub label: &'static str,
    pub title: &'static str,
    pub tip: &'static str,
    pub icon: Icon,
}

pub(crate) const FIXTURES: &[FixtureTool] = &[
    FixtureTool {
        key: "plumbing",
        kinds: &[Category::Plumbing, Category::Drain],
        letters: "PX",
        label: msg!("Plumbing Fixture"),
        title: msg!("Place Plumbing Fixture"),
        tip: msg!("Plumbing Fixture (PX): a basin, a WC, a sink, a shower or a drain, where you click; Space turns it"),
        icon: Icon::Fixture,
    },
    FixtureTool {
        key: "fitting",
        kinds: &[Category::PipeFitting],
        letters: "PF",
        label: msg!("Pipe Fitting"),
        title: msg!("Place Pipe Fitting"),
        tip: msg!(
            "Pipe Fitting (PF): an elbow, a tee, a cross, a reducer, a coupling or a cap; clicked on a pipe, it goes on it at its height and of its size; Space turns it"
        ),
        icon: Icon::Fitting,
    },
    FixtureTool {
        key: "accessory",
        kinds: &[Category::PipeAccessory],
        letters: "PA",
        label: msg!("Pipe Accessory"),
        title: msg!("Place Pipe Accessory"),
        tip: msg!("Pipe Accessory (PA): a valve; clicked on a pipe, it goes on it at its height and of its size; Space turns it"),
        icon: Icon::Accessory,
    },
    FixtureTool {
        key: "ductterminal",
        kinds: &[Category::DuctTerminal],
        letters: "AR",
        label: msg!("Air Terminal (HVAC)"),
        title: msg!("Place Air Terminal"),
        tip: msg!("Air Terminal (AR): a supply diffuser or a return grille, flush with the ceiling, where you click; Space turns it"),
        icon: Icon::Diffuser,
    },
    FixtureTool {
        key: "ductfitting",
        kinds: &[Category::DuctFitting],
        letters: "DF",
        label: msg!("Duct Fitting"),
        title: msg!("Place Duct Fitting"),
        tip: msg!(
            "Duct Fitting (DF): an elbow, a tee, a cross, a transition, an end cap, rectangular or round; clicked on a duct, it goes on it at its height and of its size; Space turns it"
        ),
        icon: Icon::DuctFitting,
    },
    FixtureTool {
        key: "cabletrayfitting",
        kinds: &[Category::CableTrayFitting],
        letters: "TF",
        label: msg!("Cable Tray Fitting"),
        title: msg!("Place Cable Tray Fitting"),
        tip: msg!(
            "Cable Tray Fitting (TF): an elbow, a tee or a cross; clicked on a tray, it goes on it at its height and of its size; Space turns it"
        ),
        icon: Icon::CableTray,
    },
    FixtureTool {
        key: "conduitfitting",
        kinds: &[Category::ConduitFitting],
        letters: "NF",
        label: msg!("Conduit Fitting"),
        title: msg!("Place Conduit Fitting"),
        tip: msg!(
            "Conduit Fitting (NF): an elbow or a junction box; clicked on a conduit, it goes on it at its height and of its size; Space turns it"
        ),
        icon: Icon::Conduit,
    },
    FixtureTool {
        key: "mechanical",
        kinds: &[Category::MechanicalEquipment],
        letters: "MU",
        label: msg!("Mechanical Equipment"),
        title: msg!("Place Mechanical Equipment"),
        tip: msg!(
            "Mechanical Equipment (MU): an air handling unit on the floor or a split unit on the wall, where you click; Space turns it"
        ),
        icon: Icon::MechanicalEquipment,
    },
    FixtureTool {
        key: "equipment",
        kinds: &[Category::Equipment],
        letters: "EE",
        label: "Electrical Equipment",
        title: msg!("Place Electrical Equipment"),
        tip: msg!("Electrical Equipment (EE): a distribution board, where you click on the wall; Space turns it"),
        icon: Icon::Equipment,
    },
    FixtureTool {
        key: "device",
        kinds: &[Category::Outlet, Category::Switch],
        letters: "DV",
        label: msg!("Device"),
        title: msg!("Place Device"),
        tip: msg!("Device (DV): an outlet or a switch, where you click on the wall; Space turns it"),
        icon: Icon::Device,
    },
    FixtureTool {
        key: "lighting",
        kinds: &[Category::Lighting],
        letters: "LF",
        label: msg!("Lighting Fixture"),
        title: msg!("Place Lighting Fixture"),
        tip: msg!("Lighting Fixture (LF): a luminaire, where you click, hung from the slab; Space turns it"),
        icon: Icon::Luminaire,
    },
    FixtureTool {
        key: "airterminal",
        kinds: &[Category::AirTerminal],
        letters: "AT",
        label: "Air Terminal",
        title: msg!("Place Air Terminal"),
        tip: msg!("Air Terminal (AT): a captor, where you click on the roof; Space turns it"),
        icon: Icon::AirTerminal,
    },
    FixtureTool {
        key: "earthing",
        kinds: &[Category::Earthing],
        letters: "EG",
        label: "Earthing Electrode",
        title: msg!("Place Earthing Electrode"),
        tip: msg!("Earthing Electrode (EG): a rod driven down from the level, where you click; Space turns it"),
        icon: Icon::Electrode,
    },
    FixtureTool {
        key: "inspection",
        kinds: &[Category::InspectionBox],
        letters: "IB",
        label: "Inspection Box",
        title: msg!("Place Inspection Box"),
        tip: msg!("Inspection Box (IB): over an electrode, flush with the level, where you click; Space turns it"),
        icon: Icon::InspectionBox,
    },
    FixtureTool {
        key: "dataoutlet",
        kinds: &[Category::DataOutlet],
        letters: "DT",
        label: "Data Outlet",
        title: msg!("Place Data Outlet"),
        tip: msg!("Data Outlet (DT): a data point, where you click on the wall; Space turns it"),
        icon: Icon::DataOutlet,
    },
    FixtureTool {
        key: "voiceoutlet",
        kinds: &[Category::VoiceOutlet],
        letters: "VO",
        label: "Voice Outlet",
        title: msg!("Place Voice Outlet"),
        tip: msg!("Voice Outlet (VO): a telephone point, where you click on the wall; Space turns it"),
        icon: Icon::VoiceOutlet,
    },
    FixtureTool {
        key: "rack",
        kinds: &[Category::Rack],
        letters: "RK",
        label: "Rack",
        title: msg!("Place Rack"),
        tip: msg!("Rack (RK): a floor rack, where you click; Space turns it"),
        icon: Icon::Rack,
    },
    FixtureTool {
        key: "patchpanel",
        kinds: &[Category::PatchPanel],
        letters: "PB",
        label: "Patch Panel",
        title: msg!("Place Patch Panel"),
        tip: msg!("Patch Panel (PB): a panel on the wall, where you click; Space turns it"),
        icon: Icon::PatchPanel,
    },
    FixtureTool {
        key: "planting",
        kinds: &[Category::Planting],
        letters: "PQ",
        label: msg!("Plant"),
        title: msg!("Place Plant"),
        tip: msg!("Plant (PQ): a tree, a palm, a conifer, a shrub or a hedge, where you click; Space turns it"),
        icon: Icon::Tree,
    },
    FixtureTool {
        key: "siteitem",
        kinds: &[Category::SiteItem],
        letters: "SJ",
        label: msg!("Site Item"),
        title: msg!("Place Site Item"),
        tip: msg!("Site Item (SJ): a bench, a bollard, a litter bin, a planter or a cycle stand, where you click; Space turns it"),
        icon: Icon::Bench,
    },
];

pub(crate) fn fixture(key: &str) -> Option<&'static FixtureTool> {
    FIXTURES.iter().find(|f| f.key == key)
}

/// The kinds of family the fixture tool `key` places.
pub(crate) fn kinds(key: &str) -> &'static [Category] {
    fixture(key).map_or(&[], |f| f.kinds)
}

impl BimApp {
    /// A panel's buttons: icon, label, tooltip and the tool each picks.
    pub(crate) fn buttons(&mut self, ui: &mut Ui, tools: &[(Icon, &str, &str, Tool)]) {
        for (icon, label, tip, tool) in tools {
            if big_button(ui, *icon, label, same_tool(&self.tool, tool), tip).clicked() {
                self.set_tool(tool.clone());
            }
        }
    }

    /// What goes along the runs selected or into them.
    fn along_panel(&mut self, ui: &mut Ui, commands: &[&str]) {
        panel(ui, msg!("Along Runs"), |ui| self.modelling_buttons(ui, commands));
    }

    /// The button of the fixture tool `key`.
    pub(crate) fn fixture_button(key: &'static str) -> (Icon, &'static str, &'static str, Tool) {
        let f = fixture(key);
        (f.map_or(Icon::Component, |f| f.icon), f.map_or("", |f| f.label), f.map_or("", |f| f.tip), Tool::Fixture(key))
    }

    /// A circuit of the selected devices on the selected distribution board (one board and at least one device).
    pub(crate) fn create_circuit(&mut self) {
        let m = &self.session.model;
        let (boards, devices): (Vec<_>, Vec<_>) =
            self.selection.iter().copied().partition(|id| bimcraft_core::electrical::board(m, *id).is_some());
        let [board] = boards[..] else {
            self.status = Status { text: t("Select one distribution board and the devices on its circuit.").into(), error: true };
            return;
        };
        if devices.is_empty() {
            self.status = Status { text: t("Select the devices of the circuit along with its board.").into(), error: true };
            return;
        }
        if let Some(made) = self.run("circuit", serde_json::json!({"panel": board, "devices": devices})) {
            self.selection = made["id"].as_u64().into_iter().collect();
        }
    }

    /// The Electrical tab: Revit's Electrical panel, a board, a device and a luminaire, and the conduit, tray and wire between.
    pub(crate) fn electrical_tab(&mut self, ui: &mut Ui) {
        self.tools(ui, "Select", &[(Icon::Modify, "Modify", "Modify (MD): select elements", Tool::Modify)]);
        panel(ui, "Electrical", |ui| {
            self.buttons(ui, &[Self::fixture_button("equipment"), Self::fixture_button("device"), Self::fixture_button("lighting")]);
            let tip = msg!("Create Circuit: the selected devices on the selected distribution board, behind one breaker");
            if big_button(ui, Icon::Wire, "Create Circuit", false, tip).clicked() {
                self.create_circuit();
            }
            let tip = msg!("Panel Schedule: the load schedule of the selected distribution board, a view that goes on a sheet");
            if big_button(ui, Icon::Schedule, "Panel Schedule", false, tip).clicked() {
                self.make_panel_schedule();
            }
        });
        panel(ui, msg!("Symbols"), |ui| {
            let tip = msg!(
                "Load AREI Symbols: the Belgian AREI/RGIE's plan symbols (Table 2.23) as families, named in the project's language; loading them again changes nothing"
            );
            if big_button(ui, Icon::LoadFamily, "Load AREI Symbols", false, tip).clicked() {
                self.run("symbol_set", serde_json::json!({"set": "arei"}));
            }
        });
        panel(ui, msg!("Conduit & Wire"), |ui| {
            let conduit = (
                Icon::Conduit,
                "Conduit",
                msg!("Conduit (CN): click its start and its end; a chain of clicks makes a conduit for each step"),
                Tool::Run("conduit", None),
            );
            let tray = (
                Icon::CableTray,
                "Cable Tray",
                msg!("Cable Tray (CT): click its start and its end; a chain of clicks makes a tray for each step"),
                Tool::Run("cabletray", None),
            );
            let wire = (
                Icon::Wire,
                "Wire",
                msg!("Wire (EW): click its start and its end; a chain of clicks makes a wire for each step"),
                Tool::Run("wire", None),
            );
            self.buttons(ui, &[conduit, Self::fixture_button("conduitfitting"), tray, Self::fixture_button("cabletrayfitting"), wire]);
        });
        self.along_panel(
            ui,
            &[
                "parallel_runs",
                "route",
                "route_around",
                "connect_into",
                "cap_open_ends",
                "cut_to_lengths",
                "hanger",
                "run_openings",
                "lay_out",
            ],
        );
    }

    /// The Data tab (lógica, dados e voz, NBR 14565): its outlets, its rack and panels, and the trays and cabling between.
    pub(crate) fn data_tab(&mut self, ui: &mut Ui) {
        self.tools(ui, "Select", &[(Icon::Modify, "Modify", "Modify (MD): select elements", Tool::Modify)]);
        panel(ui, msg!("Outlets & Equipment"), |ui| {
            self.buttons(
                ui,
                &[
                    Self::fixture_button("dataoutlet"),
                    Self::fixture_button("voiceoutlet"),
                    Self::fixture_button("rack"),
                    Self::fixture_button("patchpanel"),
                ],
            );
        });
        panel(ui, "Cabling", |ui| {
            let tray = (
                Icon::CableTray,
                "Cable Tray",
                "Cable Tray (CT): click its start and its end; a chain of clicks makes a tray for each step",
                Tool::Run("cabletray", None),
            );
            let cabling = (
                Icon::Cabling,
                "Cabling",
                msg!("Cabling (CB): click its start and its end; a chain of clicks makes a cable for each step"),
                Tool::Run("cable", None),
            );
            self.buttons(ui, &[tray, cabling]);
        });
    }

    /// The Lightning Protection tab (SPDA, NBR 5419): what captures, what carries the current down, and what earths it. Revit
    /// has none, so these are BIMCraft's own, on the same runs and fixtures.
    pub(crate) fn lightning_tab(&mut self, ui: &mut Ui) {
        self.tools(ui, "Select", &[(Icon::Modify, "Modify", "Modify (MD): select elements", Tool::Modify)]);
        panel(ui, msg!("Capture & Descent"), |ui| {
            let down = (
                Icon::DownConductor,
                "Down Conductor",
                msg!("Down Conductor (DC): click its start and its end; the same point twice and two heights stand it up a wall"),
                Tool::Run("downconductor", None),
            );
            self.buttons(ui, &[Self::fixture_button("airterminal"), down]);
        });
        panel(ui, msg!("Earthing"), |ui| {
            let ground = (
                Icon::GroundConductor,
                "Earthing Conductor",
                msg!("Earthing Conductor (GC): click its start and its end; a chain of clicks makes the ring or the mesh, under the level"),
                Tool::Run("groundconductor", None),
            );
            self.buttons(ui, &[Self::fixture_button("earthing"), Self::fixture_button("inspection"), ground]);
        });
    }

    /// The Plumbing tab: Revit's Plumbing & Piping panel, a pipe, the fixtures that go on it and what joins and stops it.
    pub(crate) fn plumbing_tab(&mut self, ui: &mut Ui) {
        self.tools(ui, "Select", &[(Icon::Modify, "Modify", "Modify (MD): select elements", Tool::Modify)]);
        panel(ui, msg!("Plumbing & Piping"), |ui| {
            let pipe = (
                Icon::Pipe,
                "Pipe",
                msg!("Pipe (PI): click its start and its end; a chain of clicks makes a pipe for each step"),
                Tool::Run("pipe", None),
            );
            self.buttons(ui, &[pipe, Self::fixture_button("plumbing"), Self::fixture_button("fitting"), Self::fixture_button("accessory")]);
            self.modelling_buttons(ui, &["flex_pipe"]);
        });
        self.along_panel(
            ui,
            &[
                "parallel_runs",
                "route",
                "route_around",
                "connect_into",
                "cap_open_ends",
                "cut_to_lengths",
                "insulation",
                "hanger",
                "run_openings",
                "lay_out",
            ],
        );
    }

    /// The HVAC tab: Revit's HVAC panel, a duct, the fittings that join ducts and the air terminals at their ends, and Revit's
    /// Mechanical panel, the equipment that moves and treats the air.
    pub(crate) fn hvac_tab(&mut self, ui: &mut Ui) {
        self.tools(ui, "Select", &[(Icon::Modify, "Modify", "Modify (MD): select elements", Tool::Modify)]);
        panel(ui, msg!("HVAC"), |ui| {
            let duct = (
                Icon::Duct,
                "Duct",
                msg!("Duct (DU): click its start and its end; a chain of clicks makes a duct for each step"),
                Tool::Run("duct", None),
            );
            self.buttons(ui, &[duct, Self::fixture_button("ductfitting"), Self::fixture_button("ductterminal")]);
            self.modelling_buttons(ui, &["flex_duct"]);
        });
        self.along_panel(
            ui,
            &[
                "parallel_runs",
                "route",
                "route_around",
                "connect_into",
                "cap_open_ends",
                "cut_to_lengths",
                "air_flow",
                "duct_size",
                "insulation",
                "hanger",
                "run_openings",
                "lay_out",
            ],
        );
        panel(ui, msg!("Mechanical"), |ui| {
            self.buttons(ui, &[Self::fixture_button("mechanical")]);
        });
    }
}
