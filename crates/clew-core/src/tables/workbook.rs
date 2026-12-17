//! Excel workbooks (`.xlsx` and its kin): a zip of XML parts — the list of
//! sheets, the words they share, how each cell is set, and the sheets.
//!
//! A cell is read as Excel shows it: the value last saved, a formula's as
//! much as any other, a date as a date, a share as a percentage, with the
//! decimals its format gives it. Dates are written year first, whatever
//! order the workbook's format has them in. What is only on screen there —
//! colours, widths, charts — is not read, nor are sheets Excel hides.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Seek};
use std::path::Path;

use quick_xml::events::{BytesRef, BytesStart, Event};
use zip::ZipArchive;

use super::{CellKind, MAX_COLUMNS, Room, Table, drop_blank_end, names_columns};

/// Whether `path` names a workbook read here.
pub fn is_workbook(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        ["xlsx", "xlsm", "xltx", "xltm"]
            .iter()
            .any(|k| e.eq_ignore_ascii_case(k))
    })
}

/// The most read of one part, unpacked: a few kilobytes of zip can unpack
/// to as many gigabytes.
const MAX_PART: u64 = 1024 * 1024 * 1024;
/// The most read of the words the sheets share.
const MAX_SHARED: usize = 256 * 1024 * 1024;
/// The most sheets read.
const MAX_SHEETS: usize = 512;
/// How far down an empty row is still a row: one cell in a sheet's last
/// rows is not a million rows over it.
const MAX_ROWS: usize = 1_048_576;

/// The sheets of the workbook in `file`, in its order: `None` for a file
/// that is none, or cannot be read.
pub fn read(file: impl Read + Seek) -> Option<Vec<Table>> {
    let mut zip = ZipArchive::new(file).ok()?;
    let book_path = related(&mut zip, "", "officeDocument")
        .into_values()
        .next()
        .unwrap_or_else(|| "xl/workbook.xml".into());
    let book = read_book(&mut zip, &book_path)?;
    let parts = related(&mut zip, &book_path, "");
    let shared = parts_of_kind(&mut zip, &book_path, "sharedStrings")
        .and_then(|path| read_shared(&mut zip, &path))
        .unwrap_or_default();
    let formats = parts_of_kind(&mut zip, &book_path, "styles")
        .and_then(|path| read_formats(&mut zip, &path))
        .unwrap_or_default();
    let mut room = Room::new();
    let mut tables = Vec::new();
    for sheet in book.sheets.iter().take(MAX_SHEETS) {
        let Some(path) = parts.get(&sheet.part) else {
            continue;
        };
        // A sheet of charts alone, or one that cannot be read, is an empty
        // one by its name.
        let mut table = Table::named(&sheet.name);
        read_sheet(
            &mut zip,
            path,
            &shared,
            &formats,
            book.from_1904,
            room,
            &mut table,
        );
        drop_blank_end(&mut table);
        table.header = names_columns(&table);
        room = room.after(&table);
        tables.push(table);
    }
    (!tables.is_empty()).then_some(tables)
}

/// A part of the zip, unpacked as it is read.
fn part<'z, R: Read + Seek>(
    zip: &'z mut ZipArchive<R>,
    path: &str,
) -> Option<quick_xml::Reader<BufReader<impl Read + use<'z, R>>>> {
    let file = zip.by_name(path).ok()?;
    let mut reader = quick_xml::Reader::from_reader(BufReader::new(file.take(MAX_PART)));
    // Written by hand or by a careless program, an unmatched end is no
    // reason to show nothing.
    reader.config_mut().check_end_names = false;
    Some(reader)
}

/// The parts `of` (a part's path, or "" for the package) names, by the
/// names it has for them: those whose kind ends in `kind`.
fn related<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    of: &str,
    kind: &str,
) -> HashMap<String, String> {
    let (folder, name) = of.rsplit_once('/').unwrap_or(("", of));
    let rels = match folder {
        "" => format!("_rels/{name}.rels"),
        _ => format!("{folder}/_rels/{name}.rels"),
    };
    let mut found = HashMap::new();
    let Some(mut reader) = part(zip, &rels) else {
        return found;
    };
    let mut buf = Vec::new();
    while let Ok(event) = reader.read_event_into(&mut buf) {
        match event {
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == b"Relationship" => {
                let of_kind = attribute(&e, b"Type").is_some_and(|t| t.ends_with(kind));
                if let (true, Some(id), Some(target)) =
                    (of_kind, attribute(&e, b"Id"), attribute(&e, b"Target"))
                {
                    found.insert(id, resolve(folder, &target));
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    found
}

fn parts_of_kind<R: Read + Seek>(zip: &mut ZipArchive<R>, of: &str, kind: &str) -> Option<String> {
    related(zip, of, kind).into_values().next()
}

/// `target`, as a part in `folder` names it, from the zip's top.
fn resolve(folder: &str, target: &str) -> String {
    let mut path: Vec<&str> = match target.strip_prefix('/') {
        Some(_) => Vec::new(),
        None => folder.split('/').filter(|s| !s.is_empty()).collect(),
    };
    for step in target.split('/') {
        match step {
            "" | "." => {}
            ".." => {
                path.pop();
            }
            step => path.push(step),
        }
    }
    path.join("/")
}

/// The value of `e`'s attribute `name`, whatever its prefix.
fn attribute(e: &BytesStart<'_>, name: &[u8]) -> Option<String> {
    let found = e
        .attributes()
        .with_checks(false)
        .flatten()
        .find(|a| a.key.local_name().as_ref() == name)?;
    let raw = std::str::from_utf8(&found.value).ok()?;
    Some(match quick_xml::escape::unescape(raw) {
        Ok(text) => text.into_owned(),
        Err(_) => raw.to_string(),
    })
}

struct Book {
    sheets: Vec<Sheet>,
    /// Its days are counted from 1904, as old Macs' were.
    from_1904: bool,
}

struct Sheet {
    name: String,
    /// What the workbook names its part by.
    part: String,
}

fn read_book<R: Read + Seek>(zip: &mut ZipArchive<R>, path: &str) -> Option<Book> {
    let mut reader = part(zip, path)?;
    let mut book = Book {
        sheets: Vec::new(),
        from_1904: false,
    };
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf).ok()? {
            Event::Start(e) | Event::Empty(e) => match e.local_name().as_ref() {
                b"workbookPr" => {
                    book.from_1904 =
                        attribute(&e, b"date1904").is_some_and(|v| matches!(&*v, "1" | "true"));
                }
                b"sheet" => {
                    // The relationship's id is the one with a prefix; the
                    // sheet's own number is `sheetId`.
                    let hidden = attribute(&e, b"state").is_some_and(|s| s != "visible");
                    if let (false, Some(name), Some(part)) =
                        (hidden, attribute(&e, b"name"), attribute(&e, b"id"))
                    {
                        book.sheets.push(Sheet { name, part });
                    }
                }
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    Some(book)
}

/// What an entity in a text stands for: `&amp;`, `&#10;`.
fn entity(e: &BytesRef<'_>, out: &mut String) {
    if let Ok(Some(c)) = e.resolve_char_ref() {
        out.push(c);
    } else if let Ok(name) = e.decode()
        && let Some(text) = quick_xml::escape::resolve_predefined_entity(&name)
    {
        out.push_str(text);
    }
}

/// Excel writes a character XML has no place for as `_x000D_`, and a text
/// that reads like one with its underscore so written.
fn unescaped(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains("_x") {
        return text.into();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("_x") {
        out.push_str(&rest[..at]);
        let code = rest
            .get(at + 2..at + 7)
            .filter(|code| code.ends_with('_'))
            .and_then(|code| u32::from_str_radix(&code[..4], 16).ok())
            .and_then(char::from_u32);
        match code {
            Some(c) => {
                // A return before a line's end is the end's.
                if c != '\r' {
                    out.push(c);
                }
                rest = &rest[at + 7..];
            }
            None => {
                out.push_str("_x");
                rest = &rest[at + 2..];
            }
        }
    }
    out.push_str(rest);
    out.into()
}

/// The words the sheets' cells name by number.
#[derive(Default)]
struct Shared {
    text: String,
    ends: Vec<usize>,
}

impl Shared {
    fn get(&self, index: usize) -> Option<&str> {
        let end = *self.ends.get(index)?;
        let start = if index == 0 { 0 } else { self.ends[index - 1] };
        self.text.get(start..end)
    }
}

fn read_shared<R: Read + Seek>(zip: &mut ZipArchive<R>, path: &str) -> Option<Shared> {
    let mut reader = part(zip, path)?;
    let mut shared = Shared::default();
    let mut buf = Vec::new();
    while shared.text.len() < MAX_SHARED {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) if e.local_name().as_ref() == b"si" => {
                let text = rich_text(&mut reader, b"si");
                shared.text.push_str(&unescaped(&text));
                shared.ends.push(shared.text.len());
            }
            Ok(Event::Empty(e)) if e.local_name().as_ref() == b"si" => {
                shared.ends.push(shared.text.len());
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    Some(shared)
}

/// The text in an element up to its end `until`: its runs' one after the
/// other, but not how a Japanese name is said over it (`rPh`).
fn rich_text<R: BufRead>(reader: &mut quick_xml::Reader<R>, until: &[u8]) -> String {
    let mut out = String::new();
    let mut buf = Vec::new();
    let (mut in_text, mut said) = (false, false);
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => match e.local_name().as_ref() {
                b"t" => in_text = true,
                b"rPh" => said = true,
                _ => {}
            },
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                b"t" => in_text = false,
                b"rPh" => said = false,
                name if name == until => break,
                _ => {}
            },
            Ok(Event::Text(text)) if in_text && !said => {
                out.push_str(&text.xml10_content().unwrap_or_default());
            }
            Ok(Event::CData(text)) if in_text && !said => {
                out.push_str(&text.xml10_content().unwrap_or_default());
            }
            Ok(Event::GeneralRef(e)) if in_text && !said => entity(&e, &mut out),
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    out
}

/// How a number is written.
#[derive(Debug, Clone, PartialEq, Default)]
enum Format {
    /// As it is.
    #[default]
    General,
    /// A day, a time of it, or both.
    Date {
        day: bool,
        time: bool,
        seconds: bool,
    },
    /// Hours, minutes and seconds gone by: `[h]:mm:ss`.
    Elapsed,
    Number(NumberFormat),
}

#[derive(Debug, Clone, PartialEq, Default)]
struct NumberFormat {
    before: String,
    after: String,
    /// The decimals always written, and the most.
    least: usize,
    most: usize,
    thousands: bool,
    percent: bool,
}

/// Each cell style's format, by its number.
fn read_formats<R: Read + Seek>(zip: &mut ZipArchive<R>, path: &str) -> Option<Vec<Format>> {
    let mut reader = part(zip, path)?;
    let mut own: HashMap<u32, Format> = HashMap::new();
    let mut formats = Vec::new();
    let mut in_cells = false;
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e) | Event::Empty(e)) => match e.local_name().as_ref() {
                b"numFmt" => {
                    let id = attribute(&e, b"numFmtId").and_then(|id| id.parse().ok());
                    if let (Some(id), Some(code)) = (id, attribute(&e, b"formatCode")) {
                        own.insert(id, format_of(&code));
                    }
                }
                b"cellXfs" => in_cells = true,
                b"xf" if in_cells => {
                    let id = attribute(&e, b"numFmtId")
                        .and_then(|id| id.parse().ok())
                        .unwrap_or(0);
                    let format = own.get(&id).cloned();
                    formats.push(format.unwrap_or_else(|| built_in(id)));
                }
                _ => {}
            },
            Ok(Event::End(e)) if e.local_name().as_ref() == b"cellXfs" => break,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    Some(formats)
}

/// The formats a workbook names without saying (ECMA-376, 18.8.30).
fn built_in(id: u32) -> Format {
    format_of(match id {
        1 => "0",
        2 => "0.00",
        3 | 37 | 38 => "#,##0",
        4 | 39 | 40 => "#,##0.00",
        9 => "0%",
        10 => "0.00%",
        14..=17 | 27..=31 | 34..=36 | 50..=58 => "yyyy-mm-dd",
        18 | 20 | 32 => "h:mm",
        19 | 21 | 33 | 45 | 47 => "h:mm:ss",
        22 => "yyyy-mm-dd h:mm",
        46 => "[h]:mm:ss",
        _ => return Format::General,
    })
}

/// A format by its code: what it says of a positive number, which is its
/// first part.
fn format_of(code: &str) -> Format {
    let (mut before, mut after) = (String::new(), String::new());
    // What is written as it stands goes before the digits or after them.
    let mut digits = String::new();
    let (mut day, mut time, mut seconds, mut elapsed) = (false, false, false, false);
    let mut minute_or_month = false;
    let mut percent = false;
    let mut chars = code.chars().peekable();
    let mut literal = |text: &str, digits: &str| match digits.is_empty() {
        true => before.push_str(text),
        false => after.push_str(text),
    };
    while let Some(c) = chars.next() {
        match c {
            ';' => break,
            '"' => {
                let text: String = chars.by_ref().take_while(|&c| c != '"').collect();
                literal(&text, &digits);
            }
            '\\' | '!' => {
                if let Some(c) = chars.next() {
                    literal(&c.to_string(), &digits);
                }
            }
            // Room as wide as a character, and one that fills the cell.
            '_' | '*' => {
                chars.next();
            }
            '[' => {
                let inside: String = chars.by_ref().take_while(|&c| c != ']').collect();
                if let Some(money) = inside.strip_prefix('$') {
                    literal(money.split('-').next().unwrap_or(""), &digits);
                } else if !inside.is_empty()
                    && inside
                        .chars()
                        .all(|c| matches!(c.to_ascii_lowercase(), 'h' | 'm' | 's'))
                {
                    elapsed = true;
                }
            }
            '0' | '#' | '?' | '.' | ',' => digits.push(c),
            '%' => {
                percent = true;
                literal("%", &digits);
            }
            'y' | 'Y' | 'd' | 'D' | 'e' | 'g' => day = true,
            'h' | 'H' => time = true,
            's' | 'S' => {
                time = true;
                seconds = true;
            }
            'm' | 'M' => minute_or_month = true,
            'A' | 'a' if time => {
                // AM/PM, or A/P: the hours are written out of 24.
                while chars.peek().is_some_and(|c| "MmPp/".contains(*c)) {
                    chars.next();
                }
            }
            // A power of ten, a fraction: as the number is.
            'E' | '/' if !digits.is_empty() && !day && !time => return Format::General,
            'G' => return Format::General,
            '@' => return Format::General,
            c => literal(&c.to_string(), &digits),
        }
    }
    if elapsed {
        return Format::Elapsed;
    }
    if day || time || minute_or_month {
        return Format::Date {
            // Months alone, or minutes beside hours.
            day: day || !time,
            time,
            seconds,
        };
    }
    if digits.is_empty() {
        return Format::General;
    }
    let (whole, decimals) = digits.split_once('.').unwrap_or((&digits, ""));
    // A comma at the end divides by a thousand: as the number is, then.
    if whole.ends_with(',') || decimals.ends_with(',') {
        return Format::General;
    }
    Format::Number(NumberFormat {
        before,
        after,
        least: decimals.matches('0').count(),
        most: decimals.len(),
        thousands: whole.contains(','),
        percent,
    })
}

/// `value` as `format` writes it, and whether what is written is a number.
fn written(value: f64, format: &Format, from_1904: bool) -> String {
    match format {
        Format::General => plain(value),
        Format::Elapsed => {
            let seconds = (value * 86_400.0).round().abs() as u64;
            let sign = if value < 0.0 { "-" } else { "" };
            format!(
                "{sign}{}:{:02}:{:02}",
                seconds / 3600,
                seconds / 60 % 60,
                seconds % 60
            )
        }
        Format::Date { day, time, seconds } => {
            dated(value, *day, *time, *seconds, from_1904).unwrap_or_else(|| plain(value))
        }
        Format::Number(format) => {
            let value = if format.percent { value * 100.0 } else { value };
            let mut digits = fixed(value.abs(), format.most);
            let least = match digits.find('.') {
                Some(dot) => dot + 1 + format.least,
                None => digits.len(),
            };
            while digits.len() > least && digits.ends_with('0') {
                digits.pop();
            }
            if digits.ends_with('.') {
                digits.pop();
            }
            if format.thousands {
                digits = grouped(&digits);
            }
            let sign = if value < 0.0 && digits.bytes().any(|b| (b'1'..=b'9').contains(&b)) {
                "-"
            } else {
                ""
            };
            format!("{sign}{}{digits}{}", format.before, format.after)
        }
    }
}

/// `value` with `decimals` of them, rounded as the number is written — not
/// as it is held: 2.675, held a little under, is 2.68.
fn fixed(value: f64, decimals: usize) -> String {
    let decimals = decimals.min(30);
    let shortest = plain(value);
    let nudged = shortest
        .split_once('.')
        .filter(|(_, d)| d.len() == decimals + 1 && d.ends_with('5'))
        .and_then(|_| format!("{shortest}1").parse().ok())
        .unwrap_or(value);
    format!("{nudged:.decimals$}")
}

/// `digits` with its thousands set apart.
fn grouped(digits: &str) -> String {
    let (whole, rest) = digits.split_at(digits.find('.').unwrap_or(digits.len()));
    let mut out = String::with_capacity(digits.len() + whole.len() / 3);
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out + rest
}

/// `value` with no format of its own: to the 15 digits Excel keeps, so
/// that 0.1 + 0.2 is 0.3.
fn plain(value: f64) -> String {
    if !value.is_finite() {
        return value.to_string();
    }
    if value == 0.0 {
        return "0".into();
    }
    let rounded: f64 = format!("{value:.14e}").parse().unwrap_or(value);
    let size = rounded.abs();
    if (1e-9..1e15).contains(&size) {
        format!("{rounded}")
    } else {
        format!("{rounded:E}")
    }
}

/// The day and time `serial` days are from the workbook's first, the year
/// first: `None` for one no calendar has.
fn dated(serial: f64, day: bool, time: bool, seconds: bool, from_1904: bool) -> Option<String> {
    if !(0.0..2_958_466.0).contains(&serial) {
        return None;
    }
    // To the nearest second — or minute, where that is all that is shown.
    let step = if seconds { 1.0 } else { 60.0 };
    let total = ((serial * 86_400.0 / step).round() * step) as i64;
    let (days, clock) = (total.div_euclid(86_400), total.rem_euclid(86_400));
    let mut out = String::new();
    if day {
        // Excel counts a 29th of February 1900 there was none of: the days
        // before it are one further on.
        let since_1970 = match from_1904 {
            true => days - 24_107,
            false if days < 60 => days - 25_568,
            false => days - 25_569,
        };
        let (year, month, day) = civil(since_1970);
        out = format!("{year:04}-{month:02}-{day:02}");
    }
    // A time of midnight on a day with one, said by its format, is said.
    if time {
        if day {
            out.push(' ');
        }
        out.push_str(&format!("{:02}:{:02}", clock / 3600, clock / 60 % 60));
        if seconds {
            out.push_str(&format!(":{:02}", clock % 60));
        }
    }
    Some(out)
}

/// The year, month and day `days` after the first of January 1970, in the
/// calendar used now (Howard Hinnant's `civil_from_days`).
pub(super) fn civil(days: i64) -> (i64, u32, u32) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let of_era = days.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let day = (of_year - (153 * month + 2) / 5 + 1) as u32;
    let month = if month < 10 { month + 3 } else { month - 9 } as u32;
    (year + era * 400 + i64::from(month <= 2), month, day)
}

/// The row and column a cell's name says it is at, from 0: `B7`.
fn place(name: &str) -> Option<(usize, usize)> {
    let letters = name.bytes().take_while(u8::is_ascii_alphabetic).count();
    if letters == 0 || letters > 3 {
        return None;
    }
    let column = name[..letters].bytes().fold(0usize, |column, b| {
        column * 26 + (b.to_ascii_uppercase() - b'A') as usize + 1
    });
    let row: usize = name[letters..].parse().ok()?;
    Some((row.checked_sub(1)?, column - 1))
}

/// Read the sheet at `path` into `table`, as far as there is `room`: its
/// rows from the first, those with nothing in them too, so that each is at
/// its own number.
fn read_sheet<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    path: &str,
    shared: &Shared,
    formats: &[Format],
    from_1904: bool,
    room: Room,
    table: &mut Table,
) {
    let Some(mut reader) = part(zip, path) else {
        return;
    };
    let mut buf = Vec::new();
    // The row being read, and the column after its last cell.
    let mut row: Option<usize> = None;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => match e.local_name().as_ref() {
                b"row" => {
                    if room.full(table) {
                        table.whole = false;
                        return;
                    }
                    let at = attribute(&e, b"r")
                        .and_then(|r| r.parse::<usize>().ok())
                        .and_then(|r| r.checked_sub(1))
                        .unwrap_or(table.row_count());
                    row = Some(at);
                }
                b"c" => {
                    let at = attribute(&e, b"r").and_then(|r| place(&r));
                    let style = attribute(&e, b"s")
                        .and_then(|s| s.parse::<usize>().ok())
                        .and_then(|s| formats.get(s));
                    let kind = attribute(&e, b"t").unwrap_or_default();
                    let (value, inline) = read_cell(&mut reader);
                    let Some(at_row) = at.map(|(row, _)| row).or(row) else {
                        continue;
                    };
                    // A row before one already read is none of a sheet.
                    if at_row < table.row_count() || at_row >= MAX_ROWS {
                        continue;
                    }
                    while table.row_count() < at_row {
                        table.end_row();
                    }
                    let column = at.map_or(table.open_cells(), |(_, column)| column);
                    if column < table.open_cells() || column >= MAX_COLUMNS {
                        continue;
                    }
                    let general = Format::General;
                    let (text, kind) = shown(
                        &value,
                        inline,
                        &kind,
                        shared,
                        style.unwrap_or(&general),
                        from_1904,
                    );
                    // A cell only coloured in is none: a sheet's width is
                    // that of what is written in it.
                    if text.is_empty() {
                        continue;
                    }
                    while table.open_cells() < column {
                        table.push("", CellKind::Text);
                    }
                    table.push(&text, kind);
                }
                _ => {}
            },
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                b"row" => {
                    if table.open_cells() > 0 {
                        table.end_row();
                    }
                    row = None;
                }
                b"sheetData" => return,
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => {
                table.drop_open_row();
                return;
            }
            _ => {}
        }
        buf.clear();
    }
}

/// A cell up to its end: its value as it is kept, and the text written in
/// the cell itself, where it is (`inlineStr`).
fn read_cell<R: BufRead>(reader: &mut quick_xml::Reader<R>) -> (String, Option<String>) {
    let mut value = String::new();
    let mut inline = None;
    let mut in_value = false;
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => match e.local_name().as_ref() {
                b"v" => in_value = true,
                b"is" => inline = Some(rich_text(reader, b"is")),
                _ => {}
            },
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                b"v" => in_value = false,
                b"c" => break,
                _ => {}
            },
            Ok(Event::Text(text)) if in_value => {
                value.push_str(&text.xml10_content().unwrap_or_default());
            }
            Ok(Event::GeneralRef(e)) if in_value => entity(&e, &mut value),
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    (value, inline)
}

/// A cell's text, and what it holds, from its value as kept.
fn shown(
    value: &str,
    inline: Option<String>,
    kind: &str,
    shared: &Shared,
    format: &Format,
    from_1904: bool,
) -> (String, CellKind) {
    let text = |text: &str| (unescaped(text).into_owned(), CellKind::Text);
    match kind {
        "s" => {
            let index = value.trim().parse::<usize>().ok();
            let found = index.and_then(|index| shared.get(index)).unwrap_or("");
            (found.to_string(), CellKind::Text)
        }
        "inlineStr" => text(&inline.unwrap_or_default()),
        "str" => text(value),
        "b" => match value.trim() {
            "1" | "true" => ("TRUE".into(), CellKind::Bool),
            "0" | "false" => ("FALSE".into(), CellKind::Bool),
            _ => (String::new(), CellKind::Text),
        },
        "e" => (value.to_string(), CellKind::Error),
        // A day as it is written: `2024-03-05T00:00:00`.
        "d" => (
            value.trim_end_matches("T00:00:00").replace('T', " "),
            CellKind::Text,
        ),
        _ => match value.trim().parse::<f64>() {
            Ok(number) => (
                written(number, format, from_1904),
                match format {
                    Format::Date { .. } => CellKind::Text,
                    _ => CellKind::Number,
                },
            ),
            Err(_) => text(value),
        },
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Write};

    use super::*;

    /// A workbook of these parts, zipped.
    fn zipped(parts: &[(&str, &str)]) -> Cursor<Vec<u8>> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (path, text) in parts {
            zip.start_file(*path, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap()
    }

    const RELS: &str = r#"<Relationships><Relationship Id="rId1" Type="http://x/officeDocument" Target="xl/workbook.xml"/></Relationships>"#;
    const BOOK_RELS: &str = r#"<Relationships>
        <Relationship Id="rId1" Type="http://x/worksheet" Target="worksheets/sheet1.xml"/>
        <Relationship Id="rId2" Type="http://x/worksheet" Target="/xl/worksheets/sheet2.xml"/>
        <Relationship Id="rId3" Type="http://x/worksheet" Target="worksheets/sheet3.xml"/>
        <Relationship Id="rId4" Type="http://x/sharedStrings" Target="sharedStrings.xml"/>
        <Relationship Id="rId5" Type="http://x/styles" Target="styles.xml"/>
    </Relationships>"#;
    const BOOK: &str = r#"<x:workbook xmlns:x="m" xmlns:r="r"><x:sheets>
        <x:sheet name="Sales &amp; Tax" sheetId="1" r:id="rId1"/>
        <x:sheet name="Notes" sheetId="2" r:id="rId2"/>
        <x:sheet name="Working" sheetId="3" state="hidden" r:id="rId3"/>
    </x:sheets></x:workbook>"#;

    fn cells(table: &Table, row: usize) -> Vec<&str> {
        (0..table.row_len(row))
            .map(|column| table.cell(row, column).text)
            .collect()
    }

    #[test]
    fn a_workbooks_sheets_are_read_as_excel_shows_them() {
        let sheets = read(zipped(&[
            ("_rels/.rels", RELS),
            ("xl/workbook.xml", BOOK),
            ("xl/_rels/workbook.xml.rels", BOOK_RELS),
            (
                "xl/sharedStrings.xml",
                r#"<sst><si><t>Name</t></si><si><r><t>Pr</t></r><r><t xml:space="preserve">ice </t></r></si><si><t>Day</t></si><si><t>Share</t></si><si><t>R&amp;D &#233;_x000D_&#10;two</t><rPh><t>said</t></rPh></si></sst>"#,
            ),
            (
                "xl/styles.xml",
                r##"<styleSheet><numFmts><numFmt numFmtId="164" formatCode="&quot;$&quot;#,##0.00;[Red]-1"/></numFmts><cellStyleXfs><xf numFmtId="9"/></cellStyleXfs><cellXfs><xf numFmtId="0"/><xf numFmtId="164"/><xf numFmtId="14"/><xf numFmtId="10"/></cellXfs></styleSheet>"##,
            ),
            (
                "xl/worksheets/sheet1.xml",
                r#"<worksheet><sheetData>
                <row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c><c r="C1" t="s"><v>2</v></c><c r="D1" t="s"><v>3</v></c></row>
                <row r="2"><c r="A2" t="s"><v>4</v></c><c r="B2" s="1"><f>A1*2</f><v>1234.5</v></c><c r="C2" s="2"><v>45356</v></c><c r="D2" s="3"><v>0.1234</v></c></row>
                <row r="4"><c r="B4"><v>0.30000000000000004</v></c><c r="C4" t="b"><v>1</v></c><c r="D4" t="e"><v>#DIV/0!</v></c><c r="F4" s="1"/></row>
                </sheetData></worksheet>"#,
            ),
            (
                "xl/worksheets/sheet2.xml",
                r#"<worksheet><sheetData><row><c t="inlineStr"><is><t>No places</t></is></c><c t="str"><v>a&lt;b</v></c></row></sheetData></worksheet>"#,
            ),
        ]))
        .expect("a workbook");
        assert_eq!(
            sheets.iter().map(|s| &s.name[..]).collect::<Vec<_>>(),
            ["Sales & Tax", "Notes"],
            "a hidden sheet is left out, as Excel leaves it"
        );
        let sales = &sheets[0];
        assert!(sales.header);
        assert_eq!(cells(sales, 0), ["Name", "Price ", "Day", "Share"]);
        assert_eq!(
            cells(sales, 1),
            ["R&D é\ntwo", "$1,234.50", "2024-03-05", "12.34%"]
        );
        assert!(cells(sales, 2).is_empty(), "each row is at its own number");
        assert_eq!(cells(sales, 3), ["", "0.3", "TRUE", "#DIV/0!"]);
        assert_eq!(sales.cell(3, 3).kind, CellKind::Error);
        assert_eq!(sales.cell(1, 1).kind, CellKind::Number);
        assert_eq!(cells(&sheets[1], 0), ["No places", "a<b"]);
    }

    #[test]
    fn what_is_no_workbook_is_none() {
        assert!(read(Cursor::new(b"PK\x03\x04 and no more".to_vec())).is_none());
        assert!(read(zipped(&[("word/document.xml", "<w/>")])).is_none());
    }

    #[test]
    fn numbers_are_written_by_their_format() {
        let as_written = |value: f64, code: &str| written(value, &format_of(code), false);
        for (value, code, text) in [
            (1234.5, "General", "1234.5"),
            (1234.5, "0", "1235"),
            (2.675, "0.00", "2.68"),
            (1234567.891, "#,##0.0", "1,234,567.9"),
            (1.5, "0.###", "1.5"),
            (2.0, "0.###", "2"),
            (-0.5, "0%", "-50%"),
            (-0.001, "0.0", "0.0"),
            (12.0, "[$€-407] #,##0.00", "€ 12.00"),
            (12.0, "_(* #,##0.00_);_(* (#,##0.00)", "12.00"),
            (3.0, "0\" kg\"", "3 kg"),
            (12345.0, "0.00E+00", "12345"),
            (1.5, "[h]:mm:ss", "36:00:00"),
            (45356.75, "m/d/yy h:mm AM/PM", "2024-03-05 18:00"),
            (45356.0, "mmm-yy", "2024-03-05"),
            (0.5, "h:mm:ss", "12:00:00"),
            (1.0, "yyyy\\-mm\\-dd", "1900-01-01"),
            (61.0, "yyyy", "1900-03-01"),
            (1e20, "General", "1E20"),
            (1e-12, "General", "1E-12"),
        ] {
            assert_eq!(as_written(value, code), text, "{value} as {code}");
        }
        // A day counted from 1904.
        let day = format_of("yyyy-mm-dd");
        assert_eq!(written(0.0, &day, true), "1904-01-01");
        // Ones no calendar has are the numbers they are.
        assert_eq!(written(-3.0, &day, false), "-3");
    }

    #[test]
    fn a_cells_place_is_its_name() {
        assert_eq!(place("A1"), Some((0, 0)));
        assert_eq!(place("AB12"), Some((11, 27)));
        assert_eq!(place("XFD1048576"), Some((1_048_575, 16_383)));
        for name in ["", "12", "A", "A0", "ABCD1"] {
            assert_eq!(place(name), None, "{name}");
        }
    }

    #[test]
    fn days_are_the_calendars() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(-1), (1969, 12, 31));
        assert_eq!(civil(19_787), (2024, 3, 5));
        assert_eq!(civil(11_016), (2000, 2, 29));
    }

    #[test]
    fn characters_written_by_their_codes_are_read_back() {
        assert_eq!(unescaped("a_x000D_\nb"), "a\nb");
        assert_eq!(unescaped("_x005F_x0041_"), "_x0041_");
        assert_eq!(unescaped("my_xray"), "my_xray");
        assert_eq!(unescaped("_x00é"), "_x00é");
    }
}
