//! Tree-sitter grammar for AnTT, the proof language of Rattle
//! (<https://github.com/anthropics/rattle>).
//!
//! clew patch: the grammar's authors keep it with no generated parser and no
//! Rust binding. This exposes the parser generated from it as a
//! [`LanguageFn`](tree_sitter_language::LanguageFn), as every grammar crate
//! clew uses does, with the queries the grammar ships.

use tree_sitter_language::LanguageFn;

extern "C" {
    fn tree_sitter_antt() -> *const ();
}

/// The tree-sitter [`LanguageFn`] for this grammar.
pub const LANGUAGE: LanguageFn = unsafe { LanguageFn::from_raw(tree_sitter_antt) };

/// The syntax highlighting query the grammar ships.
pub const HIGHLIGHTS_QUERY: &str = include_str!("../queries/highlights.scm");

/// The tags query the grammar ships: the names a file declares.
pub const TAGS_QUERY: &str = include_str!("../queries/tags.scm");
