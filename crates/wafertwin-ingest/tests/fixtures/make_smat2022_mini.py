"""Writes smat2022_mini.xlsx: a tiny synthetic workbook in the SMAT2022 layout
(sheet and column names as in SMAT_2022_Model_Data_-_HVLM.xlsx; the fab is
made up) for the tool groups of smt2020_mini.xlsx. Needs openpyxl:
``python make_smat2022_mini.py``.

Millimetres. An interbay loop runs east along y = 0 and back west along
y = -3000; two intrabays A1 (x 5000-15000) and A2 (x 25000-35000) loop
north of it, entered from the interbay at their west side and left at their
east side. The expected values are in ../smat2022.rs.
"""

from pathlib import Path

from openpyxl import Workbook

# interbay nodes: west corner, A1 in/out, A2 in/out, east corner, and back
INTERBAY = {
    1: (0, 0),
    2: (5000, 0),
    3: (15000, 0),
    4: (25000, 0),
    5: (35000, 0),
    6: (40000, 0),
    7: (40000, -3000),
    8: (0, -3000),
}


# per intrabay: entry, north-west, north-east, exit
def intrabay(x0):
    return {1: (x0, 1000), 2: (x0, 12000), 3: (x0 + 10000, 12000), 4: (x0 + 10000, 1000)}


BAYS = {"A1": intrabay(5000), "A2": intrabay(25000)}

address = [["NAME", "FAB_NAME", "POSITION_X", "POSITION_Y", "ZCU_NAME", "ZCU_TYPE"]]
for n, (x, y) in INTERBAY.items():
    address.append([f"rn_InterBay1_{n}", "SMT", x, y, f"ZCU_I_{n}", "NONE"])
for bay, nodes in BAYS.items():
    for n, (x, y) in nodes.items():
        address.append([f"rn_{bay}_{n}", "SMT", x, y, f"ZCU_{bay}_1", "STOP" if n == 1 else "NONE"])

rail = [["NAME", "FAB_NAME", "BAY_NAME", "FROM_NODE", "TO_NODE", "MAX_SPEED", "CURVE"]]
loop = [1, 2, 3, 4, 5, 6, 7, 8, 1]
for a, b in zip(loop, loop[1:], strict=False):
    rail.append([f"rl_InterBay1_{a}_{b}", "SMT", "InterBay1", f"rn_InterBay1_{a}", f"rn_InterBay1_{b}", 5, 0])
for bay, (entry, exit_) in {"A1": (2, 3), "A2": (4, 5)}.items():
    rail.append([f"rl_InterBay1_{entry}_{bay}_1", "SMT", bay, f"rn_InterBay1_{entry}", f"rn_{bay}_1", 1, 1])
    for a, b in [(1, 2), (2, 3), (3, 4)]:
        rail.append([f"rl_{bay}_{a}_{b}", "SMT", bay, f"rn_{bay}_{a}", f"rn_{bay}_{b}", 5, 0])
    rail.append([f"rl_{bay}_4_InterBay1_{exit_}", "SMT", bay, f"rn_{bay}_4", f"rn_InterBay1_{exit_}", 1, 1])

bay = [
    ["NAME", "FAB_NAME", "TYPE", "RETICLE", "NEIGHBOR_BAY"],
    ["A1", "SMT", "INTRABAY", 0, "A2"],
    ["A2", "SMT", "INTRABAY", 0, "A1"],
    ["InterBay1", "SMT", "INTERBAY", 0, "A1,A2"],
]

# (name, group, bay, x, y); tools west of their bay's north-going rail
TOOLS = [
    ("DIF01", "Diff_1", "A1", 3500, 3000),
    ("DIF02", "Diff_1", "A1", 3500, 6000),
    ("ETC01", "Etch_1", "A1", 3500, 9000),
    ("ETC02", "Etch_1", "A1", 6500, 9000),
    ("ETC03", "Etch_1", "A2", 23500, 3000),
    ("LIT01", "Litho_1", "A2", 23500, 6000),
    ("LIT02", "Litho_1", "A2", 23500, 9000),
]
equipment = [["NAME", "TOOL_GROUP", "BAY", "WIDTH", "HEIGHT", "POSITION_X", "POSITION_Y"]]
for name, group, b, x, y in TOOLS:
    equipment.append([name, group, b, 2000, 2500, x, y])
equipment += [
    ["STOCKER_A1", "STOCKER", "A1", 2500, 2500, 16500, 6000],
    ["STOCKER_A2", "STOCKER", "A2", 2500, 2500, 36500, 6000],
    ["COMMIT1", "COMMIT", "InterBay1", 2000, 2000, 20000, -4500],
    ["COMPLETE1", "COMPLETE", "InterBay1", 2000, 2000, 22000, -4500],
]

port = [["NAME", "FAB_NAME", "PORT_TYPE", "EQP_NAME", "RAILLINE_NAME", "DISTANCE"]]
for name, _, b, _, y in TOOLS:
    on = f"rl_{b}_1_2"  # the bay's north-going rail, from y = 1000
    port.append([f"{name}_Port1", "SMT", "EQPPort", name, on, y - 1000])
    port.append([f"{name}_Port2", "SMT", "EQPPort", name, on, y - 500])
for b in BAYS:
    port.append([f"STOCKER_{b}_INPORT", "SMT", "EQPPort", f"STOCKER_{b}", f"rl_{b}_3_4", 4000])
    port.append([f"STOCKER_{b}_OUTPORT", "SMT", "EQPPort", f"STOCKER_{b}", f"rl_{b}_3_4", 7000])
    port.append([f"{b}_LSTB_1_Port", "SMT", "LSTB", ",", f"rl_{b}_2_3", 5000])
port.append(["COMMIT1_Port", "SMT", "COMMIT", "COMMIT1", "rl_InterBay1_7_8", 20000])
port.append(["COMPLETE1_Port", "SMT", "COMPLETE", "COMPLETE1", "rl_InterBay1_7_8", 18000])

port_type = [
    ["NAME", "SIZE", "INOUT_TYPE"],
    ["COMMIT", 314, "OUT"],
    ["COMPLETE", 314, "IN"],
    ["EQPPort", 314, "BOTH"],
    ["LSTB", 314, "BOTH"],
]
vehicle_type = [
    ["NAME", "SIZE", "MAX_SPEED", "ACCELERATION", "DECELERATION", "MIN_DISTANCE"],
    ["OHTV0", 784, 4000, 2000, 3500, 125],
]
vehicle = [["NAME", "FAB_NAME", "TYPE", "RAILLINE_NAME", "DISTANCE"]]
for k in range(3):
    vehicle.append([f"SMT_oht_{k}", "SMT", "OHTV0", "rl_InterBay1_7_8", 1000 + 5000 * k])
zcu = [["NAME", "FAB_NAME"]] + [[z, "SMT"] for z in sorted({r[4] for r in address[1:]})]

SHEETS = {
    "Address": address,
    "ZCU": zcu,
    "Rail": rail,
    "Bay": bay,
    "Equipment": equipment,
    "PortType": port_type,
    "Port": port,
    "VehicleType": vehicle_type,
    "Vehicle": vehicle,
}

wb = Workbook()
wb.remove(wb.active)
for name, rows in SHEETS.items():
    ws = wb.create_sheet(name)
    for row in rows:
        ws.append(row)
wb.save(Path(__file__).with_name("smat2022_mini.xlsx"))
