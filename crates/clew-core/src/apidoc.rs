//! The API documentation index for the Docs view.
//!
//! Assembles what clew already extracts — the tree-sitter symbol outline plus
//! per-symbol doc comments — into a browsable, nested API surface for a file:
//! signature, doc, visibility, and members nested under their enclosing type.
//! No build, no language doc tool, no webview: every language clew already
//! parses. The client enriches a selected entry via LSP hover.

use std::collections::{HashMap, HashSet};

use clew_protocol::DocItem;
use tree_sitter::{Node, Tree};

use crate::highlight::Lang;
use crate::outline::Container;

/// The kind an associated type (a Rust `type` inside an `impl` or a trait)
/// is listed under, apart from the module's own type aliases.
pub const ASSOCIATED_TYPE: &str = "associated type";

/// How deeply the emitted [`DocItem`] tree may nest before further items are
/// folded up as siblings at the cap.
///
/// Nesting is repository-controlled and was unbounded: the tree is exactly as
/// deep as the file's own symbols nest, and the server's read cap bounds the
/// BYTES it reads, not the depth — 512 KiB of `pub mod m{` nests ~30k deep.
/// Every frame crosses the transport as NDJSON — including a LOCAL project,
/// whose server is a child process over stdio — and `serde_json`'s
/// deserializer refuses more than 128 nested containers. One level costs two of
/// them (the `children` array and the child object) on top of the six the
/// `Docs` envelope already spends, so past ~60 levels the client cannot parse
/// the frame AT ALL, however small it is: it fails closed and drops the link,
/// which tears down the language servers, the debug session, the watchers and
/// every in-flight turn — and the next DOCS build repeats it. Deeper still,
/// SERIALIZING the tree overflows the server's own writer-task stack.
///
/// Same ceiling and same number as [`crate::fs_scan::MAX_TREE_DEPTH`], the
/// other recursive wire type, measured the same way (top level = 0). The two
/// must not drift apart.
pub const MAX_DOC_DEPTH: usize = 32;

/// [`module_doc`], a Rust file's `#![doc = include_str!("…")]` read by
/// `include`, given the path as written (from the file's folder): a crate
/// whose doc is its README.
pub fn module_doc_with(
    source: &str,
    lang_key: &str,
    include: &dyn Fn(&str) -> Option<String>,
) -> String {
    match lang_key {
        "rust" | "rattle" => rust_crate_doc(source, include),
        _ => module_doc(source, lang_key),
    }
}

/// A Rust file's own doc, as rustdoc reads it: the inner docs before its
/// first item, in order — `//!` lines, `/*! … */` blocks, `#![doc = "…"]`
/// and `#![doc = include_str!("…")]` (read by `include`) — past licence
/// comments and other inner attributes (`#![deny(…)]`).
fn rust_crate_doc(source: &str, include: &dyn Fn(&str) -> Option<String>) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut rest = source.trim_start_matches('\u{feff}');
    // `#!/usr/bin/env …`, not an attribute.
    if rest.starts_with("#!") && !rest.starts_with("#![") {
        rest = rest.split_once('\n').map_or("", |(_, r)| r);
    }
    let line_of = |r: &str| -> (String, usize) {
        let end = r.find('\n').map_or(r.len(), |i| i + 1);
        (r[..end].trim_end().to_string(), end)
    };
    loop {
        rest = rest.trim_start();
        if let Some(r) = rest.strip_prefix("//!") {
            let (line, end) = line_of(r);
            parts.push(line.strip_prefix(' ').unwrap_or(&line).to_string());
            rest = &r[end.min(r.len())..];
        } else if rest.starts_with("///") {
            break; // an item's doc
        } else if rest.starts_with("//") {
            rest = &rest[line_of(rest).1..];
        } else if let Some(r) = rest.strip_prefix("/*!") {
            let Some(close) = r.find("*/") else { break };
            parts.push(block_doc(&r[..close]));
            rest = &r[close + 2..];
        } else if rest.starts_with("/**") && !rest.starts_with("/**/") {
            break; // an item's doc
        } else if let Some(r) = rest.strip_prefix("/*") {
            let Some(close) = r.find("*/") else { break };
            rest = &r[close + 2..];
        } else if let Some(r) = rest.strip_prefix("#![") {
            let Some(close) = attribute_end(r) else { break };
            if let Some(doc) = doc_attribute(&r[..close], include) {
                parts.push(doc);
            }
            rest = &r[close + 1..];
        } else {
            break;
        }
    }
    crate::docs::rustdoc_shown(parts.join("\n").trim())
}

/// Where an attribute's text, after its `#![`, ends: its closing `]`,
/// brackets and string literals skipped.
fn attribute_end(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (i, c) in text.char_indices() {
        if in_string {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => in_string = true,
            '[' | '(' | '{' => depth += 1,
            ']' if depth == 0 => return Some(i),
            ']' | ')' | '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    None
}

/// The doc an inner attribute gives: `doc = "…"`, or `doc =
/// include_str!("…")` read by `include` — on its own or in a `cfg_attr`
/// (`#![cfg_attr(docsrs, doc = include_str!("../README.md"))]`).
pub(crate) fn doc_attribute(
    attr: &str,
    include: &dyn Fn(&str) -> Option<String>,
) -> Option<String> {
    let at = attr.match_indices("doc").map(|(i, _)| i).find(|&i| {
        let before = attr[..i].chars().next_back();
        !before.is_some_and(|c| c.is_alphanumeric() || c == '_')
            && attr[i + 3..].trim_start().starts_with('=')
    })?;
    let value = attr[at + 3..].trim_start().strip_prefix('=')?.trim_start();
    if let Some(call) = value.strip_prefix("include_str!") {
        let path = string_literal(call.trim_start().strip_prefix('(')?.trim_start())?;
        return include(&path);
    }
    string_literal(value)
}

/// The string literal `text` starts with, its escapes read.
fn string_literal(text: &str) -> Option<String> {
    let body = text.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                '\n' => {
                    // A line continuation: the next line's indent goes too.
                    let rest: String = chars.clone().collect();
                    let skipped = rest.len() - rest.trim_start().len();
                    for _ in 0..rest[..skipped].chars().count() {
                        chars.next();
                    }
                }
                other => out.push(other),
            },
            _ => out.push(c),
        }
    }
    None
}

/// A `/*! … */` or `/** … */` block's text as rustdoc reads it: a column of
/// leading `*`s taken off, then the common indent, blank lines at the ends
/// dropped.
pub(crate) fn block_doc(inner: &str) -> String {
    let lines: Vec<&str> = inner.lines().map(|l| l.trim_end()).collect();
    let starred = lines
        .iter()
        .skip(1)
        .filter(|l| !l.trim().is_empty())
        .all(|l| l.trim_start().starts_with('*'));
    let lines: Vec<String> = lines
        .iter()
        .enumerate()
        .map(|(i, l)| match (i, starred) {
            (0, _) => l.trim_start().to_string(),
            (_, true) => {
                let t = l.trim_start();
                let t = t.strip_prefix('*').unwrap_or(t);
                t.strip_prefix(' ').unwrap_or(t).to_string()
            }
            _ => l.to_string(),
        })
        .collect();
    let indent = lines
        .iter()
        .skip(1)
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.len() - l.trim_start().len())
        .min()
        .unwrap_or(0);
    let lines: Vec<&str> = lines
        .iter()
        .enumerate()
        .map(|(i, l)| match i {
            0 => l.as_str(),
            _ => l.get(indent..).unwrap_or(l.trim_start()),
        })
        .collect();
    lines.join("\n").trim().to_string()
}

/// A file's own doc comment, its comment markers stripped: Rust's leading
/// inner docs (`//!`, `/*! */`, `#![doc = "…"]`), a Python module's
/// docstring, Go's package comment (the comment block right above
/// `package`), Lean's `/-! … -/` module doc. Empty for the other languages,
/// whose file-top comments are licence headers as often as docs, and for a
/// file without one.
pub fn module_doc(source: &str, lang_key: &str) -> String {
    let lines = source.lines().map(|l| l.trim_end_matches('\r'));
    match lang_key {
        "rust" | "rattle" => rust_crate_doc(source, &|_| None),
        "python" => {
            // The first statement, when it is a string literal.
            let body: Vec<&str> = lines
                .skip_while(|l| {
                    let t = l.trim();
                    t.is_empty() || t.starts_with('#')
                })
                .collect();
            let text = body.join("\n");
            let text = text.trim_start_matches(['r', 'R', 'u', 'U']);
            for quote in ["\"\"\"", "'''", "\"", "'"] {
                if let Some(rest) = text.strip_prefix(quote)
                    && let Some(end) = rest.find(quote)
                {
                    return rest[..end].trim().to_string();
                }
            }
            String::new()
        }
        "go" => {
            let all: Vec<&str> = lines.collect();
            let Some(pkg) = all
                .iter()
                .position(|l| l.trim_start().starts_with("package "))
            else {
                return String::new();
            };
            let mut doc: Vec<&str> = all[..pkg]
                .iter()
                .rev()
                .map(|l| l.trim_start())
                .take_while(|l| l.starts_with("//"))
                .map(|l| {
                    let rest = &l[2..];
                    rest.strip_prefix(' ').unwrap_or(rest)
                })
                .collect();
            doc.reverse();
            doc.join("\n").trim().to_string()
        }
        "lean" => lean_module_doc(lines),
        // Blood's `///` lines at the top of the file, before its
        // `namespace`: what the file is.
        "blood" => {
            let all: Vec<&str> = lines.map(str::trim_start).collect();
            let from = all.iter().position(|t| !t.is_empty()).unwrap_or(all.len());
            let doc: Vec<&str> = all[from..]
                .iter()
                .take_while(|t| t.starts_with("///"))
                .map(|t| {
                    let rest = &t[3..];
                    rest.strip_prefix(' ').unwrap_or(rest)
                })
                .collect();
            let next = all[from + doc.len()..].iter().find(|t| !t.is_empty());
            match next.is_some_and(|t| {
                t.starts_with("namespace ")
                    || t.starts_with("Package ")
                    || t.starts_with("Workspace ")
            }) {
                true => doc.join("\n").trim().to_string(),
                false => String::new(),
            }
        }
        // Zig's `//!` lines, at the top of the file.
        "zig" => {
            let doc: Vec<&str> = lines
                .map(str::trim_start)
                .skip_while(|t| t.is_empty())
                .take_while(|t| t.starts_with("//!"))
                .map(|t| {
                    let rest = &t[3..];
                    rest.strip_prefix(' ').unwrap_or(rest)
                })
                .collect();
            doc.join("\n").trim().to_string()
        }
        // The `%%` comment run before `-module(…)` — EDoc's overview — its
        // `@doc` tag unwrapped.
        "erlang" => {
            let all: Vec<&str> = lines.collect();
            let Some(module) = all
                .iter()
                .position(|l| l.trim_start().starts_with("-module("))
            else {
                return String::new();
            };
            let mut doc: Vec<&str> = all[..module]
                .iter()
                .rev()
                .map(|l| l.trim_start())
                .take_while(|l| l.starts_with('%'))
                .map(|l| l.trim_start_matches('%').trim_start())
                .collect();
            doc.reverse();
            let doc = doc.join("\n");
            doc.trim()
                .strip_prefix("@doc")
                .unwrap_or(doc.trim())
                .trim()
                .to_string()
        }
        // Its `@moduledoc`: a heredoc (`"""`, `~S"""`), dedented, or one
        // string; `@moduledoc false` hides the module, and says nothing.
        "elixir" => elixir_moduledoc(&lines.collect::<Vec<_>>()),
        "lua" => crate::lua::module_doc(source),
        // The `///` lines on its `library` directive: a Dart library's doc.
        "dart" => {
            let all: Vec<&str> = lines.collect();
            let Some(library) = all.iter().position(|l| {
                let t = l.trim_start();
                t.starts_with("library;") || t.starts_with("library ")
            }) else {
                return String::new();
            };
            let mut doc: Vec<&str> = all[..library]
                .iter()
                .rev()
                .map(|l| l.trim_start())
                .filter(|l| !l.starts_with('@'))
                .take_while(|l| l.starts_with("///"))
                .map(|l| {
                    let rest = &l[3..];
                    rest.strip_prefix(' ').unwrap_or(rest)
                })
                .collect();
            doc.reverse();
            doc.join("\n").trim().to_string()
        }
        // A package's Javadoc: the `/** … */` on `package …;`
        // (`package-info.java`'s).
        "java" => {
            let all: Vec<&str> = lines.collect();
            let Some(package) = all
                .iter()
                .position(|l| l.trim_start().starts_with("package "))
            else {
                return String::new();
            };
            let before: Vec<&str> = all[..package]
                .iter()
                .rev()
                .skip_while(|l| l.trim().is_empty() || l.trim_start().starts_with('@'))
                .copied()
                .collect();
            match before.first().map(|l| l.trim_end()) {
                Some(last) if last.ends_with("*/") => {
                    let start = before.iter().position(|l| l.trim_start().starts_with("/*"));
                    match start {
                        Some(i) if before[i].trim_start().starts_with("/**") => {
                            let mut block: Vec<&str> = before[..=i].to_vec();
                            block.reverse();
                            block_comment_text(&block)
                        }
                        _ => String::new(),
                    }
                }
                _ => String::new(),
            }
        }
        // Doxygen's file comment: the `/** … */` (or `/*! … */`) that says
        // `@file` (`\file`), its tags taken off.
        "c" | "cpp" => {
            let all: Vec<&str> = lines.collect();
            let mut i = 0;
            while i < all.len() {
                let t = all[i].trim_start();
                if t.starts_with("/**") || t.starts_with("/*!") {
                    let end = (i..all.len())
                        .find(|&j| all[j].contains("*/"))
                        .unwrap_or(all.len() - 1);
                    let block = &all[i..=end];
                    let says_file = block.iter().any(|l| {
                        let l = l
                            .trim_start()
                            .trim_start_matches(['/', '*', '!'])
                            .trim_start();
                        l.starts_with("@file") || l.starts_with("\\file")
                    });
                    if says_file {
                        return doxygen_file_doc(&block_comment_text(block));
                    }
                    i = end + 1;
                    continue;
                }
                // Its comments come before its code.
                if !t.is_empty()
                    && !t.starts_with("//")
                    && !t.starts_with("/*")
                    && !t.starts_with('*')
                {
                    break;
                }
                i += 1;
            }
            String::new()
        }
        // The Haddock (`-- |`) before `module … where`.
        "haskell" => {
            let all: Vec<&str> = lines.collect();
            let Some(module) = all
                .iter()
                .position(|l| l.trim_start().starts_with("module "))
            else {
                return String::new();
            };
            let mut doc: Vec<&str> = all[..module]
                .iter()
                .rev()
                .map(|l| l.trim_start())
                .take_while(|l| l.starts_with("--"))
                .map(|l| l[2..].trim_start())
                .collect();
            doc.reverse();
            let doc = doc.join("\n");
            match doc.trim().strip_prefix('|') {
                Some(doc) => doc.trim().to_string(),
                None => String::new(),
            }
        }
        _ => String::new(),
    }
}

/// Lean's module doc: the first `/-! … -/` block of the file's header —
/// below the copyright (a plain `/- … -/`), the imports, `set_option`s and
/// `public section`s, as Mathlib and the standard library write it. Past
/// the first declaration, a `/-!` block heads a section, not the module.
///
/// Lean's comments nest: a doc showing code with a comment of its own
/// (`/-- Copy of a … -/` in Mathlib's `SetLike`) ends at the `-/` that
/// closes it, not at that one's — where the page was cut, an example's
/// code fence left open.
fn lean_module_doc<'a>(lines: impl Iterator<Item = &'a str>) -> String {
    let mut doc: Vec<&str> = Vec::new();
    // Inside a block comment: whether it is the doc, and how many are open.
    let mut block: Option<(bool, usize)> = None;
    // Where the comment `depth` deep in `text` closes, and how deep the
    // text leaves it open otherwise.
    let close = |text: &str, mut depth: usize| -> Result<usize, usize> {
        let b = text.as_bytes();
        let mut i = 0;
        while i + 1 < b.len() {
            match (b[i], b[i + 1]) {
                (b'/', b'-') => depth += 1,
                (b'-', b'/') => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(i);
                    }
                }
                _ => {
                    i += 1;
                    continue;
                }
            }
            i += 2;
        }
        Err(depth)
    };
    for line in lines {
        let t = line.trim();
        if let Some((is_doc, depth)) = block {
            let (text, left) = match close(t, depth) {
                Ok(end) => (&t[..end], None),
                Err(depth) => (t, Some(depth)),
            };
            if is_doc {
                doc.push(text);
            }
            match left {
                Some(depth) => block = Some((is_doc, depth)),
                None if is_doc => break,
                None => block = None,
            }
            continue;
        }
        if let Some(rest) = t.strip_prefix("/-!") {
            match close(rest, 1) {
                Ok(end) => {
                    doc.push(&rest[..end]);
                    break;
                }
                Err(depth) => {
                    doc.push(rest);
                    block = Some((true, depth));
                }
            }
        } else if let Some(rest) = t.strip_prefix("/-") {
            if let Err(depth) = close(rest, 1) {
                block = Some((false, depth));
            }
        } else if crate::lean::declares(t) {
            break;
        }
    }
    doc.join("\n").trim().to_string()
}

/// Build the documented API of one file: top-level items, with members nested
/// under their enclosing type/module by source-range containment. Returns an
/// empty list when the language has no outline.
pub fn build_file(source: &str, lang_key: &str) -> Vec<DocItem> {
    let Some((lang, source)) = crate::highlight::read_as(lang_key, source) else {
        return Vec::new();
    };
    let source = &*source;
    // A stylesheet's rules, a page's headings and a JSON file's keys are its
    // outline, not an API to document.
    if matches!(
        lang,
        Lang::Css | Lang::Scss | Lang::Less | Lang::Html | Lang::Json
    ) {
        return Vec::new();
    }
    // A SQL file's tree is read twice, for its outline and its foreign keys:
    // parsed once.
    let sql_tree = match lang {
        Lang::Sql => crate::highlight::parse(source, lang),
        _ => None,
    };
    let mut located = match &sql_tree {
        Some(tree) => crate::outline::located_in(tree, source, lang),
        None => crate::outline::extract_located(source, lang.key()),
    };
    // A document's sections and theorems are read, not used: what it gives
    // others is the commands, environments and functions it defines.
    if lang.is_document() {
        located.retain(|l| {
            let kind = l.symbol.kind.as_str();
            !crate::passages::is_passage(kind) && kind != crate::passages::kind::THEOREM
        });
    }
    // A Rust module's `pub use`s are its API too: a crate root of nothing
    // but re-exports lists them ([`crate::rustapi::link_crates`] fills in
    // what they name).
    let reexports: Vec<DocItem> = match lang {
        Lang::Rust | Lang::Rattle => crate::rustapi::reexports(source, lang)
            .iter()
            .map(crate::rustapi::reexport_item)
            .collect(),
        _ => Vec::new(),
    };
    if located.is_empty() {
        return reexports;
    }
    // Outline rows are ordered by line/name; Docs need source order even
    // within a line, with an enclosing declaration before its members.
    located.sort_by_key(|l| (l.declaration.0, std::cmp::Reverse(l.declaration.1)));
    // Docs are looked for above where each DECLARATION starts, which for a
    // GNU-style C definition is the return-type line above the name.
    let docs = crate::docs::extract_located(source, lang.key(), &located);
    let lines: Vec<&str> = source.lines().collect();

    // A flat record per symbol, in line order (outline is already sorted).
    struct Raw {
        name: String,
        kind: String,
        line: usize,
        end_line: usize,
        signature: String,
        doc: String,
        container: Option<Container>,
    }
    let raws: Vec<Raw> = located
        .iter()
        .map(|l| {
            let s = &l.symbol;
            Raw {
                name: s.name.clone(),
                // `type Item = …;` in an `impl` is a member of the impl, not
                // a type of the module: saying so keeps it out of the type
                // map and the glossary, which list the project's own types.
                kind: if lang.is_rust_like() && s.kind == "type" && l.container.is_some() {
                    ASSOCIATED_TYPE.to_string()
                } else {
                    s.kind.clone()
                },
                line: s.line,
                end_line: s.end_line,
                signature: {
                    let text = source
                        .get(l.declaration.0..l.signature_end)
                        .unwrap_or_default();
                    match lang {
                        Lang::Go => go_signature(text),
                        Lang::Latex | Lang::Typst => definition_line(source, l),
                        _ => text
                            .trim_end_matches([';', ','])
                            .split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" "),
                    }
                },
                doc: docs.get(&s.line).cloned().unwrap_or_default(),
                container: l.container,
            }
        })
        .collect();

    // Nest by containment: symbol B is a child of the closest earlier symbol A
    // whose complete byte range still encloses B's declaration. A stack of
    // open ancestors gives this in one pass.
    let n = raws.len();
    let mut parent: Vec<Option<usize>> = vec![None; n];
    let mut stack: Vec<usize> = Vec::new();
    for i in 0..n {
        while let Some(&top) = stack.last() {
            let (start, end) = located[top].declaration;
            let (child_start, child_end) = located[i].declaration;
            if start > child_start || child_start >= end || child_end > end {
                stack.pop();
            } else {
                break;
            }
        }
        // Fold past the cap rather than drop: `stack` is exactly `i`'s chain
        // of open ancestors, so `stack[d]` sits at depth `d` and attaching to
        // it puts `i` at depth `d + 1`. Past `MAX_DOC_DEPTH` we attach to the
        // deepest ancestor that still keeps `i` inside the cap, so an
        // over-deep item becomes a sibling there instead of disappearing from
        // the Docs page — losing symbols silently would be worse than the
        // unparseable frame this prevents. The index chosen is still `< i`,
        // which the bottom-up assembly below depends on, and `stack` keeps
        // every ancestor so the popping above is unaffected. The cost is that
        // a folded item's visibility is judged against its folded parent —
        // `kind_takes_members` — rather than its
        // true enclosing type, the same trade `fs_scan`'s fold makes for a
        // tree row's name.
        parent[i] = match stack.len() {
            0 => None,
            len => Some(stack[len.min(MAX_DOC_DEPTH) - 1]),
        };
        stack.push(i);
    }
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut roots: Vec<usize> = Vec::new();
    for (i, p) in parent.iter().enumerate() {
        match p {
            Some(p) => children[*p].push(i),
            None => roots.push(i),
        }
    }

    // A SQL table's references are its foreign keys, wherever in the file
    // they are declared, not the words of its body.
    let sql_refs = sql_tree
        .as_ref()
        .map(|tree| sql_references(tree, source))
        .unwrap_or_default();

    // Visibility needs the nesting, so it is decided here rather than with the
    // rest of each record: in the C-family languages a top-level declaration
    // and a class member follow OPPOSITE defaults, and judging both by the
    // member rule published every unexported top-level helper as public API.
    let exported = reexported_names(source, lang);
    // A Python module that says what it exports (`__all__`) is taken at its
    // word for its own names: the listed ones, and only those.
    let python_all = (lang == Lang::Python).then(|| python_all(source)).flatten();

    let lean_publics = match lang {
        Lang::Lean => crate::lean::module_publics(source),
        _ => None,
    };
    // An Erlang module's `-export` and a Haskell module's export list say
    // what the module gives others, file-wide, not at each declaration.
    let module_exports = ModuleExports::of(source, lang);
    // A Swift file that says `public` of anything is a library's.
    let swift_library = lang == Lang::Swift && crate::swift::is_library_file(source);
    // In index order, so a parent's verdict exists before its members'.
    let mut public: Vec<bool> = vec![false; n];
    for i in 0..n {
        // "Has a parent" is NOT "is a member". Nesting here is pure
        // source-range containment, so a function declared inside another
        // function has a parent too — and judging it by the member rule
        // ("public unless marked private") published every local helper of
        // an exported function as public API. Only a type-like enclosing
        // symbol makes its children members.
        let member_of = parent[i].filter(|&p| kind_takes_members(&raws[p].kind));
        // Declared in a function's body, it is that function's local, never
        // API — whatever its name says: Python and Dart judge visibility by
        // the name alone, and published every nested helper.
        let local =
            parent[i].is_some_and(|p| matches!(raws[p].kind.as_str(), "function" | "method"));
        public[i] = match (lang, raws[i].container) {
            _ if local => false,
            // A trait's methods carry no `pub`: they are exactly as public as
            // the trait, which is what the member rule below cannot see.
            (Lang::Rust | Lang::Rattle, Some(Container::Trait)) => {
                member_of.is_none_or(|p| public[p])
            }
            // A trait implementation's methods are reachable wherever the
            // type is — they are its API through the trait, `pub` or not.
            (Lang::Rust | Lang::Rattle, Some(Container::TraitImpl)) => true,
            // C++ access is section-based, so a member's own declaration line
            // says nothing about it; its type's `public:`/`private:` labels do.
            (Lang::Cpp, _) if member_of.is_some() => located[i].cpp_public.unwrap_or(true),
            // A Solidity member by what declares it: a library's, a
            // struct's, a contract's ([`crate::solidity::is_public`]).
            (Lang::Solidity, _) => crate::solidity::is_public(
                &raws[i].signature,
                member_of.map(|p| raws[p].kind.as_str()),
            ),
            // Swift: as its type is, and as its file is a library's or an
            // app's (`crate::swift::is_public`).
            (Lang::Swift, _) => crate::swift::is_public(
                &raws[i].signature,
                &raws[i].kind,
                parent[i].map(|p| (raws[p].kind.as_str(), raws[p].signature.as_str(), public[p])),
                swift_library,
            ),
            (Lang::Python, _) if parent[i].is_none() && python_all.is_some() => python_all
                .as_ref()
                .is_some_and(|all| all.contains(raws[i].name.as_str())),
            // What a Blood enum, trait, service or layer holds says
            // nothing of its own: it is no more public than a `priv` one.
            (Lang::Blood, _) if parent[i].is_some_and(|p| !public[p]) => false,
            // An enum's variants, and the fields of a variant, carry no
            // `pub`: they are as public as the enum.
            (Lang::Rust | Lang::Rattle, _)
                if raws[i].kind == "variant"
                    || (raws[i].kind == "field"
                        && parent[i].is_some_and(|p| raws[p].kind == "variant")) =>
            {
                parent[i].is_none_or(|p| public[p])
            }
            _ => {
                is_public(&raws[i].signature, &raws[i].name, lang, member_of.is_some())
                    || (parent[i].is_none() && exported.contains(raws[i].name.as_str()))
            }
        };
        if let Some(exports) = &module_exports
            && !local
        {
            let owner = member_of.map(|p| (raws[p].name.as_str(), public[p]));
            public[i] = exports.allows(&raws[i].name, &raws[i].kind, owner);
        }
        // Lean's module system: in a file that is a `module`, a declaration
        // is public only marked so or in a `public section`.
        if let Some(publics) = &lean_publics
            && public[i]
        {
            let marked = before_name(&raws[i].signature, &raws[i].name)
                .split_whitespace()
                .any(|w| w == "public");
            let at = located[i].declaration.0;
            public[i] = marked || publics.iter().any(|r| r.contains(&at));
        }
        // What rustdoc reads off an item's attributes: `#[doc(hidden)]`
        // leaves it out however `pub` it is; `#[macro_export]` exports a
        // `macro_rules!`, which has no `pub` to say so.
        if lang.is_rust_like() {
            let attrs = crate::rustapi::attrs_above(&lines, raws[i].line);
            if attrs.hidden {
                public[i] = false;
            } else if attrs.macro_export && raws[i].kind == "macro" {
                public[i] = true;
            }
        }
    }

    // Assemble bottom-up rather than recursively: the nesting depth is the
    // source's, over a file the repository controls, and a recursive build
    // would overflow the stack on a deeply nested one. The containment pass
    // above pushes in increasing order, so every child's index is greater
    // than its parent's — walking indices downwards therefore always finds a
    // node's children already built.
    let mut built: Vec<Option<DocItem>> = vec![None; n];
    for i in (0..n).rev() {
        let kids = children[i]
            .iter()
            .filter_map(|&c| built[c].take())
            .collect();
        let r = &raws[i];
        let spans: Vec<(usize, usize)> = children[i]
            .iter()
            .map(|&c| located[c].body.unwrap_or((raws[c].line, raws[c].end_line)))
            .collect();
        let mut refs = if lang == Lang::Sql {
            match r.kind.as_str() {
                "table" | "view" => sql_refs.get(&r.name).cloned().unwrap_or_default(),
                _ => Vec::new(),
            }
        } else if kind_takes_members(&r.kind) && r.kind != "module" {
            let member_signatures: Vec<&str> = children[i]
                .iter()
                .map(|&c| raws[c].signature.as_str())
                .collect();
            type_refs(
                &lines,
                lang,
                &r.name,
                &r.signature,
                located[i].body,
                &spans,
                &member_signatures,
            )
        } else {
            Vec::new()
        };
        // An Elixir `defimpl Priced, for: Order`: the protocol, then what
        // it is implemented for.
        if lang == Lang::Elixir && r.kind == "impl" {
            refs = elixir_type_words(&r.signature)
                .into_iter()
                .take(MAX_TYPE_REFS)
                .map(str::to_string)
                .collect();
        }
        if matches!(lang, Lang::Ruby | Lang::Elixir)
            && matches!(r.kind.as_str(), "class" | "module")
        {
            let marks = body_marks(&lines, lang, located[i].body, &spans);
            refs.extend(
                marks
                    .into_iter()
                    .take(MAX_TYPE_REFS.saturating_sub(refs.len())),
            );
        }
        built[i] = Some(DocItem {
            name: r.name.clone(),
            kind: r.kind.clone(),
            signature: r.signature.clone(),
            doc: r.doc.clone(),
            line: r.line,
            public: public[i],
            children: kids,
            refs,
        });
    }
    let mut items: Vec<DocItem> = roots.iter().filter_map(|&i| built[i].take()).collect();
    if lang == Lang::Elixir {
        let aliases = elixir_aliases(&lines);
        if !aliases.is_empty() {
            expand_elixir_refs(&mut items, &aliases);
        }
    }
    // A Lua table's functions are written apart from it.
    if lang == Lang::Lua {
        items = crate::lua::nest_members(items, &located, source);
    }
    match lang {
        Lang::Rust | Lang::Rattle => {
            let blocks = crate::outline::rust_impl_blocks_in(source, lang);
            let mut items = nest_rust_impls(items, &blocks);
            // In source order with the rest (stable: an item before a
            // re-export written on its line).
            items.extend(reexports);
            items.sort_by_key(|i| i.line);
            items
        }
        _ => items,
    }
}

/// A Rust file's items with each `impl` block's members (its methods,
/// associated types and constants) under the type it implements, as rustdoc
/// lists them — `Point`'s `new` and its `Display` `fmt` under `Point` — when
/// that type is the file's own; listed at the top, they were nobody's: two
/// `new`s read as one name twice. A type of another file keeps its members
/// where they are.
fn nest_rust_impls(items: Vec<DocItem>, blocks: &[crate::outline::ImplBlock]) -> Vec<DocItem> {
    if blocks.is_empty() {
        return items;
    }
    // The type an impl is for: `Display for Point` → `Point`, `Stack<T>` →
    // `Stack`.
    let type_of = |label: &str| -> String {
        let ty = label.rsplit_once(" for ").map_or(label, |(_, ty)| ty);
        let ty = ty.trim_start_matches(['&', '!']).trim_start_matches("mut ");
        ty.split(['<', ' ']).next().unwrap_or(ty).to_string()
    };
    let types: HashMap<String, usize> = items
        .iter()
        .enumerate()
        .filter(|(_, i)| {
            matches!(
                i.kind.as_str(),
                "struct" | "enum" | "union" | "type" | "trait"
            )
        })
        .map(|(n, i)| (i.name.clone(), n))
        .collect();
    let owner = |item: &DocItem| -> Option<usize> {
        let block = blocks
            .iter()
            .filter(|b| b.line < item.line && item.line <= b.end_line)
            .min_by_key(|b| b.end_line - b.line)?;
        types.get(&type_of(&block.label)).copied()
    };
    let mut slots: Vec<Option<DocItem>> = items.into_iter().map(Some).collect();
    for n in 0..slots.len() {
        let Some(to) = slots[n].as_ref().and_then(owner).filter(|&to| to != n) else {
            continue;
        };
        if let Some(member) = slots[n].take()
            && let Some(ty) = slots[to].as_mut()
        {
            ty.children.push(member);
        }
    }
    slots.into_iter().flatten().collect()
}

/// Most syntax nodes [`sql_references`] visits: a schema dump of tens of
/// thousands of statements is a few million nodes, and a file past that is
/// not a schema anyone reads.
const MAX_SQL_NODES: usize = 4_000_000;

/// What each table and view of a SQL file names, for the type map, by the
/// table or view's name: a table, the tables its foreign keys reference —
/// in its own `CREATE TABLE` and in the file's `ALTER TABLE … ADD …
/// REFERENCES` (pg_dump writes every foreign key that way); a view, the
/// tables and views it selects from. In order of first sighting, without
/// repeats, capped at [`MAX_TYPE_REFS`].
fn sql_references(tree: &Tree, source: &str) -> HashMap<String, Vec<String>> {
    /// A node, with what the walk knows of where it sits — carried, as
    /// tree-sitter finds a node's parent and siblings by walking down from
    /// the root, at a cost of the depth per call.
    struct At<'t> {
        node: Node<'t>,
        /// The statement it is in, and the table or view that statement is
        /// for: the first object it names.
        owner: Option<(&'static str, Node<'t>)>,
        /// Its parent's kind.
        parent: &'static str,
        /// The kind of the named node before it, under the same parent.
        before: &'static str,
    }
    let mut refs: HashMap<String, Vec<String>> = HashMap::new();
    let text = |n: Node| source.get(n.byte_range()).unwrap_or_default();
    let name_of = |reference: Node| {
        reference
            .child_by_field_name("name")
            .map(|n| unquote_sql(text(n)).to_string())
    };
    // An explicit stack: the nesting is the file's.
    let mut stack = vec![At {
        node: tree.root_node(),
        owner: None,
        parent: "",
        before: "",
    }];
    let mut visited = 0;
    while let Some(at) = stack.pop() {
        visited += 1;
        if visited > MAX_SQL_NODES {
            break;
        }
        let node = at.node;
        if node.kind() == "object_reference" {
            let foreign_key = at.before == "keyword_references";
            let selected = at.parent == "relation";
            if (foreign_key || selected)
                && let Some((statement, owner)) = at.owner
                && owner != node
                && (foreign_key == matches!(statement, "create_table" | "alter_table"))
                && let (Some(owner), Some(target)) = (name_of(owner), name_of(node))
                && owner != target
            {
                let list = refs.entry(owner).or_default();
                if list.len() < MAX_TYPE_REFS && !list.contains(&target) {
                    list.push(target);
                }
            }
            continue;
        }
        let owner = match node.kind() {
            kind
            @ ("create_table" | "alter_table" | "create_view" | "create_materialized_view") => {
                let mut cursor = node.walk();
                node.named_children(&mut cursor)
                    .find(|c| c.kind() == "object_reference")
                    .map(|named| (kind, named))
            }
            _ => at.owner,
        };
        let mut cursor = node.walk();
        let mut before = "";
        let mut children = Vec::new();
        for child in node.children(&mut cursor) {
            children.push(At {
                node: child,
                owner,
                parent: node.kind(),
                before,
            });
            if child.is_named() {
                before = child.kind();
            }
        }
        // Last child first onto the stack, so the walk is in source order.
        stack.extend(children.into_iter().rev());
    }
    refs
}

/// A SQL identifier without the quotes that let it hold any character:
/// `"Users"`, `` `orders` ``, `[Order Details]`.
pub(crate) fn unquote_sql(name: &str) -> &str {
    let quoted = |open: char, close: char| {
        name.len() >= 2 && name.starts_with(open) && name.ends_with(close)
    };
    if quoted('"', '"') || quoted('`', '`') || quoted('[', ']') {
        &name[1..name.len() - 1]
    } else {
        name
    }
}

/// Identifiers a type names at most (see [`type_refs`]).
pub const MAX_TYPE_REFS: usize = 400;

/// Prefix of a ref that names a base the type's body gives it, where its
/// declaration cannot: a Ruby `include Priced` (`extend`, `prepend`), an
/// Elixir `@behaviour Shop.Runner`. No identifier holds a `:` so.
pub const BASE_REF: &str = "base:";

/// Prefix of a ref that says what an Elixir module is by what its body
/// holds, its keyword being `defmodule` whatever it is: `is:struct` (a
/// `defstruct`, an exception, an Ecto schema), `is:behaviour` (a
/// `@callback`).
pub const FACT_REF: &str = "is:";

/// What a Ruby class's or module's body, or an Elixir module's, says of the
/// type besides its members ([`BASE_REF`], [`FACT_REF`]), and the types an
/// Ecto schema's fields are of — read from the body's own lines, its
/// members' spans (`member_spans`, as [`type_refs`] takes them) cut out.
fn body_marks(
    lines: &[&str],
    lang: Lang,
    body: Option<(usize, usize)>,
    member_spans: &[(usize, usize)],
) -> Vec<String> {
    let Some((first, last)) = body else {
        return Vec::new();
    };
    let mut spans = member_spans.to_vec();
    spans.sort_unstable();
    let (mut next, mut covered_to) = (0, 0);
    let mut marks: Vec<String> = Vec::new();
    let mut mark = |said: String| {
        if marks.len() < MAX_TYPE_REFS && !marks.contains(&said) {
            marks.push(said);
        }
    };
    for line1 in first.max(1)..=last.min(lines.len()) {
        crate::outline::work::add(1);
        while let Some(&(_, end)) = spans.get(next).filter(|s| s.0 <= line1) {
            covered_to = covered_to.max(end);
            next += 1;
        }
        if line1 <= covered_to {
            continue;
        }
        let line = lines[line1 - 1].trim();
        let after = |keywords: &[&str]| keywords.iter().find_map(|k| line.strip_prefix(k));
        match lang {
            Lang::Ruby => {
                let Some(mixed) = after(&["include ", "extend ", "prepend "]) else {
                    continue;
                };
                for name in mixed.split(',').map(str::trim) {
                    let constant = name.starts_with(|c: char| c.is_ascii_uppercase())
                        && name
                            .chars()
                            .all(|c| c.is_alphanumeric() || matches!(c, '_' | ':'));
                    if constant {
                        mark(format!("{BASE_REF}{name}"));
                    }
                }
            }
            Lang::Elixir => {
                if after(&["defstruct", "defexception", "schema ", "embedded_schema "]).is_some() {
                    mark(format!("{FACT_REF}struct"));
                } else if after(&["@callback ", "@macrocallback "]).is_some() {
                    mark(format!("{FACT_REF}behaviour"));
                } else if let Some(behaviour) = after(&["@behaviour "]) {
                    mark(format!("{BASE_REF}{}", behaviour.trim()));
                } else if after(&[
                    "field ",
                    "belongs_to ",
                    "has_one ",
                    "has_many ",
                    "many_to_many ",
                    "embeds_one ",
                    "embeds_many ",
                ])
                .is_some()
                {
                    for word in elixir_type_words(line) {
                        mark(word.to_string());
                    }
                }
            }
            _ => {}
        }
    }
    marks
}

/// What each `alias` of an Elixir file lets it call a module: `alias
/// Shop.Line` makes `Line` it, `alias Shop.{Line, Order}` both, `alias
/// Shop.Pricing, as: P` makes `P` it. The file's, whichever module of it
/// wrote the alias.
fn elixir_aliases(lines: &[&str]) -> HashMap<String, String> {
    let mut aliases = HashMap::new();
    let last = |name: &str| name.rsplit('.').next().unwrap_or(name).to_string();
    for line in lines {
        let Some(rest) = line.trim().strip_prefix("alias ") else {
            continue;
        };
        let rest = rest.split('#').next().unwrap_or(rest).trim();
        if let Some((base, group)) = rest.split_once(".{") {
            for member in group.trim_end_matches('}').split(',').map(str::trim) {
                if !member.is_empty() {
                    aliases.insert(last(member), format!("{}.{member}", base.trim()));
                }
            }
            continue;
        }
        let (module, options) = rest.split_once(',').unwrap_or((rest, ""));
        let module = module.trim();
        let short = options
            .split_once("as:")
            .map(|(_, name)| name.trim().to_string())
            .unwrap_or_else(|| last(module));
        if !module.is_empty() && !short.is_empty() {
            aliases.insert(short, module.to_string());
        }
    }
    aliases
}

/// Every ref of `items`, and of what they hold, by its module's full name:
/// an alias read back to what it stands for (`Line` to `Shop.Line`, `P.Tax`
/// to `Shop.Pricing.Tax`).
fn expand_elixir_refs(items: &mut [DocItem], aliases: &HashMap<String, String>) {
    let mut stack: Vec<&mut DocItem> = items.iter_mut().collect();
    while let Some(item) = stack.pop() {
        for written in &mut item.refs {
            let (mark, name) = match written.strip_prefix(BASE_REF) {
                Some(name) => (BASE_REF, name),
                None => ("", written.as_str()),
            };
            let (first, rest) = match name.split_once('.') {
                Some((first, rest)) => (first, Some(rest)),
                None => (name, None),
            };
            let Some(full) = aliases.get(first) else {
                continue;
            };
            *written = match rest {
                Some(rest) => format!("{mark}{full}.{rest}"),
                None => format!("{mark}{full}"),
            };
        }
        stack.extend(item.children.iter_mut());
    }
}

/// The identifiers a type's declaration, own members and member signatures
/// name — what the type map resolves against the project's types. Read from
/// the text: the declaration `signature`; the type's `body` lines with each
/// member's span (`member_spans`, 1-based inclusive) cut out, which leaves
/// the fields, variants, constants and nested declarations; and each
/// member's `signature` (a method's parameters and return type). Words a
/// language spells its syntax with are left out, as is the type's own name
/// and `Self`. In order of first sighting, without repeats, capped at
/// [`MAX_TYPE_REFS`].
fn type_refs(
    lines: &[&str],
    lang: Lang,
    own_name: &str,
    signature: &str,
    body: Option<(usize, usize)>,
    member_spans: &[(usize, usize)],
    member_signatures: &[&str],
) -> Vec<String> {
    let mut refs: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut take = |text: &str| {
        for word in type_words(text, Some(lang)) {
            if refs.len() >= MAX_TYPE_REFS {
                return;
            }
            if word == own_name || is_syntax_word(word) || seen.contains(word) {
                continue;
            }
            seen.insert(word.to_string());
            refs.push(word.to_string());
        }
    };
    take(signature);
    if let Some((first, last)) = body {
        // The body's lines alone, its members' spans walked alongside them:
        // read from the file's every line for each type, each line checked
        // against every member, a file of many types — or a type of many
        // members — took time quadratic in its size.
        let mut spans = member_spans.to_vec();
        spans.sort_unstable();
        let (mut next, mut covered_to) = (0, 0);
        for line1 in first.max(1)..=last.min(lines.len()) {
            crate::outline::work::add(1);
            while let Some(&(_, end)) = spans.get(next).filter(|s| s.0 <= line1) {
                covered_to = covered_to.max(end);
                next += 1;
            }
            if line1 > covered_to {
                take(lines[line1 - 1]);
            }
        }
    }
    for member in member_signatures {
        take(member);
    }
    refs
}

/// The identifier-shaped words of `text` (`[A-Za-z_][A-Za-z0-9_]*`) that can
/// name a type, in order: `//` and `#` comments are cut first, and a word is
/// left out when what follows or precedes it says it is not a type — a
/// field or parameter name (`name: Type`; a `::` path is not that), a call
/// or a tuple variant (`name(`), a member of a value (`).name`, `].name`).
/// A name after a name and a dot stays: it is a type named through its
/// package or module as often as a member — Go's `model.Order`, Haskell's
/// `Model.Order`, Python's `models.Order`, a TypeScript namespace's — and
/// left out, a Go struct drew no arrow to any type of another package. A
/// Java or Go field's name (`Type name;`, `name Type`) cannot be told apart
/// this way and stays too; the type map resolves every word against the
/// project's types, so it costs nothing but bytes. Public for the type
/// map, which reads a member's signature as a type's `refs` were read:
/// which of a type's members names another is what its edge to it goes
/// through.
pub fn identifiers(text: &str) -> Vec<&str> {
    let code = text.split_once("//").map_or(text, |(code, _)| code);
    let code = code.split_once('#').map_or(code, |(code, _)| code);
    let bytes = code.as_bytes();
    let mut words = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if !(c.is_ascii_alphabetic() || c == '_') {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && ((bytes[i] as char).is_ascii_alphanumeric() || bytes[i] == b'_') {
            i += 1;
        }
        let word = &code[start..i];
        let before = code[..start]
            .bytes()
            .rev()
            .find(|b| !b.is_ascii_whitespace());
        let after = code[i..].bytes().find(|b| !b.is_ascii_whitespace());
        let field_colon = after == Some(b':') && !code[i..].trim_start().starts_with("::");
        let called = after == Some(b'(');
        // (The dot is the last thing before the word that is no space;
        // what it follows is the byte before it.)
        let member = before == Some(b'.')
            && !code[..start]
                .trim_end()
                .strip_suffix('.')
                .and_then(|qualifier| qualifier.bytes().next_back())
                .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_');
        if !(field_colon || called || member) {
            words.push(word);
        }
    }
    words
}

/// The words of `text` that can name a type as `lang` writes one:
/// [`identifiers`], but for Erlang ([`erlang_type_words`]).
pub fn type_words(text: &str, lang: Option<Lang>) -> Vec<&str> {
    match lang {
        Some(Lang::Erlang) => erlang_type_words(text),
        Some(Lang::Elixir) => elixir_type_words(text),
        _ => identifiers(text),
    }
}

/// The modules an Elixir declaration names, each whole (`Shop.User` of
/// `Shop.User.t()`, `Line` of `[Line.t()]`): a type is its module's, and a
/// module's name is its capitalised parts — the `t` after them is the
/// type's own name there, the same in every module.
fn elixir_type_words(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let part = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut words = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let starts = bytes[i].is_ascii_uppercase()
            && !(i > 0 && (part(bytes[i - 1]) || matches!(bytes[i - 1], b'.' | b':')));
        if !starts {
            i += 1;
            continue;
        }
        let start = i;
        loop {
            while i < bytes.len() && part(bytes[i]) {
                i += 1;
            }
            let more = bytes.get(i) == Some(&b'.')
                && bytes.get(i + 1).is_some_and(|b| b.is_ascii_uppercase());
            if !more {
                break;
            }
            i += 1;
        }
        words.push(&text[start..i]);
    }
    words
}

/// The names an Erlang declaration gives types by: a record's (`#line{}`)
/// and a type's, applied (`line_ref()`, the `user` of `shop_user:user()`).
/// Where another language's type is a bare word, Erlang's is one of these
/// two — a bare word is an atom or a field's name, and `#` no comment. `%`
/// comments are cut.
fn erlang_type_words(text: &str) -> Vec<&str> {
    let code = text.split_once('%').map_or(text, |(code, _)| code);
    let bytes = code.as_bytes();
    let mut words = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if !(bytes[i].is_ascii_alphabetic() || bytes[i] == b'_') {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len()
            && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'_' | b'@'))
        {
            i += 1;
        }
        let record = start > 0 && bytes[start - 1] == b'#';
        let applied = code[i..].trim_start().starts_with('(');
        if record || applied {
            words.push(&code[start..i]);
        }
    }
    words
}

/// Words that are a language's syntax or its primitive types, not a type of
/// the project: never a reference worth resolving.
fn is_syntax_word(word: &str) -> bool {
    const WORDS: &[&str] = &[
        "abstract",
        "and",
        "as",
        "async",
        "await",
        "bool",
        "boolean",
        "break",
        "byte",
        "case",
        "catch",
        "char",
        "class",
        "const",
        "constexpr",
        "continue",
        "crate",
        "def",
        "default",
        "del",
        "do",
        "double",
        "dyn",
        "elif",
        "else",
        "enum",
        "export",
        "extends",
        "extern",
        "false",
        "final",
        "finally",
        "float",
        "fn",
        "for",
        "from",
        "func",
        "function",
        "get",
        "global",
        "if",
        "impl",
        "implements",
        "import",
        "in",
        "inline",
        "instanceof",
        "int",
        "interface",
        "internal",
        "is",
        "lambda",
        "let",
        "long",
        "loop",
        "match",
        "mod",
        "mut",
        "namespace",
        "new",
        "nonlocal",
        "not",
        "null",
        "number",
        "object",
        "of",
        "operator",
        "or",
        "override",
        "package",
        "pass",
        "private",
        "protected",
        "pub",
        "public",
        "raise",
        "readonly",
        "ref",
        "return",
        "self",
        "Self",
        "set",
        "short",
        "static",
        "str",
        "string",
        "struct",
        "super",
        "switch",
        "template",
        "this",
        "throw",
        "throws",
        "trait",
        "true",
        "try",
        "type",
        "typedef",
        "typename",
        "union",
        "unsafe",
        "unsigned",
        "use",
        "using",
        "var",
        "virtual",
        "void",
        "volatile",
        "where",
        "while",
        "with",
        "yield",
        "i8",
        "i16",
        "i32",
        "i64",
        "i128",
        "isize",
        "u8",
        "u16",
        "u32",
        "u64",
        "u128",
        "usize",
        "f32",
        "f64",
        "None",
        "True",
        "False",
        "undefined",
        "any",
        "never",
        "unknown",
        "int8",
        "int16",
        "int32",
        "int64",
        "uint8",
        "uint16",
        "uint32",
        "uint64",
        "float32",
        "float64",
        "rune",
        "error",
        "nil",
        "map",
        "chan",
        "go",
        "range",
        "select",
        "defer",
        "fallthrough",
        "goto",
        "then",
    ];
    WORDS.contains(&word)
}

/// The declaration text for the item at `line1` (1-based): see
/// [`signature_from`].
#[cfg(test)]
fn signature(lines: &[&str], line1: usize) -> String {
    signature_from(lines, line1, line1)
}

/// The declaration text starting at 1-based `from`: join lines until the body
/// opens (`{`/`;`) or the signature looks complete (balanced parens and not
/// obviously continued), so multi-line signatures are captured but bodies are
/// not. Never stops before 1-based `through` — the name's line — so a
/// declaration that starts above its name (`static int` / `foo(void)`, a
/// `template <…>` line) keeps both halves.
#[cfg(test)]
fn signature_from(lines: &[&str], from: usize, through: usize) -> String {
    let start = from.saturating_sub(1);
    let must_reach = through.saturating_sub(1);
    let mut acc = String::new();
    let mut depth: i32 = 0;
    for (i, l) in lines
        .iter()
        .enumerate()
        .skip(start)
        .take(8 + must_reach.saturating_sub(start))
    {
        let cut = l.find(['{', ';']);
        let seg = match cut {
            Some(i) => &l[..i],
            None => l,
        };
        for c in seg.chars() {
            match c {
                '(' | '[' | '<' => depth += 1,
                ')' | ']' | '>' => depth -= 1,
                _ => {}
            }
        }
        if !acc.is_empty() {
            acc.push(' ');
        }
        acc.push_str(seg.trim());
        if cut.is_some() {
            break;
        }
        let t = seg.trim_end();
        if i >= must_reach && depth <= 0 && !t.is_empty() && !t.ends_with(',') && !t.ends_with('(')
        {
            break;
        }
    }
    acc.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether a symbol of this kind gives its children the visibility defaults of
/// MEMBERS. Anything else — a function, a method, a field — encloses locals,
/// which are never part of the API.
fn kind_takes_members(kind: &str) -> bool {
    matches!(
        kind,
        "class"
            | "interface"
            | "enum"
            | "struct"
            | "trait"
            | "mixin"
            | "module"
            | "type"
            | "union"
            | "table"
            | "inductive"
    )
}

/// How a command or a function of a document is defined, in one line: all of
/// it where that is a line — what it stands for says the most of it — else
/// its name and what it takes, and not how what it stands for begins.
fn definition_line(source: &str, item: &crate::outline::Located) -> String {
    let (start, end) = item.declaration;
    let in_a_line = item.symbol.line == item.symbol.end_line && end - start <= MOST_IN_A_LINE;
    let shown = if in_a_line { end } else { item.signature_end };
    let text = source.get(start..shown).unwrap_or_default();
    let text = match in_a_line {
        true => text,
        false => text.trim_end_matches(['{', '=', '%', ' ', '\n']),
    };
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The longest definition shown whole, in bytes.
const MOST_IN_A_LINE: usize = 160;

/// `decl` without a leading `template <…>` clause (balanced angle brackets).
fn without_template_clause(decl: &str) -> &str {
    let d = decl.trim_start();
    let Some(rest) = d.strip_prefix("template") else {
        return d;
    };
    let rest = rest.trim_start();
    if !rest.starts_with('<') {
        return d;
    }
    let mut depth = 0i32;
    for (i, c) in rest.char_indices() {
        match c {
            '<' => depth += 1,
            '>' => {
                depth -= 1;
                if depth == 0 {
                    return rest[i + 1..].trim_start();
                }
            }
            _ => {}
        }
    }
    d
}

/// Longest export statement accumulated across lines. A real `export { … }`
/// clause or `module.exports = { … }` object is a few hundred lines at most;
/// past this the statement is taken as it stands.
const MAX_EXPORT_LINES: usize = 10_000;
const MAX_EXPORT_BYTES: usize = 256 * 1024;

/// A statement being accumulated across lines until its braces balance.
struct PendingExport {
    text: String,
    /// `{` minus `}` so far, kept as a running count: re-counting the whole
    /// accumulated text on every line was quadratic in the statement's length.
    depth: i64,
    lines: usize,
    /// Whether an unbalanced `{` in this statement opens something that still
    /// names exports on later lines (decided once, from the statement's head).
    continues: bool,
}

/// The names a Python module's `__all__` lists — what `from m import *`
/// brings in, and the module's API by its own word — when it lists them
/// as written strings (`__all__ = ["a", "b"]`, a tuple, `+=`, `.extend`
/// or `.append` more, over as many lines as it takes). `None` without one,
/// or with one computed (`[f.__name__ for f in …]`, `[n for n in dir() if
/// not n.startswith('_')]`): there the names say nothing — the `'_'` it
/// tests for was taken for the one name listed, and every item of the
/// module hidden — and the underscore rule stands.
fn python_all(source: &str) -> Option<HashSet<String>> {
    let mut names = HashSet::new();
    let mut listed = false;
    let mut lines = source.lines();
    while let Some(line) = lines.next() {
        // At the module's top level only, as `__all__` means there.
        let Some(rest) = line.strip_prefix("__all__") else {
            continue;
        };
        // `__all__.extend([...])` and `__all__.append("x")` add to it, as
        // `+=` does.
        let added = [".extend", ".append"]
            .iter()
            .find_map(|call| rest.trim_start().strip_prefix(call))
            .filter(|arg| arg.trim_start().starts_with('('));
        let Some((target, value)) = added.map(|arg| ("+", arg)).or_else(|| rest.split_once('='))
        else {
            continue;
        };
        let target = target.trim();
        if !(target.is_empty() || target == "+" || target.starts_with(':')) {
            continue;
        }
        // The whole value: until its brackets close, a few hundred lines at most.
        let mut text = value.to_string();
        let open = |t: &str| {
            t.chars().filter(|c| matches!(c, '[' | '(')).count() as isize
                - t.chars().filter(|c| matches!(c, ']' | ')')).count() as isize
        };
        let mut depth = open(&text);
        let mut more = 0;
        while depth > 0 && more < 500 {
            let Some(next) = lines.next() else { break };
            text.push('\n');
            text.push_str(next);
            depth += open(next);
            more += 1;
        }
        let before = names.len();
        let mut chars = text.chars();
        while let Some(c) = chars.next() {
            if c == '#' {
                // A comment runs to its line's end.
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
                continue;
            }
            if c == '"' || c == '\'' {
                let name: String = chars.by_ref().take_while(|&d| d != c).collect();
                if !name.is_empty() {
                    names.insert(name);
                }
                continue;
            }
            // Outside its strings, a list as written holds only brackets,
            // commas and `+`: anything else computes it.
            if !(c.is_whitespace() || matches!(c, '[' | ']' | '(' | ')' | ',' | '+' | '\\')) {
                return None;
            }
        }
        let empty = matches!(text.split('#').next().unwrap_or("").trim(), "[]" | "()");
        if names.len() > before || empty {
            listed = true;
        } else {
            // Computed: what it lists cannot be read here.
            return None;
        }
    }
    listed.then_some(names)
}

/// Names a JS/TS file exports through a separate statement rather than an
/// `export` keyword on the declaration itself (`export { a, b as c }`,
/// `export default a`, `module.exports = { a }`, `exports.a = a`). Without
/// these, requiring `export` on the declaration line would hide a genuinely
/// public API — the opposite mistake from treating every top-level helper as
/// public.
fn reexported_names(source: &str, lang: Lang) -> HashSet<String> {
    let mut out = HashSet::new();
    if !matches!(lang, Lang::TypeScript | Lang::Tsx | Lang::JavaScript) {
        return out;
    }
    // An `export { … }` clause or a `module.exports = { … }` object may span
    // lines, so accumulate until its braces balance. Only those two shapes:
    // accumulating any unbalanced line swallowed the BODY of
    // `module.exports = function () {` and published every local inside it.
    let mut pending: Option<PendingExport> = None;
    for line in source.lines() {
        let t = line.trim();
        match pending.as_mut() {
            Some(p) => {
                p.text.push(' ');
                p.text.push_str(t);
                p.depth += brace_delta(t);
                p.lines += 1;
            }
            None if opens_export_statement(t) => {
                pending = Some(PendingExport {
                    text: t.to_string(),
                    depth: brace_delta(t),
                    lines: 1,
                    continues: continues_onto_later_lines(t),
                });
            }
            None => continue,
        }
        let still_open = pending.as_ref().is_some_and(|p| {
            p.depth > 0
                && p.continues
                && p.lines < MAX_EXPORT_LINES
                && p.text.len() < MAX_EXPORT_BYTES
        });
        if still_open {
            continue;
        }
        if let Some(p) = pending.take() {
            collect_exported_names(&p.text, &mut out);
        }
    }
    // A file that ends inside the statement (a syntax error, or a truncated
    // read) still names what it names so far — dropping it hid the whole list.
    if let Some(p) = pending {
        collect_exported_names(&p.text, &mut out);
    }
    out
}

fn brace_delta(t: &str) -> i64 {
    crate::outline::work::add(t.len());
    t.matches('{').count() as i64 - t.matches('}').count() as i64
}

/// Whether this line starts a statement that can name exports.
fn opens_export_statement(t: &str) -> bool {
    t.starts_with("export {")
        || t.starts_with("export type {")
        || t.starts_with("export default ")
        || t.starts_with("exports.")
        || t.starts_with("module.exports")
}

/// Whether an unbalanced `{` in this statement opens something that still
/// names exports on later lines. An export clause always does; a CommonJS
/// assignment does only in its object form. Treating every unbalanced line as
/// continuable swallowed the BODY of `module.exports = function () {` and
/// published every local declared inside it.
fn continues_onto_later_lines(statement: &str) -> bool {
    statement.starts_with("export {")
        || statement.starts_with("export type {")
        || statement
            .split_once('=')
            .is_some_and(|(_, rhs)| rhs.trim_start().starts_with('{'))
}

/// Add every LOCAL declaration `statement` publishes to `out`.
fn collect_exported_names(statement: &str, out: &mut HashSet<String>) {
    // CommonJS first: `exports.a = b` also starts with "export".
    if statement.starts_with("module.exports") || statement.starts_with("exports.") {
        collect_commonjs_names(statement, out);
        return;
    }
    if let Some(rest) = statement.strip_prefix("export default ") {
        // `export default function f` carries the keyword on the declaration,
        // where `is_public` already sees it; only the bare-identifier form
        // needs naming here.
        let name = rest.trim().trim_end_matches(';').trim();
        if is_plain_ident(name) {
            out.insert(name.to_string());
        }
        return;
    }
    // `export { … }`. `export { a } from "./dep"` re-exports somebody ELSE's
    // names. A local declaration that happens to share one is not exported by
    // it, and neither is a local named after a path segment of the specifier.
    let Some(open) = statement.find('{') else {
        return;
    };
    // No closing brace: the file ended inside the clause, which still names
    // what it names so far.
    let close = statement
        .rfind('}')
        .filter(|&close| close > open)
        .unwrap_or(statement.len());
    if statement[close..].contains(" from ") {
        return;
    }
    for clause in statement[open + 1..close].split(',') {
        // `a as b` publishes the LOCAL `a` under the name `b`; `b` names
        // nothing in this file.
        let local = clause.split(" as ").next().unwrap_or(clause).trim();
        let local = local.trim_start_matches("type ").trim();
        if is_plain_ident(local) {
            out.insert(local.to_string());
        }
    }
}

/// The locals a CommonJS export statement publishes:
///   `exports.a = b` / `module.exports.a = b` → `a` (the name the outline
///   gives a function assigned there) and the local `b`;
///   `module.exports = b` / `= function b () {…}` / `= class B {…}` → `b`;
///   `module.exports = { a, b: c, d() {…}, e: () => … }` → `a`, `c`, `d`, `e`.
///
/// Only the object's TOP-LEVEL entries count. Taking every identifier in the
/// statement published the private helpers that exported functions merely
/// CALL (`module.exports = { run() { helper(); } }` made `helper` public).
fn collect_commonjs_names(statement: &str, out: &mut HashSet<String>) {
    let Some((lhs, rhs)) = statement.split_once('=') else {
        return;
    };
    let lhs = lhs.trim();
    let rhs = rhs.trim().trim_end_matches(';').trim();
    // `exports.a` / `module.exports.a`: the member name itself.
    let member = lhs
        .strip_prefix("module.exports.")
        .or_else(|| lhs.strip_prefix("exports."));
    if let Some(name) = member
        && is_plain_ident(name)
    {
        out.insert(name.to_string());
    }
    if let Some(body) = rhs.strip_prefix('{') {
        collect_object_entries(body, out);
        return;
    }
    if let Some(name) = declared_name(rhs) {
        out.insert(name.to_string());
    }
}

/// `b` for a right-hand side that is a plain identifier `b`, a named function
/// `function b (…) {…}` / `async function b`, or a named class `class B {…}`.
fn declared_name(rhs: &str) -> Option<&str> {
    if is_plain_ident(rhs) {
        return Some(rhs);
    }
    let rest = rhs.strip_prefix("async ").unwrap_or(rhs).trim_start();
    let rest = rest
        .strip_prefix("function")
        .map(|r| r.trim_start_matches('*'))
        .or_else(|| rest.strip_prefix("class "))?
        .trim_start();
    let end = rest
        .find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
        .unwrap_or(rest.len());
    let name = &rest[..end];
    is_plain_ident(name).then_some(name)
}

/// The top-level entries of an object literal whose text starts right after
/// its `{`, stopping at the matching `}`.
fn collect_object_entries(body: &str, out: &mut HashSet<String>) {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut start = 0usize;
    let mut entries: Vec<&str> = Vec::new();
    let mut end = body.len();
    let mut escaped = false;
    for (i, c) in body.char_indices() {
        if let Some(q) = quote {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                _ if c == q => quote = None,
                _ => {}
            }
            continue;
        }
        match c {
            '"' | '\'' | '`' => quote = Some(c),
            '(' | '[' | '{' => depth += 1,
            ')' | ']' => depth -= 1,
            '}' if depth == 0 => {
                end = i;
                break;
            }
            '}' => depth -= 1,
            ',' if depth == 0 => {
                entries.push(&body[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    if start < end {
        entries.push(&body[start..end]);
    }
    for entry in entries {
        let entry = entry.trim();
        if entry.is_empty() || entry.starts_with("...") {
            continue;
        }
        // `key: value` — the key when the value defines a function there, the
        // local when the value names one.
        if let Some((key, value)) = split_entry(entry) {
            let key = key.trim().trim_matches(['"', '\'']);
            let value = value.trim();
            let defines_function =
                value.starts_with("function") || value.starts_with("async") || value.contains("=>");
            if defines_function && is_plain_ident(key) {
                out.insert(key.to_string());
            } else if let Some(name) = declared_name(value) {
                out.insert(name.to_string());
            }
            continue;
        }
        // Method shorthand `name(…) {…}` (also `async name`, `get name`,
        // `*name`), or a shorthand property `name`.
        let head = entry
            .trim_start_matches("async ")
            .trim_start_matches("get ")
            .trim_start_matches("set ")
            .trim_start_matches('*')
            .trim_start();
        let name_end = head
            .find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
            .unwrap_or(head.len());
        let name = &head[..name_end];
        if is_plain_ident(name) {
            out.insert(name.to_string());
        }
    }
}

/// `(key, value)` for a `key: value` entry — split at the first `:` outside
/// any brackets, so a method's type annotation is not mistaken for one.
fn split_entry(entry: &str) -> Option<(&str, &str)> {
    let mut depth = 0i32;
    for (i, c) in entry.char_indices() {
        match c {
            '(' | '[' | '{' | '<' => depth += 1,
            ')' | ']' | '}' | '>' => depth -= 1,
            ':' if depth == 0 => return Some((&entry[..i], &entry[i + 1..])),
            _ => {}
        }
        // A method shorthand's parameter list opens before any key colon.
        if c == '(' && depth == 1 {
            return None;
        }
    }
    None
}

/// Whether `s` is a single JS identifier and nothing else.
fn is_plain_ident(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with(|c: char| c.is_ascii_digit())
        && s.chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '$')
}

/// Whether the item is part of the public API, per each language's convention.
/// `decl` is its declaration text (its signature), `name` its identifier, and
/// `is_member` says whether it is nested inside a type-like item (a class
/// member) rather than declared at the top level of the file.
/// A Go declaration on one line, a struct's or an interface's members kept
/// apart as Go would with semicolons — `Admin struct { User; *Logger; Level
/// int }` — where spaces alone left `User *Logger` a field of that type or
/// two embedded ones. Comments are dropped.
fn go_signature(text: &str) -> String {
    let flat = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let Some(open) = text.find('{') else {
        return flat(text.trim_end_matches([';', ',']));
    };
    let close = text.rfind('}').filter(|&c| c > open).unwrap_or(text.len());
    let members: Vec<String> = text[open + 1..close]
        .lines()
        .map(|l| flat(l.split("//").next().unwrap_or("")))
        .filter(|l| !l.is_empty())
        .collect();
    let head = flat(&text[..open]);
    match members.is_empty() {
        true => format!("{head} {{}}"),
        false => format!("{head} {{ {} }}", members.join("; ")),
    }
}

/// What an Erlang or Haskell module exports, read off its file: Erlang's
/// `-export([add/2])` and `-export_type([money/0])`, Haskell's module
/// header `module Cart (add, Shape(..), Mode(Fast)) where`. `None` where
/// everything is exported — `-compile(export_all)`'s functions, a Haskell
/// module with no export list — or where a file says nothing (an Erlang
/// header, whose records and macros are every includer's).
struct ModuleExports {
    lang: Lang,
    /// Exported by name: Erlang's functions (any arity), Haskell's values,
    /// types and classes.
    names: HashSet<String>,
    /// Erlang's `-export_type`.
    types: HashSet<String>,
    /// Erlang's `-compile(export_all)`: every function.
    all_functions: bool,
    /// Haskell's `T(..)`: the type or class with every constructor, field or
    /// method.
    whole: HashSet<String>,
    /// Haskell's `T(A, b)`: the type or class with the ones named.
    some: HashMap<String, HashSet<String>>,
}

impl ModuleExports {
    fn of(source: &str, lang: Lang) -> Option<ModuleExports> {
        match lang {
            Lang::Erlang => Self::erlang(source),
            Lang::Haskell => Self::haskell(source),
            Lang::Dafny => Self::dafny(source),
            _ => None,
        }
    }

    /// The export sets of a Dafny file's modules (`export provides Add,
    /// Sub reveals Money`, over the lines it runs on), each under its
    /// module's name ([`Self::some`]): what any of a module's sets
    /// provides or reveals is its API, and nothing else of it. `None`
    /// where no module has one — a module without exports everything. A
    /// set that gives all (`provides *`) is left out: so does its module.
    fn dafny(source: &str) -> Option<ModuleExports> {
        const LISTS: [&str; 3] = ["provides", "reveals", "extends"];
        let mut out = Self::empty(Lang::Dafny);
        let mut all: HashSet<String> = HashSet::new();
        // The module the lines read are in: the last one opened above.
        let mut module = String::new();
        // Inside an export set; in one of its lists of names; with more
        // to come on the next line.
        let (mut inside, mut listing, mut open) = (false, false, false);
        for line in source.lines() {
            let code = line.split("//").next().unwrap_or("").trim();
            if code.is_empty() {
                continue;
            }
            let word = |keyword: &str| {
                code.strip_prefix(keyword)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\t']))
            };
            if let Some(rest) = ["abstract module ", "module "]
                .iter()
                .find_map(|keyword| code.strip_prefix(keyword))
            {
                let rest = match rest.trim_start().strip_prefix("{:") {
                    Some(after) => after.split_once('}').map_or("", |(_, after)| after),
                    None => rest,
                };
                module = rest
                    .trim_start()
                    .chars()
                    .take_while(|c| *c == '_' || *c == '.' || *c == '\'' || c.is_alphanumeric())
                    .collect();
                inside = false;
                continue;
            }
            let starts = word("export");
            if !(starts || inside && (open || LISTS.iter().any(|k| word(k)))) {
                inside = false;
                continue;
            }
            if starts {
                (inside, listing) = (true, false);
                out.some.entry(module.clone()).or_default();
            }
            let words = code
                .split(|c: char| c.is_whitespace() || c == ',')
                .filter(|w| !w.is_empty())
                .skip(usize::from(starts));
            for w in words {
                match w {
                    "provides" | "reveals" => listing = true,
                    "extends" => listing = false,
                    "*" if listing => drop(all.insert(module.clone())),
                    name if listing => {
                        let names = out.some.entry(module.clone()).or_default();
                        names.insert(name.to_string());
                    }
                    // The set's own name, or a set it extends.
                    _ => {}
                }
            }
            open =
                code.ends_with(',') || code == "export" || LISTS.iter().any(|k| code.ends_with(k));
        }
        out.some.retain(|module, _| !all.contains(module));
        (!out.some.is_empty()).then_some(out)
    }

    fn empty(lang: Lang) -> ModuleExports {
        ModuleExports {
            lang,
            names: HashSet::new(),
            types: HashSet::new(),
            all_functions: false,
            whole: HashSet::new(),
            some: HashMap::new(),
        }
    }

    fn erlang(source: &str) -> Option<ModuleExports> {
        // Comments out, a `%` in a string aside (none in an attribute).
        let text: String = source
            .lines()
            .map(|l| l.split('%').next().unwrap_or(""))
            .collect::<Vec<_>>()
            .join("\n");
        // A header (no `-module`) is every includer's: nothing to judge.
        text.contains("-module(").then_some(())?;
        let mut out = Self::empty(Lang::Erlang);
        let attribute = |name: &str| {
            let mut found = Vec::new();
            let mut rest = text.as_str();
            while let Some(at) = rest.find(name) {
                let after = &rest[at + name.len()..];
                let end = after.find(").").unwrap_or(after.len());
                found.push(after[..end].to_string());
                rest = &after[end..];
            }
            found
        };
        let names_in = |list: &str| -> Vec<String> {
            list.trim()
                .trim_start_matches('[')
                .trim_end_matches(']')
                .split(',')
                .filter_map(|entry| entry.split('/').next())
                .map(|name| name.trim().trim_matches('\'').to_string())
                .filter(|name| !name.is_empty())
                .collect()
        };
        for list in attribute("-export(") {
            out.names.extend(names_in(&list));
        }
        for list in attribute("-export_type(") {
            out.types.extend(names_in(&list));
        }
        out.all_functions = attribute("-compile(")
            .iter()
            .any(|options| options.contains("export_all"));
        Some(out)
    }

    fn haskell(source: &str) -> Option<ModuleExports> {
        let text = haskell_without_comments(source);
        let mut out = Self::empty(Lang::Haskell);
        // The header is the file's first word (its pragmas are comments
        // here); with none, the module is `module Main (main) where`.
        let body = text.trim_start();
        let Some(after) = body
            .strip_prefix("module")
            .filter(|rest| rest.starts_with(char::is_whitespace))
        else {
            out.names.insert("main".into());
            return Some(out);
        };
        let where_at = find_keyword(after, "where")?;
        let head = &after[..where_at];
        let open = head.find('(')?; // no list: everything is exported
        let close = head.rfind(')')?;
        let list = &head[open + 1..close];
        for entry in split_top_level(list) {
            let entry = entry.trim();
            if entry.is_empty() || entry.starts_with("module ") {
                continue;
            }
            let entry = ["type ", "pattern "]
                .iter()
                .find_map(|k| entry.strip_prefix(k))
                .unwrap_or(entry)
                .trim();
            let (name, subs) = match entry.strip_prefix('(') {
                // `(<+>)`, `(:+:)(..)`.
                Some(op) => {
                    let end = op.find(')').unwrap_or(op.len());
                    (
                        op[..end].trim().to_string(),
                        op.get(end + 1..).unwrap_or(""),
                    )
                }
                None => {
                    let end = entry
                        .find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '\'' || c == '.'))
                        .unwrap_or(entry.len());
                    let name = entry[..end].rsplit('.').next().unwrap_or("").to_string();
                    (name, &entry[end..])
                }
            };
            if name.is_empty() {
                continue;
            }
            let subs = subs.trim();
            match subs.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
                Some(inner) if inner.trim() == ".." => {
                    out.whole.insert(name.clone());
                }
                Some(inner) => {
                    let named = inner
                        .split(',')
                        .map(|m| {
                            m.trim()
                                .trim_start_matches('(')
                                .trim_end_matches(')')
                                .trim()
                        })
                        .filter(|m| !m.is_empty())
                        .map(str::to_string)
                        .collect();
                    out.some.insert(name.clone(), named);
                }
                None => {}
            }
            out.names.insert(name);
        }
        Some(out)
    }

    /// Whether `name`, a `kind` (of `owner`, a type or class, with that
    /// owner's verdict), is exported.
    fn allows(&self, name: &str, kind: &str, owner: Option<(&str, bool)>) -> bool {
        match self.lang {
            // What a module with an export set gives is what the set
            // names; a class's members go with their class, and a module
            // with no set gives all it has.
            Lang::Dafny => match owner {
                Some((owner, owner_public)) => {
                    owner_public
                        && self
                            .some
                            .get(owner)
                            .or_else(|| self.some.get(owner.rsplit('.').next()?))
                            .is_none_or(|names| names.contains(name))
                }
                None => true,
            },
            Lang::Erlang => match owner {
                // A record's fields go with their record.
                Some((_, owner_public)) => owner_public,
                None => match kind {
                    "function" => self.all_functions || self.names.contains(name),
                    "type" => self.types.contains(name),
                    // A module's own records and macros are its own.
                    "struct" | "macro" => false,
                    _ => true,
                },
            },
            _ => match owner {
                Some((owner, owner_public)) => {
                    owner_public
                        && (self.whole.contains(owner)
                            || self.some.get(owner).is_some_and(|s| s.contains(name))
                            || self.names.contains(name))
                }
                None => self.names.contains(name),
            },
        }
    }
}

/// Haskell source without its comments (`-- …`, nested `{- … -}`), each
/// replaced by a space; `{-# … #-}` pragmas too.
fn haskell_without_comments(source: &str) -> String {
    let bytes = source.as_bytes();
    let mut out = String::with_capacity(source.len());
    let (mut i, mut depth) = (0, 0usize);
    while i < bytes.len() {
        if bytes[i..].starts_with(b"{-") {
            depth += 1;
            i += 2;
            continue;
        }
        if depth > 0 {
            if bytes[i..].starts_with(b"-}") {
                depth -= 1;
                i += 2;
                if depth == 0 {
                    out.push(' ');
                }
            } else {
                i += 1;
            }
            continue;
        }
        // `--` starts a comment unless more symbol characters make it an
        // operator (`-->`).
        if bytes[i..].starts_with(b"--") {
            let dashes = bytes[i..].iter().take_while(|&&b| b == b'-').count();
            let next = bytes.get(i + dashes).copied().unwrap_or(b' ');
            if !b"!#$%&*+./<=>?@\\^|~:".contains(&next) {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
        }
        let ch = source[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Where `word` first stands as a word of its own in `text`.
fn find_keyword(text: &str, word: &str) -> Option<usize> {
    let ident = |c: char| c.is_alphanumeric() || c == '_' || c == '\'' || c == '.';
    text.match_indices(word)
        .map(|(i, _)| i)
        .find(|&i| !text[..i].ends_with(ident) && !text[i + word.len()..].starts_with(ident))
}

/// `text` split at its commas outside parentheses.
fn split_top_level(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut depth, mut start) = (0i32, 0);
    for (i, c) in text.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(&text[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&text[start..]);
    parts
}

fn is_public(decl: &str, name: &str, lang: Lang, is_member: bool) -> bool {
    let d = decl.trim_start();
    match lang {
        // `pub` alone: `pub(crate)`, `pub(super)` and `pub(in path)` are
        // the crate's own, which rustdoc leaves out of its API, and
        // `pub(self)` is private by another name.
        Lang::Rust | Lang::Rattle => d.strip_prefix("pub").is_some_and(|rest| {
            !rest.trim_start().starts_with('(')
                && (rest.starts_with(char::is_whitespace) || rest.is_empty())
        }),
        Lang::TypeScript | Lang::Tsx | Lang::JavaScript => {
            if is_member {
                // Class members are public unless they say otherwise — before
                // their name: a constructor's `private x: X` parameter
                // property says nothing about the constructor.
                !(name.starts_with('#')
                    || before_name(d, name)
                        .split_whitespace()
                        .any(|w| w == "private"))
            } else {
                // A top-level declaration is reachable only if it is
                // EXPORTED. Applying the member default here — public unless
                // marked private, which has no meaning at file scope — put
                // every internal helper in the default public-only Docs view.
                d.starts_with("export") || d.starts_with("module.exports")
            }
        }
        // Exported = capitalized identifier.
        Lang::Go => name.chars().next().is_some_and(char::is_uppercase),
        // Convention: a leading underscore marks non-public — except a
        // dunder (`__init__`, `__call__`, `__eq__`), which is the most public
        // thing a Python class has.
        Lang::Python => {
            !name.starts_with('_')
                || (name.len() > 4 && name.starts_with("__") && name.ends_with("__"))
        }
        Lang::Dart => !name.starts_with('_'),
        // Java says it outright, in any modifier order. Package-private (no
        // modifier at all) counts as public here: it is the default for a lot
        // of ordinary API, and calling it private would empty the Docs view
        // of most files.
        Lang::Java => !modifiers(d).any(|w| w == "private" || w == "protected"),
        // C and C++: a top-level definition marked `static` has internal
        // linkage, so it is not part of the file's API. C++ MEMBERS never get
        // here — their access comes from their type's sections, decided in
        // `build_file`.
        Lang::C | Lang::Cpp => !modifiers(without_template_clause(d)).any(|w| w == "static"),
        // `private` before the declaration's name; `protected` only asks
        // for the name to be written in full.
        Lang::Lean => !before_name(d, name)
            .split_whitespace()
            .any(|w| w == "private"),
        // A schema has no private tables.
        Lang::Sql => true,
        // PHP members say so; a free function or class is public.
        Lang::Php => !modifiers(d).any(|w| w == "private" || w == "protected"),
        // C#'s members are private unless they say otherwise; a type without
        // a modifier is internal — its assembly's API.
        Lang::CSharp => {
            modifiers(d).any(|w| matches!(w, "public" | "protected" | "internal"))
                || (!is_member && !modifiers(d).any(|w| w == "private"))
        }
        // Zig's `pub`.
        Lang::Zig => d.starts_with("pub ") || d.starts_with("pub\t"),
        // Everything but what is declared `priv` ([`crate::blood::is_public`]).
        Lang::Blood => crate::blood::is_public(d),
        // AnTT's `pub`, among a declaration's marks (`abbrev pub larger : …`).
        Lang::Antt => before_name(d, name).split_whitespace().any(|w| w == "pub"),
        // A leading underscore is Ruby's own marker of a private helper; the
        // `private` sections a class opens are decided in `build_file`'s
        // caller as they are for C++.
        Lang::Ruby => !name.starts_with('_'),
        // The export list says, file-wide (`ModuleExports`); without one,
        // everything counts.
        Lang::Erlang | Lang::Haskell => true,
        // A module's export sets say (one without any exports everything):
        // not seen from one declaration either.
        Lang::Dafny => true,
        // What a declaration's visibility says ([`crate::solidity::is_public`]).
        Lang::Solidity => crate::solidity::is_public(d, is_member.then_some("class")),
        // A `local` is its file's own; a leading underscore marks a helper.
        Lang::Lua => !d.starts_with("local") && !name.starts_with('_'),
        // Read with its nesting: see `build_file`'s Swift arm.
        Lang::Swift => crate::swift::is_public(d, "", None, false),
        // Public unless it says otherwise; `internal` is its module's own.
        Lang::Kotlin => !modifiers(d).any(|w| matches!(w, "private" | "protected" | "internal")),
        // Public unless it says otherwise (`private[pkg]` too).
        Lang::Scala => {
            !modifiers(d).any(|w| w.starts_with("private") || w.starts_with("protected"))
        }
        // `def` is public, its `p` forms private.
        Lang::Elixir => !["defp ", "defmacrop ", "defguardp ", "defnp "]
            .iter()
            .any(|p| d.starts_with(p)),
        // LaTeX writes the names of a package's own insides with an `@`,
        // and expl3's with two underscores: neither is typed in a document.
        Lang::Latex => !name.contains('@') && !name.starts_with("\\__"),
        Lang::Bibtex => true,
        Lang::Typst => !name.starts_with('_'),
        // No outline, so no items to judge; the benefit of the doubt keeps a
        // Docs view from coming up empty if one ever appears.
        Lang::Json
        | Lang::Bash
        | Lang::Yaml
        | Lang::Toml
        | Lang::Html
        | Lang::Css
        | Lang::Scss
        | Lang::Less
        | Lang::Vue
        | Lang::Svelte
        | Lang::Astro => true,
    }
}

/// A member's declaration up to its name, as a word of its own: where its
/// decorators and modifiers sit, and never its parameter list. Up to its
/// parameter list when the name is not in it (a computed `[key]()`).
fn before_name<'a>(decl: &'a str, name: &str) -> &'a str {
    let ident = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    decl.match_indices(name)
        .find(|&(i, _)| !decl[..i].ends_with(ident) && !decl[i + name.len()..].starts_with(ident))
        .map_or_else(
            || decl.split('(').next().unwrap_or(decl),
            |(i, _)| &decl[..i],
        )
}

/// The words before a declaration's parameter list — where every language in
/// the C family puts its visibility and linkage keywords.
fn modifiers(decl: &str) -> impl Iterator<Item = &str> {
    decl.split('(').next().unwrap_or(decl).split_whitespace()
}

/// The text of a `/** … */` block's lines, its comment marks taken off.
fn block_comment_text(block: &[&str]) -> String {
    let text: Vec<&str> = block
        .iter()
        .map(|l| {
            let t = l.trim();
            let t = t
                .strip_prefix("/**")
                .or_else(|| t.strip_prefix("/*!"))
                .unwrap_or(t);
            let t = t.strip_suffix("*/").unwrap_or(t).trim_end();
            let t = t.trim_start();
            let t = t.strip_prefix('*').unwrap_or(t);
            t.strip_prefix(' ').unwrap_or(t)
        })
        .collect();
    text.join("\n").trim().to_string()
}

/// A Doxygen file comment as a doc: its `@file` line gone, `@brief`'s
/// word dropped.
fn doxygen_file_doc(text: &str) -> String {
    let lines: Vec<String> = text
        .lines()
        .filter(|l| {
            let t = l.trim_start();
            !t.starts_with("@file") && !t.starts_with("\\file")
        })
        .map(|l| {
            let t = l.trim_start();
            match t
                .strip_prefix("@brief")
                .or_else(|| t.strip_prefix("\\brief"))
            {
                Some(rest) => rest.trim_start().to_string(),
                None => l.to_string(),
            }
        })
        .collect();
    lines.join("\n").trim().to_string()
}

/// An Elixir module's `@moduledoc`, as written: a heredoc's lines, their
/// indentation taken off, or a string's text; none when it says `false`.
fn elixir_moduledoc(lines: &[&str]) -> String {
    let Some(at) = lines
        .iter()
        .position(|l| l.trim_start().starts_with("@moduledoc"))
    else {
        return String::new();
    };
    let rest = lines[at].trim_start()["@moduledoc".len()..].trim();
    let heredoc = rest
        .trim_start_matches("~S")
        .trim_start_matches("~s")
        .starts_with("\"\"\"");
    if heredoc {
        let body: Vec<&str> = lines[at + 1..]
            .iter()
            .take_while(|l| l.trim() != "\"\"\"")
            .copied()
            .collect();
        let indent = body
            .iter()
            .filter(|l| !l.trim().is_empty())
            .map(|l| l.len() - l.trim_start().len())
            .min()
            .unwrap_or(0);
        let text: Vec<&str> = body
            .iter()
            .map(|l| l.get(indent..).unwrap_or("").trim_end())
            .collect();
        return text.join("\n").trim().to_string();
    }
    match rest
        .strip_prefix('"')
        .and_then(|r| r.rfind('"').map(|end| &r[..end]))
    {
        Some(text) => text.replace("\\\"", "\"").trim().to_string(),
        None => String::new(),
    }
}

#[cfg(test)]
mod module_export_tests {
    use super::build_file;

    /// (name, public) of every item and child, in order.
    fn verdicts(source: &str, lang: &str) -> Vec<(String, bool)> {
        let mut out = Vec::new();
        for item in build_file(source, lang) {
            out.push((item.name.clone(), item.public));
            for child in &item.children {
                out.push((child.name.clone(), child.public));
            }
        }
        out
    }

    fn public(items: &[(String, bool)], name: &str) -> bool {
        items
            .iter()
            .find(|(n, _)| n == name)
            .unwrap_or_else(|| panic!("{name} in {items:?}"))
            .1
    }

    /// What a Blood file declares `priv` is its own, behind any
    /// attribute; so is what a `priv` enum or trait holds, which says
    /// nothing of itself. Everything else is the package's to give.
    #[test]
    fn a_blood_files_api_is_what_is_not_priv() {
        let source = "namespace shop;\n\npub struct Line { qty: u64 }\n\n@std.Json(tag: \"type\")\npriv enum Event {\n    Started,\n    Stopped(u64),\n}\n\npub enum Status {\n    Open,\n}\n\npriv trait Hidden {\n    fn peek(x: Self) -> u64;\n}\n\n@inline(always) priv fn code() -> u64 { 1 }\n\nfn total() -> u64 { 2 }\n";
        let items = verdicts(source, "blood");
        for (name, want) in [
            ("Line", true),
            ("Event", false),
            ("Started", false),
            ("Stopped", false),
            ("Status", true),
            ("Open", true),
            ("Hidden", false),
            ("peek", false),
            ("code", false),
            ("total", true),
        ] {
            assert_eq!(public(&items, name), want, "{name}: {items:?}");
        }
    }

    /// An Erlang module's API is what it exports: `helper` and a type not
    /// in `-export_type` are its own, as are its records and macros; a
    /// header's are every includer's, and `export_all` exports every
    /// function.
    #[test]
    fn an_erlang_modules_api_is_what_it_exports() {
        let module = "-module(cart).\n-export([add/2,\n         total/1]). % the API\n-export_type([money/0]).\n-type money() :: integer().\n-type secret() :: atom().\n-record(item, {name, price}).\n-define(TAX, 2).\n\nadd(A, B) -> A + B.\n\ntotal(Xs) -> lists:foldl(fun add/2, 0, Xs).\n\nhelper(X) -> X.\n";
        let items = verdicts(module, "erlang");
        for (name, want) in [
            ("add", true),
            ("total", true),
            ("helper", false),
            ("money", true),
            ("secret", false),
            ("item", false),
            ("price", false),
            ("TAX", false),
        ] {
            assert_eq!(public(&items, name), want, "{name}: {items:?}");
        }
        let all = "-module(t).\n-compile([export_all, nowarn_export_all]).\nhelper(X) -> X.\n";
        assert!(public(&verdicts(all, "erlang"), "helper"));
        let header = "-record(item, {name}).\n-define(TAX, 2).\n";
        let items = verdicts(header, "erlang");
        assert!(
            public(&items, "item") && public(&items, "name"),
            "{items:?}"
        );
    }

    /// A Dafny module's API is what its export sets provide or reveal —
    /// over the lines a set runs on, and whichever of its sets names it —
    /// with a class's members going with their class; a module with no
    /// set, or one that gives `*`, gives all it has.
    #[test]
    fn a_dafny_modules_api_is_what_its_export_sets_name() {
        let src = "module Files {\n  export provides Read,\n    Write\n    reveals Mode // how\n  export Spec\n    provides Model\n\n  datatype Mode = Text | Binary\n  method Read() { }\n  method Write() { }\n  function Model(): int { 0 }\n  method Helper() { }\n  class Cache {\n    method Get() { }\n  }\n}\n\nmodule Open {\n  method Anything() { }\n  class Box {\n    method Put() { }\n  }\n}\n\nmodule All {\n  export provides *\n  method Everything() { }\n}\n";
        // (Every item, however deep: a class's methods are under their
        // class, under its module.)
        let mut items = Vec::new();
        let mut left: Vec<super::DocItem> = build_file(src, "dafny");
        while let Some(item) = left.pop() {
            items.push((item.name.clone(), item.public));
            left.extend(item.children);
        }
        for (name, want) in [
            ("Files", true),
            ("Read", true),
            ("Write", true),
            ("Mode", true),
            ("Model", true),
            ("Helper", false),
            ("Cache", false),
            ("Get", false),
            ("Open", true),
            ("Anything", true),
            ("Box", true),
            ("Put", true),
            ("Everything", true),
        ] {
            assert_eq!(public(&items, name), want, "{name}: {items:?}");
        }
        assert!(public(&verdicts("method Free() { }\n", "dafny"), "Free"));
    }

    /// A Haskell module's API is its export list: `T(..)` with every
    /// constructor or method, `T(A)` with the ones named, an operator in
    /// parentheses; a module with no list exports everything, and a file
    /// with no header is `Main`, exporting `main`.
    #[test]
    fn a_haskell_modules_api_is_its_export_list() {
        let module = "{-# LANGUAGE OverloadedStrings #-}\n-- | Carts.\nmodule Cart\n  ( add -- adds\n  , Shape(..)\n  , Mode(Fast)\n  , HasArea(area)\n  , (<+>)\n  , module Data.List\n  ) where\n\nimport Data.List\n\n-- | Adds.\nadd :: Int -> Int -> Int\nadd a b = a + b\n\nhelper :: Int -> Int\nhelper = id\n\ndata Shape = Circle Double | Square Double\n\ndata Mode = Fast | Slow\n\nclass HasArea a where\n  area :: a -> Double\n  perimeter :: a -> Double\n\n(<+>) :: Int -> Int -> Int\na <+> b = a + b\n\nx `plus` y = x + y\n";
        let items = verdicts(module, "haskell");
        for (name, want) in [
            ("add", true),
            ("helper", false),
            ("Shape", true),
            ("Circle", true),
            ("Square", true),
            ("Mode", true),
            ("Fast", true),
            ("Slow", false),
            ("HasArea", true),
            ("area", true),
            ("perimeter", false),
            ("<+>", true),
            ("plus", false),
        ] {
            assert_eq!(public(&items, name), want, "{name}: {items:?}");
        }
        let open = "module Cart where\nhelper = id\n";
        assert!(public(&verdicts(open, "haskell"), "helper"));
        let main = "import Cart\nmain = print 1\nhelper = id\n";
        let items = verdicts(main, "haskell");
        assert!(
            public(&items, "main") && !public(&items, "helper"),
            "{items:?}"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A module's own doc in Elixir (`@moduledoc`), Dart (its `library`'s
    /// `///`), Java (`package-info.java`'s Javadoc) and C and C++
    /// (Doxygen's `@file` comment).
    #[test]
    fn module_docs_of_elixir_dart_java_and_c() {
        let ex = "defmodule Shop.Cart do\n  @moduledoc \"\"\"\n  A cart.\n\n  Holds items.\n  \"\"\"\n  def add, do: 1\nend\n";
        assert_eq!(module_doc(ex, "elixir"), "A cart.\n\nHolds items.");
        assert_eq!(
            module_doc(
                "defmodule A do\n  @moduledoc \"One line.\"\nend\n",
                "elixir"
            ),
            "One line."
        );
        assert_eq!(
            module_doc("defmodule A do\n  @moduledoc false\nend\n", "elixir"),
            ""
        );
        assert_eq!(
            module_doc(
                "/// A shop.\n///\n/// Carts and orders.\nlibrary;\n\nimport 'a.dart';\n",
                "dart"
            ),
            "A shop.\n\nCarts and orders."
        );
        assert_eq!(module_doc("import 'a.dart';\n", "dart"), "");
        assert_eq!(
            module_doc(
                "/**\n * The shop's carts.\n */\npackage com.acme.cart;\n",
                "java"
            ),
            "The shop's carts."
        );
        assert_eq!(
            module_doc("/* Licence. */\npackage com.acme;\n", "java"),
            "",
            "a licence is no doc"
        );
        assert_eq!(
            module_doc(
                "/**\n * @file cart.h\n * @brief A cart.\n *\n * Holds items.\n */\n#include <x>\n",
                "cpp"
            ),
            "A cart.\n\nHolds items."
        );
        assert_eq!(module_doc("/** A function. */\nint f();\n", "c"), "");
    }

    /// A module's own doc in Zig (`//!`), Erlang (EDoc above `-module`) and
    /// Haskell (Haddock above `module … where`).
    #[test]
    fn module_docs_of_zig_erlang_and_haskell() {
        for (file, lang) in [("a.zig", "zig"), ("a.erl", "erlang"), ("a.hs", "haskell")] {
            let source = match file {
                "a.zig" => include_str!("../tests/fixtures/langs/a.zig"),
                "a.erl" => include_str!("../tests/fixtures/langs/a.erl"),
                _ => include_str!("../tests/fixtures/langs/a.hs"),
            };
            assert_eq!(module_doc(source, lang), "A shop.", "{lang}");
        }
        assert_eq!(
            module_doc(
                "module M where
",
                "haskell"
            ),
            ""
        );
        assert_eq!(
            module_doc(
                "% plain
-module(m).
",
                "erlang"
            ),
            "plain"
        );
    }

    /// The commands of a package and the functions of a template: each with
    /// what its comment says, how it is defined — whole in a line, else up
    /// to its body — and whether documents are to use it.
    #[test]
    fn a_packages_commands_and_functions_are_its_api() {
        let of = |source: &str, lang: &str| -> Vec<(String, String, String, bool)> {
            let items = build_file(source, lang).into_iter();
            items
                .map(|i| (i.name, i.signature, i.doc, i.public))
                .collect()
        };
        let row = |name: &str, signature: &str, doc: &str, public: bool| {
            (
                name.to_string(),
                signature.to_string(),
                doc.to_string(),
                public,
            )
        };
        let latex = "% The length of a vector.\n\\newcommand{\\norm}[1]{\\lVert #1 \\rVert}\n\n\
                     %\\usepackage{layout}\n\\newcommand{\\coverpage}[1]{%\n  \\vfill\n  #1\n}\n\
                     \\def\\own@width{2pt}\n";
        assert_eq!(
            of(latex, "latex"),
            [
                row(
                    "\\norm",
                    "\\newcommand{\\norm}[1]{\\lVert #1 \\rVert}",
                    "The length of a vector.",
                    true
                ),
                row("\\coverpage", "\\newcommand{\\coverpage}[1]", "", true),
                row("\\own@width", "\\def\\own@width{2pt}", "", false),
            ]
        );
        let typst = "#let accent = rgb(\"#1e90ff\")\n\n/// A note.\n/// - body (content): What it says\n\
                     #let note(\n  body,\n  fill: accent,\n) = {\n  block(body)\n}\n\
                     #let _inner(x) = {\n  x\n}\n";
        assert_eq!(
            of(typst, "typst"),
            [
                row("accent", "#let accent = rgb(\"#1e90ff\")", "", true),
                row(
                    "note",
                    "#let note( body, fill: accent, )",
                    "A note.\n\n**Parameters**\n\n- `body` (content): What it says",
                    true
                ),
                row("_inner", "#let _inner(x)", "", false),
            ]
        );
    }

    /// A SQL table's `refs` are the tables its foreign keys reference — in a
    /// column, in a table constraint, and in the file's `ALTER TABLE`s — and
    /// a view's the tables it selects from; quotes are no part of a name.
    /// Columns are a table's members; every object is public; a table's
    /// signature is its `CREATE`, not its columns.
    #[test]
    fn a_sql_tables_refs_are_its_foreign_keys_wherever_declared() {
        let src = "CREATE TABLE \"users\" (id int PRIMARY KEY);\n\
                   CREATE TABLE stores (id int PRIMARY KEY);\n\
                   CREATE TABLE orders (\n  id int,\n  user_id int REFERENCES users(id),\n  store_id int,\n  \
                   CONSTRAINT fk_store FOREIGN KEY (store_id) REFERENCES stores (id)\n);\n\
                   CREATE TABLE payments (id int, order_id int);\n\
                   ALTER TABLE ONLY payments ADD CONSTRAINT payments_order_fkey FOREIGN KEY (order_id) REFERENCES orders(id);\n\
                   CREATE VIEW order_users AS SELECT * FROM orders o JOIN \"users\" u ON o.user_id = u.id;\n";
        let items = build_file(src, "sql");
        let find = |name: &str| items.iter().find(|i| i.name == name).expect(name);
        assert_eq!(find("orders").refs, ["users", "stores"], "{items:#?}");
        assert_eq!(find("payments").refs, ["orders"]);
        assert!(find("users").refs.is_empty());
        assert_eq!(find("order_users").refs, ["orders", "users"]);
        assert_eq!(find("orders").signature, "CREATE TABLE orders");
        let columns: Vec<(&str, &str)> = find("orders")
            .children
            .iter()
            .map(|c| (c.name.as_str(), c.kind.as_str()))
            .collect();
        assert_eq!(
            columns,
            [("id", "field"), ("user_id", "field"), ("store_id", "field")]
        );
        assert!(items.iter().all(|i| i.public));
    }

    /// Lean: public unless `private`; a structure's fields are its members;
    /// a declaration's signature is its statement, attributes and modifiers
    /// included, without its proof.
    #[test]
    fn lean_declarations_are_public_unless_private() {
        let src = "/-- Doubles. -/\n@[simp] def double (n : Nat) : Nat := 2 * n\n\
                   private def secret := 1\nprotected theorem pos : 0 < 1 := by decide\n\
                   structure Point where\n  x : Nat\n";
        let items = build_file(src, "lean");
        let find = |name: &str| items.iter().find(|i| i.name == name).expect(name);
        assert!(find("double").public);
        assert!(!find("secret").public);
        assert!(find("pos").public);
        assert_eq!(find("double").doc, "Doubles.");
        assert_eq!(
            find("double").signature,
            "@[simp] def double (n : Nat) : Nat"
        );
        assert_eq!(find("pos").signature, "protected theorem pos : 0 < 1");
        assert_eq!(find("Point").children.len(), 1);
    }

    /// A Lean file's module doc is its first `/-! … -/` block, below the
    /// copyright header and the imports; one under a declaration heads a
    /// section.
    #[test]
    fn a_lean_module_doc_is_the_header_bang_block() {
        let src = "/-\nCopyright (c) 2024. All rights reserved.\n-/\nimport Mathlib.Order.Basic\n\n\
                   /-!\n# Orders\n\nBasic facts.\n-/\n\ntheorem t : True := trivial\n";
        assert_eq!(module_doc(src, "lean"), "# Orders\n\nBasic facts.");
        assert_eq!(
            module_doc("/-! One line. -/\ndef x := 1\n", "lean"),
            "One line."
        );
        assert_eq!(module_doc("def x := 1\n/-! A section. -/\n", "lean"), "");
        // The module system's header: `public import`, a public section, an
        // option, before the doc.
        let header = "module\n\nprelude\npublic import Init.Core\n\n@[expose] public section\n\
                      set_option autoImplicit false\n\n/-!\n# Hash maps\n-/\n\n@[simp] theorem t : True := trivial\n";
        assert_eq!(module_doc(header, "lean"), "# Hash maps");
        // Comments nest: the doc ends where its own closes, past a comment
        // its example shows; so does a copyright holding one.
        let nested = "/-\nCopyright. /- see LICENSE -/\nAuthors: X\n-/\n\n\
                      /-!\n# Set-like\n\n```\n/-- Copy of a `MySubobject`. -/\ndef copy := 1\n```\n\n\
                      More said after it.\n-/\n\ndef x := 1\n";
        assert_eq!(
            module_doc(nested, "lean"),
            "# Set-like\n\n```\n/-- Copy of a `MySubobject`. -/\ndef copy := 1\n```\n\nMore said after it."
        );
    }

    /// A type's `refs`: its declaration's names, its own members' (fields,
    /// variants) with the methods' bodies cut out, and its methods'
    /// signatures — not the syntax words, not itself, each once, in order.
    /// A function has none.
    #[test]
    fn a_types_refs_name_what_its_declaration_and_members_use() {
        let src = "pub struct Order<T: Clone> {\n    pub customer: Customer,\n    lines: Vec<OrderLine>,\n\
                   }\n\nimpl Order<u8> {\n    pub fn total(&self, rates: &TaxRates) -> Money {\n        let x: Discount = local();\n        x.into()\n    }\n}\n\
                   pub enum Status {\n    Open,\n    Shipped(Shipment),\n}\npub fn helper(c: Customer) {}\n";
        let items = build_file(src, "rust");
        let find = |name: &str| items.iter().find(|i| i.name == name).expect(name);
        assert_eq!(
            find("Order").refs,
            ["Clone", "Customer", "Vec", "OrderLine"],
            "{:?}",
            find("Order").refs
        );
        // A unit variant stays (nothing on the line says it is not a type);
        // the map resolves it against the project's types and drops it.
        assert_eq!(find("Status").refs, ["Open", "Shipment"]);
        assert!(find("helper").refs.is_empty());
        // A class: field declarations and method signatures, the method
        // bodies' locals left out; the bases too.
        let src = "class Cart extends Base implements Priced, Serializable {\n  private items: Item[] = [];\n\
                   owner: Customer;\n  total(rates: TaxRates): Money {\n    const tmp: Scratch = compute();\n    return tmp;\n  }\n}\n";
        let items = build_file(src, "typescript");
        let cart = items.iter().find(|i| i.name == "Cart").expect("Cart");
        assert_eq!(
            cart.refs,
            [
                "Base",
                "Priced",
                "Serializable",
                "Item",
                "Customer",
                "TaxRates",
                "Money"
            ],
            "{:?}",
            cart.refs
        );
        assert!(
            !cart.refs.iter().any(|r| r == "Scratch"),
            "a method body's local"
        );
    }

    #[test]
    fn rust_nests_and_marks_visibility() {
        let src = "\
/// A point.
pub struct Point {
    x: f64,
}

fn helper() {}
";
        let items = build_file(src, "rust");
        // `Point` is public + documented; `helper` is private.
        let point = items.iter().find(|i| i.name == "Point").unwrap();
        assert!(point.public);
        assert!(point.doc.contains("A point"));
        assert!(point.signature.contains("pub struct Point"));
        assert!(items.iter().any(|i| i.name == "helper" && !i.public));
    }

    #[test]
    fn python_methods_nest_under_class() {
        let src = "\
class Greeter:
    def hello(self):
        pass
    def _secret(self):
        pass
";
        let items = build_file(src, "python");
        let cls = items.iter().find(|i| i.name == "Greeter").unwrap();
        assert!(cls.public);
        assert!(cls.children.iter().any(|c| c.name == "hello" && c.public));
        assert!(
            cls.children
                .iter()
                .any(|c| c.name == "_secret" && !c.public)
        );
    }

    #[test]
    fn signature_stops_at_body() {
        let lines = vec!["pub fn add(a: i32, b: i32) -> i32 {", "    a + b", "}"];
        assert_eq!(signature(&lines, 1), "pub fn add(a: i32, b: i32) -> i32");
    }
}

#[cfg(test)]
mod depth_tests {
    use super::*;

    /// Deepest nesting level in `items`, counting top-level items as 0, and how
    /// many items the tree holds. Walked with an explicit stack: an over-deep
    /// tree is exactly what this module is about, so the CHECK must not be the
    /// thing that overflows.
    fn depth_and_count(items: &[DocItem]) -> (usize, usize) {
        let (mut deepest, mut count) = (0usize, 0usize);
        let mut todo: Vec<(usize, &DocItem)> = items.iter().map(|i| (0usize, i)).collect();
        while let Some((depth, item)) = todo.pop() {
            deepest = deepest.max(depth);
            count += 1;
            for c in &item.children {
                todo.push((depth + 1, c));
            }
        }
        (deepest, count)
    }

    /// The real frame the DOCS tab receives, as the client parses it back.
    fn round_trips(items: Vec<DocItem>) -> Result<(), serde_json::Error> {
        let msg = clew_protocol::ServerMessage::Reply {
            id: 1,
            event: clew_protocol::Event::Docs {
                root: "/p".to_string(),
                files: vec![clew_protocol::DocFile {
                    rel: "deep.rs".to_string(),
                    items,
                    doc: String::new(),
                    terms: Vec::new(),
                }],
            },
        };
        let line = serde_json::to_string(&msg).unwrap();
        serde_json::from_str::<clew_protocol::ServerMessage>(&line).map(|_| ())
    }

    /// A deeply nested file must still produce a Docs frame the CLIENT can
    /// parse. The frame here is a few KB — what this guards is `serde_json`'s
    /// 128-container recursion limit, not any byte cap — and it is fatal: an
    /// unparseable frame makes the client drop the whole transport, taking the
    /// language servers, the debug session and every in-flight turn with it,
    /// and each retry does it again. Mirrors
    /// `fs_scan::deep_nesting_stays_within_the_wire_recursion_limit` for the
    /// other recursive wire type.
    #[test]
    fn deep_nesting_stays_within_the_wire_recursion_limit() {
        // Comfortably past MAX_DOC_DEPTH, and within the depth the outline
        // finds definitions at (128 nested modules: two tree levels each).
        const DEPTH: usize = 100;
        let mut src = String::new();
        for i in 0..DEPTH {
            src.push_str(&format!("pub mod m{i} {{\n"));
        }
        for _ in 0..DEPTH {
            src.push_str("}\n");
        }
        let symbols = crate::outline::extract(&src, "rust");
        assert_eq!(symbols.len(), DEPTH, "the outline itself lost modules");

        let items = build_file(&src, "rust");
        let (deepest, count) = depth_and_count(&items);
        // The assertion that was missing: the real wire envelope round-trips.
        let back = round_trips(items);
        assert!(
            back.is_ok(),
            "the client cannot parse its own Docs frame: {:?}",
            back.err()
        );
        assert!(
            deepest <= MAX_DOC_DEPTH,
            "docs nest {deepest} levels, past the cap"
        );
        // Folded, not dropped: every symbol still has a row on the Docs page.
        assert_eq!(count, DEPTH, "folding lost {} items", DEPTH - count);
    }

    /// Minified peers must remain peers even though they share a source line.
    #[test]
    fn a_minified_one_liner_does_not_chain_past_the_cap() {
        const N: usize = 200;
        let src: String = (0..N).map(|i| format!("function f{i}(){{}}")).collect();
        let items = build_file(&src, "javascript");
        let (deepest, count) = depth_and_count(&items);
        let back = round_trips(items);
        assert!(
            back.is_ok(),
            "the client cannot parse its own Docs frame: {:?}",
            back.err()
        );
        assert_eq!(deepest, 0, "independent functions were nested together");
        assert_eq!(count, N, "folding lost {} items", N - count);
    }
}

#[cfg(test)]
mod visibility_tests {
    use super::*;

    fn find<'a>(items: &'a [DocItem], name: &str) -> &'a DocItem {
        items
            .iter()
            .find(|i| i.name == name)
            .unwrap_or_else(|| panic!("no item {name} in {items:?}"))
    }

    /// A top-level declaration and a class member follow opposite defaults.
    /// Judging both by the member rule ("public unless marked private") put
    /// every unexported helper into the default public-only Docs view.
    #[test]
    fn top_level_js_needs_export_but_members_do_not() {
        let src = "\
export function shown() {}
function internalOnly() {}
export class Widget {
  render() {}
  private hidden() {}
}
";
        let items = build_file(src, "typescript");
        assert!(find(&items, "shown").public);
        assert!(!find(&items, "internalOnly").public, "{items:?}");

        let widget = find(&items, "Widget");
        assert!(widget.public);
        assert!(find(&widget.children, "render").public);
        assert!(!find(&widget.children, "hidden").public);
    }

    /// Exporting through a separate statement still counts, so requiring the
    /// keyword on the declaration does not hide a real public API.
    /// A constructor's parameter properties are not its modifiers; a
    /// decorated member's are after its decorators.
    #[test]
    fn a_ts_members_access_is_read_before_its_name() {
        let src = "\
export class Cart {
  constructor(private readonly store: Store, public id: string) {}
  @Input() private hidden: string;
  @Output() shown = new EventEmitter();
  private at() {}
  format(privateKey: string) {}
}
";
        let items = build_file(src, "typescript");
        let cart = find(&items, "Cart");
        assert!(find(&cart.children, "constructor").public, "{items:?}");
        assert!(!find(&cart.children, "hidden").public, "{items:?}");
        assert!(find(&cart.children, "shown").public, "{items:?}");
        assert!(!find(&cart.children, "at").public, "{items:?}");
        assert!(find(&cart.children, "format").public, "{items:?}");
    }

    /// Only `pub` is API: `pub(self)` is private by another name, and
    /// `pub(crate)`, `pub(super)` are the crate's own, as rustdoc has them.
    #[test]
    fn rust_only_a_plain_pub_is_public() {
        let src = "pub(self) fn a() {}\npub(in self) fn b() {}\npub(crate) fn c() {}\npub fn d() {}\nfn e() {}\npub ( super ) fn f() {}\n";
        let items = build_file(src, "rust");
        let public: Vec<(&str, bool)> = items.iter().map(|i| (i.name.as_str(), i.public)).collect();
        assert_eq!(
            public,
            [
                ("a", false),
                ("b", false),
                ("c", false),
                ("d", true),
                ("e", false),
                ("f", false)
            ]
        );
    }

    /// A struct's fields and an enum's variants are its members, with their
    /// docs, as public as Rust has them: a field by its own `pub`, a variant
    /// (and a variant's fields) as its enum. A trait's constants are as
    /// public as the trait; a `static` is listed as one; `#[doc(hidden)]`
    /// is no API; a macro's signature is its name, not its rules.
    #[test]
    fn rust_members_and_attributes_are_read_as_rustdoc_reads_them() {
        let src = "/// A point.\npub struct Point {\n    /// Across.\n    pub x: f64,\n    y: f64,\n    #[doc(hidden)]\n    pub z: f64,\n}\n/// A shape.\npub enum Shape {\n    /// Round.\n    Circle { r: f64 },\n    Square(f64),\n}\nenum Private { A }\npub trait Limit {\n    /// The most.\n    const MAX: u32;\n}\n/// Errors seen.\npub static SEEN: u32 = 0;\n#[doc(hidden)]\npub fn internal() {}\n#[macro_export]\nmacro_rules! shout {\n    ($x:expr) => { $x };\n}\nmacro_rules! quiet { () => {} }\n";
        let items = build_file(src, "rust");
        let point = find(&items, "Point");
        let fields: Vec<(&str, &str, &str, bool)> = point
            .children
            .iter()
            .map(|c| (c.name.as_str(), c.kind.as_str(), c.doc.as_str(), c.public))
            .collect();
        assert_eq!(
            fields,
            [
                ("x", "field", "Across.", true),
                ("y", "field", "", false),
                ("z", "field", "", false)
            ]
        );
        assert_eq!(find(&point.children, "x").signature, "pub x: f64");
        let shape = find(&items, "Shape");
        let circle = find(&shape.children, "Circle");
        assert_eq!(
            (circle.kind.as_str(), circle.doc.as_str()),
            ("variant", "Round.")
        );
        assert_eq!(circle.signature, "Circle");
        assert!(circle.public && find(&circle.children, "r").public);
        assert_eq!(find(&shape.children, "Square").signature, "Square(f64)");
        assert!(!find(&find(&items, "Private").children, "A").public);
        assert!(find(&find(&items, "Limit").children, "MAX").public);
        let seen = find(&items, "SEEN");
        assert_eq!(
            (seen.kind.as_str(), seen.doc.as_str()),
            ("static", "Errors seen.")
        );
        assert!(!find(&items, "internal").public);
        let shout = find(&items, "shout");
        assert_eq!(shout.signature, "macro_rules! shout");
        assert!(shout.public);
        assert!(!find(&items, "quiet").public);
    }

    /// A Lean `module`: a declaration is public only marked `public` or in
    /// a `public section`; a file of no module, unless `private`.
    #[test]
    fn a_lean_modules_declarations_are_private_unless_made_public() {
        let src = "module\n\npublic import Std\n\ndef hidden : Nat := 1\npublic def shown : Nat := 2\n\n@[expose] public section\n\ndef inside : Nat := 3\nprivate def secret : Nat := 4\n\nend\n\ndef after : Nat := 5\n";
        let items = build_file(src, "lean");
        let public = |name: &str| find(&items, name).public;
        assert!(!public("hidden"), "{items:#?}");
        assert!(public("shown"));
        assert!(public("inside"));
        assert!(!public("secret"));
        assert!(!public("after"));
        let plain = build_file(
            "def open_ : Nat := 1\nprivate def closed : Nat := 2\n",
            "lean",
        );
        assert!(find(&plain, "open_").public);
        assert!(!find(&plain, "closed").public);
    }

    /// A Swift library's API is what it says `public` or `open`, its
    /// public protocols' requirements and enums' cases, a `public
    /// extension`'s members; an app's is all it does not keep `private`.
    #[test]
    fn swift_public_api_of_a_library_and_of_an_app() {
        let src = include_str!("../tests/fixtures/langs/a.swift");
        let items = build_file(src, "swift");
        let priced = find(&items, "Priced");
        assert!(priced.public, "{items:#?}");
        assert!(find(&priced.children, "price").public);
        let kind = find(&items, "Kind");
        assert!(find(&kind.children, "food").public);
        assert!(!find(&kind.children, "taxed").public);
        let item = find(&items, "Item");
        assert!(find(&item.children, "init").public);
        assert!(!find(&item.children, "free").public);
        assert!(!find(&items, "GiftCart").public);
        assert!(!find(&items, "rounded").public);
        let app = "struct Cart {\n    var items: [Int] = []\n    func add() {}\n    private func check() {}\n}\nfileprivate func helper() {}\nextension Cart {\n    func clear() {}\n}\n";
        let items = build_file(app, "swift");
        let cart = find(&items, "Cart");
        assert!(
            cart.public && find(&cart.children, "add").public,
            "{items:#?}"
        );
        assert!(!find(&cart.children, "check").public);
        assert!(!find(&items, "helper").public);
        let ext = items
            .iter()
            .find(|i| i.kind == "impl")
            .expect("the extension");
        assert!(find(&ext.children, "clear").public, "{items:#?}");
    }

    /// A function's nested helpers are its locals, whatever their names.
    #[test]
    fn a_functions_nested_definitions_are_not_public() {
        let py = "def outer():\n    def helper():\n        pass\n    class Local:\n        def run(self):\n            pass\n    return helper\n\nclass Shop:\n    def total(self):\n        def add(a, b):\n            return a + b\n        return 0\n";
        let items = build_file(py, "python");
        let outer = find(&items, "outer");
        assert!(outer.public);
        assert!(!find(&outer.children, "helper").public, "{items:?}");
        assert!(!find(&outer.children, "Local").public, "{items:?}");
        let shop = find(&items, "Shop");
        let total = find(&shop.children, "total");
        assert!(total.public);
        assert!(!find(&total.children, "add").public, "{items:?}");
        let dart = "void outer() {\n  int helper() => 1;\n  helper();\n}\n";
        let items = build_file(dart, "dart");
        let outer = find(&items, "outer");
        assert!(outer.public);
        assert!(!find(&outer.children, "helper").public, "{items:?}");
    }

    #[test]
    fn a_separate_export_statement_marks_the_declaration_public() {
        let src = "\
function alpha() {}
function beta() {}
function unexported() {}
export { alpha, beta as renamed };
";
        let items = build_file(src, "javascript");
        assert!(find(&items, "alpha").public);
        assert!(find(&items, "beta").public);
        assert!(!find(&items, "unexported").public, "{items:?}");
    }

    /// The other two ways a JS file names an existing declaration as its API.
    /// Missing them hid a module's real entry point from the Docs view.
    #[test]
    fn default_and_commonjs_exports_count() {
        let src = "\
function helper() {}
export default helper;
function shipped() {}
exports.shipped = shipped;
function listed() {}
module.exports = {
  listed
};
";
        let items = build_file(src, "javascript");
        for name in ["helper", "shipped", "listed"] {
            assert!(find(&items, name).public, "{name} in {items:?}");
        }
    }

    /// `export { … } from "…"` re-exports another module's names, so a local
    /// declaration that merely shares one is NOT part of this file's API —
    /// and neither is one named after a word in the specifier.
    #[test]
    fn a_re_export_does_not_publish_unrelated_locals() {
        let src = "\
function outer() {}
function from() {}
function dep() {}
export { outer } from \"./dep\";
";
        let items = build_file(src, "javascript");
        for name in ["outer", "from", "dep"] {
            assert!(!find(&items, name).public, "{name} in {items:?}");
        }
    }

    /// An `as` rename publishes the LOCAL name. The alias names nothing in
    /// this file, so a local that happens to match it stays private.
    #[test]
    fn an_alias_does_not_publish_a_local_of_the_same_name() {
        let src = "\
function beta() {}
function renamed() {}
export { beta as renamed };
";
        let items = build_file(src, "javascript");
        assert!(find(&items, "beta").public);
        assert!(!find(&items, "renamed").public, "{items:?}");
    }

    /// `module.exports = function () {` is not an object literal, so the
    /// scan must stop at that line instead of swallowing the body and
    /// publishing every local inside it.
    #[test]
    fn a_commonjs_function_body_is_not_swallowed() {
        let src = "\
function hidden() {}
module.exports = function () {
  return hidden();
};
";
        let items = build_file(src, "javascript");
        assert!(!find(&items, "hidden").public, "{items:?}");
    }

    /// Nesting is source-range containment, so a local declared inside a
    /// function has a parent. Judging it by the CLASS-MEMBER rule published
    /// every helper of an exported function as public API.
    #[test]
    fn locals_of_an_exported_function_are_not_members() {
        let src = "\
export function outer() {
  function inner() {}
  return inner;
}
";
        let items = build_file(src, "typescript");
        let outer = find(&items, "outer");
        assert!(outer.public);
        assert!(!find(&outer.children, "inner").public, "{items:?}");
    }

    /// A C++ file exercising every input the section fold walks over:
    /// both type defaults, all three access labels, a label AFTER the member it
    /// does not govern, a nested type whose labels must not leak out to the
    /// enclosing class, a same-line `{ }` pair, and braces inside a body.
    const CPP_SAMPLE: &str = "\
class Outer {
  void implicit_private();
public:
  void shown();
  struct Inner {
    void inner_default();
  private:
    void inner_hidden();
  };
  void after_nested() { if (x) { y(); } }
protected:
  void guarded();
private:
  void hidden();
};

struct S {
  void s_default();
private:
  void s_hidden();
public:
  void s_back();
};
";

    /// Every item's dotted path and public flag, in document order. Walked with
    /// an explicit stack for the same reason `build_file` assembles with one:
    /// the nesting depth belongs to the source, not to this test.
    fn flat(items: &[DocItem]) -> Vec<(String, bool)> {
        let mut out = Vec::new();
        let mut todo: Vec<(String, &DocItem)> =
            items.iter().rev().map(|i| (String::new(), i)).collect();
        while let Some((prefix, item)) = todo.pop() {
            let path = format!("{prefix}{}", item.name);
            out.push((path.clone(), item.public));
            let nested = format!("{path}.");
            for c in item.children.iter().rev() {
                todo.push((nested.clone(), c));
            }
        }
        out
    }

    /// Pinned against the output of the per-member rescan, captured before the
    /// fold was carried forward across members. That rewrite is a pure
    /// performance change, so every verdict here must stay exactly as it was.
    #[test]
    fn cpp_visibility_is_exactly_what_the_per_member_scan_produced() {
        let got = flat(&build_file(CPP_SAMPLE, "cpp"));
        let want: Vec<(String, bool)> = [
            ("Outer", true),
            ("Outer.implicit_private", false),
            ("Outer.shown", true),
            ("Outer.Inner", true),
            ("Outer.Inner.inner_default", true),
            ("Outer.Inner.inner_hidden", false),
            // The nested type's `private:` must not leak back out to Outer.
            ("Outer.after_nested", true),
            ("Outer.guarded", false),
            ("Outer.hidden", false),
            ("S", true),
            ("S.s_default", true),
            ("S.s_hidden", false),
            ("S.s_back", true),
        ]
        .into_iter()
        .map(|(n, p)| (n.to_string(), p))
        .collect();
        assert_eq!(got, want);
    }

    /// One class, many members. Deciding each member's section by rescanning
    /// from the class declaration is quadratic in the member count, with no cap
    /// on either side: a 512 KiB header of this shape measured at ~11 s in
    /// release. The fold visits each line of the class once no matter how many
    /// members read it — asserted on the lines folded (a restart per member
    /// folds ~N²/2 = 72M here), not on a wall clock. Output is asserted too,
    /// so a faster wrong answer fails.
    /// A type's references are read from its own body: read from the
    /// whole file for each type, a file of many small types took time
    /// quadratic in its length. Measured as work, not on a clock.
    #[test]
    fn a_file_of_many_types_is_not_read_once_per_type() {
        const N: usize = 6_000;
        let src: String = (0..N)
            .map(|i| format!("pub struct S{i} {{ a: A{i} }}\n"))
            .collect();
        let (items, read) = crate::outline::work::measure(|| build_file(&src, "rust"));
        assert_eq!(items.len(), N);
        assert!(
            items[7].refs.contains(&"A7".to_string()),
            "{:?}",
            items[7].refs
        );
        assert!(
            read <= 8 * N,
            "read {read} lines of a {N}-line file: once per type"
        );
    }

    #[test]
    fn a_class_with_many_members_is_not_rescanned_per_member() {
        const N: usize = 12_000;
        let mut src = String::from("class K {\n");
        for i in 0..N {
            // Half the members sit after a `private:` label, so the assertion
            // below pins the section fold and not just "it returned".
            if i == N / 2 {
                src.push_str("private:\n");
            }
            src.push_str(&format!("  int m{i}();\n"));
        }
        src.push_str("};\n");

        let (items, folded) = crate::outline::work::measure(|| build_file(&src, "cpp"));

        let k = find(&items, "K");
        assert_eq!(k.children.len(), N, "outline lost members");
        let public = k.children.iter().filter(|c| c.public).count();
        // `class` starts private, so nothing before the label is public either.
        assert_eq!(public, 0, "section fold changed its verdicts");
        // Every pass `build_file` counts (the section fold, the doc index) is
        // one pass over the lines; a restart per member is thousands.
        let lines = src.lines().count();
        assert!(
            folded <= 4 * lines,
            "scanned {folded} lines of a {lines}-line class: a rescan per member"
        );
    }

    /// Java, C and C++ all say what is private; answering `true` for every
    /// language without a special case published all of it.
    #[test]
    fn c_family_private_symbols_are_not_public() {
        let java = build_file(
            "public class A {\n  private void hidden() {}\n  public void shown() {}\n}\n",
            "java",
        );
        let a = find(&java, "A");
        assert!(a.public);
        assert!(!find(&a.children, "hidden").public, "{java:?}");
        assert!(find(&a.children, "shown").public, "{java:?}");

        let c = build_file(
            "static int hidden(void) { return 1; }\nint shown(void) { return 2; }\n",
            "c",
        );
        assert!(!find(&c, "hidden").public, "{c:?}");
        assert!(find(&c, "shown").public, "{c:?}");

        // C++ access is section-based, and `class` starts out private.
        let cpp = build_file(
            "class A {\n  void implicitly_private();\npublic:\n  void shown();\nprivate:\n  void hidden();\n};\n",
            "cpp",
        );
        let a = find(&cpp, "A");
        assert!(!find(&a.children, "implicitly_private").public, "{cpp:?}");
        assert!(find(&a.children, "shown").public, "{cpp:?}");
        assert!(!find(&a.children, "hidden").public, "{cpp:?}");

        // A `struct` starts out public.
        let cpp = build_file(
            "struct B {\n  void shown();\nprivate:\n  void hidden();\n};\n",
            "cpp",
        );
        let b = find(&cpp, "B");
        assert!(find(&b.children, "shown").public, "{cpp:?}");
        assert!(!find(&b.children, "hidden").public, "{cpp:?}");
    }
}

#[cfg(test)]
mod surface_tests {
    use super::*;

    fn find<'a>(items: &'a [DocItem], name: &str) -> &'a DocItem {
        items
            .iter()
            .find(|i| i.name == name)
            .unwrap_or_else(|| panic!("no item {name} in {items:?}"))
    }

    #[test]
    fn same_line_declarations_keep_their_own_signatures_and_parents() {
        let items = build_file("pub fn z() {} pub fn a() {}", "rust");
        assert_eq!(items.len(), 2, "{items:?}");
        assert_eq!(items[0].name, "z");
        assert_eq!(items[0].signature, "pub fn z()");
        assert_eq!(items[1].name, "a");
        assert_eq!(items[1].signature, "pub fn a()");
        assert!(items.iter().all(|i| i.children.is_empty()));

        let items = build_file(
            "export class Z { private x(): void {} public y(): void {} } export class A {}",
            "typescript",
        );
        assert_eq!(items.len(), 2, "{items:?}");
        let z = find(&items, "Z");
        assert_eq!(z.signature, "export class Z");
        assert_eq!(z.children.len(), 2, "{items:?}");
        let x = find(&z.children, "x");
        let y = find(&z.children, "y");
        assert_eq!(x.signature, "private x(): void");
        assert_eq!(y.signature, "public y(): void");
        assert!(!x.public);
        assert!(y.public);
        assert!(x.children.is_empty() && y.children.is_empty());

        let items = build_file(
            "export class A { run(): void {} } export class B { run(): void {} }",
            "typescript",
        );
        assert_eq!(items.len(), 2, "{items:?}");
        for class in ["A", "B"] {
            assert_eq!(find(&items, class).children.len(), 1, "{items:?}");
            assert_eq!(find(&items, class).children[0].name, "run");
        }
    }

    #[test]
    fn declaration_signatures_keep_literal_punctuation_and_multiline_parameters() {
        let items = build_file("def f(\n    x=\"{;\",\n    y=1,\n):\n    pass\n", "python");
        assert_eq!(find(&items, "f").signature, "def f( x=\"{;\", y=1, ):");
        let items = build_file("pub fn f(\n    x: i32,\n) -> i32 { x }\n", "rust");
        assert_eq!(find(&items, "f").signature, "pub fn f( x: i32, ) -> i32");
        let items = build_file("pub struct X(u32);", "rust");
        assert_eq!(find(&items, "X").signature, "pub struct X(u32)");
        let items = build_file("/** API docs. */\nexport\nfunction f() {}", "typescript");
        assert_eq!(find(&items, "f").signature, "export function f()");
        assert_eq!(find(&items, "f").doc, "API docs.");
        assert!(find(&items, "f").public);
        let items = build_file("export;\nfunction f() {}", "typescript");
        assert_eq!(find(&items, "f").signature, "function f()");
        assert!(!find(&items, "f").public);
    }

    #[test]
    fn cpp_access_ignores_comments_and_literals_and_reads_same_line_labels() {
        for noise in [
            "// An opening brace: {",
            "/* An opening brace: {\n another { public: */",
            "const char *s = \"{\";",
            "const char *s = R\"tag({ private: })tag\";",
            "char c = '{';",
        ] {
            let src = format!(
                "class A {{\n{noise}\npublic: void shown(); private: void hidden();\n}};\n"
            );
            let items = build_file(&src, "cpp");
            let a = find(&items, "A");
            assert!(find(&a.children, "shown").public, "{src}\n{items:?}");
            assert!(!find(&a.children, "hidden").public, "{src}\n{items:?}");
            assert_eq!(find(&a.children, "shown").signature, "void shown()");
        }
    }

    #[test]
    fn cpp_access_reads_preprocessor_labels_without_leaking_nested_access() {
        let items = build_file(
            "class A {\n#ifdef OPTIONAL\npublic:\n void optional();\n#else\nprivate:\n void alternative();\n#endif\n void after();\n};\nstruct B {\n#if 1\n class Inner { private: void inner(); };\n void shown();\n#endif\n};\n",
            "cpp",
        );
        let a = find(&items, "A");
        assert!(find(&a.children, "optional").public, "{items:?}");
        assert!(!find(&a.children, "alternative").public, "{items:?}");
        assert!(!find(&a.children, "after").public, "{items:?}");
        let b = find(&items, "B");
        assert!(find(&b.children, "shown").public, "{items:?}");
        assert!(
            !find(&find(&b.children, "Inner").children, "inner").public,
            "{items:?}"
        );
    }

    /// A trait's methods carry no `pub` and are exactly as public as the
    /// trait; a trait implementation's methods are part of the type's API.
    #[test]
    fn rust_trait_methods_follow_the_trait() {
        let src = "\
pub trait Shape {
    fn describe(&self) -> String { String::new() }
}
trait Hidden {
    fn secret(&self) {}
}
pub struct Sq;
impl Shape for Sq {
    fn describe(&self) -> String { \"sq\".into() }
}
impl Sq {
    fn helper(&self) {}
    pub fn new() -> Sq { Sq }
}
";
        let items = build_file(src, "rust");
        // An impl's members are its type's, as rustdoc lists them.
        let sq = find(&items, "Sq");
        let names: Vec<&str> = sq.children.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["describe", "helper", "new"], "{items:?}");
        assert!(!items.iter().any(|i| i.name == "new"), "{items:?}");
        let shape = find(&items, "Shape");
        assert!(shape.public);
        assert!(find(&shape.children, "describe").public, "{items:?}");
        let hidden = find(&items, "Hidden");
        assert!(!find(&hidden.children, "secret").public, "{items:?}");
        let impl_describe = sq
            .children
            .iter()
            .find(|i| i.name == "describe" && i.line == 9)
            .expect("the trait impl's method is an item");
        assert!(impl_describe.public, "{items:?}");
        assert!(!find(&sq.children, "helper").public);
        assert!(find(&sq.children, "new").public);
    }

    /// GNU style puts the return type (and `static`) on the line ABOVE the
    /// name. The item's signature, visibility and doc all start there.
    #[test]
    fn gnu_style_c_definitions_keep_their_first_line() {
        let src = "\
/** Public API. */
int
api_call(int x)
{
  return helper(x);
}

/** Internal. */
static int
helper(int x)
{
  return x;
}
";
        let items = build_file(src, "c");
        let api = find(&items, "api_call");
        assert!(api.public);
        assert_eq!(api.signature, "int api_call(int x)");
        assert_eq!(api.doc, "Public API.");
        let helper = find(&items, "helper");
        assert!(!helper.public, "a static definition is internal: {items:?}");
        assert_eq!(helper.signature, "static int helper(int x)");
        assert_eq!(helper.doc, "Internal.");
    }

    /// A one-line `template <…> class` is still a class, private by default.
    #[test]
    fn a_template_clause_does_not_make_a_class_default_public() {
        let src =
            "template <typename T> class Box {\n  void hidden();\npublic:\n  void shown();\n};\n";
        let items = build_file(src, "cpp");
        let b = find(&items, "Box");
        assert!(!find(&b.children, "hidden").public, "{items:?}");
        assert!(find(&b.children, "shown").public, "{items:?}");
        assert_eq!(
            without_template_clause("template <class A, class B<C>> struct S"),
            "struct S"
        );
        assert_eq!(without_template_clause("class K"), "class K");
    }

    /// Only an exported object's TOP-LEVEL entries are exported; a helper the
    /// exported method merely calls is not.
    #[test]
    fn commonjs_object_exports_publish_their_entries_only() {
        let src = "\
function helper() {}
function helper2() {}
function shorthand() {}
function internal() {}
module.exports = {
  run() { helper(); internal(); },
  other: helper2,
  shorthand,
  arrow: () => internal(),
};
";
        let items = build_file(src, "javascript");
        for name in ["helper2", "shorthand", "run", "arrow"] {
            assert!(find(&items, name).public, "{name} in {items:?}");
        }
        for name in ["helper", "internal"] {
            assert!(!find(&items, name).public, "{name} leaked: {items:?}");
        }

        let src = "function helper() {}\nexports.run = function () { return helper(); };\n";
        let items = build_file(src, "javascript");
        assert!(find(&items, "run").public, "{items:?}");
        assert!(!find(&items, "helper").public, "{items:?}");
    }

    /// A file that ends inside an export clause still exports what it names.
    #[test]
    fn an_unterminated_export_clause_at_eof_still_counts() {
        let src = "function alpha() {}\nfunction beta() {}\nexport {\n  alpha,\n  beta";
        let items = build_file(src, "javascript");
        assert!(find(&items, "alpha").public, "{items:?}");
        assert!(find(&items, "beta").public, "{items:?}");
    }

    /// Accumulating a long export clause is linear: the running brace count
    /// replaced a re-count of the whole accumulated text on every line — which
    /// scanned ~N²/2 lines' worth of text (≈800M bytes here). Asserted on the
    /// bytes brace-counted, not on a wall clock.
    #[test]
    fn a_long_export_clause_is_linear() {
        // Inside MAX_EXPORT_LINES, so the whole clause is read.
        const N: usize = 9_000;
        let mut src = String::from("export {\n");
        for i in 0..N {
            src.push_str(&format!("  name_number_{i},\n"));
        }
        src.push_str("};\n");
        let (names, counted) =
            crate::outline::work::measure(|| reexported_names(&src, Lang::JavaScript));
        assert_eq!(names.len(), N);
        assert!(names.contains(&format!("name_number_{}", N - 1)));
        assert!(
            counted <= src.len(),
            "brace-counted {counted} bytes of a {}-byte file",
            src.len()
        );
    }

    /// A Python module's `__all__` is its API by its own word: the names it
    /// lists, an underscore's or not, and no others at the top level; a
    /// listed class's members still by their names. Without one, or with
    /// one computed, the underscore rule stands.
    #[test]
    fn a_python_modules_all_says_what_it_exports() {
        let src = "__all__ = [\n    \"Cart\",  # the cart\n    '_make',\n]\n__all__ += (\"total\",)\n\n\
                   class Cart:\n    def add(self):\n        pass\n    def _check(self):\n        pass\n\n\
                   def _make():\n    pass\n\ndef total():\n    pass\n\ndef helper():\n    pass\n";
        let items = build_file(src, "python");
        assert!(find(&items, "Cart").public);
        assert!(find(&items, "_make").public, "listed, underscore and all");
        assert!(find(&items, "total").public, "added with +=");
        assert!(!find(&items, "helper").public, "public by name, not listed");
        let cart = find(&items, "Cart");
        assert!(find(&cart.children, "add").public);
        assert!(!find(&cart.children, "_check").public);

        assert_eq!(python_all("x = 1\n"), None);
        assert_eq!(python_all("__all__ = [f.__name__ for f in FNS]\n"), None);
        // Computed, with a string in it: the `'_'` is no name it lists.
        assert_eq!(
            python_all("__all__ = [n for n in dir() if not n.startswith('_')]\n"),
            None
        );
        assert_eq!(python_all("__all__ = ['a'] + base.__all__\n"), None);
        // Added to by a call, as by `+=`.
        let added =
            python_all("__all__ = ['a']\n__all__.extend(['b', 'c'])\n__all__.append('d')\n")
                .unwrap();
        assert_eq!(added.len(), 4, "{added:?}");
        assert_eq!(python_all("__all__ = ['a']\n__all__.extend(names)\n"), None);
        assert_eq!(
            python_all("__all__: list[str] = []\n"),
            Some(HashSet::new())
        );
        assert_eq!(
            python_all("def f():\n    __all__ = ['no']\n"),
            None,
            "a local of that name"
        );
    }

    /// Dunder methods are Python's public protocol, not private helpers.
    #[test]
    fn python_dunders_are_public() {
        let src = "class K:\n    def __init__(self):\n        pass\n    def __repr__(self):\n        pass\n    def _private(self):\n        pass\n    def __mangled(self):\n        pass\n";
        let items = build_file(src, "python");
        let k = find(&items, "K");
        assert!(find(&k.children, "__init__").public);
        assert!(find(&k.children, "__repr__").public);
        assert!(!find(&k.children, "_private").public);
        assert!(!find(&k.children, "__mangled").public);
    }

    #[test]
    fn a_files_own_doc_is_read_per_language() {
        assert_eq!(
            module_doc(
                "//! Debug Adapter Protocol (DAP) support.\n//!\n//! More.\nuse x;\n",
                "rust"
            ),
            "Debug Adapter Protocol (DAP) support.\n\nMore."
        );
        assert_eq!(module_doc("#![allow(x)]\nuse y;\n", "rust"), "");
        // Under a licence header, either kind of comment.
        assert_eq!(
            module_doc(
                "// Copyright Acme.\n// SPDX-License-Identifier: MIT\n\n//! Prices.\nuse x;\n",
                "rust"
            ),
            "Prices."
        );
        assert_eq!(
            module_doc(
                "/*\n * Copyright Acme.\n */\n/* MIT */\n#![deny(missing_docs)]\n//! Prices.\n",
                "rust"
            ),
            "Prices."
        );
        // A block doc, a doc attribute, a README the crate includes, past
        // other attributes — in order, as rustdoc joins them.
        assert_eq!(
            module_doc(
                "/*!\n * Prices.\n *\n *     let p = 1;\n */\n#![deny(missing_docs)]\n#![doc = \"More.\"]\nuse x;\n",
                "rust"
            ),
            "Prices.\n\n    let p = 1;\nMore."
        );
        let readme = |path: &str| (path == "../README.md").then(|| "# Shop\n\nSells.".to_string());
        assert_eq!(
            module_doc_with(
                "#![doc = include_str!(\"../README.md\")]\n#![cfg_attr(docsrs, feature(doc_cfg))]\npub mod a;\n",
                "rust",
                &readme
            ),
            "# Shop\n\nSells."
        );
        assert_eq!(
            module_doc_with(
                "#![cfg_attr(\n    docsrs,\n    doc = include_str!(\"../README.md\")\n)]\nuse x;\n",
                "rust",
                &readme
            ),
            "# Shop\n\nSells."
        );
        // Not read where nothing reads it, and not mistaken for a doc.
        assert_eq!(
            module_doc("#![doc = include_str!(\"../README.md\")]\n", "rust"),
            ""
        );
        assert_eq!(
            module_doc(
                "#![doc(html_root_url = \"https://x\")]\n#![no_std]\n",
                "rust"
            ),
            ""
        );
        // Code, or an item's doc, still ends the search.
        assert_eq!(module_doc("// Copyright.\nuse x;\n//! Late.\n", "rust"), "");
        assert_eq!(module_doc("/** Of f. */\n//! Late.\n", "rust"), "");
        assert_eq!(
            module_doc("/// An item's doc, not the file's.\nfn f() {}\n", "rust"),
            ""
        );
        assert_eq!(
            module_doc(
                "#!/usr/bin/env python\n# coding: utf-8\n\n\"\"\"The catalog.\n\nMore.\"\"\"\nimport x\n",
                "python"
            ),
            "The catalog.\n\nMore."
        );
        assert_eq!(module_doc("'''Orders.'''\n", "python"), "Orders.");
        assert_eq!(
            module_doc("import x\n\"\"\"Not first.\"\"\"\n", "python"),
            ""
        );
        assert_eq!(
            module_doc(
                "// Copyright.\n\n// Package shop prices orders.\n// Carts too.\npackage shop\n",
                "go"
            ),
            "Package shop prices orders.\nCarts too."
        );
        assert_eq!(
            module_doc("/** Licence. */\nexport const a = 1;\n", "typescript"),
            ""
        );
    }
}
