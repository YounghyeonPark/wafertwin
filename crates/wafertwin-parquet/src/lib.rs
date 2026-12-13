//! wafertwin-parquet: events and sensor readings as Parquet files (ADR 0004).
//!
//! JSONL and CSV stay the reference formats (the parity fixtures compare
//! them). Parquet is for production-scale runs: an SMT2020 fab writes tens of
//! millions of events, ~4 GB of JSONL, which Parquet (dictionary-encoded,
//! Snappy-compressed) stores in a small fraction of that, ready for pandas,
//! polars, DuckDB or Spark.
//!
//! The columns are the fields of [`SimEvent`] and [`SensorReading`], with the
//! same names; absent optional fields are nulls. Rows are written in row
//! groups of [`ROW_GROUP_ROWS`], so memory stays bounded while streaming.

use std::fs::File;
use std::path::Path;
use std::sync::Arc;

use parquet::basic::Compression;
use parquet::data_type::{ByteArray, ByteArrayType, DoubleType};
use parquet::errors::ParquetError;
use parquet::file::properties::{EnabledStatistics, WriterProperties};
use parquet::file::reader::{FileReader, SerializedFileReader};
use parquet::file::writer::SerializedFileWriter;
use parquet::record::Field;
use parquet::schema::parser::parse_message_type;
use parquet::schema::types::ColumnPath;
use std::collections::BTreeMap;
use wafertwin_core::{CoreError, Interner as Names, Name, SensorFaultKind, SensorReading, SimEvent, Source};

use wafertwin_core::EquipmentType;
use wafertwin_sensors::{Context, Reading, Sampling, SensorError, SensorIndex, for_each_reading_indexed};

/// Rows per row group.
pub const ROW_GROUP_ROWS: usize = 1 << 20;

/// Schema of an events file.
pub const EVENTS_SCHEMA: &str = "message sim_event {
  REQUIRED DOUBLE t;
  REQUIRED BYTE_ARRAY kind (UTF8);
  OPTIONAL BYTE_ARRAY lot_id (UTF8);
  OPTIONAL BYTE_ARRAY tool_id (UTF8);
  OPTIONAL BYTE_ARRAY step_id (UTF8);
  OPTIONAL BYTE_ARRAY location (UTF8);
  OPTIONAL BYTE_ARRAY state (UTF8);
  OPTIONAL BYTE_ARRAY sensor_id (UTF8);
  OPTIONAL DOUBLE value;
  REQUIRED BYTE_ARRAY source (UTF8);
  OPTIONAL BYTE_ARRAY vehicle_id (UTF8);
}";

/// Schema of a sensor readings file.
pub const READINGS_SCHEMA: &str = "message sensor_reading {
  REQUIRED DOUBLE t;
  REQUIRED BYTE_ARRAY tool_id (UTF8);
  REQUIRED BYTE_ARRAY sensor_id (UTF8);
  REQUIRED DOUBLE value;
  REQUIRED BYTE_ARRAY state (UTF8);
  OPTIONAL BYTE_ARRAY recipe_id (UTF8);
  OPTIONAL BYTE_ARRAY phase (UTF8);
  OPTIONAL DOUBLE target;
  OPTIONAL DOUBLE minutes_to_failure;
  REQUIRED BYTE_ARRAY source (UTF8);
  OPTIONAL BYTE_ARRAY sensor_fault (UTF8);
}";

/// Errors of this crate.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Parquet encoding or decoding failed.
    #[error(transparent)]
    Parquet(#[from] ParquetError),
    /// A file could not be created or opened.
    #[error(transparent)]
    Core(#[from] CoreError),
    /// A file holds something that is not an event or reading.
    #[error("{0}")]
    Format(String),
    /// The sensor model failed.
    #[error(transparent)]
    Sensors(#[from] SensorError),
}

/// One column's values of the current row group.
enum Column {
    F64(Vec<f64>),
    OptF64(Vec<f64>, Vec<i16>),
    Str(Vec<ByteArray>, Interner),
    OptStr(Vec<ByteArray>, Vec<i16>, Interner),
}

/// Shares one buffer per distinct string: ids repeat millions of times.
#[derive(Default)]
struct Interner(std::collections::HashMap<Box<str>, ByteArray>);

impl Interner {
    fn get(&mut self, s: &str) -> ByteArray {
        if let Some(b) = self.0.get(s) {
            return b.clone();
        }
        let b = ByteArray::from(s);
        self.0.insert(s.into(), b.clone());
        b
    }
}

impl Column {
    fn push_f64(&mut self, v: f64) {
        match self {
            Self::F64(values) => values.push(v),
            _ => unreachable!("column type"),
        }
    }

    fn push_opt_f64(&mut self, v: Option<f64>) {
        match self {
            Self::OptF64(values, defs) => {
                defs.push(i16::from(v.is_some()));
                values.extend(v);
            }
            _ => unreachable!("column type"),
        }
    }

    fn push_str(&mut self, v: &str) {
        match self {
            Self::Str(values, interner) => values.push(interner.get(v)),
            _ => unreachable!("column type"),
        }
    }

    fn push_opt_str(&mut self, v: Option<&str>) {
        match self {
            Self::OptStr(values, defs, interner) => {
                defs.push(i16::from(v.is_some()));
                if let Some(v) = v {
                    values.push(interner.get(v));
                }
            }
            _ => unreachable!("column type"),
        }
    }

    fn clear(&mut self) {
        match self {
            Self::F64(v) => v.clear(),
            Self::OptF64(v, d) => {
                v.clear();
                d.clear();
            }
            Self::Str(v, _) => v.clear(),
            Self::OptStr(v, d, _) => {
                v.clear();
                d.clear();
            }
        }
    }
}

/// Builds a file row group by row group.
struct Table {
    writer: SerializedFileWriter<File>,
    columns: Vec<Column>,
    rows: usize,
    total: usize,
    group_rows: usize,
}

impl Table {
    fn create(path: &Path, schema: &str, group_rows: usize) -> Result<Self, Error> {
        let schema = Arc::new(parse_message_type(schema)?);
        let columns = schema
            .get_fields()
            .iter()
            .map(|f| {
                let optional = f.is_optional();
                match (f.get_physical_type(), optional) {
                    (parquet::basic::Type::DOUBLE, false) => Column::F64(Vec::new()),
                    (parquet::basic::Type::DOUBLE, true) => Column::OptF64(Vec::new(), Vec::new()),
                    (_, false) => Column::Str(Vec::new(), Interner::default()),
                    (_, true) => Column::OptStr(Vec::new(), Vec::new(), Interner::default()),
                }
            })
            .collect();
        // ids repeat: dictionary-encode strings; times and values hardly repeat
        let mut props = WriterProperties::builder()
            .set_compression(Compression::SNAPPY)
            .set_statistics_enabled(EnabledStatistics::Chunk);
        for f in schema.get_fields().iter().filter(|f| f.get_physical_type() == parquet::basic::Type::DOUBLE) {
            props = props.set_column_dictionary_enabled(ColumnPath::from(f.name()), false);
        }
        let props = props.build();
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|e| CoreError::io(dir, e))?;
        }
        let file = File::create(path).map_err(|e| CoreError::io(path, e))?;
        let writer = SerializedFileWriter::new(file, schema, Arc::new(props))?;
        Ok(Self { writer, columns, rows: 0, total: 0, group_rows: group_rows.max(1) })
    }

    /// Call after pushing one value to every column.
    fn row_done(&mut self) -> Result<(), Error> {
        self.rows += 1;
        if self.rows >= self.group_rows {
            self.flush()?;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), Error> {
        if self.rows == 0 {
            return Ok(());
        }
        let mut group = self.writer.next_row_group()?;
        for column in &mut self.columns {
            let mut w = group.next_column()?.ok_or_else(|| Error::Format("schema has fewer columns".into()))?;
            match column {
                Column::F64(v) => {
                    w.typed::<DoubleType>().write_batch(v, None, None)?;
                }
                Column::OptF64(v, d) => {
                    w.typed::<DoubleType>().write_batch(v, Some(d), None)?;
                }
                Column::Str(v, _) => {
                    w.typed::<ByteArrayType>().write_batch(v, None, None)?;
                }
                Column::OptStr(v, d, _) => {
                    w.typed::<ByteArrayType>().write_batch(v, Some(d), None)?;
                }
            }
            w.close()?;
            column.clear();
        }
        group.close()?;
        self.total += self.rows;
        self.rows = 0;
        Ok(())
    }

    fn finish(mut self) -> Result<usize, Error> {
        self.flush()?;
        self.writer.close()?;
        Ok(self.total)
    }
}

/// Streams [`SimEvent`]s into a Parquet file.
pub struct EventWriter(Table);

impl EventWriter {
    /// Creates `path` (and its directory).
    pub fn create(path: &Path) -> Result<Self, Error> {
        Self::with_row_groups(path, ROW_GROUP_ROWS)
    }

    /// Like [`Self::create`], with `rows` per row group.
    pub fn with_row_groups(path: &Path, rows: usize) -> Result<Self, Error> {
        Ok(Self(Table::create(path, EVENTS_SCHEMA, rows)?))
    }

    /// Appends one event.
    pub fn push(&mut self, e: &SimEvent) -> Result<(), Error> {
        let c = &mut self.0.columns;
        c[0].push_f64(e.t);
        c[1].push_str(e.kind.as_str());
        c[2].push_opt_str(e.lot_id.as_deref());
        c[3].push_opt_str(e.tool_id.as_deref());
        c[4].push_opt_str(e.step_id.as_deref());
        c[5].push_opt_str(e.location.as_deref());
        c[6].push_opt_str(e.state.as_deref());
        c[7].push_opt_str(e.sensor_id.as_deref());
        c[8].push_opt_f64(e.value);
        c[9].push_str(e.source.as_str());
        c[10].push_opt_str(e.vehicle_id.as_deref());
        self.0.row_done()
    }

    /// Writes the rest and the footer; returns the number of rows.
    pub fn finish(self) -> Result<usize, Error> {
        self.0.finish()
    }
}

/// Writes `events` to `path`.
pub fn write_events<'a>(path: &Path, events: impl IntoIterator<Item = &'a SimEvent>) -> Result<usize, Error> {
    let mut w = EventWriter::create(path)?;
    for e in events {
        w.push(e)?;
    }
    w.finish()
}

/// Streams sensor readings into a Parquet file.
pub struct ReadingWriter(Table);

impl ReadingWriter {
    /// Creates `path` (and its directory).
    pub fn create(path: &Path) -> Result<Self, Error> {
        Self::with_row_groups(path, ROW_GROUP_ROWS)
    }

    /// Like [`Self::create`], with `rows` per row group.
    pub fn with_row_groups(path: &Path, rows: usize) -> Result<Self, Error> {
        Ok(Self(Table::create(path, READINGS_SCHEMA, rows)?))
    }

    /// Appends one reading.
    pub fn push(&mut self, r: &Reading<'_>) -> Result<(), Error> {
        let c = &mut self.0.columns;
        c[0].push_f64(r.t);
        c[1].push_str(r.tool_id);
        c[2].push_str(r.sensor_id);
        c[3].push_f64(r.value);
        c[4].push_str(r.state);
        c[5].push_opt_str(r.recipe_id);
        c[6].push_opt_str(r.phase);
        c[7].push_opt_f64(Some(r.target));
        c[8].push_opt_f64(r.minutes_to_failure);
        c[9].push_str(Source::Sim.as_str());
        c[10].push_opt_str(r.sensor_fault.map(SensorFaultKind::as_str));
        self.0.row_done()
    }

    /// Writes the rest and the footer; returns the number of rows.
    pub fn finish(self) -> Result<usize, Error> {
        self.0.finish()
    }
}

/// Like `wafertwin_sensors::write_csv`, into a Parquet file: (rows, alarm events).
pub fn write_readings(
    path: &Path,
    events: &[SimEvent],
    tools: &BTreeMap<String, &EquipmentType>,
    sampling: &Sampling,
    ctx: &Context,
) -> Result<(usize, Vec<SimEvent>), Error> {
    write_readings_indexed(path, &SensorIndex::of(events, tools), tools, sampling, ctx)
}

/// [`write_readings`] from a finished [`SensorIndex`] of the events.
pub fn write_readings_indexed(
    path: &Path,
    index: &SensorIndex,
    tools: &BTreeMap<String, &EquipmentType>,
    sampling: &Sampling,
    ctx: &Context,
) -> Result<(usize, Vec<SimEvent>), Error> {
    let mut w = ReadingWriter::create(path)?;
    let mut failed = None;
    let alarms = for_each_reading_indexed(index, tools, sampling, ctx, |r| {
        w.push(r).map_err(|e| {
            let msg = e.to_string();
            failed = Some(e);
            SensorError::Io(std::io::Error::other(msg))
        })
    });
    if let Some(e) = failed {
        return Err(e);
    }
    let alarms = alarms?;
    Ok((w.finish()?, alarms))
}

fn reader(path: &Path, schema: &str) -> Result<SerializedFileReader<File>, Error> {
    let file = File::open(path).map_err(|e| CoreError::io(path, e))?;
    let reader = SerializedFileReader::new(file)?;
    let want = parse_message_type(schema)?;
    let got = reader.metadata().file_metadata().schema();
    let names = |t: &parquet::schema::types::Type| -> Vec<String> {
        t.get_fields().iter().map(|f| f.name().to_string()).collect()
    };
    if names(got) != names(&want) {
        return Err(Error::Format(format!(
            "{}: columns {:?}, expected {:?}",
            path.display(),
            names(got),
            names(&want)
        )));
    }
    Ok(reader)
}

fn f64_of(f: &Field) -> Option<f64> {
    match f {
        Field::Double(x) => Some(*x),
        _ => None,
    }
}

fn str_of(f: &Field) -> Option<String> {
    match f {
        Field::Str(s) => Some(s.clone()),
        _ => None,
    }
}

fn need<T>(v: Option<T>, what: &str) -> Result<T, Error> {
    v.ok_or_else(|| Error::Format(format!("missing or mistyped {what}")))
}

/// Reads an events file written by [`write_events`].
pub fn read_events(path: &Path) -> Result<Vec<SimEvent>, Error> {
    let mut out = Vec::new();
    for_each_event(path, |e| {
        out.push(e);
        Ok::<_, Error>(())
    })?;
    Ok(out)
}

/// Calls `f` with the events of a file written by [`write_events`], in file
/// order, without reading them all into memory (text fields interned).
pub fn for_each_event<E: From<Error>>(path: &Path, mut each: impl FnMut(SimEvent) -> Result<(), E>) -> Result<(), E> {
    let reader = reader(path, EVENTS_SCHEMA)?;
    let mut names = Names::default();
    // column by column, a row group at a time (much faster than row records)
    for g in 0..reader.num_row_groups() {
        let group = reader.get_row_group(g).map_err(Error::from)?;
        let rows = usize::try_from(group.metadata().num_rows()).unwrap_or(0);
        let column = |i: usize| group.get_column_reader(i).map_err(Error::from);
        let t = doubles(column(0)?, rows, false)?;
        let kind = strings(column(1)?, rows, false, &mut names)?;
        let mut text: Vec<Vec<Option<Name>>> = Vec::with_capacity(6);
        for i in 2..8 {
            text.push(strings(column(i)?, rows, true, &mut names)?);
        }
        let value = doubles(column(8)?, rows, true)?;
        let source = strings(column(9)?, rows, false, &mut names)?;
        let vehicle = strings(column(10)?, rows, true, &mut names)?;
        let mut text: Vec<std::vec::IntoIter<Option<Name>>> = text.into_iter().map(Vec::into_iter).collect();
        let mut next = |c: usize| text[c].next().flatten();
        for (r, ((t, kind), (source, vehicle))) in
            t.into_iter().zip(kind).zip(source.into_iter().zip(vehicle)).enumerate()
        {
            let kind = need(kind, "kind")?;
            let source = need(source, "source")?;
            let mut e = SimEvent::new(
                need(t, "t")?,
                kind.parse().map_err(|_| Error::Format(format!("unknown event kind {kind:?}")))?,
            );
            e.lot_id = next(0);
            e.tool_id = next(1);
            e.step_id = next(2);
            e.location = next(3);
            e.state = next(4);
            e.sensor_id = next(5);
            e.value = value[r];
            e.source = source.parse().map_err(|_| Error::Format(format!("unknown source {source:?}")))?;
            e.vehicle_id = vehicle;
            each(e)?;
        }
    }
    Ok(())
}

/// All `rows` values of a column chunk (missing ones `None`; `optional`:
/// the column has definition levels).
fn column_values<T: parquet::data_type::DataType>(
    mut r: parquet::column::reader::ColumnReaderImpl<T>,
    rows: usize,
    optional: bool,
) -> Result<Vec<Option<T::T>>, Error> {
    let (mut values, mut levels) = (Vec::with_capacity(rows), Vec::with_capacity(rows));
    let mut got = 0;
    while got < rows {
        let (records, _, _) = r.read_records(rows - got, optional.then_some(&mut levels), None, &mut values)?;
        if records == 0 {
            return Err(Error::Format(format!("a column ends after {got} of {rows} rows")));
        }
        got += records;
    }
    if !optional {
        return Ok(values.into_iter().map(Some).collect());
    }
    let mut values = values.into_iter();
    Ok(levels.into_iter().map(|l| if l > 0 { values.next() } else { None }).collect())
}

fn doubles(c: parquet::column::reader::ColumnReader, rows: usize, optional: bool) -> Result<Vec<Option<f64>>, Error> {
    match c {
        parquet::column::reader::ColumnReader::DoubleColumnReader(r) => column_values(r, rows, optional),
        _ => Err(Error::Format("expected a DOUBLE column".into())),
    }
}

fn strings(
    c: parquet::column::reader::ColumnReader,
    rows: usize,
    optional: bool,
    names: &mut Names,
) -> Result<Vec<Option<Name>>, Error> {
    let parquet::column::reader::ColumnReader::ByteArrayColumnReader(r) = c else {
        return Err(Error::Format("expected a BYTE_ARRAY column".into()));
    };
    column_values(r, rows, optional)?
        .into_iter()
        .map(|b| b.map(|b| b.as_utf8().map(|s| names.name(s))).transpose().map_err(Error::from))
        .collect()
}

/// Reads a readings file written by [`ReadingWriter`].
pub fn read_readings(path: &Path) -> Result<Vec<SensorReading>, Error> {
    let reader = reader(path, READINGS_SCHEMA)?;
    let mut out = Vec::new();
    for row in reader.get_row_iter(None)? {
        let row = row?;
        let f: Vec<&Field> = row.get_column_iter().map(|(_, f)| f).collect();
        let source = need(str_of(f[9]), "source")?;
        out.push({
            let mut v = SensorReading::default();
            v.t = need(f64_of(f[0]), "t")?;
            v.tool_id = need(str_of(f[1]), "tool_id")?;
            v.sensor_id = need(str_of(f[2]), "sensor_id")?;
            v.value = need(f64_of(f[3]), "value")?;
            v.state = need(str_of(f[4]), "state")?;
            v.recipe_id = str_of(f[5]);
            v.phase = str_of(f[6]);
            v.target = f64_of(f[7]);
            v.minutes_to_failure = f64_of(f[8]);
            v.sensor_fault = str_of(f[10]).map(|k| k.parse().map_err(|e: String| Error::Format(e))).transpose()?;
            v.source = source.parse().map_err(|_| Error::Format(format!("unknown source {source:?}")))?;
            v
        });
    }
    Ok(out)
}
