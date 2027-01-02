# Modelling tools

What places many elements from a few, or what goes with others: Revit's Array, Parallel Pipes, Cap Open Ends, Connect Into,
Insulation, Flex Duct, Wall Sweep, Slab Edge, Fascia, Gutter, Beam System, Brace, Truss, Join Geometry, Split with Gap,
Stacked Wall and Model Text, columns and beams on grids, and hangers, openings for runs and layouts in a room, which Revit
leaves to add-ins. In-place forms, curtain systems, cladding, splitting, steel connections and the 3D view's points are in
[shaping](shaping.md). The commands are in
`crates/core/src/commands/modelling.rs`, their tests in `modelling_tests.rs`, their buttons and windows in one table,
`crates/ui-egui/src/modelling.rs`. The list they were built from is [revit-modelling-plan.md](../revit-modelling-plan.md).

## What follows its host

A sweep, a slab edge, a fascia, a gutter, a hanger, a cap, a flexible run and a model text are components whose family holds
their shape as a mesh, so plans, sections, 3D, IFC and schedules draw them as any other. What each is made of is kept on the
component (`Component::made`, `made.rs`):

- `Sweep`: a profile ([out from the edge, up]) along the faces of walls, the edges of floors or roofs, or a roof's level edges
  alone. Mitred at corners, closed where the path closes, broken at the doors and windows it meets. With `cut` it is a reveal
  (`wall_reveal`): its family's form is a void, which `Model::hosted_voids` takes out of the walls it runs along, in 3D, plans,
  sections and IFC (an opening of the wall). A reveal draws nothing of its own, so it isn't picked in a view: it is selected
  when made, in a schedule or by its id.
- `Hanger`: a place along a run, clevis or trapeze, its rod's diameter, and the top of its rods; with none given they go up
  to the underside of the floor or roof over them, else to the next level.
- `Cap`: an end of a run. `Flex`: points, a diameter, and what each end is joined to. `Text`: the letters.

`made::keep` runs after every command (`engine.rs`, after the fittings follow): what a command moved, resized or deleted takes
its made components with it. One whose host is gone, or that is left no shape, goes, and so does a family nothing is of any
more; a flexible run whose neighbour is deleted stays, its end free. A sweep moved up or down keeps the height; a hanger moved
slides along its run. Copied with its host, a made component is the copy's; copied alone, a hanger hangs the same run
further along, and anything else keeps its shape, made for nothing.
`edit_made` changes one by the fields its command takes. They are plain optional fields of the file: no new `FORMAT`, and an
older version draws the family as it was last made.

## What is made once

Parallel runs, a beam system, braces, a truss and a stacked wall are ordinary elements, grouped when asked (`group`),
and hold no definition: change them as elements, or in the group. A truss's bars meet at their centre lines and none is cut
back (`join` off). A stacked wall's parts are walls one on another, each with its own type;
  with One Wall Type (`one`) it is a single wall of a stacked type instead (`WallType::stack`, `stacks.rs`): other wall types from the
  bottom up, each with its height, one of them as tall as what is left. Its doors, joins, profile and handles are one wall's.

An array's elements are ordinary ones too, but the project remembers them (`Model::arrays`), so `edit_array` changes their
number or their spacing afterwards: the ones over the number are deleted, the ones short of it copied from the first, and what
was moved by hand keeps its distance from its place. An array one of whose elements is left is forgotten.

`join_geometry` is `cut_geometry` with the choice made: of two that overlap the weaker is cut (structural column, footing,
floor, roof, beam, wall and column, ceiling), so what they share is counted once. `switch_join_order` turns a pair round.

## Runs and the building

`crates/core/src/commands/coordination.rs`:

- `run_openings`, Openings for Runs: a Wall Opening in each straight upright wall a pipe, a duct, a conduit or a tray passes
  through from face to face, and a shaft through each slab alone, `clearance` past the run and its insulation. A run slantwise
  to its wall gets a longer hole. Those close together in a wall share one, sizes go up to a whole 10 mm, and a run that has
  its opening is left. It opens for what is there now: the openings don't follow the run, so run it again after a change;
  those it made (`Model::run_openings`) that no run goes through any more are deleted then, one placed by hand never. A curved or slanted wall, and a hole that would run into a door, are named in `notes`.
- `cut_to_lengths`: pieces of a stock length from a run's start, a union between every two of a pipe, a duct or a tray.
- `route`, Route Between: the free ends of two elements joined in square turns, the fewest corners first, then the shortest.
  Runs grow to the first and the last corner. It doesn't look for what stands in the way: check with `clash`.
- `route_around`, Route Around: a jog over, under or beside what is in a run's way and back to its line, in five pieces with
  four bends, `clearance` from it, insulation and the bends' own reach counted. `auto` takes over or under, whichever is the
  shorter; it doesn't look for what else stands there. It needs room along the run for the bends, and says how much.
- `connect_into` takes several components (`ids`): each is joined to the piece of the run beside it, as every tee splits it.
- `sloped_glazing`: a roof's type becomes a pane of glass and `Made::Mullions`, one component, stands along the edges of its faces and
  on a grid over them, made again when the roof changes. A section cuts the pane as the roof's slab.
- `footings_at_columns`: an isolated footing under each structural column that has none and stands on no other column, its top at the
  column's base. A footing of its own, which doesn't follow the column. `base_plate`: a plate and its anchor bolts under a column,
  a component IFC writes as `IfcDiscreteAccessory` (`ANCHORPLATE`); the column's base goes up by the plate's thickness.
- `pile_cap`: a footing on rows of bored piles, the piles components of a family that IFC writes as `IfcPile`.
- `lay_out`: a family evenly over rooms or an outline, half as far from the walls as from one another.
- `columns_at_grids` and `beams_on_grids`: Revit's At Grids and On Grids; what stands or spans already is left.
- `graded_region`, Graded Region (Massing & Site): a level pad in a toposolid, with banks at a slope out to where they meet the
  ground as it was, cut or fill. It is written as the toposolid's shape points and split lines, so shape editing goes on from it;
  the ground doesn't remember the pad, and grading again starts from the ground as it stands.
- `soffit`, Roof Soffit: a ceiling under the eaves of a roof by footprint. An ordinary ceiling: it doesn't follow the roof.

A truss's uprights are structural columns of its beams' section, as a beam doesn't stand (`runs::check`).

## Insulation

`Run::insulation` holds a pipe's or a duct's insulation (thickness, material) and a duct's lining. 3D and sections draw the
insulation round the run, plans its outline and the lining's dashed, and a fitting between insulated runs is of a family with
the insulation round it, as thick as the thinnest of them. IFC carries it in BIMCraft's property set on the run and reads it
back. It isn't scheduled in square metres yet.

## Cable trays

A cable tray type's `tray` makes it a ladder (two rails and rungs) or perforated (a slotted base, flanks and lips); without it
the tray is the box it was. `trays.rs` holds the shapes, for a straight run, an elbow, a transition, a tee and a cross, so the
fittings are of the trays they join and carry their kind in their name. New projects have ladder trays 150 to 900 wide and
perforated ones 50 to 600 wide in the usual depths; Type Properties sets the shape, the rung or slot spacing and the sheet's
thickness. A plan draws rungs at Medium and slots at Fine, nothing at Coarse; IFC writes `CABLELADDERSEGMENT` and
`CABLETRAYSEGMENT`. A project made before keeps its types as they are: make one a ladder in its Type Properties.

## In the desktop

Modify: Array, Edit Array, Split with Gap, Join, Unjoin and Switch Join Order, and Edit on a made component selected (also in its
right-click menu). Architecture: Wall Sweep, Wall Reveal, Slab Edge, Fascia, Gutter,
Roof Soffit, Stacked Wall, Model Text. Structure: Columns at Grids, Beams
on Grids, Beam System (BS), Brace (BR), Truss, Pile Cap. Plumbing, HVAC and Electrical: Parallel Runs, Route Between, Route Around, Connect Into, Cap Open
Ends, Cut to Lengths, Insulation, Hanger, Openings for Runs, Lay Out in Room, Flex Duct (FD), Flex Pipe (FP). A tool that takes the selection asks its fields in a window; one that takes clicks is `Tool::Make`, its
fields in the Options Bar, and works in plans. A field left empty is the command's default, shown as a hint.
