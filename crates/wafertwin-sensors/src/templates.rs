//! Built-in sensor sets per equipment class.
//!
//! The numbers are illustrative placeholders for synthetic data, not vendor
//! specifications. Override them per equipment type in the fab spec
//! (`EquipmentType::sensors`) with values from the real tool design.

use std::collections::BTreeMap;

use wafertwin_core::SensorSpec;

/// Names of the built-in templates, sorted.
pub const NAMES: [&str; 9] = ["cmp", "cvd", "etch", "furnace", "generic", "implant", "litho", "metrology", "wet"];

const BOTH: &[&str] = &["PROD", "IDLE"];
const PROD_ONLY: &[&str] = &["PROD"];

/// Optional arguments of a template sensor, with the Python defaults.
struct Opt {
    drift: f64,
    lo: Option<f64>,
    hi: Option<f64>,
    drift_states: &'static [&'static str],
    tau: f64,
    /// tool-to-tool offset spread; one noise sigma when `None`
    offset: Option<f64>,
    gain: f64,
}

const D: Opt = Opt { drift: 0.0, lo: None, hi: None, drift_states: BOTH, tau: 0.3, offset: None, gain: 0.0 };

fn s(id: &str, name: &str, unit: &str, level: [(&str, f64); 3], noise: f64, o: Opt) -> SensorSpec {
    {
        let mut v_ = SensorSpec::default();
        v_.id = id.into();
        v_.name = name.into();
        v_.unit = unit.into();
        v_.level = level.iter().map(|(k, v)| ((*k).to_string(), *v)).collect::<BTreeMap<_, _>>();
        v_.noise_std = noise;
        v_.drift_to_failure = o.drift;
        v_.drift_states = o.drift_states.iter().map(|s| (*s).to_string()).collect();
        v_.low_limit = o.lo;
        v_.high_limit = o.hi;
        v_.period_min = None;
        v_.tool_offset_std = o.offset.unwrap_or(noise);
        v_.tool_gain_std = o.gain;
        v_.time_constant_min = o.tau;
        v_.aging_per_day = 0.0;
        v_.fault = None;
        v_
    }
}

fn lv(idle: f64, prod: f64, down: f64) -> [(&'static str, f64); 3] {
    [("IDLE", idle), ("PROD", prod), ("DOWN", down)]
}

/// The sensors of a built-in template, or `None` for an unknown name.
pub fn template(name: &str) -> Option<Vec<SensorSpec>> {
    Some(match name {
        "furnace" => vec![
            s(
                "tube_temp",
                "Tube temperature",
                "degC",
                lv(600.0, 1000.0, 200.0),
                1.5,
                Opt { lo: Some(590.0), hi: Some(1010.0), tau: 8.0, ..D },
            ),
            s("heater_power", "Heater power", "kW", lv(18.0, 42.0, 0.0), 0.6, Opt { drift: 9.0, hi: Some(48.0), ..D }),
            s(
                "o2_flow",
                "O2 flow",
                "sccm",
                lv(0.0, 5000.0, 0.0),
                20.0,
                Opt { drift_states: PROD_ONLY, gain: 0.004, ..D },
            ),
            s(
                "exhaust_pressure",
                "Exhaust pressure",
                "Pa",
                lv(-58.0, -60.0, 0.0),
                1.0,
                Opt { drift: 15.0, hi: Some(-50.0), ..D },
            ),
        ],
        "litho" => vec![
            s(
                "stage_temp",
                "Wafer stage temperature",
                "degC",
                lv(22.0, 22.0, 22.5),
                0.01,
                Opt { drift: 0.08, hi: Some(22.05), tau: 3.0, ..D },
            ),
            s(
                "laser_energy",
                "Laser pulse energy",
                "mJ",
                lv(0.0, 10.0, 0.0),
                0.05,
                Opt { drift: -1.2, lo: Some(9.2), drift_states: PROD_ONLY, ..D },
            ),
            s(
                "overlay",
                "Overlay error (3 sigma)",
                "nm",
                lv(0.0, 2.5, 0.0),
                0.2,
                Opt { drift: 2.0, hi: Some(4.0), drift_states: PROD_ONLY, ..D },
            ),
        ],
        "etch" => vec![
            s(
                "chamber_pressure",
                "Chamber pressure",
                "mTorr",
                lv(1.0, 30.0, 760000.0),
                0.4,
                Opt { drift: 4.0, hi: Some(33.0), drift_states: PROD_ONLY, ..D },
            ),
            s("rf_forward", "RF forward power", "W", lv(0.0, 1500.0, 0.0), 5.0, Opt { gain: 0.004, ..D }),
            s(
                "rf_reflected",
                "RF reflected power",
                "W",
                lv(0.0, 15.0, 0.0),
                2.0,
                Opt { drift: 40.0, hi: Some(45.0), drift_states: PROD_ONLY, ..D },
            ),
            s(
                "he_backside_flow",
                "He backside flow",
                "sccm",
                lv(0.0, 10.0, 0.0),
                0.3,
                Opt { drift: 6.0, hi: Some(14.0), drift_states: PROD_ONLY, ..D },
            ),
            s(
                "chuck_temp",
                "ESC temperature",
                "degC",
                lv(40.0, 45.0, 25.0),
                0.3,
                Opt { drift: 6.0, hi: Some(49.0), tau: 2.0, ..D },
            ),
        ],
        "implant" => vec![
            s(
                "beam_current",
                "Beam current",
                "mA",
                lv(0.0, 5.0, 0.0),
                0.05,
                Opt { drift: -1.5, lo: Some(4.2), drift_states: PROD_ONLY, ..D },
            ),
            s(
                "vacuum",
                "End-station vacuum",
                "uTorr",
                lv(0.5, 1.0, 760000.0),
                0.05,
                Opt { drift: 3.0, hi: Some(2.5), ..D },
            ),
            s(
                "extraction_voltage",
                "Extraction voltage",
                "kV",
                lv(0.0, 80.0, 0.0),
                0.2,
                Opt { drift_states: PROD_ONLY, ..D },
            ),
        ],
        "wet" => vec![
            s(
                "bath_temp",
                "Bath temperature",
                "degC",
                lv(70.0, 70.0, 30.0),
                0.3,
                Opt { drift: -5.0, lo: Some(67.0), tau: 3.0, ..D },
            ),
            s(
                "chem_concentration",
                "Chemical concentration",
                "%",
                lv(5.0, 5.0, 0.0),
                0.05,
                Opt { drift: -0.8, lo: Some(4.5), ..D },
            ),
            s(
                "recirc_flow",
                "Recirculation flow",
                "L/min",
                lv(20.0, 20.0, 0.0),
                0.4,
                Opt { drift: -6.0, lo: Some(16.0), ..D },
            ),
        ],
        "cvd" => vec![
            s(
                "chamber_pressure",
                "Chamber pressure",
                "Torr",
                lv(0.01, 5.0, 760.0),
                0.05,
                Opt { drift: 0.8, hi: Some(5.6), drift_states: PROD_ONLY, ..D },
            ),
            s(
                "heater_temp",
                "Heater temperature",
                "degC",
                lv(350.0, 400.0, 25.0),
                0.8,
                Opt { drift: -12.0, lo: Some(390.0), drift_states: PROD_ONLY, tau: 4.0, ..D },
            ),
            s("rf_power", "RF power", "W", lv(0.0, 800.0, 0.0), 4.0, Opt { gain: 0.004, ..D }),
            s(
                "precursor_flow",
                "Precursor flow",
                "sccm",
                lv(0.0, 200.0, 0.0),
                1.5,
                Opt { drift_states: PROD_ONLY, gain: 0.004, ..D },
            ),
        ],
        "cmp" => vec![
            s(
                "platen_current",
                "Platen motor current",
                "A",
                lv(2.0, 12.0, 0.0),
                0.3,
                Opt { drift: 4.0, hi: Some(15.0), drift_states: PROD_ONLY, ..D },
            ),
            s(
                "vibration",
                "Spindle vibration (RMS)",
                "mm/s",
                lv(0.5, 2.0, 0.0),
                0.15,
                Opt { drift: 3.0, hi: Some(4.0), ..D },
            ),
            s(
                "slurry_flow",
                "Slurry flow",
                "mL/min",
                lv(0.0, 200.0, 0.0),
                3.0,
                Opt { drift: -40.0, lo: Some(170.0), drift_states: PROD_ONLY, gain: 0.004, ..D },
            ),
            s(
                "pad_temp",
                "Pad temperature",
                "degC",
                lv(25.0, 40.0, 22.0),
                0.5,
                Opt { drift: 8.0, hi: Some(46.0), drift_states: PROD_ONLY, tau: 2.0, ..D },
            ),
        ],
        "metrology" => vec![
            s(
                "lamp_intensity",
                "Lamp intensity",
                "%",
                lv(100.0, 100.0, 0.0),
                0.3,
                Opt { drift: -12.0, lo: Some(92.0), ..D },
            ),
            s(
                "stage_vibration",
                "Stage vibration (RMS)",
                "um",
                lv(0.05, 0.08, 0.0),
                0.005,
                Opt { drift: 0.05, hi: Some(0.12), ..D },
            ),
        ],
        "generic" => vec![
            s(
                "motor_current",
                "Main motor current",
                "A",
                lv(1.0, 8.0, 0.0),
                0.2,
                Opt { drift: 3.0, hi: Some(10.5), drift_states: PROD_ONLY, ..D },
            ),
            s("vibration", "Vibration (RMS)", "mm/s", lv(0.4, 1.5, 0.0), 0.1, Opt { drift: 2.5, hi: Some(3.5), ..D }),
        ],
        _ => return None,
    })
}
