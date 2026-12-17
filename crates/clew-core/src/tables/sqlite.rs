//! A SQLite database as the tables in it, read where it stands: its pages,
//! and those its write-ahead log has newer, from the file format's own
//! description (sqlite.org/fileformat2.html). Nothing is run and nothing is
//! written: no lock is taken, no statement made, and the program using the
//! database is none the wiser.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use clew_protocol::ProjectMap;

use super::{CellKind, Room, Table, TableColumn};
use crate::maps::sql;

pub const MAGIC: &[u8] = b"SQLite format 3\0";

/// The most of one row read, and of one value shown.
const MAX_ROW: usize = 4 * 1024 * 1024;
const MAX_VALUE: usize = 64 * 1024;
/// The most pages looked at to count a table's rows.
const MAX_COUNTED: usize = 50_000;

/// The database's tables, and how they refer to each other.
pub struct Database {
    pub tables: Vec<Table>,
    pub map: Option<ProjectMap>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Encoding {
    Utf8,
    Utf16Le,
    Utf16Be,
}

impl Encoding {
    fn text(self, bytes: &[u8]) -> String {
        let wide = |of: fn([u8; 2]) -> u16| {
            let units = bytes.chunks_exact(2).map(|pair| of([pair[0], pair[1]]));
            String::from_utf16_lossy(&units.collect::<Vec<u16>>())
        };
        match self {
            Encoding::Utf8 => String::from_utf8_lossy(bytes).into_owned(),
            Encoding::Utf16Le => wide(u16::from_le_bytes),
            Encoding::Utf16Be => wide(u16::from_be_bytes),
        }
    }
}

struct Pages<F> {
    file: F,
    size: usize,
    /// What of a page its content has.
    usable: usize,
    encoding: Encoding,
    count: u32,
    /// The pages the log has newer, and where in it.
    newer: HashMap<u32, u64>,
    log: Option<Log>,
}

/// The write-ahead log of a database, wherever it is read from.
type Log = Box<dyn ReadSeek>;

trait ReadSeek: Read + Seek {}

impl<T: Read + Seek> ReadSeek for T {}

fn be16(bytes: &[u8], at: usize) -> Option<usize> {
    let pair = bytes.get(at..at + 2)?;
    Some(u16::from_be_bytes([pair[0], pair[1]]) as usize)
}

fn be32(bytes: &[u8], at: usize) -> Option<u32> {
    let four = bytes.get(at..at + 4)?;
    Some(u32::from_be_bytes(four.try_into().ok()?))
}

/// A number of one to nine bytes, and how many it took.
fn varint(bytes: &[u8]) -> Option<(u64, usize)> {
    let mut value = 0u64;
    for (n, &byte) in bytes.iter().take(9).enumerate() {
        if n == 8 {
            return Some((value << 8 | u64::from(byte), 9));
        }
        value = value << 7 | u64::from(byte & 0x7f);
        if byte & 0x80 == 0 {
            return Some((value, n + 1));
        }
    }
    None
}

impl<F: Read + Seek> Pages<F> {
    fn open(mut file: F, log: Option<Log>) -> Option<Pages<F>> {
        let mut head = [0u8; 100];
        file.read_exact(&mut head).ok()?;
        if !head.starts_with(MAGIC) {
            return None;
        }
        let size = match be16(&head, 16)? {
            1 => 65_536,
            size => size,
        };
        if !size.is_power_of_two() || !(512..=65_536).contains(&size) {
            return None;
        }
        let length = file.seek(SeekFrom::End(0)).ok()?;
        let mut pages = Pages {
            file,
            size,
            usable: size.checked_sub(head[20] as usize)?,
            encoding: match be32(&head, 56)? {
                2 => Encoding::Utf16Le,
                3 => Encoding::Utf16Be,
                _ => Encoding::Utf8,
            },
            count: (length / size as u64).min(u64::from(u32::MAX)) as u32,
            newer: HashMap::new(),
            log: None,
        };
        if let Some(log) = log {
            pages.read_log(log);
        }
        (pages.usable >= 480).then_some(pages)
    }

    /// The pages `log` has newer than the file: those of every change that
    /// was finished, each checked against the sums it is written with.
    fn read_log(&mut self, mut log: Log) -> Option<()> {
        let mut head = [0u8; 32];
        log.read_exact(&mut head).ok()?;
        let big = match be32(&head, 0)? {
            0x377f_0682 => false,
            0x377f_0683 => true,
            _ => return None,
        };
        if be32(&head, 8)? as usize != self.size {
            return None;
        }
        let sum = |bytes: &[u8], (mut a, mut b): (u32, u32)| {
            for pair in bytes.chunks_exact(8) {
                let word = |at: usize| {
                    let four: [u8; 4] = pair[at..at + 4].try_into().unwrap_or_default();
                    match big {
                        true => u32::from_be_bytes(four),
                        false => u32::from_le_bytes(four),
                    }
                };
                a = a.wrapping_add(word(0)).wrapping_add(b);
                b = b.wrapping_add(word(4)).wrapping_add(a);
            }
            (a, b)
        };
        let mut sums = sum(&head[..24], (0, 0));
        if sums != (be32(&head, 24)?, be32(&head, 28)?) {
            return None;
        }
        let mut reader = std::io::BufReader::with_capacity(1 << 20, &mut log);
        let mut at = 32u64;
        let mut frame = vec![0u8; 24 + self.size];
        let mut begun: Vec<(u32, u64)> = Vec::new();
        while reader.read_exact(&mut frame).is_ok() {
            if frame[8..16] != head[16..24] {
                break;
            }
            sums = sum(&frame[24..], sum(&frame[..8], sums));
            if sums != (be32(&frame, 16)?, be32(&frame, 20)?) {
                break;
            }
            begun.push((be32(&frame, 0)?, at + 24));
            at += frame.len() as u64;
            // The last of a change says how many pages there are then.
            let pages = be32(&frame, 4)?;
            if pages > 0 {
                self.newer.extend(begun.drain(..));
                self.count = pages;
            }
        }
        drop(reader);
        self.log = Some(log);
        Some(())
    }

    /// Page `number`, from 1.
    fn page(&mut self, number: u32) -> Option<Vec<u8>> {
        if number == 0 || number > self.count {
            return None;
        }
        let mut page = vec![0u8; self.size];
        match (self.newer.get(&number), &mut self.log) {
            (Some(&at), Some(log)) => {
                log.seek(SeekFrom::Start(at)).ok()?;
                log.read_exact(&mut page).ok()?;
            }
            _ => {
                let at = u64::from(number - 1) * self.size as u64;
                self.file.seek(SeekFrom::Start(at)).ok()?;
                self.file.read_exact(&mut page).ok()?;
            }
        }
        Some(page)
    }

    /// Walk the rows of the tree at `root`, in order, until `each` — given
    /// a row's number and its record — has had enough.
    fn rows(&mut self, root: u32, each: &mut dyn FnMut(i64, &[u8]) -> bool) -> Option<()> {
        enum Step {
            Page(u32),
            /// A row of an index, between the pages beside it.
            Row(Vec<u8>),
        }
        let mut next = vec![Step::Page(root)];
        // No page is in a tree twice: a file that says so is broken.
        let mut left = self.count as usize + 1;
        while let Some(step) = next.pop() {
            let number = match step {
                Step::Row(record) => {
                    if !each(0, &record) {
                        return Some(());
                    }
                    continue;
                }
                Step::Page(number) => number,
            };
            left = left.checked_sub(1)?;
            let page = self.page(number)?;
            let head = if number == 1 { 100 } else { 0 };
            let kind = page[head];
            let cells = be16(&page, head + 3)?;
            let inside = matches!(kind, 0x02 | 0x05);
            let cell = |n: usize| be16(&page, head + if inside { 12 } else { 8 } + n * 2);
            match kind {
                0x0d => {
                    for n in 0..cells {
                        let at = cell(n)?;
                        let (length, a) = varint(page.get(at..)?)?;
                        let (row, b) = varint(page.get(at + a..)?)?;
                        let record = self.record(&page, at + a + b, length as usize, true)?;
                        if !each(row as i64, &record) {
                            return Some(());
                        }
                    }
                }
                0x0a => {
                    for n in 0..cells {
                        let at = cell(n)?;
                        let (length, a) = varint(page.get(at..)?)?;
                        let record = self.record(&page, at + a, length as usize, false)?;
                        if !each(0, &record) {
                            return Some(());
                        }
                    }
                }
                0x05 | 0x02 => {
                    // The last first: what is put on last is next.
                    next.push(Step::Page(be32(&page, head + 8)?));
                    for n in (0..cells).rev() {
                        let at = cell(n)?;
                        if kind == 0x02 {
                            let (length, a) = varint(page.get(at + 4..)?)?;
                            let length = length as usize;
                            let record = self.record(&page, at + 4 + a, length, false)?;
                            next.push(Step::Row(record));
                        }
                        next.push(Step::Page(be32(&page, at)?));
                    }
                }
                _ => return None,
            }
        }
        Some(())
    }

    /// The record of `length` bytes that begins at `at` of `page`, with
    /// what of it is in pages of its own.
    fn record(&mut self, page: &[u8], at: usize, length: usize, table: bool) -> Option<Vec<u8>> {
        let usable = self.usable;
        let most = match table {
            true => usable - 35,
            false => (usable - 12) * 64 / 255 - 23,
        };
        if length <= most {
            return page.get(at..at + length).map(<[u8]>::to_vec);
        }
        let least = (usable - 12) * 32 / 255 - 23;
        let here = least + (length - least) % (usable - 4);
        let here = if here <= most { here } else { least };
        let mut record = page.get(at..at + here)?.to_vec();
        let mut over = be32(page, at + here)?;
        let wanted = length.min(MAX_ROW);
        while record.len() < wanted && over != 0 {
            let page = self.page(over)?;
            let take = (wanted - record.len()).min(usable - 4);
            record.extend_from_slice(page.get(4..4 + take)?);
            over = be32(&page, 0)?;
        }
        Some(record)
    }

    /// How many rows the tree at `root` has: `None` where that is more than
    /// is read to find out.
    fn count_rows(&mut self, root: u32) -> Option<u64> {
        let mut next = vec![root];
        let (mut rows, mut seen) = (0u64, 0usize);
        while let Some(number) = next.pop() {
            seen += 1;
            if seen > MAX_COUNTED || seen > self.count as usize {
                return None;
            }
            let page = self.page(number)?;
            let head = if number == 1 { 100 } else { 0 };
            let cells = be16(&page, head + 3)?;
            if matches!(page[head], 0x0a | 0x0d | 0x02) {
                rows += cells as u64;
            }
            if matches!(page[head], 0x05 | 0x02) {
                next.push(be32(&page, head + 8)?);
                for n in 0..cells {
                    next.push(be32(&page, be16(&page, head + 12 + n * 2)?)?);
                }
            }
        }
        Some(rows)
    }
}

/// A value of a record.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Value<'r> {
    Null,
    Int(i64),
    Real(f64),
    Text(&'r [u8]),
    Blob(&'r [u8]),
    /// Past what was read of its row.
    Cut,
}

/// What a record holds, in the order its table stores it.
fn values(record: &[u8]) -> Option<Vec<Value<'_>>> {
    let (head, mut at) = varint(record)?;
    let head = head as usize;
    let mut out = Vec::new();
    let mut from = head;
    while at < head {
        let (kind, took) = varint(record.get(at..)?)?;
        at += took;
        let length = match kind {
            0 | 8 | 9 => 0,
            1..=4 => kind as usize,
            5 => 6,
            6 | 7 => 8,
            10 | 11 => return None,
            _ => usize::try_from((kind - 12) / 2).ok()?,
        };
        let end = from.checked_add(length)?;
        let value = match (record.get(from..end), kind) {
            (_, 0) => Value::Null,
            (_, 8) => Value::Int(0),
            (_, 9) => Value::Int(1),
            (None, 12..) if from < record.len() => match kind % 2 {
                0 => Value::Blob(&record[from..]),
                _ => Value::Text(&record[from..]),
            },
            (None, _) => Value::Cut,
            (Some(bytes), 1..=6) => {
                let start = if bytes[0] & 0x80 != 0 { -1i64 } else { 0 };
                let int = bytes.iter().fold(start, |n, &b| n << 8 | i64::from(b));
                Value::Int(int)
            }
            (Some(bytes), 7) => Value::Real(f64::from_be_bytes(bytes.try_into().ok()?)),
            (Some(bytes), kind) if kind % 2 == 0 => Value::Blob(bytes),
            (Some(bytes), _) => Value::Text(bytes),
        };
        out.push(value);
        from = end;
    }
    Some(out)
}

/// A table as the database's own statement makes it.
#[derive(Default)]
struct Made {
    name: String,
    root: u32,
    columns: Vec<TableColumn>,
    /// Where in a record each column is; `None` for what is not stored:
    /// the row's own number, what is worked out when asked for.
    places: Vec<Option<usize>>,
    /// The column that is the row's number by another name.
    number: Option<usize>,
    /// Which columns hold numbers with a point: a whole one is stored as
    /// if it had none.
    real: Vec<bool>,
}

fn made(name: String, root: u32, statement: &str) -> Made {
    let mut made = Made {
        name,
        root,
        ..Made::default()
    };
    let Some(table) = sql::table_of(statement) else {
        return made;
    };
    let keys = table.primary_key().to_vec();
    let is_key = |name: &str| keys.iter().any(|key| key.eq_ignore_ascii_case(name));
    let tail = statement.rsplit(')').next().unwrap_or_default();
    let tail = tail.to_ascii_lowercase();
    let rowless = tail.contains("without") && tail.contains("rowid");
    for (n, column) in table.columns.iter().enumerate() {
        made.columns.push(TableColumn {
            name: column.name.clone(),
            of: column.ty.clone(),
        });
        made.real.push(is_real(&column.ty));
        let alone = keys.len() == 1 && is_key(&column.name);
        if !rowless && alone && column.ty.eq_ignore_ascii_case("integer") {
            made.number = Some(n);
        }
    }
    // Every column is in the record, in order — the number too, as nothing
    // — but for what is generated and not stored.
    let stored = |n: &usize| {
        let column = &table.columns[*n];
        column.generated.is_none() || is_stored(statement, &column.name)
    };
    let mut order: Vec<usize> = (0..table.columns.len()).filter(stored).collect();
    if rowless {
        // Such a table is its key's index: the key first, then the rest.
        let place = |n: usize| {
            let name = &table.columns[n].name;
            let at = keys.iter().position(|key| key.eq_ignore_ascii_case(name));
            at.unwrap_or(usize::MAX)
        };
        order.sort_by_key(|&n| place(n));
    }
    made.places = vec![None; table.columns.len()];
    for (place, column) in order.into_iter().enumerate() {
        made.places[column] = Some(place);
    }
    made
}

/// Whether SQLite takes a column declared `of` this for one of numbers with
/// a point.
fn is_real(of: &str) -> bool {
    let of = of.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| of.contains(word));
    !has(&["int", "char", "clob", "text", "blob"]) && has(&["real", "floa", "doub"])
}

/// Whether the generated column `name` is kept in its table: said after it.
fn is_stored(statement: &str, name: &str) -> bool {
    let lower = statement.to_ascii_lowercase();
    let Some(at) = lower.find(&name.to_ascii_lowercase()) else {
        return false;
    };
    let rest = &lower[at..];
    let word = |word: &str| rest.find(word).unwrap_or(usize::MAX);
    word("stored") < word("virtual").min(word("generated always as").saturating_add(400))
}

fn write(table: &mut Table, value: Value<'_>, encoding: Encoding) {
    use std::fmt::Write;
    match value {
        Value::Null => table.push("", CellKind::Null),
        Value::Cut => table.push("…", CellKind::Nested),
        Value::Int(int) => table.push_with(CellKind::Number, |out| {
            let _ = write!(out, "{int}");
        }),
        Value::Real(real) => table.push_with(CellKind::Number, |out| {
            let _ = match real.abs() {
                1e15.. => write!(out, "{real:e}"),
                size if size > 0.0 && size < 1e-5 => write!(out, "{real:e}"),
                _ => write!(out, "{real:?}"),
            };
        }),
        Value::Text(bytes) => {
            let short = &bytes[..bytes.len().min(MAX_VALUE)];
            let mut said = encoding.text(short);
            if short.len() < bytes.len() {
                while said.ends_with('\u{fffd}') {
                    said.pop();
                }
                said.push('…');
            }
            table.push(&said, CellKind::Text);
        }
        Value::Blob(bytes) => table.push_with(CellKind::Nested, |out| {
            out.push_str("x'");
            for byte in bytes.iter().take(32) {
                let _ = write!(out, "{byte:02x}");
            }
            out.push_str(if bytes.len() > 32 { "…'" } else { "'" });
        }),
    }
}

/// The write-ahead log beside the database at `path`, where there is one.
fn log_beside(path: &Path) -> Option<Log> {
    let mut name = path.as_os_str().to_owned();
    name.push("-wal");
    let name = PathBuf::from(name);
    // A file of its own, and no way out of the folder.
    let is_file = std::fs::symlink_metadata(&name).is_ok_and(|meta| meta.is_file());
    let log = is_file.then(|| std::fs::File::open(name).ok()).flatten()?;
    Some(Box::new(log))
}

/// The database in `file`, at `path`, or — taken out of what it was packed
/// in — at none: `None` where it cannot be read, encrypted or broken.
pub fn read(file: impl Read + Seek, path: Option<&Path>) -> Option<Database> {
    read_from(file, path.and_then(log_beside))
}

fn read_from<F: Read + Seek>(file: F, log: Option<Log>) -> Option<Database> {
    let mut pages = Pages::open(file, log)?;
    let mut entries: Vec<(String, String, u32, String)> = Vec::new();
    let mut found = Vec::new();
    pages.rows(1, &mut |_, record| {
        found.push(record.to_vec());
        found.len() < 20_000
    })?;
    for record in &found {
        let values = values(record)?;
        let text = |n: usize| match values.get(n) {
            Some(Value::Text(bytes)) => pages.encoding.text(bytes),
            _ => String::new(),
        };
        let root = match values.get(3) {
            Some(Value::Int(root)) => u32::try_from(*root).unwrap_or(0),
            _ => 0,
        };
        entries.push((text(0), text(1), root, text(4)));
    }
    let statements: Vec<&str> = entries
        .iter()
        .filter(|(_, name, _, _)| !name.starts_with("sqlite_"))
        .map(|(.., statement)| statement.as_str())
        .collect();
    let map = sql::of_text(&statements.join(";\n"));
    let mut tables: Vec<Made> = entries
        .iter()
        .filter(|(kind, name, root, _)| {
            kind == "table" && *root > 0 && !name.starts_with("sqlite_")
        })
        .map(|(_, name, root, statement)| made(name.clone(), *root, statement))
        .collect();
    tables.sort_by_key(|table| (table.name.to_lowercase(), table.name.clone()));
    let mut room = Room::new();
    let mut out = Vec::with_capacity(tables.len());
    for (n, made) in tables.iter().enumerate() {
        // As much as is left, shared by those to come: one long table is
        // not all there is to see.
        let share = room.shared(tables.len() - n);
        let table = read_table(&mut pages, made, share);
        room = room.after(&table);
        out.push(table);
    }
    Some(Database { tables: out, map })
}

fn read_table<F: Read + Seek>(pages: &mut Pages<F>, made: &Made, room: Room) -> Table {
    let mut table = Table::named(made.name.clone());
    table.columns = made.columns.clone();
    let encoding = pages.encoding;
    let mut cut = false;
    let read = pages.rows(made.root, &mut |number, record| {
        if room.full(&table) {
            cut = true;
            return false;
        }
        let Some(values) = values(record) else {
            return true;
        };
        match made.columns.is_empty() {
            // Made in a way not read: what is stored, unnamed.
            true => {
                for &value in &values {
                    write(&mut table, value, encoding);
                }
            }
            false => {
                for (n, place) in made.places.iter().enumerate() {
                    let value = match place {
                        _ if made.number == Some(n) => Value::Int(number),
                        // Short of a column added since: nothing.
                        Some(place) => values.get(*place).copied().unwrap_or(Value::Null),
                        None => Value::Null,
                    };
                    let value = match value {
                        Value::Int(int) if made.real[n] => Value::Real(int as f64),
                        value => value,
                    };
                    write(&mut table, value, encoding);
                }
            }
        }
        table.end_row();
        true
    });
    if cut || read.is_none() {
        table.whole = false;
        table.total = pages
            .count_rows(made.root)
            .filter(|&total| total > table.row_count() as u64);
    }
    table
}

#[cfg(test)]
mod tests;
