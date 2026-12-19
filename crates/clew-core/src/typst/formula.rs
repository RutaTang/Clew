//! A Typst formula as the TeX that is set the same: `sum_(i=1)^n x_i / 2`
//! as `\sum_{i=1}^{n}\frac{x_i}{2}`. What sets a formula in Clew reads TeX.

use std::collections::HashMap;
use std::sync::LazyLock;

use tree_sitter::Node;

use super::made::{Commands, Given};
use crate::highlight::{Lang, parse};
use crate::latex::joined_tex;
use crate::passages::page::trimmed;

/// The TeX of `equation`, with what `commands` defines in its place.
pub(super) fn tex(equation: Node, source: &str, commands: &Commands) -> String {
    let mut writer = Writer {
        commands,
        left: 4000,
    };
    writer.equation(equation, source, 0)
}

/// How deep a formula is followed, its functions' bodies with it.
const DEEPEST: usize = 60;

struct Writer<'c> {
    commands: &'c Commands,
    /// How many uses of what the project defines are still read.
    left: usize,
}

/// The cells of a function's arguments: its rows, each of its cells.
type Cells<'t> = Vec<Vec<Vec<Node<'t>>>>;

impl Writer<'_> {
    fn equation(&mut self, equation: Node, source: &str, depth: usize) -> String {
        let mut cursor = equation.walk();
        let parts: Vec<Node> = equation
            .named_children(&mut cursor)
            .flat_map(|math| {
                let mut cursor = math.walk();
                match math.kind() {
                    "math" => math.children(&mut cursor).collect(),
                    _ => vec![math],
                }
            })
            .collect();
        let inner = self.row(&parts, source, depth + 1);
        let inner = trimmed(&inner);
        let has = |kind: &str| parts.iter().any(|part| part.kind() == kind);
        match (has("align_point"), has("linebreak")) {
            (true, _) => format!("\\begin{{aligned}}{inner}\\end{{aligned}}"),
            (false, true) => format!("\\begin{{gathered}}{inner}\\end{{gathered}}"),
            _ => inner.to_string(),
        }
    }

    /// `parts` one after another.
    fn row(&mut self, parts: &[Node], source: &str, depth: usize) -> String {
        let mut out = String::new();
        for (i, part) in parts.iter().enumerate() {
            let mut text = self.part(*part, source, depth);
            // Words keep the spaces they are written with.
            if text.starts_with("\\text{") {
                let spaced = |from: usize, to: usize| {
                    source
                        .get(from..to)
                        .is_some_and(|gap| gap.contains(char::is_whitespace))
                };
                if i > 0 && spaced(parts[i - 1].end_byte(), part.start_byte()) {
                    text.insert(6, ' ');
                }
                if let Some(next) = parts.get(i + 1)
                    && spaced(part.end_byte(), next.start_byte())
                    && text.ends_with('}')
                {
                    text.insert(text.len() - 1, ' ');
                }
            }
            joined_tex(&mut out, &text);
        }
        out
    }

    fn children(&mut self, node: Node, source: &str, depth: usize) -> String {
        let mut cursor = node.walk();
        let parts: Vec<Node> = node.children(&mut cursor).collect();
        self.row(&parts, source, depth)
    }

    /// `node` as what something is raised to or divided by: the brackets
    /// round it only hold it together.
    fn held(&mut self, node: Node, source: &str, depth: usize) -> String {
        let mut cursor = node.walk();
        let parts: Vec<Node> = node.children(&mut cursor).collect();
        let round = |part: Option<&Node>, sign: &str| {
            part.is_some_and(|p| source.get(p.byte_range()) == Some(sign))
        };
        match node.kind() == "math_delimited"
            && round(parts.first(), "(")
            && round(parts.last(), ")")
        {
            true => self.row(&parts[1..parts.len() - 1], source, depth),
            false => self.part(node, source, depth),
        }
    }

    fn part(&mut self, node: Node, source: &str, depth: usize) -> String {
        let text = source.get(node.byte_range()).unwrap_or("");
        if depth > DEEPEST {
            return String::new();
        }
        let depth = depth + 1;
        match node.kind() {
            "line_comment" | "block_comment" | "$" => String::new(),
            "math_ident" => self.name(text, depth),
            "math_shorthand" => shorthand(text).to_string(),
            "math_symbol" | "math_letter" | "math_number" | "math_delimiter" | "(" | ")" => {
                text.chars().map(sign).collect()
            }
            "escape" => text.trim_start_matches('\\').chars().map(sign).collect(),
            "string" => words(text.trim_matches('"')),
            "align_point" => "&".to_string(),
            "linebreak" => "\\\\ ".to_string(),
            "primes" => "'".repeat(text.chars().count()),
            "math_attach" => {
                let part = |field: &str| node.child_by_field_name(field);
                let mut out = part("base").map_or(String::new(), |n| self.part(n, source, depth));
                // (A fraction, a sum of two: raised as a whole.)
                if out.contains("\\frac") || out.contains("\\text") {
                    out = format!("{{{out}}}");
                }
                if let Some(primes) = part("primes") {
                    out.push_str(&self.part(primes, source, depth));
                }
                let mut script = |field: &str| {
                    let script = part(field).map(|n| self.held(n, source, depth));
                    script.filter(|script| !script.trim().is_empty())
                };
                let (below, above) = (script("bottom"), script("top"));
                attached(out, below, above)
            }
            "math_frac" => {
                let mut part = |field: &str| {
                    node.child_by_field_name(field)
                        .map_or(String::new(), |n| self.held(n, source, depth))
                };
                let (above, below) = (part("numerator"), part("denominator"));
                format!("\\frac{{{above}}}{{{below}}}")
            }
            "math_root" => {
                let of = node
                    .child_by_field_name("radicand")
                    .or_else(|| node.named_child(1))
                    .map_or(String::new(), |n| self.held(n, source, depth));
                let power = match text.chars().next() {
                    Some('∛') => "[3]",
                    Some('∜') => "[4]",
                    _ => "",
                };
                format!("\\sqrt{power}{{{of}}}")
            }
            "math_delimited" => {
                let mut cursor = node.walk();
                let parts: Vec<Node> = node.children(&mut cursor).collect();
                let Some((open, rest)) = parts.split_first() else {
                    return String::new();
                };
                let (close, inner) = match rest.split_last() {
                    Some((close, inner)) if is_delimiter(*close) => (close, inner),
                    // (One that is never closed is a sign like another.)
                    _ => return self.row(&parts, source, depth),
                };
                let open = source.get(open.byte_range()).unwrap_or("");
                let close = source.get(close.byte_range()).unwrap_or("");
                let inner = self.row(inner, source, depth);
                between(&delimiter(open), &inner, &delimiter(close))
            }
            "math_call" => self.call(node, source, depth),
            "code" => {
                let mut cursor = node.walk();
                let inner: Vec<Node> = node.named_children(&mut cursor).collect();
                inner
                    .into_iter()
                    .map(|child| self.code(child, source, depth))
                    .collect()
            }
            _ if node.child_count() == 0 => text.chars().map(sign).collect(),
            _ => self.children(node, source, depth),
        }
    }

    /// What a name says: the project's, or Typst's own.
    fn name(&mut self, name: &str, depth: usize) -> String {
        // (A space that does not break is a letter to the grammar.)
        let name = name.trim();
        if let Some(value) = self.commands.value(name)
            && self.left > 0
        {
            self.left -= 1;
            return self.made(value, depth);
        }
        own_name(name)
    }

    /// Markup the project's own function or value stands for.
    fn made(&mut self, markup: &str, depth: usize) -> String {
        if depth > DEEPEST {
            return String::new();
        }
        let Some(tree) = parse(markup, Lang::Typst) else {
            return String::new();
        };
        let root = tree.root_node();
        let mut cursor = root.walk();
        let mut out = String::new();
        for child in root.named_children(&mut cursor) {
            let text = match child.kind() {
                "equation" => self.equation(child, markup, depth + 1),
                "code" => self.part(child, markup, depth + 1),
                _ => words(&super::plain::of(child, markup)),
            };
            joined_tex(&mut out, &text);
        }
        out
    }

    /// An expression of code in a formula: `#x`, `#h(1em)`.
    fn code(&mut self, node: Node, source: &str, depth: usize) -> String {
        let text = source.get(node.byte_range()).unwrap_or("");
        if depth > DEEPEST {
            return String::new();
        }
        match node.kind() {
            "identifier" => self.name(text, depth),
            "field_access" => {
                let name = text.trim_start_matches("math.").trim_start_matches("sym.");
                own_name(name)
            }
            "int" | "float" => text.to_string(),
            "string" => words(text.trim_matches('"')),
            "equation" => self.equation(node, source, depth + 1),
            "content_block" => {
                let mut cursor = node.walk();
                let inner: Vec<Node> = node.named_children(&mut cursor).collect();
                match inner.iter().any(|part| part.kind() == "equation") {
                    true => {
                        let mut out = String::new();
                        for part in inner {
                            let part = match part.kind() {
                                "equation" => self.equation(part, source, depth + 1),
                                "code" => self.part(part, source, depth),
                                _ => words(&super::plain::of(part, source)),
                            };
                            joined_tex(&mut out, &part);
                        }
                        out
                    }
                    false => words(&super::plain::of(node, source)),
                }
            }
            "parenthesized" => node
                .child_by_field_name("expression")
                .map_or(String::new(), |inner| self.code(inner, source, depth + 1)),
            "call" => {
                let function = node.child_by_field_name("function");
                let name = function
                    .and_then(|f| source.get(f.byte_range()))
                    .unwrap_or("");
                let name = name.trim_start_matches("math.");
                let (given, named) = super::page::given(node, source);
                if self.left > 0
                    && let Some(made) = self.commands.called(name, &given, &named)
                {
                    self.left -= 1;
                    return self.made(&made, depth + 1);
                }
                match name {
                    "h" => "\\quad ".to_string(),
                    "op" => {
                        let (parts, set) = super::page::arguments(node, source);
                        let name = parts.first().map(|n| self.code(*n, source, depth + 1));
                        let limits = set.iter().any(|(name, _)| *name == "limits");
                        operator(&name.unwrap_or_default(), limits)
                    }
                    "v" | "label" | "metadata" | "box" if given.is_empty() => String::new(),
                    // Nothing is known of it: it says the markup it is
                    // given, `#uncover("2-")[$+ 2x$]`, or else the words.
                    _ => {
                        let parts = super::page::arguments(node, source).0;
                        let of = |kinds: &[&str]| -> Vec<Node> {
                            let parts = parts.iter().copied();
                            parts.filter(|part| kinds.contains(&part.kind())).collect()
                        };
                        let mut said = of(&["content_block", "equation", "call"]);
                        if said.is_empty() {
                            said = of(&["string"]);
                        }
                        let mut out = String::new();
                        for part in said {
                            let part = self.code(part, source, depth + 1);
                            joined_tex(&mut out, &part);
                        }
                        match name {
                            "bold" | "strong" => format!("\\boldsymbol{{{out}}}"),
                            "upright" => format!("\\mathrm{{{out}}}"),
                            "cal" => format!("\\mathcal{{{out}}}"),
                            "bb" => format!("\\mathbb{{{out}}}"),
                            "frak" => format!("\\mathfrak{{{out}}}"),
                            "sans" => format!("\\mathsf{{{out}}}"),
                            _ => out,
                        }
                    }
                }
            }
            _ => String::new(),
        }
    }

    /// A function in a formula, and what it is given.
    fn call(&mut self, node: Node, source: &str, depth: usize) -> String {
        let name = node
            .child_by_field_name("function")
            .and_then(|f| source.get(f.byte_range()))
            .unwrap_or("");
        let Some(arguments) = node.child_by_field_name("arguments") else {
            return self.name(name, depth);
        };
        let (rows, named) = cells(arguments, source);
        if self.left > 0 {
            let of = |cell: &Vec<Node>| {
                let text = match (cell.first(), cell.last()) {
                    (Some(first), Some(last)) => &source[first.start_byte()..last.end_byte()],
                    _ => "",
                };
                Given::Math(text.to_string())
            };
            let given: Vec<Given> = rows.iter().flatten().map(of).collect();
            let by_name: Vec<(String, Given)> = named
                .iter()
                .map(|(name, value)| {
                    let text = source.get(value.byte_range()).unwrap_or("");
                    (
                        name.to_string(),
                        Given::Code(text.trim_start_matches('#').to_string()),
                    )
                })
                .collect();
            if let Some(made) = self.commands.called(name, &given, &by_name) {
                self.left -= 1;
                return self.made(&made, depth + 1);
            }
        }
        let option = |of: &str| {
            let found = named.iter().find(|(name, _)| *name == of);
            found.map(|(_, value)| {
                source
                    .get(value.byte_range())
                    .unwrap_or("")
                    .trim_matches('"')
            })
        };
        let mut given: Vec<String> = Vec::new();
        let mut lines: Vec<String> = Vec::new();
        for row in &rows {
            let cells: Vec<String> = row
                .iter()
                .map(|cell| trimmed(&self.row(cell, source, depth + 1)).to_string())
                .collect();
            lines.push(cells.join(" & "));
            given.extend(cells);
        }
        let first = given.first().cloned().unwrap_or_default();
        let second = given.get(1).cloned().unwrap_or_default();
        let around = |open: &str, close: &str| between(open, &first, close);
        let wide = first.chars().filter(|c| c.is_alphanumeric()).count() > 1;
        let set = |command: &str| format!("\\{command}{{{first}}}");
        match name {
            "mat" => {
                let kind = match option("delim").unwrap_or("(") {
                    "[" => "bmatrix",
                    "{" => "Bmatrix",
                    "|" => "vmatrix",
                    "||" | "‖" => "Vmatrix",
                    "#none" | "none" => "matrix",
                    _ => "pmatrix",
                };
                let lines: Vec<String> = lines.into_iter().filter(|l| !l.is_empty()).collect();
                format!("\\begin{{{kind}}}{}\\end{{{kind}}}", lines.join(" \\\\ "))
            }
            "vec" => {
                let kind = match option("delim").unwrap_or("(") {
                    "[" => "bmatrix",
                    "{" => "Bmatrix",
                    "|" => "vmatrix",
                    "||" | "‖" => "Vmatrix",
                    "#none" | "none" => "matrix",
                    _ => "pmatrix",
                };
                format!("\\begin{{{kind}}}{}\\end{{{kind}}}", given.join(" \\\\ "))
            }
            "cases" => format!("\\begin{{cases}}{}\\end{{cases}}", given.join(" \\\\ ")),
            "frac" => format!("\\frac{{{first}}}{{{second}}}"),
            "binom" => format!("\\binom{{{first}}}{{{}}}", given[1..].join(", ")),
            "sqrt" => set("sqrt"),
            "root" if given.len() > 1 => format!("\\sqrt[{first}]{{{second}}}"),
            "abs" => around("|", "|"),
            "norm" => around("\\|", "\\|"),
            "floor" => around("\\lfloor ", "\\rfloor "),
            "ceil" => around("\\lceil ", "\\rceil "),
            "round" => around("\\lfloor ", "\\rceil "),
            "lr" => first,
            "mid" => format!("\\mid {first}"),
            "bb" => set("mathbb"),
            "cal" | "scr" => set(if name == "cal" { "mathcal" } else { "mathscr" }),
            "frak" => set("mathfrak"),
            "sans" => set("mathsf"),
            "mono" => set("mathtt"),
            "upright" => set("mathrm"),
            "italic" => set("mathit"),
            "bold" => set("boldsymbol"),
            "serif" | "math.serif" => first,
            "hat" if wide => set("widehat"),
            "tilde" if wide => set("widetilde"),
            "macron" | "dash" | "overline" if wide || name == "overline" => set("overline"),
            "arrow" if wide => set("overrightarrow"),
            "hat" | "tilde" | "acute" | "grave" | "breve" | "dot" | "underline" | "cancel"
            | "underbrace" | "overbrace" => match (name, second.is_empty()) {
                ("underbrace", false) => format!("\\underbrace{{{first}}}_{{{second}}}"),
                ("overbrace", false) => format!("\\overbrace{{{first}}}^{{{second}}}"),
                _ => set(name),
            },
            "underparen" | "undershell" | "underbracket" if !second.is_empty() => {
                format!("\\underbrace{{{first}}}_{{{second}}}")
            }
            "overparen" | "overshell" | "overbracket" if !second.is_empty() => {
                format!("\\overbrace{{{first}}}^{{{second}}}")
            }
            "underparen" | "undershell" | "underbracket" => set("underbrace"),
            "overparen" | "overshell" | "overbracket" => set("overbrace"),
            "macron" | "dash" => set("bar"),
            "arrow" | "arrow.r" => set("vec"),
            "arrow.l" => set("overleftarrow"),
            "arrow.l.r" => set("overleftrightarrow"),
            "harpoon" | "harpoon.rt" => set("overrightharpoon"),
            "harpoon.lt" => set("overleftharpoon"),
            "dot.double" | "diaer" => set("ddot"),
            "dot.triple" => set("dddot"),
            "dot.quad" => set("ddddot"),
            "acute.double" => format!("\\overset{{''}}{{{first}}}"),
            "circle" => set("mathring"),
            "caron" => set("check"),
            "op" => operator(&first, named.iter().any(|(name, _)| *name == "limits")),
            "limits" => format!("\\mathop{{{first}}}\\limits"),
            "scripts" => format!("{{{first}}}"),
            "bf" => set("mathbf"),
            "rm" => set("mathrm"),
            "tt" => set("mathtt"),
            "sf" => set("mathsf"),
            "num" | "qty" | "unit" => given.join("\\,"),
            "text" => first,
            "class" => match first
                .trim_start_matches("\\text{")
                .trim_end_matches('}')
                .trim()
            {
                "relation" => format!("\\mathrel{{{second}}}"),
                "binary" => format!("\\mathbin{{{second}}}"),
                _ => second,
            },
            "stretch" | "inline" | "display" | "script" | "sscript" => first,
            "attach" => {
                let mut script = |of: &str| {
                    let found = named.iter().find(|(name, _)| *name == of);
                    found.map(|(_, value)| self.held(*value, source, depth + 1))
                };
                let (t, b) = (script("t").or(script("tr")), script("b").or(script("br")));
                attached(format!("{{{first}}}"), b, t)
            }
            "accent" => format!("\\overset{{{second}}}{{{first}}}"),
            // Of packages many papers load: `physica`.
            "dd" => format!("\\mathrm{{d}}{first}"),
            "dv" => match second.is_empty() {
                true => format!("\\frac{{\\mathrm{{d}}}}{{\\mathrm{{d}}{first}}}"),
                false => format!("\\frac{{\\mathrm{{d}}{first}}}{{\\mathrm{{d}}{second}}}"),
            },
            "pdv" => match second.is_empty() {
                true => format!("\\frac{{\\partial}}{{\\partial {first}}}"),
                false => format!("\\frac{{\\partial {first}}}{{\\partial {second}}}"),
            },
            "bra" => around("\\langle ", "|"),
            "ket" => around("|", "\\rangle "),
            "braket" => format!("\\langle {first}|{second}\\rangle "),
            "expval" => around("\\langle ", "\\rangle "),
            "vb" => set("mathbf"),
            "va" => set("vec"),
            // A matrix by another name: `detmat(a, b; c, d)`.
            _ if rows.len() > 1 => {
                let kind = match name.starts_with("det") || name.ends_with("det") {
                    true => "vmatrix",
                    false => "pmatrix",
                };
                let lines: Vec<String> = lines.into_iter().filter(|l| !l.is_empty()).collect();
                format!("\\begin{{{kind}}}{}\\end{{{kind}}}", lines.join(" \\\\ "))
            }
            _ => {
                let mut out = self.name(name, depth);
                let given = given.join(", ");
                joined_tex(&mut out, &between("(", &given, ")"));
                out
            }
        }
    }
}

/// Whether `node` is a bracket, and not what stands between two.
fn is_delimiter(node: Node) -> bool {
    matches!(
        node.kind(),
        "math_delimiter" | "(" | ")" | "[" | "]" | "{" | "}"
    )
}

/// `base` with what stands below and above it: over an arrow or an equals
/// sign, as Typst sets them, and else at its foot and its head.
fn attached(base: String, below: Option<String>, above: Option<String>) -> String {
    let sign = base
        .trim()
        .trim_start_matches('{')
        .trim_end_matches('}')
        .trim();
    let sign = sign.strip_prefix("\\mathop{").map_or(sign, |sign| {
        sign.trim_end_matches("\\limits")
            .trim_end_matches('}')
            .trim()
    });
    let arrow = match sign {
        "\\to" | "\\rightarrow" | "\\longrightarrow" => Some("\\xrightarrow"),
        "\\leftarrow" | "\\longleftarrow" => Some("\\xleftarrow"),
        "\\leftrightarrow" | "\\longleftrightarrow" => Some("\\xleftrightarrow"),
        "\\Rightarrow" | "\\Longrightarrow" => Some("\\xRightarrow"),
        "\\Leftarrow" | "\\Longleftarrow" => Some("\\xLeftarrow"),
        "\\Leftrightarrow" | "\\Longleftrightarrow" => Some("\\xLeftrightarrow"),
        "\\mapsto" | "\\longmapsto" => Some("\\xmapsto"),
        "\\hookrightarrow" => Some("\\xhookrightarrow"),
        "\\hookleftarrow" => Some("\\xhookleftarrow"),
        "\\twoheadrightarrow" => Some("\\xtwoheadrightarrow"),
        _ => None,
    };
    if (below.is_some() || above.is_some())
        && let Some(arrow) = arrow
    {
        let below = below.map_or(String::new(), |below| format!("[{{{below}}}]"));
        return format!("{arrow}{below}{{{}}}", above.unwrap_or_default());
    }
    let relation = [
        "=",
        "<",
        ">",
        "\\sim",
        "\\simeq",
        "\\cong",
        "\\approx",
        "\\equiv",
        "\\le",
        "\\ge",
        "\\coloneqq",
        "\\ne",
        "\\propto",
    ];
    if relation.contains(&sign) {
        let mut out = sign.to_string();
        if let Some(above) = above {
            out = format!("\\overset{{{above}}}{{{out}}}");
        }
        if let Some(below) = below {
            out = format!("\\underset{{{below}}}{{{out}}}");
        }
        return out;
    }
    let mut out = base;
    for (mark, script) in [('_', below), ('^', above)] {
        if let Some(script) = script {
            out.push_str(&format!("{mark}{{{script}}}"));
        }
    }
    out
}

/// A function's arguments: in their rows, and those with a name.
fn cells<'t, 's>(arguments: Node<'t>, source: &'s str) -> (Cells<'t>, Vec<(&'s str, Node<'t>)>) {
    let mut rows: Cells = vec![vec![Vec::new()]];
    let mut named = Vec::new();
    let mut cursor = arguments.walk();
    let all: Vec<Node> = arguments.children(&mut cursor).collect();
    let last = all.len().saturating_sub(1);
    for (i, child) in all.into_iter().enumerate() {
        match child.kind() {
            "(" if i == 0 => {}
            ")" if i == last => {}
            "," => {
                if let Some(row) = rows.last_mut() {
                    row.push(Vec::new());
                }
            }
            ";" => rows.push(vec![Vec::new()]),
            "named" => {
                let name = child.child_by_field_name("name");
                if let (Some(name), Some(value)) = (
                    name,
                    child
                        .child_by_field_name("value")
                        .or_else(|| child.named_child(1)),
                ) {
                    named.push((source.get(name.byte_range()).unwrap_or(""), value));
                }
            }
            "line_comment" | "block_comment" => {}
            _ => {
                if let Some(cell) = rows.last_mut().and_then(|row| row.last_mut()) {
                    cell.push(child);
                }
            }
        }
    }
    // (What a name, or a comma at the end, leaves empty.)
    for row in &mut rows {
        while row.len() > 1 && row.last().is_some_and(Vec::is_empty) {
            row.pop();
        }
    }
    if rows.len() > 1 {
        rows.retain(|row| row.iter().any(|cell| !cell.is_empty()));
    }
    (rows, named)
}

/// `inner` between two signs, as tall as it is where it is tall.
fn between(open: &str, inner: &str, close: &str) -> String {
    let tall = [
        "\\frac", "\\sum", "\\prod", "\\int", "\\begin", "\\big", "\\binom", "\\over",
    ]
    .iter()
    .any(|word| inner.contains(word));
    // (No pair reaches over a column or a line.)
    let whole = inner.contains("\\begin") || !(inner.contains('&') || inner.contains("\\\\"));
    let mut out = String::new();
    match tall && whole {
        true => {
            out.push_str("\\left");
            joined_tex(&mut out, if open.is_empty() { "." } else { open });
            joined_tex(&mut out, inner);
            joined_tex(&mut out, "\\right");
            joined_tex(&mut out, if close.is_empty() { "." } else { close });
        }
        false => {
            out.push_str(open);
            joined_tex(&mut out, inner);
            joined_tex(&mut out, close);
        }
    }
    out
}

fn words(text: &str) -> String {
    let text: String = text
        .chars()
        .map(|c| match c {
            '\\' | '^' | '~' => " ".to_string(),
            '{' | '}' | '$' | '&' | '#' | '_' | '%' => format!("\\{c}"),
            c => c.to_string(),
        })
        .collect();
    match text.trim().is_empty() {
        true => String::new(),
        false => format!("\\text{{{text}}}"),
    }
}

/// An operator of the project's own: its name in upright letters, or the
/// sign it is made of.
fn operator(name: &str, limits: bool) -> String {
    let name = name.trim();
    let words = match name
        .strip_prefix("\\text{")
        .and_then(|n| n.strip_suffix('}'))
    {
        Some(words) => words,
        None => name,
    };
    match words.contains(['\\', '{', '}']) {
        true if limits => format!("\\mathop{{{name}}}\\limits"),
        true => format!("{{{name}}}"),
        false => {
            let star = if limits { "*" } else { "" };
            let words = words.trim().replace(' ', "\\,");
            format!("\\operatorname{star}{{{words}}}")
        }
    }
}

/// A sign as it is, where it is none of TeX's.
fn sign(c: char) -> String {
    match c {
        '{' | '}' | '$' | '&' | '#' | '_' | '%' => format!("\\{c}"),
        '*' => "\\ast ".to_string(),
        '−' => "-".to_string(),
        '‖' => "\\|".to_string(),
        c => c.to_string(),
    }
}

fn delimiter(text: &str) -> String {
    match text {
        "{" => "\\{".to_string(),
        "}" => "\\}".to_string(),
        "||" | "‖" => "\\|".to_string(),
        "[|" => "\\llbracket ".to_string(),
        "|]" => "\\rrbracket ".to_string(),
        "⟨" => "\\langle ".to_string(),
        "⟩" => "\\rangle ".to_string(),
        "⌊" => "\\lfloor ".to_string(),
        "⌋" => "\\rfloor ".to_string(),
        "⌈" => "\\lceil ".to_string(),
        "⌉" => "\\rceil ".to_string(),
        other => other.to_string(),
    }
}

fn shorthand(text: &str) -> &str {
    match text {
        "->" => "\\to ",
        "<-" => "\\leftarrow ",
        "<->" => "\\leftrightarrow ",
        "-->" => "\\longrightarrow ",
        "<--" => "\\longleftarrow ",
        "<-->" => "\\longleftrightarrow ",
        "=>" => "\\Rightarrow ",
        "<==" => "\\Longleftarrow ",
        "==>" => "\\Longrightarrow ",
        "<=>" => "\\Leftrightarrow ",
        "<==>" => "\\Longleftrightarrow ",
        "|->" => "\\mapsto ",
        "|=>" => "\\Mapsto ",
        ">->" => "\\rightarrowtail ",
        "->>" => "\\twoheadrightarrow ",
        "~>" => "\\rightsquigarrow ",
        "<=" => "\\le ",
        ">=" => "\\ge ",
        "!=" => "\\ne ",
        "..." => "\\ldots ",
        ":=" => "\\coloneqq ",
        "::=" => "::=",
        "=:" => "\\eqqcolon ",
        "<<" => "\\ll ",
        ">>" => "\\gg ",
        "<<<" => "\\lll ",
        ">>>" => "\\ggg ",
        "||" => "\\|",
        "[|" => "\\llbracket ",
        "|]" => "\\rrbracket ",
        "~" => "\\sim ",
        "*" => "\\ast ",
        "-" => "-",
        other => other,
    }
}

/// What a name of Typst's own is in TeX.
fn own_name(name: &str) -> String {
    let mut letters = name.chars();
    if let (Some(first), Some(second), None) = (letters.next(), letters.next(), letters.next())
        && first == second
        && first.is_ascii_uppercase()
    {
        return format!("\\mathbb{{{first}}}");
    }
    if let Some(known) = known(name) {
        // With a space after a command's name, which letters may follow.
        return match known.starts_with('\\') && known.ends_with(|c: char| c.is_alphabetic()) {
            true => format!("{known} "),
            false => known.to_string(),
        };
    }
    if FUNCTIONS.contains(&name) {
        return format!("\\{name} ");
    }
    if OPERATORS.contains(&name) {
        return operator(name, matches!(name, "limsup" | "liminf"));
    }
    let sign = super::plain::name_of(name);
    match sign != name && sign.chars().count() == 1 {
        true => sign,
        false => match name.chars().count() {
            1 => name.to_string(),
            _ => format!("\\mathrm{{{}}}", name.replace('-', "\\text{-}")),
        },
    }
}

/// The sign `name` goes by. One with less turns than it has is the nearest
/// that has them: `arrow.bar` is `arrow.r.bar`.
fn known(name: &str) -> Option<&'static str> {
    if let Some(known) = NAMES.get(&ordered(name)) {
        return Some(known);
    }
    let (base, turns) = name.split_once('.')?;
    let turns: Vec<&str> = turns.split('.').collect();
    let near = SIGNS.iter().filter(|(sign, _)| {
        let mut parts = sign.split('.');
        let of = parts.next() == Some(base);
        let parts: Vec<&str> = parts.collect();
        of && turns.iter().all(|turn| parts.contains(turn))
    });
    let nearest = near.min_by_key(|(sign, _)| sign.split('.').count());
    nearest.map(|(_, tex)| *tex)
}

/// A name with its turns in one order: `subset.eq.not` and `subset.not.eq`
/// are one sign.
fn ordered(name: &str) -> String {
    let mut parts: Vec<&str> = name.split('.').collect();
    if let Some(turns) = parts.get_mut(1..) {
        turns.sort_unstable();
    }
    parts.join(".")
}

static NAMES: LazyLock<HashMap<String, &'static str>> = LazyLock::new(|| {
    SIGNS
        .iter()
        .map(|(name, tex)| (ordered(name), *tex))
        .collect()
});

/// The operators TeX has by the same name, and those it has not.
const FUNCTIONS: &[&str] = &[
    "arccos", "arcsin", "arctan", "arg", "cos", "cosh", "cot", "coth", "csc", "deg", "det", "dim",
    "exp", "gcd", "hom", "inf", "ker", "lg", "lim", "liminf", "limsup", "ln", "log", "max", "min",
    "Pr", "sec", "sin", "sinh", "sup", "tan", "tanh",
];
const OPERATORS: &[&str] = &[
    "csch", "ctg", "id", "im", "lcm", "sech", "sinc", "tg", "tr", "Tr", "rank", "argmax", "argmin",
];

const SIGNS: &[(&str, &str)] = &[
    ("alpha", "\\alpha"),
    ("beta", "\\beta"),
    ("gamma", "\\gamma"),
    ("delta", "\\delta"),
    ("epsilon", "\\varepsilon"),
    ("epsilon.alt", "\\epsilon"),
    ("zeta", "\\zeta"),
    ("eta", "\\eta"),
    ("theta", "\\theta"),
    ("theta.alt", "\\vartheta"),
    ("iota", "\\iota"),
    ("kappa", "\\kappa"),
    ("kappa.alt", "\\varkappa"),
    ("lambda", "\\lambda"),
    ("mu", "\\mu"),
    ("nu", "\\nu"),
    ("xi", "\\xi"),
    ("omicron", "o"),
    ("pi", "\\pi"),
    ("pi.alt", "\\varpi"),
    ("rho", "\\rho"),
    ("rho.alt", "\\varrho"),
    ("sigma", "\\sigma"),
    ("sigma.alt", "\\varsigma"),
    ("tau", "\\tau"),
    ("upsilon", "\\upsilon"),
    ("phi", "\\varphi"),
    ("phi.alt", "\\phi"),
    ("chi", "\\chi"),
    ("psi", "\\psi"),
    ("omega", "\\omega"),
    ("Gamma", "\\Gamma"),
    ("Delta", "\\Delta"),
    ("Theta", "\\Theta"),
    ("Lambda", "\\Lambda"),
    ("Xi", "\\Xi"),
    ("Pi", "\\Pi"),
    ("Sigma", "\\Sigma"),
    ("Upsilon", "\\Upsilon"),
    ("Phi", "\\Phi"),
    ("Psi", "\\Psi"),
    ("Omega", "\\Omega"),
    ("sum", "\\sum"),
    ("product", "\\prod"),
    ("product.co", "\\coprod"),
    ("integral", "\\int"),
    ("integral.double", "\\iint"),
    ("integral.triple", "\\iiint"),
    ("integral.cont", "\\oint"),
    ("integral.surf", "\\oiint"),
    ("union", "\\cup"),
    ("union.big", "\\bigcup"),
    ("union.sq", "\\sqcup"),
    ("union.sq.big", "\\bigsqcup"),
    ("union.plus", "\\uplus"),
    ("sect", "\\cap"),
    ("sect.big", "\\bigcap"),
    ("sect.sq", "\\sqcap"),
    ("inter", "\\cap"),
    ("inter.big", "\\bigcap"),
    ("inter.sq", "\\sqcap"),
    ("in", "\\in"),
    ("in.not", "\\notin"),
    ("in.rev", "\\ni"),
    ("subset", "\\subset"),
    ("subset.eq", "\\subseteq"),
    ("subset.not", "\\not\\subset"),
    ("subset.eq.not", "\\nsubseteq"),
    ("subset.neq", "\\subsetneq"),
    ("subset.sq", "\\sqsubset"),
    ("subset.eq.sq", "\\sqsubseteq"),
    ("supset", "\\supset"),
    ("supset.eq", "\\supseteq"),
    ("supset.eq.not", "\\nsupseteq"),
    ("supset.neq", "\\supsetneq"),
    ("supset.eq.sq", "\\sqsupseteq"),
    ("nothing", "\\varnothing"),
    ("emptyset", "\\varnothing"),
    ("without", "\\setminus"),
    ("backslash", "\\backslash"),
    ("complement", "\\complement"),
    ("forall", "\\forall"),
    ("exists", "\\exists"),
    ("exists.not", "\\nexists"),
    ("not", "\\neg"),
    ("and", "\\land"),
    ("and.big", "\\bigwedge"),
    ("or", "\\lor"),
    ("or.big", "\\bigvee"),
    ("xor", "\\oplus"),
    ("xor.big", "\\bigoplus"),
    ("top", "\\top"),
    ("bot", "\\bot"),
    ("tack.r", "\\vdash"),
    ("tack.l", "\\dashv"),
    ("tack.t", "\\bot"),
    ("tack.b", "\\top"),
    ("tack.r.double", "\\vDash"),
    ("tack.r.not", "\\nvdash"),
    ("tack.r.double.not", "\\nvDash"),
    ("models", "\\models"),
    ("forces", "\\Vdash"),
    ("therefore", "\\therefore"),
    ("because", "\\because"),
    ("qed", "\\blacksquare"),
    ("eq", "="),
    ("eq.not", "\\ne"),
    ("eq.triple", "\\equiv"),
    ("eq.def", "\\overset{\\text{def}}{=}"),
    ("eq.delta", "\\triangleq"),
    ("eq.est", "\\overset{?}{=}"),
    ("colon.eq", "\\coloneqq"),
    ("eq.colon", "\\eqqcolon"),
    ("equiv", "\\equiv"),
    ("equiv.not", "\\not\\equiv"),
    ("approx", "\\approx"),
    ("approx.eq", "\\approxeq"),
    ("approx.not", "\\not\\approx"),
    ("tilde", "\\sim"),
    ("tilde.op", "\\sim"),
    ("tilde.eq", "\\simeq"),
    ("tilde.equiv", "\\cong"),
    ("tilde.not", "\\nsim"),
    ("prop", "\\propto"),
    ("lt", "<"),
    ("lt.eq", "\\le"),
    ("lt.eq.slant", "\\leqslant"),
    ("lt.double", "\\ll"),
    ("lt.tilde", "\\lesssim"),
    ("lt.approx", "\\lessapprox"),
    ("lt.triple", "\\lll"),
    ("lt.not", "\\nless"),
    ("lt.eq.not", "\\nleq"),
    ("lt.tri", "\\vartriangleleft"),
    ("gt", ">"),
    ("gt.eq", "\\ge"),
    ("gt.eq.slant", "\\geqslant"),
    ("gt.double", "\\gg"),
    ("gt.tilde", "\\gtrsim"),
    ("gt.approx", "\\gtrapprox"),
    ("gt.triple", "\\ggg"),
    ("gt.not", "\\ngtr"),
    ("gt.eq.not", "\\ngeq"),
    ("gt.tri", "\\vartriangleright"),
    ("prec", "\\prec"),
    ("prec.eq", "\\preceq"),
    ("succ", "\\succ"),
    ("succ.eq", "\\succeq"),
    ("plus", "+"),
    ("plus.minus", "\\pm"),
    ("minus", "-"),
    ("minus.plus", "\\mp"),
    ("plus.circle", "\\oplus"),
    ("plus.o", "\\oplus"),
    ("plus.circle.big", "\\bigoplus"),
    ("plus.o.big", "\\bigoplus"),
    ("minus.circle", "\\ominus"),
    ("minus.o", "\\ominus"),
    ("times", "\\times"),
    ("times.circle", "\\otimes"),
    ("times.o", "\\otimes"),
    ("times.circle.big", "\\bigotimes"),
    ("times.o.big", "\\bigotimes"),
    ("times.l", "\\ltimes"),
    ("times.r", "\\rtimes"),
    ("div", "\\div"),
    ("dot", "\\cdot"),
    ("dot.op", "\\cdot"),
    ("dot.c", "\\cdot"),
    ("dot.basic", "."),
    ("dot.circle", "\\odot"),
    ("dot.o", "\\odot"),
    ("dot.circle.big", "\\bigodot"),
    ("ast", "\\ast"),
    ("ast.op", "\\ast"),
    ("star", "\\star"),
    ("star.op", "\\star"),
    ("convolve", "\\ast"),
    ("compose", "\\circ"),
    ("bullet", "\\bullet"),
    ("join", "\\bowtie"),
    ("wreath", "\\wr"),
    ("dots", "\\ldots"),
    ("dots.h", "\\ldots"),
    ("dots.l", "\\ldots"),
    ("dots.c", "\\cdots"),
    ("dots.h.c", "\\cdots"),
    ("dots.v", "\\vdots"),
    ("dots.down", "\\ddots"),
    ("arrow", "\\rightarrow"),
    ("arrow.r", "\\rightarrow"),
    ("arrow.l", "\\leftarrow"),
    ("arrow.t", "\\uparrow"),
    ("arrow.b", "\\downarrow"),
    ("arrow.l.r", "\\leftrightarrow"),
    ("arrow.t.b", "\\updownarrow"),
    ("arrow.r.double", "\\Rightarrow"),
    ("arrow.l.double", "\\Leftarrow"),
    ("arrow.t.double", "\\Uparrow"),
    ("arrow.b.double", "\\Downarrow"),
    ("arrow.l.r.double", "\\Leftrightarrow"),
    ("arrow.r.long", "\\longrightarrow"),
    ("arrow.l.long", "\\longleftarrow"),
    ("arrow.l.r.long", "\\longleftrightarrow"),
    ("arrow.r.double.long", "\\Longrightarrow"),
    ("arrow.l.double.long", "\\Longleftarrow"),
    ("arrow.l.r.double.long", "\\Longleftrightarrow"),
    ("arrow.r.bar", "\\mapsto"),
    ("arrow.r.long.bar", "\\longmapsto"),
    ("arrow.r.hook", "\\hookrightarrow"),
    ("arrow.l.hook", "\\hookleftarrow"),
    ("arrow.r.tail", "\\rightarrowtail"),
    ("arrow.r.wave", "\\rightsquigarrow"),
    ("arrow.l.bar", "↤"),
    ("arrow.zigzag", "↯"),
    ("arrow.r.twohead", "\\twoheadrightarrow"),
    ("arrow.r.squiggly", "\\rightsquigarrow"),
    ("arrow.r.dashed", "\\dashrightarrow"),
    ("arrow.r.not", "\\nrightarrow"),
    ("arrow.r.double.not", "\\nRightarrow"),
    ("arrow.tr", "\\nearrow"),
    ("arrow.br", "\\searrow"),
    ("arrow.tl", "\\nwarrow"),
    ("arrow.bl", "\\swarrow"),
    ("arrow.ccw", "\\circlearrowleft"),
    ("arrow.cw", "\\circlearrowright"),
    ("arrows.rr", "\\rightrightarrows"),
    ("arrows.lr", "\\leftrightarrows"),
    ("arrows.rl", "\\rightleftarrows"),
    ("harpoons.rtlb", "\\rightleftharpoons"),
    ("harpoon.rt", "\\rightharpoonup"),
    ("infinity", "\\infty"),
    ("oo", "\\infty"),
    ("partial", "\\partial"),
    ("diff", "\\partial"),
    ("nabla", "\\nabla"),
    ("gradient", "\\nabla"),
    ("laplace", "\\Delta"),
    ("prime", "'"),
    ("degree", "^{\\circ}"),
    ("planck", "h"),
    ("planck.reduce", "\\hbar"),
    ("ell", "\\ell"),
    ("aleph", "\\aleph"),
    ("Re", "\\Re"),
    ("Im", "\\Im"),
    ("dif", "\\mathrm{d}"),
    ("Dif", "\\mathrm{D}"),
    ("dotless.i", "\\imath"),
    ("dotless.j", "\\jmath"),
    ("angle", "\\angle"),
    ("angle.arc", "\\measuredangle"),
    ("angle.spheric", "\\sphericalangle"),
    ("perp", "\\perp"),
    ("parallel", "\\parallel"),
    ("parallel.not", "\\nparallel"),
    ("divides", "\\mid"),
    ("divides.not", "\\nmid"),
    ("mid", "\\mid"),
    ("bar.v", "|"),
    ("bar.v.double", "\\|"),
    ("bar", "|"),
    ("dash", "\\text{–}"),
    ("dash.em", "\\text{—}"),
    ("hyph", "\\text{-}"),
    ("zws", "{}"),
    ("zwj", "{}"),
    ("qedhere", "{}"),
    ("slash", "/"),
    ("percent", "\\%"),
    ("square", "\\square"),
    ("square.stroked", "\\square"),
    ("square.filled", "\\blacksquare"),
    ("triangle", "\\triangle"),
    ("triangle.t", "\\triangle"),
    ("triangle.r", "\\triangleright"),
    ("triangle.l", "\\triangleleft"),
    ("diamond", "\\diamond"),
    ("circle", "\\bigcirc"),
    ("circle.small", "\\circ"),
    ("circle.filled", "\\bullet"),
    ("circle.filled.small", "\\bullet"),
    ("ballot", "\\square"),
    ("triangle.stroked.t", "\\triangle"),
    ("triangle.stroked.r", "\\triangleright"),
    ("triangle.stroked.l", "\\triangleleft"),
    ("triangle.filled.t", "\\blacktriangle"),
    ("triangle.filled.r", "\\blacktriangleright"),
    ("paren.l", "("),
    ("paren.r", ")"),
    ("bracket.l", "["),
    ("bracket.r", "]"),
    ("brace.l", "\\{"),
    ("brace.r", "\\}"),
    ("angle.l", "\\langle"),
    ("angle.r", "\\rangle"),
    ("chevron.l", "\\langle"),
    ("chevron.r", "\\rangle"),
    ("floor.l", "\\lfloor"),
    ("floor.r", "\\rfloor"),
    ("ceil.l", "\\lceil"),
    ("ceil.r", "\\rceil"),
    ("space", "\\ "),
    ("space.nobreak", "~"),
    ("space.quad", "\\quad"),
    ("space.en", "\\enspace"),
    ("space.thin", "\\,"),
    ("space.hair", "\\,"),
    ("space.med", "\\:"),
    ("space.third", "\\;"),
    ("space.quarter", "\\:"),
    ("space.sixth", "\\,"),
    ("quad", "\\quad"),
    ("wide", "\\qquad"),
    ("thin", "\\,"),
    ("med", "\\:"),
    ("thick", "\\;"),
    ("mod", "\\bmod"),
    ("dagger", "\\dagger"),
    ("dagger.double", "\\ddagger"),
    ("section", "\\S"),
    ("checkmark", "\\checkmark"),
    ("colon", ":"),
    ("comma", ","),
    ("semi", ";"),
    ("excl", "!"),
    ("quest", "?"),
    ("amp", "\\&"),
    ("hash", "\\#"),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn written(formula: &str) -> String {
        let commands = Commands::of([
            "#let norm2(x) = $lr(‖ #x ‖)_2$\n#let argmin = math.op(\"arg min\", limits: true)\n\
             #let vx = $bold(x)$\n",
        ]);
        let source = format!("${formula}$");
        let tree = parse(&source, Lang::Typst).unwrap();
        tex(tree.root_node().named_child(0).unwrap(), &source, &commands)
    }

    #[test]
    fn a_formula_is_the_tex_that_is_set_the_same() {
        let said: &[(&str, &str)] = &[
            ("x_i^2", "x_{i}^{2}"),
            ("f: A -> B", "f:A\\to B"),
            ("sum_(i=1)^n x_i", "\\sum _{i=1}^{n}x_{i}"),
            ("(a + b) / (2 c)", "\\frac{a+b}{2c}"),
            ("alpha phi phi.alt RR", "\\alpha \\varphi \\phi \\mathbb{R}"),
            (
                "sqrt(x + 1) root(3, y) √z",
                "\\sqrt{x+1}\\sqrt[3]{y}\\sqrt{z}",
            ),
            ("f(x)", "f(x)"),
            ("f(a/b)", "f\\left(\\frac{a}{b}\\right)"),
            (
                "sin(x) lim_(n -> oo) a_n",
                "\\sin (x)\\lim _{n\\to \\infty }a_{n}",
            ),
            ("abs(x) norm(x/2)", "|x|\\left\\|\\frac{x}{2}\\right\\|"),
            ("dash(x) arrow.l.r(x)", "\\bar{x}\\overleftrightarrow{x}"),
            ("x \"if\" y", "x\\text{ if }y"),
            (
                "bb(E) cal(L) bold(x) hat(x) hat(x y)",
                "\\mathbb{E}\\mathcal{L}\\boldsymbol{x}\\hat{x}\\widehat{xy}",
            ),
            ("f'' {x | x > 0}", "f''\\{x|x>0\\}"),
            ("a != b <= c", "a\\ne b\\le c"),
            ("A subset.eq.not B in.not C", "A\\nsubseteq B\\notin C"),
            ("underbrace(a, \"n\")", "\\underbrace{a}_{\\text{n}}"),
            ("op(\"tr\") x", "\\operatorname{tr}x"),
            ("a #h(1em) b", "a\\quad b"),
            ("arrow.r.double.long", "\\Longrightarrow"),
            ("arrow.bar x arrow.hook", "\\mapsto x\\hookrightarrow"),
            (
                "x ->^g y limits(->)^(i_1)",
                "x\\xrightarrow{g}y\\xrightarrow{i_{1}}",
            ),
            ("x =^\"def\" y", "x\\overset{\\text{def}}{=}y"),
            ("]a, b[ := {x}", "]a,b[\\coloneqq \\{x\\}"),
            ("#op($oo$) z", "{\\infty}z"),
            ("detmat(a; b)", "\\begin{vmatrix}a \\\\ b\\end{vmatrix}"),
        ];
        for (typst, tex) in said {
            assert_eq!(written(typst), *tex, "{typst}");
        }
    }

    #[test]
    fn rows_and_cases_are_environments() {
        assert_eq!(
            written(" mat(1, 2; 3, 4; delim: \"[\") "),
            "\\begin{bmatrix}1 & 2 \\\\ 3 & 4\\end{bmatrix}"
        );
        assert_eq!(
            written(" cases(1 &\"if\" x, 0) "),
            "\\begin{cases}1&\\text{if }x \\\\ 0\\end{cases}"
        );
        assert_eq!(
            written(" a &= b \\ &= c "),
            "\\begin{aligned}a&=b\\\\ &=c\\end{aligned}"
        );
        assert_eq!(
            written(" a \\ b "),
            "\\begin{gathered}a\\\\ b\\end{gathered}"
        );
        assert_eq!(
            written("vec(a, b)"),
            "\\begin{pmatrix}a \\\\ b\\end{pmatrix}"
        );
    }

    #[test]
    fn what_the_project_defines_is_in_its_place() {
        assert_eq!(written("norm2(a + b)"), "\\|a+b\\|_{2}");
        assert_eq!(
            written("argmin_x vx"),
            "\\operatorname*{arg\\,min}_{x}\\boldsymbol{x}"
        );
    }

    #[test]
    fn a_function_not_known_is_its_name() {
        assert_eq!(written("foo(x, y)"), "\\mathrm{foo}(x, y)");
        assert_eq!(written("alpha(x)"), "\\alpha (x)");
        assert_eq!(written("foo-baz"), "\\mathrm{foo}-\\mathrm{baz}");
    }
}
