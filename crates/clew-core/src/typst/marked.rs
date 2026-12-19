//! What a Typst file sets apart from its text, and the terms it declares
//! for a package to list ([`crate::passages::terms`]).

use std::ops::Range;

use tree_sitter::{Node, Tree};

use super::DEEPEST;
use crate::passages::terms::{DEFINES, Mark, Marked};

/// The words `source`, parsed as `tree`, marks, and the terms it declares.
pub(crate) fn marked(source: &str, tree: &Tree) -> Marked {
    let mut out = Marked::default();
    read(tree.root_node(), source, &mut out, 0);
    out
}

/// A value that is text, as markup has it: a string's marks are its letters.
fn written(node: Node, source: &str) -> String {
    let Some(text) = source.get(between(node)) else {
        return String::new();
    };
    match node.kind() {
        "content_block" => text.to_string(),
        "string" => text.chars().fold(String::new(), |mut out, c| {
            if "*_#$@<>[]`~".contains(c) {
                out.push('\\');
            }
            out.push(c);
            out
        }),
        _ => String::new(),
    }
}

/// What is between the first and the last sign of `node`: `so` of `_so_`.
fn between(node: Node) -> Range<usize> {
    let start = node.start_byte() + 1;
    start..node.end_byte().saturating_sub(1).max(start)
}

fn read(node: Node, source: &str, out: &mut Marked, depth: usize) {
    let text = |node: Node| source.get(node.byte_range()).unwrap_or("");
    if depth > DEEPEST {
        return;
    }
    match node.kind() {
        "emph" | "strong" => out.marks.push(Mark {
            text: between(node),
            defines: false,
        }),
        "call" => {
            let name = node.child_by_field_name("function").map_or("", text);
            let defines = DEFINES.contains(&name);
            // (One of two is a title: `#defn[Norm][Of …]`.)
            let body = node.child_by_field_name("arguments").and_then(|arguments| {
                let mut cursor = arguments.walk();
                let mut given = arguments
                    .named_children(&mut cursor)
                    .filter(|n| matches!(n.kind(), "content_block" | "string"));
                given.next().filter(|_| given.next().is_none())
            });
            if let Some(body) = body
                && (defines || matches!(name, "emph" | "strong"))
            {
                out.marks.push(Mark {
                    text: between(body),
                    defines,
                });
                return;
            }
            // Acrostiche's: `#init-acronyms(("GCD": ("Greatest …",),))`.
            if name == "init-acronyms" {
                acronyms(node, source, out);
                return;
            }
        }
        // Glossarium's: `(key: "gcd", short: "GCD", long: "Greatest …")`.
        "dict" | "array" => {
            let given = |key: &str| {
                let mut cursor = node.walk();
                let mut named = node
                    .named_children(&mut cursor)
                    .filter(|n| n.kind() == "named");
                let named =
                    named.find(|n| n.child_by_field_name("name").map_or("", text) == key)?;
                let value = written(named.child_by_field_name("value")?, source);
                (!value.is_empty()).then_some(value)
            };
            if given("key").is_some()
                && let Some(name) = given("short").or_else(|| given("key"))
                && let Some(said) = given("long").or_else(|| given("description"))
            {
                out.declared.push((node.start_byte(), name, said));
                return;
            }
        }
        // (What a function's body sets apart is made where it is used.)
        "closure" | "show_rule" | "set_rule" | "math" => return,
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        read(child, source, out, depth + 1);
    }
}

/// The entries of a dictionary of acronyms, each by its key: what it stands
/// for, or that and its plural.
fn acronyms(node: Node, source: &str, out: &mut Marked) {
    let mut open = vec![node];
    while let Some(node) = open.pop() {
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            let entry = (
                child.child_by_field_name("name"),
                child.child_by_field_name("value"),
            );
            let ("named", (Some(name), Some(value))) = (child.kind(), entry) else {
                open.push(child);
                continue;
            };
            let first = match value.kind() {
                "array" | "parenthesized" => value.named_child(0).unwrap_or(value),
                _ => value,
            };
            let [name, said] = [name, first].map(|node| written(node, source));
            if !name.is_empty() && !said.is_empty() {
                out.declared.push((child.start_byte(), name, said));
            }
        }
    }
}
