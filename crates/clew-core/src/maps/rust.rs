//! Rust's maps:
//!
//! - **traits** — each type and the traits it implements (`impl Trait for
//!   Type`) or derives (`#[derive(…)]`);
//! - **unsafe code** — each `unsafe fn`, `unsafe impl`, `unsafe trait` and
//!   `unsafe { … }` block, and the project's unsafe functions each block
//!   calls;
//! - **public API** — each module (file) and the items it makes `pub`
//!   (`pub(crate)` and the like are not the API), and what it re-exports
//!   (`pub use`).

use clew_protocol::ProjectMap;
use tree_sitter::Node;

use super::{Corpus, MapBuilder, all_of, ancestor, line, text};
use crate::highlight::Lang;

/// Whose files these maps read: Rust's, and Rattle's, which writes its
/// traits, impls, `unsafe` and `pub` as Rust does (a Rattle crate holds
/// both, `.rt` beside `.rs`).
const RUST_LIKE: &[Lang] = &[Lang::Rust, Lang::Rattle];

pub fn maps(corpus: &Corpus) -> Vec<ProjectMap> {
    let mut out = Vec::new();
    out.extend(traits(corpus));
    out.extend(unsafe_code(corpus));
    out.extend(public_api(corpus));
    out
}

/// A type as an impl names it, its generics dropped (`Vec<T>` → `Vec`,
/// `&'a mut Foo` → `Foo`): any lifetime is passed over, not only `'_` — an
/// `impl From<&'a str> for &'a Cfg` drew a type named `'a Cfg`.
fn type_name(written: &str) -> String {
    let mut t = written.trim();
    loop {
        let before = t;
        t = t.trim_start_matches('&').trim_start();
        if let Some(rest) = t.strip_prefix('\'') {
            t = rest
                .trim_start_matches(|c: char| c == '_' || c.is_alphanumeric())
                .trim_start();
        }
        for prefix in ["mut ", "dyn "] {
            if let Some(rest) = t.strip_prefix(prefix) {
                t = rest.trim_start();
            }
        }
        if t == before {
            break;
        }
    }
    let t = t.split('<').next().unwrap_or(t);
    t.rsplit("::").next().unwrap_or(t).trim().to_string()
}

/// What an attribute derives: `#[derive(A, B)]`'s `A` and `B`, with no
/// condition; `#[cfg_attr(feature = "serde", derive(Serialize))]`'s
/// `Serialize`, under its condition.
fn derives(attribute: &str) -> Vec<(String, bool)> {
    let inner = attribute
        .trim()
        .trim_start_matches("#[")
        .trim_end_matches(']')
        .trim();
    let list = |args: &str| -> Vec<String> {
        args.trim()
            .trim_start_matches('(')
            .trim_end_matches(')')
            .split(',')
            .map(type_name)
            .filter(|d| !d.is_empty())
            .collect()
    };
    // `derive(…)` itself: `#[derivative(Debug)]` and `#[derive_where(Clone)]`
    // begin with the word and derive nothing here — read as it, they drew
    // a trait named `ative(Debug`.
    let derive = |attr: &'_ str| -> Option<String> {
        let args = attr.trim().strip_prefix("derive")?.trim_start();
        args.starts_with('(').then(|| args.to_string())
    };
    if let Some(args) = derive(inner) {
        return list(&args).into_iter().map(|d| (d, false)).collect();
    }
    let Some(args) = inner
        .strip_prefix("cfg_attr")
        .map(|a| a.trim().trim_start_matches('(').trim_end_matches(')'))
    else {
        return Vec::new();
    };
    // The attributes after its condition: split where no bracket is open.
    let mut parts = Vec::new();
    let (mut depth, mut start, mut quoted) = (0usize, 0usize, false);
    for (i, c) in args.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '(' | '[' if !quoted => depth += 1,
            ')' | ']' if !quoted => depth = depth.saturating_sub(1),
            ',' if !quoted && depth == 0 => {
                parts.push(&args[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&args[start..]);
    parts
        .into_iter()
        .skip(1)
        .filter_map(derive)
        .flat_map(|args| list(&args))
        .map(|d| (d, true))
        .collect()
}

fn traits(corpus: &Corpus) -> Option<ProjectMap> {
    let mut map = MapBuilder::new(
        "rust.traits",
        "Traits and Derives",
        "each type and an arrow to each trait it implements (impl Trait for Type) or derives",
    );
    for source in corpus.in_langs(RUST_LIKE) {
        let Some(tree) = source.tree() else {
            continue;
        };
        let src = source.text.as_str();
        let root = tree.root_node();
        for item in all_of(root, "impl_item") {
            let (Some(trait_), Some(ty)) = (
                item.child_by_field_name("trait"),
                item.child_by_field_name("type"),
            ) else {
                continue;
            };
            let t = type_name(text(ty, src));
            let tr = type_name(text(trait_, src));
            let from = map.node("type", &t, &t);
            let to = map.node("trait", &tr, &tr);
            let label = if text(item, src).trim_start().starts_with("unsafe") {
                "unsafe impl"
            } else {
                "impl"
            };
            map.edge(from, to, label);
            map.add_detail(
                to,
                &format!("impl for {t} at {}:{}", source.rel, line(item)),
            );
        }
        for attribute in all_of(root, "attribute_item") {
            let derived = derives(text(attribute, src));
            if derived.is_empty() {
                continue;
            }
            // The item the attribute is on: the next sibling that is no
            // attribute or comment.
            let mut next = attribute.next_named_sibling();
            while let Some(n) = next {
                if !matches!(
                    n.kind(),
                    "attribute_item" | "line_comment" | "block_comment"
                ) {
                    break;
                }
                next = n.next_named_sibling();
            }
            let Some(item) =
                next.filter(|n| matches!(n.kind(), "struct_item" | "enum_item" | "union_item"))
            else {
                continue;
            };
            let Some(name) = item.child_by_field_name("name") else {
                continue;
            };
            let t = text(name, src).to_string();
            let from = map.node("type", &t, &t);
            map.place(from, &source.rel, line(item));
            for (derived, conditional) in derived {
                let to = map.node("trait", &derived, &derived);
                map.edge(
                    from,
                    to,
                    if conditional {
                        "derive (cfg)"
                    } else {
                        "derive"
                    },
                );
            }
        }
    }
    // Where each type and trait is defined — the definitions indexed only
    // when there is one to place.
    if map.is_empty() {
        return None;
    }
    let defs = corpus.defs();
    for at in 0.. {
        let Some(node) = map.get(at) else {
            break;
        };
        if node.file.is_empty() {
            let label = node.label.clone();
            if let Some(def) = defs.named_in(&label, RUST_LIKE).iter().find(|d| {
                matches!(
                    d.kind.as_str(),
                    "struct" | "enum" | "trait" | "union" | "type"
                )
            }) {
                let (rel, line) = (def.rel.clone(), def.line);
                map.place(Some(at), &rel, line);
            }
        }
    }
    map.finish()
}

fn fn_name(node: Node<'_>, src: &str) -> String {
    ancestor(node, &["function_item"])
        .and_then(|f| f.child_by_field_name("name"))
        .map(|n| text(n, src).to_string())
        .unwrap_or_else(|| "<item>".into())
}

fn unsafe_code(corpus: &Corpus) -> Option<ProjectMap> {
    // The project's unsafe functions, by name.
    let mut unsafe_fns: std::collections::BTreeMap<String, (String, usize)> = Default::default();
    for source in corpus.in_langs(RUST_LIKE) {
        if let Some(tree) = source.tree() {
            for f in all_of(tree.root_node(), "function_item") {
                let modifiers = all_of(f, "function_modifiers");
                let is_unsafe = modifiers.first().is_some_and(|m| {
                    m.parent() == Some(f) && text(*m, &source.text).contains("unsafe")
                });
                if is_unsafe && let Some(name) = f.child_by_field_name("name") {
                    unsafe_fns.insert(
                        text(name, &source.text).to_string(),
                        (source.rel.clone(), line(f)),
                    );
                }
            }
        }
    }
    let mut map = MapBuilder::new(
        "rust.unsafe",
        "Unsafe Code",
        "each unsafe fn, unsafe impl, unsafe trait and unsafe block, with an arrow from each block to each of the project's unsafe functions it calls",
    );
    for (name, (rel, at)) in &unsafe_fns {
        let n = map.node("unsafe fn", &format!("{rel}:{at}"), name);
        map.place(n, rel, *at);
    }
    for source in corpus.in_langs(RUST_LIKE) {
        let Some(tree) = source.tree() else {
            continue;
        };
        let src = source.text.as_str();
        let root = tree.root_node();
        for block in all_of(root, "unsafe_block") {
            let at = map.node(
                "unsafe block",
                &format!("{}:{}", source.rel, line(block)),
                &format!("unsafe in {}", fn_name(block, src)),
            );
            map.place(at, &source.rel, line(block));
            map.detail(
                at,
                text(block, src)
                    .lines()
                    .take(3)
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
            for call in all_of(block, "call_expression") {
                let Some(function) = call.child_by_field_name("function") else {
                    continue;
                };
                let callee = super::last_name(text(function, src));
                if let Some((rel, line)) = unsafe_fns.get(&callee) {
                    let to = map.node("unsafe fn", &format!("{rel}:{line}"), &callee);
                    map.edge(at, to, "calls");
                }
            }
        }
        for item in all_of(root, "impl_item")
            .into_iter()
            .chain(all_of(root, "trait_item"))
        {
            let written = text(item, src);
            // `unsafe impl`, `pub unsafe trait`: the keyword before the item's.
            let head_words: Vec<&str> = written
                .split('{')
                .next()
                .unwrap_or("")
                .split_whitespace()
                .collect();
            let keyword = head_words
                .iter()
                .position(|w| *w == "impl" || *w == "trait" || w.starts_with("impl<"));
            if !keyword.is_some_and(|k| head_words[..k].contains(&"unsafe")) {
                continue;
            }
            let head = written
                .split('{')
                .next()
                .unwrap_or(written)
                .trim()
                .to_string();
            let kind = if item.kind() == "impl_item" {
                "unsafe impl"
            } else {
                "unsafe trait"
            };
            let at = map.node(kind, &format!("{}:{}", source.rel, line(item)), &head);
            map.place(at, &source.rel, line(item));
        }
    }
    map.finish()
}

fn public_api(corpus: &Corpus) -> Option<ProjectMap> {
    let mut map = MapBuilder::new(
        "rust.api",
        "Public API",
        "each module and an arrow to each item it makes pub (not pub(crate)), and to what it re-exports with pub use",
    );
    let sources: Vec<&super::Source> = corpus
        .in_langs(RUST_LIKE)
        .filter(|s| {
            !(s.rel.contains("tests/") || s.rel.contains("examples/") || s.rel.contains("benches/"))
        })
        .collect();
    // A module the crate's root does not reach (`mod internal;`, not
    // `pub mod`) is no API, however `pub` its items: its files are left out.
    let declared: Vec<Vec<(String, bool)>> = sources.iter().map(|s| module_decls(s)).collect();
    let rels: Vec<&str> = sources.iter().map(|s| s.rel.as_str()).collect();
    let hidden = crate::rustapi::unreachable(&rels, |fi, name| {
        declared[fi]
            .iter()
            .find(|(n, _)| n == name)
            .map(|&(_, public)| public)
    });
    for (fi, source) in sources.iter().enumerate() {
        let Some(tree) = source.tree() else {
            continue;
        };
        let src = source.text.as_str();
        let lines: Vec<&str> = src.lines().collect();
        let reachable = hidden.binary_search(&fi).is_err();
        let file_module = crate::rustapi::module_stem(&source.rel)
            .unwrap_or(&source.rel)
            .trim_end_matches("/mod")
            .to_string();
        // The file's items, and those of each inline `pub mod` in it, under
        // that module.
        let mut scopes: Vec<(Node, String)> = vec![(tree.root_node(), file_module)];
        while let Some((scope, module)) = scopes.pop() {
            let mut cursor = scope.walk();
            for item in scope.named_children(&mut cursor) {
                let attrs = crate::rustapi::attrs_above(&lines, line(item));
                // `#[macro_export]` exports a macro at the crate's root,
                // from any module, reached or not.
                let exported_macro = item.kind() == "macro_definition" && attrs.macro_export;
                if attrs.hidden || !(exported_macro || (reachable && plain_pub(item, src))) {
                    continue;
                }
                let m = map.node("module", &module, &module);
                map.place(m, &source.rel, 1);
                if item.kind() == "use_declaration" {
                    let path = text(item, src)
                        .trim_start_matches("pub")
                        .trim()
                        .trim_start_matches("use")
                        .trim()
                        .trim_end_matches(';')
                        .to_string();
                    let to = map.node("re-export", &format!("{module}:{path}"), &path);
                    map.place(to, &source.rel, line(item));
                    map.edge(m, to, "pub use");
                    continue;
                }
                let Some(name) = item.child_by_field_name("name") else {
                    continue;
                };
                let kind = match item.kind() {
                    "macro_definition" => "macro".to_string(),
                    k => k.trim_end_matches("_item").replace('_', " "),
                };
                let label = text(name, src).to_string();
                let at = map.node(&kind, &format!("{module}::{label}"), &label);
                map.place(at, &source.rel, line(item));
                let signature = match item.kind() {
                    "macro_definition" => format!("macro_rules! {label}"),
                    _ => text(item, src)
                        .split(['{', ';'])
                        .next()
                        .unwrap_or("")
                        .trim()
                        .to_string(),
                };
                map.detail(at, signature);
                map.edge(
                    m,
                    at,
                    if exported_macro {
                        "#[macro_export]"
                    } else {
                        "pub"
                    },
                );
                if item.kind() == "mod_item"
                    && let Some(body) = item.child_by_field_name("body")
                {
                    scopes.push((body, format!("{module}::{label}")));
                }
            }
        }
    }
    map.finish()
}

/// Whether `item` is declared plain `pub`: not `pub(crate)` and the like,
/// the crate's own.
fn plain_pub(item: Node<'_>, src: &str) -> bool {
    all_of(item, "visibility_modifier")
        .into_iter()
        .find(|v| v.parent() == Some(item))
        .is_some_and(|v| text(v, src) == "pub")
}

/// The modules `source` declares at its top level, each with whether it is
/// `pub mod`.
fn module_decls(source: &super::Source) -> Vec<(String, bool)> {
    let Some(tree) = source.tree() else {
        return Vec::new();
    };
    let src = source.text.as_str();
    let root = tree.root_node();
    let mut cursor = root.walk();
    root.named_children(&mut cursor)
        .filter(|n| n.kind() == "mod_item")
        .filter_map(|n| {
            let name = text(n.child_by_field_name("name")?, src).to_string();
            Some((name, plain_pub(n, src)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edges(map: &ProjectMap) -> Vec<(String, String, String)> {
        let mut out: Vec<_> = map
            .edges
            .iter()
            .map(|e| {
                (
                    map.nodes[e.from].label.clone(),
                    map.nodes[e.to].label.clone(),
                    e.label.clone(),
                )
            })
            .collect();
        out.sort();
        out
    }

    fn e(a: &str, b: &str, l: &str) -> (String, String, String) {
        (a.into(), b.into(), l.into())
    }

    const LIB: &[(&str, &str)] = &[
        (
            "src/lib.rs",
            "pub mod shapes;\n/// A shape.\n#[derive(Debug, Clone, PartialEq)]\n#[serde(rename_all = \"camelCase\")]\npub struct Circle { r: f64 }\n\nimpl std::fmt::Display for Circle {}\nimpl<T: Shape> Area for Vec<T> {}\nunsafe impl Send for Circle {}\npub(crate) fn helper() {}\npub fn area(c: &Circle) -> f64 { unsafe { raw_area(c) } }\npub use shapes::Square;\nfn private() {}\n",
        ),
        (
            "src/shapes.rs",
            "pub trait Area {}\npub struct Square;\npub unsafe fn raw_area(c: *const Circle) -> f64 { 0.0 }\npub unsafe trait Zeroable {}\n",
        ),
    ];

    #[test]
    fn traits_implemented_and_derived() {
        let maps = maps(&Corpus::of(LIB));
        let traits = maps.iter().find(|m| m.id == "rust.traits").unwrap();
        let got = edges(traits);
        for want in [
            e("Circle", "Debug", "derive"),
            e("Circle", "Clone", "derive"),
            e("Circle", "PartialEq", "derive"),
            e("Circle", "Display", "impl"),
            e("Circle", "Send", "unsafe impl"),
            e("Vec", "Area", "impl"),
        ] {
            assert!(got.contains(&want), "{want:?} in {got:?}");
        }
        let circle = traits.nodes.iter().find(|n| n.label == "Circle").unwrap();
        assert_eq!((circle.file.as_str(), circle.line), ("src/lib.rs", 5));
        let area = traits.nodes.iter().find(|n| n.label == "Area").unwrap();
        assert_eq!(area.file, "src/shapes.rs", "the trait where it is defined");
    }

    /// An attribute that only begins with `derive` (derivative's, or
    /// derive-where's) derives no trait of its name's rest.
    #[test]
    fn an_attribute_named_like_derive_derives_nothing() {
        assert_eq!(derives("#[derive(Debug, Clone)]").len(), 2);
        assert_eq!(derives("#[derive (Debug)]").len(), 1);
        for attribute in [
            "#[derivative(Debug)]",
            "#[derive_where(Clone; T)]",
            "#[cfg_attr(feature = \"x\", derivative(Default))]",
        ] {
            assert_eq!(derives(attribute), [], "{attribute}");
        }
    }

    /// A derive under a condition is one, said so; a lifetime is no part
    /// of a type's name.
    #[test]
    fn derives_under_cfg_attr_and_lifetimes() {
        let maps = maps(&Corpus::of(&[(
            "src/lib.rs",
            "#[cfg_attr(feature = \"serde\", derive(serde::Serialize, Deserialize), allow(x))]\n#[derive(Debug)]\npub struct Cfg;\nimpl<'a> From<&'a str> for &'a Cfg { fn from(_: &str) -> Self { todo!() } }\n",
        )]));
        let traits = maps.iter().find(|m| m.id == "rust.traits").unwrap();
        let got = edges(traits);
        for want in [
            e("Cfg", "Serialize", "derive (cfg)"),
            e("Cfg", "Deserialize", "derive (cfg)"),
            e("Cfg", "Debug", "derive"),
            e("Cfg", "From", "impl"),
        ] {
            assert!(got.contains(&want), "{want:?} in {got:?}");
        }
        assert!(
            !traits.nodes.iter().any(|n| n.label.contains('\'')),
            "{got:?}"
        );
    }

    #[test]
    fn unsafe_code_and_what_it_calls() {
        let maps = maps(&Corpus::of(LIB));
        let u = maps.iter().find(|m| m.id == "rust.unsafe").unwrap();
        let got = edges(u);
        assert_eq!(got, [e("unsafe in area", "raw_area", "calls")]);
        let kinds: Vec<(&str, &str)> = u
            .nodes
            .iter()
            .map(|n| (n.kind.as_str(), n.label.as_str()))
            .collect();
        assert!(
            kinds.contains(&("unsafe impl", "unsafe impl Send for Circle")),
            "{kinds:?}"
        );
        assert!(
            kinds.contains(&("unsafe trait", "pub unsafe trait Zeroable"))
                || kinds
                    .iter()
                    .any(|(k, l)| *k == "unsafe trait" && l.contains("Zeroable")),
            "{kinds:?}"
        );
        assert!(kinds.contains(&("unsafe fn", "raw_area")), "{kinds:?}");
    }

    /// A private module's items are no API; an inline `pub mod`'s are, and
    /// so is a `#[macro_export]` macro wherever it is declared; a
    /// `#[doc(hidden)]` item is not.
    #[test]
    fn the_public_api_is_what_the_crate_root_reaches() {
        let maps = maps(&Corpus::of(&[
            (
                "src/lib.rs",
                "mod internal;\npub mod api {\n    pub fn call() {}\n    fn own() {}\n}\n#[doc(hidden)]\npub fn __private() {}\n",
            ),
            (
                "src/internal.rs",
                "pub fn helper() {}\n#[macro_export]\nmacro_rules! shout { () => {} }\n",
            ),
        ]));
        let api = maps.iter().find(|m| m.id == "rust.api").unwrap();
        let got = edges(api);
        for want in [
            e("src/lib", "api", "pub"),
            e("src/lib::api", "call", "pub"),
            e("src/internal", "shout", "#[macro_export]"),
        ] {
            assert!(got.contains(&want), "{want:?} in {got:?}");
        }
        for gone in ["own", "helper", "__private"] {
            assert!(!got.iter().any(|(_, b, _)| b == gone), "{gone} in {got:?}");
        }
    }

    /// A Rattle crate's maps are read as a Rust one's: a trait is placed
    /// where its `.rt` file defines it — never at a definition of the same
    /// name in a file of another language — a module is named without its
    /// file's ending, and what a module the root keeps to itself declares
    /// is no API.
    #[test]
    fn a_rattle_crates_maps_are_read_as_rusts() {
        let maps = maps(&Corpus::of(&[
            (
                "kit/src/lib.rt",
                "mod internal;\npub mod shapes;\n#[derive(Drop)]\npub struct Circle { r: u32 }\nimpl shapes::Area for Circle as ByRadius {}\n",
            ),
            ("kit/src/shapes.rt", "pub trait Area {}\npub fn unit() {}\n"),
            ("kit/src/internal.rt", "pub fn helper() {}\n"),
            ("kit/specs/Lib.antt", "pub Area : Type 0\nArea = Area\n"),
        ]));
        let traits = maps.iter().find(|m| m.id == "rust.traits").unwrap();
        let got = edges(traits);
        for want in [e("Circle", "Drop", "derive"), e("Circle", "Area", "impl")] {
            assert!(got.contains(&want), "{want:?} in {got:?}");
        }
        let area = traits.nodes.iter().find(|n| n.label == "Area").unwrap();
        assert_eq!((area.file.as_str(), area.line), ("kit/src/shapes.rt", 1));
        let api = maps.iter().find(|m| m.id == "rust.api").unwrap();
        let got = edges(api);
        assert!(got.contains(&e("kit/src/shapes", "unit", "pub")), "{got:?}");
        assert!(!got.iter().any(|(_, b, _)| b == "helper"), "{got:?}");
    }

    #[test]
    fn the_public_api_by_module() {
        let maps = maps(&Corpus::of(LIB));
        let api = maps.iter().find(|m| m.id == "rust.api").unwrap();
        let got = edges(api);
        for want in [
            e("src/lib", "Circle", "pub"),
            e("src/lib", "area", "pub"),
            e("src/lib", "shapes", "pub"),
            e("src/lib", "shapes::Square", "pub use"),
            e("src/shapes", "Area", "pub"),
            e("src/shapes", "raw_area", "pub"),
        ] {
            assert!(got.contains(&want), "{want:?} in {got:?}");
        }
        assert!(
            !got.iter().any(|(_, b, _)| b == "helper" || b == "private"),
            "{got:?}"
        );
        let area = api.nodes.iter().find(|n| n.label == "area").unwrap();
        assert_eq!(area.detail, "pub fn area(c: &Circle) -> f64");
        assert_eq!(type_name("&'a mut std::vec::Vec<T>"), "Vec");
        assert_eq!(type_name("&'a Cfg"), "Cfg");
        assert_eq!(type_name("&'static dyn Shape"), "Shape");
    }
}
