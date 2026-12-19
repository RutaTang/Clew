//! What stands at a place of a Typst file ([`crate::passages::pointed`]).

use tree_sitter::Node;

use crate::highlight::{self, Lang};
use crate::passages::pointed::{Pointed, What, reference_at};

/// What stands at byte `at` of `source`, the innermost first.
pub fn pointed(source: &str, at: usize) -> Vec<Pointed> {
    let Some(tree) = highlight::parse(source, Lang::Typst) else {
        return Vec::new();
    };
    let document = super::document(source, &tree);
    // (A function may be known by another name here than where it is
    // defined: it is as long as what is written.)
    let written = |from: usize| {
        source[from..]
            .find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '-')))
            .unwrap_or(source.len() - from)
    };
    let mut out = Vec::new();
    out.extend(reference_at(document.references, at, |r| {
        match source[r.at..].starts_with(r.name.as_str()) {
            true => r.name.len(),
            false => written(r.at),
        }
    }));
    let Some(node) = tree.root_node().descendant_for_byte_range(at, at + 1) else {
        return out;
    };
    if out.is_empty() {
        out.extend(named(node, source));
    }
    let mut around = Some(node);
    while let Some(node) = around {
        if node.kind() == "equation" {
            out.extend(formula(node, source));
            break;
        }
        // (A text in a formula, code in one: the formula is around it.)
        around = node.parent();
    }
    out
}

/// A label given at `node`, or a file it names.
fn named(node: Node, source: &str) -> Option<Pointed> {
    let mut node = node;
    for _ in 0..3 {
        let text = source.get(node.byte_range())?;
        match node.kind() {
            "label" => {
                let name = text.trim_start_matches('<').trim_end_matches('>');
                return Some(Pointed {
                    at: node.byte_range(),
                    what: What::Label(name.to_string()),
                });
            }
            "string" => {
                let name = text.trim_matches('"').trim().to_string();
                let parent = node.parent()?;
                let what = match parent.kind() {
                    "module_import" => What::File(name),
                    "module_include" => What::File(format!("{}{name}", super::INCLUDE)),
                    "arguments" => {
                        let call = parent.parent()?;
                        let function = call.child_by_field_name("function")?;
                        match source.get(function.byte_range())? {
                            "image" => What::Picture(name),
                            "bibliography" => {
                                What::File(format!("{}{name}", crate::latex::BIBLIOGRAPHY))
                            }
                            _ => return None,
                        }
                    }
                    _ => return None,
                };
                return Some(Pointed {
                    at: node.byte_range(),
                    what,
                });
            }
            _ => node = node.parent()?,
        }
    }
    None
}

fn formula(node: Node, source: &str) -> Option<Pointed> {
    let text = source.get(node.byte_range())?;
    let inner = text.strip_prefix('$')?.strip_suffix('$')?;
    if inner.trim().is_empty() {
        return None;
    }
    let start = node.start_byte() + 1;
    Some(Pointed {
        at: node.byte_range(),
        what: What::Formula {
            inside: start..start + inner.len(),
            inline: !(inner.starts_with(char::is_whitespace)
                && inner.ends_with(char::is_whitespace)),
        },
    })
}
