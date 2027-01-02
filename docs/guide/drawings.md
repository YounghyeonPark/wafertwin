# Lines from drawings

Reading an existing line from an image, a DXF or IFC file, or a scan.

## In short

**Use it when:** The line exists and you have its floor plan.

```bash
python examples/minifab/drawing.py
```

- Images in a simple colour convention, DXF, IFC and scanned line drawings are read; DXF and IFC may carry the AMHS too.
- What a reader is unsure of is listed in `issues`: look there before you simulate.
- Drawings with hatching, symbols and dimension lines are not read yet.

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
blur and noise, positions are within one pixel. Scanned CAD drawings with
hatching, symbols and dimension lines need more than this convention; that
is the next step.
