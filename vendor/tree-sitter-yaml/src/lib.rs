//! YAML grammar for tree-sitter: the release's binding, without its tests and
//! its list of node types.

use tree_sitter_language::LanguageFn;

extern "C" {
    fn tree_sitter_yaml() -> *const ();
}

/// The tree-sitter [`LanguageFn`] for this grammar.
pub const LANGUAGE: LanguageFn = unsafe { LanguageFn::from_raw(tree_sitter_yaml) };

/// The highlight queries for this grammar.
pub const HIGHLIGHTS_QUERY: &str = include_str!("../queries/highlights.scm");
