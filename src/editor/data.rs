//! A data file as a pane shows it in the code's place: rows and columns
//! ([`Sheet`]) — values set apart by commas, a workbook, a database, a log,
//! a lock file's packages; a tree, folded ([`Tree`]), of JSON, YAML, TOML or
//! an archive's files; or a diagram ([`Chart`]) of what refers to what.
//!
//! What is read of the file is clew-core's (`tables`, `jsontree`, `flows`);
//! here is what the reader makes of it: the rows in what order, what is
//! picked, what is open. The views draw it (`ui::datatable`, `ui::datatree`,
//! `ui::schema`), only the rows on screen of it.

use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use clew_core::conftree::{is_toml, is_yaml};
use clew_core::jsontree::{Id, Json, Kind, ROOT, is_json, is_json_lines};
use clew_core::search::PreviewMatcher;
use clew_core::tables::{self, Cell, CellKind, Holds, Sheets, Table, archive, delimited};
use clew_core::{envfile, filekind, flows, lockfiles, logs, maps};
use clew_protocol::ProjectMap;

use crate::tr;

use super::find::Match;
use super::viewer::read_at;

/// How a data file is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Form {
    /// Cards joined by lines, or a drawing.
    Diagram,
    Table,
    Tree,
    /// The text it is, in the code view.
    Source,
}

/// What a data file is: files of a kind are shown as the reader last had
/// one of them shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Origin {
    Rows,
    Json,
    JsonLines,
    Yaml,
    Toml,
    Env,
    Lock,
    Log,
    Database,
    Archive,
    Model,
    Sql,
    /// The jobs of a CI workflow.
    Workflow,
    /// The services of a Compose file.
    Compose,
    Mermaid,
}

/// A diagram of what is in a file, and where the reader is in it.
#[derive(Debug, Clone)]
pub struct Chart {
    pub drawing: Drawing,
    /// The card picked.
    pub pick: Option<usize>,
    /// Moves on when the whole of it is to be in view again.
    pub fitted: u64,
    /// The card a search is on, and what moves on as it goes to one.
    pub focus: Option<usize>,
    pub focused: u64,
}

#[derive(Debug, Clone)]
pub enum Drawing {
    /// Cards joined by lines: a database's tables, a workflow's jobs.
    Cards(Arc<ProjectMap>),
    /// What Mermaid draws of the text, by the key its drawing is kept
    /// under; and the one shown until it is drawn.
    Mermaid {
        key: u64,
        before: Option<u64>,
        failed: bool,
    },
}

impl Chart {
    fn new(drawing: Drawing) -> Chart {
        Chart {
            drawing,
            pick: None,
            fitted: 0,
            focus: None,
            focused: 0,
        }
    }

    pub fn cards(&self) -> Option<&Arc<ProjectMap>> {
        match &self.drawing {
            Drawing::Cards(map) => Some(map),
            Drawing::Mermaid { .. } => None,
        }
    }

    /// Have card `n` picked, and in the middle of the view.
    pub fn go_to(&mut self, n: usize) {
        self.pick = Some(n);
        self.focus = Some(n);
        self.focused += 1;
    }

    /// Whether `line` (from 0) is where a card begins — or is the file's
    /// first, which is the whole of it.
    pub fn has_line(&self, line: usize) -> bool {
        let begins = |map: &Arc<ProjectMap>| map.nodes.iter().any(|node| node.line == line + 1);
        line == 0 || self.cards().is_some_and(begins)
    }

    /// The card whose part of the file `line` (from 0) is in: the last that
    /// begins before it.
    fn card_on_line(&self, line: usize) -> Option<usize> {
        let nodes = self.cards()?.nodes.iter().enumerate();
        nodes
            .filter(|(_, node)| node.line > 0 && node.line <= line + 1)
            .max_by_key(|(_, node)| node.line)
            .map(|(n, _)| n)
    }
}

/// Where a card of a diagram is read on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardPlace {
    Cell {
        sheet: usize,
        row: usize,
    },
    /// Counted from 0.
    Line(usize),
}

/// Whether reading `path`, a text of `len` bytes, as data takes longer than
/// a window can wait between two frames: kinds that are parsed as code is.
pub fn is_slow(path: &Path, len: usize) -> bool {
    const QUICK: usize = 64 * 1024;
    len > QUICK
        && (is_yaml(path) || is_toml(path) || lockfiles::is_lock(path) || filekind::is_sql(path))
}

/// Whether `path` names a file of Mermaid.
pub fn is_mermaid(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ["mmd", "mermaid"]
                .iter()
                .any(|of| ext.eq_ignore_ascii_case(of))
        })
}

/// A data file, read, and where the reader is in it.
#[derive(Debug, Clone)]
pub struct Data {
    pub origin: Origin,
    /// Which of its views is shown, while its text is not.
    pub form: Form,
    /// Its tables: a workbook's sheets, and else at most one.
    pub sheets: Vec<Sheet>,
    /// The sheet shown.
    pub sheet: usize,
    pub tree: Option<Tree>,
    pub chart: Option<Chart>,
    /// Best opened as the text it is, where the reader has not said: SQL
    /// that is more than the tables it makes.
    pub text_first: bool,
    /// The room the pane gives it, as last measured.
    pub room: Option<iced::Size>,
    /// Moves on with what a search of it finds: the sheet shown, the order
    /// of its rows.
    generation: u64,
    /// Where each view was scrolled to while the other is shown.
    kept_scroll: HashMap<(Form, usize), (f32, f32)>,
}

impl Data {
    /// The text of the file at `path` as data: `None` for a file of another
    /// kind, and one whose text is not what its name says.
    pub fn of_text(path: &Path, source: &Arc<String>) -> Option<Data> {
        if source.trim().is_empty() {
            return None;
        }
        // Packed alone, it is what it is unpacked: `a.csv.gz`.
        let inner = archive::inner_name(path);
        let path = inner.as_deref().unwrap_or(path);
        if is_mermaid(path) {
            let key = crate::ai::richmd::mermaid_key(source);
            return Some(Data::charted(
                Origin::Mermaid,
                Drawing::Mermaid {
                    key,
                    before: None,
                    failed: false,
                },
            ));
        }
        if filekind::is_sql(path) {
            let map = maps::sql::of_text(source)?;
            let few = map.nodes.len() < 2;
            let mut data = Data::charted(Origin::Sql, Drawing::Cards(Arc::new(map)));
            data.text_first = few;
            return Some(data);
        }
        if envfile::is_env(path) {
            let env = envfile::read(path, source)?;
            let mut table = env.table;
            named_here(&mut table);
            let mut sheet = Sheet::new(table, Rows::Lines(env.lines.into()));
            sheet.hidden = env.secret.contains(&true).then(|| Hidden {
                column: envfile::VALUES,
                shown: vec![false; env.secret.len()],
                rows: env.secret.into(),
            });
            return Some(Data::new(Origin::Env, vec![sheet], None));
        }
        if logs::is_log(path) {
            let log = logs::read(source, 0)?;
            return Some(Data::of_log(log.tables()));
        }
        if let Some(data) = Data::of_lock(path, source) {
            return Some(data);
        }
        if delimited::is_delimited(path) {
            let rows = delimited::read(path, source, true);
            let sheet = Sheet::new(rows.table, Rows::Lines(rows.lines.into()));
            return (sheet.columns() > 0).then(|| Data::new(Origin::Rows, vec![sheet], None));
        }
        if is_json(path) || is_json_lines(path) || is_yaml(path) || is_toml(path) {
            return Data::of_json(path, source.clone(), true);
        }
        None
    }

    /// A lock file: its packages, and the tree it is written as.
    fn of_lock(path: &Path, text: &Arc<String>) -> Option<Data> {
        let lock = lockfiles::read(path, text)?;
        let sheets = [Some(lock.packages), lock.repeated];
        let sheets = sheets.into_iter().flatten().map(|mut table| {
            named_here(&mut table);
            let lines = table.numbers.iter().map(|&number| number - 1).collect();
            Sheet::new(table, Rows::Lines(lines))
        });
        // Those that are JSON, YAML or TOML by another name are named as
        // that; the rest are text of their own.
        let tree = Json::read(path, text.clone())
            .filter(|json| json.count(ROOT) > 0)
            .map(|json| Tree::new(Arc::new(json), true));
        Some(Data::new(Origin::Lock, sheets.collect(), tree))
    }

    fn of_log(tables: Vec<Table>) -> Data {
        let sheets = tables.into_iter().map(|mut table| {
            named_here(&mut table);
            let lines = table.numbers.iter().map(|&number| number - 1).collect();
            let mut sheet = Sheet::new(table, Rows::Lines(lines));
            // What it says is what it is read for.
            sheet.give_room(sheet.columns().saturating_sub(1));
            sheet
        });
        Data::new(Origin::Log, sheets.collect(), None)
    }

    fn charted(origin: Origin, drawing: Drawing) -> Data {
        let mut data = Data::new(origin, Vec::new(), None);
        data.form = Form::Diagram;
        data.chart = Some(Chart::new(drawing));
        data
    }

    /// `text`, JSON and its like — or, not the `whole` of it, its first
    /// lines.
    pub fn of_json(path: &Path, text: Arc<String>, whole: bool) -> Option<Data> {
        if whole && let Some(data) = Data::of_lock(path, &text) {
            return Some(data);
        }
        let json = Arc::new(Json::read(path, text)?);
        // A lone value is its text.
        if json.count(ROOT) == 0 {
            return None;
        }
        if json.syntax().is_some() {
            let flow = flows::flow_of(path).filter(|_| whole);
            let map = flow.and_then(|flow| Some((flow, flows::map(flow, &json)?)));
            let tree = Some(Tree::new(json, whole));
            let Some((flow, map)) = map else {
                let origin = match is_toml(path) {
                    true => Origin::Toml,
                    false => Origin::Yaml,
                };
                let mut data = Data::new(origin, Vec::new(), tree);
                data.form = Form::Tree;
                return Some(data);
            };
            let origin = match flow.is_compose() {
                true => Origin::Compose,
                false => Origin::Workflow,
            };
            let mut data = Data::charted(origin, Drawing::Cards(Arc::new(map)));
            data.tree = tree;
            return Some(data);
        }
        let origin = match json.is_lines() {
            true => Origin::JsonLines,
            false => Origin::Json,
        };
        let records = json.table();
        let regular = records
            .as_ref()
            .is_some_and(|(table, held)| *held >= 60 && is_regular(table));
        let sheets = records
            .map(|(mut table, _)| {
                table.whole &= whole;
                if !whole {
                    table.total = None;
                }
                let rows = match json.is_lines() {
                    true => {
                        Rows::Lines(json.children(ROOT).map(|id| json.line(id) as u32).collect())
                    }
                    false => Rows::From(0),
                };
                Sheet::new(table, rows)
            })
            .into_iter()
            .collect();
        let mut data = Data::new(origin, sheets, Some(Tree::new(json, whole)));
        // Records alike, one a line, are read across; anything else as it
        // is nested.
        if !(origin == Origin::JsonLines && regular) {
            data.form = Form::Tree;
        }
        Some(data)
    }

    /// The tables read of a file that is no text, or is too long for it.
    pub fn of_tables(read: Sheets) -> Data {
        let Sheets { holds, sheets, map } = read;
        let origin = match holds {
            Holds::Rows => Origin::Rows,
            Holds::Log => return Data::of_log(sheets),
            Holds::Database => Origin::Database,
            Holds::Archive => Origin::Archive,
            Holds::Model => Origin::Model,
            Holds::Sql => Origin::Sql,
        };
        let tree = (origin == Origin::Archive)
            .then(|| sheets.first())
            .flatten()
            .map(|files| {
                let said = |row: usize| seen_size(files.cell(row, archive::SIZE));
                let names = (0..files.row_count())
                    .map(|row| (files.cell(row, archive::NAME).text, said(row)));
                Tree::new(Arc::new(Json::of_files(names)), files.whole)
            });
        let sheets = sheets
            .into_iter()
            .map(|mut table| {
                // What Clew calls them, in the reader's language; a
                // database's and a workbook's are the file's own.
                if matches!(origin, Origin::Archive | Origin::Model) {
                    named_here(&mut table);
                }
                match table.numbers.is_empty() {
                    // A Parquet file's rows are counted from 1, its columns
                    // named apart; a sheet's as its program numbers them.
                    true => Sheet::new(table, Rows::From(1)),
                    false => Sheet::new(table, Rows::Own),
                }
            })
            .collect();
        let mut data = Data::new(origin, sheets, tree);
        data.chart = map
            .filter(ProjectMap::is_well_formed)
            .map(|map| Chart::new(Drawing::Cards(Arc::new(map))));
        data.form = match origin {
            Origin::Archive => Form::Tree,
            Origin::Model | Origin::Sql if data.chart.is_some() => Form::Diagram,
            _ => Form::Table,
        };
        data
    }

    fn new(origin: Origin, sheets: Vec<Sheet>, tree: Option<Tree>) -> Data {
        Data {
            origin,
            form: Form::Table,
            sheets,
            sheet: 0,
            tree,
            chart: None,
            text_first: false,
            room: None,
            generation: super::viewer::next_generation(),
            kept_scroll: HashMap::new(),
        }
    }

    /// What its search results are known by: another number and they are of
    /// rows no longer where they were.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    fn moved_on(&mut self) {
        self.generation = super::viewer::next_generation();
    }

    /// Where what card `card` is of is read — its `field`, where that was
    /// pressed.
    pub fn place_of(&self, card: usize, field: Option<usize>) -> Option<CardPlace> {
        let node = self.chart.as_ref()?.cards()?.nodes.get(card)?;
        let cell = |sheet: usize, row: usize| CardPlace::Cell { sheet, row };
        match self.origin {
            Origin::Database => {
                let sheets = self.sheets.iter();
                let mut named = sheets.map(|sheet| sheet.table.name == node.label);
                Some(cell(named.position(|is| is)?, 0))
            }
            // A step's card says which row of them it is; what goes in and
            // comes out is told of first.
            Origin::Model if node.kind == "op" => {
                let steps = |sheet: &Sheet| sheet.table.columns.len() == 5 && !sheet.is_numeric(4);
                let sheet = self.sheets.iter().position(steps)?;
                Some(cell(sheet, node.line.checked_sub(1)?))
            }
            Origin::Model => {
                let told = |sheet: &Sheet| sheet.table.columns.len() == 2;
                let at = self.sheets.iter().position(told)?;
                let sheet = &self.sheets[at];
                let says = |row: &usize| sheet.table.cell(*row, 1).text.contains(&node.label);
                let row = (0..sheet.table.row_count()).find(says);
                Some(cell(at, row.unwrap_or(0)))
            }
            _ => {
                let line = field.and_then(|field| node.fields.get(field)?.line.checked_sub(1));
                Some(CardPlace::Line(line.or(node.line.checked_sub(1))?))
            }
        }
    }

    /// The table shown, while one is.
    pub fn table(&self) -> Option<&Sheet> {
        match self.form {
            Form::Table => self.sheets.get(self.sheet),
            _ => None,
        }
    }

    pub fn table_mut(&mut self) -> Option<&mut Sheet> {
        match self.form {
            Form::Table => self.sheets.get_mut(self.sheet),
            _ => None,
        }
    }

    /// The tree shown, while it is.
    pub fn tree(&self) -> Option<&Tree> {
        self.tree.as_ref().filter(|_| self.form == Form::Tree)
    }

    pub fn tree_mut(&mut self) -> Option<&mut Tree> {
        self.tree.as_mut().filter(|_| self.form == Form::Tree)
    }

    /// The diagram shown, while it is.
    pub fn chart(&self) -> Option<&Chart> {
        self.chart.as_ref().filter(|_| self.form == Form::Diagram)
    }

    pub fn chart_mut(&mut self) -> Option<&mut Chart> {
        self.chart.as_mut().filter(|_| self.form == Form::Diagram)
    }

    /// Whether it is a drawing that could not be drawn: the text it is of
    /// is shown for it.
    pub fn is_undrawn(&self) -> bool {
        let drawing = self.chart.as_ref().map(|chart| &chart.drawing);
        matches!(drawing, Some(Drawing::Mermaid { failed: true, .. }))
    }

    /// The ways a file of its kind can be shown, in the order they are
    /// offered — one this file cannot be among them. None for a file that
    /// is shown one way.
    pub fn forms(&self) -> &'static [Form] {
        use Form::{Diagram, Source, Table, Tree};
        match self.origin {
            Origin::Rows | Origin::Env | Origin::Log => &[Table, Source],
            Origin::Json | Origin::JsonLines => &[Tree, Table, Source],
            Origin::Yaml | Origin::Toml => &[Tree, Source],
            Origin::Lock if self.tree.is_some() => &[Table, Tree, Source],
            Origin::Lock => &[Table, Source],
            Origin::Database => &[Table, Diagram],
            Origin::Archive => &[Tree, Table],
            Origin::Model if self.chart.is_some() => &[Diagram, Table],
            Origin::Model => &[],
            Origin::Workflow | Origin::Compose => &[Diagram, Tree, Source],
            Origin::Sql | Origin::Mermaid => &[Diagram, Source],
        }
    }

    /// Whether it can be shown in `form`.
    pub fn has(&self, form: Form) -> bool {
        match form {
            Form::Diagram => self.chart.is_some() && !self.is_undrawn(),
            Form::Table => !self.sheets.is_empty(),
            Form::Tree => self.tree.is_some(),
            Form::Source => true,
        }
    }

    /// Show it in `form`, or its sheet `sheet`, the view left at `scroll`:
    /// where the one now shown is to be scrolled to.
    pub fn show(&mut self, form: Form, sheet: usize, scroll: (f32, f32)) -> (f32, f32) {
        let was = (self.form, self.sheet);
        self.kept_scroll.insert(was, scroll);
        if form != Form::Source && self.has(form) {
            self.form = form;
        }
        self.sheet = sheet.min(self.sheets.len().saturating_sub(1));
        if was != (self.form, self.sheet) {
            self.moved_on();
        }
        self.kept_scroll
            .get(&(self.form, self.sheet))
            .copied()
            .unwrap_or_default()
    }

    /// Set the shown table's rows in the order of `column`'s values — then,
    /// asked again, from the last, and then as they are in the file.
    pub fn sort(&mut self, column: usize) {
        let Some(sheet) = self.table() else {
            return;
        };
        let down = match sheet.sorted {
            Some(Sort { column: by, down }) if by == column => match down {
                false => Some(true),
                true => None,
            },
            _ => Some(false),
        };
        self.sort_by(down.map(|down| Sort { column, down }));
    }

    /// Set the shown table's rows in the order of `sort`, or the file's.
    pub fn sort_by(&mut self, sort: Option<Sort>) {
        if let Some(sheet) = self.table_mut() {
            sheet.set_order(sort);
            self.moved_on();
        }
    }

    /// Set out what depends on the room it has, a character `char_w` wide.
    pub fn fit(&mut self, char_w: f32) {
        if let (Some(tree), Some(room)) = (&mut self.tree, self.room) {
            let numbers = tree.numbers_w(char_w);
            tree.set_room(room.width - numbers, char_w);
        }
    }

    /// The rows a page of it is, less the one that stays in sight.
    pub fn page(&self, row_h: f32, foot: f32) -> usize {
        let height = self.room.map_or(0.0, |room| room.height) - foot;
        let head = self.table().map_or(0.0, |_| head_h(row_h));
        (((height - head) / row_h) as usize)
            .saturating_sub(1)
            .max(1)
    }

    /// Where a view scrolled to `at` is to be scrolled to for what is
    /// picked to be in it, its last `foot` covered: `None` while nothing is
    /// picked, or it has no size. `from_afar`: with rows over it, where it
    /// was not in view.
    pub fn in_view(
        &self,
        at: (f32, f32),
        row_h: f32,
        char_w: f32,
        foot: f32,
        from_afar: bool,
    ) -> Option<(f32, f32)> {
        let room = self.room?;
        let (mut x, mut y) = at;
        let (row, head) = match (self.table(), self.tree()) {
            (Some(sheet), _) => {
                let (row, column) = sheet.pick?.head;
                let edges = sheet.edges(char_w);
                let seen = (room.width - sheet.numbers_w(char_w)).max(0.0);
                let (left, right) = (edges[column], edges[column + 1]);
                if left < x {
                    x = left;
                } else if right > x + seen {
                    x = (right - seen).min(left);
                }
                (row, head_h(row_h))
            }
            (_, Some(tree)) => (tree.row_of(tree.pick?)?, TREE_TOP),
            _ => return None,
        };
        // Along the foot runs the bar that scrolls it across.
        let seen = (room.height - head - foot.max(12.0)).max(row_h);
        let top = row as f32 * row_h;
        if top < y || top + row_h > y + seen {
            y = match from_afar {
                true => top - ((seen / 3.0) / row_h).floor() * row_h,
                false if top < y => top,
                false => top + row_h - seen,
            };
        }
        Some((x, y.max(0.0)))
    }

    /// Every cell, name or value `matcher` finds something in, in the order
    /// they are shown: a table's by row and column, row 0 its names; a
    /// tree's by number, its name at 0 and itself at 1.
    pub fn find(&self, matcher: &PreviewMatcher) -> Vec<Match> {
        let mut out = Vec::new();
        if let Some(sheet) = self.table() {
            let columns = sheet.columns();
            for column in 0..columns {
                if !matcher.ranges(&sheet.name(column)).is_empty() {
                    out.push((0, column, 0));
                }
            }
            for row in 0..sheet.rows() {
                for column in 0..columns {
                    let (said, _) = sheet.seen(row, column);
                    if !said.is_empty()
                        && !sheet.is_hidden((row, column))
                        && !matcher.ranges(&said).is_empty()
                    {
                        out.push((row + 1, column, 0));
                    }
                }
            }
        } else if let Some(map) = self.chart().and_then(Chart::cards) {
            // A card by its name, or by a line of it.
            for (n, node) in map.nodes.iter().enumerate() {
                let says = |text: &str| !matcher.ranges(text).is_empty();
                let lines = &node.fields;
                if says(&node.label) || lines.iter().any(|f| says(&f.name) || says(&f.ty)) {
                    out.push((n, 0, 0));
                }
            }
        } else if let Some(tree) = self.tree() {
            let json = &tree.json;
            for id in json.within(ROOT).skip(1) {
                if json
                    .key(id)
                    .is_some_and(|key| !matcher.ranges(&key).is_empty())
                {
                    out.push((id as usize, 0, 0));
                }
                if !json.kind(id).holds() && !matcher.ranges(&json.said(id)).is_empty() {
                    out.push((id as usize, 1, 0));
                }
            }
        }
        out
    }

    /// The line of the file (from 0) the reader is at in the view shown,
    /// where the file has lines.
    pub fn line(&self) -> Option<usize> {
        match self.form {
            Form::Table => {
                let (row, _) = self.table()?.pick?.head;
                self.line_of_row(row)
            }
            Form::Diagram => {
                let chart = self.chart()?;
                let line = chart.cards()?.nodes.get(chart.pick?)?.line;
                line.checked_sub(1)
            }
            Form::Tree => {
                let tree = self.tree()?;
                Some(tree.json.line(tree.pick?))
            }
            Form::Source => None,
        }
    }

    /// The line of the file (from 0) the view shown is read at, scrolled `y`
    /// down, its rows `row_h` tall: the picked one's, while that is in view —
    /// said so — else that of the row it is scrolled to (`viewer::read_at`).
    pub fn line_read(&self, y: f32, row_h: f32) -> Option<(usize, bool)> {
        let (picked, rows, head) = match self.form {
            Form::Table => {
                let sheet = self.table()?;
                let picked = sheet.pick.map(|pick| pick.head.0);
                (picked, sheet.rows(), head_h(row_h))
            }
            Form::Tree => {
                let tree = self.tree()?;
                let picked = tree.pick.and_then(|id| tree.row_of(id));
                (picked, tree.rows.len(), TREE_TOP)
            }
            Form::Diagram | Form::Source => return self.line().map(|line| (line, true)),
        };
        let height = self.room.map_or(0.0, |room| (room.height - head).max(0.0));
        let in_view = |row: usize| {
            let top = row as f32 * row_h;
            top > y - row_h && top < y + height
        };
        if picked.is_some_and(in_view) {
            return self.line().map(|line| (line, true));
        }
        let most = rows as f32 * row_h - height;
        let row = ((y + read_at(y, most, height)) / row_h) as usize;
        let row = row.min(rows.checked_sub(1)?);
        let line = match self.form {
            Form::Tree => {
                let tree = self.tree()?;
                tree.json.line(tree.rows.get(row)?.id)
            }
            _ => self.line_of_row(row)?,
        };
        Some((line, false))
    }

    /// The line the table's `row` begins on: a record of a list, that it does.
    fn line_of_row(&self, row: usize) -> Option<usize> {
        let sheet = self.table()?;
        sheet.line(row).or_else(|| {
            let json = &self.tree.as_ref()?.json;
            let id = json.children(ROOT).nth(sheet.table_row(row))?;
            Some(json.line(id))
        })
    }

    /// Put the reader at what stands on `line` (from 0): the row to have in
    /// view, of the view shown.
    pub fn go_to_line(&mut self, line: usize) -> Option<usize> {
        match self.form {
            Form::Table => {
                let has_lines = self.table().is_some_and(Sheet::has_lines);
                let row = match self.tree.as_ref().filter(|_| !has_lines) {
                    Some(tree) => {
                        let mut id = tree.json.at_line(line);
                        while let Some(parent) = tree.json.parent(id).filter(|&p| p != ROOT) {
                            id = parent;
                        }
                        (id != ROOT).then(|| tree.json.place(id))
                    }
                    None => None,
                };
                let sheet = self.table_mut()?;
                let row = match row {
                    Some(row) => row,
                    None => sheet.row_on_line(line)?,
                };
                let row = sheet.shown_row(row)?;
                let column = sheet.pick.map_or(0, |pick| pick.head.1);
                sheet.pick = Some(Pick::at((row, column)));
                Some(row)
            }
            Form::Tree => {
                let tree = self.tree_mut()?;
                let id = tree.json.at_line(line);
                // The whole has no row of its own: its first value's.
                tree.go_to(if id == ROOT { ROOT + 1 } else { id })
            }
            Form::Diagram => {
                let chart = self.chart_mut()?;
                match chart.card_on_line(line) {
                    Some(card) => chart.go_to(card),
                    None => chart.pick = None,
                }
                None
            }
            Form::Source => None,
        }
    }

    /// The file read again after it changed: what the reader had open,
    /// picked and sorted in `was` is so in it.
    pub fn carry(&mut self, was: &Data) {
        if self.has(was.form) {
            self.form = was.form;
        }
        let name = was.sheets.get(was.sheet).map(|s| &s.table.name);
        self.sheet = self
            .sheets
            .iter()
            .position(|sheet| Some(&sheet.table.name) == name)
            .unwrap_or(0);
        for sheet in &mut self.sheets {
            let same = was
                .sheets
                .iter()
                .find(|old| old.table.name == sheet.table.name);
            if let Some(old) = same {
                sheet.carry(old);
            }
        }
        if let (Some(tree), Some(old)) = (&mut self.tree, &was.tree) {
            tree.carry(old);
        }
        if let (Some(chart), Some(old)) = (&mut self.chart, &was.chart) {
            chart.carry(old);
        }
        self.kept_scroll = was.kept_scroll.clone();
        self.room = was.room;
    }
}

impl Chart {
    fn carry(&mut self, old: &Chart) {
        (self.fitted, self.focused) = (old.fitted, old.focused);
        match (&mut self.drawing, &old.drawing) {
            (Drawing::Cards(map), Drawing::Cards(was)) => {
                let picked = old.pick.and_then(|n| was.nodes.get(n));
                self.pick = picked.and_then(|card| {
                    let same = |node: &clew_protocol::MapNode| {
                        node.label == card.label && node.kind == card.kind
                    };
                    map.nodes.iter().position(same)
                });
            }
            // What was drawn stays until this is.
            (
                Drawing::Mermaid { key, before, .. },
                Drawing::Mermaid {
                    key: was,
                    before: shown,
                    failed,
                },
            ) if key != was => *before = if *failed { *shown } else { Some(*was) },
            (
                Drawing::Mermaid { before, failed, .. },
                Drawing::Mermaid {
                    before: shown,
                    failed: did,
                    ..
                },
            ) => (*before, *failed) = (*shown, *did),
            _ => {}
        }
    }
}

/// `table`'s own name and its columns', said in the reader's language: for
/// one whose names are Clew's and not the file's.
fn named_here(table: &mut Table) {
    let here = |name: &str| -> Option<&'static str> {
        Some(match name {
            "Name" => tr!("Name"),
            "Value" => tr!("Value"),
            "Comment" => tr!("Comment"),
            "Package" => tr!("Package"),
            "Version" => tr!("Version"),
            "Used By" => tr!("Used By"),
            "From" => tr!("From"),
            "Time" => tr!("Time"),
            "Level" => tr!("Level"),
            "Message" => tr!("Message"),
            "Size" => tr!("Size"),
            "Packed" => tr!("Packed"),
            "Modified" => tr!("Modified"),
            "Type" => tr!("Type"),
            "Shape" => tr!("Shape"),
            "Parameters" => tr!("Parameters"),
            "Operator" => tr!("Operator"),
            "Inputs" => tr!("Inputs"),
            "Outputs" => tr!("Outputs"),
            "Attributes" => tr!("Attributes"),
            "Packages" => tr!("Packages"),
            "Several Versions" => tr!("Several Versions"),
            "All" => tr!("All"),
            "Errors" => tr!("Errors"),
            "Warnings" => tr!("Warnings"),
            "Tensors" => tr!("Tensors"),
            "Details" => tr!("Details"),
            "Nodes" => tr!("Nodes"),
            "Values" => tr!("Values"),
            _ => return None,
        })
    };
    if let Some(name) = here(&table.name) {
        table.name = name.to_string();
    }
    for column in &mut table.columns {
        if let Some(name) = here(&column.name) {
            column.name = name.to_string();
        }
    }
}

/// How large a cell of a size says something is, as it is read; nothing
/// for what has none.
fn seen_size(cell: Cell<'_>) -> String {
    cell.text
        .parse()
        .map_or(String::new(), crate::ui::human_size)
}

/// Whether a list of records reads well across: few enough columns, most of
/// what is in them a word or a number.
fn is_regular(table: &Table) -> bool {
    const MOST_COLUMNS: usize = 40;
    const SAMPLE: usize = 200;
    let columns = table.column_count();
    if table.row_count() < 2 || !(2..=MOST_COLUMNS).contains(&columns) {
        return false;
    }
    let rows = table.row_count().min(SAMPLE);
    let nested = (0..rows)
        .flat_map(|row| (0..columns).map(move |column| (row, column)))
        .filter(|&(row, column)| table.cell(row, column).kind == CellKind::Nested)
        .count();
    nested * 10 <= rows * columns * 4
}

/// How a table's rows are numbered.
#[derive(Debug, Clone)]
enum Rows {
    /// By the line of the file each begins on, from 0.
    Lines(Arc<[u32]>),
    /// One after the other, from this.
    From(usize),
    /// As the table itself numbers them, by no line of a file.
    Own,
}

/// The values of a column shown only when asked for: what a program is
/// given to keep.
#[derive(Debug, Clone)]
struct Hidden {
    column: usize,
    /// Which rows' are, and which of them the reader has asked to see.
    rows: Arc<[bool]>,
    shown: Vec<bool>,
}

/// What stands for a value that is hidden: as long for each, so that it
/// says nothing of it.
pub const DOTS: &str = "••••••••";

/// A cell's row, as shown, and column.
pub type Spot = (usize, usize);

/// What is picked of a table: the cells between two, the one it was begun
/// at and the one it was brought to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pick {
    pub anchor: Spot,
    pub head: Spot,
}

impl Pick {
    pub fn at(spot: Spot) -> Pick {
        Pick {
            anchor: spot,
            head: spot,
        }
    }

    /// Its rows and its columns.
    pub fn area(&self) -> (Range<usize>, Range<usize>) {
        let span = |a: usize, b: usize| a.min(b)..a.max(b) + 1;
        (
            span(self.anchor.0, self.head.0),
            span(self.anchor.1, self.head.1),
        )
    }

    pub fn is_one(&self) -> bool {
        self.anchor == self.head
    }

    pub fn holds(&self, (row, column): Spot) -> bool {
        let (rows, columns) = self.area();
        rows.contains(&row) && columns.contains(&column)
    }
}

/// The order a table's rows are shown in, by a column's values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sort {
    pub column: usize,
    /// From the last to the first.
    pub down: bool,
}

/// What the cells picked come to, where more than one is a number.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sum {
    pub count: usize,
    pub sum: f64,
    /// Whether they are sizes, in bytes.
    pub sizes: bool,
}

/// A table, and where the reader is in it.
#[derive(Debug, Clone)]
pub struct Sheet {
    pub table: Arc<Table>,
    numbered: Rows,
    /// Each column's width, in characters.
    widths: Vec<f32>,
    /// The columns of numbers, set at their right.
    numeric: Vec<bool>,
    order: Option<Arc<Vec<u32>>>,
    hidden: Option<Hidden>,
    pub sorted: Option<Sort>,
    pub pick: Option<Pick>,
}

/// The least and the most characters wide a column opens at; a lone one,
/// with nothing beside it, at as many more.
const COLUMN_LEAST: f32 = 4.0;
const COLUMN_MOST: f32 = 36.0;
const LONE_COLUMN_MOST: f32 = 120.0;
/// The most a column is made as wide as its longest cell for.
const FITTED_MOST: f32 = 240.0;
/// How narrow the reader can make one.
const DRAGGED_LEAST: f32 = 2.0;
/// The rows a column's width is taken from: its first, and as many of the
/// rest, spread over them.
const SAMPLE: usize = 400;

/// The room on each side of a cell's text.
pub const CELL_PAD: f32 = 10.0;

/// How tall the names of a table's columns stand over rows `row_h` tall.
pub fn head_h(row_h: f32) -> f32 {
    row_h + 4.0
}

impl Sheet {
    fn new(table: Table, numbered: Rows) -> Sheet {
        let columns = table.column_count();
        let mut sheet = Sheet {
            table: Arc::new(table),
            numbered,
            widths: Vec::new(),
            numeric: Vec::new(),
            order: None,
            hidden: None,
            sorted: None,
            pick: None,
        };
        let most = if columns == 1 {
            LONE_COLUMN_MOST
        } else {
            COLUMN_MOST
        };
        for column in 0..columns {
            let (widest, numeric) = sheet.measure(column);
            sheet.widths.push(widest.clamp(COLUMN_LEAST, most));
            sheet.numeric.push(numeric);
        }
        sheet
    }

    /// Open `column` as wide as one alone is.
    fn give_room(&mut self, column: usize) {
        let (widest, _) = self.measure(column);
        if let Some(width) = self.widths.get_mut(column) {
            *width = widest.clamp(COLUMN_LEAST, LONE_COLUMN_MOST);
        }
    }

    /// How wide `column`'s widest cell is, of those looked at, and whether
    /// its values are numbers.
    fn measure(&self, column: usize) -> (f32, bool) {
        let of = self.kind_name(column);
        let mut widest = cols(&self.name(column));
        if !of.is_empty() {
            widest += 1 + cols(of);
        }
        // Room for the mark of the order the rows are in.
        widest += 2;
        let rows = self.rows();
        let step = (rows.saturating_sub(SAMPLE) / SAMPLE).max(1);
        let sample = (0..rows.min(SAMPLE)).chain((SAMPLE..rows).step_by(step));
        let (mut numbers, mut others) = (0, 0);
        for row in sample {
            let cell = self.cell(row, column);
            if cell.kind == CellKind::Null {
                continue;
            }
            let said = match cell.kind {
                CellKind::Size => seen_size(cell).into(),
                // By its first line: a cell is one.
                _ => std::borrow::Cow::Borrowed(cell.text.lines().next().unwrap_or_default()),
            };
            widest = widest.max(cols_upto(&said, FITTED_MOST as usize));
            match cell.kind {
                CellKind::Number | CellKind::Size => numbers += 1,
                // What came to nothing among numbers; a log's word is one.
                CellKind::Error if cell.text.starts_with('#') => numbers += 1,
                _ if cell.is_blank() => {}
                _ => others += 1,
            }
        }
        (widest as f32, numbers > others * 4)
    }

    /// Its rows, the one that names its columns aside.
    pub fn rows(&self) -> usize {
        self.table.row_count() - self.first()
    }

    pub fn columns(&self) -> usize {
        self.table.column_count()
    }

    /// The first row that is one of its values.
    fn first(&self) -> usize {
        usize::from(self.table.header)
    }

    /// The table's row shown as `row`, among those of its values.
    fn table_row(&self, row: usize) -> usize {
        match &self.order {
            Some(order) => order.get(row).map_or(row, |&at| at as usize),
            None => row,
        }
    }

    /// Where row `at` of its values is shown.
    fn shown_row(&self, at: usize) -> Option<usize> {
        match &self.order {
            Some(order) => order.iter().position(|&row| row as usize == at),
            None => (at < self.rows()).then_some(at),
        }
    }

    /// Pick row `at` of the table, wherever it is shown.
    pub fn go_to_row(&mut self, at: usize) -> Option<Spot> {
        let row = self.shown_row(at)?;
        self.pick_at((row, 0), false);
        Some((row, 0))
    }

    /// The last row that begins on `line` of the file or before it.
    fn row_on_line(&self, line: usize) -> Option<usize> {
        let Rows::Lines(lines) = &self.numbered else {
            return None;
        };
        let after = lines.partition_point(|&start| start as usize <= line);
        (self.rows() > 0).then(|| after.saturating_sub(1 + self.first()))
    }

    /// The cell shown at `row` and `column`.
    pub fn cell(&self, row: usize, column: usize) -> Cell<'_> {
        self.table.cell(self.table_row(row) + self.first(), column)
    }

    /// The cell shown at `row` and `column` as it is read there: what it
    /// says, or what stands for it.
    pub fn seen(&self, row: usize, column: usize) -> (std::borrow::Cow<'_, str>, CellKind) {
        let cell = self.cell(row, column);
        if self.is_hidden((row, column)) {
            return (DOTS.into(), CellKind::Null);
        }
        match cell.kind {
            CellKind::Size => (seen_size(cell).into(), cell.kind),
            _ => (cell.text.into(), cell.kind),
        }
    }

    /// Whether the value at `spot` is one to ask for, and is not asked for.
    pub fn is_hidden(&self, spot: Spot) -> bool {
        self.keeps(spot).is_some_and(|shown| !shown)
    }

    /// Whether the value at `spot`, one to ask for, is shown: `None` for
    /// any other.
    pub fn keeps(&self, (row, column): Spot) -> Option<bool> {
        let hidden = self.hidden.as_ref().filter(|of| of.column == column)?;
        let at = self.table_row(row);
        hidden.rows.get(at)?.then(|| hidden.shown[at])
    }

    /// Show the value at `spot`, or hide it again: whether there is one to.
    pub fn toggle_hidden(&mut self, spot: Spot) -> bool {
        let Some(shown) = self.keeps(spot) else {
            return false;
        };
        let at = self.table_row(spot.0);
        if let Some(hidden) = &mut self.hidden {
            hidden.shown[at] = !shown;
        }
        true
    }

    /// Whether every value there is to ask for is shown: `None` where there
    /// is none.
    pub fn all_shown(&self) -> Option<bool> {
        let hidden = self.hidden.as_ref()?;
        let mut asked = hidden.rows.iter().zip(&hidden.shown);
        Some(asked.all(|(&is, &shown)| !is || shown))
    }

    /// Show every value there is to ask for, or none.
    pub fn show_hidden(&mut self, show: bool) {
        if let Some(hidden) = &mut self.hidden {
            hidden.shown.fill(show);
        }
    }

    /// What `column` is called: by the file, or by its letters.
    pub fn name(&self, column: usize) -> std::borrow::Cow<'_, str> {
        if let Some(named) = self.table.columns.get(column) {
            return named.name.as_str().into();
        }
        match self.table.header {
            true => self.table.cell(0, column).text.into(),
            false => tables::letters(column).into(),
        }
    }

    /// The type the file says `column`'s values are of, where it does.
    pub fn kind_name(&self, column: usize) -> &str {
        self.table
            .columns
            .get(column)
            .map_or("", |column| &column.of)
    }

    pub fn is_numeric(&self, column: usize) -> bool {
        self.numeric.get(column).copied().unwrap_or(false)
    }

    /// What `row` is numbered: the file's own number of it, whatever order
    /// the rows are in.
    pub fn number(&self, row: usize) -> usize {
        let at = self.table_row(row) + self.first();
        match &self.numbered {
            Rows::Lines(lines) => lines.get(at).map_or(at, |&line| line as usize) + 1,
            Rows::From(first) => at + first,
            Rows::Own => self.table.numbers.get(at).map_or(at, |&n| n as usize),
        }
    }

    fn has_lines(&self) -> bool {
        matches!(self.numbered, Rows::Lines(_))
    }

    /// The line `row` begins on, from 0, where the file has lines.
    fn line(&self, row: usize) -> Option<usize> {
        match &self.numbered {
            Rows::Lines(_) => Some(self.number(row) - 1),
            Rows::From(_) | Rows::Own => None,
        }
    }

    /// The greatest number a row has: what the column of them is as wide as.
    fn last_number(&self) -> usize {
        match &self.numbered {
            Rows::Lines(lines) => lines.iter().max().map_or(0, |&line| line as usize) + 1,
            Rows::From(first) => self.table.row_count() + first,
            Rows::Own => self.table.numbers.last().map_or(0, |&n| n as usize),
        }
    }

    /// A cell by its place, as a spreadsheet names it: `B7`.
    pub fn place(&self, (row, column): Spot) -> String {
        format!("{}{}", tables::letters(column), self.number(row))
    }

    // -- where it is drawn ---------------------------------------------------

    /// How wide the column of its rows' numbers is, a character `char_w`
    /// wide.
    pub fn numbers_w(&self, char_w: f32) -> f32 {
        let digits = self.last_number().to_string().len().max(3);
        digits as f32 * char_w + 2.0 * CELL_PAD
    }

    pub fn column_w(&self, column: usize, char_w: f32) -> f32 {
        // Up: a part of a pixel short, and its longest cell loses a letter.
        (self.widths.get(column).copied().unwrap_or(COLUMN_LEAST) * char_w + 2.0 * CELL_PAD).ceil()
    }

    /// Where each column begins, from the first, and where the last ends.
    pub fn edges(&self, char_w: f32) -> Vec<f32> {
        let mut edges = vec![0.0];
        let mut at = 0.0;
        for column in 0..self.columns() {
            at += self.column_w(column, char_w);
            edges.push(at);
        }
        edges
    }

    /// Make `column` `width` wide.
    pub fn set_column_w(&mut self, column: usize, width: f32, char_w: f32) {
        if let Some(chars) = self.widths.get_mut(column) {
            *chars = ((width - 2.0 * CELL_PAD) / char_w).clamp(DRAGGED_LEAST, FITTED_MOST);
        }
    }

    /// Make `column` as wide as its longest cell.
    pub fn fit_column(&mut self, column: usize) {
        let widest = (0..self.rows())
            .map(|row| cols_upto(&self.seen(row, column).0, FITTED_MOST as usize))
            .max()
            .unwrap_or(0);
        let named = self.measure(column).0;
        if let Some(chars) = self.widths.get_mut(column) {
            *chars = (widest as f32).max(named).clamp(COLUMN_LEAST, FITTED_MOST);
        }
    }

    // -- what the reader does ------------------------------------------------

    /// Bring the pick by `rows` and `columns` — its head alone to `extend`
    /// it: where its head is now.
    pub fn step(&mut self, rows: i64, columns: i64, extend: bool) -> Option<Spot> {
        if self.rows() == 0 || self.columns() == 0 {
            return None;
        }
        let Some(pick) = self.pick else {
            self.pick = Some(Pick::at((0, 0)));
            return Some((0, 0));
        };
        let on = |at: usize, by: i64, count: usize| {
            (at as i64).saturating_add(by).clamp(0, count as i64 - 1) as usize
        };
        let head = (
            on(pick.head.0, rows, self.rows()),
            on(pick.head.1, columns, self.columns()),
        );
        self.pick = Some(match extend {
            true => Pick { head, ..pick },
            false => Pick::at(head),
        });
        Some(head)
    }

    /// Pick `spot`, or bring the pick there.
    pub fn pick_at(&mut self, spot: Spot, extend: bool) {
        let head = (
            spot.0.min(self.rows().saturating_sub(1)),
            spot.1.min(self.columns().saturating_sub(1)),
        );
        if self.rows() == 0 {
            return;
        }
        self.pick = Some(match self.pick {
            Some(pick) if extend => Pick { head, ..pick },
            _ => Pick::at(head),
        });
    }

    /// Pick `row` whole, or the rows to it.
    pub fn pick_row(&mut self, row: usize, extend: bool) {
        let last = self.columns().saturating_sub(1);
        let anchor = match self.pick {
            Some(pick) if extend => pick.anchor.0,
            _ => row,
        };
        if self.rows() > 0 {
            self.pick = Some(Pick {
                anchor: (anchor, 0),
                head: (row.min(self.rows() - 1), last),
            });
        }
    }

    /// Pick `column` whole.
    pub fn pick_column(&mut self, column: usize) {
        if self.rows() > 0 && column < self.columns() {
            self.pick = Some(Pick {
                anchor: (0, column),
                head: (self.rows() - 1, column),
            });
        }
    }

    pub fn pick_all(&mut self) {
        if self.rows() > 0 && self.columns() > 0 {
            self.pick = Some(Pick {
                anchor: (0, 0),
                head: (self.rows() - 1, self.columns() - 1),
            });
        }
    }

    /// What is picked, to be pasted: a cell as it reads, more of them as a
    /// spreadsheet takes them — and, every row picked, under their names.
    pub fn copied(&self) -> Option<String> {
        let pick = self.pick?;
        if pick.is_one() {
            return Some(self.cell(pick.head.0, pick.head.1).text.to_string());
        }
        let (rows, columns) = pick.area();
        let mut out = String::new();
        let named = self.table.header || !self.table.columns.is_empty();
        if named && rows.len() == self.rows() && rows.len() > 1 {
            for column in columns.clone() {
                if column > columns.start {
                    out.push('\t');
                }
                out.push_str(&tables::pasted(&self.name(column)));
            }
            out.push('\n');
        }
        for row in rows {
            for column in columns.clone() {
                if column > columns.start {
                    out.push('\t');
                }
                out.push_str(&tables::pasted(self.cell(row, column).text));
            }
            out.push('\n');
        }
        Some(out)
    }

    /// What the numbers picked come to, where there are two or more.
    pub fn sum(&self) -> Option<Sum> {
        /// Past this many it is not reckoned as the pick is brought on.
        const MOST: usize = 2_000_000;
        let (rows, columns) = self.pick?.area();
        if rows.len().saturating_mul(columns.len()) > MOST {
            return None;
        }
        let (mut count, mut sum, mut sizes) = (0, 0.0, 0);
        for row in rows {
            for column in columns.clone() {
                let cell = self.cell(row, column);
                if matches!(cell.kind, CellKind::Number | CellKind::Size)
                    && let Some(value) = value_of(cell.text)
                {
                    count += 1;
                    sizes += usize::from(cell.kind == CellKind::Size);
                    sum += value;
                }
            }
        }
        (count > 1).then_some(Sum {
            count,
            sum,
            sizes: sizes == count,
        })
    }

    /// Show the rows in the order of `sort`, the cell picked still picked.
    fn set_order(&mut self, sort: Option<Sort>) {
        let picked = self
            .pick
            .map(|pick| (self.table_row(pick.head.0), pick.head.1));
        self.sorted = sort;
        self.order = sort.map(|Sort { column, down }| {
            let first = self.first();
            let mut rows: Vec<(SortKey<'_>, u32)> = (0..self.rows())
                .map(|row| {
                    let cell = self.table.cell(row + first, column);
                    (SortKey::of(cell), row as u32)
                })
                .collect();
            rows.sort_by(|(a, _), (b, _)| a.order(b, down));
            Arc::new(rows.into_iter().map(|(_, row)| row).collect())
        });
        self.pick = picked.and_then(|(row, column)| {
            let row = self.shown_row(row)?;
            Some(Pick::at((row, column)))
        });
    }

    fn carry(&mut self, old: &Sheet) {
        if self.columns() == old.columns() {
            self.widths = old.widths.clone();
        }
        // What was asked for is shown still, by the name it has.
        if let (Some(hidden), Some(was)) = (&mut self.hidden, &old.hidden) {
            for (at, shown) in hidden.shown.iter_mut().enumerate() {
                let name = self.table.cell(at, 0).text;
                let mut before = was.shown.iter().enumerate().filter(|(_, shown)| **shown);
                *shown = before.any(|(row, _)| old.table.cell(row, 0).text == name);
            }
        }
        if let Some(sort) = old.sorted.filter(|sort| sort.column < self.columns()) {
            self.set_order(Some(sort));
        }
        self.pick = old
            .pick
            .filter(|_| self.rows() > 0 && self.columns() > 0)
            .map(|pick| {
                let within = |(row, column): Spot| {
                    (row.min(self.rows() - 1), column.min(self.columns() - 1))
                };
                Pick {
                    anchor: within(pick.anchor),
                    head: within(pick.head),
                }
            });
    }
}

/// The number a cell of one is: `12%` too, and `€ 1,234.50`.
fn value_of(text: &str) -> Option<f64> {
    tables::number(text).or_else(|| text.parse().ok())
}

/// A cell, as rows are put in order by it: numbers by what they come to,
/// before words by their letters, and nothing after either way.
enum SortKey<'a> {
    Number(f64),
    Text(&'a str, String),
    None,
}

impl<'a> SortKey<'a> {
    fn of(cell: Cell<'a>) -> SortKey<'a> {
        if cell.is_blank() {
            return SortKey::None;
        }
        match cell.kind {
            CellKind::Number | CellKind::Size => value_of(cell.text)
                .filter(|value| !value.is_nan())
                .map_or(SortKey::None, SortKey::Number),
            _ => SortKey::Text(cell.text, cell.text.to_lowercase()),
        }
    }

    fn order(&self, other: &SortKey<'_>, down: bool) -> std::cmp::Ordering {
        use std::cmp::Ordering::{Greater, Less};
        let ordered = match (self, other) {
            (SortKey::None, SortKey::None) => return std::cmp::Ordering::Equal,
            (SortKey::None, _) => return Greater,
            (_, SortKey::None) => return Less,
            (SortKey::Number(a), SortKey::Number(b)) => a.total_cmp(b),
            (SortKey::Number(_), SortKey::Text(..)) => Less,
            (SortKey::Text(..), SortKey::Number(_)) => Greater,
            (SortKey::Text(a, la), SortKey::Text(b, lb)) => la.cmp(lb).then_with(|| a.cmp(b)),
        };
        if down { ordered.reverse() } else { ordered }
    }
}

/// How many columns of the code's face `text` takes: two for a character as
/// wide as two, none for one drawn over another.
pub fn cols(text: &str) -> usize {
    cols_upto(text, usize::MAX)
}

/// [`cols`], counted no further than `most`.
pub fn cols_upto(text: &str, most: usize) -> usize {
    if text.is_ascii() {
        return text.len().min(most);
    }
    let mut columns = 0;
    for c in text.chars() {
        columns += char_cols(c);
        if columns >= most {
            return most;
        }
    }
    columns
}

pub fn char_cols(c: char) -> usize {
    if c.is_ascii() {
        return 1;
    }
    match c as u32 {
        // What is drawn over the letter before it, and joins.
        0x0300..=0x036f | 0x200b..=0x200f | 0x20d0..=0x20ff | 0xfe00..=0xfe0f => 0,
        0x1100..=0x115f
        | 0x2e80..=0xa4cf
        | 0xac00..=0xd7a3
        | 0xf900..=0xfaff
        | 0xfe30..=0xfe6f
        | 0xff00..=0xff60
        | 0xffe0..=0xffe6
        | 0x1f300..=0x1f64f
        | 0x1f680..=0x1f6ff
        | 0x1f900..=0x1f9ff
        | 0x20000..=0x3fffd => 2,
        _ => 1,
    }
}

/// `text` on one line of at most `most` columns: a line break in it by its
/// mark, and what there is no room for an "…".
pub fn one_line(text: &str, most: usize) -> String {
    let mut out = String::new();
    let mut columns = 0;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let c = match c {
            '\r' if chars.peek() == Some(&'\n') => continue,
            '\n' | '\r' => '↵',
            '\t' => ' ',
            c if c.is_control() => '·',
            c => c,
        };
        let wide = char_cols(c);
        // The last column is the "…"'s, where more comes.
        if columns + wide > most || (columns + wide == most && chars.peek().is_some()) {
            out.push('…');
            return out;
        }
        columns += wide;
        out.push(c);
    }
    out
}

/// `text` over lines of at most `most` columns, broken between its words
/// where there is a space to: where each line is in it.
pub fn wrapped(text: &str, most: usize) -> Vec<Range<usize>> {
    let most = most.max(1);
    let mut out = Vec::new();
    let mut start = 0;
    for line in text.split('\n') {
        let end = start + line.strip_suffix('\r').unwrap_or(line).len();
        let mut from = start;
        let mut columns = 0;
        // After the last space: where the line can be broken.
        let mut broken = None;
        for (at, c) in text[start..end].char_indices() {
            let at = start + at;
            let wide = if c == '\t' { 4 } else { char_cols(c) };
            if columns + wide > most && at > from {
                let to = broken.filter(|&to| to > from).unwrap_or(at);
                out.push(from..to);
                from = to;
                columns = text[from..at].chars().map(char_cols).sum();
                broken = None;
            }
            columns += wide;
            if c == ' ' {
                broken = Some(at + 1);
            }
        }
        out.push(from..end);
        start += line.len() + 1;
    }
    out
}

/// A row of a tree: a value — or, `part` from 1, a line of a long text
/// opened under its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub id: Id,
    pub part: u32,
    pub depth: u16,
}

/// A long text, opened: as it reads, and its lines.
#[derive(Debug)]
pub struct Long {
    pub text: String,
    pub lines: Vec<Range<usize>>,
}

/// JSON as a tree, and where the reader is in it.
#[derive(Debug, Clone)]
pub struct Tree {
    pub json: Arc<Json>,
    /// Whether every line of the file is here.
    pub whole: bool,
    open: Vec<bool>,
    long: HashMap<Id, Arc<Long>>,
    pub rows: Arc<Vec<Row>>,
    pub pick: Option<Id>,
    /// The room its rows are drawn in, and a character's: what a text is
    /// long against. Nothing is before it is known.
    room: Option<(f32, f32)>,
}

/// The rows a tree opens with, at most: as many of its levels as fit.
const OPENED_ROWS: usize = 400;

/// How far each level of a tree stands in from the one over it, the room of
/// the mark that opens a row, and that left at the row's end.
pub const TREE_STEP: f32 = 16.0;
pub const TREE_MARK: f32 = 18.0;
pub const TREE_PAD: f32 = 12.0;
/// The room over a tree's first row.
pub const TREE_TOP: f32 = 6.0;
/// The most of a view's width its levels take, however deep: what is left
/// is the text's.
const TREE_DEEPEST: f32 = 0.5;

/// How far in a row at `depth` stands, in `room`.
pub fn tree_indent(depth: u16, room: f32) -> f32 {
    (f32::from(depth) * TREE_STEP).min((room * TREE_DEEPEST / TREE_STEP).floor() * TREE_STEP)
}

impl Tree {
    fn new(json: Arc<Json>, whole: bool) -> Tree {
        let mut tree = Tree {
            open: vec![false; json.len()],
            whole,
            json,
            long: HashMap::new(),
            rows: Arc::new(Vec::new()),
            pick: None,
            room: None,
        };
        tree.open_first();
        tree.lay_out();
        tree
    }

    /// Open the first levels of it: what there is room for. Of a value a
    /// line, none: each is its line.
    fn open_first(&mut self) {
        if self.json.is_lines() && self.json.count(ROOT) > 1 {
            return;
        }
        let mut level: Vec<Id> = self.json.children(ROOT).collect();
        let mut shown = level.len();
        loop {
            let holders: Vec<Id> = level
                .iter()
                .copied()
                .filter(|&id| self.json.kind(id).holds())
                .collect();
            let inside: usize = holders.iter().map(|&id| self.json.count(id)).sum();
            if inside == 0 || shown + inside > OPENED_ROWS {
                return;
            }
            shown += inside;
            for &id in &holders {
                self.open[id as usize] = true;
            }
            level = holders
                .iter()
                .flat_map(|&id| self.json.children(id))
                .collect();
        }
    }

    pub fn is_open(&self, id: Id) -> bool {
        match self.json.kind(id).holds() {
            true => self.open[id as usize],
            false => self.long.contains_key(&id),
        }
    }

    /// The lines of the text `id`, where it is open.
    pub fn long(&self, id: Id) -> Option<&Arc<Long>> {
        self.long.get(&id)
    }

    /// Whether `id`, at `depth`, has more than its row shows.
    pub fn opens(&self, id: Id, depth: u16) -> bool {
        match self.json.kind(id) {
            Kind::List | Kind::Record => self.json.count(id) > 0 || !self.is_leaf(id),
            _ if self.long.contains_key(&id) => true,
            kind => {
                let Some((room, char_w)) = self.room else {
                    return false;
                };
                let written = self.json.written(id);
                let broken = match kind {
                    Kind::Text => written.contains("\\n"),
                    Kind::Comment => written.contains('\n'),
                    _ => false,
                };
                let most = (self.text_w(room, depth) / char_w) as usize;
                let named = self.json.key(id).map_or(0, |key| cols(&key) + 2);
                broken || cols_upto(written, most + 1) + named + 2 > most
            }
        }
    }

    fn is_leaf(&self, id: Id) -> bool {
        self.json.children(id).next().is_none()
    }

    /// The room for the text of a row at `depth`.
    fn text_w(&self, room: f32, depth: u16) -> f32 {
        (room - tree_indent(depth, room) - TREE_MARK - TREE_PAD).max(1.0)
    }

    /// Its rows are drawn in `room`, a character `char_w` wide: long texts
    /// open are broken to it. Whether any row moved.
    pub fn set_room(&mut self, room: f32, char_w: f32) -> bool {
        if self.room == Some((room, char_w)) {
            return false;
        }
        self.room = Some((room, char_w));
        let open: Vec<Id> = self.long.keys().copied().collect();
        for &id in &open {
            self.open_long(id);
        }
        if !open.is_empty() {
            self.lay_out();
        }
        !open.is_empty()
    }

    fn depth(&self, id: Id) -> u16 {
        let mut depth = 0u16;
        let mut at = id;
        while let Some(parent) = self.json.parent(at).filter(|&parent| parent != ROOT) {
            depth = depth.saturating_add(1);
            at = parent;
        }
        depth
    }

    fn open_long(&mut self, id: Id) {
        let (room, char_w) = self.room.unwrap_or((640.0, 8.0));
        let text = self.json.said(id).into_owned();
        let depth = self.depth(id).saturating_add(1);
        let most = (self.text_w(room, depth) / char_w) as usize;
        let lines = wrapped(&text, most);
        self.long.insert(id, Arc::new(Long { text, lines }));
    }

    /// Set out its rows: what is open, and nothing under what is not.
    fn lay_out(&mut self) {
        let json = &self.json;
        let mut rows = Vec::new();
        let mut ends: Vec<Id> = Vec::new();
        let end = json.within(ROOT).end;
        let mut id = ROOT + 1;
        while id < end {
            while ends.last().is_some_and(|&end| id >= end) {
                ends.pop();
            }
            let depth = ends.len().min(u16::MAX.into()) as u16;
            rows.push(Row { id, part: 0, depth });
            if let Some(long) = self.long.get(&id) {
                rows.extend((1..=long.lines.len() as u32).map(|part| Row { id, part, depth }));
            }
            let within = json.within(id);
            if self.open[id as usize] {
                ends.push(within.end);
                id += 1;
            } else {
                id = within.end;
            }
        }
        self.rows = Arc::new(rows);
    }

    /// Open `id`, or close it: with all that is in it, `deep`.
    pub fn toggle(&mut self, id: Id, deep: bool) {
        let open = !self.is_open(id);
        self.set_open(id, open, deep);
    }

    pub fn set_open(&mut self, id: Id, open: bool, deep: bool) {
        if self.json.kind(id).holds() {
            let which = if deep {
                self.json.within(id)
            } else {
                id..id + 1
            };
            for id in which {
                if self.json.kind(id).holds() {
                    self.open[id as usize] = open;
                } else if !open {
                    self.long.remove(&id);
                }
            }
        } else if open {
            self.open_long(id);
        } else {
            self.long.remove(&id);
        }
        self.lay_out();
    }

    /// Open every list and record of it, or close them all.
    pub fn set_all(&mut self, open: bool) {
        if !open {
            self.long.clear();
        }
        for id in self.json.within(ROOT).skip(1) {
            self.open[id as usize] = open && self.json.kind(id).holds();
        }
        // What was picked is under what holds it.
        while let Some(parent) = self
            .pick
            .filter(|_| !open)
            .and_then(|id| self.json.parent(id))
            .filter(|&parent| parent != ROOT)
        {
            self.pick = Some(parent);
        }
        self.lay_out();
    }

    /// Whether there is one to open, and whether every one is.
    pub fn all_open(&self) -> (bool, bool) {
        let mut any = false;
        for id in self.json.within(ROOT).skip(1) {
            if self.json.kind(id).holds() && !self.is_leaf(id) {
                any = true;
                if !self.open[id as usize] {
                    return (true, false);
                }
            }
        }
        (any, any)
    }

    /// The row `id` is on.
    pub fn row_of(&self, id: Id) -> Option<usize> {
        let at = self.rows.partition_point(|row| row.id < id);
        self.rows
            .get(at)
            .is_some_and(|row| row.id == id)
            .then_some(at)
    }

    /// Pick `id`, all that holds it opened: the row it is on.
    pub fn go_to(&mut self, id: Id) -> Option<usize> {
        if id as usize >= self.json.len() {
            return None;
        }
        let mut at = id;
        let mut moved = false;
        while let Some(parent) = self.json.parent(at).filter(|&parent| parent != ROOT) {
            moved |= !std::mem::replace(&mut self.open[parent as usize], true);
            at = parent;
        }
        if moved {
            self.lay_out();
        }
        self.pick = Some(id);
        self.row_of(id)
    }

    /// How wide the column of its values' lines is, where each is a line's.
    pub fn numbers_w(&self, char_w: f32) -> f32 {
        if !self.json.is_lines() {
            return 0.0;
        }
        let last = self
            .json
            .len()
            .checked_sub(1)
            .map_or(0, |id| self.json.line(id as Id) + 1);
        last.to_string().len().max(3) as f32 * char_w + 2.0 * CELL_PAD
    }

    /// Open what is picked, or, open, go to the first in it.
    pub fn step_in(&mut self) {
        let Some(id) = self.pick else {
            self.step(1);
            return;
        };
        let depth = self.depth(id);
        if self.opens(id, depth) && !self.is_open(id) {
            self.set_open(id, true, false);
            return;
        }
        let first = self.json.children(id).next();
        if let Some(first) = first {
            self.go_to(first);
        }
    }

    /// Close what is picked, or, closed, go to what holds it.
    pub fn step_out(&mut self) {
        let Some(id) = self.pick else {
            return;
        };
        if self.is_open(id) {
            self.set_open(id, false, false);
        } else if let Some(parent) = self.json.parent(id).filter(|&parent| parent != ROOT) {
            self.pick = Some(parent);
        }
    }

    /// Bring the pick `by` rows, a long text's lines one row: the row it is
    /// on now.
    pub fn step(&mut self, by: i64) -> Option<usize> {
        let last = self.rows.len().checked_sub(1)?;
        let mut at = match self.pick.and_then(|id| self.row_of(id)) {
            Some(at) => at,
            None => {
                self.pick = Some(self.rows[0].id);
                return Some(0);
            }
        };
        let on = by.signum();
        for _ in 0..by.unsigned_abs() {
            let mut next = at;
            loop {
                let Some(step) = next.checked_add_signed(on as isize).filter(|&n| n <= last) else {
                    next = at;
                    break;
                };
                next = step;
                if self.rows[next].part == 0 {
                    break;
                }
            }
            if next == at {
                break;
            }
            at = next;
        }
        self.pick = Some(self.rows[at].id);
        Some(at)
    }

    /// What was open and picked in `old` is so in this, read of the file
    /// after it changed: values by their names, and in a list by place.
    fn carry(&mut self, old: &Tree) {
        self.open.fill(false);
        self.long.clear();
        self.room = old.room;
        self.pick = None;
        let mut pairs = vec![(ROOT, ROOT)];
        let mut long = Vec::new();
        while let Some((was, now)) = pairs.pop() {
            if old.pick == Some(was) {
                self.pick = Some(now);
            }
            if old.long.contains_key(&was) && self.json.kind(now) == Kind::Text {
                long.push(now);
            }
            let holds = self.json.kind(now);
            if !holds.holds() || old.json.kind(was) != holds {
                continue;
            }
            self.open[now as usize] = old.open[was as usize];
            if was != ROOT && !old.open[was as usize] {
                continue;
            }
            match holds {
                Kind::Record => {
                    let names: HashMap<_, _> = old
                        .json
                        .children(was)
                        .filter_map(|id| Some((old.json.key(id)?, id)))
                        .collect();
                    for id in self.json.children(now) {
                        if let Some(&was) = self.json.key(id).and_then(|key| names.get(&key)) {
                            pairs.push((was, id));
                        }
                    }
                }
                _ => pairs.extend(old.json.children(was).zip(self.json.children(now))),
            }
        }
        for id in long {
            self.open_long(id);
        }
        self.lay_out();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(path: &str, text: &str) -> Data {
        Data::of_text(Path::new(path), &Arc::new(text.to_string())).expect("data")
    }

    fn column(data: &Data, column: usize) -> Vec<&str> {
        let sheet = data.table().expect("a table");
        (0..sheet.rows())
            .map(|row| sheet.cell(row, column).text)
            .collect()
    }

    fn matcher(query: &str) -> PreviewMatcher {
        PreviewMatcher::of_search(&clew_core::search::SearchOptions {
            query: query.into(),
            ..Default::default()
        })
        .unwrap()
    }

    /// A tree's rows: each value by its path, a long text's lines by theirs.
    fn rows(data: &Data) -> Vec<String> {
        let tree = data.tree().expect("a tree");
        tree.rows
            .iter()
            .map(|row| match row.part {
                0 => format!("{} {}", row.depth, tree.json.path(row.id)),
                part => {
                    let long = tree.long(row.id).unwrap();
                    format!("> {}", &long.text[long.lines[part as usize - 1].clone()])
                }
            })
            .collect()
    }

    #[test]
    fn a_files_rows_are_numbered_by_its_lines() {
        let mut data = data("a.csv", "name,n\nAda,\"1\n\"\nBob,2\n");
        assert_eq!((data.form, data.origin), (Form::Table, Origin::Rows));
        let sheet = data.table().unwrap();
        assert_eq!((sheet.rows(), sheet.columns()), (2, 2));
        assert_eq!(sheet.name(1), "n");
        assert_eq!((sheet.number(0), sheet.number(1)), (2, 4));
        assert_eq!(sheet.place((1, 1)), "B4");
        // And found by them: the second line of Ada's is Ada's.
        assert_eq!(data.go_to_line(2), Some(0));
        assert_eq!(data.line(), Some(1));
        assert_eq!(data.go_to_line(3), Some(1));
        assert_eq!(data.go_to_line(0), Some(0));
    }

    #[test]
    fn columns_with_no_names_are_lettered() {
        let data = data("a.csv", "1,2\n3,4\n");
        let sheet = data.table().unwrap();
        assert_eq!((sheet.rows(), sheet.name(1)), (2, "B".into()));
        assert_eq!(sheet.number(0), 1);
        assert!(sheet.is_numeric(0));
    }

    #[test]
    fn rows_are_put_in_order_by_a_column_and_back() {
        let mut data = data("a.csv", "who,n\nb,10\nA,9\n,\nc,x\n");
        let pick = |data: &mut Data| data.table_mut().unwrap().pick;
        data.table_mut().unwrap().pick_at((0, 1), false);
        let before = data.generation();
        data.sort(1);
        // Numbers by what they come to, then words, and blanks last.
        assert_eq!(column(&data, 1), ["9", "10", "x", ""]);
        assert_ne!(data.generation(), before);
        // What was picked is still: the row of b.
        assert_eq!(pick(&mut data), Some(Pick::at((1, 1))));
        assert_eq!(data.table().unwrap().number(1), 2);
        data.sort(1);
        assert_eq!(column(&data, 1), ["x", "10", "9", ""]);
        data.sort(1);
        assert_eq!(column(&data, 1), ["10", "9", "", "x"]);
        assert_eq!(pick(&mut data), Some(Pick::at((0, 1))));
        data.sort(0);
        assert_eq!(column(&data, 0), ["A", "b", "c", ""]);
    }

    #[test]
    fn what_is_picked_is_copied_as_a_spreadsheet_takes_it() {
        let mut data = data("a.csv", "a,b,c\n1,\"x\ty\",3\n4,5,6\n");
        let sheet = data.table_mut().unwrap();
        assert_eq!(sheet.copied(), None);
        sheet.pick_at((0, 1), false);
        assert_eq!(sheet.copied().unwrap(), "x\ty");
        sheet.pick_at((0, 2), true);
        assert_eq!(sheet.copied().unwrap(), "\"x\ty\"\t3\n");
        // Whole, with its names.
        sheet.pick_all();
        assert_eq!(
            sheet.copied().unwrap(),
            "a\tb\tc\n1\t\"x\ty\"\t3\n4\t5\t6\n"
        );
        assert_eq!(
            sheet.sum(),
            Some(Sum {
                count: 5,
                sum: 19.0,
                sizes: false,
            })
        );
        sheet.pick_row(1, false);
        assert_eq!(sheet.copied().unwrap(), "4\t5\t6\n");
        assert_eq!(sheet.step(-5, 1, false), Some((0, 2)));
        assert_eq!(sheet.step(1, -1, true), Some((1, 1)));
        assert_eq!(sheet.pick.unwrap().area(), (0..2, 1..3));
    }

    #[test]
    fn a_column_is_as_wide_as_what_is_in_it() {
        let long = "w".repeat(90);
        let mut data = data("a.csv", &format!("id,note\n1,{long}\n"));
        let sheet = data.table_mut().unwrap();
        let chars = |sheet: &Sheet, c| ((sheet.column_w(c, 10.0) - 2.0 * CELL_PAD) / 10.0) as usize;
        assert_eq!((chars(sheet, 0), chars(sheet, 1)), (4, 36));
        sheet.fit_column(1);
        assert_eq!(chars(sheet, 1), 90);
        sheet.set_column_w(1, 5.0, 10.0);
        assert_eq!(chars(sheet, 1), 2);
        assert_eq!(sheet.edges(10.0), [0.0, 60.0, 100.0]);
    }

    #[test]
    fn a_search_finds_names_and_cells_in_order() {
        let mut data = data("a.csv", "item,other\nan item,b\nc,Items\n");
        assert_eq!(
            data.find(&matcher("item")),
            [(0, 0, 0), (1, 0, 0), (2, 1, 0)]
        );
        data.sort(0);
        data.sort(0);
        assert_eq!(
            data.find(&matcher("item")),
            [(0, 0, 0), (1, 1, 0), (2, 0, 0)]
        );
    }

    #[test]
    fn json_is_a_tree_and_its_lists_of_records_a_table_too() {
        let mut data = data(
            "a.json",
            "{\n \"a\": {\"b\": [1, 2]},\n \"c\": \"x\",\n \"d\": {}\n}\n",
        );
        assert_eq!(data.form, Form::Tree);
        assert!(!data.has(Form::Table));
        assert_eq!(
            rows(&data),
            ["0 a", "1 a.b", "2 a.b[0]", "2 a.b[1]", "0 c", "0 d"]
        );
        let tree = data.tree_mut().unwrap();
        tree.toggle(1, false);
        assert_eq!(tree.all_open(), (true, false));
        assert_eq!(rows(&data), ["0 a", "0 c", "0 d"]);
        // Gone to, what holds it is opened.
        let tree = data.tree_mut().unwrap();
        assert_eq!(tree.go_to(4), Some(3));
        assert_eq!(tree.step(1), Some(4));
        assert_eq!(tree.step(9), Some(5));
        assert_eq!(tree.step(-99), Some(0));
        tree.go_to(4);
        tree.set_all(false);
        assert_eq!(tree.pick, Some(1));
        assert_eq!(data.find(&matcher("2")), [(4, 1, 0)]);
        assert_eq!(data.find(&matcher("b")), [(2, 0, 0)]);
        assert_eq!(data.go_to_line(2), Some(1));
        assert_eq!(data.line(), Some(2));
    }

    #[test]
    fn records_alike_a_line_each_open_as_a_table() {
        let mut data = data(
            "a.jsonl",
            "{\"t\": 1, \"m\": \"on\"}\n\n{\"t\": 2, \"m\": \"off\"}\n",
        );
        assert_eq!((data.form, data.origin), (Form::Table, Origin::JsonLines));
        assert_eq!(column(&data, 1), ["on", "off"]);
        assert_eq!(data.table().unwrap().number(1), 3);
        assert_eq!(data.go_to_line(2), Some(1));
        assert_eq!(data.line(), Some(2));
        // The other view keeps its own place, and is at the same line.
        assert_eq!(data.show(Form::Tree, 0, (0.0, 50.0)), (0.0, 0.0));
        assert_eq!(rows(&data), ["0 ", "0 "]);
        assert_eq!(data.show(Form::Table, 0, (0.0, 7.0)), (0.0, 50.0));
        // Ones that share nothing are read a line at a time.
        let apart = "{\"a\": 1}\n{\"b\": 1}\n{\"c\": 1}\n";
        assert_eq!(self::data("a.jsonl", apart).form, Form::Tree);
    }

    #[test]
    fn a_text_with_no_room_for_it_opens_over_lines() {
        let mut data = data(
            "a.json",
            "{\"short\": \"hi\", \"two\": \"one\\ntwo\", \"long\": \"some words go on and on\"}",
        );
        let tree = data.tree_mut().unwrap();
        // 20 characters of 10 pixels.
        tree.set_room(TREE_MARK + TREE_PAD + 200.0, 10.0);
        assert!(!tree.opens(1, 0));
        assert!(tree.opens(2, 0) && tree.opens(3, 0));
        tree.toggle(2, false);
        tree.toggle(3, false);
        tree.go_to(2);
        // A step goes over its lines to the next value.
        assert_eq!(tree.step(1), Some(4));
        assert_eq!(
            rows(&data),
            [
                "0 short",
                "0 two",
                "> one",
                "> two",
                "0 long",
                "> some words go on ",
                "> and on",
            ]
        );
        // A wider pane breaks it elsewhere.
        assert!(data.tree_mut().unwrap().set_room(900.0, 10.0));
        assert_eq!(rows(&data).len(), 6);
    }

    #[test]
    fn a_file_written_again_keeps_what_was_open() {
        let mut was = data("a.json", "{\"a\": {\"x\": [1]}, \"b\": {\"y\": 1}}");
        let tree = was.tree_mut().unwrap();
        tree.set_open(4, false, false);
        tree.go_to(2);
        let mut now = data(
            "a.json",
            "{\"new\": {\"z\": 1}, \"a\": {\"w\": 0, \"x\": [1, 2]}, \"b\": {\"y\": 1}}",
        );
        now.carry(&was);
        assert_eq!(
            rows(&now),
            [
                "0 new", "0 a", "1 a.w", "1 a.x", "2 a.x[0]", "2 a.x[1]", "0 b"
            ]
        );
        let tree = now.tree().unwrap();
        assert_eq!(tree.json.path(tree.pick.unwrap()), "a.x");

        let mut was = data("a.csv", "n\n3\n1\n2\n");
        was.sort(0);
        was.table_mut().unwrap().pick_at((2, 0), false);
        let mut now = data("a.csv", "n\n5\n4\n");
        now.carry(&was);
        assert_eq!(column(&now, 0), ["4", "5"]);
        assert_eq!(now.table().unwrap().pick, Some(Pick::at((1, 0))));
    }

    #[test]
    fn text_is_cut_and_broken_by_columns() {
        assert_eq!(one_line("abcdef", 6), "abcdef");
        assert_eq!(one_line("abcdefg", 6), "abcde…");
        assert_eq!(one_line("a\r\nb\tc", 9), "a↵b c");
        assert_eq!(one_line("日本語", 5), "日本…");
        assert_eq!(cols("日本é"), 5);
        let lines = |text: &str, most| -> Vec<String> {
            wrapped(text, most)
                .into_iter()
                .map(|line| text[line].to_string())
                .collect()
        };
        assert_eq!(lines("one two three", 8), ["one two ", "three"]);
        assert_eq!(lines("abcdefgh", 3), ["abc", "def", "gh"]);
        assert_eq!(lines("a\n\nb", 3), ["a", "", "b"]);
        assert_eq!(lines("日本語", 4), ["日本", "語"]);
    }

    #[test]
    fn a_file_that_is_not_what_its_name_says_is_its_text() {
        let of = |path: &str, text: &str| {
            Data::of_text(Path::new(path), &Arc::new(text.to_string())).is_some()
        };
        assert!(!of("a.json", "{oops"));
        assert!(!of("a.json", "3"));
        assert!(!of("a.json", "[]"));
        assert!(!of("a.csv", "\n\n"));
        assert!(!of("a.txt", "a,b\n1,2\n"));
        assert!(of("a.CSV", "a,b\n1,2\n"));
    }

    fn sample(name: &str) -> Data {
        use clew_core::filekind::{Shown, read};
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("crates/clew-core/tests/fixtures")
            .join(name);
        let file = std::fs::File::open(&path).unwrap();
        match read(file, &path, 4 * 1024 * 1024).unwrap().1 {
            Shown::Tables(sheets) => Data::of_tables(sheets),
            _ => panic!("{name} holds no tables"),
        }
    }

    #[test]
    fn yaml_and_toml_are_trees() {
        let yaml = data("a.yaml", "# one\na:\n  b: [1, 2]\nc: text\n");
        assert_eq!((yaml.origin, yaml.form), (Origin::Yaml, Form::Tree));
        assert_eq!(yaml.forms(), [Form::Tree, Form::Source]);
        let toml = data("Cargo.toml", "[package]\nname = \"a\"\n");
        assert_eq!((toml.origin, toml.form), (Origin::Toml, Form::Tree));
        // A template is no YAML until it is filled in.
        let template = Arc::new("a: {{ b }}\n{{- if c }}\nd: 1\n".to_string());
        assert!(Data::of_text(Path::new("a.yaml"), &template).is_none());
    }

    #[test]
    fn an_env_files_secrets_are_hidden_until_asked_for() {
        let text =
            "PORT=3000\nKEY=made_up_51HxYzAbCdEfGh\n# why\nDATABASE_URL=postgres://u:p@h/db\n";
        let mut env = data(".env", text);
        assert_eq!((env.origin, env.form), (Origin::Env, Form::Table));
        let sheet = env.table_mut().unwrap();
        let said = |sheet: &Sheet, row| sheet.seen(row, 1).0.into_owned();
        assert_eq!(said(sheet, 0), "3000");
        assert_eq!(said(sheet, 1), DOTS);
        assert_eq!(sheet.keeps((0, 1)), None, "a port is no secret");
        assert_eq!(sheet.keeps((1, 0)), None, "a name is none");
        assert_eq!(sheet.all_shown(), Some(false));
        // Nothing found in what is not to be seen, and a copy is the value.
        assert!(env.find(&matcher("made_up")).is_empty());
        let sheet = env.table_mut().unwrap();
        sheet.pick_at((1, 1), false);
        assert_eq!(sheet.copied().unwrap(), "made_up_51HxYzAbCdEfGh");
        assert!(sheet.toggle_hidden((1, 1)) && !sheet.toggle_hidden((0, 1)));
        assert_eq!(said(sheet, 1), "made_up_51HxYzAbCdEfGh");
        assert_eq!(said(sheet, 2), DOTS);
        assert_eq!(env.find(&matcher("made_up")), [(2, 1, 0)]);
        // The file written again, a line before it: shown still, by name.
        let mut now = data(".env", &format!("DEBUG=1\n{text}"));
        now.carry(&env);
        assert_eq!(said(now.table().unwrap(), 2), "made_up_51HxYzAbCdEfGh");
        assert_eq!(said(now.table().unwrap(), 3), DOTS);
        let sheet = now.table_mut().unwrap();
        sheet.show_hidden(true);
        assert_eq!(sheet.all_shown(), Some(true));
        assert_eq!(said(sheet, 3), "postgres://u:p@h/db");
        // A line of it, from 0: past the comment.
        sheet.pick_at((3, 0), false);
        assert_eq!(now.line(), Some(4));
    }

    #[test]
    fn a_lock_file_is_its_packages_and_the_tree_it_is() {
        let text = "version = 4\n\n[[package]]\nname = \"a\"\nversion = \"1.0.0\"\n\n[[package]]\nname = \"b\"\nversion = \"2.0.0\"\ndependencies = [\"a\"]\n";
        let mut lock = data("Cargo.lock", text);
        assert_eq!((lock.origin, lock.form), (Origin::Lock, Form::Table));
        assert_eq!(lock.forms(), [Form::Table, Form::Tree, Form::Source]);
        assert_eq!(lock.sheets[0].cell(1, 0).text, "b");
        lock.table_mut().unwrap().pick_at((1, 0), false);
        let line = lock.line().unwrap();
        assert_eq!(line, 6, "where it begins");
        // To its tree, at the same package.
        lock.show(Form::Tree, 0, (0.0, 0.0));
        lock.go_to_line(line).unwrap();
        assert_eq!(lock.line(), Some(line));
    }

    #[test]
    fn a_logs_levels_are_marked_and_its_errors_set_apart() {
        let text = "2026-12-17 10:00:00 INFO up\n2026-12-17 10:00:01 WARN slow\n2026-12-17 10:00:02 ERROR down\n  at main\n";
        let mut log = data("a.log", text);
        assert_eq!((log.origin, log.sheets.len()), (Origin::Log, 3));
        let level = |log: &Data, row| log.table().unwrap().seen(row, 1).1;
        assert_eq!(level(&log, 1), CellKind::Warning);
        assert_eq!(level(&log, 2), CellKind::Error);
        assert!(!log.table().unwrap().is_numeric(1), "its words stand left");
        log.show(Form::Table, 1, (0.0, 0.0));
        assert_eq!(log.table().unwrap().rows(), 2, "with what it says under it");
        log.table_mut().unwrap().pick_at((0, 0), false);
        assert_eq!(log.line(), Some(2), "by the line of the file");
    }

    #[test]
    fn a_database_is_its_tables_and_what_joins_them() {
        let mut shop = sample("sqlite/shop.db");
        assert_eq!((shop.origin, shop.form), (Origin::Database, Form::Table));
        assert!(shop.has(Form::Diagram));
        shop.show(Form::Diagram, 0, (0.0, 0.0));
        let map = shop.chart().unwrap().cards().unwrap().clone();
        for (card, node) in map.nodes.iter().enumerate() {
            match shop.place_of(card, None) {
                Some(CardPlace::Cell { sheet, row: 0 }) => {
                    assert_eq!(shop.sheets[sheet].table.name, node.label)
                }
                place => assert_eq!((place, node.kind.as_str()), (None, "view")),
            }
        }
        assert!(shop.line().is_none(), "it has no lines");
    }

    #[test]
    fn a_models_step_is_its_row() {
        let net = sample("models/net.onnx");
        assert_eq!((net.origin, net.form), (Origin::Model, Form::Diagram));
        assert_eq!(net.forms(), [Form::Diagram, Form::Table]);
        let map = net.chart().unwrap().cards().unwrap().clone();
        for (card, node) in map.nodes.iter().enumerate() {
            let Some(CardPlace::Cell { sheet, row }) = net.place_of(card, None) else {
                panic!("{} has no row", node.label);
            };
            let cell = |column| net.sheets[sheet].cell(row, column).text;
            match node.kind.as_str() {
                "op" => assert_eq!(cell(0), node.label),
                _ => assert!(cell(1).contains(&node.label), "{}", node.label),
            }
        }
        let weights = sample("models/small.safetensors");
        assert_eq!(weights.form, Form::Table);
        assert!(weights.forms().is_empty(), "shown one way");
    }

    #[test]
    fn a_script_of_tables_is_their_diagram_and_one_of_one_is_a_script() {
        let two = "CREATE TABLE a (id int primary key);\nCREATE TABLE b (\n  id int,\n  a int references a(id)\n);\n";
        let mut sql = data("schema.sql", two);
        assert_eq!((sql.origin, sql.form), (Origin::Sql, Form::Diagram));
        assert!(!sql.text_first);
        let map = sql.chart().unwrap().cards().unwrap().clone();
        let b = map.nodes.iter().position(|n| n.label == "b").unwrap();
        assert_eq!(sql.place_of(b, None), Some(CardPlace::Line(1)));
        assert_eq!(sql.place_of(b, Some(1)), Some(CardPlace::Line(3)));
        // Gone to by a line of it, its card is picked.
        sql.go_to_line(3);
        assert_eq!(sql.chart().unwrap().pick, Some(b));
        assert_eq!(sql.line(), Some(1));
        assert!(data("one.sql", "CREATE TABLE a (id int);").text_first);
        let query = Arc::new("SELECT 1;".to_string());
        assert!(Data::of_text(Path::new("q.sql"), &query).is_none());
    }

    #[test]
    fn a_workflow_is_its_jobs_and_a_compose_file_its_services() {
        let ci = "on: push\njobs:\n  build:\n    runs-on: ubuntu-latest\n    steps:\n      - run: make\n  test:\n    needs: build\n    steps:\n      - run: make test\n";
        let mut ci = data(".github/workflows/ci.yml", ci);
        assert_eq!((ci.origin, ci.form), (Origin::Workflow, Form::Diagram));
        assert_eq!(ci.forms(), [Form::Diagram, Form::Tree, Form::Source]);
        let chart = ci.chart_mut().unwrap();
        assert!(chart.has_line(2) && chart.has_line(0) && !chart.has_line(5));
        ci.go_to_line(7);
        let map = ci.chart().unwrap().cards().unwrap().clone();
        let test = map.nodes.iter().position(|n| n.label == "test");
        assert_eq!(ci.chart().unwrap().pick, test);
        // Written again with a job more, it is still the one picked.
        let mut now = data(
            ".github/workflows/ci.yml",
            "on: push\njobs:\n  lint:\n    steps: []\n  test:\n    steps: []\n",
        );
        now.carry(&ci);
        let chart = now.chart().unwrap();
        let picked = &chart.cards().unwrap().nodes[chart.pick.unwrap()];
        assert_eq!(picked.label, "test");
        let compose =
            "services:\n  web:\n    image: a\n    depends_on: [db]\n  db:\n    image: postgres\n";
        let compose = data("docker-compose.yml", compose);
        assert_eq!(compose.origin, Origin::Compose);
        // One of nothing to run is its tree.
        let empty = data(".github/workflows/a.yml", "name: a\n");
        assert_eq!((empty.origin, empty.form), (Origin::Yaml, Form::Tree));
    }

    #[test]
    fn an_archive_is_a_tree_of_its_files() {
        let mut files = Table::of_columns("Files", &["Name", "Size", "Packed", "Modified"]);
        for (name, size) in [("src/a.rs", "1536"), ("readme.md", "12"), ("empty/", "")] {
            files.push(name, CellKind::Text);
            match size {
                "" => files.push("", CellKind::Null),
                size => files.push(size, CellKind::Size),
            }
            files.end_row();
        }
        let mut zip = Data::of_tables(Sheets::of(Holds::Archive, vec![files]));
        assert_eq!((zip.origin, zip.form), (Origin::Archive, Form::Tree));
        let tree = zip.tree().unwrap();
        let said: Vec<String> = (1..5).map(|id| tree.json.path(id)).collect();
        assert_eq!(said, ["empty", "src", "src/a.rs", "readme.md"]);
        assert_eq!(tree.json.written(3), "2 KB");
        zip.show(Form::Table, 0, (0.0, 0.0));
        let sheet = zip.table_mut().unwrap();
        assert_eq!(sheet.seen(0, 1).0, "2 KB");
        assert!(sheet.is_numeric(1));
        sheet.pick_column(1);
        let sum = sheet.sum().unwrap();
        assert_eq!((sum.sum, sum.sizes), (1548.0, true));
        // By how large they are, not by what is read there.
        zip.sort(1);
        assert_eq!(column(&zip, 0)[..2], ["readme.md", "src/a.rs"]);
    }

    #[test]
    fn mermaid_is_drawn_and_what_cannot_be_is_its_text() {
        let mut was = data("a.mmd", "graph TD; A-->B\n");
        assert_eq!((was.origin, was.form), (Origin::Mermaid, Form::Diagram));
        assert!(!was.is_undrawn() && was.has(Form::Diagram));
        // Written again: what was drawn stays until this is.
        let mut now = data("a.mmd", "graph TD; A-->C\n");
        now.carry(&was);
        let Drawing::Mermaid { before, .. } = now.chart().unwrap().drawing else {
            panic!("a drawing");
        };
        assert!(before.is_some());
        if let Some(Drawing::Mermaid { failed, .. }) = was.chart.as_mut().map(|c| &mut c.drawing) {
            *failed = true;
        }
        assert!(was.is_undrawn() && !was.has(Form::Diagram));
        let mut mended = data("a.mmd", "graph TD; A-->D\n");
        mended.carry(&was);
        assert!(!mended.is_undrawn());
    }

    /// A file nested as deep as one can be is read, opened, gone through and
    /// copied like another: no row of it is longer for how deep it is.
    #[test]
    fn data_nested_a_hundred_thousand_deep_is_gone_through() {
        let deep = "[".repeat(100_000) + "\"word\"" + &"]".repeat(100_000);
        let mut data = Data::of_text(Path::new("deep.json"), &Arc::new(deep)).unwrap();
        data.fit(8.0);
        let tree = data.tree_mut().unwrap();
        tree.set_room(900.0, 8.0);
        tree.set_all(true);
        assert_eq!(tree.rows.len(), 100_000);
        tree.go_to(100_000);
        assert_eq!(tree.pick, Some(100_000));
        assert!(tree.json.preview_inside(ROOT, 80).len() < 1_000);
        assert!(tree.json.path(100_000).len() < 400_000);
        assert!(tree.json.copied(ROOT).len() < 20_000_000);
        assert_eq!(data.find(&matcher("word")).len(), 1);
    }

    /// Every data file under `CLEW_TEST_DATA_SWEEP`, read as the app reads
    /// it: none panics, JSON another reader takes is a tree here and the
    /// other way round, a table's rows are all there, and everything can be
    /// opened, sorted, copied and found in.
    #[test]
    #[ignore = "by hand: reads the folders CLEW_TEST_DATA_SWEEP names"]
    fn by_hand_sweep_real_data_files() {
        use clew_core::filekind::{Shown, read};
        let Some(roots) = std::env::var_os("CLEW_TEST_DATA_SWEEP") else {
            return;
        };
        let kinds = [
            "csv",
            "tsv",
            "json",
            "jsonl",
            "ndjson",
            "geojson",
            "jsonc",
            "xlsx",
            "xlsm",
            "parquet",
            "yaml",
            "yml",
            "toml",
            "sql",
            "log",
            "lock",
            "zip",
            "jar",
            "whl",
            "tar",
            "tgz",
            "gz",
            "bz2",
            "xz",
            "zst",
            "db",
            "sqlite",
            "sqlite3",
            "onnx",
            "safetensors",
            "gguf",
            "pt",
            "pth",
            "npy",
            "npz",
            "pkl",
            "mmd",
        ];
        let mut counts = std::collections::BTreeMap::<String, [usize; 4]>::new();
        let matcher = PreviewMatcher::of_search(&clew_core::search::SearchOptions {
            query: "a".into(),
            ..Default::default()
        })
        .unwrap();
        let mut folders: Vec<std::path::PathBuf> = std::env::split_paths(&roots).collect();
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
                let path = entry.path();
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if kind.is_dir() {
                    folders.push(path);
                    continue;
                }
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
                let named = envfile::is_env(&path) || lockfiles::is_lock(&path);
                if !kind.is_file() || !(named || kinds.contains(&ext)) {
                    continue;
                }
                let of = counts.entry(ext.to_string()).or_default();
                let started = std::time::Instant::now();
                let Ok(file) = std::fs::File::open(&path) else {
                    continue;
                };
                let Ok((_, shown)) = read(file, &path, 4 * 1024 * 1024) else {
                    continue;
                };
                let (data, text) = match shown {
                    Shown::Text(text) => {
                        let text = Arc::new(text);
                        (Data::of_text(&path, &text), Some(text))
                    }
                    Shown::Tables(tables) => (Some(Data::of_tables(tables)), None),
                    Shown::Json { text, whole } => {
                        (Data::of_json(&path, Arc::new(text), whole), None)
                    }
                    _ => (None, None),
                };
                if let Some(text) = text.filter(|_| ext == "json") {
                    let theirs = serde_json::from_str::<serde_json::Value>(&text);
                    // A file of nothing in it is its text.
                    let empty = theirs.as_ref().is_ok_and(|value| {
                        value.as_object().is_some_and(|it| it.is_empty())
                            || value.as_array().is_some_and(Vec::is_empty)
                    });
                    if theirs.is_ok() != data.is_some() && !empty {
                        of[3] += 1;
                        eprintln!(
                            "{}: theirs {:?}, ours {}",
                            path.display(),
                            theirs.err(),
                            data.is_some()
                        );
                    }
                }
                let Some(mut data) = data else {
                    of[1] += 1;
                    println!("TEXT\t{}", path.display());
                    continue;
                };
                let took = started.elapsed();
                if took.as_millis() > 1_500 {
                    println!("SLOW\t{took:?}\t{}", path.display());
                }
                println!(
                    "READ\t{:?}\t{}\t{}",
                    data.origin,
                    data.sheets.len(),
                    path.display()
                );
                if let Some(map) = data.chart.as_ref().and_then(Chart::cards).cloned() {
                    assert!(map.is_well_formed(), "{}", path.display());
                    let _ = crate::ui::card_beside(&map, None, (1.0, 0.0));
                    for card in 0..map.nodes.len().min(50) {
                        let _ = data.place_of(card, Some(0));
                    }
                }
                of[0] += 1;
                data.fit(8.0);
                let _ = data.find(&matcher);
                if let Some(tree) = &mut data.tree {
                    tree.set_room(900.0, 8.0);
                    tree.set_all(true);
                    tree.set_all(false);
                    for id in 1..tree.json.len().min(200) as Id {
                        tree.go_to(id);
                        let _ = tree.json.preview_inside(id, 80);
                        let _ = (tree.json.copied(id), tree.json.path(id));
                    }
                }
                for at in 0..data.sheets.len() {
                    data.show(Form::Table, at, (0.0, 0.0));
                    of[2] += data.sheets[at].rows();
                    for column in 0..data.sheets[at].columns().min(5) {
                        data.sort(column);
                    }
                    data.sheets[at].pick_all();
                    let _ = (data.sheets[at].copied(), data.sheets[at].sum());
                }
            }
        }
        for (ext, [read, text, rows, apart]) in counts {
            eprintln!("{ext}: {read} as data, {text} as text, {rows} rows, {apart} read apart");
        }
    }
}
