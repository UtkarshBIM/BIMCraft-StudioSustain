# The Facade and the Landscape tabs

A building's skin and its grounds are often models of their own, made by other teams than its floors. Each has a ribbon tab that is whole by
itself: what it shares with Architecture's is the same tool, and Link Model is on it, for the building the model goes with. The tabs are
`crates/ui-egui/src/facade.rs`; their own commands `crates/core/src/commands/outdoor.rs`, their families `crates/core/src/outdoor.rs`, their
tests `crates/core/src/outdoor_tests.rs` and `crates/ui-egui/src/tests/facade.rs`.

## The families

`symbol_set {set: landscape}` and `{set: facade}` load BIMCraft's own drawings, on demand, so a project of neither doesn't list them; the tabs'
tools load them when they are first picked. Three family categories came with them (format 22): `planting` (IFC: a proxy of type Planting),
`siteitem` (Site Furniture; a proxy of type SiteItem) and `shading` (`IfcShadingDevice`). Each has its row in Visibility/Graphics and Object
Styles.

A plant holds Height, Crown Spread, Trunk Diameter, Botanical Name, Common Name and Foliage Material. In plan it is its spread's circle and
its stem's cross, not its solid. The names are empty: a species is a type of the family with its names and sizes.

## The commands

| Command | What it makes |
| --- | --- |
| `survey_terrain` | a toposolid through a survey's points, from a text file (metres) or `points` (mm); its boundary is the hull round them |
| `path` | a floor along a line, mitred, closed or not; with `kerb_width`, a kerb that follows it (a slab edge); on the `ground`, regions of the toposolid that lie on it however it slopes |
| `place_along` | components evenly along a line, turned with it; `ground` stands them on the terrain |
| `drop_to_ground` | components stood on the toposolid under each; run again after the ground changes |
| `sunshade` | upright fins (components of `Vertical Fin`) or level louvres (wall sweeps) on walls' exterior faces |
| `coping` | a cap on walls' tops, past both faces (a wall sweep) |
| `window_wall_ratio` | how much of the walls is glass, by the way each looks |
| `schedule {template: plants}` | the plant schedule: names, height, spread and count |

A survey's coordinates more than 10 km from the project's zero are brought near it, their south-west corner at [0, 0] unless `origin` says; the
reply names what was taken off. Over 1500 points are thinned on a grid, the outline's corners kept: a toposolid takes 2000. Louvres follow
their walls; fins are elements of their own and don't. A slab edge or a kerb draws in plan as its own two sides (`made::outlined`), as the hull
round a mesh goes over an L's corner.

## Not there yet

Irrigation and water, and a library of species. Curtain systems, cladding, spider glazing, mullion types, regions of the ground and cut and
fill, which are on the tabs too, are in [shaping](shaping.md).
