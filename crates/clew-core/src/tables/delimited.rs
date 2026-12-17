//! Values set apart by commas, tabs or whatever the file sets them apart
//! by, a row a line (RFC 4180, and what is written loosely after it).

use std::path::Path;

use super::{CellKind, MAX_COLUMNS, Room, Table, drop_blank_end, kind_of, names_columns};

/// Whether `path` names a file of delimited values.
pub fn is_delimited(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        ["csv", "tsv", "tab", "psv"]
            .iter()
            .any(|k| e.eq_ignore_ascii_case(k))
    })
}

/// The rows of a file, and the line of it each begins on (from 0).
#[derive(Debug, Clone)]
pub struct Rows {
    pub table: Table,
    pub lines: Vec<u32>,
}

/// `text`, the file `path`'s, as rows — `whole`, or cut short at a line's
/// end: then its last row, which may go on past the cut, is left out.
pub fn read(path: &Path, text: &str, whole: bool) -> Rows {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let delimiter = delimiter_of(path, text);
    let mut rows = split(text, delimiter, Room::new(), usize::MAX);
    if !whole {
        rows.table.whole = false;
        rows.table.drop_last_row();
    }
    drop_blank_end(&mut rows.table);
    rows.lines.truncate(rows.table.row_count());
    rows.table.header = names_columns(&rows.table);
    rows
}

/// How far into a file its delimiter is looked for.
const SNIFF_BYTES: usize = 64 * 1024;
const SNIFF_ROWS: usize = 30;

/// What sets `text`'s values apart: a tab in a `.tsv`, and else the one
/// that cuts its first rows into as many cells each — a "CSV" written where
/// the comma is the decimal's is cut by semicolons.
fn delimiter_of(path: &Path, text: &str) -> u8 {
    let named = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    if matches!(named.as_deref(), Some("tsv" | "tab")) {
        return b'\t';
    }
    let mut end = text.len().min(SNIFF_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let sample = &text[..end];
    let score = |delimiter: u8| {
        let rows = split(sample, delimiter, Room::new(), SNIFF_ROWS).table;
        let mut widths = std::collections::HashMap::<usize, usize>::new();
        for row in 0..rows.row_count() {
            *widths.entry(rows.row_len(row)).or_default() += 1;
        }
        widths
            .into_iter()
            .filter(|&(width, _)| width > 1)
            .map(|(width, rows)| (rows, width))
            .max()
            .unwrap_or((0, 0))
    };
    // The first of them where they do as well: `max_by_key` keeps the last.
    [b'|', b'\t', b';', b',']
        .into_iter()
        .max_by_key(|&delimiter| score(delimiter))
        .unwrap_or(b',')
}

/// How many quotes that never close are taken as plain text before every
/// quote after them is: each costs a look to the file's end.
const MAX_STRAY_QUOTES: usize = 8;

/// Cut `text` at `delimiter` and its lines' ends, into at most `most` rows.
/// A quote that begins a cell runs to the one that closes it, over
/// delimiters and line breaks alike, two of them standing for one. One that
/// nothing closes is no quote: it took the rest of the file for one cell.
fn split(text: &str, delimiter: u8, room: Room, most: usize) -> Rows {
    let bytes = text.as_bytes();
    let mut table = Table::named("");
    let mut lines = Vec::new();
    let mut at = 0;
    let mut line = 0u32;
    let mut stray = 0;
    while at < bytes.len() {
        if table.row_count() == most || room.full(&table) {
            table.whole = false;
            break;
        }
        lines.push(line);
        // A row: its cells to the line's end.
        loop {
            let quoted = (bytes.get(at) == Some(&b'"') && stray < MAX_STRAY_QUOTES)
                .then(|| quoted_end(bytes, at, delimiter))
                .flatten();
            if bytes.get(at) == Some(&b'"') && quoted.is_none() {
                stray += 1;
            }
            let end = match quoted {
                Some((close, end)) => {
                    let inner = &text[at + 1..close];
                    line += inner.bytes().filter(|&b| b == b'\n').count() as u32;
                    add(&mut table, |out| {
                        let mut parts = inner.split("\"\"");
                        out.push_str(parts.next().unwrap_or_default());
                        for part in parts {
                            out.push('"');
                            out.push_str(part);
                        }
                        // What stands after the closing quote is kept.
                        out.push_str(&text[close + 1..end]);
                    });
                    end
                }
                None => {
                    let end = cell_end(bytes, at, delimiter);
                    add(&mut table, |out| out.push_str(&text[at..end]));
                    end
                }
            };
            at = end;
            if bytes.get(at) == Some(&delimiter) {
                at += 1;
                continue;
            }
            break;
        }
        // The line's end, `\r\n` one.
        if bytes.get(at) == Some(&b'\r') {
            at += 1;
        }
        if bytes.get(at) == Some(&b'\n') {
            at += 1;
        }
        line += 1;
        // A blank line is a row of no cells, not of one blank one.
        if table.open_cells() == 1 && table.last_text().is_empty() {
            table.drop_open_row();
        }
        table.end_row();
    }
    Rows { table, lines }
}

/// Add a cell, what it holds told by its text. Past [`MAX_COLUMNS`] none.
fn add(table: &mut Table, write: impl FnOnce(&mut String)) {
    if table.open_cells() >= MAX_COLUMNS {
        return;
    }
    table.push_with(CellKind::Text, write);
    let kind = kind_of(table.last_text());
    table.set_last_kind(kind);
}

/// Where the cell from `at` ends: at the delimiter, or the line's end.
fn cell_end(bytes: &[u8], at: usize, delimiter: u8) -> usize {
    bytes[at..]
        .iter()
        .position(|&b| b == delimiter || b == b'\n' || b == b'\r')
        .map_or(bytes.len(), |n| at + n)
}

/// The quoted cell from the quote at `at`: where its closing quote is, and
/// where the cell ends. `None` for a quote nothing closes.
fn quoted_end(bytes: &[u8], at: usize, delimiter: u8) -> Option<(usize, usize)> {
    let mut from = at + 1;
    loop {
        let close = from + bytes.get(from..)?.iter().position(|&b| b == b'"')?;
        if bytes.get(close + 1) == Some(&b'"') {
            from = close + 2;
            continue;
        }
        return Some((close, cell_end(bytes, close + 1, delimiter)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cells(path: &str, text: &str) -> Vec<Vec<String>> {
        let table = read(Path::new(path), text, true).table;
        (0..table.row_count())
            .map(|row| {
                (0..table.row_len(row))
                    .map(|column| table.cell(row, column).text.to_string())
                    .collect()
            })
            .collect()
    }

    #[test]
    fn rows_are_cut_at_commas_and_lines() {
        assert_eq!(
            cells("a.csv", "id,name\r\n1,Ada\r\n2,\r\n"),
            [vec!["id", "name"], vec!["1", "Ada"], vec!["2", ""]]
        );
        // No line end after the last row; a Mac's old line ends.
        assert_eq!(cells("a.csv", "a,b\rc,d"), [["a", "b"], ["c", "d"]]);
        assert!(cells("a.csv", "").is_empty());
        // A byte-order mark is none of the first name.
        assert_eq!(cells("a.csv", "\u{feff}a,b\n1,2\n")[0], ["a", "b"]);
    }

    #[test]
    fn a_quoted_cell_keeps_its_commas_lines_and_quotes() {
        let text = "a,b\n\"x, y\",\"one\ntwo\"\n\"say \"\"hi\"\"\",\"\"\nlast,1\n";
        let rows = read(Path::new("a.csv"), text, true);
        assert_eq!(rows.table.cell(1, 0).text, "x, y");
        assert_eq!(rows.table.cell(1, 1).text, "one\ntwo");
        assert_eq!(rows.table.cell(2, 0).text, "say \"hi\"");
        assert_eq!(rows.table.cell(2, 1).text, "");
        // The line each row begins on, past the break in a cell.
        assert_eq!(rows.lines, [0, 1, 3, 4]);
        assert!(rows.table.header);
    }

    #[test]
    fn a_quote_nothing_closes_is_text() {
        assert_eq!(
            cells("a.csv", "a,b\n\"5 in,1\n6 in,2\n"),
            [["a", "b"], ["\"5 in", "1"], ["6 in", "2"]]
        );
        // One inside a cell begins nothing, and words after a closing one
        // are kept.
        assert_eq!(cells("a.csv", "5\" pipe,1\n")[0], ["5\" pipe", "1"]);
        assert_eq!(cells("a.csv", "\"a\" b,1\n")[0], ["a b", "1"]);
    }

    #[test]
    fn the_delimiter_is_the_files_own() {
        assert_eq!(
            cells("a.csv", "name;price\nTea;1,50\nMilk;0,90\n")[1],
            ["Tea", "1,50"]
        );
        assert_eq!(cells("a.tsv", "a\tb, c\n1\t2\n")[0], ["a", "b, c"]);
        assert_eq!(cells("a.csv", "a|b\n1|2\n")[1], ["1", "2"]);
        // One column: there is none.
        assert_eq!(cells("a.csv", "word\none\ntwo\n")[2], ["two"]);
    }

    #[test]
    fn a_blank_line_is_a_row_of_nothing() {
        let rows = read(Path::new("a.csv"), "a,b\n\n1,2\n", true);
        assert_eq!(rows.table.row_count(), 3);
        assert_eq!(rows.table.row_len(1), 0);
        assert_eq!(rows.lines, [0, 1, 2]);
        // At the end they are none.
        let rows = read(Path::new("a.csv"), "a,b\n1,2\n\n\n", true);
        assert_eq!((rows.table.row_count(), rows.lines.len()), (2, 2));
    }

    #[test]
    fn a_file_cut_short_loses_the_row_it_was_cut_in() {
        let rows = read(Path::new("a.csv"), "a,b\n1,2\n3,\"fo", false);
        assert_eq!(rows.table.row_count(), 2);
        assert_eq!(rows.lines.len(), 2);
        assert!(!rows.table.whole);
    }

    #[test]
    fn what_a_cell_holds_is_told_by_its_text() {
        let table = read(Path::new("a.csv"), "a,b,c\n1.5,true,x\n", true).table;
        let kinds: Vec<CellKind> = (0..3).map(|column| table.cell(1, column).kind).collect();
        assert_eq!(kinds, [CellKind::Number, CellKind::Bool, CellKind::Text]);
    }
}
