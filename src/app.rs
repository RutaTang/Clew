//! The application: its model, messages and update logic.
//!
//! The `App` type lives in `state`, with the two structs whose lifetimes it
//! is built around: the `ProjectSession` holding everything scoped to the open
//! project (replaced whole when the project is left or the transport
//! switches) and, in `server`, the `ServerLink` to the window's clew-server
//! (replaced whole when the transport dies). The `Message` enum lives in
//! `message`, nested by feature (`Message::Ask(AskMsg)`, …); the shared domain
//! types in `model`; the RPC client the AI and git flows use in `rpc`; the
//! async task bodies in `tasks`. `main.rs` re-exports them so `crate::App` /
//! `crate::Message` paths hold. `update` checks every async message once and
//! routes each sub-enum to its feature; the remaining submodules are `impl
//! App` blocks, one per feature, each with its `update_<feature>` and its
//! handlers, `pub(crate)` so features can call across module boundaries:
//!
//! - `runtime` — construction, the iced hooks, window chrome, the refresh tick
//! - `settings` — the LLM settings modal, appearance, the cached AI config
//! - `project` — consent, scanning, installing and leaving a project, stamps
//! - `server` — the server link, the transport lifecycle, event routing
//! - `connect` — the Connect modal and switching transport
//! - `remote_state` — a remote project's `.clew/` state over the protocol
//! - `reading` — trail, bookmarks, notes and the reading target
//! - `editor` — the code panes: open, load, reload, select, fold, find, diff
//! - `keys` — keyboard handling and the command keymap
//! - `hover` — the Cmd-hover peek and the context menu
//! - `navigation` — go-to / references, search, the finder
//! - `calls` — the Calls tab's call hierarchy
//! - `graph` — the import and call graphs and their overlays
//! - `watch` — watcher batches and the incremental index
//! - `explain` — the explain pass and the explanation overlay
//! - `content` — rich content (markdown, math, mermaid) and the caret context
//! - `overview` — the overview and stats homes
//! - `walkthrough` — generating, saving and reading tours
//! - `ask` — the Ask panel: agent turns, retrieval answers, streaming
//! - `integrations` — MCP servers' tools in agent turns, ACP agents in the
//!   Ask panel, and their settings
//! - `semantic` — the embedding index and semantic search
//! - `timetravel` — git time travel and "Why is this here?"
//! - `lsp` — language servers and the Language Servers panel
//! - `debug` — the DAP debugger
//! - `docs` — the DOCS tab
//! - `documents` — what Explain reads of LaTeX's and Typst's documents
//! - `tutorial`, `updater` — the guided tour and auto-update

mod prelude;

pub(crate) mod model;
pub(crate) mod rpc;
pub(crate) mod tasks;

pub(crate) mod message;
pub(crate) mod state;

pub(crate) mod beside;
pub(crate) mod corners;

pub(crate) mod archpage;
mod ask;
pub(crate) mod ask_sessions;
pub(crate) mod breakpoints_store;
mod calls;
mod connect;
pub(crate) mod content;
pub(crate) mod data;
pub(crate) mod debug;
mod docs;
pub(crate) mod documents;
mod editor;
pub(crate) mod embedding;
pub(crate) mod explain;
pub(crate) mod fakerun;
pub(crate) mod flow;
pub(crate) mod formulas;
pub(crate) mod glossary;
mod graph;
pub(crate) mod history;
pub(crate) mod leanmath;
pub(crate) mod leftout;
pub(crate) mod proof;
pub(crate) mod roadpage;
pub(crate) mod runchoice;
pub(crate) mod runplan;
pub(crate) mod runs;
pub(crate) mod schemainfo;
pub(crate) mod setup;
pub(crate) mod suggest;
pub(crate) mod terminal;
pub(crate) mod weakspots;
pub(crate) use content::{OutlineEntry, outline_entries};
#[cfg(test)]
pub(crate) use graph::project_map_layout;
pub(crate) use graph::{Only, import_graph_language, language_shown, languages_by_count};
pub(crate) use reading::{NoteAt, ProjectOutline, ProjectProgress, Ticked};
mod hover;
pub(crate) mod insight;
pub(crate) mod integrations;
pub(crate) mod keys;
pub(crate) mod languages;
mod lsp;
pub(crate) mod media;
pub(crate) mod outline;
pub(crate) use lsp::RustSrc;
pub(crate) mod navigation;
mod overview;
pub(crate) mod palette;
pub(crate) mod plugin_host;
pub(crate) mod plugins;
pub(crate) mod problems;
mod project;
mod reading;
pub(crate) mod readkeys;
pub(crate) mod recent;
mod remote_state;
mod runtime;
pub use runtime::note_window_system;
pub(crate) mod choices;
pub(crate) mod faces;
pub(crate) mod onscreen;
pub(crate) mod pages;
pub(crate) mod pickers;
pub(crate) mod places;
mod semantic;
pub(crate) mod server;
mod settings;
pub(crate) mod speech;
pub(crate) mod spoken;
mod timetravel;
pub(crate) mod tour_sample;
pub(crate) mod tutorial;
mod update;
mod updater;
pub(crate) mod voice;
mod walkthrough;
mod watch;
pub(crate) mod webpics;
pub(crate) mod windowtools;

// The edits a closing window would lose, which the shell asks the user about
// before it lets the window go (`crate::shell`).
pub(crate) use remote_state::{UnsavedEdits, close_question, quit_question};

// A summary as the views outside the explanation overlay show it (`crate::ui`).
pub(crate) use explain::shown_summary;
pub(crate) use walkthrough::DIFF_SCOPE_PENDING;

// The mark it carries when it was kept unchecked, for the views' tests.
#[cfg(test)]
pub(crate) use explain::UNCHECKED_MARK;

pub(crate) mod prices;
#[cfg(test)]
pub(crate) mod tests;
pub(crate) mod turn;
pub(crate) mod usage;
pub(crate) mod wake;
