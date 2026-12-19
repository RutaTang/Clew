//! What of a Typst file is printed as it is written: its letters, for the
//! places of one to be found in the other ([`crate::printed`]).

use tree_sitter::Node;

use super::plain::name_of;
use crate::highlight::{Lang, parse};
use crate::printed::{Letters, Shape};

/// Adds the letters of `source` to `out`, and gives its shape.
pub(crate) fn letters(source: &str, out: &mut Letters) -> Shape {
    let mut shape = Shape::default();
    if let Some(tree) = parse(source, Lang::Typst) {
        write(tree.root_node(), source, out, &mut shape, 0);
    }
    shape
}

fn write(node: Node, source: &str, out: &mut Letters, shape: &mut Shape, depth: usize) {
    if depth > 200 {
        return;
    }
    let (start, end) = (node.start_byte() as u32, node.end_byte() as u32);
    if depth > 0 && node.start_position().row < node.end_position().row {
        shape.blocks.push(start..end);
    }
    let text = || source.get(node.byte_range()).unwrap_or("");
    let begun = out.len() as u32;
    match node.kind() {
        "text" | "string" | "url" | "raw_text" | "math_letter" | "math_number" | "math_symbol" => {
            out.push_text(text(), node.start_byte());
        }
        // A name stands for a sign, or is printed itself (`sin`); any other
        // is of the text's own making, or does something to what it is given.
        "math_ident" => {
            let (name, sign) = (text(), name_of(text()));
            if sign != name || crate::latex::sign_of(name).is_some() {
                for letter in sign.chars() {
                    out.push(letter, node.start_byte() as u32);
                }
            }
        }
        // (What a function is for is printed in the manual of its package.)
        "line_comment" if text().starts_with("///") => {
            out.push_text(text(), node.start_byte());
        }
        "line_comment" | "block_comment" | "shebang" | "label" | "ref_marker" | "module_import"
        | "raw_lang" | "identifier" | "int" | "float" | "numeric" | "bool" | "none" | "auto" => {}
        // Its path is no text: what is in the file is read there.
        "module_include" => {}
        _ => {
            let mut sections = Vec::new();
            // Where the comment begins that says what comes right after it:
            // a function and what is printed of it in a manual are one block.
            let mut doc: Option<u32> = None;
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                let begins = child.start_byte() as u32;
                match child.kind() {
                    "line_comment" if source[child.byte_range()].starts_with("///") => {
                        doc.get_or_insert(begins);
                    }
                    "parbreak" => doc = None,
                    kind => {
                        if kind == "heading" {
                            sections.push(begins);
                        }
                        if let Some(begun) = doc.take() {
                            shape.blocks.push(begun..child.end_byte() as u32);
                        }
                    }
                }
                write(child, source, out, shape, depth + 1);
            }
            shape.sections(sections, end);
        }
    }
    if node.kind() == "heading" && out.len() as u32 > begun {
        shape.headings.push(begun..out.len() as u32);
    }
}
