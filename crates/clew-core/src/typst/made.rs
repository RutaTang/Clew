//! What a Typst project's files define, put in the place of its uses:
//! `norm(x)` in a formula, where `#let norm(x) = $lr(‖ #x ‖)$` is read.
//!
//! Nothing is run. A function whose body is markup or a formula is that
//! with its arguments in it, and any other says what it is given.

use std::collections::HashMap;
use std::ops::Range;

use tree_sitter::Node;

use crate::highlight::{Lang, parse};

/// What a project's files define.
#[derive(Debug, Clone, Default)]
pub struct Commands {
    made: HashMap<String, Made>,
    /// The language the document is set in, as a locale names it.
    language: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Made {
    /// Its parameters, with what those that have a name are by themselves.
    parameters: Vec<(String, Option<String>)>,
    /// The one that takes all the others it is given: `..args`.
    rest: Option<String>,
    /// Whether it is a function, and not a value.
    function: bool,
    /// What it is, as markup that says it: `$…$`, `#[…]`, `#(…)`.
    body: String,
    /// What its statements are headed by, where it makes some: `Theorem` of
    /// `thmbox("theorem", "Theorem")`.
    title: Option<String>,
}

/// An argument, as it is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Given {
    Code(String),
    /// Of a function used in a formula.
    Math(String),
}

/// How long a body is at most.
const LONGEST: usize = 6000;

impl Commands {
    /// What the files `sources` define; of two of one name, the later.
    pub fn of<'a>(sources: impl IntoIterator<Item = &'a str>) -> Commands {
        let mut commands = Commands::default();
        for source in sources {
            commands.read(source);
        }
        commands
    }

    pub fn is_empty(&self) -> bool {
        self.made.is_empty()
    }

    /// The names that are something else here than `others` make them.
    pub fn other_than<'a>(&'a self, others: &'a Commands) -> impl Iterator<Item = &'a str> {
        let made = self.made.iter();
        let other = made.filter(|(name, of)| others.made.get(*name) != Some(of));
        other.map(|(name, _)| name.as_str())
    }

    /// Adds those of `others` whose names `which` takes, in the place of
    /// its own.
    pub fn add(&mut self, others: &Commands, which: impl Fn(&str) -> bool) {
        self.language = others.language.or(self.language);
        let made = others.made.iter().filter(|(name, _)| which(name.as_str()));
        self.made
            .extend(made.map(|(name, of)| (name.clone(), of.clone())));
    }

    /// Adds what `source` defines.
    pub fn read(&mut self, source: &str) {
        let Some(tree) = parse(source, Lang::Typst) else {
            return;
        };
        let root = tree.root_node();
        let mut cursor = root.walk();
        for code in root.children(&mut cursor).filter(|c| c.kind() == "code") {
            let mut cursor = code.walk();
            for child in code.named_children(&mut cursor) {
                if child.kind() == "let_binding" {
                    self.binding(child, source);
                }
            }
        }
        // (Set by the document itself, or in what its template does.)
        if source.contains("lang") {
            let mut left = vec![root];
            while let Some(node) = left.pop() {
                if matches!(node.kind(), "set_rule" | "call")
                    && let Some(language) = language(node, source)
                {
                    self.language = Some(language);
                    break;
                }
                let mut cursor = node.walk();
                let inner: Vec<Node> = node.named_children(&mut cursor).collect();
                left.extend(inner.into_iter().rev());
            }
        }
    }

    fn binding(&mut self, node: Node, source: &str) {
        let text = |node: Node| source.get(node.byte_range()).unwrap_or("");
        let name = node
            .child_by_field_name("name")
            .or_else(|| node.child_by_field_name("pattern"))
            .filter(|n| n.kind() == "identifier");
        let (Some(name), Some(mut value)) = (name, node.child_by_field_name("value")) else {
            return;
        };
        let mut taken = node.child_by_field_name("parameters");
        if taken.is_none()
            && value.kind() == "closure"
            && let Some(body) = value.child_by_field_name("body")
        {
            taken = value.child_by_field_name("parameters");
            value = body;
        }
        let mut parameters = Vec::new();
        let mut rest = None;
        if let Some(taken) = taken {
            let mut cursor = taken.walk();
            let all: Vec<Node> = match taken.kind() {
                "identifier" => vec![taken],
                _ => taken.named_children(&mut cursor).collect(),
            };
            for parameter in all {
                match parameter.kind() {
                    "identifier" => parameters.push((text(parameter).to_string(), None)),
                    "named" => {
                        let name = parameter.child_by_field_name("name").map_or("", text);
                        let value = parameter.child_by_field_name("value").map_or("", text);
                        parameters.push((name.to_string(), Some(value.to_string())));
                    }
                    "spread" => rest = parameter.named_child(0).map(|n| text(n).to_string()),
                    _ => {}
                }
            }
        }
        if value.byte_range().len() > LONGEST {
            return;
        }
        let made = Made {
            parameters,
            rest,
            function: taken.is_some(),
            body: as_markup(text(value), value.kind()),
            title: titled(value, source),
        };
        self.made.insert(text(name).to_string(), made);
    }

    /// The language the document is set in: English, where nothing says.
    pub(super) fn language(&self) -> &'static str {
        self.language.unwrap_or("en")
    }

    /// What the statements of the function `name` are headed by, where the
    /// project says.
    pub(super) fn title(&self, name: &str) -> Option<&str> {
        self.made.get(name)?.title.as_deref()
    }

    /// Whether the project makes a function `name`.
    pub(super) fn makes(&self, name: &str) -> bool {
        self.made.get(name).is_some_and(|made| made.function)
    }

    /// The value `name` is, as markup.
    pub(super) fn value(&self, name: &str) -> Option<&str> {
        let made = self.made.get(name).filter(|made| !made.function)?;
        Some(&made.body)
    }

    /// What the function `name` makes of what it is given, as markup.
    pub(super) fn called(
        &self,
        name: &str,
        given: &[Given],
        named: &[(String, Given)],
    ) -> Option<String> {
        let made = self.made.get(name).filter(|made| made.function)?;
        let mut given = given.iter();
        let mut values: HashMap<&str, Given> = HashMap::new();
        for (parameter, default) in &made.parameters {
            let by_name = named.iter().find(|(name, _)| name == parameter);
            let value = match default {
                Some(default) => match by_name {
                    Some((_, value)) => value.clone(),
                    None => Given::Code(default.clone()),
                },
                None => given
                    .next()
                    .cloned()
                    .unwrap_or(Given::Code("none".to_string())),
            };
            values.insert(parameter, value);
        }
        if let Some(rest) = &made.rest {
            let known = |of: &str| made.parameters.iter().any(|(name, _)| name == of);
            let mut all: Vec<String> = given.map(Given::code).collect();
            all.extend(
                named
                    .iter()
                    .filter(|(name, _)| !known(name))
                    .map(|(name, value)| format!("{name}: {}", value.code())),
            );
            values.insert(rest, Given::Code(all.join(", ")));
        }
        Some(filled(&made.body, &values))
    }
}

/// An expression as markup that says it.
fn as_markup(text: &str, kind: &str) -> String {
    match kind {
        "equation" | "raw_span" | "raw_block" => text.to_string(),
        "binary" | "unary" | "closure" => format!("#({text})"),
        _ => format!("#{text}"),
    }
}

impl Given {
    /// In markup.
    fn markup(&self) -> String {
        match self {
            Given::Math(text) => format!("${text}$"),
            Given::Code(text) if text.starts_with(['$', '`']) => text.clone(),
            Given::Code(text) => format!("#{text}"),
        }
    }

    /// In a formula; with brackets round it where it is what something is
    /// raised to, or divided by.
    fn math(&self, attached: bool) -> String {
        let bracketed = |text: &str| match attached {
            true => format!("({text})"),
            false => text.to_string(),
        };
        match self {
            Given::Math(text) => bracketed(text),
            Given::Code(text) => match text.strip_prefix('$').and_then(|t| t.strip_suffix('$')) {
                Some(inner) => bracketed(inner.trim()),
                None => match text.strip_prefix('[').and_then(|t| t.strip_suffix(']')) {
                    Some(inner) => {
                        let words = super::plain_text(inner).replace(['"', '\\'], "");
                        format!("\"{words}\"")
                    }
                    None if text == "none" => String::new(),
                    None => text.clone(),
                },
            },
        }
    }

    fn code(&self) -> String {
        match self {
            Given::Code(text) => text.clone(),
            Given::Math(text) => format!("${text}$"),
        }
    }
}

/// `body`, markup, with `values` in the places of the names they go by.
fn filled(body: &str, values: &HashMap<&str, Given>) -> String {
    if values.is_empty() {
        return body.to_string();
    }
    let Some(tree) = parse(body, Lang::Typst) else {
        return body.to_string();
    };
    let mut places: Vec<(Range<usize>, String)> = Vec::new();
    let mut left = vec![(tree.root_node(), false)];
    while let Some((node, math)) = left.pop() {
        let math = match node.kind() {
            "math" => true,
            "content_block" => false,
            _ => math,
        };
        let value = match node.kind() {
            "identifier" | "math_ident" => values.get(&body[node.byte_range()]),
            // `..args`: the arguments themselves.
            "spread" => {
                let of = node.named_child(0).filter(|n| n.kind() == "identifier");
                let of = of.and_then(|n| values.get(&body[n.byte_range()]));
                if let Some(all) = of {
                    places.push((node.byte_range(), all.code()));
                    continue;
                }
                None
            }
            _ => None,
        };
        if let Some(value) = value
            && is_use(node)
        {
            let attached = |node: Node| {
                node.parent()
                    .is_some_and(|p| matches!(p.kind(), "math_attach" | "math_frac"))
            };
            let alone = node.parent().filter(|p| p.kind() == "code");
            places.push(match alone {
                Some(code) if math => (code.byte_range(), value.math(attached(code))),
                Some(code) => (code.byte_range(), value.markup()),
                None if math && node.kind() == "math_ident" => {
                    (node.byte_range(), value.math(attached(node)))
                }
                None => (node.byte_range(), value.code()),
            });
            continue;
        }
        let mut cursor = node.walk();
        left.extend(node.named_children(&mut cursor).map(|child| (child, math)));
    }
    places.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
    let mut out = body.to_string();
    for (range, text) in places {
        out.replace_range(range, &text);
    }
    out
}

/// Whether the name at `node` is used there: not an argument's name, a
/// field's, or a new one's.
fn is_use(node: Node) -> bool {
    let Some(parent) = node.parent() else {
        return false;
    };
    let is = |field: &str| {
        parent
            .child_by_field_name(field)
            .is_some_and(|n| n.id() == node.id())
    };
    match parent.kind() {
        "named" => !is("name"),
        "field_access" => !is("field"),
        "let_binding" => !(is("name") || is("pattern")),
        "parameters" => false,
        _ => true,
    }
}

/// What a value that makes statements heads them by: the last of the words
/// it is given, `thmbox("theorem", "Theorem")`.
fn titled(value: Node, source: &str) -> Option<String> {
    let text = |node: Node| source.get(node.byte_range()).unwrap_or("");
    if value.kind() != "call" {
        return None;
    }
    let maker = text(value.child_by_field_name("function")?).to_lowercase();
    if ![
        "thm",
        "theorem",
        "mathblock",
        "mathenv",
        "make-env",
        "proof",
    ]
    .iter()
    .any(|word| maker.contains(word))
    {
        return None;
    }
    let arguments = value.child_by_field_name("arguments")?;
    let mut cursor = arguments.walk();
    arguments
        .named_children(&mut cursor)
        .filter(|n| matches!(n.kind(), "string" | "content_block"))
        .map(|n| super::plain::of(n, source))
        .filter(|words| words.starts_with(|c: char| c.is_uppercase() || !c.is_ascii()))
        .last()
}

/// The language `#set text(lang: "de")` sets, or `template.with(lang: "de")`.
fn language(rule: Node, source: &str) -> Option<&'static str> {
    let text = |node: Node| source.get(node.byte_range()).unwrap_or("");
    let of = text(rule.named_child(0)?);
    if of != "text" && !of.ends_with(".with") {
        return None;
    }
    let mut cursor = rule.walk();
    let arguments = rule
        .named_children(&mut cursor)
        .find(|c| c.kind() == "arguments")?;
    let mut cursor = arguments.walk();
    let lang = arguments
        .named_children(&mut cursor)
        .filter(|n| n.kind() == "named")
        .find(|n| {
            let name = n.child_by_field_name("name").map_or("", text);
            matches!(name, "lang" | "language")
        })?;
    let lang = text(lang.child_by_field_name("value")?).trim_matches('"');
    ["en", "zh", "ja", "ko", "fr", "de", "es", "it", "pt", "ru"]
        .into_iter()
        .find(|known| *known == lang)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIB: &str = r##"
#set text(lang: "fr")
#let norm(x) = $lr(‖ #x ‖)$
#let vb(x, weight: "bold") = $bold(upright(x))_#weight$
#let note(body) = block(fill: red)[*Note.* #body]
#let who = [A. _Author_]
#let theorem = thmbox("theorem", "Théorème", fill: red)
#let twice = (a, b) => $#a #b$
"##;

    fn math(text: &str) -> Given {
        Given::Math(text.to_string())
    }

    fn code(text: &str) -> Given {
        Given::Code(text.to_string())
    }

    #[test]
    fn a_function_is_its_body_with_what_it_is_given() {
        let made = Commands::of([LIB]);
        let called = |name: &str, given: &[Given]| made.called(name, given, &[]);
        assert_eq!(called("norm", &[math("a + b")]).unwrap(), "$lr(‖ a + b ‖)$");
        assert_eq!(called("norm", &[code("$y$")]).unwrap(), "$lr(‖ y ‖)$");
        assert_eq!(
            called("vb", &[math("x")]).unwrap(),
            "$bold(upright(x))_\"bold\"$"
        );
        assert_eq!(
            called("note", &[code("[so]")]).unwrap(),
            "#block(fill: red)[*Note.* #[so]]"
        );
        assert_eq!(called("twice", &[math("1"), math("2")]).unwrap(), "$1 2$");
        assert_eq!(called("none-such", &[]), None);
    }

    #[test]
    fn what_is_left_over_goes_where_it_is_sent() {
        let made = Commands::of([
            "#let tab(..args, caption: none) = figure(table(stroke: none, ..args), caption: caption)\n\
             #let conf(title: none, doc) = {\n  set text(lang: \"zh\")\n  doc\n}\n",
        ]);
        let named = [
            ("columns".to_string(), code("2")),
            ("caption".to_string(), code("[C]")),
        ];
        assert_eq!(
            made.called("tab", &[code("[a]"), code("[b]")], &named)
                .unwrap(),
            "#figure(table(stroke: none, [a], [b], columns: 2), caption: [C])"
        );
        assert_eq!(made.language(), "zh");
    }

    #[test]
    fn a_value_and_a_title_are_known() {
        let made = Commands::of([LIB]);
        assert_eq!(made.value("who"), Some("#[A. _Author_]"));
        assert_eq!(made.title("theorem"), Some("Théorème"));
        assert_eq!(made.language(), "fr");
    }
}
