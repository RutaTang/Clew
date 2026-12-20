//! `clew:plugin@0.1.0`, as plugins built for it (Clew 0.6 to 0.8) import
//! and export it (`wit-0.1/plugin.wit`, kept as it was). What such a plugin
//! asks of Clew is answered as today's is — the same functions, by the same
//! permissions — and what it answers is read as today's, with what 0.1 did
//! not have (a row's action) left out.

use wasmtime::component::{HasSelf, Linker};

use super::State;
use super::bindings::clew::plugin as now;
use super::older::{older, older_action, older_calls, older_rows, older_setting, older_words};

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

older!(without);
