//! What a Clew plugin is written against.
//!
//! A plugin implements [`Plugin`] for a type of its own and hands it to
//! [`export!`]; every method has a default, so it writes only what it adds.
//! What it may ask of Clew is in [`host`], [`settings`], [`project`],
//! [`git`] and [`net`]: calling one of the last three's functions is what
//! makes the plugin need that permission, which the user is asked for when
//! it is installed.
//!
//! ```ignore
//! use clew_plugin_sdk::{project, Invocation, Item, Outcome, Plugin, View};
//!
//! struct Todos;
//!
//! impl Plugin for Todos {
//!     fn run(command: &str, _context: Invocation) -> Result<Outcome, String> {
//!         match command {
//!             "list" => {
//!                 let mut items = Vec::new();
//!                 for path in project::files() {
//!                     let Ok(text) = project::read(&path) else { continue };
//!                     for (n, line) in text.lines().enumerate() {
//!                         if line.contains("TODO") {
//!                             items.push(Item::new(line.trim()).at(&path, n as u32 + 1));
//!                         }
//!                     }
//!                 }
//!                 Ok(Outcome::Show(View::new("TODOs").items(items)))
//!             }
//!             _ => Err(format!("no command {command}")),
//!         }
//!     }
//! }
//!
//! clew_plugin_sdk::export!(Todos);
//! ```

#![no_std]
#![warn(missing_docs)]

extern crate alloc;

#[doc(hidden)]
#[allow(missing_docs, clippy::all, clippy::pedantic, unsafe_op_in_unsafe_fn)]
#[rustfmt::skip]
pub mod bindings;
#[doc(hidden)]
pub mod rt;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub use bindings::clew::plugin::types::{
    Action, Bar, BlameLine, Block, Cell, Chart, Code, Commit, Diagram, DiagramCard, DiagramGroup,
    DiagramLine, Fact, Graph, GraphEdge, GraphNode, Hit, Invocation, Item, Level, Location, Look,
    Notice, Outcome, Query, Row, Stat, Symbol, Table, TreeRow, View,
};

/// What every plugin may use: its log, the status bar's progress, and a
/// small store of its own kept between runs. None of it needs a permission.
pub mod host {
    pub use crate::bindings::clew::plugin::host::{load, log, progress, save};

    use crate::Level;

    /// Write `message` to the plugin's log as information.
    pub fn info(message: &str) {
        log(Level::Info, message);
    }

    /// Write `message` to the plugin's log as a warning.
    pub fn warn(message: &str) {
        log(Level::Warning, message);
    }

    /// Write `message` to the plugin's log as an error.
    pub fn error(message: &str) {
        log(Level::Error, message);
    }
}

/// What the user set the plugin's own settings to: the `[[setting]]`s of
/// its `plugin.toml`, each by its id, or its default until they change it.
/// None of it needs a permission. Ask each time: the plugin is told of no
/// change.
pub mod settings {
    use alloc::format;
    use alloc::string::String;

    use crate::bindings::clew::plugin::host::setting;
    use crate::bindings::clew::plugin::types::SettingValue;

    /// Whether the `switch` setting `id` is on.
    pub fn on(id: &str) -> bool {
        match setting(id) {
            Some(SettingValue::Switch(on)) => on,
            _ => none(id, "switch"),
        }
    }

    /// What the `number` setting `id` is.
    pub fn number(id: &str) -> i64 {
        match setting(id) {
            Some(SettingValue::Number(n)) => n,
            _ => none(id, "number"),
        }
    }

    /// What the `text` setting `id` says, or the id of the choice chosen of
    /// the `choice` setting `id`.
    pub fn text(id: &str) -> String {
        match setting(id) {
            Some(SettingValue::Text(words)) => words,
            _ => none(id, "text or choice"),
        }
    }

    /// No such setting: said in the plugin's log, and answered as one not
    /// set to anything.
    fn none<T: Default>(id: &str, kind: &str) -> T {
        crate::host::warn(&format!("plugin.toml lists no {kind} [[setting]] \"{id}\""));
        T::default()
    }
}

/// The open project's files, outline and search. Using any of these asks
/// for the permission to read the project's files.
pub mod project {
    pub use crate::bindings::clew::plugin::project::{
        files, info, outline, read, search, ProjectInfo,
    };
}

/// The project's git history. Using any of these asks for the permission to
/// read the project's history.
pub mod git {
    pub use crate::bindings::clew::plugin::git::{blame, log};
}

/// The services on the internet the plugin connects to, each a
/// `[[connection]]` of its `plugin.toml`. Using any of these asks for the
/// permission to connect to them. Clew sends the requests, with the token
/// the user gave it: the plugin never has the token.
pub mod net {
    use alloc::vec;
    use alloc::vec::Vec;

    pub use crate::bindings::clew::plugin::net::{
        address, connect, connected, Failure, Request, Response,
    };

    /// Send `request` and wait for its answer.
    pub fn send(request: Request) -> Result<Response, Failure> {
        let unanswered = || Err(Failure::Unreachable("it was not answered".into()));
        send_all(vec![request]).pop().unwrap_or_else(unanswered)
    }

    /// Send `requests`, six at a time, and wait for every answer: each is
    /// in its request's place.
    pub fn send_all(requests: Vec<Request>) -> Vec<Result<Response, Failure>> {
        crate::bindings::clew::plugin::net::send(&requests)
    }
}

impl net::Request {
    /// A GET of `path`, one the `[[connection]]` `connection` lists under
    /// `get`.
    pub fn get(connection: impl Into<String>, path: impl Into<String>) -> Self {
        Self {
            connection: connection.into(),
            path: path.into(),
            query: Vec::new(),
            body: None,
        }
    }

    /// A POST of `json` to `path`, one the `[[connection]]` `connection`
    /// lists under `post`.
    pub fn post(
        connection: impl Into<String>,
        path: impl Into<String>,
        json: impl Into<String>,
    ) -> Self {
        let mut request = Self::get(connection, path);
        request.body = Some(json.into());
        request
    }

    /// With `name=value` after its `?`. Neither is escaped yet.
    #[must_use]
    pub fn query(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.query.push((name.into(), value.into()));
        self
    }
}

impl net::Response {
    /// Whether the service did what it was asked: a status of 200 to 299.
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// A plugin: what it does when Clew runs one of its commands, builds one
/// of its graphs or builds one of its sidebar views. The ids are the ones
/// its `plugin.toml` lists, and for a command also the ones its rows'
/// [`Action`]s name.
pub trait Plugin {
    /// Run the command `command`. `context` says where it was run from.
    fn run(command: &str, context: Invocation) -> Result<Outcome, String> {
        let _ = context;
        Err(format!("this plugin has no command \"{command}\""))
    }

    /// Build the graph `graph`.
    fn graph(graph: &str) -> Result<Graph, String> {
        Err(format!("this plugin has no graph \"{graph}\""))
    }

    /// Build the sidebar view `view`: what the sidebar shows under the
    /// view's icon. `context` says the file shown, and nothing else: a
    /// view is built again when another file is shown, not as the caret
    /// moves. An error is the view's own words for having nothing to show
    /// ("No tables in this project").
    fn view(view: &str, context: Invocation) -> Result<View, String> {
        let _ = context;
        Err(format!("this plugin has no view \"{view}\""))
    }
}

/// Export `$plugin`, a type implementing [`Plugin`], as the plugin. Once,
/// at the top of `src/lib.rs`.
#[macro_export]
macro_rules! export {
    ($plugin:ty) => {
        #[doc(hidden)]
        pub struct __ClewPluginExport;

        impl $crate::bindings::exports::clew::plugin::commands::Guest for __ClewPluginExport {
            fn run(
                command: ::std::string::String,
                context: $crate::Invocation,
            ) -> ::core::result::Result<$crate::Outcome, ::std::string::String> {
                <$plugin as $crate::Plugin>::run(&command, context)
            }
        }

        impl $crate::bindings::exports::clew::plugin::graphs::Guest for __ClewPluginExport {
            fn build(
                graph: ::std::string::String,
            ) -> ::core::result::Result<$crate::Graph, ::std::string::String> {
                <$plugin as $crate::Plugin>::graph(&graph)
            }
        }
        impl $crate::bindings::exports::clew::plugin::views::Guest for __ClewPluginExport {
            fn build(
                view: ::std::string::String,
                context: $crate::Invocation,
            ) -> ::core::result::Result<$crate::View, ::std::string::String> {
                <$plugin as $crate::Plugin>::view(&view, context)
            }
        }

        $crate::bindings::export!(__ClewPluginExport with_types_in $crate::bindings);
    };
}

impl Location {
    /// The line `line` (from 1) of the file `path`; 0 for the file itself.
    pub fn new(path: impl Into<String>, line: u32) -> Self {
        Location {
            path: path.into(),
            line,
        }
    }
}

impl Action {
    /// Run the plugin's command `command` when the row is pressed: an id
    /// as `plugin.toml` writes one (`a`-`z`, `0`-`9` and `-`, starting
    /// with a letter, 40 at most), listed there or not.
    pub fn new(command: impl Into<String>) -> Self {
        Action {
            command: command.into(),
            input: None,
        }
    }

    /// What the command is given as its `input`: which row this was, in
    /// 4096 bytes at most (an id or a path, not the row's data).
    pub fn input(mut self, input: impl Into<String>) -> Self {
        self.input = Some(input.into());
        self
    }
}

impl Item {
    /// A row titled `title`.
    pub fn new(title: impl Into<String>) -> Self {
        Item {
            title: title.into(),
            icon: None,
            detail: None,
            at: None,
            tag: None,
            tag_icon: None,
            level: None,
            action: None,
        }
    }

    /// What a press does in place of opening a place: `action`, a command
    /// of the plugin run again. What it answers is shown where the row was.
    pub fn action(mut self, action: Action) -> Self {
        self.action = Some(action);
        self
    }

    /// The icon of what the row is, before its words: "table", one of those
    /// `plugin.toml` may name.
    pub fn icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// A second, quieter line.
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// The place it opens: line `line` (from 1) of `path`.
    pub fn at(mut self, path: impl Into<String>, line: u32) -> Self {
        self.at = Some(Location::new(path, line));
        self
    }

    /// A short label at the row's end.
    pub fn tag(mut self, tag: impl Into<String>) -> Self {
        self.tag = Some(tag.into());
        self
    }

    /// Draw its label as `icon` ("globe", one of those `plugin.toml` may
    /// name), and say the label under the pointer.
    pub fn tag_icon(mut self, icon: impl Into<String>) -> Self {
        self.tag_icon = Some(icon.into());
        self
    }

    /// How much it matters: the colour of its label's icon, else of its own.
    pub fn level(mut self, level: Level) -> Self {
        self.level = Some(level);
        self
    }
}

impl Stat {
    /// `value`, and the `label` of what it counts or is the state of.
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Stat {
            value: value.into(),
            label: label.into(),
            icon: None,
            level: None,
            action: None,
        }
    }

    /// The icon of what it is of: "table".
    pub fn icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// The colour of its icon, where it matters.
    pub fn level(mut self, level: Level) -> Self {
        self.level = Some(level);
        self
    }

    /// What a press does: `action`, a command of the plugin run again.
    pub fn action(mut self, action: Action) -> Self {
        self.action = Some(action);
        self
    }
}

impl TreeRow {
    /// A row `depth` levels down (0 is the top), titled `title`.
    pub fn new(depth: u32, title: impl Into<String>) -> Self {
        TreeRow {
            depth,
            title: title.into(),
            icon: None,
            detail: None,
            at: None,
            tag: None,
            tag_icon: None,
            action: None,
        }
    }

    /// What a press does in place of opening a place: `action`, a command
    /// of the plugin run again.
    pub fn action(mut self, action: Action) -> Self {
        self.action = Some(action);
        self
    }

    /// The icon of what the row is, before its words: "table", one of those
    /// `plugin.toml` may name.
    pub fn icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// A second, quieter line.
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// The place it opens: line `line` (from 1) of `path`.
    pub fn at(mut self, path: impl Into<String>, line: u32) -> Self {
        self.at = Some(Location::new(path, line));
        self
    }

    /// A short label at the row's end.
    pub fn tag(mut self, tag: impl Into<String>) -> Self {
        self.tag = Some(tag.into());
        self
    }

    /// Draw its label as `icon` ("globe", one of those `plugin.toml` may
    /// name), and say the label under the pointer.
    pub fn tag_icon(mut self, icon: impl Into<String>) -> Self {
        self.tag_icon = Some(icon.into());
        self
    }
}

impl Cell {
    /// A cell that says `text`.
    pub fn new(text: impl Into<String>) -> Self {
        Cell {
            text: text.into(),
            look: Look::Plain,
            icon: None,
            level: None,
        }
    }

    /// Draw it quieter: what is there to be skipped, as "None" or a date.
    pub fn quiet(mut self) -> Self {
        self.look = Look::Quiet;
        self
    }

    /// Draw it as a grey chip, as a row's tag is: a kind, a state.
    pub fn tag(mut self) -> Self {
        self.look = Look::Tag;
        self
    }

    /// Draw `icon` ("globe", one of those `plugin.toml` may name) before
    /// its words.
    pub fn icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// Draw `icon` in place of its words, which are then said under the
    /// pointer: for the few things a column says over and over.
    pub fn icon_only(mut self, icon: impl Into<String>) -> Self {
        self.icon = Some(icon.into());
        self.look = Look::Icon;
        self
    }

    /// Colour it by how much it matters: for the few that do.
    pub fn level(mut self, level: Level) -> Self {
        self.level = Some(level);
        self
    }
}

impl<T: Into<String>> From<T> for Cell {
    fn from(text: T) -> Cell {
        Cell::new(text)
    }
}

impl Chart {
    /// How one number went, as bars: `title` says which ("Database"),
    /// `total` what it comes to ("12,480 requests").
    pub fn new(title: impl Into<String>, total: impl Into<String>) -> Self {
        Chart {
            title: title.into(),
            total: total.into(),
            bars: Vec::new(),
            level: None,
        }
    }

    /// Add a bar of height `value`, which stands for `label` ("14:00").
    pub fn bar(mut self, label: impl Into<String>, value: f64) -> Self {
        self.bars.push(Bar {
            label: label.into(),
            value,
        });
        self
    }

    /// Colour its bars by how much they matter.
    pub fn level(mut self, level: Level) -> Self {
        self.level = Some(level);
        self
    }
}

impl Default for Diagram {
    fn default() -> Self {
        Self::new()
    }
}

impl Diagram {
    /// What uses what: cards in columns, and the lines between them.
    pub fn new() -> Self {
        Diagram {
            groups: Vec::new(),
            cards: Vec::new(),
            lines: Vec::new(),
            about: None,
        }
    }

    /// Add a group, `title` over its cards, in the column `column` from 0
    /// at the left; returns its place, for [`DiagramCard::new`].
    pub fn group(&mut self, title: impl Into<String>, icon: &str, column: u32) -> u32 {
        self.groups.push(DiagramGroup {
            title: title.into(),
            icon: Some(icon.into()),
            column,
        });
        self.groups.len() as u32 - 1
    }

    /// Add `card`; returns its place, for [`Diagram::line`].
    pub fn card(&mut self, card: DiagramCard) -> u32 {
        self.cards.push(card);
        self.cards.len() as u32 - 1
    }

    /// Pick the card `card` to begin with: the one the page is about.
    pub fn about(&mut self, card: u32) {
        self.about = Some(card);
    }

    /// Say that the card `from` uses the card `to`: what it does with it in
    /// `label`, which may be empty.
    pub fn line(&mut self, from: u32, to: u32, label: impl Into<String>) {
        self.lines.push(DiagramLine {
            from,
            to,
            label: label.into(),
        });
    }
}

impl DiagramCard {
    /// A card that says `title`, of the group `group`.
    pub fn new(group: u32, title: impl Into<String>) -> Self {
        DiagramCard {
            title: title.into(),
            group,
            at: None,
            tag: None,
            tag_icon: None,
            level: None,
            action: None,
        }
    }

    /// Where a click on it picked goes.
    #[must_use]
    pub fn at(mut self, path: impl Into<String>, line: u32) -> Self {
        self.at = Some(Location::new(path, line));
        self
    }

    /// What a click on it picked does, in place of opening a place.
    #[must_use]
    pub fn action(mut self, action: Action) -> Self {
        self.action = Some(action);
        self
    }

    /// The icon at its end, one of those `plugin.toml` may name, and what
    /// it is for, said under the pointer.
    #[must_use]
    pub fn tag(mut self, words: impl Into<String>, icon: impl Into<String>) -> Self {
        self.tag = Some(words.into());
        self.tag_icon = Some(icon.into());
        self
    }

    /// Colour it by how much it matters.
    #[must_use]
    pub fn level(mut self, level: Level) -> Self {
        self.level = Some(level);
        self
    }
}

impl Row {
    /// A table row of `cells`, one per column: words, or a [`Cell`] where
    /// one is to be drawn another way.
    pub fn new<S: Into<Cell>>(cells: impl IntoIterator<Item = S>) -> Self {
        Row {
            cells: cells.into_iter().map(Into::into).collect(),
            at: None,
            action: None,
        }
    }

    /// What a press does in place of opening a place: `action`, a command
    /// of the plugin run again.
    pub fn action(mut self, action: Action) -> Self {
        self.action = Some(action);
        self
    }

    /// The place it opens: line `line` (from 1) of `path`.
    pub fn at(mut self, path: impl Into<String>, line: u32) -> Self {
        self.at = Some(Location::new(path, line));
        self
    }
}

impl Table {
    /// A table with these column headings and no rows yet.
    pub fn new<S: Into<String>>(columns: impl IntoIterator<Item = S>) -> Self {
        Table {
            columns: columns.into_iter().map(Into::into).collect(),
            rows: Vec::new(),
        }
    }

    /// Add `row`.
    pub fn row(mut self, row: Row) -> Self {
        self.rows.push(row);
        self
    }
}

impl View {
    /// An empty page titled `title`.
    pub fn new(title: impl Into<String>) -> Self {
        View {
            title: title.into(),
            blocks: Vec::new(),
        }
    }

    /// Add `block`.
    pub fn block(mut self, block: Block) -> Self {
        self.blocks.push(block);
        self
    }

    /// Add a heading.
    pub fn heading(self, text: impl Into<String>) -> Self {
        self.block(Block::Heading(text.into()))
    }

    /// Add a paragraph of Markdown.
    pub fn text(self, markdown: impl Into<String>) -> Self {
        self.block(Block::Text(markdown.into()))
    }

    /// Add a notice: a line set apart by how much it matters.
    pub fn notice(self, level: Level, text: impl Into<String>) -> Self {
        self.block(Block::Notice(Notice {
            level,
            text: text.into(),
        }))
    }

    /// Add a list of rows.
    pub fn items(self, items: Vec<Item>) -> Self {
        self.block(Block::Items(items))
    }

    /// Add a tree.
    pub fn tree(self, rows: Vec<TreeRow>) -> Self {
        self.block(Block::Tree(rows))
    }

    /// Add a table.
    pub fn table(self, table: Table) -> Self {
        self.block(Block::Table(table))
    }

    /// Add the few numbers that sum the page up, side by side.
    pub fn stats(self, stats: impl IntoIterator<Item = Stat>) -> Self {
        self.block(Block::Stats(stats.into_iter().collect()))
    }

    /// Add a diagram.
    pub fn diagram(self, diagram: Diagram) -> Self {
        self.block(Block::Diagram(diagram))
    }

    /// Add a chart.
    pub fn chart(self, chart: Chart) -> Self {
        self.block(Block::Chart(chart))
    }

    /// Add names and their values, as "Files: 120".
    pub fn facts<N: Into<String>, V: Into<String>>(
        self,
        facts: impl IntoIterator<Item = (N, V)>,
    ) -> Self {
        self.block(Block::Facts(
            facts
                .into_iter()
                .map(|(name, value)| Fact {
                    name: name.into(),
                    value: value.into(),
                })
                .collect(),
        ))
    }

    /// Add code, coloured as `language` (`rust`, `python`, …) if given.
    pub fn code(self, language: Option<&str>, text: impl Into<String>) -> Self {
        self.block(Block::Code(Code {
            language: language.map(ToString::to_string),
            text: text.into(),
            at: None,
        }))
    }
}

impl Query {
    /// Lines that contain `text`, as written, in any case.
    pub fn text(text: impl Into<String>) -> Self {
        Query {
            query: text.into(),
            regex: false,
            case_sensitive: false,
            whole_word: false,
            include: Vec::new(),
            exclude: Vec::new(),
        }
    }

    /// Lines that match the regular expression `pattern`.
    pub fn regex(pattern: impl Into<String>) -> Self {
        Query {
            regex: true,
            ..Query::text(pattern)
        }
    }

    /// Match the case as given.
    pub fn case_sensitive(mut self) -> Self {
        self.case_sensitive = true;
        self
    }

    /// Match whole words only.
    pub fn whole_word(mut self) -> Self {
        self.whole_word = true;
        self
    }

    /// Search only files matching `glob` (`src/**/*.rs`); may be given more
    /// than once.
    pub fn include(mut self, glob: impl Into<String>) -> Self {
        self.include.push(glob.into());
        self
    }

    /// Leave out files matching `glob`.
    pub fn exclude(mut self, glob: impl Into<String>) -> Self {
        self.exclude.push(glob.into());
        self
    }
}

impl Graph {
    /// A graph with nothing on it yet.
    pub fn new() -> Self {
        Graph {
            nodes: Vec::new(),
            edges: Vec::new(),
        }
    }

    /// Add a node and return its number, for [`Graph::edge`].
    pub fn node(&mut self, kind: impl Into<String>, label: impl Into<String>) -> u32 {
        self.nodes.push(GraphNode {
            label: label.into(),
            kind: kind.into(),
            at: None,
            detail: String::new(),
        });
        self.nodes.len() as u32 - 1
    }

    /// Add a node defined at line `line` of `path`, and return its number.
    pub fn node_at(
        &mut self,
        kind: impl Into<String>,
        label: impl Into<String>,
        path: impl Into<String>,
        line: u32,
    ) -> u32 {
        let n = self.node(kind, label);
        self.nodes[n as usize].at = Some(Location::new(path, line));
        n
    }

    /// Add an arrow from node `from` to node `to`, saying what it is.
    pub fn edge(&mut self, from: u32, to: u32, label: impl Into<String>) {
        self.edges.push(GraphEdge {
            from,
            to,
            label: label.into(),
        });
    }
}

impl Default for Graph {
    fn default() -> Self {
        Graph::new()
    }
}
