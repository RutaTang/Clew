//! Tree-sitter grammar for Blood (<https://blood-lang.org>).
//!
//! clew patch: the grammar's authors publish the generated parser with no
//! Rust binding. This exposes it as a
//! [`LanguageFn`](tree_sitter_language::LanguageFn), as every grammar crate
//! clew uses does, with the queries the grammar ships.

use tree_sitter_language::LanguageFn;

extern "C" {
    fn tree_sitter_blood() -> *const ();
}

/// The tree-sitter [`LanguageFn`] for this grammar.
pub const LANGUAGE: LanguageFn = unsafe { LanguageFn::from_raw(tree_sitter_blood) };

/// The syntax highlighting query the grammar ships.
pub const HIGHLIGHTS_QUERY: &str = include_str!("../queries/highlights.scm");

/// The outline query the grammar ships: what an editor lists of a file.
pub const OUTLINE_QUERY: &str = include_str!("../queries/outline.scm");
