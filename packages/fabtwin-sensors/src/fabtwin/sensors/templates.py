"""Built-in sensor sets per equipment class.

The numbers are illustrative placeholders for synthetic data, not vendor
specifications. Override them per equipment type in the fab spec
(``EquipmentType.sensors``) with values from the real tool design.
"""

from __future__ import annotations

from fabtwin.core import SensorSpec


def _s(
    id_,
    name,
    unit,
    level,
    noise,
    drift=0.0,
    lo=None,
    hi=None,
    drift_states=("PROD", "IDLE"),
    tau=0.3,
    offset=None,
    gain=0.0,
) -> SensorSpec:
    """``offset`` (tool-to-tool spread) defaults to one noise sigma; ``gain`` is the relative gain spread."""
    return SensorSpec(
        id=id_,
        name=name,
        unit=unit,
        level=level,
        noise_std=noise,
        drift_to_failure=drift,
        low_limit=lo,
        high_limit=hi,
        drift_states=list(drift_states),
        tool_offset_std=noise if offset is None else offset,
        tool_gain_std=gain,
        time_constant_min=tau,
    )


PROD_ONLY = ("PROD",)

TEMPLATES: dict[str, list[SensorSpec]] = {
    "furnace": [
        _s(
            "tube_temp",
            "Tube temperature",
            "degC",
            {"IDLE": 600, "PROD": 1000, "DOWN": 200},
            1.5,
            lo=590,
            hi=1010,
            tau=8,
        ),
        _s("heater_power", "Heater power", "kW", {"IDLE": 18, "PROD": 42, "DOWN": 0}, 0.6, drift=9, hi=48),
        _s("o2_flow", "O2 flow", "sccm", {"IDLE": 0, "PROD": 5000, "DOWN": 0}, 20, drift_states=PROD_ONLY, gain=0.004),
        _s("exhaust_pressure", "Exhaust pressure", "Pa", {"IDLE": -58, "PROD": -60, "DOWN": 0}, 1.0, drift=15, hi=-50),
    ],
    "litho": [
        _s(
            "stage_temp",
            "Wafer stage temperature",
            "degC",
            {"IDLE": 22.0, "PROD": 22.0, "DOWN": 22.5},
            0.01,
            drift=0.08,
            hi=22.05,
            tau=3,
        ),
        _s(
            "laser_energy",
            "Laser pulse energy",
            "mJ",
            {"IDLE": 0, "PROD": 10.0, "DOWN": 0},
            0.05,
            drift=-1.2,
            lo=9.2,
            drift_states=PROD_ONLY,
        ),
        _s(
            "overlay",
            "Overlay error (3 sigma)",
            "nm",
            {"IDLE": 0, "PROD": 2.5, "DOWN": 0},
            0.2,
            drift=2.0,
            hi=4.0,
            drift_states=PROD_ONLY,
        ),
    ],
    "etch": [
        _s(
            "chamber_pressure",
            "Chamber pressure",
            "mTorr",
            {"IDLE": 1, "PROD": 30, "DOWN": 760000},
            0.4,
            drift=4,
            hi=33,
            drift_states=PROD_ONLY,
        ),
        _s("rf_forward", "RF forward power", "W", {"IDLE": 0, "PROD": 1500, "DOWN": 0}, 5, gain=0.004),
        _s(
            "rf_reflected",
            "RF reflected power",
            "W",
            {"IDLE": 0, "PROD": 15, "DOWN": 0},
            2,
            drift=40,
            hi=45,
            drift_states=PROD_ONLY,
        ),
        _s(
            "he_backside_flow",
            "He backside flow",
            "sccm",
            {"IDLE": 0, "PROD": 10, "DOWN": 0},
            0.3,
            drift=6,
            hi=14,
            drift_states=PROD_ONLY,
        ),
        _s("chuck_temp", "ESC temperature", "degC", {"IDLE": 40, "PROD": 45, "DOWN": 25}, 0.3, drift=6, hi=49, tau=2),
    ],
    "implant": [
        _s(
            "beam_current",
            "Beam current",
            "mA",
            {"IDLE": 0, "PROD": 5.0, "DOWN": 0},
            0.05,
            drift=-1.5,
            lo=4.2,
            drift_states=PROD_ONLY,
        ),
        _s("vacuum", "End-station vacuum", "uTorr", {"IDLE": 0.5, "PROD": 1.0, "DOWN": 760000}, 0.05, drift=3, hi=2.5),
        _s(
            "extraction_voltage",
            "Extraction voltage",
            "kV",
            {"IDLE": 0, "PROD": 80, "DOWN": 0},
            0.2,
            drift_states=PROD_ONLY,
        ),
    ],
    "wet": [
        _s("bath_temp", "Bath temperature", "degC", {"IDLE": 70, "PROD": 70, "DOWN": 30}, 0.3, drift=-5, lo=67, tau=3),
        _s(
            "chem_concentration",
            "Chemical concentration",
            "%",
            {"IDLE": 5.0, "PROD": 5.0, "DOWN": 0},
            0.05,
            drift=-0.8,
            lo=4.5,
        ),
        _s("recirc_flow", "Recirculation flow", "L/min", {"IDLE": 20, "PROD": 20, "DOWN": 0}, 0.4, drift=-6, lo=16),
    ],
    "cvd": [
        _s(
            "chamber_pressure",
            "Chamber pressure",
            "Torr",
            {"IDLE": 0.01, "PROD": 5.0, "DOWN": 760},
            0.05,
            drift=0.8,
            hi=5.6,
            drift_states=PROD_ONLY,
        ),
        _s(
            "heater_temp",
            "Heater temperature",
            "degC",
            {"IDLE": 350, "PROD": 400, "DOWN": 25},
            0.8,
            drift=-12,
            lo=390,
            drift_states=PROD_ONLY,
            tau=4,
        ),
        _s("rf_power", "RF power", "W", {"IDLE": 0, "PROD": 800, "DOWN": 0}, 4, gain=0.004),
        _s(
            "precursor_flow",
            "Precursor flow",
            "sccm",
            {"IDLE": 0, "PROD": 200, "DOWN": 0},
            1.5,
            drift_states=PROD_ONLY,
            gain=0.004,
        ),
    ],
    "cmp": [
        _s(
            "platen_current",
            "Platen motor current",
            "A",
            {"IDLE": 2, "PROD": 12, "DOWN": 0},
            0.3,
            drift=4,
            hi=15,
            drift_states=PROD_ONLY,
        ),
        _s(
            "vibration", "Spindle vibration (RMS)", "mm/s", {"IDLE": 0.5, "PROD": 2.0, "DOWN": 0}, 0.15, drift=3, hi=4.0
        ),
        _s(
            "slurry_flow",
            "Slurry flow",
            "mL/min",
            {"IDLE": 0, "PROD": 200, "DOWN": 0},
            3,
            drift=-40,
            lo=170,
            drift_states=PROD_ONLY,
            gain=0.004,
        ),
        _s(
            "pad_temp",
            "Pad temperature",
            "degC",
            {"IDLE": 25, "PROD": 40, "DOWN": 22},
            0.5,
            drift=8,
            hi=46,
            drift_states=PROD_ONLY,
            tau=2,
        ),
    ],
    "metrology": [
        _s("lamp_intensity", "Lamp intensity", "%", {"IDLE": 100, "PROD": 100, "DOWN": 0}, 0.3, drift=-12, lo=92),
        _s(
            "stage_vibration",
            "Stage vibration (RMS)",
            "um",
            {"IDLE": 0.05, "PROD": 0.08, "DOWN": 0},
            0.005,
            drift=0.05,
            hi=0.12,
        ),
    ],
    "generic": [
        _s(
            "motor_current",
            "Main motor current",
            "A",
            {"IDLE": 1, "PROD": 8, "DOWN": 0},
            0.2,
            drift=3,
            hi=10.5,
            drift_states=PROD_ONLY,
        ),
        _s("vibration", "Vibration (RMS)", "mm/s", {"IDLE": 0.4, "PROD": 1.5, "DOWN": 0}, 0.1, drift=2.5, hi=3.5),
    ],
}
