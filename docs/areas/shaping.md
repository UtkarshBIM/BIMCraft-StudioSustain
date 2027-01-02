# Shaping: in-place forms, facades over faces, splitting, and points in 3D

What is drawn in the project itself, laid on other elements' faces or fixed to them, and what cuts, joins and spreads elements: Revit's
Model In-Place, Curtain System, Split Face, Parts, Steel Connections, Fabric and the shape handles of a 3D view. The commands are in
`crates/core/src/commands/shaping.rs` and `commands/editing.rs`, the shapes in `crates/core/src/made/forms.rs` and `made/fixings.rs`, the
tests in `shaping_tests.rs`, the buttons in the table of `crates/ui-egui/src/modelling.rs`, their tests in `src/tests/shaping.rs`.

All that follows a host is a component with `Component::made`, as [the modelling tools](modelling-tools.md#what-follows-its-host) are:
`made::keep` makes it again after a command changed its host, and `edit_made` changes its sizes. Format 23.

## Drawn in place

`model_in_place` (`Made::Form`): an extrusion with holes, a blend (scaled, twisted, leaning), a revolve (an outline, or a cylinder, a cone, a
dome, a sphere, a ring, a bowl) or a sweep along a path in space with a profile. `class` is what it is, for IFC. With `void` it cuts the
elements `ids` in 3D, sections, plans and IFC, and draws nothing itself; `voids_in` finds the voids of an element, since none can be clicked.
`cut_openings` (through walls, slabs, roofs, columns and beams at once), `wall_niche` and `beam_opening` are voids; a niche and a beam's
opening move with their host (`follow_opened`). `form_edit` moves, adds and removes the points of one. `slanted_column`, `downpipe` and
`model_line` are forms too.

`embed_wall`: a wall, often a curtain wall, stands in another, which opens round it.

## On faces

`forms::faces` gathers an element's triangles into flat faces with the loops round them.

- `curtain_system`: mullions and panes on the faces of a mass, a form, a slab, a roof or a wall. A curved surface has an upright each spacing
  round it, not one on each facet (`forms::Smooth`), and its level bars at even heights; a twisted one no bars along its folds. On flat
  faces the grid turns by `angle` or slants both ways round diamonds (`pattern: diagrid`), `Lay`; a curved one refuses both.
- `cladding`: panels with open joints, stood off the face, with a running bond (`stagger`). `faces: exterior` is a wall's outer face alone.
  Panels are mitred where two faces meet: every corner of a panel carries how far it moves for each mm it stands off. With `spiders` it is
  point-fixed glass, a four-armed fitting behind each crossing.
- `split_face`: a region of a wall's face, or of a slab's or a roof's top, in a finish of its own. `ground_region`: the same on the ground.
  `path {ground: true}` is one along a line, with its kerbs.

## In a wall's type

`wall_sweep` and `wall_reveal` with `in_type` go into the type (`WallType::sweeps`). `made::sync_types` keeps one sweep for each of them along
all the walls of the type on a level (the first thousand). One moved, edited or deleted by hand is changed or taken off in the type; to take
off all of a type's, `type {category: wall, name, sweeps: null}`.

## Structure

- `column_head`: a drop panel or a capital under the slab. `beam_plates`: end plates and stiffeners.
- `steel_connection`: an end plate, a fin plate, cleats, a haunch, a splice or a gusset at a beam's or a brace's end, bolted. Its support is
  found by a line down the beam (`fixings::support`), and it stands on the far face of it. Drawn, never checked for strength.
- `cope`: a beam cut round another, clear of an I section's flanges and web, else of its box (`Made::Cope`, `fixings::cope`), a void of
  three boxes that follows both beams.
- `reinforcement_mesh`: welded mesh behind a face of a slab or a wall, clear of the edges and the openings; IFC writes
  `IfcReinforcingMesh`. The steel list has its sheets beside the bars, by wire and spacing, with their area and weight ([quantities](quantities.md)).

## Mullions

A mullion type's section is a rectangle, round, bullnose, a tee, an I, a trapezoid or drawn (`Section`). `mullion_profile` makes a type from
detail lines that close a loop, up the drawing being out of the wall. A mitred bar keeps its section: it is swept
to the corner's diagonal (`curtain/sweep.rs`). `panel_from_model` makes a curtain panel type of what is modelled ([panels that aren't flat](curtain-walls.md#panels-that-arent-flat)).

## Splitting, joining and spreading

`split_at_levels`, `divide` (equal parts, a length, a gap), `merge` (walls, runs or floors that meet), `distribute`, `array_path`,
`create_parts` (a compound wall's layers as walls of their own; the one that carries keeps the id, the doors and the windows), `selection_set`, `grid_system`,
`level_system`, `edge_barrier` (walls or railings round a slab or a roof), `finish_walls` (a finish inside rooms), `openings_along`,
`cut_and_fill` (two toposolids compared).

## The Draw panel

Every tool that takes a path or an outline shows the whole Draw panel (line, rectangle, polygons, circle, the arcs, spline, ellipse, Pick
Lines, fillet), in plans and in the 3D view, where it draws on the face under the cursor (`BimApp::on_plane`). Arcs become short straight
pieces, but in walls. In 3D, Pick Lines takes a wall, a run, or the edge of a slab near the click.

## Points to drag in 3D

`handles.rs` lists them for the element selected alone, `drag` gives the command, `moved` the preview: walls, columns, beams, pipes, ducts,
conduits and trays (ends, and their heights), the corners and sides of floors, ceilings, roofs by outline, the ground, masses and forms, the
paths of railings and sweeps, stairs (their grips) and ramps, components, doors and windows, curtain walls' grid lines, scope boxes. A
free-pattern curtain wall's grid has none yet.

What has none of its own, and several elements selected together, have a gizmo instead (`gizmo.rs` in the desktop): an arrow along each of
the model's axes, a middle that moves them over the level, and a round point under it that turns them by 5 degrees (Shift: 1). The box
round them previews where they would stand, with how far beside it; the drag's end is one `move` or `rotate`.
