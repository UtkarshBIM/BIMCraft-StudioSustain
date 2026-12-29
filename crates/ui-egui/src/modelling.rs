//! The modelling tools that place many elements from a few, or what goes with others (the core's `commands/modelling.rs`): one
//! table, [`ITEMS`], says each one's button, what it takes and its fields. One that takes the selection asks its fields in a
//! window; one that takes points is a [`Tool::Make`], its fields in the Options Bar. A field left empty is the command's own
//! default, which it shows as a hint.

use std::collections::BTreeMap;
use std::sync::Arc;

use bimcraft_core::family::Category;
use bimcraft_core::geom::P2;
use bimcraft_core::made::Made;
use bimcraft_core::model::{Element, Id};
use bimcraft_i18n::msg;
use egui::{Align, ComboBox, Context, Id as UiId, Layout, RichText, TextEdit, Ui};
use serde_json::{Value, json};

use crate::icons::Icon;
use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::style::pal;
use crate::{BimApp, Status, Tool, big_button, panel, small_button};

/// What a field takes.
#[derive(Clone, Copy)]
enum Kind {
    /// A length in the project's units, its default in mm.
    Length(Option<f64>),
    Number(&'static str),
    Flag,
    /// One of these: what the command calls it, and what it is called here. The first is the default.
    Choice(&'static [(&'static str, &'static str)]),
    Material,
    /// A type of this category.
    Type(&'static str),
    /// A type of a component's family, as `Family: Type`.
    Family,
    Text(&'static str),
}

struct Field {
    key: &'static str,
    label: &'static str,
    kind: Kind,
}

/// What a tool takes.
#[derive(Clone, Copy, PartialEq)]
enum Takes {
    /// What is selected of these categories (none: anything), at least so many.
    Selection(&'static [&'static str], usize),
    /// So many clicks, on what is selected or on nothing.
    Clicks(usize),
    /// As many points as wanted, at least these: Enter or the first point again ends them.
    Path(usize),
}

pub(crate) struct Item {
    /// Its command, and what [`Tool::Make`] names it by.
    pub command: &'static str,
    /// Its button, which is the command's label too, and its tooltip.
    pub label: &'static str,
    pub tip: &'static str,
    pub icon: Icon,
    takes: Takes,
    fields: &'static [Field],
}

const fn length(key: &'static str, label: &'static str, mm: f64) -> Field {
    Field { key, label, kind: Kind::Length(Some(mm)) }
}
const fn open(key: &'static str, label: &'static str) -> Field {
    Field { key, label, kind: Kind::Length(None) }
}
const fn number(key: &'static str, label: &'static str, hint: &'static str) -> Field {
    Field { key, label, kind: Kind::Number(hint) }
}
const fn flag(key: &'static str, label: &'static str) -> Field {
    Field { key, label, kind: Kind::Flag }
}
const fn choice(key: &'static str, label: &'static str, of: &'static [(&'static str, &'static str)]) -> Field {
    Field { key, label, kind: Kind::Choice(of) }
}
const MATERIAL: Field = Field { key: "material", label: msg!("Material"), kind: Kind::Material };
const GROUP: Field = flag("group", msg!("Group"));
const RUNS: &[&str] = &["pipe", "duct", "conduit", "cabletray"];
const PROFILES: &[(&str, &str)] = &[("rectangle", msg!("Rectangle")), ("cornice", msg!("Cornice")), ("chair_rail", msg!("Chair Rail"))];

pub(crate) const ITEMS: &[Item] = &[
    Item {
        command: "array",
        label: "Array",
        tip: msg!(
            "Array: the selection repeated; linear: click a base point, then where the second (or the last) goes; radial: click the centre"
        ),
        icon: Icon::Array,
        takes: Takes::Clicks(2),
        fields: &[
            choice("mode", msg!("Array"), &[("linear", msg!("Linear")), ("radial", msg!("Radial"))]),
            number("count", msg!("Number"), "2"),
            choice("last", msg!("Move To"), &[("", msg!("2nd")), ("true", msg!("Last"))]),
            number("angle", msg!("Angle"), "360"),
            GROUP,
        ],
    },
    Item {
        command: "edit_array",
        label: "Edit Array",
        tip: msg!("Edit Array: another number of elements in the array the selected one is in, or another spacing between them"),
        icon: Icon::EditArray,
        takes: Takes::Selection(&[], 1),
        fields: &[number("count", msg!("Number"), ""), number("angle", msg!("Angle"), "")],
    },
    Item {
        command: "split_with_gap",
        label: "Split with Gap",
        tip: msg!("Split with Gap: click a wall or a run where to split it; the two parts stand the gap apart"),
        icon: Icon::SplitGap,
        takes: Takes::Clicks(1),
        fields: &[length("gap", msg!("Joint Gap"), 25.0)],
    },
    Item {
        command: "join_geometry",
        label: "Join Geometry",
        tip: msg!("Join Geometry (JG): the selected elements that overlap become one, the weaker cut back to the stronger"),
        icon: Icon::JoinGeometry,
        takes: Takes::Selection(&[], 2),
        fields: &[],
    },
    Item {
        command: "unjoin_geometry",
        label: "Unjoin Geometry",
        tip: msg!("Unjoin Geometry: the selected elements are joined no more"),
        icon: Icon::UncutGeometry,
        takes: Takes::Selection(&[], 1),
        fields: &[],
    },
    Item {
        command: "switch_join_order",
        label: "Switch Join Order",
        tip: msg!("Switch Join Order: of the selected joined elements, the one that was cut cuts the other"),
        icon: Icon::CutGeometry,
        takes: Takes::Selection(&[], 1),
        fields: &[],
    },
    Item {
        command: "parallel_runs",
        label: "Parallel Runs",
        tip: msg!("Parallel Runs: more pipes, ducts, conduits or cable trays beside the selected ones, turning their corners with them"),
        icon: Icon::ParallelRuns,
        takes: Takes::Selection(RUNS, 1),
        fields: &[
            number("count", msg!("Horizontal Number"), "2"),
            length("spacing", msg!("Horizontal Offset"), 500.0),
            number("rows", msg!("Vertical Number"), "1"),
            length("row_spacing", msg!("Vertical Offset"), 500.0),
            choice("side", msg!("Side"), &[("right", msg!("Right")), ("left", msg!("Left"))]),
        ],
    },
    Item {
        command: "cap_open_ends",
        label: "Cap Open Ends",
        tip: msg!("Cap Open Ends: a cap on each end of the selected pipes, ducts or cable trays that nothing is joined to"),
        icon: Icon::CapEnd,
        takes: Takes::Selection(RUNS, 1),
        fields: &[],
    },
    Item {
        command: "connect_into",
        label: "Connect Into",
        tip: msg!(
            "Connect Into: select fixtures, terminals or equipment and one run; each is joined to the run with the fittings it needs"
        ),
        icon: Icon::ConnectInto,
        takes: Takes::Selection(&[], 2),
        fields: &[],
    },
    Item {
        command: "hanger",
        label: "Hanger",
        tip: msg!("Hanger: hangers along the selected pipes, ducts, conduits or cable trays, their rods up to the slab over them"),
        icon: Icon::Hanger,
        takes: Takes::Selection(RUNS, 1),
        fields: &[
            choice("shape", msg!("Shape"), &[("auto", msg!("By the run")), ("clevis", msg!("Clevis")), ("trapeze", msg!("Trapeze"))]),
            length("spacing", msg!("Spacing"), 1500.0),
            length("first", msg!("From the Ends"), 300.0),
            length("rod", msg!("Rod Diameter"), 10.0),
            MATERIAL,
        ],
    },
    Item {
        command: "insulation",
        label: "Insulation",
        tip: msg!(
            "Insulation: insulation round the selected pipes or ducts and the fittings between them, and a duct's lining; 0 takes it off"
        ),
        icon: Icon::Insulation,
        takes: Takes::Selection(&["pipe", "duct"], 1),
        fields: &[open("thickness", msg!("Insulation Thickness")), MATERIAL, open("lining", msg!("Lining Thickness"))],
    },
    Item {
        command: "run_openings",
        label: "Openings for Runs",
        tip: msg!(
            "Openings for Runs: opens walls, floors and roofs where pipes, ducts, conduits and trays go through them; for the selected runs, walls or slabs, or for all with nothing selected"
        ),
        icon: Icon::RunOpenings,
        takes: Takes::Selection(&["pipe", "duct", "conduit", "cabletray", "wall", "floor", "roof"], 0),
        fields: &[length("clearance", msg!("Clearance"), 50.0), length("join", msg!("Share one closer than"), 100.0)],
    },
    Item {
        command: "cut_to_lengths",
        label: "Cut to Lengths",
        tip: msg!("Cut to Lengths: the selected runs in pieces of the length they come in, with a union between every two"),
        icon: Icon::CutLengths,
        takes: Takes::Selection(&["pipe", "duct", "conduit", "cabletray", "beam"], 1),
        fields: &[open("length", msg!("Piece Length"))],
    },
    Item {
        command: "route",
        label: "Route Between",
        tip: msg!(
            "Route Between: select two runs or pieces of equipment; their nearest free ends are joined in square turns, with fittings"
        ),
        icon: Icon::Route,
        takes: Takes::Selection(&[], 2),
        fields: &[],
    },
    Item {
        command: "route_around",
        label: "Route Around",
        tip: msg!(
            "Route Around: select a pipe, a duct, a conduit or a tray first, then what is in its way; it goes over, under or beside it and back to its line"
        ),
        icon: Icon::RouteAround,
        takes: Takes::Selection(&[], 2),
        fields: &[
            choice(
                "side",
                msg!("Side"),
                &[
                    ("auto", msg!("Over or under")),
                    ("over", msg!("Over")),
                    ("under", msg!("Under")),
                    ("left", msg!("Left")),
                    ("right", msg!("Right")),
                ],
            ),
            length("clearance", msg!("Clearance"), 50.0),
            choice("angle", msg!("Angle"), &[("45", "45°"), ("30", "30°"), ("60", "60°"), ("90", "90°")]),
        ],
    },
    Item {
        command: "lay_out",
        label: "Lay Out in Room",
        tip: msg!("Lay Out in Room: luminaires, diffusers, sprinklers or detectors evenly over the selected rooms"),
        icon: Icon::LayOut,
        takes: Takes::Selection(&["room"], 1),
        fields: &[
            Field { key: "family", label: msg!("Family"), kind: Kind::Family },
            length("spacing", msg!("At Most Apart"), 3000.0),
            number("rows", msg!("Rows"), ""),
            number("columns", msg!("Columns"), ""),
            open("offset", msg!("Offset")),
            number("angle", msg!("Angle"), ""),
            GROUP,
        ],
    },
    Item {
        command: "columns_at_grids",
        label: "Columns at Grids",
        tip: msg!("Columns at Grids: a structural column at every crossing of the selected grids, or of all"),
        icon: Icon::ColumnsAtGrids,
        takes: Takes::Selection(&["grid"], 0),
        fields: &[
            Field { key: "type", label: msg!("Column Type"), kind: Kind::Type("structuralcolumn") },
            open("height", msg!("Height")),
            GROUP,
        ],
    },
    Item {
        command: "beams_on_grids",
        label: "Beams on Grids",
        tip: msg!("Beams on Grids: a beam between every two columns next to each other on the selected grids, or on all"),
        icon: Icon::BeamsOnGrids,
        takes: Takes::Selection(&["grid"], 0),
        fields: &[Field { key: "type", label: msg!("Beam Type"), kind: Kind::Type("beam") }, length("offset", msg!("Offset"), 0.0), GROUP],
    },
    Item {
        command: "flex_duct",
        label: "Flex Duct",
        tip: msg!("Flex Duct (FD): click the points it goes through, then Enter; an end on a duct or a terminal joins it"),
        icon: Icon::FlexDuct,
        takes: Takes::Path(2),
        fields: &[open("diameter", msg!("Diameter")), length("offset", msg!("Offset"), 0.0), MATERIAL],
    },
    Item {
        command: "flex_pipe",
        label: "Flex Pipe",
        tip: msg!("Flex Pipe (FP): click the points it goes through, then Enter; an end on a pipe or a fixture joins it"),
        icon: Icon::FlexPipe,
        takes: Takes::Path(2),
        fields: &[open("diameter", msg!("Diameter")), length("offset", msg!("Offset"), 0.0), MATERIAL],
    },
    Item {
        command: "wall_sweep",
        label: "Wall Sweep",
        tip: msg!("Wall Sweep: a skirting, a cornice or a band along the selected walls, stopping at their doors and windows"),
        icon: Icon::WallSweep,
        takes: Takes::Selection(&["wall"], 1),
        fields: &[
            choice("side", msg!("Side"), &[("exterior", msg!("Exterior")), ("interior", msg!("Interior"))]),
            choice("profile", msg!("Profile"), PROFILES),
            length("width", msg!("Width"), 20.0),
            length("depth", msg!("Height"), 100.0),
            length("height", msg!("Offset from Base"), 0.0),
            flag("from_top", msg!("From the walls' top")),
            MATERIAL,
        ],
    },
    Item {
        command: "wall_reveal",
        label: "Wall Reveal",
        tip: msg!("Wall Reveal: a groove cut along a face of the selected walls"),
        icon: Icon::WallReveal,
        takes: Takes::Selection(&["wall"], 1),
        fields: &[
            choice("side", msg!("Side"), &[("exterior", msg!("Exterior")), ("interior", msg!("Interior"))]),
            length("width", msg!("Depth"), 20.0),
            length("depth", msg!("Height"), 20.0),
            length("height", msg!("Offset from Base"), 0.0),
            flag("from_top", msg!("From the walls' top")),
        ],
    },
    Item {
        command: "slab_edge",
        label: "Slab Edge",
        tip: msg!("Slab Edge: a thicker edge along the selected floors"),
        icon: Icon::SlabEdge,
        takes: Takes::Selection(&["floor"], 1),
        fields: &[length("width", msg!("Width"), 150.0), length("depth", msg!("Depth"), 300.0), MATERIAL],
    },
    Item {
        command: "fascia",
        label: "Fascia",
        tip: msg!("Fascia: a board along the edges of the selected roofs"),
        icon: Icon::Fascia,
        takes: Takes::Selection(&["roof"], 1),
        fields: &[length("width", msg!("Thickness"), 20.0), length("depth", msg!("Depth"), 200.0), MATERIAL],
    },
    Item {
        command: "gutter",
        label: "Gutter",
        tip: msg!("Gutter: a gutter along the eaves of the selected roofs"),
        icon: Icon::Gutter,
        takes: Takes::Selection(&["roof"], 1),
        fields: &[length("width", msg!("Width"), 125.0), length("depth", msg!("Depth"), 125.0), MATERIAL],
    },
    Item {
        command: "soffit",
        label: "Roof Soffit",
        tip: msg!("Roof Soffit: a level ceiling under the eaves of the selected roofs, from the walls out to the edge"),
        icon: Icon::RoofSoffit,
        takes: Takes::Selection(&["roof"], 1),
        fields: &[
            Field { key: "type", label: msg!("Ceiling Type"), kind: Kind::Type("ceiling") },
            length("drop", msg!("Below the Eaves"), 0.0),
        ],
    },
    Item {
        command: "sloped_glazing",
        label: "Sloped Glazing",
        tip: msg!("Sloped Glazing: the selected roofs become glass, with mullions over them that follow them"),
        icon: Icon::SlopedGlazing,
        takes: Takes::Selection(&["roof"], 1),
        fields: &[
            length("across", msg!("Mullions Across"), 1000.0),
            length("up", msg!("Mullions Up"), 2000.0),
            length("width", msg!("Width"), 50.0),
            length("depth", msg!("Depth"), 150.0),
            length("glass", msg!("Glass Thickness"), 24.0),
            MATERIAL,
        ],
    },
    Item {
        command: "graded_region",
        label: "Graded Region",
        tip: msg!(
            "Graded Region: select a toposolid, then click the corners of a pad to level in it; banks bring the ground back round it. Enter ends them"
        ),
        icon: Icon::GradedRegion,
        takes: Takes::Path(3),
        fields: &[
            length("elevation", msg!("Elevation"), 0.0),
            number("slope", msg!("Bank Slope"), "45"),
            Field { key: "floor", label: msg!("Floor Type"), kind: Kind::Type("floor") },
        ],
    },
    Item {
        command: "toposolid",
        label: "Toposolid",
        tip: msg!("Toposolid: click the corners of the ground, then Enter or the first corner again; Add Point then gives it its heights"),
        icon: Icon::Terrain,
        takes: Takes::Path(3),
        fields: &[length("offset", msg!("Offset"), 0.0), length("interval", msg!("Contour Interval"), 1000.0)],
    },
    Item {
        command: "path",
        label: "Path",
        tip: msg!(
            "Path: click the points its middle goes through, then Enter; a kerb width gives it kerbs, and the first point again closes it"
        ),
        icon: Icon::Path,
        takes: Takes::Path(2),
        fields: &[
            length("width", msg!("Width"), 1500.0),
            Field { key: "type", label: msg!("Floor Type"), kind: Kind::Type("floor") },
            length("offset", msg!("Offset"), 0.0),
            length("kerb_width", msg!("Kerb Width"), 0.0),
            length("kerb_height", msg!("Kerb Height"), 100.0),
        ],
    },
    Item {
        command: "place_along",
        label: "Place Along",
        tip: msg!(
            "Place Along: choose a family, click the points of a line, then Enter: trees, bollards, lights or a hedge evenly along it"
        ),
        icon: Icon::PlaceAlong,
        takes: Takes::Path(2),
        fields: &[
            Field { key: "family", label: msg!("Family"), kind: Kind::Family },
            length("spacing", msg!("At Most Apart"), 3000.0),
            number("count", msg!("Count"), ""),
            length("side", msg!("Beside the Line"), 0.0),
            flag("ground", msg!("On the Ground")),
            number("angle", msg!("Angle"), "0"),
            length("offset", msg!("Offset"), 0.0),
            GROUP,
        ],
    },
    Item {
        command: "drop_to_ground",
        label: "Drop to Ground",
        tip: msg!("Drop to Ground: stands the selected plants and site furniture on the terrain under them"),
        icon: Icon::DropToGround,
        takes: Takes::Selection(&["component"], 1),
        fields: &[],
    },
    Item {
        command: "sunshade",
        label: "Sunshade",
        tip: msg!("Sunshade: upright fins or level louvres on the exterior face of the selected walls"),
        icon: Icon::Sunshade,
        takes: Takes::Selection(&["wall"], 1),
        fields: &[
            choice("kind", msg!("Kind"), &[("fins", msg!("Fins")), ("louvres", msg!("Louvres"))]),
            open("spacing", msg!("At Most Apart")),
            length("width", msg!("Thickness"), 50.0),
            length("depth", msg!("Depth"), 300.0),
            length("out", msg!("Off the Face"), 0.0),
            length("from", msg!("From the Base"), 0.0),
            open("to", msg!("Up To")),
            MATERIAL,
            GROUP,
        ],
    },
    Item {
        command: "coping",
        label: "Coping",
        tip: msg!("Coping: a cap on the top of the selected walls, past both faces; it follows them"),
        icon: Icon::Coping,
        takes: Takes::Selection(&["wall"], 1),
        fields: &[length("overhang", msg!("Overhang"), 40.0), length("thickness", msg!("Thickness"), 60.0), MATERIAL],
    },
    Item {
        command: "model_text",
        label: "Model Text",
        tip: msg!("Model Text: type the text, then click where it starts; solid letters, upright or flat"),
        icon: Icon::ModelText,
        takes: Takes::Clicks(1),
        fields: &[
            Field { key: "text", label: msg!("Text"), kind: Kind::Text("Model Text") },
            length("size", msg!("Text Height"), 300.0),
            length("depth", msg!("Depth"), 50.0),
            length("offset", msg!("Offset"), 0.0),
            number("angle", msg!("Angle"), "0"),
            flag("flat", msg!("Flat")),
            MATERIAL,
        ],
    },
    Item {
        command: "beam_system",
        label: "Beam System",
        tip: msg!("Beam System (BS): click the corners of the area to fill with parallel beams, or select a floor first; Enter ends them"),
        icon: Icon::BeamSystem,
        takes: Takes::Path(3),
        fields: &[
            Field { key: "type", label: msg!("Beam Type"), kind: Kind::Type("beam") },
            length("spacing", msg!("Spacing"), 1200.0),
            number("count", msg!("Number"), ""),
            number("direction", msg!("Direction"), ""),
            length("offset", msg!("Offset"), 0.0),
            GROUP,
        ],
    },
    Item {
        command: "brace",
        label: "Brace",
        tip: msg!("Brace (BR): click its foot, then its head; with two columns selected, it goes from one to the other at once"),
        icon: Icon::Brace,
        takes: Takes::Clicks(2),
        fields: &[
            Field { key: "type", label: msg!("Beam Type"), kind: Kind::Type("beam") },
            length("bottom", msg!("Bottom"), 0.0),
            open("top", msg!("Top")),
            flag("cross", msg!("Cross-brace")),
        ],
    },
    Item {
        command: "truss",
        label: "Truss",
        tip: msg!("Truss: click its start, then its end; its chords and webs are beams"),
        icon: Icon::Truss,
        takes: Takes::Clicks(2),
        fields: &[
            choice("shape", msg!("Shape"), &[("pratt", "Pratt"), ("howe", "Howe"), ("warren", "Warren")]),
            open("height", msg!("Height")),
            length("rise", msg!("Rise"), 0.0),
            number("panels", msg!("Panels"), ""),
            length("offset", msg!("Offset"), 0.0),
            Field { key: "chord", label: msg!("Chords"), kind: Kind::Type("beam") },
            Field { key: "web", label: msg!("Webs"), kind: Kind::Type("beam") },
            GROUP,
        ],
    },
    Item {
        command: "pile_cap",
        label: "Pile Cap",
        tip: msg!("Pile Cap: click where it stands; a footing on rows of bored piles"),
        icon: Icon::PileCap,
        takes: Takes::Clicks(1),
        fields: &[
            number("columns", msg!("Columns"), "2"),
            number("rows", msg!("Rows"), "2"),
            length("diameter", msg!("Diameter"), 400.0),
            open("spacing", msg!("Spacing")),
            length("length", msg!("Pile Length"), 10_000.0),
            length("thickness", msg!("Thickness"), 800.0),
            length("offset", msg!("Offset"), 0.0),
            GROUP,
        ],
    },
    Item {
        command: "footings_at_columns",
        label: "Footings at Columns",
        tip: msg!("Footings at Columns: an isolated footing under each selected structural column that has none"),
        icon: Icon::ColumnFootings,
        takes: Takes::Selection(&["structuralcolumn"], 1),
        fields: &[
            Field { key: "type", label: msg!("Footing Type"), kind: Kind::Type("footing") },
            length("thickness", msg!("Thickness"), 400.0),
            GROUP,
        ],
    },
    Item {
        command: "base_plate",
        label: "Base Plates",
        tip: msg!("Base Plates: a plate with anchor bolts under each selected structural column, which then starts on it"),
        icon: Icon::BasePlate,
        takes: Takes::Selection(&["structuralcolumn"], 1),
        fields: &[
            length("thickness", msg!("Thickness"), 25.0),
            length("edge", msg!("Past the Column"), 100.0),
            number("bolts", msg!("Bolts"), "4"),
            length("diameter", msg!("Diameter"), 20.0),
            MATERIAL,
        ],
    },
    Item {
        command: "stacked_wall",
        label: "Stacked Wall",
        tip: msg!("Stacked Wall: click the points of a wall made of two types, one on the other; Enter ends it"),
        icon: Icon::StackedWall,
        takes: Takes::Path(2),
        fields: &[
            Field { key: "lower", label: msg!("Lower Type"), kind: Kind::Type("wall") },
            length("lower_height", msg!("Lower Height"), 900.0),
            Field { key: "upper", label: msg!("Upper Type"), kind: Kind::Type("wall") },
            open("upper_height", msg!("Upper Height")),
            GROUP,
        ],
    },
];

pub(crate) fn item(command: &str) -> Option<&'static Item> {
    ITEMS.iter().find(|i| i.command == command)
}

/// The fields' values as typed, by command and field, and the window open.
#[derive(Default)]
pub(crate) struct Modelling {
    pub(crate) values: BTreeMap<(&'static str, &'static str), String>,
    window: Option<Window>,
    /// What was selected when a tool that takes clicks for it was started: starting one clears the selection.
    on: Vec<Id>,
}

struct Window {
    item: &'static Item,
    /// The made components it changes, rather than making new ones.
    edits: Vec<Id>,
    error: Option<String>,
}

impl Modelling {
    pub(crate) fn is_open(&self) -> bool {
        self.window.is_some()
    }

    fn typed(&self, item: &Item, key: &'static str) -> &str {
        self.values.get(&(item.command, key)).map_or("", String::as_str)
    }
}

/// The command a made component came of, and its fields as they are now.
fn made_of(made: &Made) -> Option<(&'static str, Value)> {
    let v = serde_json::to_value(made).ok()?;
    let command = match made {
        Made::Sweep { name, .. } => match name.as_str() {
            "Slab Edge" => "slab_edge",
            "Fascia" => "fascia",
            "Gutter" => "gutter",
            "Wall Reveal" => "wall_reveal",
            _ => "wall_sweep",
        },
        Made::Hanger { .. } => "hanger",
        Made::Flex { run, .. } => {
            if run == "duct" {
                "flex_duct"
            } else {
                "flex_pipe"
            }
        }
        Made::Text { .. } => "model_text",
        Made::Mullions { .. } => "sloped_glazing",
        Made::Cap { .. } => return None,
    };
    Some((command, v))
}

/// What a sweep, a hanger, a flexible run or a text placed takes changed: its window leaves out the rest.
const FIXED: &[&str] = &["side", "spacing", "first", "angle", "glass"];

/// `fields` of `item`, drawn in a row or a column; `edits`: of what is placed.
fn fields(ui: &mut Ui, app: &mut Modelling, item: &'static Item, m: &bimcraft_core::model::Model, edits: bool, row: bool) {
    for f in item.fields {
        if edits
            && (FIXED.contains(&f.key)
                || (f.key == "offset" && item.command.starts_with("flex"))
                || (f.key == "offset" && item.command == "model_text"))
        {
            continue;
        }
        // An array's angle is a radial one's.
        if item.command == "array" && f.key == "angle" && app.typed(item, "mode") != "radial" {
            continue;
        }
        let value = app.values.entry((item.command, f.key)).or_default();
        if let Kind::Flag = f.kind {
            let mut on = value == "true";
            if ui.checkbox(&mut on, t(f.label)).changed() {
                *value = if on { "true".into() } else { String::new() };
            }
            if !row {
                ui.label("");
                ui.end_row();
            }
            continue;
        }
        let l = ui.label(if row { format!("{}:", t(f.label)) } else { t(f.label).to_string() });
        let salt = (item.command, f.key);
        match f.kind {
            Kind::Length(mm) => {
                let hint = mm.map_or_else(|| m.units.name().to_string(), |v| m.units.length(v));
                ui.add(TextEdit::singleline(value).desired_width(80.0).hint_text(hint)).labelled_by(l.id);
            }
            Kind::Number(hint) => {
                ui.add(TextEdit::singleline(value).desired_width(50.0).hint_text(hint)).labelled_by(l.id);
            }
            Kind::Text(hint) => {
                ui.add(TextEdit::singleline(value).desired_width(140.0).hint_text(t(hint))).labelled_by(l.id);
            }
            Kind::Choice(of) => {
                let now = of.iter().find(|(k, _)| k == value).or(of.first()).map_or("", |(_, n)| *n);
                let c = ComboBox::from_id_salt(salt).selected_text(t(now)).show_ui(ui, |ui| {
                    for (k, n) in of {
                        if ui.selectable_label(*n == now, t(n)).clicked() {
                            *value = (*k).to_string();
                        }
                    }
                });
                c.response.labelled_by(l.id);
            }
            Kind::Material | Kind::Type(_) | Kind::Family => {
                let names: Vec<String> = match f.kind {
                    Kind::Type("wall") => m.types.wall.keys().cloned().collect(),
                    Kind::Type("ceiling") => m.types.ceiling.keys().cloned().collect(),
                    Kind::Type("floor") => m.types.floor.keys().cloned().collect(),
                    Kind::Type("footing") => m.types.footing.keys().cloned().collect(),
                    Kind::Type("structuralcolumn") => m.types.structural_column.keys().cloned().collect(),
                    Kind::Type(of) => m.types.runs.get(of).map(|r| r.keys().cloned().collect()).unwrap_or_default(),
                    Kind::Family => m
                        .families
                        .iter()
                        .filter(|(_, f)| {
                            !matches!(f.category, Category::Door | Category::Window) && f.forms.iter().all(|k| k.mesh.is_empty())
                        })
                        .flat_map(|(n, f)| f.types.keys().map(move |t| format!("{n}: {t}")))
                        .collect(),
                    _ => m.materials.keys().cloned().collect(),
                };
                let usual = match f.kind {
                    Kind::Material => t("<By default>"),
                    Kind::Family => t(msg!("<Choose>")),
                    Kind::Type("floor") if item.command == "graded_region" => t("<None>"),
                    _ => t("<As last used>"),
                };
                let shown = if value.is_empty() { usual.to_string() } else { value.clone() };
                let c = ComboBox::from_id_salt(salt).selected_text(shown).width(150.0).truncate().show_ui(ui, |ui| {
                    if ui.selectable_label(value.is_empty(), usual).clicked() {
                        value.clear();
                    }
                    for n in names {
                        if ui.selectable_label(*value == n, &n).clicked() {
                            *value = n;
                        }
                    }
                });
                c.response.labelled_by(l.id);
            }
            Kind::Flag => {}
        }
        if !row {
            ui.end_row();
        }
    }
}

impl BimApp {
    /// The params `item`'s fields give: those left empty left out.
    fn modelling_params(&self, item: &'static Item, edits: bool) -> Result<Value, String> {
        let units = self.session.model.units;
        let mut p = json!({});
        for f in item.fields {
            let typed = self.modelling.typed(item, f.key).trim();
            if typed.is_empty() || (edits && FIXED.contains(&f.key)) {
                // Taken off, a tick is a no; what is placed keeps the rest.
                if edits && matches!(f.kind, Kind::Flag) {
                    p[f.key] = json!(false);
                } else if edits && matches!(f.kind, Kind::Material) {
                    p[f.key] = json!("");
                }
                continue;
            }
            p[f.key] = match f.kind {
                Kind::Length(_) => json!(units.parse(typed).ok_or_else(|| tf("{}: `{}` is not a length", &[t(f.label), typed]))?),
                Kind::Number(_) => {
                    let v = typed.trim_end_matches('°').replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite());
                    json!(v.ok_or_else(|| tf("{}: `{}` is not a number", &[t(f.label), typed]))?)
                }
                Kind::Flag => json!(true),
                _ if typed == "true" => json!(true),
                _ => json!(typed),
            };
        }
        Ok(p)
    }

    /// The elements selected that `item` takes; none when they are too few, which the status says.
    fn modelling_picks(&mut self, item: &'static Item) -> Option<Vec<Id>> {
        let Takes::Selection(of, least) = item.takes else { return Some(self.selection.to_vec()) };
        let m = &self.session.model;
        let ids: Vec<Id> = self
            .selection
            .iter()
            .copied()
            .filter(|id| m.elements.get(*id).is_some_and(|e| of.is_empty() || of.contains(&e.category())))
            .collect();
        if ids.len() < least {
            self.status = Status { text: tf("{}: select what it is for first", &[t(item.label)]), error: true };
            return None;
        }
        Some(ids)
    }

    /// Starts the tool `command`: its window, or its clicks; one with nothing to ask runs at once.
    pub(crate) fn start_modelling(&mut self, command: &str) {
        let Some(item) = item(command) else { return };
        let m = Arc::clone(&self.session.model);
        let of = |app: &BimApp, category: &str| -> Vec<Id> {
            app.selection.iter().copied().filter(|id| m.elements.get(*id).is_some_and(|e| e.category() == category)).collect()
        };
        match item.takes {
            Takes::Selection(..) => {
                if self.modelling_picks(item).is_none() {
                    return;
                }
                if item.fields.is_empty() {
                    self.run_modelling(item);
                } else {
                    self.modelling.window = Some(Window { item, edits: Vec::new(), error: None });
                }
            }
            // A brace between the columns selected, and a beam system in the floor selected.
            _ if command == "brace" && of(self, "structuralcolumn").len() + of(self, "column").len() == 2 => {
                self.run_modelling(item);
            }
            _ if command == "beam_system" && of(self, "floor").len() == 1 => {
                self.modelling.window = Some(Window { item, edits: Vec::new(), error: None });
            }
            _ if command == "array" && self.selection.is_empty() => {
                self.status = Status { text: tf("{}: select what it is for first", &[t(item.label)]), error: true };
            }
            _ if command == "graded_region" && of(self, "toposolid").len() != 1 => {
                self.status = Status { text: t("Graded Region: select the toposolid to grade first").into(), error: true };
            }
            _ if self.plan_level().is_none() => {
                self.status = Status { text: tf("{}: open a floor plan to draw it in", &[t(item.label)]), error: true };
            }
            _ => {
                let on = self.selection.to_vec();
                self.set_tool(Tool::Make(item.command, Vec::new()));
                if matches!(command, "array" | "graded_region") {
                    self.selection.clone_from(&on);
                    self.modelling.on = on;
                }
            }
        }
    }

    /// Runs `item` on the selection with the fields typed.
    fn run_modelling(&mut self, item: &'static Item) -> bool {
        let Some(ids) = self.modelling_picks(item) else { return false };
        let mut p = match self.modelling_params(item, false) {
            Ok(p) => p,
            Err(e) => {
                self.modelling_error(e);
                return false;
            }
        };
        match item.command {
            "connect_into" => {
                let m = &self.session.model;
                let (runs, others): (Vec<Id>, Vec<Id>) = ids.iter().partition(|id| m.run_of(**id).is_some());
                let ([run], [_, ..]) = (runs.as_slice(), others.as_slice()) else {
                    self.modelling_error(t("Select components and the one pipe, duct or cable tray to join them to.").into());
                    return false;
                };
                p["ids"] = json!(others);
                p["run"] = json!(run);
            }
            "route_around" => {
                let m = &self.session.model;
                let Some(run) = ids.iter().copied().find(|id| m.elements.get(*id).is_some_and(|e| RUNS.contains(&e.category()))) else {
                    self.modelling_error(t("Select the pipe, duct, conduit or cable tray first, then what is in its way.").into());
                    return false;
                };
                p["id"] = json!(run);
                p["around"] = json!(ids.iter().filter(|id| **id != run).collect::<Vec<_>>());
                if let Some(a) = p["angle"].as_str().and_then(|a| a.parse::<f64>().ok()) {
                    p["angle"] = json!(a);
                }
            }
            "edit_array" => p["id"] = json!(ids.first()),
            "brace" => p["columns"] = json!(ids),
            "route" => {
                let [from, to] = ids[..] else {
                    self.modelling_error(t("Select two runs or components to join.").into());
                    return false;
                };
                p["from"] = json!(from);
                p["to"] = json!(to);
            }
            "lay_out" => {
                let family = p["family"].as_str().unwrap_or_default().to_string();
                let Some((family, kind)) = family.split_once(": ") else {
                    self.modelling_error(t("Choose the family to lay out.").into());
                    return false;
                };
                p["family"] = json!(family);
                p["type"] = json!(kind);
                p["rooms"] = json!(ids);
            }
            "columns_at_grids" | "beams_on_grids" => {
                p["level"] = json!(self.plan_level());
                if !ids.is_empty() {
                    p["grids"] = json!(ids);
                }
            }
            "run_openings" if ids.is_empty() => {}
            "beam_system" => p["floor"] = json!(ids.first()),
            _ => p["ids"] = json!(ids),
        }
        match self.exec(item.command, &p) {
            Ok(made) => {
                self.modelling_done(item, &made);
                true
            }
            Err(e) => {
                self.modelling_error(e);
                false
            }
        }
    }

    fn modelling_error(&mut self, e: String) {
        match &mut self.modelling.window {
            Some(w) => w.error = Some(e),
            None => self.status = Status { text: e, error: true },
        }
    }

    /// Selects what `item` made, and says what it notes.
    fn modelling_done(&mut self, item: &Item, made: &Value) {
        if !matches!(item.command, "insulation" | "join_geometry" | "edit_array") {
            let ids: Vec<Id> = made["ids"].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
            let group = made["group"].as_u64();
            if item.command != "array" && (group.is_some() || !ids.is_empty()) {
                self.selection = group.map_or(ids, |g| vec![g]).into_iter().collect();
            }
        }
        if item.command == "run_openings" {
            let n = |k: &str| made[k].as_array().map_or(0, Vec::len);
            let notes = made["notes"].as_array().and_then(|a| a.first()).and_then(Value::as_str).unwrap_or_default();
            let text = tf("{} openings in walls and {} in slabs made. {}", &[&n("openings").to_string(), &n("shafts").to_string(), notes]);
            self.status = Status { text, error: false };
            return;
        }
        let notes: Vec<&str> = made["notes"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        self.status = Status { text: notes.join(" "), error: false };
    }

    /// The window that changes the made components selected, all of one kind; nothing without any.
    pub(crate) fn edit_made(&mut self) {
        let m = Arc::clone(&self.session.model);
        let picks = self.made_selected();
        let Some((first, made)) = picks.first().and_then(|id| match m.elements.get(*id) {
            Some(Element::Component(c)) => Some((*id, c.made.as_deref()?)),
            _ => None,
        }) else {
            return;
        };
        let Some((command, v)) = made_of(made) else { return };
        let Some(item) = item(command) else { return };
        let same = |id: &Id| matches!(m.elements.get(*id), Some(Element::Component(c)) if c.made.as_deref().and_then(made_of).is_some_and(|(c, _)| c == command));
        for f in item.fields {
            let now = match (&v[f.key], f.kind) {
                // A profile is its points once made: a size typed scales it.
                _ if matches!(made, Made::Sweep { .. }) && matches!(f.key, "profile" | "width" | "depth") => String::new(),
                (Value::Number(n), Kind::Length(_)) => m.units.length(n.as_f64().unwrap_or(0.0)),
                (Value::Bool(true), _) => "true".into(),
                (Value::String(s), _) => s.clone(),
                _ => String::new(),
            };
            self.modelling.values.insert((item.command, f.key), now);
        }
        let mut edits: Vec<Id> = picks.into_iter().filter(same).collect();
        edits.sort_by_key(|id| *id != first);
        self.modelling.window = Some(Window { item, edits, error: None });
    }

    /// The components selected that `edit_made` changes.
    pub(crate) fn made_selected(&self) -> Vec<Id> {
        let m = &self.session.model;
        let made = |id: &Id| matches!(m.elements.get(*id), Some(Element::Component(c)) if c.made.as_deref().and_then(made_of).is_some());
        self.selection.iter().copied().filter(made).collect()
    }

    pub(crate) fn modelling_window(&mut self, ctx: &Context) {
        let Some(w) = self.modelling.window.take() else { return };
        let (item, edits) = (w.item, w.edits.clone());
        let model = Arc::clone(&self.session.model);
        let (mut cancel, mut ok) = (false, false);
        let state = &mut self.modelling;
        let r = Modal::new(UiId::new("modelling"), t(item.label)).width(380.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                egui::Grid::new("modelling-fields").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                    fields(ui, state, item, &model, !edits.is_empty(), false);
                });
                if !edits.is_empty() && matches!(item.command, "wall_sweep" | "wall_reveal" | "slab_edge" | "fascia" | "gutter") {
                    ui.label(RichText::new(t("A size left empty stays as it is.")).color(pal().muted));
                }
                if let Some(e) = &w.error {
                    ui.label(RichText::new(e).color(pal().error));
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    ok = ui.button(t("OK")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter));
                    cancel = ui.button(t("Cancel")).clicked();
                });
            });
        });
        if cancel || r.should_close() {
            return;
        }
        self.modelling.window = Some(Window { error: if ok { None } else { w.error }, ..w });
        if !ok {
            return;
        }
        let done = if edits.is_empty() {
            self.run_modelling(item)
        } else {
            match self.modelling_params(item, true).and_then(|mut p| {
                p["ids"] = json!(edits);
                self.exec("edit_made", &p)
            }) {
                Ok(_) => true,
                Err(e) => {
                    self.modelling_error(e);
                    false
                }
            }
        };
        if done {
            self.modelling.window = None;
        }
    }

    /// The Options Bar of the tool `command`.
    pub(crate) fn modelling_options(&mut self, ui: &mut Ui, command: &str) {
        let Some(item) = item(command) else { return };
        let model = Arc::clone(&self.session.model);
        fields(ui, &mut self.modelling, item, &model, false, true);
    }

    /// A point clicked with the tool `command` on: its last one places it.
    pub(crate) fn modelling_point(&mut self, level: Id, command: &'static str, p: P2) {
        let Some(item) = item(command) else { return };
        let Tool::Make(_, pts) = &mut self.tool else { return };
        let back = pts.len() >= 3 && pts.first().is_some_and(|f| f.dist(p) < 1e-6);
        if back && matches!(item.takes, Takes::Path(_)) {
            self.finish_modelling(level, true);
            return;
        }
        if pts.last().is_none_or(|l| l.dist(p) > 1e-6) {
            pts.push(p);
        }
        let n = pts.len();
        let radial = command == "array" && self.modelling.typed(item, "mode") == "radial";
        if radial || item.takes == Takes::Clicks(n) {
            self.finish_modelling(level, false);
        }
    }

    /// Places what the tool on makes of its points: `closed`, they came back to the first.
    pub(crate) fn finish_modelling(&mut self, level: Id, closed: bool) {
        let Tool::Make(command, pts) = self.tool.clone() else { return };
        let Some(item) = item(command) else { return };
        if let Takes::Path(least) = item.takes
            && pts.len() < least
        {
            return;
        }
        let at = |p: &P2| json!([p.0, p.1]);
        let all: Vec<Value> = pts.iter().map(at).collect();
        let (Some(first), Some(last)) = (pts.first(), pts.last()) else { return };
        let params = self.modelling_params(item, false).map(|mut p| {
            if !matches!(command, "array" | "graded_region") {
                p["level"] = json!(level);
            }
            match command {
                "array" => {
                    p["ids"] = json!(self.modelling.on);
                    if p["mode"] == "radial" {
                        p["about"] = at(first);
                        if p.get("angle").is_none() {
                            p["angle"] = json!(360);
                            p["last"] = json!(true);
                        }
                    } else {
                        p["by"] = at(&(*last - *first));
                    }
                }
                "model_text" => {
                    p["at"] = at(first);
                    if p.get("text").is_none() {
                        p["text"] = json!(t("Model Text"));
                    }
                }
                "pile_cap" => p["at"] = at(first),
                "brace" | "truss" => {
                    p["start"] = at(first);
                    p["end"] = at(last);
                }
                "beam_system" | "toposolid" => p["boundary"] = json!(all),
                "path" | "place_along" => {
                    let mut all = all.clone();
                    if closed {
                        all.push(at(first));
                    }
                    p["points"] = json!(all);
                }
                "graded_region" => {
                    p["id"] = json!(self.modelling.on.first());
                    p["boundary"] = json!(all);
                    if p.get("elevation").is_none() {
                        p["elevation"] = json!(0);
                    }
                }
                "stacked_wall" => {
                    let mut parts = Vec::new();
                    for (kind, height, usual) in [("lower", "lower_height", Some(900.0)), ("upper", "upper_height", None)] {
                        let mut part = json!({});
                        if let Some(o) = p.as_object_mut() {
                            if let Some(t) = o.remove(kind) {
                                part["type"] = t;
                            }
                            if let Some(h) = o.remove(height).or(usual.map(|h| json!(h))) {
                                part["height"] = h;
                            }
                        }
                        parts.push(part);
                    }
                    p["parts"] = json!(parts);
                    p["points"] = json!(all);
                    p["closed"] = json!(closed);
                }
                _ => p["points"] = json!(all),
            }
            p
        });
        self.tool = Tool::Make(command, Vec::new());
        match params.and_then(|p| self.exec(command, &p)) {
            Ok(made) => {
                self.modelling_done(item, &made);
                // An array's elements are done with; the others' tools stay on for the next.
                if command == "array" {
                    self.tool = Tool::Modify;
                }
            }
            Err(e) => self.status = Status { text: e, error: true },
        }
    }

    /// Split with Gap's click, on `hovered`.
    pub(crate) fn gap_click(&mut self, hovered: Option<Id>, at: P2) {
        let (Some(id), Some(item)) = (hovered, item("split_with_gap")) else { return };
        match self.modelling_params(item, false) {
            Ok(mut p) => {
                p["id"] = json!(id);
                p["at"] = json!([at.0, at.1]);
                self.run("split_with_gap", p);
            }
            Err(e) => self.status = Status { text: e, error: true },
        }
    }

    /// What the status bar says to do next.
    pub(crate) fn modelling_prompt(&self, command: &str, pts: usize) -> &'static str {
        let radial = command == "array" && self.modelling.values.get(&("array", "mode")).is_some_and(|m| m == "radial");
        match (item(command).map(|i| i.takes), command, pts) {
            (_, "split_with_gap", _) => msg!("Click a wall, a beam, a duct, a pipe or a tray where to split it."),
            (_, "array", _) if radial => msg!("Click the centre the selection is repeated round."),
            (_, "array", 0) => msg!("Click the base point of the array."),
            (_, "array", _) => msg!("Click where the second element, or the last, goes."),
            (_, "model_text", _) => msg!("Type the text in the Options Bar, then click where it starts."),
            (Some(Takes::Path(_)), _, 0) => msg!("Click the first point."),
            (Some(Takes::Path(least)), _, n) if n < least => msg!("Click the next point. Esc cancels."),
            (Some(Takes::Path(_)), ..) => msg!("Click the next point; Enter finishes. Esc cancels."),
            (_, _, 0) => msg!("Click where it starts."),
            _ => msg!("Click where it ends. Esc cancels."),
        }
    }

    /// The buttons of the tools `commands`.
    pub(crate) fn modelling_buttons(&mut self, ui: &mut Ui, commands: &[&str]) {
        for i in commands.iter().filter_map(|c| item(c)) {
            let on = matches!(self.tool, Tool::Make(c, _) if c == i.command)
                || self.modelling.window.as_ref().is_some_and(|w| w.item.command == i.command);
            if big_button(ui, i.icon, i.label, on, i.tip).clicked() {
                self.start_modelling(i.command);
            }
        }
    }

    /// Whether something selected cuts, or is cut by, another element: Unjoin and Switch Join Order have something to do.
    pub(crate) fn joined_selected(&self) -> bool {
        let m = &self.session.model;
        !m.cuts.is_empty() && self.selection.iter().filter_map(|id| m.elements.guid(*id)).any(|g| m.cuts.iter().any(|c| c.contains(&g)))
    }

    /// Small buttons of the tools `commands`.
    pub(crate) fn modelling_small(&mut self, ui: &mut Ui, commands: &[&str]) {
        for i in commands.iter().filter_map(|c| item(c)) {
            if small_button(ui, i.icon, i.label, false, i.tip).clicked() {
                self.start_modelling(i.command);
            }
        }
    }

    /// With a sweep, a hanger, a flexible run or a model text selected: its Edit.
    pub(crate) fn made_panel(&mut self, ui: &mut Ui) {
        let m = &self.session.model;
        let arrayed = self
            .selection
            .iter()
            .filter_map(|id| m.elements.guid(*id))
            .any(|g| m.arrays.iter().any(|a| a.items.iter().flatten().any(|i| *i == g)));
        if arrayed && self.tool == Tool::Modify {
            panel(ui, msg!("Modify Array"), |ui| self.modelling_buttons(ui, &["edit_array"]));
        }
        if self.made_selected().is_empty() {
            return;
        }
        panel(ui, msg!("Edit"), |ui| {
            let tip =
                msg!("Edit: the profile, the sizes, the text or the material of the selected sweep, hanger, flexible run or model text");
            if big_button(ui, Icon::Edit, "Edit Made", false, tip).clicked() {
                self.edit_made();
            }
        });
    }
}
