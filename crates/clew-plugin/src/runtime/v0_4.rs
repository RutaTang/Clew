//! `clew:plugin@0.4.0`, as plugins built for it (Clew 0.11 to 0.13) import
//! and export it (`wit-0.4/plugin.wit`, kept as it was). What it says is
//! drawn as it was: 0.5 only added to it.

use wasmtime::component::{HasSelf, Linker};

use super::State;
use super::bindings::clew::plugin as now;
use super::older::{older_calls, older_setting, older_words};

#[allow(missing_docs, clippy::all)]
pub(super) mod bindings {
    wasmtime::component::bindgen!({
        path: "wit-0.4",
        world: "plugin",
        additional_derives: [PartialEq],
    });
}

use bindings::clew::plugin as old;

/// Add to `linker` what a plugin built for 0.4 imports: the types, the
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
    if granted & clew_rules::plugin::NET != 0 {
        old::net::add_to_linker::<State, HasSelf<State>>(linker, |s| s)?;
    }
    Ok(())
}

older_calls!(with);
older_words!();

impl old::net::Host for State {
    fn send(
        &mut self,
        requests: Vec<old::net::Request>,
    ) -> Vec<Result<old::net::Response, old::net::Failure>> {
        let answers = now::net::Host::send(self, each(requests));
        let answer = |answer: Result<now::net::Response, now::net::Failure>| match answer {
            Ok(answer) => Ok(answer.into()),
            Err(why) => Err(why.into()),
        };
        answers.into_iter().map(answer).collect()
    }

    fn connected(&mut self, connection: String) -> bool {
        now::net::Host::connected(self, connection)
    }

    fn address(&mut self, connection: String) -> Option<String> {
        now::net::Host::address(self, connection)
    }

    fn connect(&mut self, connection: String) {
        now::net::Host::connect(self, connection);
    }
}

impl From<old::net::Request> for now::net::Request {
    fn from(r: old::net::Request) -> Self {
        now::net::Request {
            connection: r.connection,
            path: r.path,
            query: r.query,
            body: r.body,
        }
    }
}

impl From<now::net::Response> for old::net::Response {
    fn from(r: now::net::Response) -> Self {
        old::net::Response {
            status: r.status,
            body: r.body,
        }
    }
}

impl From<now::net::Failure> for old::net::Failure {
    fn from(why: now::net::Failure) -> Self {
        match why {
            now::net::Failure::NotConnected => old::net::Failure::NotConnected,
            now::net::Failure::NotAllowed(why) => old::net::Failure::NotAllowed(why),
            now::net::Failure::Unreachable(why) => old::net::Failure::Unreachable(why),
        }
    }
}

impl From<now::types::SettingValue> for old::types::SettingValue {
    fn from(value: now::types::SettingValue) -> Self {
        match value {
            now::types::SettingValue::Switch(on) => old::types::SettingValue::Switch(on),
            now::types::SettingValue::Number(n) => old::types::SettingValue::Number(n),
            now::types::SettingValue::Text(words) => old::types::SettingValue::Text(words),
        }
    }
}

impl From<old::types::Action> for now::types::Action {
    fn from(a: old::types::Action) -> Self {
        super::older::action(a.command, a.input)
    }
}

impl From<old::types::Item> for now::types::Item {
    fn from(i: old::types::Item) -> Self {
        now::types::Item {
            title: i.title,
            icon: i.icon,
            detail: i.detail,
            at: i.at.map(Into::into),
            tag: i.tag,
            tag_icon: i.tag_icon,
            level: i.level.map(Into::into),
            action: i.action.map(Into::into),
            link: None,
            words: String::new(),
            ink: None,
        }
    }
}

impl From<old::types::TreeRow> for now::types::TreeRow {
    fn from(r: old::types::TreeRow) -> Self {
        now::types::TreeRow {
            depth: r.depth,
            title: r.title,
            icon: r.icon,
            detail: r.detail,
            at: r.at.map(Into::into),
            tag: r.tag,
            tag_icon: r.tag_icon,
            action: r.action.map(Into::into),
        }
    }
}

impl From<old::types::Cell> for now::types::Cell {
    fn from(c: old::types::Cell) -> Self {
        now::types::Cell {
            look: match c.look {
                old::types::Look::Plain => now::types::Look::Plain,
                old::types::Look::Quiet => now::types::Look::Quiet,
                old::types::Look::Tag => now::types::Look::Tag,
                old::types::Look::Icon => now::types::Look::Icon,
            },
            icon: c.icon,
            level: c.level.map(Into::into),
            ..now::types::Cell::from(c.text)
        }
    }
}

impl From<old::types::Row> for now::types::Row {
    fn from(r: old::types::Row) -> Self {
        now::types::Row {
            cells: each(r.cells),
            at: r.at.map(Into::into),
            action: r.action.map(Into::into),
            link: None,
        }
    }
}

impl From<old::types::Fact> for now::types::Fact {
    fn from(f: old::types::Fact) -> Self {
        now::types::Fact {
            name: f.name,
            value: f.value,
            ink: None,
        }
    }
}

impl From<old::types::Stat> for now::types::Stat {
    fn from(s: old::types::Stat) -> Self {
        now::types::Stat {
            value: s.value,
            label: s.label,
            icon: s.icon,
            level: s.level.map(Into::into),
            action: s.action.map(Into::into),
        }
    }
}

impl From<old::types::Bar> for now::types::Bar {
    fn from(b: old::types::Bar) -> Self {
        now::types::Bar {
            label: b.label,
            value: b.value,
        }
    }
}

impl From<old::types::DiagramGroup> for now::types::DiagramGroup {
    fn from(g: old::types::DiagramGroup) -> Self {
        now::types::DiagramGroup {
            title: g.title,
            icon: g.icon,
            column: g.column,
        }
    }
}

impl From<old::types::DiagramCard> for now::types::DiagramCard {
    fn from(c: old::types::DiagramCard) -> Self {
        now::types::DiagramCard {
            title: c.title,
            group: c.group,
            at: c.at.map(Into::into),
            tag: c.tag,
            tag_icon: c.tag_icon,
            level: c.level.map(Into::into),
            action: c.action.map(Into::into),
        }
    }
}

impl From<old::types::DiagramLine> for now::types::DiagramLine {
    fn from(l: old::types::DiagramLine) -> Self {
        now::types::DiagramLine {
            from: l.from,
            to: l.to,
            label: l.label,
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
                sorted: None,
            }),
            Old::Facts(facts) => Now::Facts(each(facts)),
            Old::Stats(stats) => Now::Stats(each(stats)),
            Old::Code(c) => Now::Code(now::types::Code {
                language: c.language,
                text: c.text,
                at: c.at.map(Into::into),
            }),
            Old::Chart(c) => Now::Chart(now::types::Chart {
                title: c.title,
                total: c.total,
                bars: each(c.bars),
                level: c.level.map(Into::into),
            }),
            Old::Diagram(d) => Now::Diagram(now::types::Diagram {
                groups: each(d.groups),
                cards: each(d.cards),
                lines: each(d.lines),
                about: d.about,
            }),
        }
    }
}
