//! `clew:plugin@0.2.0`, as plugins built for it (Clew 0.9) import and
//! export it (`wit-0.2/plugin.wit`, kept as it was). It says everything in
//! the types 0.3 does (which only added to them), so its plugins are
//! answered as 0.3's are ([`super::v0_3`]): only a setting, which 0.2 has no
//! word for, is not there to ask for.

use wasmtime::component::{HasSelf, Linker};

use super::State;
use super::v0_3::bindings::clew::plugin as now;

#[allow(missing_docs, clippy::all)]
pub(super) mod bindings {
    wasmtime::component::bindgen!({
        path: "wit-0.2",
        world: "plugin",
        with: {
            "clew:plugin/types": super::super::v0_3::bindings::clew::plugin::types,
        },
        additional_derives: [PartialEq],
    });
}

use bindings::clew::plugin as old;

/// Add to `linker` what a plugin built for 0.2 imports: the types, the
/// host, and the interfaces `granted` covers, as [`super::link`] adds
/// today's.
pub(super) fn link(linker: &mut Linker<State>, granted: u8) -> wasmtime::Result<()> {
    // Its types are 0.3's: an instance by its name, with no function.
    linker.instance("clew:plugin/types@0.2.0")?;
    old::host::add_to_linker::<State, HasSelf<State>>(linker, |s| s)?;
    if granted & clew_rules::plugin::READ != 0 {
        old::project::add_to_linker::<State, HasSelf<State>>(linker, |s| s)?;
    }
    if granted & clew_rules::plugin::GIT != 0 {
        old::git::add_to_linker::<State, HasSelf<State>>(linker, |s| s)?;
    }
    Ok(())
}

impl old::host::Host for State {
    fn log(&mut self, level: now::types::Level, message: String) {
        now::host::Host::log(self, level, message);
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
        let info = now::project::Host::info(self);
        old::project::ProjectInfo {
            name: info.name,
            files: info.files,
            partial: info.partial,
            remote: info.remote,
        }
    }

    fn files(&mut self) -> Vec<String> {
        now::project::Host::files(self)
    }

    fn read(&mut self, path: String) -> Result<String, String> {
        now::project::Host::read(self, path)
    }

    fn outline(&mut self, path: String) -> Result<Vec<now::types::Symbol>, String> {
        now::project::Host::outline(self, path)
    }

    fn search(&mut self, query: now::types::Query) -> Result<Vec<now::types::Hit>, String> {
        now::project::Host::search(self, query)
    }
}

impl old::git::Host for State {
    fn log(&mut self, path: Option<String>, limit: u32) -> Result<Vec<now::types::Commit>, String> {
        now::git::Host::log(self, path, limit)
    }

    fn blame(&mut self, path: String) -> Result<Vec<now::types::BlameLine>, String> {
        now::git::Host::blame(self, path)
    }
}
