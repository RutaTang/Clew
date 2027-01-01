//! SCSS grammar for tree-sitter: the release's binding, without its tests.
//! (clew patch: kept at `src/lib.rs` with the parser it binds, as the other
//! vendored grammars are, rather than under `bindings/rust/`.)

use tree_sitter::Language;

extern "C" {
    fn tree_sitter_scss() -> Language;
}

/// Get the tree-sitter [Language][] for this grammar.
///
/// [Language]: https://docs.rs/tree-sitter/*/tree_sitter/struct.Language.html
pub fn language() -> Language {
    unsafe { tree_sitter_scss() }
}

/// The content of the [`node-types.json`][] file for this grammar.
///
/// [`node-types.json`]: https://tree-sitter.github.io/tree-sitter/using-parsers#static-node-types
pub const NODE_TYPES: &str = include_str!("node-types.json");

/// The syntax highlighting query for this language.
pub const HIGHLIGHTS_QUERY: &str = include_str!("../queries/highlights.scm");
