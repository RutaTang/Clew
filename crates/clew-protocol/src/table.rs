//! A table read of a data file, to be shown: a spreadsheet's sheet, a
//! Parquet file's rows, the rows of a file of comma-separated values.
//!
//! Its cells are text already — a date as a date, a number as it is
//! written — one after the other in one string, with where each ends: a
//! million cells as a million strings were most of their size in pointers,
//! and as JSON arrays most of it in quotes.

use serde::{Deserialize, Serialize};

/// What a cell holds: how it is set (a number at its column's right) and
/// sorted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CellKind {
    Text,
    Number,
    Bool,
    /// No value, where the file tells that from empty text.
    Null,
    /// A list or a record, as its JSON.
    Nested,
    /// What a formula came to that is no value: `#DIV/0!` — or the word a
    /// log says an error by.
    Error,
    /// The word a log says a warning by.
    Warning,
    /// How many bytes something is, as a number.
    Size,
}

impl CellKind {
    const ALL: [CellKind; 8] = [
        CellKind::Text,
        CellKind::Number,
        CellKind::Bool,
        CellKind::Null,
        CellKind::Nested,
        CellKind::Error,
        CellKind::Warning,
        CellKind::Size,
    ];
}

/// A cell, as it is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell<'a> {
    pub text: &'a str,
    pub kind: CellKind,
}

impl Cell<'_> {
    /// Where a row ends short of its table's columns, and what a blank
    /// cell is.
    pub const BLANK: Cell<'static> = Cell {
        text: "",
        kind: CellKind::Text,
    };

    /// Whether there is anything to see in it.
    pub fn is_blank(&self) -> bool {
        self.text.is_empty()
    }
}

/// A column as the file itself names it: a Parquet file's, with the type
/// its values are of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableColumn {
    pub name: String,
    /// The type of its values, in the words its format's tools use:
    /// `int64`, `timestamp`, `list<string>`. Empty where none is told.
    pub of: String,
}

/// What a file of tables is: what its tables are of, and how they are
/// shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum Holds {
    /// Rows: a workbook, a Parquet file, comma-separated values.
    #[default]
    Rows,
    /// A log's lines.
    Log,
    /// A database's tables.
    Database,
    /// The files of an archive.
    Archive,
    /// The tensors of a trained model, its steps, what it says of itself.
    Model,
    /// The tables a file of SQL makes: how they refer to each other, and no
    /// rows.
    Sql,
}

/// The tables read of a file that is no text, or is too long for it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sheets {
    pub holds: Holds,
    pub sheets: Vec<Table>,
    /// How they refer to each other, or what a model does: cards joined by
    /// lines.
    pub map: Option<crate::ProjectMap>,
}

impl Sheets {
    pub fn of(holds: Holds, sheets: Vec<Table>) -> Sheets {
        Sheets {
            holds,
            sheets,
            map: None,
        }
    }
}

/// The bits of a cell's word that say where it ends in the text; those
/// above them, what it holds ([`CellKind`]).
const END_BITS: u32 = 29;
const END_MASK: u32 = (1 << END_BITS) - 1;

/// Rows of cells. Rows need not be as long as each other.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Table {
    /// The sheet's name in a workbook; empty for a file of one table.
    pub name: String,
    /// Its columns, where the file names them apart from its rows.
    pub columns: Vec<TableColumn>,
    /// Whether the first row names the columns.
    pub header: bool,
    /// The cells of its longest row.
    width: u32,
    /// Every cell's text, one after the other.
    text: String,
    /// Where each cell ends in `text`, and what it holds.
    #[serde(with = "crate::words")]
    ends: Vec<u32>,
    /// How many cells there are up to the end of each row.
    #[serde(with = "crate::words")]
    rows: Vec<u32>,
    /// What each row is numbered, where that is not from 1 on: the line of
    /// the file it is on, of rows picked from among others.
    #[serde(with = "crate::words")]
    pub numbers: Vec<u32>,
    /// How many rows the file holds, where it says: more than are here,
    /// when they are not all here.
    pub total: Option<u64>,
    /// Whether every row of the file is here.
    pub whole: bool,
}

impl Table {
    /// The most text a table holds, in bytes.
    pub const MAX_TEXT: usize = END_MASK as usize;

    /// An empty table of the sheet `name`, to be filled a cell at a time.
    pub fn named(name: impl Into<String>) -> Table {
        Table {
            name: name.into(),
            whole: true,
            ..Table::default()
        }
    }

    /// An empty table of the sheet `name`, its columns named `columns`.
    pub fn of_columns(name: impl Into<String>, columns: &[&str]) -> Table {
        let mut table = Table::named(name);
        table.columns = columns
            .iter()
            .map(|name| TableColumn {
                name: name.to_string(),
                of: String::new(),
            })
            .collect();
        table
    }

    /// Add a cell to the row being read, its text written by `write`. Past
    /// [`Table::MAX_TEXT`] a cell is blank.
    pub fn push_with(&mut self, kind: CellKind, write: impl FnOnce(&mut String)) {
        let was = self.text.len();
        write(&mut self.text);
        if self.text.len() > Table::MAX_TEXT {
            self.text.truncate(was);
        }
        self.ends
            .push(self.text.len() as u32 | (kind as u32) << END_BITS);
    }

    pub fn push(&mut self, text: &str, kind: CellKind) {
        self.push_with(kind, |out| out.push_str(text));
    }

    /// Say what the cell just added holds, now that its text is known.
    pub fn set_last_kind(&mut self, kind: CellKind) {
        if let Some(end) = self.ends.last_mut() {
            *end = *end & END_MASK | (kind as u32) << END_BITS;
        }
    }

    /// The text of the cell just added.
    pub fn last_text(&self) -> &str {
        self.ends
            .len()
            .checked_sub(1)
            .map_or("", |cell| self.at(cell).text)
    }

    /// How many cells the row being read has so far.
    pub fn open_cells(&self) -> usize {
        self.ends.len() - self.rows.last().map_or(0, |&end| end as usize)
    }

    /// End the row being read.
    pub fn end_row(&mut self) {
        self.width = self.width.max(self.open_cells() as u32);
        self.rows.push(self.ends.len() as u32);
    }

    /// Leave out the last row: one the file was cut short in.
    pub fn drop_last_row(&mut self) {
        if self.rows.pop().is_some() {
            let cells = self.rows.last().map_or(0, |&end| end as usize);
            self.ends.truncate(cells);
            let text = self.ends.last().map_or(0, |&end| end & END_MASK);
            self.text.truncate(text as usize);
        }
    }

    /// Leave out the cells of a row begun and not ended.
    pub fn drop_open_row(&mut self) {
        if self.open_cells() > 0 {
            self.rows.push(self.ends.len() as u32);
            self.drop_last_row();
        }
    }

    /// Its rows, the one that names the columns among them.
    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    /// Its columns: those the file names, or the cells of the longest row.
    pub fn column_count(&self) -> usize {
        self.columns.len().max(self.width as usize)
    }

    /// Every cell there is.
    pub fn cell_count(&self) -> usize {
        self.ends.len()
    }

    /// How much text its cells hold, in bytes.
    pub fn text_len(&self) -> usize {
        self.text.len()
    }

    /// The cells of `row`, by their place among all.
    fn cells_of(&self, row: usize) -> std::ops::Range<usize> {
        let end = |row: usize| self.rows.get(row).map_or(0, |&end| end as usize);
        match row {
            0 => 0..end(0),
            _ if row < self.rows.len() => end(row - 1)..end(row),
            _ => 0..0,
        }
    }

    /// How many cells `row` has.
    pub fn row_len(&self, row: usize) -> usize {
        self.cells_of(row).len()
    }

    /// The cell at `row` and `column`, from 0: blank where the row ends
    /// short of it.
    pub fn cell(&self, row: usize, column: usize) -> Cell<'_> {
        let cells = self.cells_of(row);
        match cells.start.checked_add(column) {
            Some(cell) if cell < cells.end => self.at(cell),
            _ => Cell::BLANK,
        }
    }

    /// Cell number `cell` of all. Every place is looked up, never taken:
    /// a table comes over the wire too.
    fn at(&self, cell: usize) -> Cell<'_> {
        let place = |cell: usize| (self.ends[cell] & END_MASK) as usize;
        let Some(&word) = self.ends.get(cell) else {
            return Cell::BLANK;
        };
        let start = if cell == 0 { 0 } else { place(cell - 1) };
        Cell {
            text: self.text.get(start..place(cell)).unwrap_or_default(),
            kind: CellKind::ALL
                .get((word >> END_BITS) as usize)
                .copied()
                .unwrap_or(CellKind::Text),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> Table {
        let mut table = Table::named("Sheet 1");
        table.push("name", CellKind::Text);
        table.push("n", CellKind::Text);
        table.end_row();
        table.push("é", CellKind::Text);
        table.push("12.5", CellKind::Number);
        table.push("true", CellKind::Bool);
        table.end_row();
        table.end_row();
        table.push("", CellKind::Null);
        table.end_row();
        table
    }

    #[test]
    fn cells_are_found_by_row_and_column() {
        let table = table();
        assert_eq!((table.row_count(), table.column_count()), (4, 3));
        assert_eq!(table.cell(0, 1).text, "n");
        assert_eq!(table.cell(1, 0).text, "é");
        assert_eq!(table.cell(1, 1).kind, CellKind::Number);
        assert_eq!(table.cell(1, 2).text, "true");
        // A short row, an empty one, and past the last.
        assert_eq!(table.cell(0, 2), Cell::BLANK);
        assert_eq!((table.row_len(2), table.cell(2, 0)), (0, Cell::BLANK));
        assert_eq!(table.cell(3, 0).kind, CellKind::Null);
        assert_eq!(table.cell(9, 0), Cell::BLANK);
        assert_eq!(table.cell(0, usize::MAX), Cell::BLANK);
    }

    #[test]
    fn a_row_cut_short_is_left_out_with_its_text() {
        let mut cut = table();
        let before = cut.clone();
        cut.push("half", CellKind::Text);
        assert_eq!(cut.open_cells(), 1);
        cut.drop_open_row();
        assert_eq!(cut, before);
        cut.drop_last_row();
        cut.drop_last_row();
        cut.drop_last_row();
        assert_eq!((cut.row_count(), cut.text_len()), (1, 5));
        cut.drop_last_row();
        cut.drop_last_row();
        assert_eq!((cut.row_count(), cut.cell_count()), (0, 0));
    }

    #[test]
    fn a_table_crosses_the_wire_whole() {
        let table = table();
        let json = serde_json::to_string(&table).unwrap();
        let back: Table = serde_json::from_str(&json).unwrap();
        assert_eq!(back, table);
        // One that lies about where its cells are is read as blank cells.
        let lies = json.replace("namené12.5true", "n");
        let back: Table = serde_json::from_str(&lies).unwrap();
        assert!((0..4).all(|row| (0..3).all(|column| back.cell(row, column).is_blank())));
    }
}
