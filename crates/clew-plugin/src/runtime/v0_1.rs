//! `clew:plugin@0.1.0`, as plugins built for it (Clew 0.6 to 0.8) import
//! and export it (`wit-0.1/plugin.wit`, kept as it was). What such a plugin
//! asks of Clew is answered as today's is — the same functions, by the same
//! permissions — and what it answers is read as today's, with what 0.1 did
//! not have (a row's action) left out.

use wasmtime::component::{HasSelf, Linker};

use super::State;
use super::bindings::clew::plugin as now;

#[allow(missing_docs, clippy::all)]
pub(super) mod bindings {
    wasmtime::component::bindgen!({
        path: "wit-0.1",
        world: "plugin",
        additional_derives: [PartialEq],
    });
}

use bindings::clew::plugin as old;

/// Add to `linker` what a plugin built for 0.1 imports: the types, the
/// host, and the interfaces `granted` covers, as [`super::link`] adds
/// today's.
pub(super) fn link(linker: &mut Linker<State>, granted: u8) -> wasmtime::Result<()> {
    old::types::add_to_linker::<State, HasSelf<State>>(linker, |s| s)?;
    old::host::add_to_linker::<State, HasSelf<State>>(linker, |s| s)?;
    if granted & clew_rules::plugin::READ != 0 {
        old::project::add_to_linker::<State, HasSelf<State>>(linker, |s| s)?;
    }
    if granted & clew_rules::plugin::GIT != 0 {
        old::git::add_to_linker::<State, HasSelf<State>>(linker, |s| s)?;
    }
    Ok(())
}

/// Each of `all` as the other version's.
fn each<A, B: From<A>>(all: Vec<A>) -> Vec<B> {
    all.into_iter().map(B::from).collect()
}

impl old::types::Host for State {}

impl old::host::Host for State {
    fn log(&mut self, level: old::types::Level, message: String) {
        now::host::Host::log(self, level.into(), message);
    }

    fn progress(&mut self, done: u32, total: u32) {
        now::host::Host::progress(self, done, total);
    }

    fn load(&mut self, key: String) -> Option<Vec<u8>> {
        now::host::Host::load(self, key)
    }

    fn save(&mut self, key: String, value: Vec<u8>) -> Result<(), String> {
        now::host::Host::save(self, key, value)
    }
}

impl old::project::Host for State {
    fn info(&mut self) -> old::project::ProjectInfo {
        now::project::Host::info(self).into()
    }

    fn files(&mut self) -> Vec<String> {
        now::project::Host::files(self)
    }

    fn read(&mut self, path: String) -> Result<String, String> {
        now::project::Host::read(self, path)
    }

    fn outline(&mut self, path: String) -> Result<Vec<old::types::Symbol>, String> {
        now::project::Host::outline(self, path).map(each)
    }

    fn search(&mut self, query: old::types::Query) -> Result<Vec<old::types::Hit>, String> {
        now::project::Host::search(self, query.into()).map(each)
    }
}

impl old::git::Host for State {
    fn log(&mut self, path: Option<String>, limit: u32) -> Result<Vec<old::types::Commit>, String> {
        now::git::Host::log(self, path, limit).map(each)
    }

    fn blame(&mut self, path: String) -> Result<Vec<old::types::BlameLine>, String> {
        now::git::Host::blame(self, path).map(each)
    }
}

// -- what a 0.1 plugin is told, as 0.1 words it --------------------------------

impl From<now::types::Invocation> for old::types::Invocation {
    fn from(i: now::types::Invocation) -> Self {
        old::types::Invocation {
            file: i.file,
            line: i.line,
            selection: i.selection,
            input: i.input,
        }
    }
}

impl From<now::project::ProjectInfo> for old::project::ProjectInfo {
    fn from(i: now::project::ProjectInfo) -> Self {
        old::project::ProjectInfo {
            name: i.name,
            files: i.files,
            partial: i.partial,
            remote: i.remote,
        }
    }
}

impl From<now::types::Symbol> for old::types::Symbol {
    fn from(s: now::types::Symbol) -> Self {
        old::types::Symbol {
            name: s.name,
            kind: s.kind,
            line: s.line,
            end_line: s.end_line,
        }
    }
}

impl From<now::types::Hit> for old::types::Hit {
    fn from(h: now::types::Hit) -> Self {
        old::types::Hit {
            path: h.path,
            line: h.line,
            text: h.text,
        }
    }
}

impl From<now::types::Commit> for old::types::Commit {
    fn from(c: now::types::Commit) -> Self {
        old::types::Commit {
            id: c.id,
            author: c.author,
            time: c.time,
            subject: c.subject,
        }
    }
}

impl From<now::types::BlameLine> for old::types::BlameLine {
    fn from(b: now::types::BlameLine) -> Self {
        old::types::BlameLine {
            line: b.line,
            author: b.author,
            time: b.time,
            commit: b.commit,
        }
    }
}

// -- what a 0.1 plugin says, as today's ----------------------------------------

impl From<old::types::Level> for now::types::Level {
    fn from(level: old::types::Level) -> Self {
        match level {
            old::types::Level::Info => now::types::Level::Info,
            old::types::Level::Warning => now::types::Level::Warning,
            old::types::Level::Error => now::types::Level::Error,
        }
    }
}

impl From<old::types::Query> for now::types::Query {
    fn from(q: old::types::Query) -> Self {
        now::types::Query {
            query: q.query,
            regex: q.regex,
            case_sensitive: q.case_sensitive,
            whole_word: q.whole_word,
            include: q.include,
            exclude: q.exclude,
        }
    }
}

impl From<old::types::Location> for now::types::Location {
    fn from(at: old::types::Location) -> Self {
        now::types::Location {
            path: at.path,
            line: at.line,
        }
    }
}

impl From<old::types::Item> for now::types::Item {
    fn from(i: old::types::Item) -> Self {
        now::types::Item {
            title: i.title,
            detail: i.detail,
            at: i.at.map(Into::into),
            tag: i.tag,
            level: i.level.map(Into::into),
            action: None,
        }
    }
}

impl From<old::types::TreeRow> for now::types::TreeRow {
    fn from(r: old::types::TreeRow) -> Self {
        now::types::TreeRow {
            depth: r.depth,
            title: r.title,
            detail: r.detail,
            at: r.at.map(Into::into),
            tag: r.tag,
            action: None,
        }
    }
}

impl From<old::types::Row> for now::types::Row {
    fn from(r: old::types::Row) -> Self {
        now::types::Row {
            cells: r.cells,
            at: r.at.map(Into::into),
            action: None,
        }
    }
}

impl From<old::types::Fact> for now::types::Fact {
    fn from(f: old::types::Fact) -> Self {
        now::types::Fact {
            name: f.name,
            value: f.value,
        }
    }
}

impl From<old::types::Block> for now::types::Block {
    fn from(block: old::types::Block) -> Self {
        use now::types::Block as Now;
        use old::types::Block as Old;
        match block {
            Old::Heading(words) => Now::Heading(words),
            Old::Text(words) => Now::Text(words),
            Old::Notice(n) => Now::Notice(now::types::Notice {
                level: n.level.into(),
                text: n.text,
            }),
            Old::Items(items) => Now::Items(each(items)),
            Old::Tree(rows) => Now::Tree(each(rows)),
            Old::Table(t) => Now::Table(now::types::Table {
                columns: t.columns,
                rows: each(t.rows),
            }),
            Old::Facts(facts) => Now::Facts(each(facts)),
            Old::Code(c) => Now::Code(now::types::Code {
                language: c.language,
                text: c.text,
                at: c.at.map(Into::into),
            }),
        }
    }
}

impl From<old::types::View> for now::types::View {
    fn from(view: old::types::View) -> Self {
        now::types::View {
            title: view.title,
            blocks: each(view.blocks),
        }
    }
}

impl From<old::types::Outcome> for now::types::Outcome {
    fn from(outcome: old::types::Outcome) -> Self {
        use now::types::Outcome as Now;
        use old::types::Outcome as Old;
        match outcome {
            Old::Show(view) => Now::Show(view.into()),
            Old::Open(at) => Now::Open(at.into()),
            Old::Say(words) => Now::Say(words),
            Old::Nothing => Now::Nothing,
        }
    }
}

impl From<old::types::Graph> for now::types::Graph {
    fn from(graph: old::types::Graph) -> Self {
        now::types::Graph {
            nodes: graph
                .nodes
                .into_iter()
                .map(|n| now::types::GraphNode {
                    label: n.label,
                    kind: n.kind,
                    at: n.at.map(Into::into),
                    detail: n.detail,
                })
                .collect(),
            edges: graph
                .edges
                .into_iter()
                .map(|e| now::types::GraphEdge {
                    from: e.from,
                    to: e.to,
                    label: e.label,
                })
                .collect(),
        }
    }
}
