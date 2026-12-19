//! What a Typst document calls itself.

use tree_sitter::Node;

use super::page::{arguments, unquoted};
use super::plain_text;

/// How deep a title is looked for.
const DEEPEST: usize = 12;

/// The title of the document that begins with `head`, in plain words: what
/// it tells Typst or its template, `#set document(title: …)` or
/// `#show: paper.with(title: …)`, or the `#title[…]` it begins with.
pub(crate) fn title(head: &str) -> Option<String> {
    let tree = crate::highlight::parse(head, crate::highlight::Lang::Typst)?;
    given(tree.root_node(), head, 0)
}

fn given(node: Node, source: &str, depth: usize) -> Option<String> {
    if depth > DEEPEST {
        return None;
    }
    let text = |node: Node| source.get(node.byte_range()).unwrap_or("");
    let callee = |call: Node| call.named_child(0).map_or("", text);
    match node.kind() {
        "set_rule" => (callee(node) == "document")
            .then(|| named(node, source))
            .flatten(),
        "show_rule" => {
            // One for the whole document: `#show: paper.with(…)`, or
            // `#show: body => paper(…, body)`.
            let whole = node.child_by_field_name("selector").is_none();
            let by = node.child_by_field_name("transform").filter(|_| whole)?;
            let by = match by.kind() {
                "closure" => by.child_by_field_name("body")?,
                _ => by,
            };
            (by.kind() == "call").then(|| named(by, source)).flatten()
        }
        "call" => {
            let (unnamed, others) = arguments(node, source);
            // `#paper(title: […], authors: …)[…]`, as templates were used
            // before there were rules for it.
            let heads = others
                .iter()
                .any(|(name, _)| matches!(*name, "author" | "authors"));
            match callee(node) {
                "title" => unnamed.first().and_then(|value| said(*value, source)),
                _ if heads => named(node, source),
                _ => None,
            }
        }
        "let_binding" | "math" | "equation" | "raw_block" | "raw_span" => None,
        _ => {
            let mut cursor = node.walk();
            let children: Vec<Node> = node.named_children(&mut cursor).collect();
            children
                .into_iter()
                .find_map(|child| given(child, source, depth + 1))
        }
    }
}

/// The title among what `call` is given by name: `title`, else one a
/// template of two languages asks for, `ctitle`.
fn named(call: Node, source: &str) -> Option<String> {
    let (_, named) = arguments(call, source);
    let is_one = |name: &str| {
        let other = ["sub", "short", "running", "outline", "toc", "bib"];
        name.ends_with("title") && !other.iter().any(|part| name.starts_with(part))
    };
    let exact = named.iter().find(|(name, _)| *name == "title");
    let other = named.iter().filter(|(name, _)| is_one(name));
    exact
        .into_iter()
        .chain(other)
        .find_map(|(_, value)| said(*value, source))
}

/// What a value that is text says, in plain words.
fn said(value: Node, source: &str) -> Option<String> {
    let text = source.get(value.byte_range())?;
    let words = match value.kind() {
        "content_block" => plain_text(text.strip_prefix('[')?.strip_suffix(']')?),
        "string" => unquoted(text)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
        _ => return None,
    };
    (!words.is_empty()).then_some(words)
}
