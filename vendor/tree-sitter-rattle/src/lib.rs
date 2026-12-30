//! Tree-sitter grammar for Rattle (<https://github.com/anthropics/rattle>).
//!
//! clew patch: the grammar is published with a binding of its own, for a
//! newer `cc`. This exposes it as a
//! [`LanguageFn`](tree_sitter_language::LanguageFn), as every grammar crate
//! clew uses does, with the queries the grammar ships.

use tree_sitter_language::LanguageFn;

extern "C" {
    fn tree_sitter_rattle() -> *const ();
}

/// The tree-sitter [`LanguageFn`] for this grammar.
pub const LANGUAGE: LanguageFn = unsafe { LanguageFn::from_raw(tree_sitter_rattle) };

/// The syntax highlighting query the grammar ships: tree-sitter-rust's, then
/// what Rattle adds to it.
pub const HIGHLIGHTS_QUERY: &str = include_str!("../queries/highlights.scm");

/// The injection query the grammar ships: a clause's text is AnTT.
pub const INJECTIONS_QUERY: &str = include_str!("../queries/injections.scm");
