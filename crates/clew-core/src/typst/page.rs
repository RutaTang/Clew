//! A Typst document as a page to read ([`crate::passages::page`]).
//!
//! Read off its syntax tree, and not run: a function of Typst's own is read
//! as what it sets, the project's as their bodies with their arguments in
//! them ([`Commands::called`]), and one nothing is known of says the markup
//! it is given.

use std::sync::Arc;

use tree_sitter::Node;

use super::made::{Commands, Given};
use super::{figure_kind, plain};
use crate::highlight::{Lang, parse};
use crate::latex::statement_kind;
use crate::passages::kind;
use crate::passages::page::{
    Around, Block, Cited, Leads, Much, Notes, Own, Page, Side, Taken, Words, are_of, centred,
    headed, kind_word, list, listing, own_words, quoted, said, statement_word, table, written_at,
};

/// `source` as a page; `commands` are its project's, `around` the rest of it.
pub fn page(source: &str, commands: &Commands, around: &dyn Around, much: Much) -> Page {
    let mut writer = Writer {
        page: Page::default(),
        commands,
        around,
        much,
        long: 0,
        begun: 0,
        notes: Notes::default(),
        cited: Cited::default(),
        quotes: Vec::new(),
        title: None,
        bold: false,
        italic: false,
        left: 4000,
        files: 0,
        within: 0,
        from: None,
        text: 0,
        line: 0,
    };
    let mut blocks = writer.file(source);
    writer.notes.under(&mut blocks);
    let mut page = writer.page;
    page.set(&blocks);
    page
}

/// How deep markup is followed in markup, and files in files.
const DEEPEST: usize = 60;
const DEEPEST_FILE: usize = 16;

/// How many files a page takes in at most.
const MOST_FILES: usize = 400;

/// The sign a proof ends with.
const QED: &str = "□";

struct Writer<'w> {
    page: Page,
    commands: &'w Commands,
    around: &'w dyn Around,
    much: Much,
    /// How many letters are written.
    long: usize,
    /// How many paragraphs are begun round what is read now, each to be read
    /// to its end.
    begun: usize,
    notes: Notes,
    cited: Cited,
    /// The quotes open now, double ones `true`.
    quotes: Vec<bool>,
    /// The document's title, where a rule sets it.
    title: Option<String>,
    /// Whether what is read now is set bold, or slanted, already.
    bold: bool,
    italic: bool,
    /// How many uses of what the project defines are still read.
    left: usize,
    files: usize,
    /// How many files the one read is in, and what it is called: nothing,
    /// the page's own.
    within: usize,
    from: Option<Arc<str>>,
    /// Where in memory the file's text is, to know a piece of it from one of
    /// what is made of it; and the line of the last piece.
    text: usize,
    line: usize,
}

/// Markup being read: the paragraph it is in, and the list.
#[derive(Default)]
struct Run {
    out: Vec<Block>,
    words: Words,
    items: Vec<Vec<Block>>,
    /// What the list's first item is numbered, where they are.
    first: Option<usize>,
    /// The line being read, and those the paragraph and the list begin at.
    line: usize,
    words_at: usize,
    items_at: usize,
}

impl Run {
    /// What is read next is at `line`.
    fn at(&mut self, line: usize) {
        self.line = line;
        if self.words.text.trim().is_empty() {
            self.words_at = line;
        }
        if self.items.is_empty() {
            self.items_at = line;
        }
    }

    /// `blocks`, written at `line`.
    fn push(&mut self, blocks: impl IntoIterator<Item = Block>, line: usize) {
        let before = self.out.len();
        self.out.extend(blocks);
        written_at(&mut self.out[before..], line);
    }

    fn end_list(&mut self) {
        let items = std::mem::take(&mut self.items);
        let list = list(items, self.first.take());
        self.push(list, self.items_at);
    }

    fn end_words(&mut self) {
        let words = std::mem::take(&mut self.words);
        if let Some(block) = Block::words(&words.text) {
            self.end_list();
            self.push([block], self.words_at);
        }
    }

    fn blocks(&mut self, blocks: Vec<Block>) {
        self.end_words();
        self.end_list();
        self.push(blocks, self.line);
    }

    fn ended(mut self) -> Vec<Block> {
        self.end_words();
        self.end_list();
        self.out
    }
}

/// What a call is given: the arguments with no name, and those with one.
pub(super) type Arguments<'t, 's> = (Vec<Node<'t>>, Vec<(&'s str, Node<'t>)>);

pub(super) fn arguments<'t, 's>(call: Node<'t>, source: &'s str) -> Arguments<'t, 's> {
    let (mut unnamed, mut named) = (Vec::new(), Vec::new());
    if let Some(arguments) = call.child_by_field_name("arguments") {
        let mut cursor = arguments.walk();
        for argument in arguments.named_children(&mut cursor) {
            match argument.kind() {
                "named" => {
                    let name = argument.child_by_field_name("name");
                    let value = argument.child_by_field_name("value");
                    if let (Some(name), Some(value)) = (name, value) {
                        named.push((source.get(name.byte_range()).unwrap_or(""), value));
                    }
                }
                "spread" | "line_comment" | "block_comment" => {}
                _ => unnamed.push(argument),
            }
        }
    }
    (unnamed, named)
}

/// [`arguments`], each as it is written.
pub(super) fn given(call: Node, source: &str) -> (Vec<Given>, Vec<(String, Given)>) {
    let (unnamed, named) = arguments(call, source);
    let text = |node: Node| Given::Code(source.get(node.byte_range()).unwrap_or("").to_string());
    (
        unnamed.into_iter().map(text).collect(),
        named
            .into_iter()
            .map(|(name, value)| (name.to_string(), text(value)))
            .collect(),
    )
}

/// A string's text, its escapes read.
pub(super) fn unquoted(text: &str) -> String {
    let text = text.strip_prefix('"').unwrap_or(text);
    let text = text.strip_suffix('"').unwrap_or(text);
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(c) => out.push(c),
                None => {}
            },
            c => out.push(c),
        }
    }
    out
}

/// Whether the formula `text` stands on a line of its own.
fn own_line(text: &str) -> bool {
    let inner = text.strip_prefix('$').and_then(|t| t.strip_suffix('$'));
    inner.is_some_and(|t| {
        t.starts_with(char::is_whitespace) && t.ends_with(char::is_whitespace) && t.len() > 1
    })
}

impl Writer<'_> {
    /// Whether no more is to be read: but to the end of a paragraph that has
    /// begun, which would stop in the middle of a sentence.
    fn full(&self) -> bool {
        self.begun == 0 && matches!(self.much, Much::Letters(most) if self.long >= most)
    }

    fn own(&self, word: Own) -> &'static str {
        word.said(self.commands.language())
    }

    fn file(&mut self, source: &str) -> Vec<Block> {
        self.files += 1;
        let around = (self.text, self.line);
        (self.text, self.line) = (source.as_ptr() as usize, 1);
        let blocks = self.markup(source, 0);
        (self.text, self.line) = around;
        blocks
    }

    fn markup(&mut self, source: &str, depth: usize) -> Vec<Block> {
        let Some(tree) = parse(source, Lang::Typst) else {
            return Vec::new();
        };
        self.held(tree.root_node(), source, depth)
    }

    /// The markup `node` holds, as blocks.
    fn held(&mut self, node: Node, source: &str, depth: usize) -> Vec<Block> {
        let mut run = Run::default();
        self.pieces(node, source, &mut run, depth);
        run.ended()
    }

    /// The markup `node` holds, as words in a line.
    fn words(&mut self, node: Node, source: &str, depth: usize) -> String {
        let blocks = self.held(node, source, depth);
        let texts: Vec<String> = blocks
            .into_iter()
            .filter(|block| !block.text.starts_with("<div") && block.text != "</div>")
            .map(|block| match block.words {
                true => block.text,
                false => block.text.replace('\n', " "),
            })
            .collect();
        texts.join(" ")
    }

    /// An argument's words: markup, a string, a number.
    fn value_words(&mut self, node: Node, source: &str, depth: usize) -> String {
        let mut run = Run::default();
        self.value(node, source, &mut run, depth + 1);
        let blocks = run.ended();
        let texts: Vec<String> = blocks.into_iter().map(|block| block.text).collect();
        texts.join(" ").replace("\\\n", " ").replace('\n', " ")
    }

    fn value_blocks(&mut self, node: Node, source: &str, depth: usize) -> Vec<Block> {
        let mut run = Run::default();
        self.value(node, source, &mut run, depth + 1);
        run.ended()
    }

    fn pieces(&mut self, node: Node, source: &str, run: &mut Run, depth: usize) {
        if depth > DEEPEST {
            return;
        }
        let mut cursor = node.walk();
        let children: Vec<Node> = node.children(&mut cursor).collect();
        for child in children {
            let begun = usize::from(!run.words.text.trim().is_empty());
            if begun == 0 && self.full() {
                return;
            }
            self.begun += begun;
            self.piece(child, source, run, depth + 1);
            self.begun -= begun;
        }
    }

    fn piece(&mut self, node: Node, source: &str, run: &mut Run, depth: usize) {
        let text = source.get(node.byte_range()).unwrap_or("");
        let start = node.start_byte();
        // A space between two pieces is in neither of them.
        let before = source.get(..start).and_then(|s| s.chars().next_back());
        if before.is_some_and(char::is_whitespace) {
            run.words.space();
        }
        if source.as_ptr() as usize == self.text {
            self.line = node.start_position().row + 1;
        }
        run.at(self.line);
        match node.kind() {
            "[" | "]" | "{" | "}" | ";" | "*" | "_" | ":" | "#" | "line_comment"
            | "block_comment" | "label" | "heading_marker" | "list_marker" | "enum_marker"
            | "term_marker" | "let_binding" | "module_import" | "shebang" | "none" | "auto"
            | "for_loop" | "while_loop" => {}
            "set_rule" => {
                if node
                    .named_child(0)
                    .is_some_and(|n| &source[n.byte_range()] == "document")
                    && let (_, named) = arguments(node, source)
                    && let Some((_, title)) = named.iter().find(|(name, _)| *name == "title")
                {
                    self.title = Some(self.value_words(*title, source, depth));
                }
            }
            "text" => {
                self.long += text.len();
                match text {
                    "\"" | "'" => {
                        let mark = self.quote(before, text == "\"");
                        run.words.say(mark);
                    }
                    _ => run.words.say(text),
                }
            }
            "shorthand" => run.words.say(match text {
                "~" => " ",
                "---" => "—",
                "--" => "–",
                "..." => "…",
                "-?" => "",
                other => other,
            }),
            "escape" => {
                let sign = text.strip_prefix('\\').unwrap_or(text);
                let coded = sign
                    .strip_prefix("u{")
                    .and_then(|s| s.strip_suffix('}'))
                    .and_then(|s| u32::from_str_radix(s, 16).ok())
                    .and_then(char::from_u32);
                match coded {
                    Some(c) => run.words.say(&c.to_string()),
                    None => run.words.say(sign),
                }
            }
            "string" => run.words.say(&unquoted(text)),
            "url" => run.words.link(&said(text), text),
            "linebreak" => run.words.line_break(),
            "parbreak" => {
                self.quotes.clear();
                run.end_words();
            }
            "strong" | "emph" => {
                let mark = if node.kind() == "strong" { "**" } else { "*" };
                self.marked(mark, node, source, run, depth);
            }
            "raw_span" => run.words.code(text.trim_matches('`')),
            "raw_block" => self.raw(node, source, run),
            "equation" => self.equation(node, source, run),
            "reference" => self.reference(node, source, run, depth),
            "heading" => {
                let level = node
                    .child(0)
                    .map_or(1, |marker| source[marker.byte_range()].trim().len());
                let words = self.words(node, source, depth);
                self.long += words.chars().count();
                run.blocks(Block::heading(level + 1, &words).into_iter().collect());
            }
            "list_item" | "enum_item" | "term_item" => self.item(node, source, run, depth),
            "module_include" => {
                let module = node
                    .child_by_field_name("source")
                    .filter(|s| s.kind() == "string")
                    .map(|s| unquoted(&source[s.byte_range()]));
                if let Some(module) = module {
                    let blocks = self.taken(&format!("{}{module}", super::INCLUDE));
                    run.blocks(blocks);
                }
            }
            "show_rule" => {
                let all = node.child_by_field_name("selector").is_none();
                let by = node.child_by_field_name("transform").filter(|_| all);
                // `#show: conf.with(…)`, or `#show: doc => conf(…, doc)`.
                let by = by.and_then(|by| match by.kind() {
                    "closure" => by.child_by_field_name("body"),
                    _ => Some(by),
                });
                if let Some(call) = by.filter(|by| by.kind() == "call") {
                    let blocks = self.title_page(call, source, depth);
                    run.blocks(blocks);
                }
            }
            "code" => {
                let mut cursor = node.walk();
                let inner: Vec<Node> = node.named_children(&mut cursor).collect();
                for child in inner {
                    self.value(child, source, run, depth + 1);
                }
            }
            _ => self.value(node, source, run, depth),
        }
    }

    /// The mark a straight quote is set as, as Typst chooses it: one that is
    /// open is closed, and one after a letter is an apostrophe.
    fn quote(&mut self, before: Option<char>, double: bool) -> &'static str {
        let before = before.unwrap_or(' ');
        let open = self.quotes.last().copied();
        let (open_mark, close_mark) = match (self.commands.language(), double) {
            ("de", true) => ("„", "“"),
            ("de", false) => ("‚", "‘"),
            ("fr", true) => ("«\u{202F}", "\u{202F}»"),
            ("it" | "es" | "ru", true) => ("«", "»"),
            (_, true) => ("“", "”"),
            (_, false) => ("‘", "’"),
        };
        if before.is_numeric() && open != Some(double) {
            return if double { "″" } else { "′" };
        }
        if !double && open != Some(false) && before.is_alphabetic() {
            return "’";
        }
        if open == Some(double) && !before.is_whitespace() && !"([{".contains(before) {
            self.quotes.pop();
            return close_mark;
        }
        self.quotes.push(double);
        open_mark
    }

    /// `node`'s markup between two of `mark`, where it is not set so
    /// already.
    fn marked(&mut self, mark: &str, node: Node, source: &str, run: &mut Run, depth: usize) {
        let already = match mark {
            "**" => std::mem::replace(&mut self.bold, true),
            "*" => std::mem::replace(&mut self.italic, true),
            _ => false,
        };
        let words = self.words(node, source, depth);
        match mark {
            "**" => self.bold = already,
            "*" => self.italic = already,
            _ => {}
        }
        match already {
            true => run.words.put(&words),
            false => run.words.styled(mark, &words),
        }
    }

    fn equation(&mut self, node: Node, source: &str, run: &mut Run) {
        let own = own_line(&source[node.byte_range()]);
        let tex = super::formula::tex(node, source, self.commands);
        self.long += tex.chars().count() / 2;
        let letter = self.page.formula(&tex, !own);
        match own && !letter.is_empty() {
            true => run.blocks(vec![Block::other(letter)]),
            false => run.words.put(&letter),
        }
    }

    fn raw(&mut self, node: Node, source: &str, run: &mut Run) {
        let language = node
            .child_by_field_name("language")
            .map_or("", |n| source.get(n.byte_range()).unwrap_or(""));
        let mut cursor = node.walk();
        let code = node
            .named_children(&mut cursor)
            .find(|n| n.kind() == "raw_text")
            .map_or("", |n| source.get(n.byte_range()).unwrap_or(""));
        self.long += code.len();
        match code.contains('\n') {
            true => run.blocks(listing(code, language).into_iter().collect()),
            false => run.words.code(code),
        }
    }

    fn item(&mut self, node: Node, source: &str, run: &mut Run, depth: usize) {
        run.end_words();
        run.at(self.line);
        let marker = node
            .child(0)
            .map_or("", |m| source.get(m.byte_range()).unwrap_or(""));
        let first = match node.kind() {
            "enum_item" => Some(marker.trim_end_matches('.').parse().unwrap_or(1)),
            _ => None,
        };
        if !run.items.is_empty() && first.is_some() != run.first.is_some() {
            run.end_list();
        }
        if run.items.is_empty() {
            run.first = first;
        }
        let mut inner = Run::default();
        let mut cursor = node.walk();
        let children: Vec<Node> = node.children(&mut cursor).collect();
        let mut head = None;
        for child in children {
            match child.kind() {
                "term" => head = Some(self.words(child, source, depth + 1)),
                _ => self.piece(child, source, &mut inner, depth + 1),
            }
        }
        let mut blocks = inner.ended();
        if let Some(head) = head {
            let mut words = Words::default();
            words.styled("**", &head);
            blocks = headed(&words.text, blocks);
        }
        run.items.push(blocks);
    }

    /// `@name`: a place of the document, or a work.
    fn reference(&mut self, node: Node, source: &str, run: &mut Run, depth: usize) {
        let name = node.child(0).map_or("", |marker| {
            source[marker.byte_range()].trim_start_matches('@')
        });
        let supplement = node
            .child_by_field_name("supplement")
            .or_else(|| node.named_child(1))
            .map(|n| self.words(n, source, depth));
        self.refer(name, supplement.as_deref(), run);
    }

    fn refer(&mut self, name: &str, supplement: Option<&str>, run: &mut Run) {
        let leads = self.around.label(name);
        // (A work is named as a place of the text is.)
        if leads
            .as_ref()
            .is_none_or(|leads| leads.what == Some(kind::WORK))
            && let Some(work) = self.around.work(name)
        {
            return self.cite(name, work, supplement, run);
        }
        if leads.is_none() {
            let given = supplement.map(str::trim).filter(|given| !given.is_empty());
            if let Some(said) = plain::glossed(name, supplement) {
                return run.words.say(&said);
            }
            // (What the text calls it, where nothing is known of it.)
            if let Some(given) = given {
                return run.words.put(given);
            }
        }
        let language = self.commands.language();
        let made = |name: &str| {
            let title = self.commands.title(name).map(str::to_string);
            title.or_else(|| statement_word(name).filter(|_| language == "en"))
        };
        match supplement {
            Some(word) if word.trim().is_empty() => {}
            Some(word) => {
                run.words.put(word.trim());
                run.words.space();
            }
            None => {
                if let Some(word) = kind_word(name, leads.as_ref(), language, made) {
                    run.words.say(&word);
                    run.words.space();
                }
            }
        }
        match leads {
            Some(leads) => run.words.leads(&leads),
            None => run.words.say(&own_words(name)),
        }
    }

    fn cite(&mut self, key: &str, work: Leads, place: Option<&str>, run: &mut Run) {
        self.cited.keep(key);
        run.words.say("[");
        run.words.leads(&work);
        if let Some(place) = place.filter(|place| !place.trim().is_empty()) {
            run.words.put(", ");
            run.words.put(place.trim());
        }
        run.words.say("]");
    }

    /// A file it includes: its own page in the place of its name, or the
    /// way to it.
    fn taken(&mut self, module: &str) -> Vec<Block> {
        if self.files >= MOST_FILES || self.within >= DEEPEST_FILE {
            return Vec::new();
        }
        match self.around.file(module, self.from.as_deref()) {
            Some(Taken::Text { text, file }) => {
                self.within += 1;
                let from = self.from.replace(file.clone());
                let mut blocks = self.file(&text);
                self.from = from;
                self.within -= 1;
                are_of(&mut blocks, Some(&file));
                blocks
            }
            Some(Taken::Link(leads)) => {
                let mut words = Words::default();
                words.leads(&leads);
                Block::words(&words.text).into_iter().collect()
            }
            None => Vec::new(),
        }
    }

    /// What a template is given of the document's head:
    /// `#show: paper.with(title: […], authors: (…))`.
    fn title_page(&mut self, call: Node, source: &str, depth: usize) -> Vec<Block> {
        let (_, named) = arguments(call, source);
        let find = |of: &[&str]| {
            named
                .iter()
                .find(|(name, _)| of.contains(name))
                .map(|(_, value)| *value)
                .filter(|value| !matches!(value.kind(), "none" | "auto" | "bool"))
        };
        let Some(title) = find(&["title"]) else {
            return Vec::new();
        };
        let title = self.value_words(title, source, depth);
        let mut head: Vec<Block> = Block::heading(1, &title).into_iter().collect();
        if let Some(subtitle) = find(&["subtitle"]) {
            let words = self.value_words(subtitle, source, depth);
            head.extend(Block::words(&words));
        }
        if let Some(authors) = find(&["authors", "author"]) {
            let names = self.names(authors, source, depth);
            head.extend(Block::words(&names.join(", ")));
        }
        if let Some(date) = find(&["date"]) {
            let words = self.value_words(date, source, depth);
            head.extend(Block::words(&words));
        }
        let mut out = centred(head);
        if let Some(text) = find(&["abstract"]) {
            let blocks = self.value_blocks(text, source, depth);
            if !blocks.is_empty() {
                out.extend(Block::heading(3, self.own(Own::Abstract)));
                out.extend(blocks);
            }
        }
        out
    }

    /// The names of a document's authors, however a template takes them:
    /// in a list, each alone or with where they work.
    fn names(&mut self, node: Node, source: &str, depth: usize) -> Vec<String> {
        if depth > DEEPEST {
            return Vec::new();
        }
        let mut cursor = node.walk();
        match node.kind() {
            "array" | "parenthesized" => {
                let inner: Vec<Node> = node.named_children(&mut cursor).collect();
                inner
                    .into_iter()
                    .flat_map(|child| self.names(child, source, depth + 1))
                    .collect()
            }
            "dict" => {
                let pairs: Vec<(String, Node)> = node
                    .named_children(&mut cursor)
                    .filter(|n| n.kind() == "named")
                    .filter_map(|n| {
                        let name = n.child_by_field_name("name")?;
                        let name = source.get(name.byte_range())?.trim_matches('"');
                        Some((name.to_lowercase(), n.child_by_field_name("value")?))
                    })
                    .collect();
                let of = |key: &str| pairs.iter().find(|(name, _)| name == key).map(|(_, v)| *v);
                let whole = of("name").or(of("author"));
                let parts = match whole {
                    Some(name) => vec![name],
                    None => [of("given"), of("first"), of("family"), of("last")]
                        .into_iter()
                        .flatten()
                        .collect(),
                };
                let parts: Vec<String> = parts
                    .into_iter()
                    .map(|part| self.value_words(part, source, depth))
                    .collect();
                vec![parts.join(" ")]
            }
            _ => vec![self.value_words(node, source, depth)],
        }
        .into_iter()
        .filter(|name| !name.trim().is_empty())
        .collect()
    }

    /// What an expression of code puts in the text.
    fn value(&mut self, node: Node, source: &str, run: &mut Run, depth: usize) {
        let text = source.get(node.byte_range()).unwrap_or("");
        if depth > DEEPEST || self.full() {
            return;
        }
        match node.kind() {
            "content_block" | "code_block" => self.pieces(node, source, run, depth),
            "string" => {
                self.long += text.len();
                run.words.say(&unquoted(text));
            }
            "int" | "float" | "numeric" => run.words.say(text),
            "identifier" => {
                if let Some(value) = self.commands.value(text)
                    && self.left > 0
                {
                    self.left -= 1;
                    let value = value.to_string();
                    self.made(&value, run, depth);
                }
            }
            "field_access" => {
                if let Some(name) = text.strip_prefix("sym.") {
                    let sign = super::plain::name_of(name);
                    if sign != name {
                        run.words.say(&sign);
                    }
                } else if let Some(name) = text.strip_prefix("emoji.")
                    && let Some((_, sign)) = EMOJI.iter().find(|(known, _)| *known == name)
                {
                    run.words.put(sign);
                }
            }
            "call" => self.call(node, source, run, depth),
            "conditional" => {
                if let Some(then) = node.child_by_field_name("consequence") {
                    self.value(then, source, run, depth + 1);
                }
            }
            "contextual" => {
                if let Some(body) = node.child_by_field_name("body") {
                    self.value(body, source, run, depth + 1);
                }
            }
            "parenthesized" => {
                if let Some(inner) = node.child_by_field_name("expression") {
                    self.value(inner, source, run, depth + 1);
                }
            }
            // Pieces of text put together, or a sum, which is not worked out.
            "binary" => {
                let mut cursor = node.walk();
                let parts: Vec<Node> = node.children(&mut cursor).collect();
                let of_numbers = |n: &Node| matches!(n.kind(), "int" | "float" | "numeric");
                match parts.as_slice() {
                    [left, sign, right] if sign.kind() == "+" => {
                        if of_numbers(left) || of_numbers(right) {
                            return run.words.code(text);
                        }
                        self.value(*left, source, run, depth + 1);
                        self.value(*right, source, run, depth + 1);
                    }
                    _ if parts.iter().any(of_numbers) => run.words.code(text),
                    _ => {}
                }
            }
            "equation" | "raw_span" | "raw_block" | "module_include" | "show_rule" | "set_rule"
            | "text" | "heading" => self.piece(node, source, run, depth + 1),
            _ => {}
        }
    }

    /// Markup of the project's own, in the place of its use.
    fn made(&mut self, markup: &str, run: &mut Run, depth: usize) {
        let Some(tree) = parse(markup, Lang::Typst) else {
            return;
        };
        self.pieces(tree.root_node(), markup, run, depth + 1);
    }

    fn call(&mut self, node: Node, source: &str, run: &mut Run, depth: usize) {
        let Some(function) = node.child_by_field_name("function") else {
            return;
        };
        let path = source.get(function.byte_range()).unwrap_or("");
        let path = path.trim_start_matches("std.");
        let name = path.rsplit('.').next().unwrap_or(path);
        let (unnamed, named) = arguments(node, source);
        let option = |of: &str| {
            named
                .iter()
                .find(|(name, _)| *name == of)
                .map(|(_, value)| *value)
        };
        let text = |node: Node| source.get(node.byte_range()).unwrap_or("");
        let body = unnamed
            .iter()
            .rev()
            .find(|n| n.kind() == "content_block")
            .copied();
        let last = unnamed.last().copied();
        match path {
            "emph" | "strong" | "strike" => {
                let mark = match path {
                    "emph" => "*",
                    "strong" => "**",
                    _ => "~~",
                };
                if let Some(last) = last {
                    self.marked(mark, last, source, run, depth);
                }
                return;
            }
            "text" | "underline" | "overline" | "highlight" | "smallcaps" | "box" | "upper"
            | "lower" | "str" | "hide" => {
                let bold = option("weight").is_some_and(|w| text(w).contains("bold"));
                match last {
                    _ if path == "hide" => {}
                    Some(last) if bold && path == "text" => {
                        self.marked("**", last, source, run, depth);
                    }
                    Some(last) => self.value(last, source, run, depth + 1),
                    None => {}
                }
                return;
            }
            "sub" | "super" => {
                if let Some(last) = last {
                    let moved = match path {
                        "sub" => crate::latex::lowered,
                        _ => crate::latex::raised,
                    };
                    let words = super::plain::of(last, source);
                    match words.chars().map(moved).collect::<Option<String>>() {
                        Some(small) => run.words.put(&small),
                        None => self.value(last, source, run, depth + 1),
                    }
                }
                return;
            }
            "h" => return run.words.space(),
            "linebreak" => return run.words.line_break(),
            "parbreak" | "v" | "colbreak" | "pagebreak" => return run.end_words(),
            "outline" | "counter" | "state" | "metadata" | "label" | "plugin" | "read" | "json"
            | "yaml" | "csv" | "toml" | "xml" | "query" | "locate" | "style" | "measure"
            | "numbering" | "datetime" | "datetime.today" | "panic" | "assert" | "here"
            | "line" | "circle" | "polygon" | "path" | "curve" => return,
            "lorem" => {
                let many: usize = last.and_then(|n| text(n).parse().ok()).unwrap_or(19);
                let words: Vec<&str> = LOREM.split(' ').take(many).collect();
                run.words.say(words.join(" ").trim_end_matches([',', '.']));
                run.words.say(if many > words.len() { " …" } else { "." });
                return;
            }
            "link" => {
                let (Some(to), words) = (unnamed.first().copied(), body) else {
                    return;
                };
                let words = words.map(|words| self.words(words, source, depth + 1));
                let url = match to.kind() {
                    "string" => unquoted(text(to)),
                    "label" => {
                        let label = text(to).trim_matches(['<', '>']);
                        match self.around.label(label) {
                            Some(leads) => {
                                let words = words.unwrap_or_else(|| said(&leads.words));
                                return run.words.link(&words, &leads.url);
                            }
                            None => String::new(),
                        }
                    }
                    _ => String::new(),
                };
                let words = words.unwrap_or_else(|| said(&url));
                match url.is_empty() {
                    true => run.words.put(&words),
                    false => run.words.link(&words, &url),
                }
                return;
            }
            "ref" | "cite" => {
                if let Some(to) = unnamed.first().filter(|n| n.kind() == "label") {
                    let name = text(*to).trim_matches(['<', '>']);
                    let supplement =
                        option("supplement").map(|n| self.value_words(n, source, depth));
                    match self.around.work(name).filter(|_| path == "cite") {
                        Some(work) => self.cite(name, work, supplement.as_deref(), run),
                        None => self.refer(name, supplement.as_deref(), run),
                    }
                }
                return;
            }
            _ if let Some(word) = plain::of_a_glossary(node, name, source) => {
                return run.words.say(&word);
            }
            "footnote" => {
                if let Some(last) = last.filter(|_| self.much == Much::All) {
                    let note = self.value_words(last, source, depth);
                    let mark = self.notes.keep(&note);
                    run.words.put(&mark);
                }
                return;
            }
            "quote" => {
                let own = option("block").is_some_and(|b| text(b) == "true");
                let Some(last) = last else { return };
                if !own {
                    run.words.put("“");
                    self.value(last, source, run, depth + 1);
                    return run.words.put("”");
                }
                let mut blocks = self.value_blocks(last, source, depth);
                if let Some(by) = option("attribution") {
                    let by = self.value_words(by, source, depth);
                    blocks.extend(Block::words(&format!("— {by}")));
                }
                return run.blocks(quoted(&blocks).into_iter().collect());
            }
            "raw" => {
                let code = last.map_or(String::new(), |n| unquoted(text(n)));
                let language = option("lang").map_or(String::new(), |n| unquoted(text(n)));
                let own = option("block").is_some_and(|b| text(b) == "true");
                match own || code.contains('\n') {
                    true => run.blocks(listing(&code, &language).into_iter().collect()),
                    false => run.words.code(&code),
                }
                return;
            }
            "heading" | "title" | "part" | "chapter"
                if matches!(path, "heading" | "title") || super::heads(node, path) =>
            {
                let level: usize = ["level", "depth"]
                    .iter()
                    .find_map(|of| option(of))
                    .and_then(|n| text(n).parse().ok())
                    .unwrap_or(1);
                let level = match path {
                    "title" | "part" => 1,
                    _ => level + 1,
                };
                let words = match last {
                    Some(last) => self.value_words(last, source, depth),
                    None => self.title.clone().unwrap_or_default(),
                };
                return run.blocks(Block::heading(level, &words).into_iter().collect());
            }
            "image" => {
                let file = unnamed
                    .first()
                    .filter(|n| n.kind() == "string")
                    .map(|n| unquoted(text(*n)));
                let from = self.from.as_deref();
                if let Some(url) = file.and_then(|file| self.around.picture(&file, from)) {
                    run.words.put(&format!("![](<{url}>)"));
                }
                return;
            }
            "align" | "center" => {
                let centre = path == "center"
                    || unnamed.first().is_some_and(|n| text(*n).contains("center"));
                let blocks = last.map_or(Vec::new(), |n| self.value_blocks(n, source, depth));
                return run.blocks(if centre { centred(blocks) } else { blocks });
            }
            "figure" => {
                let of = figure_kind(name, option("kind"), unnamed.first().copied(), source);
                let blocks = self.figure(&unnamed, option("caption"), of, source, depth);
                return run.blocks(blocks);
            }
            "table" | "tablex" | "tblr" => {
                let table = self.table(&unnamed, &named, source, depth);
                return run.blocks(table.into_iter().collect());
            }
            "list" | "enum" | "terms" => {
                let mut items = Vec::new();
                for item in &unnamed {
                    items.push(self.value_blocks(*item, source, depth));
                }
                let first = (path == "enum").then_some(1);
                return run.blocks(list(items, first).into_iter().collect());
            }
            "bibliography" => {
                let works = self.cited.listed(self.around, self.commands.language());
                return run.blocks(works);
            }
            "block" | "rect" | "pad" | "stack" | "columns" | "grid" | "place" | "page" | "par"
            | "move" | "rotate" | "scale" | "layout" | "repeat" | "grid.cell" => {
                let mut blocks = Vec::new();
                for part in &unnamed {
                    if !matches!(part.kind(), "string" | "numeric" | "int" | "float") {
                        blocks.extend(self.value_blocks(*part, source, depth));
                    }
                }
                return run.blocks(blocks);
            }
            _ => {}
        }
        if let Some(set_by) = drawn(path, name) {
            let mut words = Words::default();
            words.styled("*", set_by);
            return run.blocks(centred(Block::words(&words.text).into_iter().collect()));
        }
        if name == "slide" || name.ends_with("-slide") {
            let blocks = self.slide(&unnamed, option("title"), source, depth);
            return run.blocks(blocks);
        }
        let last_word = name.rsplit(['-', '_']).next().unwrap_or(name);
        let states = self.commands.title(name).is_some()
            || statement_kind(&name.replace(['-', '_'], " "))
                .or_else(|| statement_kind(last_word))
                .is_some_and(|kind| !matches!(kind, kind::FIGURE | kind::TABLE));
        if states && let Some(body) = body {
            let blocks = self.statement(name, body, &unnamed, &named, source, depth);
            return run.blocks(blocks);
        }
        // A table by another name, whose rules are its own.
        if option("columns").is_some() && unnamed.len() > 1 && !self.commands.makes(name) {
            let mut blocks: Vec<Block> = self
                .table(&unnamed, &named, source, depth)
                .into_iter()
                .collect();
            if let Some(caption) = option("caption") {
                let caption = self.value_words(caption, source, depth);
                let mut words = Words::default();
                words.styled("**", &format!("{}.", self.own(Own::Table)));
                words.space();
                words.put(&caption);
                blocks.extend(Block::words(&words.text));
            }
            return run.blocks(centred(blocks));
        }
        if self.left > 0 {
            let (given, by_name) = given(node, source);
            if let Some(markup) = self.commands.called(name, &given, &by_name) {
                self.left -= 1;
                let mut made = Run::default();
                self.made(&markup, &mut made, depth);
                let blocks = made.ended();
                if !blocks.is_empty() {
                    return match blocks.as_slice() {
                        [one] if one.words => run.words.put(&one.text),
                        _ => run.blocks(blocks),
                    };
                }
            }
        }
        // What has a caption is a figure.
        if option("caption").is_some() {
            let of = figure_kind(name, option("kind"), unnamed.first().copied(), source);
            let blocks = self.figure(&unnamed, option("caption"), of, source, depth);
            return run.blocks(blocks);
        }
        // Nothing is known of it: what it is given in brackets is text, each
        // of several by itself.
        let parts: Vec<Node> = unnamed
            .into_iter()
            .filter(|n| matches!(n.kind(), "content_block" | "raw_block" | "equation"))
            .collect();
        for part in &parts {
            if parts.len() > 1 {
                run.end_words();
            }
            self.value(*part, source, run, depth + 1);
        }
        if parts.len() > 1 {
            run.end_words();
        }
    }

    /// A theorem, a proof, a note: a call whose last argument is its text.
    fn statement(
        &mut self,
        name: &str,
        body: Node,
        unnamed: &[Node],
        named: &[(&str, Node)],
        source: &str,
        depth: usize,
    ) -> Vec<Block> {
        let last_word = name.rsplit(['-', '_']).next().unwrap_or(name);
        let proof = statement_kind(last_word) == Some(kind::PROOF);
        let word = match (self.commands.title(name), proof) {
            (Some(title), _) => title.to_string(),
            (None, true) => self.own(Own::Proof).to_string(),
            (None, false) => statement_word(last_word).unwrap_or_else(|| name.to_string()),
        };
        let title = ["title", "name", "info", "note", "caption"]
            .iter()
            .find_map(|of| named.iter().find(|(name, _)| name == of).map(|(_, v)| *v))
            .or_else(|| {
                unnamed
                    .iter()
                    .find(|n| {
                        n.kind() == "string" || (n.kind() == "content_block" && n.id() != body.id())
                    })
                    .copied()
            })
            .map(|n| self.value_words(n, source, depth))
            .filter(|title| !title.trim().is_empty());
        let mut head = Words::default();
        match title.as_deref().map(str::trim) {
            Some(title) if proof => head.styled("*", &format!("{}.", title.trim_end_matches('.'))),
            Some(title) => head.styled("**", &format!("{} ({title}).", said(&word))),
            None => head.styled(if proof { "*" } else { "**" }, &format!("{}.", said(&word))),
        }
        let mut out = headed(&head.text, self.held(body, source, depth + 1));
        if proof && !self.full() {
            match out.last_mut() {
                Some(last) if last.text.ends_with(QED) => {}
                Some(last) if last.words => last.text.push_str(&format!(" {QED}")),
                _ => out.extend(Block::words(QED)),
            }
        }
        out
    }

    fn slide(
        &mut self,
        unnamed: &[Node],
        title: Option<Node>,
        source: &str,
        depth: usize,
    ) -> Vec<Block> {
        let mut out = Vec::new();
        if let Some(title) = title {
            let words = self.value_words(title, source, depth);
            out.extend(Block::heading(3, &words));
        }
        for part in unnamed {
            out.extend(self.value_blocks(*part, source, depth));
        }
        out
    }

    /// A figure, `of` a kind: what it holds, and its caption.
    fn figure(
        &mut self,
        unnamed: &[Node],
        caption: Option<Node>,
        of: &str,
        source: &str,
        depth: usize,
    ) -> Vec<Block> {
        let mut out = Vec::new();
        if let Some(held) = unnamed.first() {
            out.extend(self.value_blocks(*held, source, depth));
        }
        let word = match of {
            kind::TABLE => Own::Table,
            kind::LISTING => Own::Listing,
            kind::ALGORITHM => Own::Algorithm,
            _ => Own::Figure,
        };
        let caption = caption
            .filter(|caption| caption.kind() != "none")
            .map(|caption| self.value_words(caption, source, depth))
            .filter(|caption| !caption.trim().is_empty());
        if let Some(caption) = caption {
            let mut words = Words::default();
            words.styled("**", &format!("{}.", self.own(word)));
            words.space();
            words.put(&caption);
            self.long += caption.chars().count();
            out.extend(Block::words(&words.text));
        }
        match word {
            Own::Listing | Own::Algorithm => out,
            _ => centred(out),
        }
    }

    fn table(
        &mut self,
        unnamed: &[Node],
        named: &[(&str, Node)],
        source: &str,
        depth: usize,
    ) -> Option<Block> {
        let text = |node: Node| source.get(node.byte_range()).unwrap_or("");
        let find = |of: &str| named.iter().find(|(name, _)| *name == of).map(|(_, v)| *v);
        let listed = |node: Node| -> Vec<String> {
            let mut cursor = node.walk();
            let inner: Vec<Node> = node.named_children(&mut cursor).collect();
            inner.into_iter().map(|n| text(n).to_string()).collect()
        };
        let wide = match find("columns") {
            Some(columns) => match columns.kind() {
                "int" => text(columns).parse().unwrap_or(1),
                "array" => listed(columns).len().max(1),
                // `(auto,) * 3`
                _ => text(columns)
                    .rsplit('*')
                    .next()
                    .and_then(|n| n.trim().parse().ok())
                    .unwrap_or(1),
            },
            None => 1,
        };
        let side = |set: &str| match set {
            _ if set.contains("right") => Side::Right,
            _ if set.contains("center") => Side::Centre,
            _ => Side::Left,
        };
        let sides: Vec<Side> = match find("align") {
            Some(align) if align.kind() == "array" => {
                let set = listed(align);
                let mut each = set.iter().map(|set| side(set)).cycle();
                (0..wide)
                    .map(|_| each.next().unwrap_or(Side::Left))
                    .collect()
            }
            Some(align) if align.kind() != "closure" => vec![side(text(align)); wide],
            _ => vec![Side::Left; wide],
        };
        let mut cells: Vec<String> = Vec::new();
        let mut left: Vec<Node> = unnamed.iter().rev().copied().collect();
        while let Some(cell) = left.pop() {
            let function = cell
                .child_by_field_name("function")
                .filter(|_| cell.kind() == "call")
                .map_or("", text);
            match function.rsplit('.').next().unwrap_or("") {
                "header" | "footer" => {
                    let (inner, _) = arguments(cell, source);
                    left.extend(inner.into_iter().rev());
                }
                "hline" | "vline" | "hlinex" | "vlinex" => {}
                "cell" | "cellx" => {
                    let (inner, set) = arguments(cell, source);
                    let words = inner
                        .last()
                        .map_or(String::new(), |n| self.value_words(*n, source, depth));
                    let spans = set
                        .iter()
                        .find(|(name, _)| *name == "colspan")
                        .and_then(|(_, n)| text(*n).parse().ok())
                        .unwrap_or(1);
                    cells.push(words);
                    cells.extend((1..usize::min(spans, 60)).map(|_| String::new()));
                }
                _ => {
                    let words = self.value_words(cell, source, depth);
                    self.long += words.chars().count();
                    cells.push(words);
                }
            }
        }
        let rows: Vec<Vec<String>> = cells.chunks(wide).map(<[String]>::to_vec).collect();
        table(&rows, &sides)
    }
}

/// What draws, by the package a call is of: a picture only running it
/// shows.
fn drawn(path: &str, name: &str) -> Option<&'static str> {
    Some(match name {
        "canvas" => "CeTZ",
        "diagram" if path.contains("lq") || path.contains("lilaq") => "Lilaq",
        "diagram" | "commutative-diagram" => "Fletcher",
        "render" if path.contains("diagraph") => "Graphviz",
        "raw-render" => "Graphviz",
        _ => return None,
    })
}

const EMOJI: &[(&str, &str)] = &[
    ("heart", "❤️"),
    ("star", "⭐"),
    ("fire", "🔥"),
    ("rocket", "🚀"),
    ("face.smile", "😄"),
    ("face.happy", "😁"),
    ("face.shock", "😱"),
    ("face.think", "🤔"),
    ("face.wink", "😉"),
    ("face", "😀"),
    ("hand.thumbs.up", "👍"),
    ("thumb.up", "👍"),
    ("checkmark", "✔️"),
    ("checkmark.box", "✅"),
    ("crossmark", "❌"),
    ("warning", "⚠️"),
    ("lightbulb", "💡"),
    ("school", "🏫"),
    ("city", "🏙"),
    ("book", "📖"),
    ("books", "📚"),
    ("mail", "✉️"),
    ("phone", "📱"),
    ("house", "🏠"),
    ("computer", "💻"),
    ("laptop", "💻"),
    ("pin", "📌"),
    ("pencil", "✏️"),
    ("sparkles", "✨"),
    ("party", "🎉"),
    ("gear", "⚙️"),
    ("chain", "🔗"),
    ("sun", "☀️"),
];

const LOREM: &str = "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod \
tempor incididunt ut labore et dolore magna aliqua.";

#[cfg(test)]
mod tests;
