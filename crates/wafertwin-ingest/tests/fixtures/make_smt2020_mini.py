"""Writes smt2020_mini.xlsx: a tiny synthetic workbook in the SMT2020 layout
(sheet and column names as in SMT_2020_Model_Data_-_HVLM.xlsx; the numbers are
made up). Needs openpyxl: ``python make_smt2020_mini.py``.

The expected values are in ../smt2020.rs.
"""

from datetime import datetime, timedelta
from pathlib import Path

from openpyxl import Workbook

START = datetime(2018, 1, 1)

# rows as in the workbook
# fmt: off
SHEETS = {
    "Toolgroups": [
        ["AREA", "TOOLGROUP", "NUMBER OF TOOLS", "CASCADINGTOOL", "BACTHINGTOOL", "BATCHCRITERION",
         "BATCHING UNIT", "LOADINGTIME", "LT UNITS", "UNLOADINGTIME", "ULT UNITS", "TOOLGROUPLOCATION",
         "DISPATCHING", "Ranking 1", "Ranking 2", "Ranking 3"],
        ["Diffusion", "Diff_1", 2, None, "YES", "Same Product and Same Step", "Wafer", 1, "min", 1, "min", "Fab",
         "SuperHotLotFIRST_and_Reservation", "Highest Lotpriority", "Least Setuptime", "FIFO"],
        ["Etch", "Etch_1", 3, "YES", None, None, None, 0, "min", 0, "min", "Fab",
         "SuperHotLotFIRST_and_Reservation", "Highest Lotpriority", "Least Setuptime", "FIFO"],
        ["Litho", "Litho_1", 2, None, None, None, None, 1, "min", 1, "min", "Fab",
         "Setupavoidancerule", "Highest Lotpriority", "Least Setuptime", "FIFO"],
        ["Delay_1", "Delay_1", 50, None, None, None, None, 0, "min", 0, "min", "Delay",
         "SuperHotLotFIRST_and_Reservation", "Highest Lotpriority", "Least Setuptime", "FIFO"],
    ],
    "PM": [
        ["PM EVENT NAME", "PM EVENT VALID FOR TYPE", "TYPE NAME", "PM TYPE", "MTBeforePM", "MTBPM UNITS",
         "TTR DISTRIBUTION", "MEAN", "OFFSET", "TTR UNITS", "FIRST ONE AT DISTRIBUTION", "FOA", "FOA UNITS"],
        ["Etch_1_MN", "toolgroup", "Etch_1", "time based (calendar)", 30, "day", "uniform", 12, 2, "hr",
         "constant", 20, "day"],
        ["Litho_1_CNT", "toolgroup", "Litho_1", "counter based", 40, "lots", "constant", 30, 0, "min",
         None, None, None],
    ],
    "Breakdown": [
        ["DOWN EVENT NAME", "DOWN EVENT VALID FOR TYPE", "TYPE NAME", "DOWN TYPE", "TTF DISTRIBUTION", "MTTF",
         "MTTF UNITS", "TTR DISTRIBUTION", "MTTR", "MTTR UNITS", "FIRST ONE AT DISTRIBUTION", "FOA", "FOA UNITS"],
        ["BREAK_Etch", "area", "Etch", "time based (calendar)", "exponential", 10080, "min", "exponential", 60, "min",
         "exponential", 10080, "min"],
        ["BREAK_Litho", "area", "Litho", "time based (calendar)", "exponential", 7, "day", "exponential", 30, "min",
         "exponential", 10080, "min"],
        ["BREAK_Litho_1", "toolgroup", "Litho_1", "time based (calendar)", "exponential", 336, "hr", "exponential", 2,
         "hr", "exponential", 10080, "min"],
    ],
    "Route_A": [
        ["ROUTE", "STEP", "STEP DESCRIPTION", "AREA", "TOOLGROUP", "PROCESSING UNIT", "PROCESSINGTIME DISTRIBUTION",
         "MEAN", "OFFSET", "PT UNITS", "CASCADING INTERVAL", "C Units", "BATCH MINIMUM", "BATCH MAXIMUM", "SETUP",
         "WHEN", "SETUP DISTRIBUTION", "SETUP TIME", "OFFSET", "ST UNITS", "STEP FOR LTL DEDICATION",
         "REWORK PROBABILITY in %", "R UNIT", "STEP FOR REWORK", "PROCESSING PROBABILITY in % (Sampling)",
         "STEP FOR CRITICAL QUEUE TIME", "CQT", "CQTUNITS"],
        ["Route_A", "1", "001_Diffusion", "Diffusion", "Diff_1", "Batch", "uniform", 300, 15, "min", None, None,
         75, 100, None, None, None, None, None, None, None, None],
        ["Route_A", "2", "002_Etch", "Etch", "Etch_1", "Wafer", "uniform", 2, 0, "min", 0.5, "min", None, None,
         None, None, None, None, None, None, None, 2, "Lot", "9"],
        ["Route_A", "3", "003_Litho", "Litho", "Litho_1", "Wafer", "uniform", 1.5, 0, "min", None, None, None, None,
         "SU2", None, "constant", 15, None, "min", None, None, None, None, 100, "4", 2, "hr"],
        ["Route_A", "4", "004_Litho", "Litho", "Litho_1", "Lot", "uniform", 90, 0, "min", None, None, None, None,
         "SU1", "always", "constant", 10, None, "min", "3", 1.5, "Lot", "3", 40],
        ["Route_A", "5", "005_Delay", "Delay_1", "Delay_1", "Lot", "uniform", 2, 0, "hr", None, None, None, None,
         None, None, None, None, None, None, None, None, None, None, None, "4", 1, "day"],
    ],
    "Lotrelease": [
        ["PRODUCT NAME", "ROUTE NAME", "LOT NAME/TYPE", "PRIORITY", "SUPERHOTLOT", "WAFERS PER LOT", "START DATE",
         "RELEASE DISTRIBUTION", "RELEASE INTERVAL", "R UNITS", "LOTS PER RELEASE", "DUE DATE", "Release Scenario"],
        ["Product_A", "Route_A", "Regular_A", 10, "no", 25, START, "constant", 60, "min", 1,
         START + timedelta(days=10), None],
        ["Product_A", "Route_A", "Hot_A", 20, "no", 25, START, "exponential", 2, "day", 1, START + timedelta(days=2),
         None],
        ["Product_A", "Route_A", "SuperHot_A", 30, "yes", 25, START, "constant", 7, "day", 1,
         START + timedelta(days=1), None],
    ],
    "Setups": [
        ["SETUP GROUP NAME", "CURRENT SETUP", "NEW SETUP", "SETUP TIME", "ST UNITS", "MINMAL NUMBER OF RUNS"],
        [None, "SU2", "SU1", 7, "min", None],
        [None, "SU1", "SU2", 12, "min", 4],
        ["Litho_Gas", None, "SU9", 72, "min", 7],
    ],
    "Setup_Matrix_Litho_Gas": [
        [None, "Setup Matrix for Litho Gas"],
    ],
    "Transport": [
        ["FROM LOCATION", "TO LOCATION", "TRANSPORTTIME DISTRIBUTION", "MEAN", "OFFSET", "TT UNITS"],
        ["Fab", "Fab", "uniform", 7.5, 2.5, "min"],
    ],
}
# fmt: on


# the `_E` variant: engineering lots listed one by one on their own sheet, and a
# lot type without a release interval or listed lots
ENGINEERING = {
    "Lotrelease": SHEETS["Lotrelease"]
    + [
        ["Product_A", "Route_A", "Engineering_A", 10, "no", None, None, None, None, None, None, None, None],
        ["Product_A", "Route_A", "Ghost_A", 10, "no", None, None, None, None, None, None, None, None],
    ],
    "Lotrelease Engineering": [
        [
            "PRODUCT NAME",
            "ROUTE NAME",
            "LOT NAME/TYPE",
            "PRIORITY",
            "WAFERS PER LOT",
            "START DATE",
            "DUE DATE",
            "Release Scenario",
        ],
    ]
    + [
        [
            "Product_A",
            "Route_A",
            f"Engineering_A_{k + 1}",
            10,
            wafers,
            START + timedelta(hours=8 + 12 * k),
            START + timedelta(hours=8 + 12 * k, days=6),
            None,
        ]
        for k, wafers in enumerate([4, 6, 5, 5, 5])
    ],
    # LTL dedication given at the earlier step, pointing forward (as in the
    # published workbooks): step 3 -> 4 instead of 4 -> 3
    "Route_A": [
        row[:20] + [{"3": "4", "4": None}.get(row[1], row[20])] + row[21:] if len(row) > 20 else row
        for row in SHEETS["Route_A"]
    ],
}


def save(sheets: dict, name: str) -> None:
    wb = Workbook()
    wb.remove(wb.active)
    for sheet, rows in sheets.items():
        ws = wb.create_sheet(sheet)
        for row in rows:
            ws.append(row)
    out = Path(__file__).with_name(name)
    wb.save(out)
    print(f"wrote {out}")


def main() -> None:
    save(SHEETS, "smt2020_mini.xlsx")
    save(SHEETS | ENGINEERING, "smt2020_mini_e.xlsx")


if __name__ == "__main__":
    main()
