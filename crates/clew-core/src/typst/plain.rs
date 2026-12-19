//! Typst's markup read out as plain text: a heading's title, a caption.

use tree_sitter::Node;

use super::Commands;
use super::page::{arguments, unquoted};
use crate::latex::{doubled, lowered, raised};
use crate::passages::page::{is_a_works, own_words};

/// What `node` reads as, in one line.
pub fn of(node: Node, source: &str) -> String {
    let mut out = String::new();
    write(node, source, None, &mut out, 0);
    crate::passages::tidy(&out)
}

/// How the text in `block` begins, from byte `start` on: its first
/// paragraph's words, not all of it.
pub fn opening(block: Node, source: &str, start: usize) -> String {
    let mut out = String::new();
    let mut cursor = block.walk();
    for child in block
        .named_children(&mut cursor)
        .filter(|c| c.start_byte() >= start)
    {
        if child.kind() == "parbreak" && !out.trim().is_empty() || out.len() > 400 {
            break;
        }
        write(child, source, None, &mut out, 1);
        out.push(' ');
    }
    crate::passages::tidy(&out)
}

/// Typst markup as plain text.
pub fn plain_text(text: &str) -> String {
    crate::highlight::parse(text, crate::highlight::Lang::Typst)
        .map_or_else(String::new, |tree| of(tree.root_node(), text))
}

/// [`plain_text`], with its formulas read as what `commands`, the project's
/// own, make of them.
pub(crate) fn plain_by(text: &str, commands: &Commands) -> String {
    let mut out = String::new();
    if let Some(tree) = crate::highlight::parse(text, crate::highlight::Lang::Typst) {
        write(tree.root_node(), text, Some(commands), &mut out, 0);
    }
    crate::passages::tidy(&out)
}

fn write(node: Node, source: &str, own: Option<&Commands>, out: &mut String, depth: usize) {
    let text = source.get(node.byte_range()).unwrap_or("");
    if depth > 60 {
        return;
    }
    // A space between two pieces is in neither of them.
    let gap = |out: &mut String| {
        let spaced = node.start_byte() > 0
            && source[..node.start_byte()].ends_with(|c: char| c.is_whitespace());
        if spaced {
            out.push(' ');
        }
    };
    match node.kind() {
        "text" => {
            gap(out);
            out.push_str(text);
        }
        "shorthand" => {
            gap(out);
            out.push_str(match text {
                "~" => " ",
                "---" => "—",
                "--" => "–",
                "..." => "…",
                "-?" => "",
                other => other,
            });
        }
        "escape" => {
            gap(out);
            out.push_str(text.trim_start_matches('\\'));
        }
        "string" => {
            gap(out);
            out.push_str(text.trim_matches('"'));
        }
        "raw_span" | "raw_block" => {
            gap(out);
            out.push_str(text.trim_matches('`').trim());
        }
        "url" => {
            gap(out);
            out.push_str(text);
        }
        "linebreak" | "parbreak" => out.push(' '),
        "equation" => {
            gap(out);
            if let Some(own) = own {
                let tex = super::formula::tex(node, source, own);
                out.push_str(&crate::latex::plain_text(&format!("${tex}$")));
                return;
            }
            let mut said = String::new();
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                formula(child, source, &mut said, depth + 1);
            }
            out.push_str(&crate::latex::spaced(&said));
        }
        // What is set by a call is the text it is given: `#emph[so]`,
        // `#text(red)[so]`. A note, a place, a picture is no part of it.
        "call" => {
            let name = node
                .child_by_field_name("function")
                .and_then(|f| source.get(f.byte_range()))
                .unwrap_or("");
            if matches!(
                name,
                "footnote" | "label" | "ref" | "cite" | "h" | "v" | "image" | "metadata" | "place"
            ) {
                return;
            }
            gap(out);
            if let Some(word) = of_a_glossary(node, name, source) {
                return out.push_str(&word);
            }
            if name == "linebreak" {
                out.push(' ');
            }
            if let Some(arguments) = node.child_by_field_name("arguments") {
                let mut cursor = arguments.walk();
                for argument in arguments.named_children(&mut cursor) {
                    if matches!(argument.kind(), "content_block" | "string") {
                        write(argument, source, own, out, depth + 1);
                    }
                }
            }
        }
        "reference" => {
            if let Some(said) = referred(node, source) {
                gap(out);
                out.push_str(&said);
            }
        }
        "label" | "heading_marker" | "list_marker" | "enum_marker" | "term_marker"
        | "line_comment" | "block_comment" | "set_rule" | "show_rule" | "let_binding"
        | "identifier" | "field_access" | "named" | "module_import" | "conditional" | "none"
        | "auto" | "numeric" | "int" => {}
        _ => {
            // (What code makes stands after the `#` it begins with.)
            if !matches!(node.kind(), "content_block" | "source_file") {
                gap(out);
            }
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                write(child, source, own, out, depth + 1);
            }
        }
    }
}

/// What a reference reads as where what it names is not at hand: the word of
/// the document's glossary that it is, what the text calls it, or else its
/// label, as a passage with no title is named by its own. Nothing of a work
/// that is cited.
fn referred(node: Node, source: &str) -> Option<String> {
    let name = source.get(node.child(0)?.byte_range())?;
    let name = name.trim_start_matches('@');
    if is_a_works(name) {
        return None;
    }
    let given = node.child_by_field_name("supplement");
    let given = given.or_else(|| node.named_child(1));
    let given = given.map(|given| of(given, source));
    let said = glossed(name, given.as_deref());
    Some(
        said.or(given.filter(|given| !given.is_empty()))
            .unwrap_or_else(|| name.to_string()),
    )
}

/// The word of a glossary that `@name` is, as the text writes it: with the
/// ending it adds, `@fpga[s]`, or that it says it has, `@fpga:pl`. `None` for
/// a name of anything else.
pub(super) fn glossed(name: &str, supplement: Option<&str>) -> Option<String> {
    // (How the glossary's packages let it be shown.)
    const SHOWN: [&str; 12] = [
        "pl",
        "short",
        "long",
        "both",
        "full",
        "cap",
        "a",
        "an",
        "def",
        "description",
        "noindex",
        "noref",
    ];
    let (word, shown) = name.split_once(':').unwrap_or((name, ""));
    let shown: Vec<&str> = shown.split(':').filter(|how| !how.is_empty()).collect();
    if !shown.iter().all(|how| SHOWN.contains(how)) {
        return None;
    }
    let ending = supplement.map(str::trim).filter(|ending| {
        (1..=3).contains(&ending.chars().count())
            && ending
                .chars()
                .all(|c| c.is_lowercase() || matches!(c, '\'' | '’' | '-'))
    });
    let ending = match ending {
        Some(ending) => ending,
        None if supplement.is_some() || shown.is_empty() => return None,
        None if shown.contains(&"pl") => "s",
        None => "",
    };
    Some(format!("{}{ending}", own_words(word)))
}

/// The word of a glossary, or of a list of acronyms, that a call of `name`
/// writes by its key: `#gls("fpga")`, `#acrpl("FPGA")`, and with an ending of
/// the text's own, `#gloss("pic", suffix: "s")`. `None` for any other call.
pub(super) fn of_a_glossary(call: Node, name: &str, source: &str) -> Option<String> {
    let many = match name {
        "glspl" | "Glspl" | "acrpl" | "acp" => true,
        "gls" | "Gls" | "gls-short" | "gls-long" | "gls-full" | "gloss" | "ac" | "acr"
        | "acrfull" | "acrf" | "acs" | "acl" | "acf" => false,
        _ => return None,
    };
    let (unnamed, named) = arguments(call, source);
    let key = unnamed.first().filter(|key| key.kind() == "string")?;
    let key = unquoted(source.get(key.byte_range())?);
    let suffix = named.iter().find(|(option, _)| *option == "suffix");
    let ending = match suffix {
        Some((_, suffix)) => of(*suffix, source),
        None => if many { "s" } else { "" }.to_string(),
    };
    Some(format!("{}{ending}", own_words(&key)))
}

/// A formula's letters and signs, its names as the signs they stand for and
/// its exponents and indices raised and lowered.
fn formula(node: Node, source: &str, out: &mut String, depth: usize) {
    let text = source.get(node.byte_range()).unwrap_or("");
    if depth > 60 {
        return;
    }
    let gap = |out: &mut String| {
        let spaced = node.start_byte() > 0
            && source[..node.start_byte()].ends_with(|c: char| c.is_whitespace());
        if spaced && !out.ends_with(' ') {
            out.push(' ');
        }
    };
    match node.kind() {
        "math_ident" => {
            gap(out);
            out.push_str(&name_of(text));
        }
        "math_shorthand" => {
            gap(out);
            out.push_str(shorthand(text));
        }
        "string" => {
            gap(out);
            out.push_str(text.trim_matches('"'));
        }
        "escape" => out.push_str(text.trim_start_matches('\\')),
        "math_attach" => {
            if let Some(base) = node.child_by_field_name("base") {
                formula(base, source, out, depth + 1);
            }
            for (field, mark) in [("bottom", '_'), ("top", '^')] {
                let Some(script) = node.child_by_field_name(field) else {
                    continue;
                };
                let mut inner = String::new();
                formula(script, source, &mut inner, depth + 1);
                let inner = inner.trim();
                let inner = inner
                    .strip_prefix('(')
                    .and_then(|i| i.strip_suffix(')'))
                    .unwrap_or(inner);
                let moved: Option<String> = match mark {
                    '_' => inner.chars().map(lowered).collect(),
                    _ => inner.chars().map(raised).collect(),
                };
                match moved {
                    Some(small) => out.push_str(&small),
                    None if inner.chars().count() == 1 => {
                        out.push(mark);
                        out.push_str(inner);
                    }
                    None => {
                        out.push(mark);
                        out.push('(');
                        out.push_str(inner);
                        out.push(')');
                    }
                }
            }
            if node.child_by_field_name("primes").is_some() {
                out.push('′');
            }
        }
        "math_call" => {
            gap(out);
            let function = node
                .child_by_field_name("function")
                .and_then(|f| source.get(f.byte_range()))
                .unwrap_or("");
            let mut inner = String::new();
            if let Some(arguments) = node.child_by_field_name("arguments") {
                let mut cursor = arguments.walk();
                for child in arguments.children(&mut cursor) {
                    match child.kind() {
                        "(" | ")" => {}
                        "," => inner.push_str(", "),
                        _ => formula(child, source, &mut inner, depth + 1),
                    }
                }
            }
            let inner = inner.trim();
            match function {
                "bb" => out.extend(inner.chars().map(doubled)),
                "bold" | "upright" | "italic" | "cal" | "frak" | "sans" | "mono" | "op"
                | "text" | "hat" | "tilde" | "overline" | "underline" | "bar" => {
                    out.push_str(inner);
                }
                "sqrt" => {
                    out.push('√');
                    match inner.chars().count() {
                        0 | 1 => out.push_str(inner),
                        _ => out.push_str(&format!("({inner})")),
                    }
                }
                "abs" => out.push_str(&format!("|{inner}|")),
                "norm" => out.push_str(&format!("‖{inner}‖")),
                "frac" => out.push_str(&inner.replacen(", ", "/", 1)),
                _ => {
                    out.push_str(&name_of(function));
                    out.push('(');
                    out.push_str(inner);
                    out.push(')');
                }
            }
        }
        "math_frac" => {
            for (field, after) in [("numerator", "/"), ("denominator", "")] {
                if let Some(part) = node.child_by_field_name(field) {
                    formula(part, source, out, depth + 1);
                    out.push_str(after);
                }
            }
        }
        "align_point" | "linebreak" => out.push(' '),
        "code" => write(node, source, None, out, depth + 1),
        _ if node.child_count() == 0 => {
            gap(out);
            out.push_str(text);
        }
        _ => {
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                formula(child, source, out, depth + 1);
            }
        }
    }
}

/// What a name in a formula is drawn as: `alpha` as α, `RR` as ℝ,
/// `arrow.r` as →. (Typst's names are LaTeX's without the backslash, mostly.)
pub(super) fn name_of(name: &str) -> String {
    let mut letters = name.chars();
    if let (Some(first), Some(second), None) = (letters.next(), letters.next(), letters.next())
        && first == second
        && first.is_ascii_uppercase()
    {
        return doubled(first).to_string();
    }
    let sign = match name {
        "oo" | "infinity" => "∞",
        "arrow" | "arrow.r" => "→",
        "arrow.l" => "←",
        "arrow.l.r" => "↔",
        "arrow.r.double" => "⇒",
        "arrow.r.l" => "⇄",
        "arrow.l.r.double" => "⇔",
        "integral" => "∫",
        "product" => "∏",
        "sum" => "∑",
        "dot" | "dot.op" | "dot.c" => "·",
        "dots" | "dots.h" | "dots.c" | "dots.h.c" => "…",
        "in" => "∈",
        "in.not" => "∉",
        "subset.eq" => "⊆",
        "supset.eq" => "⊇",
        "subset" => "⊂",
        "union" => "∪",
        "sect" | "inter" => "∩",
        "nothing" | "emptyset" => "∅",
        "and" => "∧",
        "or" => "∨",
        "not" => "¬",
        "eq.not" => "≠",
        "lt.eq" => "≤",
        "gt.eq" => "≥",
        "approx" => "≈",
        "equiv" => "≡",
        "times" => "×",
        "times.circle" | "times.o" => "⊗",
        "plus.circle" | "plus.o" => "⊕",
        "compose" => "∘",
        "diff" | "partial" => "∂",
        "gradient" | "nabla" => "∇",
        "prop" => "∝",
        "tack.r" => "⊢",
        "tack.l" => "⊣",
        "tack.t" | "bot" => "⊥",
        "top" | "tack.b" => "⊤",
        "models" => "⊨",
        "star" | "star.op" => "⋆",
        "ast" | "ast.op" => "∗",
        "bar.v" | "divides" => "|",
        "quad" | "space" | "thin" | "med" | "thick" | "wide" => " ",
        "plus.minus" => "±",
        "degree" => "°",
        _ => return crate::latex::sign_of(name).unwrap_or(name).to_string(),
    };
    sign.to_string()
}

/// What a formula's shorthand is drawn as.
fn shorthand(text: &str) -> &str {
    match text {
        "->" => "→",
        "<-" => "←",
        "<->" => "↔",
        "=>" => "⇒",
        "<=>" => "⇔",
        "|->" => "↦",
        "<=" => "≤",
        ">=" => "≥",
        "!=" => "≠",
        "..." => "…",
        ":=" => "≔",
        "<<" => "≪",
        ">>" => "≫",
        "-" => "−",
        "~" => "∼",
        other => other,
    }
}
