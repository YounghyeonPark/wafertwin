"""From a floor-plan drawing to a simulation: tools, bays and the cleanroom are
read from an image, a DXF or an IFC model instead of being planned
(``capacity.plan`` and ``layout.generate``). Images need the ``image`` extra
(NumPy, OpenCV), DXF and IFC the ``cad`` extra (ezdxf, ifcopenshell).

uv run python examples/minifab/drawing.py                  # reads examples/minifab/floorplan.png
uv run python examples/minifab/drawing.py examples/minifab/floorplan.dxf
uv run python examples/minifab/drawing.py examples/minifab/floorplan.ifc    # BIM model
uv run python examples/minifab/drawing.py --scan examples/minifab/floorplan_scan.png   # line drawing, OCR tags
uv run python examples/minifab/drawing.py my_plan.png      # your drawing, same legend
uv run python examples/minifab/drawing.py --render         # redraws the four drawings from the planned layout

Image convention: a black cleanroom wall, a blue frame around each bay
(front, the AMHS side, at the bottom), each tool a filled rectangle in its
type's colour from LEGEND, 20 px per metre. DXF convention: one block per
equipment type with an ID attribute, bays on layer BAY, the wall on WALL
(see ``wafertwin.ingest.cad``); floorplan.dxf also draws the AMHS: the
interbay loop, a stocker and intrabay rails to every tool's load port. IFC
convention: tools as building element proxies typed by equipment type, bays
and the cleanroom as spaces (see ``wafertwin.ingest.ifc``). Scan convention: black outlines, each tool's
id written inside it, 40 px per metre (see ``wafertwin.ingest.scan``; OCR
needs the ``ocr`` extra, without it types come from the footprints). Writes out-drawing/ (layout.json,
tool_groups.json, kpis.json, scene.json for the viewer, and for an image
findings.png: what was read, drawn over it, with the numbered issues).
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

HERE = Path(__file__).parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT / "python"))  # run from source; the engine must be built (pip install .)

from wafertwin import amhs, analytics, capacity, ingest, layout, sim  # noqa: E402
from wafertwin.core import Scenario  # noqa: E402
from wafertwin.ingest.cad import read_dxf, write_dxf  # noqa: E402
from wafertwin.ingest.floorplan import Legend, check_plan, read_floorplan, render_floorplan, write_png  # noqa: E402
from wafertwin.ingest.ifc import read_ifc, write_ifc  # noqa: E402
from wafertwin.ingest.overlay import draw_findings  # noqa: E402
from wafertwin.ingest.scan import read_scan, render_scan  # noqa: E402
from wafertwin.viewer import WebViewer  # noqa: E402

LEGEND = Legend(
    tools={
        "FURNACE": (230, 120, 40),
        "LITHO": (200, 40, 160),
        "ETCH": (40, 170, 90),
        "IMPLANT": (150, 90, 40),
        "WET": (60, 190, 210),
        "CVD": (130, 130, 30),
        "CMP": (210, 60, 60),
        "METRO": (110, 80, 200),
    }
)
PX_PER_M = 20.0
SCAN_PX_PER_M = 40.0


def main(
    drawing: Path = HERE / "floorplan.png",
    out: Path = HERE / "out-drawing",
    horizon_h: float = 24 * 14,
    scan: bool = False,
) -> None:
    fab = ingest.load(HERE / "fabspec.json")
    if scan:
        plan = read_scan(drawing, fab.equipment, metres_per_px=1 / SCAN_PX_PER_M, site_id=fab.site.id)
    elif drawing.suffix.lower() == ".dxf":
        plan = read_dxf(drawing, equipment=fab.equipment, site_id=fab.site.id)
    elif drawing.suffix.lower() == ".ifc":
        plan = read_ifc(drawing, equipment=fab.equipment, site_id=fab.site.id)
    else:
        plan = read_floorplan(drawing, LEGEND, metres_per_px=1 / PX_PER_M, equipment=fab.equipment, site_id=fab.site.id)
    issues = plan.issues + [i for i in check_plan(plan, routes=fab.routes) if i not in plan.issues]
    for n, issue in enumerate(issues, start=1):
        print(f"drawing issue {n}:", issue)
    out.mkdir(parents=True, exist_ok=True)
    if plan.image_px:
        write_png(draw_findings(drawing, plan, issues=issues), out / "findings.png")
    planned = {g.id: g.count for g in capacity.plan(fab.products, fab.routes, fab.equipment, target_utilization=0.85)}
    print(
        f"cleanroom {plan.site.cleanroom_width_m:g} x {plan.site.cleanroom_length_m:g} m, {len(plan.layout.bays)} bays"
    )
    for g in plan.tool_groups:
        note = "" if planned.get(g.id) == g.count else f" (capacity plan: {planned.get(g.id, 0)})"
        print(f"  {g.id}: {g.count} tool{'s' if g.count > 1 else ''}{note}")

    # the DXF and IFC draw the AMHS (interbay loop, a stocker, intrabay rails); the others get the built-in loop
    rails = plan.amhs or amhs.build_loop(plan.layout)
    print(f"amhs: {'drawn' if plan.amhs else 'built-in loop'}, {len(rails.nodes)} nodes, {len(rails.edges)} edges")
    scenario = Scenario(id="drawing", horizon_h=horizon_h)
    events = sim.run(fab.products, fab.routes, plan.tool_groups, plan.layout, scenario, rails, fab.equipment)
    kpis = analytics.compute(events, {p.tool_id: p.tool_group for p in plan.layout.placements})
    print(f"lots shipped {kpis.lots_shipped}, mean cycle time {kpis.mean_cycle_time_h:.2f} h")

    (out / "layout.json").write_text(plan.layout.model_dump_json(indent=2))
    (out / "tool_groups.json").write_text(json.dumps([g.model_dump() for g in plan.tool_groups], indent=2))
    (out / "kpis.json").write_text(kpis.model_dump_json(indent=2))
    WebViewer().export(plan.layout, events, out, fab.equipment, rails)
    print(f"wrote {out}")


def render(path: Path = HERE / "floorplan.png") -> None:
    fab = ingest.load(HERE / "fabspec.json")
    groups = capacity.plan(fab.products, fab.routes, fab.equipment, target_utilization=0.85)
    line = layout.generate(groups, fab.site, equipment=fab.equipment)
    write_png(render_floorplan(line, fab.equipment, LEGEND, site=fab.site, px_per_m=PX_PER_M), path)
    stocker = min(b.x_m + b.width_m / 2 for b in line.bays) - 5.0
    rails, _ = amhs.add_intrabay(
        amhs.add_stocker(amhs.build_loop(line), "STOCKER", stocker), line, groups, fab.equipment
    )
    write_dxf(line, fab.equipment, path.with_suffix(".dxf"), site=fab.site, amhs=rails)
    write_ifc(line, fab.equipment, path.with_suffix(".ifc"), site=fab.site, amhs=rails)
    scan = path.with_name(path.stem + "_scan.png")
    write_png(render_scan(line, fab.equipment, site=fab.site, px_per_m=SCAN_PX_PER_M), scan)
    print(f"wrote {path}, {path.with_suffix('.dxf')}, {path.with_suffix('.ifc')} and {scan}")


if __name__ == "__main__":
    args = sys.argv[1:]
    if args == ["--render"]:
        render()
    elif args[:1] == ["--scan"]:
        main(Path(args[1]) if len(args) > 1 else HERE / "floorplan_scan.png", scan=True)
    else:
        main(Path(args[0])) if args else main()
