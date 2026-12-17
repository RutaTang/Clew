//! Parquet files: values kept a column at a time, in pages, compressed.
//!
//! Read from the file's end, where it says what it holds, and then only the
//! pages the rows shown are in: the first rows of a file of gigabytes are a
//! few of its pages. Every number of it is a place to look or an amount to
//! read, and none is trusted: what does not fit is the end of what is read.
//!
//! [`thrift`] reads how the file describes itself, [`pages`] its pages, and
//! here the rows are put together from them — a list or a record in a
//! column as its JSON (Dremel's assembly, from how often and how deep each
//! value is defined).

mod pages;
mod thrift;
mod zstandard;

pub(crate) use zstandard::unpack as unpack_zstandard;

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use self::pages::{Leaf, Value};
use self::thrift::{Element, Logical, Meta, Unit};
use super::workbook::civil;
use super::{CellKind, MAX_COLUMNS, Room, Table, TableColumn};

/// Whether `path` names a Parquet file.
pub fn is_parquet(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        ["parquet", "parq", "pqt"]
            .iter()
            .any(|k| e.eq_ignore_ascii_case(k))
    })
}

/// What a Parquet file begins and ends with.
const MAGIC: &[u8; 4] = b"PAR1";
/// The most read of what a file says of itself.
const MAX_FOOTER: u64 = 64 * 1024 * 1024;
/// How deep a column's records may be in each other.
const MAX_DEPTH: usize = 64;
/// The most kept of one value: a list of a million numbers is seen by its
/// first.
const MAX_CELL: usize = 32 * 1024;

/// The rows of `file`, from its first as far as they are shown: `None` for
/// a file that is no Parquet, or whose rows cannot be read here.
pub fn read(file: &mut (impl Read + Seek)) -> Option<Table> {
    let meta = footer(file)?;
    let schema = Schema::of(&meta.elements)?;
    let mut table = Table::named("");
    table.columns = schema
        .fields
        .iter()
        .take(MAX_COLUMNS)
        .map(|field| TableColumn {
            name: field.name.clone(),
            of: field.type_name(),
        })
        .collect();
    table.total = u64::try_from(meta.rows).ok();
    let room = Room::new();
    'groups: for group in &meta.groups {
        if group.chunks.len() != schema.leaves.len() {
            table.whole = false;
            break;
        }
        let mut rows = Rows {
            file: &mut *file,
            leaves: schema
                .leaves
                .iter()
                .zip(&group.chunks)
                .map(|(leaf, chunk)| Leaf::new(leaf.clone(), chunk))
                .collect(),
        };
        for _ in 0..group.rows {
            if room.full(&table) {
                table.whole = false;
                break 'groups;
            }
            if rows.read_row(&schema, &mut table).is_none() {
                table.drop_open_row();
                table.whole = false;
                break 'groups;
            }
            table.end_row();
        }
    }
    // Rows it says it has and none could be read: not read here at all.
    (table.row_count() > 0 || meta.rows == 0).then_some(table)
}

/// What the file says of itself, at its end.
fn footer(file: &mut (impl Read + Seek)) -> Option<Meta> {
    let mut magic = [0; 4];
    file.seek(SeekFrom::Start(0)).ok()?;
    file.read_exact(&mut magic).ok()?;
    let size = file.seek(SeekFrom::End(0)).ok()?;
    if &magic != MAGIC || size < 12 {
        return None;
    }
    let mut tail = [0; 8];
    file.seek(SeekFrom::End(-8)).ok()?;
    file.read_exact(&mut tail).ok()?;
    let length = u64::from(u32::from_le_bytes([tail[0], tail[1], tail[2], tail[3]]));
    if &tail[4..] != MAGIC || length > MAX_FOOTER || length + 12 > size {
        return None;
    }
    let mut bytes = vec![0; length as usize];
    file.seek(SeekFrom::Start(size - 8 - length)).ok()?;
    file.read_exact(&mut bytes).ok()?;
    thrift::meta(&bytes)
}

/// A column that holds values, as the schema tells it.
#[derive(Debug, Clone)]
struct Primitive {
    physical: i32,
    /// The bytes of each value, where every one has as many.
    length: usize,
    /// How deep a value is defined when there is one, and how deep its
    /// repeats go.
    def: u16,
    rep: u16,
}

/// How often a field is there, in the record it is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Repetition {
    Required,
    Optional,
    Repeated,
}

#[derive(Debug)]
struct Field {
    name: String,
    repetition: Repetition,
    logical: Logical,
    /// How its values are kept, where it is a column of them.
    physical: i32,
    /// How deep it is defined where it is there, and its repeats.
    def: u16,
    rep: u16,
    /// The columns of values under it, itself where it is one.
    leaves: std::ops::Range<usize>,
    /// What it is made of; none for a column of values.
    fields: Vec<Field>,
}

struct Schema {
    fields: Vec<Field>,
    leaves: Vec<Primitive>,
}

impl Schema {
    /// The schema told by `elements`: each field and, after it, its own.
    fn of(elements: &[Element]) -> Option<Schema> {
        let root = elements.first()?;
        let mut leaves = Vec::new();
        let mut at = 1;
        let mut fields = Vec::new();
        for _ in 0..root.children {
            fields.push(Field::of(elements, &mut at, 0, 0, 0, &mut leaves)?);
        }
        Some(Schema { fields, leaves })
    }
}

impl Field {
    fn of(
        elements: &[Element],
        at: &mut usize,
        mut def: u16,
        mut rep: u16,
        depth: usize,
        leaves: &mut Vec<Primitive>,
    ) -> Option<Field> {
        if depth > MAX_DEPTH {
            return None;
        }
        let element = elements.get(*at)?;
        *at += 1;
        let repetition = match element.repetition {
            1 => Repetition::Optional,
            2 => Repetition::Repeated,
            _ => Repetition::Required,
        };
        def += u16::from(repetition != Repetition::Required);
        rep += u16::from(repetition == Repetition::Repeated);
        let first = leaves.len();
        let mut fields = Vec::new();
        match element.physical {
            Some(physical) => leaves.push(Primitive {
                physical,
                length: element.length,
                def,
                rep,
            }),
            None => {
                for _ in 0..element.children {
                    fields.push(Field::of(elements, at, def, rep, depth + 1, leaves)?);
                }
            }
        }
        let field = Field {
            name: element.name.clone(),
            repetition,
            logical: element.logical,
            physical: element.physical.unwrap_or(-1),
            def,
            rep,
            leaves: first..leaves.len(),
            fields,
        };
        // A record of nothing has no column to be read from.
        (!field.leaves.is_empty()).then_some(field)
    }

    fn is_values(&self) -> bool {
        self.fields.is_empty()
    }

    /// What a list's `self` repeats: its one field's values, or — as older
    /// writers put it — itself.
    fn element(&self) -> Option<&Field> {
        match &self.fields[..] {
            [one] if self.name != "array" && !self.name.ends_with("_tuple") => Some(one),
            _ => None,
        }
    }

    /// The repeated field of a list, or of a map's keys and values.
    fn repeated(&self) -> Option<&Field> {
        match &self.fields[..] {
            [one] if one.repetition == Repetition::Repeated => Some(one),
            _ => None,
        }
    }

    /// The type of its values, as the tools that write Parquet name them.
    fn type_name(&self) -> String {
        let one = self.one_name();
        match self.repetition {
            Repetition::Repeated => format!("list<{one}>"),
            _ => one,
        }
    }

    /// The type of one of it.
    fn one_name(&self) -> String {
        let name = match (self.logical, self.repeated()) {
            (Logical::List, Some(list)) => {
                let of = match list.element() {
                    Some(element) => element.type_name(),
                    None => list.one_name(),
                };
                return format!("list<{of}>");
            }
            (Logical::Map, Some(entry)) => {
                return match &entry.fields[..] {
                    [key, value] => {
                        format!("map<{}, {}>", key.type_name(), value.type_name())
                    }
                    _ => "map".into(),
                };
            }
            _ if !self.is_values() => "struct",
            (Logical::Text, _) => "string",
            (Logical::Enum, _) => "enum",
            (Logical::Json, _) => "json",
            (Logical::Uuid, _) => "uuid",
            (Logical::Date, _) => "date",
            (Logical::Time { .. }, _) => "time",
            (Logical::Timestamp { .. }, _) => "timestamp",
            (Logical::Interval, _) => "interval",
            (Logical::Half, _) => "float16",
            (Logical::Null, _) => "null",
            (Logical::Decimal { scale, precision }, _) => {
                return format!("decimal({precision}, {scale})");
            }
            (Logical::Integer { bits, signed }, _) => {
                return format!("{}int{bits}", if signed { "" } else { "u" });
            }
            _ => match self.physical {
                0 => "boolean",
                1 => "int32",
                2 => "int64",
                3 => "timestamp",
                4 => "float",
                5 => "double",
                _ => "binary",
            },
        };
        name.into()
    }
}

/// The rows of one group, read across its columns.
struct Rows<'f, F> {
    file: &'f mut F,
    leaves: Vec<Leaf>,
}

impl<F: Read + Seek> Rows<'_, F> {
    /// Add the next row's cells to `table`.
    fn read_row(&mut self, schema: &Schema, table: &mut Table) -> Option<()> {
        for field in schema.fields.iter().take(MAX_COLUMNS) {
            let mut kind = None;
            table.push_with(CellKind::Text, |out| {
                let start = out.len();
                kind = self.field(field, out, false);
                cut(out, start);
            });
            table.set_last_kind(kind?);
        }
        Some(())
    }

    /// How deep the value next in the first column under `field` is
    /// defined.
    fn def(&mut self, field: &Field) -> Option<u16> {
        let leaf = self.leaves.get_mut(field.leaves.start)?;
        leaf.fill(self.file)?;
        Some(leaf.def())
    }

    /// Whether what is next under `field` is one more of it, in the same
    /// list — not the next row's, nor the next of a list it is in.
    fn repeats(&mut self, field: &Field) -> bool {
        self.leaves
            .get_mut(field.leaves.start)
            .is_some_and(|leaf| leaf.fill(self.file).is_some() && leaf.rep() == field.rep)
    }

    /// Go past what stands for there being nothing under `field`.
    fn pass(&mut self, field: &Field) -> Option<()> {
        for leaf in self.leaves.get_mut(field.leaves.clone())? {
            leaf.fill(self.file)?;
            leaf.advance();
        }
        Some(())
    }

    /// Write the next `field` there is: nothing for none, or — in a record
    /// or a list, `inside` — `null`.
    fn field(&mut self, field: &Field, out: &mut String, inside: bool) -> Option<CellKind> {
        match field.repetition {
            Repetition::Repeated => {
                self.list(field, out, |rows, out| {
                    rows.one(field, out, true).map(|_| ())
                })?;
                Some(CellKind::Nested)
            }
            Repetition::Optional if self.def(field)? < field.def => {
                self.pass(field)?;
                if inside {
                    out.push_str("null");
                }
                Some(CellKind::Null)
            }
            _ => self.one(field, out, inside),
        }
    }

    /// Write every one of the repeated `field`, each by `write`.
    fn list(
        &mut self,
        field: &Field,
        out: &mut String,
        mut write: impl FnMut(&mut Self, &mut String) -> Option<()>,
    ) -> Option<()> {
        out.push('[');
        if self.def(field)? < field.def {
            self.pass(field)?;
        } else {
            loop {
                write(self, out)?;
                if !self.repeats(field) {
                    break;
                }
                out.push_str(", ");
            }
        }
        out.push(']');
        Some(())
    }

    /// Write one `field` that is there.
    fn one(&mut self, field: &Field, out: &mut String, inside: bool) -> Option<CellKind> {
        if field.is_values() {
            let leaf = self.leaves.get_mut(field.leaves.start)?;
            leaf.fill(self.file)?;
            let kind = write_value(leaf.value()?, field.logical, out, inside);
            leaf.advance();
            return Some(kind);
        }
        match (field.logical, field.repeated()) {
            (Logical::List, Some(list)) => {
                self.list(list, out, |rows, out| {
                    match list.element() {
                        Some(element) => rows.field(element, out, true),
                        None => rows.one(list, out, true),
                    }
                    .map(|_| ())
                })?;
            }
            (Logical::Map, Some(entry)) if entry.fields.len() == 2 => {
                let start = out.len();
                self.list(entry, out, |rows, out| {
                    let mut key = String::new();
                    rows.field(&entry.fields[0], &mut key, false)?;
                    quote(&key, out);
                    out.push_str(": ");
                    rows.field(&entry.fields[1], out, true).map(|_| ())
                })?;
                // A map is a record, not a list.
                out.replace_range(start..start + 1, "{");
                out.pop();
                out.push('}');
            }
            _ => {
                out.push('{');
                for (i, inner) in field.fields.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    quote(&inner.name, out);
                    out.push_str(": ");
                    self.field(inner, out, true)?;
                }
                out.push('}');
            }
        }
        Some(CellKind::Nested)
    }
}

/// Keep no more than [`MAX_CELL`] of what is in `out` from `start`.
fn cut(out: &mut String, start: usize) {
    if out.len() - start > MAX_CELL {
        let mut end = start + MAX_CELL;
        while !out.is_char_boundary(end) {
            end -= 1;
        }
        out.truncate(end);
        out.push('…');
    }
}

/// `text` as a JSON string.
fn quote(text: &str, out: &mut String) {
    out.push_str(&serde_json::Value::from(text).to_string());
}

/// Write `value`, which its column says is a `logical`: as a cell's text,
/// or — `inside` a record or a list — as JSON.
fn write_value(value: Value<'_>, logical: Logical, out: &mut String, inside: bool) -> CellKind {
    let text = |text: &str, out: &mut String| {
        match inside {
            true => quote(text, out),
            false => out.push_str(text),
        }
        CellKind::Text
    };
    let number = |text: String, out: &mut String| {
        out.push_str(&text);
        CellKind::Number
    };
    match (value, logical) {
        (Value::Bool(value), _) => {
            out.push_str(if value { "true" } else { "false" });
            CellKind::Bool
        }
        (Value::Int(days), Logical::Date) => text(&day(days), out),
        (Value::Int(time), Logical::Time { unit, .. }) => {
            let (seconds, part) = unit.split(time);
            text(&clock(seconds, part, unit), out)
        }
        (Value::Int(time), Logical::Timestamp { unit, utc }) => text(&moment(time, unit, utc), out),
        (Value::Int(value), Logical::Decimal { scale, .. }) => {
            number(decimal(&value.to_be_bytes(), scale), out)
        }
        (Value::Int(value), Logical::Integer { bits, signed }) if !signed => {
            // The bits are the number's; those over its size are its sign's.
            let mask = u64::MAX >> (64 - u32::from(bits).clamp(1, 64));
            number((value as u64 & mask).to_string(), out)
        }
        (Value::Int(value), _) => number(value.to_string(), out),
        (Value::Float(value), _) => number(float(format!("{value:?}")), out),
        (Value::Double(value), _) => number(float(format!("{value:?}")), out),
        (Value::Old(bytes), _) => {
            let nanos = i64::from_le_bytes(bytes[..8].try_into().unwrap_or_default());
            let julian = u32::from_le_bytes(bytes[8..].try_into().unwrap_or_default());
            let seconds = nanos.div_euclid(1_000_000_000);
            let part = nanos.rem_euclid(1_000_000_000);
            let days = i64::from(julian) - 2_440_588 + seconds.div_euclid(86_400);
            let clock = clock(seconds.rem_euclid(86_400), part, Unit::Nanos);
            text(&format!("{} {clock}", day(days)), out)
        }
        (Value::Bytes(bytes), Logical::Decimal { scale, .. }) => number(decimal(bytes, scale), out),
        (Value::Bytes(bytes), Logical::Uuid) if bytes.len() == 16 => {
            let hex = hex(bytes);
            let parts = [
                &hex[..8],
                &hex[8..12],
                &hex[12..16],
                &hex[16..20],
                &hex[20..],
            ];
            text(&parts.join("-"), out)
        }
        (Value::Bytes(&[low, high]), Logical::Half) => number(
            float(format!("{:?}", half(u16::from_le_bytes([low, high])))),
            out,
        ),
        (Value::Bytes(bytes), Logical::Interval) if bytes.len() == 12 => {
            let part =
                |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap_or_default());
            let (months, days, millis) = (part(0), part(4), part(8));
            let clock = clock(
                i64::from(millis / 1000),
                i64::from(millis % 1000),
                Unit::Millis,
            );
            text(&format!("{months} mon {days} d {clock}"), out)
        }
        (Value::Bytes(bytes), Logical::Json) => {
            // JSON already: as it is, in a record too.
            out.push_str(&String::from_utf8_lossy(bytes));
            CellKind::Nested
        }
        (Value::Bytes(bytes), logical) => {
            let said = matches!(logical, Logical::Text | Logical::Enum);
            match std::str::from_utf8(bytes) {
                Ok(read) if said || !read.contains(|c: char| c.is_control() && c != '\n') => {
                    text(read, out)
                }
                _ if said => text(&String::from_utf8_lossy(bytes), out),
                // Bytes that are no words: by their digits, the first.
                _ => {
                    const SHOWN: usize = 64;
                    let more = if bytes.len() > SHOWN { "…" } else { "" };
                    let shown = hex(&bytes[..bytes.len().min(SHOWN)]);
                    text(&format!("0x{shown}{more}"), out)
                }
            }
        }
    }
}

/// A float as Rust writes it for a reader, and no number as the tools do.
fn float(written: String) -> String {
    match &*written {
        "inf" => "Infinity".into(),
        "-inf" => "-Infinity".into(),
        _ => written,
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn day(days: i64) -> String {
    // Past any calendar's: a number gone wrong, not to be reckoned with.
    let (year, month, day) = civil(days.clamp(-4_000_000_000, 4_000_000_000));
    format!("{year:04}-{month:02}-{day:02}")
}

/// `seconds` of a day as a time of it, with the `part` of the next one.
fn clock(seconds: i64, part: i64, unit: Unit) -> String {
    let clock = format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    );
    if part == 0 {
        return clock;
    }
    let part = format!("{part:0width$}", width = unit.digits());
    format!("{clock}.{}", part.trim_end_matches('0'))
}

fn moment(time: i64, unit: Unit, utc: bool) -> String {
    let (seconds, part) = unit.split(time);
    let days = seconds.div_euclid(86_400);
    let clock = clock(seconds.rem_euclid(86_400), part, unit);
    format!("{} {clock}{}", day(days), if utc { "Z" } else { "" })
}

/// The whole number in `bytes`, the first of them the greatest, with the
/// last `scale` of its digits after the point.
fn decimal(bytes: &[u8], scale: i32) -> String {
    let negative = bytes.first().is_some_and(|&byte| byte & 0x80 != 0);
    let mut left = bytes.to_vec();
    if negative {
        // Two's complement: every bit turned, and one more.
        let mut carry = true;
        for byte in left.iter_mut().rev() {
            let (turned, over) = (!*byte).overflowing_add(u8::from(carry));
            *byte = turned;
            carry = over;
        }
    }
    let mut digits = Vec::new();
    while left.iter().any(|&byte| byte != 0) {
        let mut rest = 0u32;
        for byte in &mut left {
            let value = rest << 8 | u32::from(*byte);
            *byte = (value / 10) as u8;
            rest = value % 10;
        }
        digits.push(b'0' + rest as u8);
    }
    let scale = scale.clamp(0, 1024) as usize;
    while digits.len() <= scale {
        digits.push(b'0');
    }
    digits.reverse();
    let mut written = String::from_utf8(digits).unwrap_or_default();
    if scale > 0 {
        written.insert(written.len() - scale, '.');
    }
    if negative {
        written.insert(0, '-');
    }
    written
}

/// A float of 16 bits.
fn half(bits: u16) -> f32 {
    let sign = if bits & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exponent = i32::from(bits >> 10 & 0x1f);
    let fraction = f32::from(bits & 0x3ff);
    sign * match exponent {
        0 => fraction * 2f32.powi(-24),
        31 if fraction == 0.0 => f32::INFINITY,
        31 => f32::NAN,
        _ => (1.0 + fraction / 1024.0) * 2f32.powi(exponent - 15),
    }
}

#[cfg(test)]
mod tests;
