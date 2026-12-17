//! Data files read as tables, to be shown as rows and columns: comma- and
//! tab-separated values ([`delimited`]), Excel workbooks ([`workbook`]) and
//! Parquet files ([`parquet`]).
//!
//! Each is read where the file is and only as far as it is shown
//! ([`MAX_CELLS`], [`MAX_TEXT`]): a file of any size opens at its first
//! rows, where one past what is read as text had no view at all. What is
//! read of it is a [`Table`], its cells text already.

pub mod archive;
pub mod delimited;
pub mod model;
pub mod parquet;
pub mod sqlite;
pub mod workbook;

pub use clew_protocol::{Cell, CellKind, Holds, Sheets, Table, TableColumn};

/// The most cells read of a file, over all its sheets.
pub const MAX_CELLS: usize = 1_500_000;
/// The most text its cells hold, in bytes, over all its sheets.
pub const MAX_TEXT: usize = 48 * 1024 * 1024;
/// The most columns read of a row.
pub const MAX_COLUMNS: usize = 16_384;

/// How much more may be read of a file, as its sheets are.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Room {
    cells: usize,
    text: usize,
}

impl Room {
    pub(crate) fn new() -> Room {
        Room {
            cells: MAX_CELLS,
            text: MAX_TEXT,
        }
    }

    /// Whether `table`, as read so far, has none left.
    pub(crate) fn full(&self, table: &Table) -> bool {
        table.cell_count() >= self.cells || table.text_len() >= self.text
    }

    /// What is left for one of `among` that are to share it.
    pub(crate) fn shared(self, among: usize) -> Room {
        let among = among.max(1);
        Room {
            cells: self.cells / among,
            text: self.text / among,
        }
    }

    /// What is left after `table`.
    pub(crate) fn after(self, table: &Table) -> Room {
        Room {
            cells: self.cells.saturating_sub(table.cell_count()),
            text: self.text.saturating_sub(table.text_len()),
        }
    }
}

/// Whether the first of `table`'s rows names its columns: every cell of it
/// words, no two the same — but for a corner left blank, where the rows
/// have names of their own — with rows under it.
pub fn names_columns(table: &Table) -> bool {
    let columns = table.column_count();
    if table.row_count() < 2 || columns == 0 || table.row_len(0) < columns {
        return false;
    }
    let mut seen = std::collections::HashSet::new();
    (0..columns).all(|column| {
        let cell = table.cell(0, column);
        let text = cell.text.trim();
        if text.is_empty() {
            return column == 0 && columns > 1;
        }
        cell.kind == CellKind::Text
            && text.len() <= 120
            && !text.contains('\n')
            && !text.starts_with(|c: char| c.is_ascii_digit() && looks_dated(text))
            && seen.insert(text)
    })
}

/// Whether `text` reads as a date, as a file writes one: `2024-03-05`,
/// `5/3/2024 10:00`. No column is named one.
fn looks_dated(text: &str) -> bool {
    let day = text.split([' ', 'T']).next().unwrap_or(text);
    let parts: Vec<&str> = day.split(['-', '/', '.']).collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

/// What a cell written as `text` holds: a number is one a program would
/// read as one, not a code that begins with a zero or a date.
pub fn kind_of(text: &str) -> CellKind {
    let trimmed = text.trim();
    match trimmed {
        "true" | "false" | "True" | "False" | "TRUE" | "FALSE" => CellKind::Bool,
        _ if number(trimmed).is_some() => CellKind::Number,
        _ => CellKind::Text,
    }
}

/// The number `text` is, if it is one: `-1.5e3`, `12%`, `1,234.5`.
pub fn number(text: &str) -> Option<f64> {
    let text = text.trim();
    let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
    let first = *digits.as_bytes().first()?;
    if !(first.is_ascii_digit() || first == b'.') {
        // A sum of money: its sign before the amount, or the minus before
        // both.
        let amount = digits.strip_prefix(['$', '€', '£', '¥'])?.trim_start();
        let value = plain_number(amount)?;
        return Some(if text.starts_with('-') { -value } else { value });
    }
    if let Some(percent) = text.strip_suffix('%') {
        return plain_number(percent.trim_end());
    }
    plain_number(text)
}

fn plain_number(text: &str) -> Option<f64> {
    let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
    let bytes = digits.as_bytes();
    let first = *bytes.first()?;
    if !(first.is_ascii_digit() || first == b'.') {
        return None;
    }
    // `007`, `02139`: a code, its zeros part of it.
    if first == b'0' && bytes.get(1).is_some_and(u8::is_ascii_digit) {
        return None;
    }
    if digits.contains(',') {
        // Thousands set apart, three digits at a time.
        let whole = digits.split('.').next().unwrap_or(digits);
        let mut groups = whole.split(',');
        let lead = groups.next()?;
        let all = |group: &str| group.bytes().all(|b| b.is_ascii_digit());
        if lead.is_empty()
            || lead.len() > 3
            || !all(lead)
            || !groups.all(|group| group.len() == 3 && all(group))
        {
            return None;
        }
        return text.replace(',', "").parse().ok();
    }
    // `parse` takes `infinity` and `nan` too; neither begins with a digit.
    text.parse().ok()
}

/// Leave out the rows of no cells at `table`'s end: blank lines, or a row
/// with nothing written in it.
fn drop_blank_end(table: &mut Table) {
    while let Some(last) = table.row_count().checked_sub(1)
        && table.row_len(last) == 0
    {
        table.drop_last_row();
    }
}

/// `cell`'s text, as it stands in text of cells set apart by tabs: what a
/// spreadsheet takes when it is pasted. One with a tab, a line break or a
/// quote in it is quoted.
pub fn pasted(cell: &str) -> std::borrow::Cow<'_, str> {
    if cell.contains(['\t', '\n', '\r']) || cell.starts_with('"') {
        format!("\"{}\"", cell.replace('"', "\"\"")).into()
    } else {
        cell.into()
    }
}

/// A column's name by its place, as a spreadsheet names it: A, B … Z, AA.
pub fn letters(column: usize) -> String {
    let mut name = Vec::new();
    let mut left = column + 1;
    while left > 0 {
        left -= 1;
        name.push(b'A' + (left % 26) as u8);
        left /= 26;
    }
    name.reverse();
    String::from_utf8(name).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(rows: &[&[&str]]) -> Table {
        let mut table = Table::named("");
        for row in rows {
            for cell in *row {
                table.push(cell, kind_of(cell));
            }
            table.end_row();
        }
        table
    }

    #[test]
    fn columns_are_lettered_as_a_spreadsheet_letters_them() {
        let named = [(0, "A"), (25, "Z"), (26, "AA"), (51, "AZ"), (701, "ZZ")];
        for (column, name) in named {
            assert_eq!(letters(column), name);
        }
        assert_eq!(letters(702), "AAA");
        assert_eq!(letters(16_383), "XFD");
    }

    #[test]
    fn a_number_is_what_a_program_would_read_as_one() {
        for (text, value) in [
            ("0", 0.0),
            ("-1.5", -1.5),
            ("+3", 3.0),
            (".5", 0.5),
            ("1e3", 1000.0),
            ("0.25", 0.25),
            ("1,234,567.5", 1_234_567.5),
            ("12.5%", 12.5),
            ("$1,200", 1200.0),
            ("-$5", -5.0),
            (" 7 ", 7.0),
        ] {
            assert_eq!(number(text), Some(value), "{text}");
        }
        for text in [
            "",
            "-",
            "007",
            "02139",
            "1,2",
            "1,23,456",
            "12a",
            "nan",
            "inf",
            "infinity",
            "e5",
            "2024-03-05",
            "1.2.3",
            "$",
            "a1",
            ",5",
        ] {
            assert_eq!(number(text), None, "{text}");
        }
        assert_eq!(kind_of("TRUE"), CellKind::Bool);
        assert_eq!(kind_of("yes"), CellKind::Text);
    }

    #[test]
    fn a_row_of_names_names_the_columns() {
        assert!(names_columns(&table(&[&["id", "name"], &["1", "a"]])));
        // The corner over the rows' own names is left blank.
        assert!(names_columns(&table(&[&["", "x", "y"], &["0", "1", "2"]])));
        // Values, a title over a table, the same name twice, a lone row,
        // days: no names.
        assert!(!names_columns(&table(&[&["1", "a"], &["2", "b"]])));
        assert!(!names_columns(&table(&[
            &["Scores 2024"],
            &["name", "score"],
            &["a", "1"]
        ])));
        assert!(!names_columns(&table(&[&["a", "a"], &["b", "c"]])));
        assert!(!names_columns(&table(&[&["id", "name"]])));
        assert!(!names_columns(&table(&[
            &["2024-01-01", "open"],
            &["2024-01-02", "shut"]
        ])));
        assert!(names_columns(&table(&[&["2nd", "3rd"], &["1", "2"]])));
        assert!(!names_columns(&Table::named("")));
    }

    #[test]
    fn a_cell_is_quoted_where_it_would_come_apart() {
        assert_eq!(pasted("plain, text"), "plain, text");
        assert_eq!(pasted("two\nlines"), "\"two\nlines\"");
        assert_eq!(pasted("\"so\""), "\"\"\"so\"\"\"");
    }
}
