# Lines from drawings

Reading an existing line from an image, a DXF or IFC file, or a scan.

## In short

**Use it when:** The line exists and you have its floor plan.

```bash
python examples/minifab/drawing.py
```

- Images in a simple colour convention, DXF, IFC and scanned line drawings are read; DXF and IFC may carry the AMHS too.
- What a reader is unsure of is listed in `issues`; `draw_findings` draws it over the image. Look there before you simulate.
- On two real plans the tools drawn in blue (no issue) were right in 41 of 43 cases, those in orange in 14 of 27.
- Hatching, dimension lines, axes, columns, doors and a sheet frame do not disturb the scan reader: all 14 tools of the mini fab were found and named, where reading closed outlines alone found none.
- Tags written across the hatching are the weak point: 12 to 14 of 14 were right, and each wrong one was reported.
- Real plans with names instead of tags: 27 of 31 tools of one laboratory in place (was 1), 33 of 50 of another, kept aside for the test, with 10 false ones. Check the result by hand; the results above are from synthetic drawings.
- What you correct goes into a JSON file (`apply_corrections`), with the bays the reader cannot find. 39 entries made the plan of 50 tools right, 11 that of 31.
- `check_plan` compares the tools read with the fab spec: numbers left out, tool counts, types the routes need.

## Floor-plan images

`wafertwin.ingest.floorplan` reads an existing line from a floor-plan image
(`pip install wafertwin[image]`: NumPy and OpenCV). It reads a drawing made to
a simple convention: a cleanroom wall, a frame around each bay with the
bays' front (the AMHS side) at the bottom, and each tool as a filled
rectangle in its equipment type's colour. Text and thin lines are ignored.
The scale comes from `metres_per_px` or from the cleanroom's known width.
The result has the layout (in the `bay-grid` solver's coordinates), the
tool groups and the site; they take the place of `capacity.plan` and
`layout.generate`:

```python
from wafertwin.ingest.floorplan import Legend, read_floorplan

legend = Legend(tools={"LITHO": (200, 40, 160), "ETCH": (40, 170, 90)})
plan = read_floorplan("plan.png", legend, cleanroom_width_m=120, equipment=fab.equipment)
plan.issues  # tools in no bay, unknown colours, footprints that do not match, touching tools
events = sim.run(
    fab.products, fab.routes, plan.tool_groups, plan.layout, scenario, amhs.build_loop(plan.layout), fab.equipment
)
```

`render_floorplan` draws a layout to the same convention.

## CAD drawings (DXF)

CAD drawings are read from DXF (export DWG to DXF;
`pip install wafertwin[cad]`) by `wafertwin.ingest.cad.read_dxf`: each tool
is an insert of a block named after its equipment type (or mapped to one,
`blocks={"ASML_NXT": "LITHO"}`), whose extent is the footprint, with an `ID`
attribute for the tool's name; bays are closed polylines on layer `BAY`, the
cleanroom on `WALL`; units from `$INSUNITS`. Other blocks (doors, columns)
are skipped and listed in `issues`, as are tools whose block differs from
the catalogue footprint. `write_dxf` writes a layout that way. A drawing may
also carry the AMHS: rails as lines or polylines on `RAIL` (one way, in
drawing direction) or `RAIL2` (both ways), ports as points on `PORT` (in a
tool block, or within 0.5 m of a tool: its load port; else the nearest
bay's port) and stockers on `STOCKER`; `FloorPlan.amhs` is then the
network, ready for the simulator. `examples/minifab/floorplan.dxf` draws the
loop, a stocker and intrabay rails; read back, it gives the same rail
distances and the same simulation as the network it was drawn from.

## BIM models (IFC)

BIM models are read from IFC (IFC2X3, IFC4, IFC4X3; `pip install
wafertwin[cad]` brings ifcopenshell) by `wafertwin.ingest.ifc.read_ifc`:
tools are building element proxies, furnishing or distribution elements
(e.g. `IfcFlowTerminal`) whose `ObjectType`, or else type object name, is
the equipment type (or mapped to one, `types={"ASML_NXT": "LITHO"}`), with
`Tag` (else `Name`) as the tool's name; footprint and rotation come from the
body and its placement; bays are spaces named `BAY...`, the cleanroom the
space named `CLEANROOM` (else the largest other one). Units follow the
model. `write_ifc` writes a layout that way (IFC4, millimetres; the mini fab
is `examples/minifab/floorplan.ifc`), and it reads back exactly. The AMHS
comes from elements of any class whose `ObjectType` is `RAIL` (one way, in
point order) or `RAIL2` (both ways), each with an `Axis` polyline, and
`PORT` and `STOCKER` elements at their placement point. Ports go to tools or
bays as in DXF, and `FloorPlan.amhs` is the same network. `write_ifc(amhs=)`
writes rails, ports and stockers as `IfcTransportElement`. The mini fab's
model holds its interbay loop, a stocker and intrabay rails, and simulates
exactly as the network it was drawn from.

## Scanned line drawings

Plotted or scanned line drawings (black outlines, no colours) are read by
`wafertwin.ingest.scan.read_scan`. The regions closed outlines enclose nest:
the largest is the cleanroom, one holding tool-sized regions a bay, one
holding none a tool. A tool's type and name come from the tag written in it
(`LITHO-02`), read by OCR (`pip install wafertwin[ocr]`: RapidOCR on ONNX
Runtime, which downloads its models, ~30 MB, on first use; or pass any
`ocr` callable). OCR's usual confusions (0/O, 1/I) are undone and the type
is matched to the catalogue. Without a readable tag the type comes from the
footprints the outline fits; where several fit (ETCH and CVD in the mini
fab), `issues` says so. A skewed scan is straightened first; the mini fab,
turned 1.2°, blurred, JPEG-compressed and noisy, reads back to within
0.1 m with every tag right (`examples/minifab/floorplan_scan.png`,
`drawing.py --scan`).
`examples/minifab/drawing.py` reads `examples/minifab/floorplan.png` (the mini
fab, 20 px per metre), `floorplan.dxf` or `floorplan.ifc` and simulates it; edit the drawing
to move or add tools.
A rendered plan reads back exactly; after JPEG compression (quality 60),
blur and noise, positions are within one pixel.

### Hatching, dimension lines and symbols

A CAD drawing has more lines than outlines, and they cut the regions closed
outlines enclose. When a drawing holds anything else, `read_scan` therefore
looks for what should be there instead: rectangles of the catalogue's
footprints, the rectangle around them (the bay) and the one around all (the
cleanroom). Hatching, arcs and text are not long and axis-parallel, and
dash-dotted axes do not cover a side. Dimension lines do close rectangles;
they are told apart by being thinner than walls and by lying beside a smaller
rectangle that is complete without them. Hatching is then taken out of each
tool before its tag is read. `method="outlines"` or `"lines"` forces one
reader; the default, `"auto"`, tries the outlines first.

`render_scan(..., clutter=Clutter(...))` draws such drawings for testing. The
mini fab (14 tools, 8 bays, 40 px per metre), tools with the right name, bay and
place (within 0.3 m), in the clean drawing / in a turned, blurred, compressed
and noisy copy:

| Drawn besides outlines and tags | Closed outlines only | Now |
| --- | --- | --- |
| nothing | 14 / 14 | 14 / 14 |
| hatching at 45°, left out behind the tag | 1 / 1 | 14 / 14 |
| level hatching | 14 / 14 | 14 / 14 |
| hatching across the tag | 0 / 0 | 12 / 13 |
| dimension lines | 0 / 14 | 14 / 14 |
| axes and columns | 0 / 0 | 14 / 14 |
| doors | 14 / 14, cleanroom size wrong | 14 / 14 |
| sheet frame with title block | 0 / 0 | 14 / 14 |
| all of it | 0 / 0 | 14 / 14 |
| all of it, hatching across the tag | 0 / 0 | 12 / 14 |

In every row all 14 tools, all 8 bays and the cleanroom are now exactly where
they were drawn; what is missing are names. With all of it drawn, other hatch angles (30°,
60°, 90°) and spacings, axes every 4.5 m, 60 px per metre, and a scan turned
3° at JPEG quality 40 also give 14 of 14. Coarser drawings lose tags: 12 / 14
at 30 px per metre, 11 / 14 at 20 (one tool not found in the clean drawing).
A generated fab of 99 tools in 15 bays gives 97 / 95 named (closed outlines:
none), another of 51 tools 50 / 50; no bay and no tool was misplaced there.

What to check by hand:

- A tag read with less than 0.9 confidence, or with fewer figures than the
  others, is used but listed in `issues`. So is a type whose numbers do not run
  through (see below). Together they caught every wrong name in these drawings.
- Dimension lines as heavy as the walls: see below. The plan says so when it
  has taken such lines for dimension lines.
- The outline's extent must be about the catalogue footprint (15 % for rectangles, 4 % for other shapes, see below).
- These are synthetic drawings. For real ones see
  [On real drawings](#on-real-drawings).

### Tools that are not plain rectangles

In a drawing with nothing else, any closed outline is read by its extent. Among
hatching and dimension lines the reader also takes outlines with
corners missing: each side needs one stretch of at least half its length, and
what is missing must be closed off by other lines, at most a fifth of the
footprint per corner. That covers rounded and cut corners, a corner left out (an L) and a
narrower front (a T). Round tools, and outlines with a notch in the middle of a
side more than half its length, are not found.

`Clutter(outline=...)` draws them. Tools of the mini fab in their place, with all
the clutter above, in the clean drawing / in the scan:

| Outline | Before | Now |
| --- | --- | --- |
| rounded corners | 0 / 7 | 14 / 14 |
| corners cut off | 0 / 0 | 14 / 14 |
| one corner left out | 0 / 0 | 14 / 14 |
| narrower front | 0 / 0 | 14 / 14 |
| all kinds and plain ones mixed | 4 / 6 | 14 / 14 |

Mixed outlines on five generated fabs (51 to 99 tools): all 350 tools and all 72 bays
in their place, drawn and scanned, with 343 and 344 names right. With
dimension lines as heavy as the walls too, 348 and 349 tools are in their place,
and 326 and 323 names are right. Every wrong name and
every misplaced tool was listed in `issues`. One of
the five fabs (71 tools) was not used while the rules were made; the
misplaced tools are in it.

These counts need the tags: with lines that heavy, a tool and the strip to its dimension
line can have another type's footprint exactly, and only the tag tells. Without
OCR 2 to 8 tools per generated fab were taken for a neighbouring size.

### Dimension lines as heavy as the walls

Without the weight, a bay and its dimension line look like one larger bay. The
reader then goes by the rectangle that is left without the strip (up to 2 m wide). Where a
tool's edge lies on that line, it takes the strip off only if other bays have
theirs equally far out (or half of all bays the same one on the left or right), and otherwise leaves the bay and says so:

```text
8 of 8 bays have a line as heavy as their walls up to 2 m outside, taken for a dimension line
bay may be 1.00 m shorter at the back, check it, at x 12 m, y 5 m
```

With everything drawn (`Clutter(line_px=2)`), bays and tools in their place,
the same in the clean drawing and, within 0.1 m, in the scan (before: 92 tools
of the 99 in the scan):

| Fab | Bays before | Bays now | Tools before | Tools now |
| --- | --- | --- | --- | --- |
| mini fab | 6 of 8 | 8 of 8 | 14 of 14 | 14 of 14 |
| generated, 51 tools | 8 of 9 | 9 of 9 | 47 of 51 | 51 of 51 |
| generated, 99 tools | 12 of 15 | 15 of 15 | 93 of 99 | 99 of 99 |
| generated, 69 tools (*) | 11 of 12 | 12 of 12 | 67 of 69 | 69 of 69 |
| generated, 60 tools (*) | 17 of 20 | 20 of 20 | 57 of 60 | 60 of 60 |

(*) Not used while the rules were made; "now" also holds there with axes every
6.5 m and hatching at 35°.

In the mini fab both warned bays are right: an axis happens to run on from the
edge of a tool. A bay that really has a line along its whole side less than 2 m
inside its wall would be read too small; the first line above is the hint to check.

### On real drawings

A plotted or hand-drawn plan has names on the tools (`V.L.F. MASK ALIGN STATION`)
and no numbers, draws the tools in thinner and often broken lines, and has no outline
around the bays. `read_scan` reads such a plan from the text:

```python
plan = read_scan("plan.png", equipment, metres_per_px=0.0102, method="names")
```

- Ink is what is darker than the paper around it, so that thin grey lines stay.
- All text on the page is read, along x and along y, and compared with the
  types' `name` and id. Several types may share a name (benches of different sizes).
- A tool is the outline of a fitting footprint around a name, with each side inked at least half,
  or beside one (within 1 m, 60 %). Those beside it are listed in `issues`.
- Outlines without a name are **not** taken; `issues` gives their place and the types they
  may be. So are names without an outline.
- Where walls are drawn much heavier than tools, outlines as heavy as the walls
  are piers.
- Bays are not found: give them yourself. Tools get numbers in order, not from the drawing.

It needs OCR and `metres_per_px`. `method="auto"` turns to it when most of the tools found
have no tag.

Three plans published by the US National Bureau of Standards, now NIST, were tried. They
are not in the repository. Tools were measured by hand, the catalogue held their
sizes (25 and 40 types), and a tool counts as in place within 0.15 m.

| Drawing | Reader | In place | Also the right type | Tools reported |
| --- | --- | --- | --- | --- |
| A, 31 tools | before | 1 | 1 | 1 |
| A | now | 27 | 25 | 27 |
| B, 50 tools | before | 46 | 18 | 64 |
| B | now | 33 | 30 | 43 |

- **A** is figure 1 of
  [NBS SP 400-53](https://nvlpubs.nist.gov/nistpubs/Legacy/SP/nbsspecialpublication400-53.pdf)
  (1979), the plan the rules were made on.
- **B** is figure 1 of
  [NBSIR 85-3149](https://nvlpubs.nist.gov/nistpubs/Legacy/IR/nbsir85-3149.pdf) (1985), kept
  aside until the rules were fixed. Two small corrections came after the first look at it (a number alone is
  no name; how the walls' weight is taken); they changed its result by two tools or fewer. Its lines are heavy
  and whole: outlines alone found more tools there, but of the wrong type.
- On B, what a name inside says is mostly right (21 of 22), a name beside less
  (12 of 21), an outline without a name rarely (9 of 22). That is why the last are left out:
  17 tools are missing from the plan, and the list in `issues` holds 9 of them.
- With every catalogue footprint off by up to 5 or 10 %, 25 and 26 tools are in place on A, 35
  and 33 on B; right types 23 and 24, 33 and 27.
- Reading takes 15 s (A) and about a minute (B).

**Bays**: the layout in the CNST NanoFab's
[safety manual](https://www.nist.gov/document/cleanroomsafetymanualpdf), a clean
drawing without tools, is still read badly. Of its 12 process bays the 7 closed ones were found, 6 of
them about 18 pixels (a fifth) too wide, because an open door counts as wall. The 5 that
open onto the corridor were missed. Most of the 60 bays reported are doors.

## Checking by eye

A line in `issues` gives a place in metres. `draw_findings` shows it on the drawing:

```python
from wafertwin.ingest.floorplan import write_png
from wafertwin.ingest.overlay import draw_findings

plan = read_scan("plan.png", equipment, metres_per_px=0.02)
write_png(draw_findings("plan.png", plan), "findings.png")
```

![A drawing with the tools read in blue, one to check in orange, an outline and a name left over in magenta, and the numbered issues below](findings.png)

- **Blue**: tools without an issue. **Orange**: tools to check.
- **Magenta**: what is not in the plan: outlines without a name (dashed), names without an
  outline (underlined), other places (a cross).
- **Grey**, dashed: bays; orange when their size is in doubt.
- Each mark has an id (`PUMP-01`, `o1`), and the pale grid counts the image's pixels: both are
  for [corrections](#correcting-the-reading).
- The numbers in brackets are those of the list below, which is `plan.issues` counted from 1.
  Pass `issues=plan.issues + check_plan(plan, ...)` to list those of the next section too.

It works for `read_floorplan` and `read_scan`, also on a scan the reader had to turn
straight; DXF and IFC have no image. `drawing.py` writes it to `out-drawing/findings.png`.
The same is in `plan.marks` as data: each tool, bay and other place with its box and its issues.

How far the colours can be trusted, on the two real plans of
[On real drawings](#on-real-drawings) (place and type right, of all marked so):

| Drawing | Blue | Orange | Tools under a magenta mark | Tools with no mark |
| --- | --- | --- | --- | --- |
| A, 31 tools | 20 of 21 | 5 of 6 | 1 | 3 |
| B, 50 tools | 21 of 22 | 9 of 21 | 11 | 6 |

So most of the work is at the orange and magenta marks, but a tool can be missing without
any: compare the counts with your list (`check_plan`).

## Correcting the reading

Write what is wrong into a JSON file and apply it to the plan as read:

```python
from wafertwin.ingest.corrections import apply_corrections

plan = apply_corrections(read_scan("plan.png", equipment, metres_per_px=0.02), "corrections.json")
```

```json
{
  "reading": "e295b5a7",
  "ok": ["PUMP-01"],
  "remove": ["n1"],
  "tools": [
    {"of": "o1", "type": "PUMP"},
    {"of": "F2-01", "type": "F3", "id": "F3-07"},
    {"type": "ALIGN", "at_px": [700, 200], "turned": true}
  ],
  "bays": [
    {"id": "HOT", "around": ["F3-01", "F2-01", "B2-01"]},
    {"id": "LITHO", "box_px": [450, 50, 900, 560]}
  ],
  "room_px": [30, 30, 970, 570]
}
```

- `reading`: the code at the bottom of the picture (optional, but use it). When the reader finds something
  else, after an update or on a better scan, the old file is refused instead of changing the wrong tools.
- `ok`: looked at and right; the issues go. `remove`: tools, bays and marks to drop.
- `tools`: `of` an outline makes it a tool, `of` a tool changes it. Otherwise give its outline
  (`box_px`) or its centre (`at_px`, footprint from the catalogue, `turned` by 90°).
- `bays`: a box, or the one `around` some tools. This is how a real plan gets its bays.
  `of` a bay changes that one.
- `*` stands for any characters. In `remove`, `"o*"` leaves the outlines other entries use.
- Boxes are two opposite corners in the image as it is, also when it is turned.

Ids are always those of the plan as read, so keep the first picture and add entries one after
the other. Tools keep their ids; new ones and those of a new type get the next free number.
An id that is not there, an unknown type or a misspelt key is an error. Draw the
corrected plan with `draw_findings` to check it. DXF and IFC files are corrected in the CAD program.

On the two real plans, entries until every tool was in place with its type (made by a
script from the tools measured by hand, so without a person's mistakes):

| Drawing | As read | `ok` | `remove` | Type given | Box given | Corrected |
| --- | --- | --- | --- | --- | --- | --- |
| A | 25 of 31 | 5 | 0 | 3 | 3 | 31 of 31 |
| B | 30 of 50 | 9 | 10 | 12 | 8 | 50 of 50 |

To these come one or two patterns (`"o*"`, `"n*"`) for the marks left over. With five bays and the
room added by hand, plan B ran in the simulator.

## Checking the tools against the spec

A misread tag leaves one number out and gives another twice or beyond the
count. `read_scan` looks for that whenever it reads tags and adds a line to `issues`:

```text
3 IMPLANT tools but no IMPLANT-03; check IMPLANT-05 at x 74.5 m, y 2.5 m
```

That tag had been read at 0.99 confidence, so nothing else gave it away. It was the
only one of the 8 wrong names on the two generated fabs above that the
confidence and the number of figures had not shown. Drawings read without a mistake
got no such line.

`check_plan` compares any plan read from a drawing (image, DXF, IFC or scan)
with the spec; each argument is optional:

```python
from wafertwin.ingest.floorplan import check_plan

for line in check_plan(plan, tool_groups=fab.tool_groups, routes=fab.routes):
    print(line)  # CVD: 0 tools drawn, 2 in the spec
```

- `tool_groups`: the number of tools of each equipment type.
- `routes`: types a route needs and the drawing lacks.
- `tool_ids`: the line's full list of tools. It replaces the numbering check and is
  the surest one.

What the numbering cannot show: two tools whose tags were swapped, or a tool
read as the next number of another type (`tool_groups` shows that one). A line
that has given up tools has real gaps; it gets one line per type, which you can
ignore, or pass `tool_ids`.
