//! A JSON file read as a tree, to be shown folded: each value by where it
//! is in the text, so that a file of any shape — one line of a megabyte
//! too — is its text and a list of places.
//!
//! Read as the programs that use such files read them, not by the letter:
//! comments and a comma after the last of a list, as in a `tsconfig.json`,
//! and Python's `NaN`. A file of one value a line (`.jsonl`) is a list of
//! them, a line that is no JSON shown as it is.

use std::borrow::Cow;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use crate::conftree::{self, Draft, Syntax, is_toml, is_yaml};
use crate::tables::{CellKind, MAX_CELLS, MAX_TEXT, Table};

/// The most values read of a file.
const MAX_NODES: usize = 6_000_000;
/// The most columns a list of records is shown as a table with.
const MAX_FIELDS: usize = 1_000;

/// The deepest level that is set in further than the one it is in, as JSON is
/// copied: each a little further, a hundred thousand of them were twenty
/// gigabytes of spaces.
const SET_IN: usize = 32;

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| extensions.iter().any(|k| e.eq_ignore_ascii_case(k)))
}

/// Whether `path` names a file of JSON, one value.
pub fn is_json(path: &Path) -> bool {
    has_extension(
        path,
        &[
            "json",
            "jsonc",
            "json5",
            "geojson",
            "topojson",
            "jsonld",
            "har",
            "webmanifest",
            "code-workspace",
            "avsc",
        ],
    )
}

/// Whether `path` names a file of JSON values, one a line.
pub fn is_json_lines(path: &Path) -> bool {
    has_extension(path, &["jsonl", "ndjson", "jsonlines", "ldjson"])
}

/// What a value is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Null,
    Bool,
    Number,
    Text,
    List,
    Record,
    /// No value: what is written beside them.
    Comment,
    /// A line that is no JSON, in a file of one value a line.
    Broken,
}

impl Kind {
    /// Whether it holds others.
    pub fn holds(self) -> bool {
        matches!(self, Kind::List | Kind::Record)
    }
}

/// A value's number in the file: one before it has a lesser, and what is
/// in it those right after its own.
pub type Id = u32;

/// The whole file's: the value it is, or the list of its lines'.
pub const ROOT: Id = 0;

#[derive(Debug, Clone, Copy)]
struct Node {
    kind: Kind,
    /// Where its name is in the text, between the quotes; nowhere for one
    /// with none.
    key: (u32, u32),
    /// Where it is, a text between its quotes.
    value: (u32, u32),
    parent: Id,
    /// The number after the last of what is in it.
    end: Id,
    /// How many values it holds, comments aside.
    count: u32,
    /// Its place among those beside it.
    at: u32,
}

const NOWHERE: u32 = u32::MAX;

/// A file of JSON, read.
#[derive(Debug)]
pub struct Json {
    text: Arc<String>,
    nodes: Vec<Node>,
    /// Where each line of the text begins.
    starts: Vec<u32>,
    /// One value a line.
    lines: bool,
    /// YAML's or TOML's values, which are not where they read in the text.
    made: Option<Made>,
}

/// The values of a file that is no JSON ([`crate::conftree`]).
#[derive(Debug)]
struct Made {
    syntax: Syntax,
    /// What each name and value says, as JSON writes it: what a [`Node`]'s
    /// places are in.
    text: String,
    /// Where each value, or its name, begins in the file.
    at: Vec<u32>,
}

/// A piece of a value written on one line ([`Json::preview`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Piece {
    Key,
    Mark,
    Value(Kind),
}

impl Json {
    /// `text`, the file `path`'s, read: `None` where it is no JSON.
    pub fn read(path: &Path, text: Arc<String>) -> Option<Json> {
        if text.len() >= NOWHERE as usize {
            return None;
        }
        let mut made = None;
        let (nodes, lines) = if is_json_lines(path) {
            (read_lines(&text)?, true)
        } else if is_yaml(path) || is_toml(path) {
            let (draft, syntax) = match is_yaml(path) {
                true => (conftree::yaml(&text)?, Syntax::Yaml),
                false => (conftree::toml(&text)?, Syntax::Toml),
            };
            let (nodes, of) = set_out(draft, syntax)?;
            made = Some(of);
            (nodes, false)
        } else {
            match read_one(&text) {
                Some(nodes) => (nodes, false),
                // Named as one value and written a value a line, as many
                // an export is.
                None => (read_lines(&text).filter(|nodes| nodes[0].count > 1)?, true),
            }
        };
        let starts = std::iter::once(0)
            .chain(
                text.bytes()
                    .enumerate()
                    .filter(|&(_, b)| b == b'\n')
                    .map(|(at, _)| at as u32 + 1),
            )
            .collect();
        Some(Json {
            text,
            nodes,
            starts,
            lines,
            made,
        })
    }

    /// The files `names`, each by its path and what is said of it, as a tree
    /// of their folders.
    pub fn of_files<'n>(names: impl Iterator<Item = (&'n str, String)>) -> Json {
        let draft = conftree::files(names);
        let (nodes, made) = set_out(draft, Syntax::Files).unwrap_or_else(|| {
            let none = conftree::files(std::iter::empty());
            set_out(none, Syntax::Files).expect("a root is short enough to be told of")
        });
        Json {
            text: Arc::new(String::new()),
            nodes,
            starts: vec![0],
            lines: false,
            made: Some(made),
        }
    }

    /// The value named `name` of the record `id`.
    pub fn get(&self, id: Id, name: &str) -> Option<Id> {
        self.children(id)
            .find(|&child| self.key(child).is_some_and(|key| key == name))
    }

    /// What the value named `name` of the record `id` says, where it says
    /// one thing.
    pub fn said_at(&self, id: Id, name: &str) -> Option<Cow<'_, str>> {
        let value = self.get(id, name)?;
        (!self.kind(value).holds() && self.kind(value) != Kind::Null).then(|| self.said(value))
    }

    /// What it was written in, where that is not JSON.
    pub fn syntax(&self) -> Option<Syntax> {
        self.made.as_ref().map(|made| made.syntax)
    }

    /// Whether it is one value a line.
    pub fn is_lines(&self) -> bool {
        self.lines
    }

    /// How many values there are, the one that holds them all among them.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    fn slice(&self, (start, end): (u32, u32)) -> &str {
        let text = self.made.as_ref().map_or(&**self.text, |made| &made.text);
        text.get(start as usize..end as usize).unwrap_or_default()
    }

    pub fn kind(&self, id: Id) -> Kind {
        self.nodes[id as usize].kind
    }

    /// How many values `id` holds.
    pub fn count(&self, id: Id) -> usize {
        self.nodes[id as usize].count as usize
    }

    /// What holds `id`; none holds the first.
    pub fn parent(&self, id: Id) -> Option<Id> {
        (id != ROOT).then(|| self.nodes[id as usize].parent)
    }

    /// Its place among those beside it, from 0.
    pub fn place(&self, id: Id) -> usize {
        self.nodes[id as usize].at as usize
    }

    /// `id` and every value in it.
    pub fn within(&self, id: Id) -> Range<Id> {
        id..self.nodes[id as usize].end
    }

    /// What `id` holds, in order, comments among it.
    pub fn children(&self, id: Id) -> impl Iterator<Item = Id> + '_ {
        let end = match self.kind(id).holds() {
            true => self.nodes[id as usize].end,
            false => id + 1,
        };
        let mut next = id + 1;
        std::iter::from_fn(move || {
            let child = (next < end).then_some(next)?;
            next = self.nodes[child as usize].end;
            Some(child)
        })
    }

    /// The name `id` has in the record that holds it.
    pub fn key(&self, id: Id) -> Option<Cow<'_, str>> {
        let key = self.nodes[id as usize].key;
        (key.0 != NOWHERE).then(|| unescaped(self.slice(key)))
    }

    /// `id` as it is written in the file, a text without its quotes.
    pub fn written(&self, id: Id) -> &str {
        self.slice(self.nodes[id as usize].value)
    }

    /// What `id` says: a text as it reads, anything else as it is written.
    pub fn said(&self, id: Id) -> Cow<'_, str> {
        match self.kind(id) {
            Kind::Text => unescaped(self.written(id)),
            _ => self.written(id).into(),
        }
    }

    /// The first place in the text that is `id`'s: its name, or itself.
    fn begins(&self, id: Id) -> u32 {
        if let Some(made) = &self.made {
            return made.at.get(id as usize).copied().unwrap_or(0);
        }
        let node = &self.nodes[id as usize];
        match node.key.0 {
            NOWHERE => node.value.0,
            key => key,
        }
    }

    /// The line `id` begins on, from 0.
    pub fn line(&self, id: Id) -> usize {
        let at = self.begins(id);
        self.starts.partition_point(|&start| start <= at).max(1) - 1
    }

    /// The first value that begins on `line`, from 0, or — none does — the
    /// last one before it.
    pub fn at_line(&self, line: usize) -> Id {
        let Some(&start) = self.starts.get(line) else {
            return ROOT;
        };
        if let Some(made) = &self.made {
            // A table is where it is first named, and what is added to it
            // further down with it: they are in no order of their lines.
            let end = self.starts.get(line + 1).copied().unwrap_or(u32::MAX);
            let ids = || (1..self.nodes.len()).map(|id| (made.at[id], id as Id));
            let here = ids().filter(|&(at, _)| at >= start && at < end).min();
            let before = ids()
                .filter(|&(at, _)| at < start)
                .max_by_key(|&(at, id)| (at, std::cmp::Reverse(id)));
            return here.or(before).map_or(ROOT, |(_, id)| id);
        }
        let next = self.nodes.partition_point(|node| {
            let begins = match node.key.0 {
                NOWHERE => node.value.0,
                key => key,
            };
            begins < start
        });
        // The list of a file's lines begins where its first line does.
        let next = if self.lines { next.max(1) } else { next };
        let here = self
            .nodes
            .get(next)
            .is_some_and(|_| self.line(next as Id) == line);
        let found = if here { next } else { next.saturating_sub(1) };
        found.min(self.nodes.len().saturating_sub(1)) as Id
    }

    /// Where `id` is, as a program would name it: `scripts.build`,
    /// `items[3].name`. In a file of one value a line, from its line's.
    pub fn path(&self, id: Id) -> String {
        let mut steps = Vec::new();
        let mut at = id;
        while let Some(parent) = self.parent(at) {
            if self.lines && parent == ROOT {
                break;
            }
            steps.push(at);
            at = parent;
        }
        let mut path = String::new();
        for id in steps.into_iter().rev() {
            match self.key(id) {
                Some(key) if self.syntax() == Some(Syntax::Files) => {
                    if !path.is_empty() {
                        path.push('/');
                    }
                    path.push_str(&key);
                }
                Some(key) if is_name(&key) => {
                    if !path.is_empty() {
                        path.push('.');
                    }
                    path.push_str(&key);
                }
                Some(key) => {
                    path.push('[');
                    path.push_str(&quoted(&key));
                    path.push(']');
                }
                None => path.push_str(&format!("[{}]", self.place(id))),
            }
        }
        path
    }

    /// `id` to be copied: a text as it reads, a list or a record as JSON
    /// set out over lines.
    pub fn copied(&self, id: Id) -> String {
        if self.syntax() == Some(Syntax::Files) {
            return self.path(id);
        }
        if !self.kind(id).holds() {
            return self.said(id).into_owned();
        }
        if (self.lines || self.made.is_some()) && id == ROOT {
            return self.text.to_string();
        }
        match self.syntax() {
            Some(Syntax::Yaml) => {
                let mut out = String::new();
                self.yaml_into(id, 0, &mut out);
                out.truncate(out.trim_end_matches('\n').len());
                return out;
            }
            Some(Syntax::Toml) => {
                let mut out = String::new();
                self.toml_into(id, &mut out);
                return out;
            }
            Some(Syntax::Files) | None => {}
        }
        let mut out = String::new();
        // What is open: each one's values left to write.
        let mut open: Vec<(Id, Box<dyn Iterator<Item = Id> + '_>, bool)> = Vec::new();
        let mut next = Some(id);
        loop {
            if let Some(id) = next.take() {
                let kind = self.kind(id);
                if kind.holds() && self.count(id) > 0 {
                    out.push(if kind == Kind::List { '[' } else { '{' });
                    let values = self
                        .children(id)
                        .filter(|&child| self.kind(child) != Kind::Comment);
                    open.push((id, Box::new(values), true));
                } else {
                    match kind {
                        Kind::Text => {
                            out.push('"');
                            out.push_str(self.written(id));
                            out.push('"');
                        }
                        Kind::List => out.push_str("[]"),
                        Kind::Record => out.push_str("{}"),
                        _ => out.push_str(self.written(id)),
                    }
                }
            }
            let depth = open.len();
            let Some((holder, values, first)) = open.last_mut() else {
                return out;
            };
            match values.next() {
                Some(child) => {
                    if !std::mem::take(first) {
                        out.push(',');
                    }
                    out.push('\n');
                    out.push_str(&"  ".repeat(depth.min(SET_IN)));
                    let key = self.nodes[child as usize].key;
                    if key.0 != NOWHERE {
                        out.push('"');
                        out.push_str(self.slice(key));
                        out.push_str("\": ");
                    }
                    next = Some(child);
                }
                None => {
                    let close = if self.kind(*holder) == Kind::List {
                        ']'
                    } else {
                        '}'
                    };
                    out.push('\n');
                    out.push_str(&"  ".repeat((depth - 1).min(SET_IN)));
                    out.push(close);
                    open.pop();
                }
            }
        }
    }

    /// What `id` holds as YAML's lines, set `depth` steps in.
    fn yaml_into(&self, id: Id, depth: usize, out: &mut String) {
        let values = self
            .children(id)
            .filter(|&child| self.kind(child) != Kind::Comment);
        for (n, child) in values.enumerate() {
            // The first of a list's record is on the line of its dash.
            if n > 0 || out.is_empty() || out.ends_with('\n') {
                out.push_str(&"  ".repeat(depth));
            }
            match self.key(child) {
                Some(key) => {
                    out.push_str(&conftree::yaml_text(&key));
                    out.push(':');
                }
                None => out.push('-'),
            }
            let kind = self.kind(child);
            if kind.holds() && self.count(child) > 0 {
                match (self.kind(id), kind) {
                    (Kind::List, _) => out.push(' '),
                    _ => out.push('\n'),
                }
                self.yaml_into(child, depth + 1, out);
                continue;
            }
            let said = self.said(child);
            match kind {
                Kind::List => out.push_str(" []"),
                Kind::Record => out.push_str(" {}"),
                Kind::Text if said.contains('\n') => {
                    out.push_str(" |-");
                    for line in said.split('\n') {
                        out.push('\n');
                        if !line.is_empty() {
                            out.push_str(&"  ".repeat(depth + 1));
                            out.push_str(line);
                        }
                    }
                }
                Kind::Text => {
                    out.push(' ');
                    out.push_str(&conftree::yaml_text(&said));
                }
                _ if said.is_empty() => {}
                _ => {
                    out.push(' ');
                    out.push_str(&said);
                }
            }
            out.push('\n');
        }
    }

    /// `id` as a value of TOML, on one line.
    fn toml_into(&self, id: Id, out: &mut String) {
        let values = || {
            self.children(id)
                .filter(|&child| self.kind(child) != Kind::Comment)
        };
        match self.kind(id) {
            Kind::List => {
                out.push('[');
                for (n, child) in values().enumerate() {
                    out.push_str(if n > 0 { ", " } else { "" });
                    self.toml_into(child, out);
                }
                out.push(']');
            }
            Kind::Record if self.count(id) == 0 => out.push_str("{}"),
            Kind::Record => {
                out.push_str("{ ");
                for (n, child) in values().enumerate() {
                    out.push_str(if n > 0 { ", " } else { "" });
                    out.push_str(&conftree::toml_key(&self.key(child).unwrap_or_default()));
                    out.push_str(" = ");
                    self.toml_into(child, out);
                }
                out.push_str(" }");
            }
            Kind::Text => {
                out.push('"');
                out.push_str(self.written(id));
                out.push('"');
            }
            _ => out.push_str(self.written(id)),
        }
    }

    /// `id` on one line, in at most `most` characters, the rest an "…".
    pub fn preview(&self, id: Id, most: usize) -> Vec<(Piece, String)> {
        let mut line = Line::of(most);
        self.preview_into(id, &mut line, 0);
        line.pieces
    }

    /// What is in `id`, a record or a list, on one line, as
    /// [`Self::preview`] has it: without the marks around it, which what
    /// shows it has said already.
    pub fn preview_inside(&self, id: Id, most: usize) -> Vec<(Piece, String)> {
        let mut line = Line::of(most);
        self.inside_into(id, &mut line, 0);
        line.pieces
    }

    fn preview_into(&self, id: Id, line: &mut Line, depth: usize) {
        let kind = self.kind(id);
        match kind {
            Kind::Text => {
                // As written: a line break in it is no break in the line.
                let written = self.written(id);
                line.push(Piece::Value(kind), "\"");
                line.push(Piece::Value(kind), written);
                line.push(Piece::Value(kind), "\"");
            }
            Kind::List | Kind::Record => {
                let (open, close) = match kind {
                    Kind::List => ("[", "]"),
                    _ => ("{", "}"),
                };
                line.push(Piece::Mark, open);
                self.inside_into(id, line, depth);
                line.push(Piece::Mark, close);
            }
            _ => line.push(Piece::Value(kind), self.written(id)),
        }
    }

    fn inside_into(&self, id: Id, line: &mut Line, depth: usize) {
        let values = self
            .children(id)
            .filter(|&child| self.kind(child) != Kind::Comment);
        for (i, child) in values.enumerate() {
            if line.cut {
                break;
            }
            if i > 0 {
                line.push(Piece::Mark, ", ");
            }
            if depth == 3 {
                line.push(Piece::Mark, "…");
                break;
            }
            let key = self.nodes[child as usize].key;
            if key.0 != NOWHERE {
                line.push(Piece::Key, self.slice(key));
                line.push(Piece::Mark, ": ");
            }
            self.preview_into(child, line, depth + 1);
        }
    }

    /// The file as rows and columns, where it is a list of records — each
    /// of them a row, what they name a column — with how many of its cells
    /// hold something, in hundredths.
    pub fn table(&self) -> Option<(Table, usize)> {
        if self.kind(ROOT) != Kind::List || self.count(ROOT) == 0 {
            return None;
        }
        let records: Vec<Id> = self
            .children(ROOT)
            .filter(|&id| self.kind(id) != Kind::Comment)
            .collect();
        if !records.iter().all(|&id| self.kind(id) == Kind::Record) {
            return None;
        }
        let mut columns = std::collections::HashMap::<Cow<'_, str>, usize>::new();
        let mut table = Table::named("");
        let mut row: Vec<Option<Id>> = Vec::new();
        let mut held = 0usize;
        for &record in &records {
            if table.cell_count() >= MAX_CELLS || table.text_len() >= MAX_TEXT {
                table.whole = false;
                break;
            }
            row.clear();
            row.resize(columns.len(), None);
            for field in self.children(record) {
                let Some(key) = self.key(field) else {
                    continue;
                };
                let next = columns.len();
                let at = *columns.entry(key).or_insert(next);
                if at == next {
                    if next == MAX_FIELDS {
                        return None;
                    }
                    row.push(None);
                }
                // Named twice, the last is the one a program reads.
                row[at] = Some(field);
            }
            for &cell in &row {
                held += usize::from(cell.is_some());
                let Some(id) = cell else {
                    table.push("", CellKind::Text);
                    continue;
                };
                match self.kind(id) {
                    Kind::Null => table.push("", CellKind::Null),
                    Kind::Bool => table.push(self.written(id), CellKind::Bool),
                    Kind::Number => table.push(self.written(id), CellKind::Number),
                    Kind::List | Kind::Record => {
                        table.push_with(CellKind::Nested, |out| {
                            for (_, piece) in self.preview(id, 2_000) {
                                out.push_str(&piece);
                            }
                        });
                    }
                    _ => table.push(&self.said(id), CellKind::Text),
                }
            }
            table.end_row();
        }
        let mut names: Vec<(usize, String)> = columns
            .into_iter()
            .map(|(name, at)| (at, name.into_owned()))
            .collect();
        names.sort_unstable();
        if names.is_empty() {
            return None;
        }
        let cells = table.row_count() * names.len();
        table.columns = names
            .into_iter()
            .map(|(_, name)| crate::tables::TableColumn {
                name,
                of: String::new(),
            })
            .collect();
        table.total = Some(records.len() as u64);
        Some((table, held * 100 / cells.max(1)))
    }
}

/// A line being written, with room for so much.
struct Line {
    pieces: Vec<(Piece, String)>,
    left: usize,
    /// There was more than it had room for: it ends in an "…".
    cut: bool,
}

impl Line {
    fn of(most: usize) -> Self {
        Self {
            pieces: Vec::new(),
            left: most,
            cut: most == 0,
        }
    }

    /// Add as much of `text` as there is room for.
    fn push(&mut self, piece: Piece, text: &str) {
        if self.cut || text.is_empty() {
            return;
        }
        let end = text
            .char_indices()
            .nth(self.left)
            .map_or(text.len(), |(at, _)| at);
        self.left -= text[..end].chars().count();
        if end > 0 {
            self.add(piece, &text[..end]);
        }
        if end < text.len() {
            // In the last character's place.
            self.cut = true;
            if let Some((_, last)) = self.pieces.last_mut() {
                last.pop();
                if last.is_empty() {
                    self.pieces.pop();
                }
            }
            self.add(Piece::Mark, "…");
        }
    }

    fn add(&mut self, piece: Piece, text: &str) {
        match self.pieces.last_mut() {
            Some((last, so_far)) if *last == piece => so_far.push_str(text),
            _ => self.pieces.push((piece, text.to_string())),
        }
    }
}

/// Whether a program can name `key` with a dot before it.
fn is_name(key: &str) -> bool {
    let mut chars = key.chars();
    chars
        .next()
        .is_some_and(|c| c.is_alphabetic() || c == '_' || c == '$')
        && chars.all(|c| c.is_alphanumeric() || c == '_' || c == '$')
}

/// `text` as a JSON string.
fn quoted(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}

/// A text between its quotes, as it reads.
fn unescaped(raw: &str) -> Cow<'_, str> {
    if !raw.contains('\\') {
        return raw.into();
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        let Some(escape) = rest.chars().next() else {
            break;
        };
        rest = &rest[escape.len_utf8()..];
        match escape {
            'n' => out.push('\n'),
            't' => out.push('\t'),
            'r' => out.push('\r'),
            'b' => out.push('\u{8}'),
            'f' => out.push('\u{c}'),
            'u' => {
                let unit = |text: &str| {
                    let digits = text.get(..4)?;
                    digits
                        .bytes()
                        .all(|b| b.is_ascii_hexdigit())
                        .then(|| u32::from_str_radix(digits, 16).ok())?
                };
                let Some(first) = unit(rest) else {
                    out.push_str("\\u");
                    continue;
                };
                rest = &rest[4..];
                // A character past the first 65,536 is two of them.
                let pair = (0xd800..0xdc00).contains(&first).then(|| {
                    let second = rest.strip_prefix("\\u").and_then(unit)?;
                    (0xdc00..0xe000)
                        .contains(&second)
                        .then(|| 0x10000 + ((first - 0xd800) << 10) + (second - 0xdc00))
                });
                match pair.flatten() {
                    Some(whole) => {
                        rest = &rest[6..];
                        out.push(char::from_u32(whole).unwrap_or('\u{fffd}'));
                    }
                    None => out.push(char::from_u32(first).unwrap_or('\u{fffd}')),
                }
            }
            c => out.push(c),
        }
    }
    out.push_str(rest);
    out.into()
}

/// A file's values in the order a tree has them: each after what holds it,
/// before what is beside it.
fn set_out(draft: Draft, syntax: Syntax) -> Option<(Vec<Node>, Made)> {
    let mut nodes: Vec<Node> = Vec::with_capacity(draft.values.len());
    let mut made = Made {
        syntax,
        text: String::new(),
        at: Vec::with_capacity(draft.values.len()),
    };
    let write = |text: &mut String, said: &str, kind: Kind| {
        let from = text.len() as u32;
        match kind {
            // Between its quotes, as JSON has it.
            Kind::Text => {
                let quoted = quoted(said);
                text.push_str(&quoted[1..quoted.len() - 1]);
            }
            _ => text.push_str(said),
        }
        (from, text.len() as u32)
    };
    // What is open: a value, its number here, how many of what it holds
    // are written, and how many of those are no comments.
    let mut open: Vec<(usize, Id, usize, u32)> = Vec::new();
    let mut next = Some((0usize, ROOT, 0u32));
    loop {
        if let Some((value, parent, at)) = next.take() {
            let read = &draft.values[value];
            let id = nodes.len() as Id;
            let key = match &read.key {
                Some(key) => write(&mut made.text, key, Kind::Text),
                None => (NOWHERE, NOWHERE),
            };
            let place = write(&mut made.text, &read.text, read.kind);
            let held = read.inside.iter();
            let count = held.filter(|&&v| draft.values[v].kind != Kind::Comment);
            nodes.push(Node {
                kind: read.kind,
                key,
                value: place,
                parent,
                end: id + 1,
                count: count.count() as u32,
                at,
            });
            made.at.push(read.at);
            if made.text.len() >= NOWHERE as usize {
                return None;
            }
            open.push((value, id, 0, 0));
        }
        let Some((value, id, done, counted)) = open.last_mut() else {
            return Some((nodes, made));
        };
        let inside = &draft.values[*value].inside;
        match inside.get(*done) {
            Some(&child) => {
                next = Some((child, *id, *counted));
                *done += 1;
                *counted += u32::from(draft.values[child].kind != Kind::Comment);
            }
            None => {
                nodes[*id as usize].end = nodes.len() as Id;
                open.pop();
            }
        }
    }
}

/// The file as one value.
fn read_one(text: &str) -> Option<Vec<Node>> {
    let mut nodes = Vec::new();
    let start = if text.starts_with('\u{feff}') { 3 } else { 0 };
    Reader {
        text,
        at: start,
        end: text.len(),
        nodes: &mut nodes,
    }
    .read(ROOT, 0, true)?;
    Some(nodes)
}

/// The file as a value a line, each in a list that holds them all: `None`
/// where most of its lines are none.
fn read_lines(text: &str) -> Option<Vec<Node>> {
    let mut nodes = vec![Node {
        kind: Kind::List,
        key: (NOWHERE, NOWHERE),
        value: (0, text.len() as u32),
        parent: ROOT,
        end: 1,
        count: 0,
        at: 0,
    }];
    let (mut count, mut broken) = (0u32, 0u32);
    let mut start = if text.starts_with('\u{feff}') { 3 } else { 0 };
    while start < text.len() {
        let end = text[start..]
            .find('\n')
            .map_or(text.len(), |length| start + length);
        let line = &text[start..end];
        let (from, to) = (
            start + (line.len() - line.trim_start().len()),
            start + line.trim_end().len(),
        );
        start = end + 1;
        if from >= to {
            continue;
        }
        let before = nodes.len();
        let read = Reader {
            text,
            at: from,
            end: to,
            nodes: &mut nodes,
        }
        .read(ROOT, count, false);
        if read.is_none() {
            if nodes.len() >= MAX_NODES {
                return None;
            }
            nodes.truncate(before);
            broken += 1;
            nodes.push(Node {
                kind: Kind::Broken,
                key: (NOWHERE, NOWHERE),
                value: (from as u32, to as u32),
                parent: ROOT,
                end: before as u32 + 1,
                count: 0,
                at: count,
            });
        }
        count += 1;
    }
    nodes[0].count = count;
    nodes[0].end = nodes.len() as u32;
    (count > 0 && broken * 2 <= count).then_some(nodes)
}

/// What is read next.
#[derive(Clone, Copy, PartialEq)]
enum Next {
    /// A value — or, in a list, its end.
    Value,
    /// A name, or the record's end.
    Key,
    /// A comma, or the end of what it is in.
    Comma,
}

struct Reader<'t, 'n> {
    text: &'t str,
    at: usize,
    end: usize,
    nodes: &'n mut Vec<Node>,
}

impl Reader<'_, '_> {
    fn byte(&self) -> Option<u8> {
        (self.at < self.end).then(|| self.text.as_bytes()[self.at])
    }

    /// Read the one value there is, `at` its place in `parent`, with no
    /// more than white space and comments after it.
    fn read(mut self, parent: Id, at: u32, comments: bool) -> Option<()> {
        // What is open, the value being read in the last.
        let mut open: Vec<Id> = Vec::new();
        let mut key = (NOWHERE, NOWHERE);
        let mut next = Next::Value;
        let first = self.nodes.len() as Id;
        let mut done = false;
        loop {
            self.space(comments, open.last().copied())?;
            if done {
                return self.byte().is_none().then_some(());
            }
            if self.nodes.len() >= MAX_NODES {
                return None;
            }
            let byte = self.byte()?;
            let inside = open.last().copied();
            let in_list = inside.is_some_and(|id| self.nodes[id as usize].kind == Kind::List);
            let closes = match byte {
                b']' => in_list && next != Next::Key,
                b'}' => inside.is_some() && !in_list && next != Next::Value,
                _ => false,
            };
            if closes {
                self.at += 1;
                let id = open.pop()?;
                let end = self.nodes.len() as u32;
                let node = &mut self.nodes[id as usize];
                node.end = end;
                node.value.1 = self.at as u32;
                next = Next::Comma;
                done = open.is_empty();
                continue;
            }
            match next {
                Next::Comma => {
                    if byte != b',' {
                        return None;
                    }
                    self.at += 1;
                    next = if in_list { Next::Value } else { Next::Key };
                }
                Next::Key => {
                    key = self.string()?;
                    self.space(comments, None)?;
                    if self.byte()? != b':' {
                        return None;
                    }
                    self.at += 1;
                    next = Next::Value;
                }
                Next::Value => {
                    let start = self.at as u32;
                    let (kind, value) = match byte {
                        b'"' => (Kind::Text, self.string()?),
                        b'[' | b'{' => {
                            self.at += 1;
                            let kind = if byte == b'[' {
                                Kind::List
                            } else {
                                Kind::Record
                            };
                            (kind, (start, start))
                        }
                        _ => (self.word()?, (start, self.at as u32)),
                    };
                    let id = self.nodes.len() as Id;
                    let place = match inside {
                        Some(holder) => {
                            let holder = &mut self.nodes[holder as usize];
                            holder.count += 1;
                            holder.count - 1
                        }
                        None => at,
                    };
                    self.nodes.push(Node {
                        kind,
                        key: std::mem::replace(&mut key, (NOWHERE, NOWHERE)),
                        value,
                        parent: inside.unwrap_or(if id == first { parent } else { first }),
                        end: id + 1,
                        count: 0,
                        at: place,
                    });
                    match kind {
                        Kind::List => {
                            open.push(id);
                            next = Next::Value;
                        }
                        Kind::Record => {
                            open.push(id);
                            next = Next::Key;
                        }
                        _ => {
                            next = Next::Comma;
                            done = open.is_empty();
                        }
                    }
                }
            }
        }
    }

    /// Go past white space, and comments where they are `taken`: kept as
    /// what `holder` holds, where there is one.
    fn space(&mut self, taken: bool, holder: Option<Id>) -> Option<()> {
        loop {
            while self.byte().is_some_and(|b| b.is_ascii_whitespace()) {
                self.at += 1;
            }
            let rest = &self.text[self.at..self.end];
            if !taken || !rest.starts_with('/') {
                return Some(());
            }
            let length = if rest.starts_with("//") {
                rest.find('\n').unwrap_or(rest.len())
            } else if rest.starts_with("/*") {
                rest.find("*/")? + 2
            } else {
                return None;
            };
            if let Some(parent) = holder {
                let id = self.nodes.len() as Id;
                let end = self.at + rest[..length].trim_end().len();
                self.nodes.push(Node {
                    kind: Kind::Comment,
                    key: (NOWHERE, NOWHERE),
                    value: (self.at as u32, end as u32),
                    parent,
                    end: id + 1,
                    count: 0,
                    at: 0,
                });
            }
            self.at += length;
        }
    }

    /// A text from its quote to the one that ends it, on one line: where it
    /// is between them.
    fn string(&mut self) -> Option<(u32, u32)> {
        if self.byte()? != b'"' {
            return None;
        }
        self.at += 1;
        let start = self.at;
        let bytes = &self.text.as_bytes()[..self.end];
        loop {
            match *bytes.get(self.at)? {
                b'"' => break,
                b'\\' => self.at += 2,
                b'\n' => return None,
                _ => self.at += 1,
            }
        }
        let end = self.at;
        self.at += 1;
        Some((start as u32, end as u32))
    }

    /// A number, or one of JSON's words.
    fn word(&mut self) -> Option<Kind> {
        let rest = &self.text.as_bytes()[self.at..self.end];
        let length = rest
            .iter()
            .position(|b| !(b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.')))
            .unwrap_or(rest.len());
        let word = &self.text[self.at..self.at + length];
        let kind = match word {
            "null" => Kind::Null,
            "true" | "false" => Kind::Bool,
            "NaN" | "Infinity" | "-Infinity" => Kind::Number,
            _ => {
                let digits = word.strip_prefix('-').unwrap_or(word);
                let number = digits.as_bytes().first()?.is_ascii_digit();
                (number && word.parse::<f64>().is_ok()).then_some(Kind::Number)?
            }
        };
        self.at += length;
        Some(kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(path: &str, text: &str) -> Option<Json> {
        Json::read(Path::new(path), Arc::new(text.to_string()))
    }

    /// The tree as lines, each value at its depth.
    fn outline(json: &Json) -> Vec<String> {
        let mut out = Vec::new();
        let mut open = vec![(ROOT, 0)];
        while let Some((id, depth)) = open.pop() {
            let name = match json.key(id) {
                Some(key) => format!("{key}: "),
                None => String::new(),
            };
            let value = match json.kind(id).holds() {
                true => format!("{:?} of {}", json.kind(id), json.count(id)),
                false => format!("{:?} {}", json.kind(id), json.said(id)),
            };
            out.push(format!("{}{name}{value}", "  ".repeat(depth)));
            let mut children: Vec<_> = json.children(id).map(|id| (id, depth + 1)).collect();
            children.reverse();
            open.extend(children);
        }
        out
    }

    #[test]
    fn a_file_is_a_tree_of_its_values() {
        let json = read(
            "a.json",
            r#"{"name": "clé\n\"w\"", "on": true, "n": [1, -2.5e3, null, {}], "of": {"a b": []}}"#,
        )
        .unwrap();
        assert_eq!(
            outline(&json),
            [
                "Record of 4",
                "  name: Text clé\n\"w\"",
                "  on: Bool true",
                "  n: List of 4",
                "    Number 1",
                "    Number -2.5e3",
                "    Null null",
                "    Record of 0",
                "  of: Record of 1",
                "    a b: List of 0",
            ]
        );
        let last = json.len() as Id - 1;
        assert_eq!(json.path(last), "of[\"a b\"]");
        assert_eq!(json.path(5), "n[1]");
        assert_eq!(json.path(ROOT), "");
        assert_eq!(json.parent(5), Some(3));
    }

    #[test]
    fn comments_and_a_last_comma_are_taken() {
        let json = read(
            "tsconfig.json",
            "// Built by hand\n{\n  // The target.\n  \"a\": 1, /* why */\n  \"b\": [1, 2,],\n}\n",
        )
        .unwrap();
        assert_eq!(
            outline(&json),
            [
                "Record of 2",
                "  Comment // The target.",
                "  a: Number 1",
                "  Comment /* why */",
                "  b: List of 2",
                "    Number 1",
                "    Number 2",
            ]
        );
        assert_eq!(
            json.copied(ROOT),
            "{\n  \"a\": 1,\n  \"b\": [\n    1,\n    2\n  ]\n}"
        );
    }

    #[test]
    fn what_is_no_json_is_none() {
        for text in [
            "",
            "  ",
            "{",
            "{]",
            "[1 2]",
            "{\"a\"}",
            "{\"a\": }",
            "{1: 2}",
            "[1],",
            "\"open",
            "\"two\nlines\"",
            "nul",
            "01x",
            "{\"a\": 1}}",
            "[\"\\",
            "/",
            "/* open",
        ] {
            assert!(read("a.json", text).is_none(), "{text:?}");
        }
        assert_eq!(read("a.json", "\u{feff}[NaN]").unwrap().count(ROOT), 1);
        // A hundred thousand deep is as any other: nothing calls itself.
        let deep = "[".repeat(100_000) + &"]".repeat(100_000);
        assert_eq!(read("a.json", &deep).unwrap().len(), 100_000);
        let copied = read("a.json", &deep).unwrap().copied(ROOT);
        assert!(copied.len() < 100 * 200_000, "{} bytes", copied.len());
        assert_eq!(read("a.json", &copied).unwrap().len(), 100_000);
    }

    #[test]
    fn a_value_a_line_is_a_list_of_them() {
        let text = "{\"a\": 1}\n\n{\"a\": 2}\r\noops {\n[3]\n";
        let json = read("log.jsonl", text).unwrap();
        assert!(json.is_lines());
        assert_eq!(
            outline(&json),
            [
                "List of 4",
                "  Record of 1",
                "    a: Number 1",
                "  Record of 1",
                "    a: Number 2",
                "  Broken oops {",
                "  List of 1",
                "    Number 3",
            ]
        );
        let lines: Vec<_> = json.children(ROOT).map(|id| json.line(id)).collect();
        assert_eq!(lines, [0, 2, 3, 4]);
        // From its own line's value.
        assert_eq!(json.path(4), "a");
        assert_eq!(json.path(3), "");
        // Written so and named as one value.
        assert!(
            read("export.json", "{\"a\": 1}\n{\"a\": 2}\n")
                .unwrap()
                .is_lines()
        );
        assert!(read("log.jsonl", "not\njson\n{}\n").is_none());
        assert!(read("log.jsonl", "\n").is_none());
    }

    #[test]
    fn a_line_is_the_value_that_begins_on_it() {
        let json = read(
            "a.json",
            "{\n  \"a\": 1,\n  \"b\": {\n    \"c\": 2\n  }\n}\n",
        )
        .unwrap();
        let at = |line| json.path(json.at_line(line));
        assert_eq!([at(0), at(1), at(2), at(3)], ["", "a", "b", "b.c"]);
        // Where none begins, the last before it; past the end, the whole.
        assert_eq!([at(4), at(5), at(60)], ["b.c", "b.c", ""]);
        assert_eq!(json.line(json.at_line(3)), 3);
        let lines = read("a.jsonl", "{\"a\": 1}\n{\"b\": 2}\n").unwrap();
        assert_eq!(lines.at_line(0), 1);
        assert_eq!(lines.at_line(1), 3);
    }

    #[test]
    fn a_closed_value_is_previewed_on_a_line() {
        let json = read(
            "a.json",
            r#"{"id": 7, "name": "a\nb", "tags": ["x", "y"], "more": {"deep": [1]}}"#,
        )
        .unwrap();
        let said = |most| -> String {
            let pieces = json.preview(ROOT, most);
            pieces.iter().map(|(_, text)| &text[..]).collect()
        };
        assert_eq!(
            said(200),
            r#"{id: 7, name: "a\nb", tags: ["x", "y"], more: {deep: [1]}}"#
        );
        // However it is cut, what is left out is said, and it takes no more
        // than its room.
        let whole = said(200);
        for most in 1..whole.chars().count() {
            let kept: String = whole.chars().take(most - 1).collect();
            assert_eq!(said(most), format!("{kept}…"), "{most}");
        }
        assert_eq!(said(whole.chars().count()), whole);
        let inside = json.preview_inside(ROOT, 200);
        let inside: String = inside.iter().map(|(_, text)| &text[..]).collect();
        assert_eq!(format!("{{{inside}}}"), whole);
        let pieces = json.preview(ROOT, 8);
        assert_eq!(
            pieces[..4],
            [
                (Piece::Mark, "{".into()),
                (Piece::Key, "id".into()),
                (Piece::Mark, ": ".into()),
                (Piece::Value(Kind::Number), "7".into()),
            ]
        );
    }

    #[test]
    fn a_list_of_records_is_a_table() {
        let json = read(
            "a.jsonl",
            "{\"id\": 1, \"who\": \"A\\nB\"}\n{\"who\": null, \"id\": 2, \"tags\": [1]}\n",
        )
        .unwrap();
        let (table, held) = json.table().unwrap();
        let names: Vec<_> = table.columns.iter().map(|c| &c.name[..]).collect();
        assert_eq!(names, ["id", "who", "tags"]);
        assert_eq!(table.cell(0, 1).text, "A\nB");
        assert_eq!(table.cell(0, 2).text, "");
        assert_eq!(table.cell(1, 1).kind, CellKind::Null);
        assert_eq!(table.cell(1, 2).text, "[1]");
        assert_eq!((table.row_count(), held), (2, 83));
        assert!(read("a.json", "[1, {}]").unwrap().table().is_none());
        assert!(read("a.json", "{\"a\": 1}").unwrap().table().is_none());
        assert!(read("a.json", "[{}]").unwrap().table().is_none());
    }
}
