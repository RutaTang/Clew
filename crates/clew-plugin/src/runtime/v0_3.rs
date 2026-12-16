//! `clew:plugin@0.3.0`, as plugins built for it (Clew 0.10) import and
//! export it (`wit-0.3/plugin.wit`, kept as it was). It has today's
//! interfaces, and its table cells are text alone: they are drawn plain.

use wasmtime::component::{HasSelf, Linker};

use super::State;
use super::bindings::clew::plugin as now;
use super::older::{older, older_action, older_setting};

#[allow(missing_docs, clippy::all)]
pub(super) mod bindings {
    wasmtime::component::bindgen!({
        path: "wit-0.3",
        world: "plugin",
        additional_derives: [PartialEq],
    });
}

use bindings::clew::plugin as old;

/// Add to `linker` what a plugin built for 0.3 imports: the types, the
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

older!(with);

impl From<old::types::Action> for now::types::Action {
    fn from(a: old::types::Action) -> Self {
        now::types::Action {
            command: a.command,
            input: a.input,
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
