//! `wafertwin run SPEC [--out DIR] [--horizon-h H] [--seed N] [--no-failures]
//! [--sensor-period-min M] [--target-utilization U] [--layout LAYOUT.json]
//! [--format text|parquet] [--scene-hours H] [--vehicles N] [--rail-blocking M] [--stocker] [--intrabay]`
//!
//! `wafertwin schema [--out DIR] [--check]`
//!
//! `wafertwin import WORKBOOK.xlsx [--out SPEC.json]`

use std::path::PathBuf;
use std::process::ExitCode;

use wafertwin_cli::{Format, Options, report, run_example};

const USAGE: &str = "usage: wafertwin run SPEC [--out DIR] [--horizon-h H] [--seed N] [--no-failures]
                   [--sensor-period-min M] [--target-utilization U] [--layout LAYOUT.json]
                   [--format text|parquet] [--scene-hours H] [--vehicles N] [--rail-blocking M] [--stocker] [--intrabay]

Runs requirements -> capacity -> layout -> AMHS -> simulation -> sensors -> KPIs -> 3D
for the fab spec SPEC and writes the outputs into DIR (default: SPEC's folder/out).
SPEC is a fab spec (.json) or an SMT2020 workbook (.xlsx). Tool groups fixed in
the spec replace the capacity plan.
--layout uses a given layout (e.g. the Python reference's) instead of solving one.
--format parquet writes events.parquet and sensors*.parquet instead of
events.jsonl and sensors*.csv (much smaller for large fabs).
--scene-hours puts only the first H hours into scene.json for the 3D viewer.
--vehicles simulates N AMHS vehicles: moves wait for a free one (vehicle contention).
--rail-blocking with --vehicles makes vehicles drive edge by edge and wait for
the ones ahead: a rail edge holds one vehicle per M metres.
--stocker adds a stocker before the first bay where lots start and ship.
--intrabay adds a rail down each bay's aisle with a load port per tool: lots
ride from the bay's port to the tool and back.

       wafertwin import WORKBOOK.xlsx [--out SPEC.json]

Converts an SMT2020 testbed workbook into a fab spec (default: WORKBOOK.json)
and prints what it does not model yet.

       wafertwin schema [--out DIR] [--check]

Writes the JSON Schemas of the canonical objects into DIR (default: spec/schemas);
with --check, writes nothing and fails if DIR is out of date.";

/// `wafertwin schema`: write or check `spec/schemas/`.
fn schema(args: &[String]) -> ExitCode {
    let (mut dir, mut check) = (PathBuf::from("spec/schemas"), false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--check" => check = true,
            "--out" => match it.next() {
                Some(d) => dir = PathBuf::from(d),
                None => return usage_error("--out needs a value"),
            },
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            other => return usage_error(&format!("unexpected argument {other:?}")),
        }
    }
    if check {
        let stale = wafertwin_core::schema::stale(&dir);
        if stale.is_empty() {
            return ExitCode::SUCCESS;
        }
        eprintln!("{} out of date, run `wafertwin schema`: {}", dir.display(), stale.join(", "));
        return ExitCode::FAILURE;
    }
    match wafertwin_core::schema::write(&dir) {
        Ok(n) => {
            println!("wrote {n} schemas to {}", dir.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("wafertwin: {}: {e}", dir.display());
            ExitCode::FAILURE
        }
    }
}

/// `wafertwin import`: an SMT2020 workbook to a fab spec.
fn import(args: &[String]) -> ExitCode {
    let (mut book, mut out) = (None, None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--out" => match it.next() {
                Some(d) => out = Some(PathBuf::from(d)),
                None => return usage_error("--out needs a value"),
            },
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            s if s.starts_with('-') => return usage_error(&format!("unknown option {s}")),
            s if book.is_none() => book = Some(PathBuf::from(s)),
            s => return usage_error(&format!("unexpected argument {s:?}")),
        }
    }
    let Some(book) = book else { return usage_error("missing WORKBOOK") };
    let out = out.unwrap_or_else(|| book.with_extension("json"));
    let result = wafertwin_ingest::smt2020::read(&book).and_then(|import| {
        let text = serde_json::to_string_pretty(&import.spec)?
            + "
";
        std::fs::write(&out, text).map_err(|e| wafertwin_core::CoreError::io(&out, e))?;
        Ok(import.notes)
    });
    match result {
        Ok(notes) => {
            for n in notes {
                println!("{n}");
            }
            println!("wrote {}", out.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("wafertwin: {e}");
            ExitCode::FAILURE
        }
    }
}

fn usage_error(e: &str) -> ExitCode {
    eprintln!("wafertwin: {e}\n\n{USAGE}");
    ExitCode::from(2)
}

fn parse(args: &[String]) -> Result<(PathBuf, PathBuf, Options), String> {
    let mut opts = Options::default();
    let (mut spec, mut out) = (None, None);
    let mut it = args.iter();
    match it.next().map(String::as_str) {
        Some("run") => {}
        Some("-h" | "--help") | None => return Err(String::new()),
        Some(other) => return Err(format!("unknown command {other:?}")),
    }
    while let Some(a) = it.next() {
        let mut value = |name: &str| it.next().cloned().ok_or_else(|| format!("{name} needs a value"));
        let num = |name: &str, v: String| v.parse::<f64>().map_err(|e| format!("{name}: {e}"));
        match a.as_str() {
            "--out" => out = Some(PathBuf::from(value(a)?)),
            "--horizon-h" => opts.horizon_h = num(a, value(a)?)?,
            "--sensor-period-min" => opts.sensor_period_min = num(a, value(a)?)?,
            "--target-utilization" => opts.target_utilization = num(a, value(a)?)?,
            "--seed" => opts.seed = value(a)?.parse().map_err(|e| format!("--seed: {e}"))?,
            "--no-failures" => opts.failures = false,
            "--stocker" => opts.stocker = true,
            "--intrabay" => opts.intrabay = true,
            "--rail-blocking" => opts.rail_blocking_m = Some(num(a, value(a)?)?),
            "--scene-hours" => opts.scene_hours = Some(num(a, value(a)?)?),
            "--vehicles" => opts.vehicles = Some(value(a)?.parse().map_err(|e| format!("--vehicles: {e}"))?),
            "--format" => {
                opts.format = match value(a)?.as_str() {
                    "text" | "jsonl" | "csv" => Format::Text,
                    "parquet" => Format::Parquet,
                    other => return Err(format!("--format: expected text or parquet, got {other:?}")),
                }
            }
            "--layout" => {
                let path = value(a)?;
                let text = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
                opts.layout = Some(wafertwin_core::from_json(&text).map_err(|e| format!("{path}: {e}"))?);
            }
            "-h" | "--help" => return Err(String::new()),
            s if s.starts_with('-') => return Err(format!("unknown option {s}")),
            s if spec.is_none() => spec = Some(PathBuf::from(s)),
            s => return Err(format!("unexpected argument {s:?}")),
        }
    }
    let spec = spec.ok_or("missing SPEC")?;
    let out = out.unwrap_or_else(|| spec.parent().unwrap_or(".".as_ref()).join("out"));
    Ok((spec, out, opts))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("schema") => return schema(&args[1..]),
        Some("import") => return import(&args[1..]),
        _ => {}
    }
    let (spec, out, opts) = match parse(&args) {
        Ok(p) => p,
        Err(e) if e.is_empty() => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(e) => return usage_error(&e),
    };
    match run_example(&spec, &out, &opts) {
        Ok(summary) => {
            for line in report(&summary) {
                println!("{line}");
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("wafertwin: {e}");
            ExitCode::FAILURE
        }
    }
}
