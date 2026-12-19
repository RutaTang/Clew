//! Typst, as Clew reads it: what a `.typ` file holds — its headings, its
//! theorems and figures, the functions it defines — its labels, and what it
//! refers to and loads ([`crate::passages`]).
//!
//! Read off the file's syntax tree. Typst has one grammar for its markup,
//! its formulas and its code, and no statements of its own: a theorem is a
//! call of a function some package or the project defines, told by the
//! names papers give them, as LaTeX's environments are.

use std::collections::HashMap;

use tree_sitter::{Node, Tree};

use crate::imports::RawImport;
use crate::latex::statement_kind;
use crate::passages::{Document, Label, Names, Passage, Reference, kind, one_line, opening_words};

mod formula;
mod letters;
mod made;
mod marked;
mod page;
mod plain;
mod pointed;
mod title;

pub(crate) use letters::letters;
pub use made::Commands;
pub(crate) use marked::marked;
pub use page::page;
pub(crate) use plain::plain_by;
pub use plain::plain_text;
pub use pointed::pointed;
pub(crate) use title::title;

/// How much of `text`, a passage, states it: what it begins with, and not the
/// proof after it.
pub(crate) fn stated(text: &str) -> usize {
    let tree = crate::highlight::parse(text, crate::highlight::Lang::Typst);
    let first = tree.as_ref().and_then(|tree| {
        let mut cursor = tree.root_node().walk();
        let mut nodes = tree.root_node().named_children(&mut cursor);
        nodes.find(|node| !matches!(node.kind(), "comment" | "parbreak"))
    });
    first.map_or(text.len(), |node| node.end_byte())
}

/// `source`, parsed as `tree`, read as a document.
pub fn document(source: &str, tree: &Tree) -> Document {
    let mut reader = Reader {
        source,
        own: HashMap::new(),
        renamed: HashMap::new(),
        out: Vec::new(),
        labels: Vec::new(),
        references: Vec::new(),
        imports: Vec::new(),
        open: Vec::new(),
        statement: None,
        stored: 0,
    };
    reader.markup(tree.root_node(), 0);
    reader.untitled(tree.root_node());
    reader.finish()
}

/// How a Typst file is drawn: its sections' titles as a definition's name,
/// its labels and what refers to them alike, its formulas apart from its
/// prose — the last pattern that matches a node is the one that counts.
pub const HIGHLIGHTS: &str = r##"
(identifier) @variable
[
  "+" "-" "−" "*" "/" "==" "!=" "<" "<=" ">" ">=" "="
  "+=" "-=" "−=" "*=" "/=" "=>" ".."
] @operator
["(" ")" "[" "]" "{" "}"] @punctuation.bracket
["," ";" "." ":"] @punctuation.delimiter
["#" "$"] @punctuation.special
[
  "let" "set" "show" "context" "if" "else" "for" "while" "return"
  "import" "include" "as" "and" "or" "not" "in"
  (break_statement) (continue_statement)
] @keyword
(code "#" @keyword [
  (let_binding) (set_rule) (show_rule) (contextual) (module_import)
  (module_include) (return_statement) (conditional) (for_loop) (while_loop)
])
(code "#" @function [(call) (field_access) (identifier)])

(string) @string
(escape) @escape
[(int) (float) (numeric)] @number
[(bool) (none) (auto)] @constant.builtin
[(line_comment) (block_comment) (shebang)] @comment

(named name: (identifier) @property)
(parameters (identifier) @variable.parameter)
(parameters (named name: (identifier) @variable.parameter))
(parameters (spread value: (identifier) @variable.parameter))
(closure parameters: (identifier) @variable.parameter)
(closure parameters: (_ (identifier) @variable.parameter))
(closure parameters: (_ (named name: (identifier) @variable.parameter)))

(call function: (identifier) @function)
(call function: (field_access field: (identifier) @function))
(set_rule target: (identifier) @function)
(set_rule target: (field_access field: (identifier) @function))
(show_rule selector: (identifier) @function)
(show_rule selector: (field_access field: (identifier) @function))
(show_rule transform: (identifier) @function)
(let_binding name: (identifier) @function.definition)
(let_binding
  pattern: (identifier) @function.definition
  value: (closure))

(heading) @function.definition
(heading_marker) @keyword
(strong "*" @punctuation.special)
(emph "_" @punctuation.special)
[(list_marker) (enum_marker) (term_marker)] @keyword
(term) @property
[(linebreak) (shorthand)] @punctuation.special
(url) @string.special
[(label) (reference)] @label
(raw_span) @string
(raw_block) @punctuation.special
(raw_block (raw_text) @string)
(raw_block (raw_lang) @property (raw_text) @embedded)

(math) @constant
(math_ident) @function
(math_call function: (math_ident) @function)
[(primes) (root_sign) (align_point)] @operator
(math (string) @string)
"##;

/// How deep a file's nesting is followed: past it, what is inside is passed
/// over.
const DEEPEST: usize = 160;

/// Whether the call `node` of `name` is a heading: Typst's own, or a book
/// template's `#part[…]` and `#chapter("…")`, which are given a title alone.
fn heads(node: Node, name: &str) -> bool {
    let titles = Reader::unnamed(node);
    let is_text = |n: &Node| matches!(n.kind(), "content_block" | "string");
    name == "heading" || (titles.len() == 1 && titles.iter().all(is_text))
}

/// A heading whose section is not ended.
struct Open {
    passage: usize,
    level: usize,
}

/// The last statement read — a theorem, an exercise — which a proof right
/// after it is of.
struct Statement {
    passage: usize,
    /// How many passages there were when it ended.
    passages: usize,
    /// The byte it ends at.
    end: usize,
}

/// What a label after it names.
#[derive(Clone, Copy)]
enum Labelled {
    Passage(usize),
    /// A formula on its own line, by its bytes: listed once it has a label.
    Formula(usize, usize),
    /// A figure with no caption.
    Figure(&'static str, usize, usize),
}

struct Reader<'s> {
    source: &'s str,
    /// The kinds of statement the file's own functions make: `theorem` of
    /// `#let theorem = thmbox("theorem", "Theorem")`.
    own: HashMap<&'s str, &'static str>,
    /// The names an `import … as` gives, and what they are where they are
    /// defined.
    renamed: HashMap<&'s str, &'s str>,
    out: Vec<Option<Passage>>,
    labels: Vec<Label>,
    references: Vec<Reference>,
    imports: Vec<RawImport>,
    open: Vec<Open>,
    statement: Option<Statement>,
    /// How many functions, rules and stored values hold what is read: what
    /// is written there is made where they are used, and is no passage.
    stored: usize,
}

impl<'s> Reader<'s> {
    fn text(&self, node: Node) -> &'s str {
        self.source.get(node.byte_range()).unwrap_or("")
    }

    /// Reads markup — a file, a `[…]` — piece by piece: a label names the
    /// element before it, and a section goes on to the next heading of its
    /// level or the end of what holds it.
    fn markup(&mut self, node: Node, depth: usize) {
        if depth > DEEPEST {
            return;
        }
        let opened = self.open.len();
        let mut last: Option<Labelled> = None;
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            match child.kind() {
                "label" => match last.take() {
                    Some(of) => self.label(child, of),
                    // On a word, an item, a block: a place in the passage
                    // around it.
                    None if self.stored == 0 => {
                        let text = self.text(child);
                        self.labels.push(Label {
                            name: text
                                .trim_start_matches('<')
                                .trim_end_matches('>')
                                .to_string(),
                            at: child.start_byte(),
                        });
                    }
                    None => {}
                },
                "heading" => last = self.heading(child, opened, depth),
                "code" => last = self.code(child, opened, depth),
                "equation" => {
                    self.inside(child, depth);
                    let text = self.text(child);
                    let own_line = text[1..].starts_with(char::is_whitespace)
                        && text[..text.len().max(1) - 1].ends_with(char::is_whitespace);
                    last =
                        own_line.then(|| Labelled::Formula(child.start_byte(), child.end_byte()));
                }
                "parbreak" | "line_comment" | "block_comment" | "[" | "]" | ";" => {}
                "text" if self.text(child).trim().is_empty() => {}
                "text" => last = None,
                _ => {
                    last = None;
                    self.visit(child, depth + 1);
                }
            }
        }
        let end = match node.child(node.child_count().saturating_sub(1) as u32) {
            Some(bracket) if bracket.kind() == "]" => bracket.start_byte(),
            _ => node.end_byte(),
        };
        while self.open.len() > opened {
            self.end_section(end);
        }
    }

    /// Ends the innermost open section before byte `at`.
    fn end_section(&mut self, at: usize) {
        if let Some(open) = self.open.pop()
            && let Some(passage) = self.out[open.passage].as_mut()
        {
            let text = &self.source[passage.start..at.max(passage.start)];
            passage.end = (passage.start + text.trim_end().len()).max(passage.end);
        }
    }

    fn push(&mut self, kind: &'static str, name: String, start: usize, end: usize) -> usize {
        self.out.push(Some(Passage {
            kind,
            name,
            start,
            end,
            head: end,
            titled: false,
        }));
        self.out.len() - 1
    }

    /// [`Reader::push`] of a passage whose name is its author's title.
    fn push_titled(&mut self, kind: &'static str, name: String, start: usize, end: usize) -> usize {
        let passage = self.push(kind, name, start, end);
        if let Some(p) = self.out[passage].as_mut() {
            p.titled = true;
        }
        passage
    }

    /// `== Title`.
    fn heading(&mut self, node: Node, opened: usize, depth: usize) -> Option<Labelled> {
        self.inside(node, depth);
        let marker = node.child(0)?;
        let level = self.text(marker).trim().len();
        let title = plain::of(node, self.source);
        self.section(&title, level, node.start_byte(), node.end_byte(), opened)
    }

    fn section(
        &mut self,
        title: &str,
        level: usize,
        start: usize,
        end: usize,
        opened: usize,
    ) -> Option<Labelled> {
        if self.stored > 0 || title.is_empty() {
            return None;
        }
        while self.open.len() > opened && self.open.last().is_some_and(|o| o.level >= level) {
            self.end_section(start);
        }
        self.statement = None;
        let head = start + self.source[start..end].trim_end().len();
        let passage = self.push_titled(kind::HEADING, one_line(title), start, head);
        self.open.push(Open { passage, level });
        Some(Labelled::Passage(passage))
    }

    /// A label written after an element, which it names.
    fn label(&mut self, node: Node, of: Labelled) {
        let text = self.text(node);
        let name = text.trim_start_matches('<').trim_end_matches('>');
        if self.stored > 0 || name.is_empty() {
            return;
        }
        let passage = match of {
            Labelled::Passage(passage) => passage,
            Labelled::Formula(start, end) => self.push(kind::EQUATION, one_line(name), start, end),
            Labelled::Figure(of, start, end) => self.push(of, one_line(name), start, end),
        };
        self.labels.push(Label {
            name: name.to_string(),
            at: node.start_byte(),
        });
        if let Some(passage) = self.out[passage].as_mut() {
            // (In its passage, where what asks which passage holds it looks.)
            passage.end = passage.end.max(node.end_byte());
            if passage.name.is_empty() {
                passage.name = one_line(name);
            }
        }
        if let Some(statement) = self.statement.as_mut()
            && matches!(of, Labelled::Passage(p) if p == statement.passage)
        {
            statement.end = node.end_byte();
        }
    }

    /// `#…` in markup: a call or a statement of code.
    fn code(&mut self, node: Node, opened: usize, depth: usize) -> Option<Labelled> {
        let mut cursor = node.walk();
        let child = node.named_children(&mut cursor).next()?;
        match child.kind() {
            "call" => self.call(child, node.start_byte(), Some(opened), depth + 1),
            "content_block" => {
                self.markup(child, depth + 1);
                None
            }
            _ => {
                self.visit(child, depth + 1);
                None
            }
        }
    }

    /// Reads what is in `node`, whatever it is.
    fn inside(&mut self, node: Node, depth: usize) {
        if depth > DEEPEST {
            return;
        }
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            self.visit(child, depth + 1);
        }
    }

    fn visit(&mut self, node: Node, depth: usize) {
        match node.kind() {
            "text" | "raw_block" | "raw_span" | "string" | "line_comment" | "block_comment"
            | "parbreak" | "shorthand" | "escape" | "url" => {}
            "content_block" => self.markup(node, depth),
            "call" => {
                self.call(node, node.start_byte(), None, depth);
            }
            "reference" => {
                if let Some(marker) = node.child(0) {
                    let name = self.text(marker).trim_start_matches('@');
                    self.refer(Names::Label, name, marker.start_byte() + 1);
                }
                self.inside(node, depth);
            }
            // A label written as a value: what `#link(<x>)` goes to.
            "label" => {
                let text = self.text(node);
                let name = text.trim_start_matches('<').trim_end_matches('>');
                self.refer(Names::Label, name, node.start_byte() + 1);
            }
            "let_binding" => self.let_binding(node, depth),
            "show_rule" => {
                // (A rule for the whole document, `#show: paper.with(…)`,
                // is a call like another.)
                for field in ["selector", "transform"] {
                    let Some(part) = node.child_by_field_name(field) else {
                        continue;
                    };
                    if part.kind() == "identifier" {
                        self.refer(Names::Command, self.text(part), part.start_byte());
                        continue;
                    }
                    self.stored += 1;
                    self.visit(part, depth + 1);
                    self.stored -= 1;
                }
            }
            "set_rule" => self.inside(node, depth),
            "closure" => {
                self.stored += 1;
                self.inside(node, depth);
                self.stored -= 1;
            }
            "math_call" => {
                if let Some(function) = node.child_by_field_name("function") {
                    self.refer(Names::Command, self.text(function), function.start_byte());
                }
                self.inside(node, depth);
            }
            "module_import" | "module_include" => self.import(node),
            _ => self.inside(node, depth),
        }
    }

    fn refer(&mut self, names: Names, name: &str, at: usize) {
        self.refer_on(names, name, at, None);
    }

    /// A reference to `name`, called on the value or the module `on`.
    fn refer_on(&mut self, names: Names, name: &str, at: usize, on: Option<&str>) {
        let name = match names {
            Names::Command if on.is_none() => self.renamed.get(name).copied().unwrap_or(name),
            _ => name,
        };
        if !name.is_empty() {
            self.references.push(Reference {
                names,
                name: name.to_string(),
                at,
                on: on.map(|on| self.renamed.get(on).copied().unwrap_or(on).to_string()),
            });
        }
    }

    /// What the function named at `name` is called on: the last name before
    /// the dot, or nothing a name says (`(a, b).map(…)`).
    fn called_on(&self, name: Node) -> Option<&'s str> {
        let access = name.parent()?;
        if access.kind() != "field_access" || access.child_by_field_name("field")?.id() != name.id()
        {
            return None;
        }
        let object = access.child_by_field_name("object")?;
        Some(match object.kind() {
            "identifier" => self.text(object),
            "field_access" => object
                .child_by_field_name("field")
                .map_or("", |field| self.text(field)),
            _ => "",
        })
    }

    /// The name a call's function goes by: `theorem` of `theorem`, of
    /// `thm.theorem` and of `theorem.with`.
    fn function_name<'t>(&self, call: Node<'t>) -> Option<(&'s str, Node<'t>)> {
        function_name(call, self.source)
    }

    /// The value the call's argument `name` is given.
    fn named<'t>(&self, call: Node<'t>, name: &str) -> Option<Node<'t>> {
        let arguments = call.child_by_field_name("arguments")?;
        let mut cursor = arguments.walk();
        arguments
            .named_children(&mut cursor)
            .filter(|n| n.kind() == "named")
            .find(|n| {
                n.child_by_field_name("name")
                    .is_some_and(|of| self.text(of) == name)
            })
            .and_then(|n| n.child_by_field_name("value"))
    }

    /// The call's arguments that have no name.
    fn unnamed<'t>(call: Node<'t>) -> Vec<Node<'t>> {
        let Some(arguments) = call.child_by_field_name("arguments") else {
            return Vec::new();
        };
        let mut cursor = arguments.walk();
        arguments
            .named_children(&mut cursor)
            .filter(|n| {
                !matches!(
                    n.kind(),
                    "named" | "spread" | "line_comment" | "block_comment"
                )
            })
            .collect()
    }

    /// A call, which begins at byte `start`; in markup, with how many
    /// sections were open where that markup begins.
    fn call(
        &mut self,
        node: Node,
        start: usize,
        opened: Option<usize>,
        depth: usize,
    ) -> Option<Labelled> {
        if depth > DEEPEST {
            return None;
        }
        let Some((name, at)) = self.function_name(node) else {
            self.inside(node, depth);
            return None;
        };
        self.refer_on(Names::Command, name, at.start_byte(), self.called_on(at));
        let end = node.end_byte();
        match name {
            "cite" => {
                for argument in Self::unnamed(node) {
                    if argument.kind() == "label" {
                        let text = self.text(argument);
                        let name = text.trim_start_matches('<').trim_end_matches('>');
                        self.refer(Names::Work, name, argument.start_byte() + 1);
                    } else {
                        self.visit(argument, depth + 1);
                    }
                }
                return None;
            }
            "bibliography" => {
                let mut files = Vec::new();
                let mut arguments = Self::unnamed(node);
                while let Some(argument) = arguments.pop() {
                    match argument.kind() {
                        "string" => files.push(self.text(argument).trim_matches('"')),
                        "array" | "parenthesized" => {
                            let mut cursor = argument.walk();
                            arguments.extend(argument.named_children(&mut cursor));
                        }
                        _ => {}
                    }
                }
                for file in files.into_iter().rev() {
                    self.imports.push(RawImport {
                        module: format!("{}{file}", crate::latex::BIBLIOGRAPHY),
                        line: node.start_position().row + 1,
                        is_mod_decl: false,
                    });
                }
                return None;
            }
            "heading" | "part" | "chapter"
                if self.stored == 0 && opened.is_some() && heads(node, name) =>
            {
                self.arguments(node, depth);
                let title = Self::unnamed(node)
                    .last()
                    .map(|n| plain::of(*n, self.source))
                    .unwrap_or_default();
                let level = ["level", "depth"]
                    .iter()
                    .find_map(|of| self.named(node, of))
                    .and_then(|n| self.text(n).parse().ok())
                    .unwrap_or(usize::from(name != "part"));
                return self.section(&title, level, start, end, opened.unwrap_or(0));
            }
            _ => {}
        }
        if self.stored > 0 {
            self.arguments(node, depth);
            return None;
        }
        if name == "figure" {
            return self.figure(node, name, start, depth);
        }
        let of = match self.own.get(name) {
            Some(own) => Some(*own),
            None if name == "slide" || name.ends_with("-slide") => Some(kind::SLIDE),
            None => statement_kind(&name.replace(['-', '_'], " "))
                .or_else(|| statement_kind(name.rsplit(['-', '_']).next().unwrap_or(name))),
        };
        // (A statement has a body: `#note[…]`, not `#note`.)
        let blocks: Vec<Node> = Self::unnamed(node)
            .into_iter()
            .filter(|n| n.kind() == "content_block")
            .collect();
        let (Some(of), Some(body)) = (of, blocks.last()) else {
            // What has a caption is a figure, whoever made the function.
            if self.named(node, "caption").is_some() {
                return self.figure(node, name, start, depth);
            }
            self.arguments(node, depth);
            return None;
        };
        if blocks.len() == 1 && self.in_a_sentence(node) {
            self.arguments(node, depth);
            return None;
        }
        self.passage(node, of, start, *body, blocks.len(), depth)
    }

    /// Whether the call `node` stands among the words of a line: `a
    /// #defn[set]` marks a word of its sentence, and is no definition set
    /// apart from the text.
    fn in_a_sentence(&self, node: Node) -> bool {
        let of = node.parent().filter(|p| p.kind() == "code").unwrap_or(node);
        let words = |near: Option<Node>, between: &dyn Fn(Node) -> std::ops::Range<usize>| {
            near.filter(|n| n.kind() == "text").is_some_and(|n| {
                !self.source[between(n)].contains('\n')
                    && self.text(n).contains(|c: char| c.is_alphanumeric())
            })
        };
        words(of.prev_sibling(), &|n| n.end_byte()..of.start_byte())
            || words(of.next_sibling(), &|n| of.end_byte()..n.start_byte())
    }

    /// A theorem, a definition, a slide: a call whose last argument is its
    /// text.
    fn passage(
        &mut self,
        node: Node,
        of: &'static str,
        start: usize,
        body: Node,
        blocks: usize,
        depth: usize,
    ) -> Option<Labelled> {
        let end = node.end_byte();
        let title = ["title", "name", "info", "note", "caption"]
            .iter()
            .find_map(|of| self.named(node, of))
            .or_else(|| {
                Self::unnamed(node).into_iter().find(|n| match n.kind() {
                    "string" => true,
                    "content_block" => blocks > 1 && n.id() != body.id(),
                    _ => false,
                })
            })
            .map(|n| one_line(&plain::of(n, self.source)))
            .filter(|title| !title.is_empty() && !matches!(title.as_str(), "none" | "auto"));
        if of == kind::PROOF
            && title.is_none()
            && let Some(of) = self.statement_proved(start)
        {
            // The theorem goes on to its proof's end.
            self.arguments(node, depth);
            if let Some(passage) = self.out[of].as_mut() {
                passage.end = end;
            }
            return Some(Labelled::Passage(of));
        }
        let passage = self.push(of, String::new(), start, body.start_byte() + 1);
        let before = self.labels.len();
        self.arguments(node, depth);
        let label = self.label_given(node);
        let titled = title.is_some();
        let name = match title {
            Some(title) => title,
            // Named by its label once that is read; a slide with neither is
            // what its headings are, and listed by them.
            None => self
                .labels
                .get(before..)
                .and_then(|labels| {
                    labels
                        .iter()
                        .find(|l| label.is_some_and(|n| n.start_byte() == l.at))
                })
                .map(|l| one_line(&l.name))
                .unwrap_or_default(),
        };
        if let Some(p) = self.out[passage].as_mut() {
            p.end = end;
            p.name = name;
            p.titled = titled;
        }
        // (The words it begins with, should no label follow.)
        if of != kind::SLIDE {
            self.unnamed_yet(passage, body);
        }
        let provable = matches!(
            of,
            kind::THEOREM | kind::EXERCISE | kind::ASSUMPTION | kind::EXAMPLE | kind::DEFINITION
        );
        if provable {
            self.statement = Some(Statement {
                passage,
                passages: self.out.len(),
                end,
            });
        }
        Some(Labelled::Passage(passage))
    }

    /// Names `passage` by how its text begins, where it has no title and no
    /// label follows it.
    fn unnamed_yet(&mut self, passage: usize, body: Node) {
        let named = self.out[passage]
            .as_ref()
            .is_none_or(|p| !p.name.is_empty());
        let labelled = || {
            // What follows the call in the markup around it.
            let mut next = body.parent()?.parent()?;
            while next.parent()?.kind() == "code" {
                next = next.parent()?;
            }
            let mut after = next.next_sibling()?;
            while matches!(after.kind(), "parbreak" | "line_comment" | "block_comment") {
                after = after.next_sibling()?;
            }
            (after.kind() == "label").then_some(())
        };
        if named || labelled().is_some() {
            return;
        }
        let words = opening_words(&plain::opening(body, self.source, 0));
        if let Some(p) = self.out[passage].as_mut() {
            p.name = words;
        }
    }

    /// The statement a proof that begins at byte `at` is of: the one right
    /// before it.
    fn statement_proved(&mut self, at: usize) -> Option<usize> {
        let statement = self.statement.take()?;
        let alone = self.out[statement.passages..].iter().flatten().all(|p| {
            matches!(
                p.kind,
                kind::EQUATION | kind::FIGURE | kind::TABLE | kind::LISTING
            )
        });
        (alone && at.saturating_sub(statement.end) <= 1500).then_some(statement.passage)
    }

    /// The label a package takes as an argument, `label: <thm:x>`, kept as
    /// one of the passage begun last.
    fn label_given<'t>(&mut self, call: Node<'t>) -> Option<Node<'t>> {
        let given = self
            .named(call, "label")
            .or_else(|| self.named(call, "tag"));
        let label = given.filter(|n| n.kind() == "label")?;
        let text = self.text(label);
        let name = text.trim_start_matches('<').trim_end_matches('>');
        self.labels.push(Label {
            name: name.to_string(),
            at: label.start_byte(),
        });
        Some(label)
    }

    /// `#figure(…)`, or the figure that another function, `name`, makes: a
    /// picture, a table, a listing, by what it holds — or is called.
    fn figure(&mut self, node: Node, name: &str, start: usize, depth: usize) -> Option<Labelled> {
        let content = Self::unnamed(node).into_iter().next();
        let of = figure_kind(name, self.named(node, "kind"), content, self.source);
        let caption = self
            .named(node, "caption")
            .map(|n| one_line(&sentence(&plain::of(n, self.source))))
            .filter(|c| !c.is_empty() && c != "none");
        let end = node.end_byte();
        let passage = caption.map(|caption| self.push_titled(of, caption, start, end));
        self.arguments(node, depth);
        if passage.is_some() {
            self.label_given(node);
        }
        Some(match passage {
            Some(passage) => Labelled::Passage(passage),
            None => Labelled::Figure(of, start, end),
        })
    }

    /// Reads a call's arguments, the label it takes as one aside.
    fn arguments(&mut self, call: Node, depth: usize) {
        // (What is called, where it is more than a name.)
        if let Some(function) = call.child_by_field_name("function")
            && function.kind() == "field_access"
            && let Some(object) = function.child_by_field_name("object")
            && object.kind() != "identifier"
        {
            self.visit(object, depth + 1);
        }
        let Some(arguments) = call.child_by_field_name("arguments") else {
            return;
        };
        let mut cursor = arguments.walk();
        for argument in arguments.named_children(&mut cursor) {
            if argument.kind() != "named" {
                self.visit(argument, depth + 1);
                continue;
            }
            let Some(value) = argument.child_by_field_name("value") else {
                continue;
            };
            let name = argument
                .child_by_field_name("name")
                .map_or("", |n| self.text(n));
            if value.kind() == "label" && matches!(name, "label" | "tag") {
                continue;
            }
            self.visit(value, depth + 1);
        }
    }

    /// `#let name = value`, `#let name(…) = value`.
    fn let_binding(&mut self, node: Node, depth: usize) {
        let value = node.child_by_field_name("value");
        let name = node
            .child_by_field_name("name")
            .or_else(|| node.child_by_field_name("pattern"))
            .filter(|n| n.kind() == "identifier");
        let Some(name_node) = name else {
            // `#let (theorem, proof) = …`: names, and no one definition.
            self.stored += 1;
            self.inside(node, depth);
            self.stored -= 1;
            return;
        };
        let name = self.text(name_node);
        let function = node.child_by_field_name("parameters").is_some()
            || value.is_some_and(|v| v.kind() == "closure" || self.is_partial(v));
        let of = match value {
            _ if function => Some("function"),
            Some(value) if self.stored == 0 => self.made(name, value).or(Some("constant")),
            _ => None,
        };
        // From the `#` before it, in markup.
        let start = match node.parent() {
            Some(code) if code.kind() == "code" => code.start_byte(),
            _ => node.start_byte(),
        };
        if let Some(of) = of {
            let passage = self.push(of, name.to_string(), start, node.end_byte());
            if let Some(p) = self.out[passage].as_mut()
                && let Some(value) = value
            {
                p.head = match value.kind() {
                    "closure" => value
                        .child_by_field_name("body")
                        .map_or(value.start_byte(), |b| b.start_byte()),
                    _ => value.start_byte(),
                };
            }
        }
        self.stored += 1;
        self.inside(node, depth);
        self.stored -= 1;
    }

    /// Whether `value` is a function with some of its arguments given:
    /// `block.with(fill: red)`.
    fn is_partial(&self, value: Node) -> bool {
        value.kind() == "call"
            && value.child_by_field_name("function").is_some_and(|f| {
                f.kind() == "field_access"
                    && f.child_by_field_name("field")
                        .is_some_and(|field| self.text(field) == "with")
            })
    }

    /// The environment `value` makes, where it makes one of numbered
    /// statements: `thmbox("theorem", "Theorem")`. Its kind is kept for the
    /// calls of it.
    fn made(&mut self, name: &'s str, value: Node) -> Option<&'static str> {
        if value.kind() != "call" {
            return None;
        }
        let (maker, _) = self.function_name(value)?;
        let maker = maker.to_lowercase();
        let makes = maker.starts_with("thm")
            || ["theorem", "thmenv", "mathblock", "mathenv", "make-env"]
                .iter()
                .any(|word| maker.contains(word));
        if !makes {
            return None;
        }
        let of = statement_kind(name).or_else(|| {
            Self::unnamed(value)
                .into_iter()
                .filter(|n| matches!(n.kind(), "string" | "content_block"))
                .find_map(|n| statement_kind(&plain::of(n, self.source)))
        });
        if let Some(of) = of {
            self.own.insert(name, of);
        }
        Some(kind::ENVIRONMENT)
    }

    /// `#import "x.typ": a, b as c` and `#include "x.typ"`.
    fn import(&mut self, node: Node) {
        let mut cursor = node.walk();
        for item in node.named_children(&mut cursor) {
            if item.kind() == "renamed_import_item"
                && let Some(path) = item.child_by_field_name("path")
                && let Some(alias) = item.child_by_field_name("alias")
            {
                let of = self.text(path).rsplit('.').next().unwrap_or("").trim();
                self.renamed.insert(self.text(alias), of);
            }
        }
        // (A module held in a variable names no file.)
        let Some(source) = node
            .child_by_field_name("source")
            .filter(|s| s.kind() == "string")
        else {
            return;
        };
        let module = self.text(source).trim_matches('"').trim();
        if module.is_empty() {
            return;
        }
        // `#import "lib/draw.typ" as d`: a module by another name.
        if let Some(alias) = node
            .child_by_field_name("alias")
            .filter(|a| a.kind() == "identifier")
        {
            let file = module.rsplit('/').next().unwrap_or(module);
            let stem = file.strip_suffix(".typ").unwrap_or(file);
            self.renamed.insert(self.text(alias), stem);
        }
        let mark = match node.kind() {
            "module_include" => INCLUDE,
            _ => "",
        };
        self.imports.push(RawImport {
            module: format!("{mark}{module}"),
            line: node.start_position().row + 1,
            is_mod_decl: false,
        });
    }

    /// The text before the first heading, or with none at all — a chapter's
    /// part in a file of its own — as a passage called by its first words.
    fn untitled(&mut self, root: Node) {
        let heading = self
            .out
            .iter()
            .flatten()
            .filter(|p| p.kind == kind::HEADING)
            .map(|p| p.start)
            .min();
        let end = heading.unwrap_or(self.source.len());
        let mut cursor = root.walk();
        // Each paragraph that has words of its own: where it begins, and
        // its words.
        let mut paragraphs: Vec<(usize, String)> = Vec::new();
        let mut begun = None;
        let mut words = String::new();
        for child in root.children(&mut cursor) {
            // (Where the grammar lost its way, what follows can be code.)
            if child.start_byte() >= end || child.is_error() {
                break;
            }
            match child.kind() {
                "parbreak" => {
                    if let Some(start) = begun.take() {
                        paragraphs.push((start, std::mem::take(&mut words)));
                    }
                }
                "line_comment" | "block_comment" => {}
                "text" => {
                    words.push_str(self.text(child));
                    words.push(' ');
                    if !self.text(child).trim().is_empty() {
                        begun.get_or_insert(child.start_byte());
                    }
                }
                // (What code makes is no text: it begins none.)
                "code" => {}
                _ => {
                    begun.get_or_insert(child.start_byte());
                }
            }
        }
        paragraphs.extend(begun.map(|start| (start, words)));
        // (Nor is code the grammar took for words.)
        paragraphs.retain(|(_, words)| {
            crate::passages::run_length(words) != (0, 0) && !words.contains(['{', '}'])
        });
        if !crate::passages::is_prose(paragraphs.iter().map(|(_, words)| words.as_str())) {
            return;
        }
        let start = paragraphs[0].0;
        let name = opening_words(&plain::opening(root, self.source, start));
        let text = self.source[start..end].trim_end();
        if name.is_empty() || text.is_empty() {
            return;
        }
        let end = start + text.len();
        let passage = self.push(kind::HEADING, one_line(&name), start, end);
        if let Some(p) = self.out[passage].as_mut() {
            p.head = start;
        }
    }

    fn finish(self) -> Document {
        // (A slide with no title is listed by its headings.)
        let mut passages: Vec<Passage> = self
            .out
            .into_iter()
            .flatten()
            .filter(|p| !p.name.is_empty())
            .collect();
        passages.sort_by(|a, b| a.start.cmp(&b.start).then(b.end.cmp(&a.end)));
        Document {
            passages,
            labels: self.labels,
            references: self.references,
            imports: self.imports,
        }
    }
}

/// The mark of an `#include` in an import's module: what is written there
/// is put in, not what it defines made known.
pub const INCLUDE: &str = "include:";

/// How an import reads as the statement that wrote it.
pub fn statement(module: &str) -> String {
    if let Some(file) = module.strip_prefix(crate::latex::BIBLIOGRAPHY) {
        return format!("#bibliography(\"{file}\")");
    }
    match module.strip_prefix(INCLUDE) {
        Some(file) => format!("#include \"{file}\""),
        None => format!("#import \"{module}\""),
    }
}

/// The first sentence of a caption.
fn sentence(caption: &str) -> String {
    crate::latex::sentence(caption)
}

/// The name a call's function goes by, and where it is written: `theorem` of
/// `theorem`, of `thm.theorem` and of `theorem.with`.
fn function_name<'s, 't>(call: Node<'t>, source: &'s str) -> Option<(&'s str, Node<'t>)> {
    let text = |node: Node| source.get(node.byte_range()).unwrap_or("");
    let mut function = call.child_by_field_name("function")?;
    loop {
        match function.kind() {
            "identifier" => return Some((text(function), function)),
            "field_access" => {
                let field = function.child_by_field_name("field")?;
                let name = text(field);
                if !matches!(name, "with" | "where" | "display" | "at" | "get" | "final") {
                    return Some((name, field));
                }
                function = function.child_by_field_name("object")?;
            }
            _ => return None,
        }
    }
}

/// What the figure is that the function `name` makes: what it is said to be
/// by `of`, its `kind:`; or else what its content is, or what the function is
/// called.
fn figure_kind(name: &str, of: Option<Node>, content: Option<Node>, source: &str) -> &'static str {
    let of = of.and_then(|of| source.get(of.byte_range())).unwrap_or("");
    let held = match content.map_or("", |content| held(content, source)) {
        "" if name != "figure" => name,
        held => held,
    };
    let held = held.to_lowercase();
    match of.trim_matches('"') {
        "table" | "tbl" => kind::TABLE,
        "raw" | "code" | "listing" | "lst" => kind::LISTING,
        "algorithm" | "algo" | "lovelace" => kind::ALGORITHM,
        "" | "auto" if held.contains("tab") || held == "tblr" => kind::TABLE,
        "" | "auto" if held.contains("code") || held.starts_with("raw") => kind::LISTING,
        "" | "auto" if held.contains("algo") => kind::ALGORITHM,
        _ => kind::FIGURE,
    }
}

/// What a figure's content is made by: the function of its first call, or a
/// raw block.
fn held<'s>(node: Node, source: &'s str) -> &'s str {
    match node.kind() {
        "call" => function_name(node, source).map_or("", |(name, _)| name),
        "raw_block" => "raw_block",
        "content_block" | "code" | "parenthesized" | "code_block" => {
            let mut cursor = node.walk();
            node.named_children(&mut cursor)
                .find(|n| !matches!(n.kind(), "parbreak" | "set_rule" | "line_comment"))
                .map_or("", |n| held(n, source))
        }
        _ => "",
    }
}

#[cfg(test)]
mod tests;
