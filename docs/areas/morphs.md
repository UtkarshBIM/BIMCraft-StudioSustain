# Morphs, Cut Geometry and Wall Opening

## Convert to Morph

`morph` (Modify > Geometry > Convert to Morph) makes each element selected a morph, as Archicad's: a free shape of its own. Its
shape is the triangles the 3D view draws it with (`view3d::element_triangles`; a wall's doors and windows go into it with it),
kept in a generic family of its own (`Morph 1`, `Morph 2`, …, type `Morph`), its forms meshes, one for each colour it was drawn in,
of the project's material of that colour or one made for it (`Morph RRGGBB`). The family stands on its box's least corner, and the
component is placed there on the highest level at or under it; the element is deleted. What made it (a wall's type, a floor's
sketch, its parameters) is gone: a morph is only its shape, which moves, turns, mirrors, copies and cuts as any component.

`morph_push` (Push/Pull, a tool of the 3D view: a click on a flat face, by the Options Bar's Distance) moves a face out along its
normal, or in with a negative distance (`morph::push`): the corners of the triangles in that plane joined to the one picked move,
and the faces round them stretch to follow, so a box's top pushed up makes it taller. The point is taken back into the family's
axes through the component's placement (and its mirror). A copy of a morph shares its family until one of them is pushed: that
one gets a family of its own first. The Family Editor opens a morph's family as any other, to add forms or voids to it.

Move Face, beside it on the ribbon, is the same tool with the Options Bar's **Move by X, Y, Z** on: `morph_push` given
`move: [x, y, z]` in place of `by` moves the face by that offset in any direction (`morph::shift`), as Archicad offsets a morph's
face. The offset is in the project's axes, turned into the family's through the placement. It is how a slanted column is made:
a column made a morph, its top face moved across, its sides lean to follow and its foot stays.

## Cut Geometry

`cut_geometry {cut, by}` (Modify > Geometry > Cut Geometry: select what is cut, then Ctrl+click what cuts it) keeps a pair of GUIDs
in `Model::cuts`; `uncut_geometry` takes it back. The 3D scene takes the solids of what cuts out of each solid of what is cut
(`view3d::solids_in_with`, with `csg::subtract`), so the cut shows in 3D views and in sections, which are drawn from the scene, and
follows either element when it moves; plans are drawn from outlines and do not show it. What cuts stays as it is. A pair one of
whose elements is gone cuts nothing, and the next `cut_geometry` drops it. A change to the cuts is a change to the project's
settings, so the 3D scene is made again whole.

## Wall Opening

`wall_opening` (Architecture > Opening > Wall Opening) is a rectangular hole through a wall, as a shaft is through floors: a
window of the family `Wall Opening` (`family::WALL_OPENING`), which has no forms, so it draws no frame and no glass and its wall is
cut by its Width and Height from its Sill Height. The command makes the family and its type (`{width} x {height}`) when the
project has neither yet; the ribbon's button is the Window tool placing that family, its size its type's (Edit Type).
