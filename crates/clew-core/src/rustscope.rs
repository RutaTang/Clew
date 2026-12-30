//! What a Rust `use` means beyond its raw path — the facts the import graph
//! needs that extraction alone cannot state:
//!
//!   * **Scope** ([`scope_rust_imports`]): a `use` written inside an inline
//!     `mod name { … }` block is relative to that block, not to the file.
//!     Extraction sees every `use` in the file but not the block it sits in;
//!     this pass re-expresses each path relative to the FILE's module, which
//!     is what resolution works in.
//!   * **Re-exports and globs** ([`RustUse`]): whether a declaration re-exports
//!     what it names (`pub use`) and whether it is a glob (`use a::*`). The
//!     graph counts neither a re-export nor a glob import of an enclosing
//!     module as a dependency, so a crate root that re-exports its modules and
//!     children that `use crate::*` / `use super::*` back do not read as one
//!     big import cycle. Both facts are carried IN the specifier string
//!     ([`REEXPORT`], [`GLOB`]), so the index cache and the protocol carry them
//!     unchanged.
//!
//! Lives in clew-core so the client's own indexer and the server's
//! project-symbol snapshot hand the resolver identical specifiers: a remote
//! project's test-module `use super::*` must not read as "this file depends
//! on its parent" any more than a local one's.

use std::collections::{HashMap, VecDeque};

use crate::highlight::Lang;
use crate::imports::RawImport;

/// Prefix of a `use` specifier whose declaration re-exports it: `pub use`,
/// `pub(crate) use`, `pub(super) use`, `pub(in …) use` — any visibility wider
/// than the declaring module (`pub(self)` is private). Paths are extracted
/// without whitespace, so no real path can begin with `pub `.
pub const REEXPORT: &str = "pub ";

/// What joins a module declaration's name to the file its `#[path]`
/// attribute names: `#[path = "sys/win.rs"] mod windows;` is recorded as
/// `windows=sys/win.rs` (no name has a `=`).
pub const PATH_ATTR: char = '=';

/// A module declaration's specifier, decoded: its name (`a::b` inside an
/// inline `mod a`) and the file its `#[path]` names, if it names one.
pub fn mod_decl_parts(module: &str) -> (&str, Option<&str>) {
    match module.split_once(PATH_ATTR) {
        Some((name, path)) => (name, Some(path)),
        None => (module, None),
    }
}

/// The last segment of a glob import's specifier: `use a::b::*` is recorded as
/// `a::b::*` — the module the glob reads from, plus the star.
pub const GLOB: &str = "*";

/// A Rust `use` specifier, decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RustUse<'a> {
    /// The path, without the re-export marker and without a glob's `::*`: the
    /// module a glob reads from, else the module or item imported.
    pub path: &'a str,
    /// `use path::*`.
    pub glob: bool,
    /// `pub use …` (see [`REEXPORT`]).
    pub reexport: bool,
}

impl<'a> RustUse<'a> {
    /// Decode a specifier as extraction records it.
    pub fn parse(module: &'a str) -> Self {
        let (reexport, rest) = match module.strip_prefix(REEXPORT) {
            Some(rest) => (true, rest),
            None => (false, module),
        };
        let (glob, path) = match rest.strip_suffix(GLOB) {
            Some("") => (true, ""),
            Some(head) => match head.strip_suffix("::") {
                Some(path) => (true, path),
                None => (false, rest),
            },
            None => (false, rest),
        };
        RustUse {
            path,
            glob,
            reexport,
        }
    }

    /// The specifier for `path` with these markers — the inverse of
    /// [`RustUse::parse`].
    pub fn encode(path: &str, glob: bool, reexport: bool) -> String {
        let mut out = String::with_capacity(path.len() + 7);
        if reexport {
            out.push_str(REEXPORT);
        }
        out.push_str(path);
        if glob {
            if !path.is_empty() {
                out.push_str("::");
            }
            out.push_str(GLOB);
        }
        out
    }

    /// Whether the path names only an enclosing module of the importing one:
    /// `crate`, `super`, `super::super`, `self`. A plain `use` cannot import
    /// such a path, so it can only be a glob — including one recorded by an
    /// older extraction that dropped the `::*`.
    pub fn names_an_enclosing_module(&self) -> bool {
        !self.path.is_empty()
            && self
                .path
                .split("::")
                .all(|s| matches!(s, "crate" | "super" | "self"))
    }
}

/// [`scope_rust_imports`] for a file of language `lang` (a `highlight::detect`
/// key); every other language's imports are already file-relative.
pub fn scope_imports(source: &str, lang: &str, raw: Vec<RawImport>) -> Vec<RawImport> {
    match lang {
        "rust" => scope_rust_imports(source, raw),
        // (Rattle's inline modules are Rust's.)
        "rattle" => {
            if raw.is_empty() || !source.contains("mod") {
                return raw;
            }
            match crate::highlight::parse(source, Lang::Rattle) {
                Some(tree) => scope_rust_imports_in(&tree, source, raw, Lang::Rattle),
                None => raw,
            }
        }
        _ => raw,
    }
}

/// Rewrite Rust imports extracted from inside inline `mod name { … }` blocks
/// so they are relative to the FILE's module, which is what resolution works
/// in. The block changes what a path means:
///   * `mod tests { use super::*; }` imports the FILE itself (its parent), not
///     the file's parent module — read file-relative, every test module made
///     its file depend on the crate root, and with the root's `mod` edge that
///     made nearly every Rust file part of an import "cycle";
///   * `super::super::x` two blocks deep is `x` in the file's own module;
///   * `self::x` inside `mod a` is `self::a::x`;
///   * `mod b;` inside `mod a { … }` lives at `a/b.rs` (recorded as `a::b`).
///
/// `crate::` and extern paths mean the same everywhere and are left alone.
/// The re-export marker and a glob's star survive the rewrite.
pub fn scope_rust_imports(source: &str, raw: Vec<RawImport>) -> Vec<RawImport> {
    if raw.is_empty() || !source.contains("mod") {
        return raw;
    }
    let Some(tree) = crate::highlight::parse(source, Lang::Rust) else {
        return raw;
    };
    scope_rust_imports_in(&tree, source, raw, Lang::Rust)
}

/// [`scope_rust_imports`] using the existing syntax tree, for an indexer
/// that extracts all facts from a single parse of the file. `lang` is the
/// language the tree was read as: Rust, or Rattle, whose modules are
/// Rust's — what a Rattle file takes from AnTT ([`crate::rattle::ANTT`])
/// is no path of a module's, and is left as it is.
pub fn scope_rust_imports_in(
    tree: &tree_sitter::Tree,
    source: &str,
    raw: Vec<RawImport>,
    lang: Lang,
) -> Vec<RawImport> {
    if raw.is_empty() || !source.contains("mod") {
        return raw;
    }
    let (other, raw): (Vec<RawImport>, Vec<RawImport>) = raw
        .into_iter()
        .partition(|r| crate::rattle::ghost(&r.module).is_some());
    if !other.is_empty() {
        let mut all = scope_rust_imports_in(tree, source, raw, lang);
        all.extend(other);
        all.sort_by_key(|r| r.line);
        return all;
    }
    let Ok(query) = crate::imports::import_query(lang) else {
        return raw;
    };
    // A grouped use emits several imports, sometimes on different lines, and
    // identical uses can occur in different inline modules on the same line.
    // Match extraction's entries in source order, retaining each declaration's
    // actual parent chain rather than a single chain per line. No source
    // positions need to be added to the cache or the wire representation.
    //
    // The chains come from one walk of the tree and one sweep over the
    // imports in position order — never by climbing from each import to the
    // root: tree-sitter finds a node's parent by walking down from the root,
    // so climbing cost depth² per import, days of CPU for one deeply nested
    // file a repository can ship.
    let modules = inline_modules(tree, source);
    let mut found: Vec<(usize, usize, bool, String)> = Vec::new();
    crate::imports::for_each_rust_import(tree.root_node(), source, query, lang, |r, node| {
        found.push((node.start_byte(), r.line, r.is_mod_decl, r.module));
    });
    let chains = chains_at(&modules, found.iter().map(|f| f.0));
    let mut scopes: HashMap<(usize, bool, String), VecDeque<Vec<String>>> = HashMap::new();
    for ((_, line, is_mod_decl, module), chain) in found.into_iter().zip(chains) {
        scopes
            .entry((line, is_mod_decl, module))
            .or_default()
            .push_back(chain);
    }
    raw.into_iter()
        .map(|mut r| {
            let chain = scopes
                .get_mut(&(r.line, r.is_mod_decl, r.module.clone()))
                .and_then(VecDeque::pop_front)
                .unwrap_or_default();
            if !chain.is_empty() {
                r.module = if r.is_mod_decl {
                    format!("{}::{}", chain.join("::"), r.module)
                } else {
                    let u = RustUse::parse(&r.module);
                    RustUse::encode(&rescope_use_path(u.path, &chain), u.glob, u.reexport)
                };
            }
            r
        })
        .collect()
}

/// Most inline modules an import is scoped through. Real code nests a few;
/// an import deeper than this is left as written.
const MAX_INLINE_DEPTH: usize = 64;

/// Every inline module (`mod x { … }`) of the tree: its byte range and its
/// name, in start order (one walk of the tree, outermost first).
fn inline_modules(tree: &tree_sitter::Tree, source: &str) -> Vec<(usize, usize, String)> {
    let mut out = Vec::new();
    let mut cursor = tree.walk();
    loop {
        let node = cursor.node();
        if node.kind() == "mod_item"
            && node.child_by_field_name("body").is_some()
            && let Some(name) = node.child_by_field_name("name")
            && let Some(text) = source.get(name.byte_range())
        {
            out.push((node.start_byte(), node.end_byte(), text.to_string()));
        }
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return out;
            }
        }
    }
}

/// The inline modules enclosing each of `positions` (outermost first), in
/// the order given — empty past [`MAX_INLINE_DEPTH`], or when the names
/// together are longer than an import path is kept
/// (`imports::MAX_RUST_IMPORT_LEN`): each import gets a copy, and module
/// names have no length of their own. `modules` are nested
/// ranges in start order ([`inline_modules`]); the positions are swept in
/// sorted order with a stack of the open modules.
fn chains_at(
    modules: &[(usize, usize, String)],
    positions: impl Iterator<Item = usize>,
) -> Vec<Vec<String>> {
    let positions: Vec<usize> = positions.collect();
    let mut order: Vec<usize> = (0..positions.len()).collect();
    order.sort_by_key(|&i| positions[i]);
    let mut chains = vec![Vec::new(); positions.len()];
    let mut open: Vec<usize> = Vec::new();
    let mut next = 0;
    for i in order {
        let pos = positions[i];
        while let Some(&(start, _, _)) = modules.get(next)
            && start <= pos
        {
            while open.last().is_some_and(|&m| modules[m].1 <= start) {
                open.pop();
            }
            open.push(next);
            next += 1;
        }
        while open.last().is_some_and(|&m| modules[m].1 <= pos) {
            open.pop();
        }
        if open.len() <= MAX_INLINE_DEPTH
            && open.iter().map(|&m| modules[m].2.len() + 2).sum::<usize>()
                <= crate::imports::MAX_RUST_IMPORT_LEN
        {
            chains[i] = open.iter().map(|&m| modules[m].2.clone()).collect();
        }
    }
    chains
}

/// `path` as written inside the inline modules `chain` (outermost first),
/// re-expressed relative to the file's module.
fn rescope_use_path(path: &str, chain: &[String]) -> String {
    let segs: Vec<&str> = path.split("::").filter(|s| !s.is_empty()).collect();
    let d = chain.len();
    let join = |head: Vec<&str>, rest: &[&str]| {
        let mut all = head;
        all.extend_from_slice(rest);
        all.join("::")
    };
    match segs.first() {
        Some(&"super") => {
            let k = segs.iter().take_while(|s| **s == "super").count();
            let rest = &segs[k..];
            if k > d {
                // Climbs out of the file: `super` × (k - d) from the file.
                join(vec!["super"; k - d], rest)
            } else {
                // Lands on an enclosing block of this file (or the file's own
                // module when k == d).
                let mut head = vec!["self"];
                head.extend(chain[..d - k].iter().map(String::as_str));
                join(head, rest)
            }
        }
        Some(&"self") => {
            let mut head = vec!["self"];
            head.extend(chain.iter().map(String::as_str));
            join(head, &segs[1..])
        }
        _ => path.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::imports::imports_of;

    fn scoped(src: &str) -> Vec<(String, bool)> {
        scope_rust_imports(src, imports_of(src, "rust"))
            .into_iter()
            .map(|r| (r.module, r.is_mod_decl))
            .collect()
    }

    #[test]
    fn inline_module_paths_are_rescoped_to_the_file() {
        let src = "use super::outer;\n\
                   fn f<'a>(x: &'a str) -> char { let _ = \"}\"; let _ = '}'; '{' }\n\
                   mod a {\n\
                   \x20   // a brace in a comment: }\n\
                   \x20   /* nested /* } */ } */\n\
                   \x20   const S: &str = r#\"}}\"#;\n\
                   \x20   mod b {\n\
                   \x20       use super::super::x;\n\
                   \x20       use super::y;\n\
                   \x20       use self::z;\n\
                   \x20       use super::super::super::w;\n\
                   \x20       use crate::k;\n\
                   \x20       mod c;\n\
                   \x20   }\n\
                   \x20   use super::after_b;\n\
                   }\n\
                   use self::top;\n\
                   #[cfg(test)]\n\
                   mod tests { use super::*; }\n";
        let got = scoped(src);
        for (want, decl) in [
            ("super::outer", false), // top level: unchanged
            ("self::x", false),      // super × 2 from a::b is the file itself
            ("self::a::y", false),   // super × 1 from a::b is a
            ("self::a::b::z", false),
            ("super::w", false), // one level past the file
            ("crate::k", false),
            ("a::b::c", true), // `mod c;` inside a::b lives at a/b/c.rs
            ("self::after_b", false),
            ("self::top", false),
            ("self::*", false), // the test module's `use super::*`: the file
        ] {
            assert!(
                got.contains(&(want.to_string(), decl)),
                "missing {want:?} in {got:?}"
            );
        }
    }

    /// A deeply nested file is scoped in one walk, not by climbing to the
    /// root from every import (which cost depth² each): it finishes at once,
    /// imports past the depth bound are left as written, and those within it
    /// are scoped as ever.
    #[test]
    fn deeply_nested_inline_modules_are_scoped_in_one_walk() {
        const DEPTH: usize = 20_000;
        let src = format!(
            "mod m {{ use self::x; }}\n{}{}",
            "mod a { use self::y;\n".repeat(DEPTH),
            "}".repeat(DEPTH)
        );
        let started = std::time::Instant::now();
        let out = scoped(&src);
        assert!(started.elapsed() < std::time::Duration::from_secs(20));
        assert_eq!(out[0], ("self::m::x".to_string(), false));
        assert_eq!(out[1], ("self::a::y".to_string(), false));
        assert_eq!(out.last().unwrap(), &("self::y".to_string(), false));
    }

    /// Each import is given a copy of the modules around it, so a module
    /// name of any length over many imports cost names × imports: past an
    /// import path's length, an import is left as written.
    #[test]
    fn a_long_inline_module_name_is_not_copied_into_each_import() {
        let long = "m".repeat(2000);
        let src = format!(
            "mod {long} {{ {} }}\nmod s {{ mod t; }}\n",
            "mod a;\n".repeat(1000)
        );
        let out = scoped(&src);
        assert_eq!(out.len(), 1001);
        assert!(out[..1000].iter().all(|o| o == &("a".to_string(), true)));
        assert_eq!(out[1000], ("s::t".to_string(), true));
    }

    #[test]
    fn separate_inline_modules_on_one_line_keep_their_own_import_scope() {
        let src = "pub mod a { pub mod inner { pub struct Item; } pub use self::inner::Item; } pub mod b { pub mod inner { pub struct Item; } pub use self::inner::Item; }";
        assert_eq!(
            scoped(src),
            [
                ("pub self::a::inner::Item".into(), false),
                ("pub self::b::inner::Item".into(), false),
            ]
        );
        // A line break between the modules cannot change what they import.
        assert_eq!(
            scoped(src),
            scoped(&src.replace("} pub mod b", "}\npub mod b"))
        );
    }

    #[test]
    fn same_line_file_modules_and_multiline_groups_use_the_declaration_scope() {
        let src = "pub mod a { mod inner; pub use self::inner::{A,\nC}; } pub mod b { mod inner; pub use self::inner::{B,\nD}; }";
        assert_eq!(
            scoped(src),
            [
                ("a::inner".into(), true),
                ("pub self::a::inner::A".into(), false),
                ("pub self::a::inner::C".into(), false),
                ("b::inner".into(), true),
                ("pub self::b::inner::B".into(), false),
                ("pub self::b::inner::D".into(), false),
            ]
        );
    }

    #[test]
    fn an_inline_raw_identifier_keeps_its_source_spelling() {
        assert_eq!(
            scoped("mod r#type { mod child; use self::child::Item; }"),
            [
                ("r#type::child".into(), true),
                ("self::r#type::child::Item".into(), false),
            ]
        );
    }

    /// The re-export marker and the glob star are part of the specifier, and
    /// rescoping rewrites the path between them without losing either.
    #[test]
    fn rescoping_keeps_the_reexport_marker_and_the_glob() {
        let src = "pub(crate) use a::*;\n\
                   mod inner {\n\
                   \x20   pub use super::helper;\n\
                   \x20   pub(crate) use super::*;\n\
                   \x20   use self::deep::*;\n\
                   }\n";
        let got: Vec<String> = scoped(src).into_iter().map(|(m, _)| m).collect();
        assert_eq!(
            got,
            [
                "pub a::*",
                "pub self::helper",
                "pub self::*",
                "self::inner::deep::*"
            ]
        );
    }

    #[test]
    fn a_specifier_decodes_and_encodes_back() {
        for (spec, path, glob, reexport) in [
            ("crate::a::B", "crate::a::B", false, false),
            ("pub crate::a::B", "crate::a::B", false, true),
            ("super::*", "super", true, false),
            ("pub app::model::*", "app::model", true, true),
            ("crate", "crate", false, false),
        ] {
            let u = RustUse::parse(spec);
            assert_eq!(
                (u.path, u.glob, u.reexport),
                (path, glob, reexport),
                "{spec}"
            );
            assert_eq!(RustUse::encode(u.path, u.glob, u.reexport), spec);
        }
        // Only a whole `::*` segment is a glob.
        assert!(!RustUse::parse("a::b*").glob);
        // Paths that can only have come from a glob.
        for spec in ["super::*", "super", "super::super", "crate", "self::*"] {
            assert!(RustUse::parse(spec).names_an_enclosing_module(), "{spec}");
        }
        for spec in ["crate::a", "super::x::*", "std"] {
            assert!(!RustUse::parse(spec).names_an_enclosing_module(), "{spec}");
        }
    }

    #[test]
    fn only_rust_is_rescoped() {
        let raw = vec![RawImport {
            module: "super::x".into(),
            line: 2,
            is_mod_decl: false,
        }];
        let src = "mod m {\n    use super::x;\n}\n";
        assert_eq!(scope_imports(src, "python", raw.clone()), raw);
        assert_eq!(scope_imports(src, "rust", raw)[0].module, "self::x");
    }
}
