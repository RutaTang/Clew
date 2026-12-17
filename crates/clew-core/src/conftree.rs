//! YAML and TOML read as the tree JSON is ([`crate::jsontree`]): the values
//! a program reading the file would find, each at the line it is written
//! on, and the comments beside them where they stand.
//!
//! What a reader sees in the file is told from what a program makes of it
//! here: a text over lines (`run: |`) is the text, a TOML table written in
//! three places is one, and a file of several YAML documents is a list of
//! them. A file that is neither — half written, a template — is none, and
//! is shown as its text.

use std::ops::Range;
use std::path::Path;

use toml::Spanned;
use toml::de::{DeTable, DeValue};
use tree_sitter::Node;

use crate::highlight::{self, Lang};
use crate::jsontree::Kind;

/// How deep values are read into one another.
const DEEPEST: usize = 400;
/// The most values read of a file.
const MAX_NODES: usize = 2_000_000;

fn named(path: &Path, extensions: &[&str], names: &[&str]) -> bool {
    let is = |text: Option<&std::ffi::OsStr>, of: &[&str]| {
        text.and_then(|t| t.to_str())
            .is_some_and(|t| of.iter().any(|k| t.eq_ignore_ascii_case(k)))
    };
    is(path.extension(), extensions) || is(path.file_name(), names)
}

/// Whether `path` names a file of YAML.
pub fn is_yaml(path: &Path) -> bool {
    named(
        path,
        &["yaml", "yml"],
        &[".clang-format", ".clang-tidy", ".clangd"],
    )
}

/// Whether `path` names a file of TOML.
pub fn is_toml(path: &Path) -> bool {
    named(
        path,
        &["toml"],
        &[
            "Cargo.lock",
            "poetry.lock",
            "uv.lock",
            "pdm.lock",
            "Pipfile",
        ],
    )
}

/// What a tree is of, where that is not JSON: what a copy of a part of it is
/// written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Syntax {
    Yaml,
    Toml,
    /// The files of an archive, in their folders.
    Files,
}

/// A value read, by its place in [`Draft::values`].
#[derive(Debug, Clone)]
pub(crate) struct Value {
    pub kind: Kind,
    pub key: Option<String>,
    /// What it says: a text as it reads, anything else as it is written.
    pub text: String,
    /// Where it — or its name — begins in the file.
    pub at: u32,
    pub inside: Vec<usize>,
}

/// A file read, its values in no order but that of what holds them: the
/// first holds the rest.
#[derive(Debug, Default)]
pub(crate) struct Draft {
    pub values: Vec<Value>,
}

impl Draft {
    fn add(&mut self, kind: Kind, key: Option<String>, text: String, at: usize) -> usize {
        self.values.push(Value {
            kind,
            key,
            text,
            at: at as u32,
            inside: Vec::new(),
        });
        self.values.len() - 1
    }

    /// Put each of `comments` — where it is, and its text — where a reader
    /// has it: after what it is on a line with, or first in it, where that
    /// holds more; and else before what it stands over.
    fn comment(&mut self, source: &str, comments: Vec<(usize, String)>) {
        if comments.is_empty() {
            return;
        }
        let mut order: Vec<usize> = (1..self.values.len()).collect();
        order.sort_by_key(|&value| (self.values[value].at, value));
        let mut parent = vec![0; self.values.len()];
        for (holder, value) in self.values.iter().enumerate() {
            for &child in &value.inside {
                parent[child] = holder;
            }
        }
        // The last put after a value, or over it: the next goes after it.
        let mut last: Option<(usize, usize)> = None;
        for (at, text) in comments {
            let comment = self.add(Kind::Comment, None, text, at);
            let before = order.partition_point(|&value| self.values[value].at < at as u32);
            let line = source[..at].rfind('\n').map_or(0, |end| end + 1);
            let beside = before
                .checked_sub(1)
                .map(|n| order[n])
                .filter(|&value| self.values[value].at as usize >= line);
            let (holder, place) = match beside {
                Some(value) if self.values[value].kind.holds() => {
                    let first = self.values[value].inside.first();
                    // Its own, on the same line too (`[1, 2] # why`), and
                    // the comment is of it all.
                    match first.is_some_and(|&child| self.values[child].at as usize > at) {
                        true => (value, 0),
                        false => (parent[value], self.place(parent[value], value) + 1),
                    }
                }
                Some(value) => {
                    // The outermost it is on a line with: `a: {b: 1} # why`.
                    let mut value = value;
                    while parent[value] != 0 && self.values[parent[value]].at as usize >= line {
                        value = parent[value];
                    }
                    (parent[value], self.place(parent[value], value) + 1)
                }
                None => match order.get(before) {
                    Some(&value) => (parent[value], self.place(parent[value], value)),
                    None => (0, self.values[0].inside.len()),
                },
            };
            // Under another just put there.
            let place = match last {
                Some((held, put)) if held == holder && beside.is_some() && put >= place => put + 1,
                _ => place,
            };
            self.values[holder].inside.insert(place, comment);
            last = Some((holder, place));
        }
    }

    fn place(&self, holder: usize, value: usize) -> usize {
        self.values[holder]
            .inside
            .iter()
            .position(|&child| child == value)
            .unwrap_or(0)
    }
}

// -- YAML ----------------------------------------------------------------------

/// The most lines read at once: the grammar counts them in sixteen bits,
/// and loses its way past 32,767 — fewer than a large lock file has.
const LINES: usize = 30_000;

/// `text` as YAML.
pub(crate) fn yaml(text: &str) -> Option<Draft> {
    if is_template(text) {
        return None;
    }
    let mut comments = Vec::new();
    let mut draft = match text.lines().nth(LINES).is_some() {
        true => {
            let mut long = LongYaml {
                text,
                lines: LINES,
                draft: Draft::default(),
                comments: Vec::new(),
            };
            long.block(0..text.len(), None, 0)?;
            comments = long.comments;
            long.draft
        }
        false => yaml_at_once(text, &mut comments)?,
    };
    draft.comment(text, comments);
    Some(draft)
}

fn yaml_at_once(text: &str, comments: &mut Vec<(usize, String)>) -> Option<Draft> {
    let tree = highlight::parse(text, Lang::Yaml)?;
    let root = tree.root_node();
    if root.has_error() {
        return None;
    }
    let mut draft = Draft::default();
    let mut cursor = root.walk();
    let documents: Vec<Node> = root
        .named_children(&mut cursor)
        .filter(|node| node.kind() == "document")
        .filter(|node| content(*node).is_some())
        .collect();
    let reader = Yaml { text, base: 0 };
    match documents.as_slice() {
        [] => return None,
        [one] => {
            reader.read(&mut draft, content(*one)?, None, one.start_byte(), 0)?;
        }
        many => {
            let all = draft.add(Kind::List, None, String::new(), 0);
            for document in many {
                let node = content(*document)?;
                let value = reader.read(&mut draft, node, None, node.start_byte(), 1)?;
                draft.values[all].inside.push(value);
            }
        }
    }
    gather_comments(root, text, 0, comments);
    Some(draft)
}

/// YAML of more lines than are read at once: its outermost names or items,
/// so many lines of them at a time — and one that is longer than that, what
/// is in it the same way.
struct LongYaml<'t> {
    text: &'t str,
    lines: usize,
    draft: Draft,
    comments: Vec<(usize, String)>,
}

impl LongYaml<'_> {
    /// Read the names or the items of the block in `range`, whole lines,
    /// into `holder` — or into the file's own value. `None` for what is not
    /// laid out a name or an item a line.
    fn block(&mut self, range: Range<usize>, holder: Option<usize>, depth: usize) -> Option<()> {
        if depth > DEEPEST {
            return None;
        }
        let text = self.text;
        let is_item = |said: &str| said == "-" || said.starts_with("- ");
        // Where each name or item begins, and on which line.
        let mut starts: Vec<(usize, usize)> = Vec::new();
        let mut of: Option<(usize, bool)> = None;
        let mut at = range.start;
        let mut count = 0;
        for (number, line) in text[range.clone()].split_inclusive('\n').enumerate() {
            let start = at;
            at += line.len();
            count = number + 1;
            let said = line.trim_start_matches(' ');
            let set_in = line.len() - said.len();
            let said = said.trim_end();
            if said.is_empty() {
                continue;
            }
            if said.starts_with('#') {
                // Over the first of them: the rest are met with what they
                // are beside.
                if starts.is_empty() {
                    self.comments.push((start + set_in, said.to_string()));
                }
                continue;
            }
            if holder.is_none() && set_in == 0 && (said.starts_with("---") || said == "...") {
                match starts.is_empty() && said == "---" {
                    true => continue,
                    // Several files in one.
                    false => return None,
                }
            }
            let (indent, items) = *of.get_or_insert((set_in, is_item(said)));
            if set_in < indent {
                return None;
            }
            // In deeper, it is of the one before; and so is a name's list
            // set in no further than the name, and what closes a `[`.
            if set_in > indent || said.starts_with([']', '}']) || (!items && is_item(said)) {
                if starts.is_empty() {
                    return None;
                }
                continue;
            }
            if items && !is_item(said) {
                return None;
            }
            starts.push((start, number));
        }
        let (_, items) = of?;
        let kind = if items { Kind::List } else { Kind::Record };
        let holder = match holder {
            Some(holder) => {
                self.draft.values[holder].kind = kind;
                holder
            }
            None => self.draft.add(kind, None, String::new(), starts[0].0),
        };
        starts.push((range.end, count));
        let mut from = 0;
        while from + 1 < starts.len() {
            let mut to = from + 1;
            while to + 1 < starts.len() && starts[to + 1].1 - starts[from].1 <= self.lines {
                to += 1;
            }
            let part = starts[from].0..starts[to].0;
            match starts[to].1 - starts[from].1 > self.lines {
                true => self.one_long(part, holder, depth)?,
                false => self.part(part, holder, depth)?,
            }
            from = to;
        }
        Some(())
    }

    /// Read the whole names or items in `range` into `holder`.
    fn part(&mut self, range: Range<usize>, holder: usize, depth: usize) -> Option<()> {
        let base = range.start;
        let part = &self.text[range];
        let tree = highlight::parse(part, Lang::Yaml)?;
        let root = tree.root_node();
        if root.has_error() {
            return None;
        }
        let mut cursor = root.walk();
        let mut documents = root.named_children(&mut cursor);
        let document = documents.find(|node| node.kind() == "document")?;
        let block = content(content(document)?)?;
        let reader = Yaml { text: part, base };
        reader.items(&mut self.draft, block, holder, depth)?;
        gather_comments(root, part, base, &mut self.comments);
        Some(())
    }

    /// Read the one name in `range`, longer than is read at once: the line
    /// it is on, and then the block under it.
    fn one_long(&mut self, range: Range<usize>, holder: usize, depth: usize) -> Option<()> {
        let part = &self.text[range.clone()];
        let line = part.find('\n')? + 1;
        self.part(range.start..range.start + line, holder, depth)?;
        let &named = self.draft.values[holder].inside.last()?;
        let value = &self.draft.values[named];
        let is_bare = value.kind == Kind::Null && value.text.is_empty() && value.key.is_some();
        is_bare.then_some(())?;
        self.block(range.start + line..range.end, Some(named), depth + 1)
    }
}

/// Whether it is written to be filled in first, as a Helm chart's files are:
/// `{{` where a value or a line begins, which YAML reads as a record in a
/// record.
fn is_template(text: &str) -> bool {
    text.lines().any(|line| {
        let line = line.trim_start().trim_start_matches("- ");
        line.starts_with("{{") || line.contains(": {{")
    })
}

/// Every comment of a file, in order.
fn gather_comments(root: Node, text: &str, base: usize, out: &mut Vec<(usize, String)>) {
    let mut cursor = root.walk();
    loop {
        let node = cursor.node();
        if node.kind() == "comment" {
            let said = text[node.byte_range()].trim_end().to_string();
            out.push((base + node.start_byte(), said));
        }
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return;
            }
        }
    }
}

/// What a node that only wraps another holds: a document's value, what
/// stands behind a tag or an anchor.
fn content(node: Node) -> Option<Node> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).find(|child| {
        !matches!(
            child.kind(),
            "comment"
                | "anchor"
                | "tag"
                | "yaml_directive"
                | "tag_directive"
                | "reserved_directive"
        )
    })
}

struct Yaml<'t> {
    text: &'t str,
    /// Where it begins in the file.
    base: usize,
}

impl Yaml<'_> {
    fn of(&self, node: Node) -> &str {
        &self.text[node.byte_range()]
    }

    fn at(&self, node: Node) -> usize {
        self.base + node.start_byte()
    }

    /// Read `node`, named `key`, the name or itself beginning `at`.
    fn read(
        &self,
        draft: &mut Draft,
        node: Node,
        key: Option<String>,
        at: usize,
        depth: usize,
    ) -> Option<usize> {
        if depth > DEEPEST || draft.values.len() > MAX_NODES {
            return None;
        }
        let mut cursor = node.walk();
        match node.kind() {
            "block_node" | "flow_node" | "document" => {
                // A tag of the file's own says what is done with the value:
                // `!Ref Bucket`.
                let tag = node
                    .named_children(&mut cursor)
                    .find(|child| child.kind() == "tag")
                    .map(|tag| self.of(tag))
                    .filter(|tag| !tag.starts_with("!!"));
                let Some(inner) = content(node) else {
                    let text = tag.unwrap_or_default().to_string();
                    let kind = if text.is_empty() {
                        Kind::Null
                    } else {
                        Kind::Text
                    };
                    return Some(draft.add(kind, key, text, at));
                };
                let value = self.read(draft, inner, key, at, depth + 1)?;
                if let Some(tag) = tag.filter(|_| !draft.values[value].kind.holds()) {
                    let said = &mut draft.values[value];
                    said.text = format!("{tag} {}", said.text);
                    said.kind = Kind::Text;
                }
                Some(value)
            }
            "block_mapping" | "flow_mapping" => {
                let record = draft.add(Kind::Record, key, String::new(), at);
                self.items(draft, node, record, depth)?;
                Some(record)
            }
            "block_sequence" | "flow_sequence" => {
                let list = draft.add(Kind::List, key, String::new(), at);
                self.items(draft, node, list, depth)?;
                Some(list)
            }
            "plain_scalar" => {
                let kind = match node.named_child(0).map(|child| child.kind()) {
                    Some("boolean_scalar") => Kind::Bool,
                    Some("integer_scalar" | "float_scalar") => Kind::Number,
                    Some("null_scalar") => Kind::Null,
                    _ => Kind::Text,
                };
                Some(draft.add(kind, key, folded(self.of(node)), at))
            }
            "single_quote_scalar" => {
                let inner = self.of(node).trim_matches('\'').replace("''", "'");
                Some(draft.add(Kind::Text, key, folded(&inner), at))
            }
            "double_quote_scalar" => {
                let raw = self.of(node);
                let inner = raw.get(1..raw.len().saturating_sub(1)).unwrap_or_default();
                Some(draft.add(Kind::Text, key, escaped(inner), at))
            }
            "block_scalar" => {
                let text = block_text(self.of(node));
                Some(draft.add(Kind::Text, key, text, at))
            }
            // `*defaults`: what another place says.
            "alias" => Some(draft.add(Kind::Text, key, self.of(node).to_string(), at)),
            _ => None,
        }
    }

    /// Read what is in `node`, a mapping or a sequence, into `holder`.
    fn items(&self, draft: &mut Draft, node: Node, holder: usize, depth: usize) -> Option<()> {
        let names = match node.kind() {
            "block_mapping" | "flow_mapping" => true,
            "block_sequence" | "flow_sequence" => false,
            _ => return None,
        };
        let mut cursor = node.walk();
        for item in node.named_children(&mut cursor) {
            let value = match item.kind() {
                "comment" => continue,
                _ if names => self.read_pair(draft, item, depth)?,
                // `[a: 1]`: a record of its own.
                "flow_pair" => {
                    let record = draft.add(Kind::Record, None, String::new(), self.at(item));
                    let value = self.read_pair(draft, item, depth)?;
                    draft.values[record].inside.push(value);
                    record
                }
                "block_sequence_item" => match content(item) {
                    Some(inner) => self.read(draft, inner, None, self.at(item), depth + 1)?,
                    None => draft.add(Kind::Null, None, "".into(), self.at(item)),
                },
                _ => self.read(draft, item, None, self.at(item), depth + 1)?,
            };
            draft.values[holder].inside.push(value);
        }
        Some(())
    }

    fn read_pair(&self, draft: &mut Draft, pair: Node, depth: usize) -> Option<usize> {
        let at = self.at(pair);
        let (name, value) = match pair.kind() {
            "block_mapping_pair" | "flow_pair" => (
                pair.child_by_field_name("key"),
                pair.child_by_field_name("value"),
            ),
            // `{a, b}`: names with nothing to them.
            _ => (Some(pair), None),
        };
        // A name of any kind, as its text: `on`, `8080`, `"a b"`.
        let name = match name {
            Some(name) => {
                let mut apart = Draft::default();
                let read = self.read(&mut apart, name, None, at, depth + 1)?;
                match apart.values[read].kind.holds() {
                    true => self.of(name).to_string(),
                    false => apart.values.swap_remove(read).text,
                }
            }
            None => String::new(),
        };
        match value {
            Some(value) => self.read(draft, value, Some(name), at, depth + 1),
            None => Some(draft.add(Kind::Null, Some(name), String::new(), at)),
        }
    }
}

/// A text written over lines with no marks, as it reads: its lines joined
/// by a space, a blank one a break.
fn folded(text: &str) -> String {
    if !text.contains('\n') {
        return text.to_string();
    }
    let mut out = String::new();
    let mut blank = 0;
    for (n, line) in text.lines().map(str::trim).enumerate() {
        if line.is_empty() && n > 0 {
            blank += 1;
            continue;
        }
        match (n, blank) {
            (0, _) => {}
            (_, 0) => out.push(' '),
            (_, breaks) => (0..breaks).for_each(|_| out.push('\n')),
        }
        blank = 0;
        out.push_str(line);
    }
    out
}

/// A text between double quotes, as it reads.
fn escaped(text: &str) -> String {
    let text = folded(text);
    if !text.contains('\\') {
        return text;
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let Some(c) = chars.next() else { break };
        let coded = |chars: &mut std::str::Chars, digits: usize| {
            let code: String = chars.by_ref().take(digits).collect();
            u32::from_str_radix(&code, 16)
                .ok()
                .and_then(char::from_u32)
                .unwrap_or('\u{fffd}')
        };
        out.push(match c {
            'n' => '\n',
            't' => '\t',
            'r' => '\r',
            '0' => '\0',
            'a' => '\x07',
            'b' => '\x08',
            'e' => '\x1b',
            'f' => '\x0c',
            'v' => '\x0b',
            'N' => '\u{85}',
            '_' => '\u{a0}',
            'x' => coded(&mut chars, 2),
            'u' => coded(&mut chars, 4),
            'U' => coded(&mut chars, 8),
            c => c,
        });
    }
    out
}

/// A text under a `|` or a `>`, as it reads, but for the line breaks at its
/// end.
fn block_text(raw: &str) -> String {
    let (head, body) = raw.split_once('\n').unwrap_or((raw, ""));
    let folds = head.starts_with('>');
    let indent = body
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.len() - line.trim_start_matches(' ').len())
        .next()
        .unwrap_or(0);
    let lines = body.lines().map(|line| {
        let own = line.len() - line.trim_start_matches(' ').len();
        &line[own.min(indent)..]
    });
    let mut out = String::new();
    if !folds {
        for line in lines {
            out.push_str(line);
            out.push('\n');
        }
    } else {
        // Joined by a space, but for a blank line and those set further in.
        let mut after: Option<bool> = None;
        for line in lines {
            let set_in = line.starts_with(' ');
            if line.trim().is_empty() {
                out.push('\n');
                after = None;
                continue;
            }
            match after {
                Some(was) if was || set_in => out.push('\n'),
                Some(_) => out.push(' '),
                None => {}
            }
            out.push_str(line);
            after = Some(set_in);
        }
    }
    out.truncate(out.trim_end_matches('\n').len());
    out
}

// -- TOML ----------------------------------------------------------------------

/// `text` as TOML.
pub(crate) fn toml(text: &str) -> Option<Draft> {
    let table = DeTable::parse(text).ok()?;
    let mut draft = Draft::default();
    let all = draft.add(Kind::Record, None, String::new(), 0);
    read_table(&mut draft, text, all, table.into_inner(), 0)?;
    let tree = highlight::parse(text, Lang::Toml)?;
    let mut comments = Vec::new();
    gather_comments(tree.root_node(), text, 0, &mut comments);
    draft.comment(text, comments);
    Some(draft)
}

fn read_table(
    draft: &mut Draft,
    text: &str,
    holder: usize,
    table: DeTable<'_>,
    depth: usize,
) -> Option<()> {
    let mut fields: Vec<_> = table.into_iter().collect();
    // In the order the file first names them.
    fields.sort_by_key(|(key, _)| key.span().start);
    for (key, value) in fields {
        let at = key.span().start;
        let name = key.into_inner().into_owned();
        let value = read_toml(draft, text, Some(name), value, at, depth + 1)?;
        draft.values[holder].inside.push(value);
    }
    Some(())
}

fn read_toml(
    draft: &mut Draft,
    text: &str,
    key: Option<String>,
    value: Spanned<DeValue<'_>>,
    at: usize,
    depth: usize,
) -> Option<usize> {
    if depth > DEEPEST || draft.values.len() > MAX_NODES {
        return None;
    }
    let span = value.span();
    let written = || text.get(span.clone()).unwrap_or_default().to_string();
    Some(match value.into_inner() {
        DeValue::String(said) => draft.add(Kind::Text, key, said.into_owned(), at),
        DeValue::Integer(_) | DeValue::Float(_) => draft.add(Kind::Number, key, written(), at),
        DeValue::Boolean(_) => draft.add(Kind::Bool, key, written(), at),
        DeValue::Datetime(_) => draft.add(Kind::Text, key, written(), at),
        DeValue::Array(items) => {
            let list = draft.add(Kind::List, key, String::new(), at);
            for item in items {
                let at = item.span().start;
                let value = read_toml(draft, text, None, item, at, depth + 1)?;
                draft.values[list].inside.push(value);
            }
            list
        }
        DeValue::Table(table) => {
            let record = draft.add(Kind::Record, key, String::new(), at);
            read_table(draft, text, record, table, depth)?;
            record
        }
    })
}

// -- files ---------------------------------------------------------------------

/// The files `names`, each by its path and what is said of it, in their
/// folders: the folders first, and each by its name.
pub(crate) fn files<'n>(names: impl Iterator<Item = (&'n str, String)>) -> Draft {
    #[derive(Default)]
    struct Folder<'n> {
        folders: std::collections::BTreeMap<&'n str, Folder<'n>>,
        files: std::collections::BTreeMap<&'n str, String>,
    }
    let mut all = Folder::default();
    for (path, said) in names {
        let mut folder = &mut all;
        let mut steps = path.split('/').filter(|step| !step.is_empty()).peekable();
        let is_folder = path.ends_with('/');
        let mut depth = 0;
        while let Some(step) = steps.next() {
            depth += 1;
            // Past this deep, the rest of the way is one name.
            match steps.peek().is_some() && depth < DEEPEST || is_folder {
                true => folder = folder.folders.entry(step).or_default(),
                false => {
                    folder.files.insert(step, said);
                    break;
                }
            }
        }
    }
    fn fill(draft: &mut Draft, holder: usize, folder: Folder<'_>) {
        for (name, inside) in folder.folders {
            let at = draft.add(Kind::Record, Some(name.to_string()), String::new(), 0);
            draft.values[holder].inside.push(at);
            fill(draft, at, inside);
        }
        for (name, said) in folder.files {
            let at = draft.add(Kind::Number, Some(name.to_string()), said, 0);
            draft.values[holder].inside.push(at);
        }
    }
    let mut draft = Draft::default();
    let root = draft.add(Kind::Record, None, String::new(), 0);
    fill(&mut draft, root, all);
    draft
}

// -- written again -------------------------------------------------------------

/// Whether `text` can stand in YAML with no quotes round it, and be read as
/// the text it is.
fn is_plain_yaml(text: &str) -> bool {
    let first = text.chars().next();
    let odd = |c: char| "-?:,[]{}#&*!|>'\"%@`".contains(c) || c.is_whitespace();
    let reads_else = matches!(
        text.to_ascii_lowercase().as_str(),
        "true" | "false" | "yes" | "no" | "on" | "off" | "null" | "~"
    ) || text.parse::<f64>().is_ok();
    first.is_some_and(|c| !odd(c))
        && !reads_else
        && !text.contains(": ")
        && !text.contains(" #")
        && !text.ends_with([':', ' '])
        && !text.contains(char::is_control)
}

/// `text`, as a name or a value in YAML.
pub(crate) fn yaml_text(text: &str) -> String {
    match is_plain_yaml(text) {
        true => text.to_string(),
        false => serde_json::Value::from(text).to_string(),
    }
}

/// `text`, as a name in TOML.
pub(crate) fn toml_key(text: &str) -> String {
    let bare = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    match !text.is_empty() && text.chars().all(bare) {
        true => text.to_string(),
        false => serde_json::Value::from(text).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::{Draft, LongYaml, yaml_at_once};
    use std::path::Path;
    use std::sync::Arc;

    use crate::jsontree::{Id, Json, Kind, ROOT};

    fn read(name: &str, text: &str) -> Option<Json> {
        Json::read(Path::new(name), Arc::new(text.to_string()))
    }

    /// A tree as lines: each value set in, its name and what it says.
    fn drawn(json: &Json) -> String {
        let mut out = String::new();
        for id in 1..json.len() as Id {
            let mut depth = 0;
            let mut at = id;
            while let Some(parent) = json.parent(at).filter(|&p| p != ROOT) {
                depth += 1;
                at = parent;
            }
            out.push_str(&" ".repeat(depth));
            if let Some(key) = json.key(id) {
                out.push_str(&format!("{key}: "));
            } else if json.kind(id) != Kind::Comment {
                out.push_str(&format!("{}: ", json.place(id)));
            }
            match json.kind(id) {
                Kind::List => out.push_str(&format!("[{}]", json.count(id))),
                Kind::Record => out.push_str(&format!("{{{}}}", json.count(id))),
                _ => out.push_str(&json.said(id).replace('\n', "|")),
            }
            out.push('\n');
        }
        out
    }

    const WORKFLOW: &str = "\
# Checks every push
name: CI
on: [push, pull_request]
env: {RUST_LOG: debug, EMPTY: }
jobs:
  test:  # the slow one
    runs-on: ubuntu-latest
    timeout-minutes: 30
    steps:
      - uses: actions/checkout@v4
      - name: Test
        run: |
          cargo test
            --all

          echo done
      - >-
        one
        line
    if: ${{ github.event_name == 'push' }}
  # Last
  ship:
    needs: test
    version: \"1.0\"
    ref: !Ref Bucket
    none:
";

    #[test]
    fn yaml_is_the_tree_its_program_reads() {
        let json = read("ci.yml", WORKFLOW).unwrap();
        assert_eq!(
            drawn(&json),
            "\
# Checks every push
name: CI
on: [2]
 0: push
 1: pull_request
env: {2}
 RUST_LOG: debug
 EMPTY: 
jobs: {2}
 test: {4}
  # the slow one
  runs-on: ubuntu-latest
  timeout-minutes: 30
  steps: [3]
   0: {1}
    uses: actions/checkout@v4
   1: {2}
    name: Test
    run: cargo test|  --all||echo done
   2: one line
  if: ${{ github.event_name == 'push' }}
 # Last
 ship: {4}
  needs: test
  version: 1.0
  ref: !Ref Bucket
  none: 
"
        );
        let at = |line: usize| json.path(json.at_line(line));
        assert_eq!(at(1), "name");
        assert_eq!(at(6), "jobs.test[\"runs-on\"]");
        assert_eq!(at(12), "jobs.test.steps[1].run");
        // In the middle of a text: the text.
        assert_eq!(at(14), "jobs.test.steps[1].run");
        assert_eq!(json.line(json.at_line(21)), 21);
        assert_eq!(json.kind(json.at_line(7)), Kind::Number);
        // A version between quotes is no number.
        let version = (1..json.len() as Id).find(|&id| json.path(id) == "jobs.ship.version");
        assert_eq!(json.kind(version.unwrap()), Kind::Text);
    }

    #[test]
    fn a_value_is_copied_as_its_own_files_write_it() {
        let json = read("ci.yml", WORKFLOW).unwrap();
        let of = |path: &str| {
            (1..json.len() as Id)
                .find(|&id| json.path(id) == path)
                .unwrap()
        };
        assert_eq!(
            json.copied(of("jobs.test.steps")),
            "\
- uses: actions/checkout@v4
- name: Test
  run: |-
    cargo test
      --all

    echo done
- one line"
        );
        assert_eq!(
            json.copied(of("jobs.ship")),
            "needs: test\nversion: \"1.0\"\nref: \"!Ref Bucket\"\nnone:"
        );
        assert_eq!(json.copied(of("name")), "CI");
        assert_eq!(json.copied(ROOT), WORKFLOW);
        let toml = read(
            "a.toml",
            "[a]\nb = { c = \"x\\ny\", \"d e\" = [1, 0xff] }\n",
        )
        .unwrap();
        assert_eq!(
            toml.copied(1),
            "{ b = { c = \"x\\ny\", \"d e\" = [1, 0xff] } }"
        );
    }

    /// What the two ways of reading YAML make of `text`, as written out.
    fn in_parts(text: &str, lines: usize) -> Option<(String, String)> {
        fn write(draft: &Draft, value: usize, depth: usize, out: &mut String) {
            let of = &draft.values[value];
            let at = if value == 0 { 0 } else { of.at };
            out.push_str(&" ".repeat(depth));
            out.push_str(&format!("{:?} {:?} {:?} {at}\n", of.kind, of.key, of.text));
            for &child in &of.inside {
                write(draft, child, depth + 1, out);
            }
        }
        let set_out = |mut draft: Draft, comments| {
            draft.comment(text, comments);
            let mut out = String::new();
            write(&draft, 0, 0, &mut out);
            out
        };
        let mut comments = Vec::new();
        let whole = yaml_at_once(text, &mut comments)?;
        let whole = set_out(whole, comments);
        let mut long = LongYaml {
            text,
            lines,
            draft: Draft::default(),
            comments: Vec::new(),
        };
        long.block(0..text.len(), None, 0)?;
        Some((whole, set_out(long.draft, long.comments)))
    }

    #[test]
    fn yaml_read_in_parts_is_the_yaml_read_at_once() {
        let packages = "---
# made by a machine
lockfileVersion: '9.0'

settings: {auto: true}
packages: # all of them

  a@1.0.0:
    resolution: {integrity: sha512-a}
    # why
    engines: {node: '>=8'}

  b@2.0.0:
    resolution:
      integrity: sha512-b
    deps:
    - a
    - c # beside

last: |
  one
  # no comment
  two
list:
- 1
- x: 2
  y: 3
-
";
        let items = "- a: 1\n  b: 2\n- c\n# end\n- d: [1,\n    2]\n";
        let mut read = 0;
        for text in [WORKFLOW, packages, items] {
            for lines in 1..12 {
                // A text alone is longer than so few: read no further.
                let Some((whole, parts)) = in_parts(text, lines) else {
                    continue;
                };
                assert_eq!(whole, parts, "{lines} lines of {text}");
                read += 1;
            }
        }
        assert!(read > 20, "{read} read");
        // Not a name a line, and several files in one.
        assert!(in_parts("{a: 1,\n b: 2}\n", 1).is_none_or(|(a, b)| a == b));
        assert!(in_parts("a: 1\n---\nb: 1\n", 1).is_none());
    }

    #[test]
    fn yaml_of_more_lines_than_its_grammar_counts_is_read() {
        let mut text = String::from("lockfileVersion: '9.0'\n\npackages:\n\n");
        for n in 0..25_000 {
            text.push_str(&format!("  p{n}@1.0.0:\n    engines: {{node: '>=8'}}\n\n"));
        }
        text.push_str("last: 1\n");
        let json = read("pnpm-lock.yaml", &text).unwrap();
        assert_eq!(json.count(ROOT), 3);
        let packages = json.get(ROOT, "packages").unwrap();
        assert_eq!(json.count(packages), 25_000);
        let last = json.get(ROOT, "last").unwrap();
        assert_eq!(json.line(last), text.lines().count() - 1);
    }

    #[test]
    fn several_yaml_documents_are_a_list_of_them() {
        let json = read("k8s.yaml", "kind: A\n---\nkind: B\n---\n# no more\n").unwrap();
        assert_eq!(
            drawn(&json),
            "0: {1}\n kind: A\n1: {1}\n kind: B\n# no more\n"
        );
        let (table, _) = json.table().unwrap();
        assert_eq!(table.row_count(), 2);
    }

    #[test]
    fn toml_is_one_tree_however_it_is_written() {
        let json = read(
            "Cargo.toml",
            "\
# The crate
[package]
name = \"clew\"  # its name
edition = 2024

[dependencies.serde]
version = \"1\"

# Where it runs
[profile.dev]
debug = true

[package.metadata]
at = 2024-01-02

[[bin]]
name = \"a\"
[[bin]]
name = \"b\"
",
        )
        .unwrap();
        assert_eq!(
            drawn(&json),
            "\
# The crate
package: {3}
 name: clew
 # its name
 edition: 2024
 metadata: {1}
  at: 2024-01-02
dependencies: {1}
 serde: {1}
  version: 1
# Where it runs
profile: {1}
 dev: {1}
  debug: true
bin: [2]
 0: {1}
  name: a
 1: {1}
  name: b
"
        );
        let at = |line: usize| json.path(json.at_line(line));
        assert_eq!(at(2), "package.name");
        assert_eq!(at(12), "package.metadata");
        assert_eq!(at(17), "bin[1]");
    }

    #[test]
    fn what_is_not_whole_is_no_tree() {
        assert!(read("a.yaml", "a: [1, 2\nb: }\n").is_none());
        assert!(read("a.toml", "a = \n").is_none());
        // A Helm template is no YAML until it is filled in.
        assert!(read("a.yaml", "a:\n  {{ .Values.x }}: 1\n").is_none());
        assert!(read("a.yaml", "a: {{ .Values.x }}\n").is_none());
        assert!(read("a.yaml", "a: \"{{ not one }}\"\n").is_some());
    }

    #[test]
    fn files_are_a_tree_of_their_folders() {
        let said = |size: &str| size.to_string();
        let names = [
            ("a.txt", said("1 B")),
            ("src/b.rs", said("2 KB")),
            ("src/deep/c.rs", said("3 KB")),
            ("empty/", String::new()),
        ];
        let json = Json::of_files(names.into_iter());
        assert_eq!(
            drawn(&json),
            "empty: {0}\nsrc: {2}\n deep: {1}\n  c.rs: 3 KB\n b.rs: 2 KB\na.txt: 1 B\n"
        );
        assert_eq!(json.path(4), "src/deep/c.rs");
        assert_eq!(json.copied(5), "src/b.rs");
        assert_eq!(json.copied(2), "src");
        assert_eq!(Json::of_files(std::iter::empty()).count(ROOT), 0);
    }
}
