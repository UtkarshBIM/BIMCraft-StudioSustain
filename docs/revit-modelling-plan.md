# Closer to Revit's modelling tools: the list

What Revit's modelling tabs have that BIMCraft had not, in the order it is built. Each is a command first, then a button.
A row is ticked when its command, its tests and its button are in.

| # | Tool | What it does | Done |
|---|---|---|---|
| 1 | Ladder and perforated cable trays | Real geometry: rails and rungs, slotted base and flanks; the fittings to match; common sizes | Yes |
| 2 | Array | Linear and radial, to the second or to the last, kept as a group if asked | Yes |
| 3 | Parallel runs | Pipes, conduits, ducts and trays beside and over the ones selected, corners concentric | Yes |
| 4 | Cap Open Ends | A cap on each end of the runs selected that joins nothing | Yes |
| 5 | Connect Into | A terminal's or equipment's connector joined to a run, with its fittings | Yes |
| 6 | Hangers | Trapezes and clevises along runs at a spacing, up to the slab over them | Yes |
| 7 | Insulation and lining | On pipes, ducts and their fittings, by thickness | Yes |
| 8 | Flexible duct and pipe | A curve between two points or connectors | Yes |
| 9 | Wall sweeps, slab edges, fascias and gutters | A profile along a host's edge, which follows its host | Yes |
| 10 | Beam systems, braces and trusses | Beams at a spacing in an outline; a brace between two heights; chords and webs | Yes |
| 11 | Join Geometry | Overlapping solids counted once: the stronger cuts the weaker; Switch Join Order | Yes |
| 12 | Split with Gap | A wall or a run split in two with a gap between | Yes |
| 13 | Stacked walls | Wall types one over another, placed as one | Yes |
| 14 | Model text | Solid lettering | Yes |
| 15 | Openings for Runs | Wall openings and slab shafts where runs pass through, with a clearance | Yes |
| 16 | Cut to Lengths | Runs in pieces of the length they come in, with unions | Yes |
| 17 | Route Between | Two free ends joined in square turns with fittings | Yes |
| 18 | Lay Out in Room | Luminaires, diffusers, sprinklers evenly over rooms | Yes |
| 19 | Columns at Grids, Beams on Grids | A column at every crossing, a beam between every two columns | Yes |
| 20 | Graded Region | A level pad in a toposolid with banks to the ground round it | Yes |
| 21 | Roof Soffit | A level soffit under the eaves | Yes |
| 22 | Conduit fittings | Bends and junction boxes where conduits meet, placed as runs' other fittings | Yes |
| 23 | Route Around | A run over, under or beside what is in its way, with its bends | Yes |
| 24 | Connect many | Several terminals or fixtures joined to one run at once | Yes |
| 25 | Wall reveals | A groove cut along a wall's face, which follows its wall | Yes |
| 26 | Edit Array | An array's number and spacing changed afterwards | Yes |
| 27 | Pile Cap | A footing on rows of piles | Yes |
| 28 | Footings at Columns | An isolated footing under each column that has none | Yes |
| 29 | Base Plates | A plate with anchor bolts under each column | Yes |
| 30 | Building pad | Graded Region lays a floor on the pad it levels | Yes |
| 31 | Openings for Runs, run again | The openings it made that no run goes through any more are deleted | Yes |
| 32 | Sloped Glazing | A roof of glass with mullions that follow it | Yes |

The second round, for 1.5.0, is listed in [shaping](areas/shaping.md).

Not built: assemblies with views of their own, stacked walls as one type, steel connections checked for strength, parts that
follow what they were made of (Create Parts replaces it), and 3D snapping to the same guides a plan has.
