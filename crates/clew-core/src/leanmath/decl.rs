//! What a declaration states, read from its source: the things it is
//! about, what it assumes of them, and what it claims — the same three
//! parts a goal has, so the two can be shown alike.
//!
//! Read from the text alone, so it is there before Lean has started and
//! where Lean is not installed. Only a declaration's signature is read:
//! what Lean would work out (an implicit variable it adds on its own, a
//! type left for it to infer) is not shown.

use std::collections::HashSet;

/// The declarations a statement is read from.
const DECLS: &[&str] = &[
    "theorem", "lemma", "def", "example", "instance", "abbrev", "axiom", "opaque",
];

/// Words that may stand before a declaration's keyword.
const MODIFIERS: &[&str] = &[
    "private",
    "protected",
    "noncomputable",
    "nonrec",
    "unsafe",
    "partial",
    "public",
    "scoped",
    "local",
];

/// Other words a command begins with: where a declaration before it
/// has ended.
const COMMANDS: &[&str] = &[
    "variable",
    "variables",
    "section",
    "namespace",
    "end",
    "universe",
    "open",
    "export",
    "set_option",
    "attribute",
    "structure",
    "class",
    "inductive",
    "coinductive",
    "mutual",
    "import",
    "macro",
    "macro_rules",
    "syntax",
    "notation",
    "infix",
    "infixl",
    "infixr",
    "prefix",
    "postfix",
    "elab",
    "elab_rules",
    "initialize",
    "omit",
    "include",
    "alias",
    "deriving",
    "run_cmd",
    "library_note",
    "add_decl_doc",
    "declare_syntax_cat",
    "irreducible_def",
    "suppress_compilation",
    "assert_not_exists",
];

/// Longest source read: a file past this is no one's reading.
const MAX_SOURCE_BYTES: usize = 4 * 1024 * 1024;

/// What a declaration states.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Statement {
    /// `theorem`, `lemma`, `def`…
    pub keyword: String,
    /// Its name; empty for an `example` or an instance with none.
    pub name: String,
    /// What it is about and what it assumes: names (none for an
    /// instance given in brackets alone) and their type, as Lean text.
    pub hyps: Vec<(Vec<String>, String)>,
    /// What it claims — for a definition, the type of what it defines.
    pub target: Option<String>,
    /// A definition's value, as Lean text. A proof is not one.
    pub value: Option<String>,
    /// The lines it spans, first and last, counted from 0: its doc
    /// comment and attributes through the end of its body.
    pub lines: (usize, usize),
    /// How many of `hyps` are variables of the file's, not its own.
    outer: usize,
}

impl Statement {
    /// Whether this states a fact (a theorem's claim) and not a
    /// definition.
    pub fn is_claim(&self) -> bool {
        matches!(
            self.keyword.as_str(),
            "theorem" | "lemma" | "example" | "axiom"
        )
    }

    /// What a definition defines, applied to what it takes: `f x y`.
    pub fn defined(&self) -> String {
        let mut text = self.name.clone();
        for (names, _) in self.hyps.iter().skip(self.outer) {
            for name in names {
                text.push(' ');
                text.push_str(name);
            }
        }
        text
    }
}

/// One binder: its names and its type.
type Binder = (Vec<String>, String);

/// What a line is, to the commands round it.
#[derive(Clone, Copy, PartialEq)]
enum Line {
    /// Inside a comment, blank, or part of a command's body.
    Other,
    /// Attributes or a doc comment: the start of the command after it.
    Lead,
    /// A declaration of [`DECLS`] starts here.
    Decl,
    /// Another command starts here.
    Command,
}

/// The statement of the declaration `line` (counted from 0) is in.
pub fn statement(source: &str, line: usize) -> Option<Statement> {
    if source.len() > MAX_SOURCE_BYTES {
        return None;
    }
    let lines: Vec<&str> = source.lines().collect();
    let kinds = classify(&lines);
    // The declaration at or before the line, with what leads into it.
    let mut at = line.min(lines.len().checked_sub(1)?);
    // From a doc comment or an attribute, on to its declaration.
    while kinds[at] == Line::Lead && at + 1 < lines.len() {
        at += 1;
    }
    let start = (0..=at).rev().find(|i| kinds[*i] != Line::Other)?;
    if kinds[start] != Line::Decl {
        return None;
    }
    let indent = indent(lines[start]);
    let mut from = start;
    while from > 0 && kinds[from - 1] == Line::Lead {
        from -= 1;
    }
    // It ends where the next command at its depth begins.
    let next = (start + 1..lines.len())
        .find(|i| kinds[*i] != Line::Other && self::indent(lines[*i]) <= indent)
        .unwrap_or(lines.len());
    let mut to = next - 1;
    while to > start && (lines[to].trim().is_empty() || kinds[to] == Line::Lead) {
        to -= 1;
    }
    if line > to && line < next && !lines[line.min(lines.len() - 1)].trim().is_empty() {
        // On what leads into the next command: that one's, found above.
        return None;
    }
    if line > to {
        return None;
    }
    let text = clean(&lines[start..=to].join("\n"));
    let (keyword, rest) = keyword(&text)?;
    let mut statement = signature(keyword, rest)?;
    statement.lines = (from, to);
    // The variables in scope it speaks of come first, as Lean has them.
    let own: HashSet<&str> = statement
        .hyps
        .iter()
        .flat_map(|(names, _)| names.iter().map(String::as_str))
        .collect();
    let mut spoken = String::new();
    for (_, ty) in &statement.hyps {
        spoken.push_str(ty);
        spoken.push(' ');
    }
    spoken.push_str(statement.target.as_deref().unwrap_or(""));
    spoken.push(' ');
    spoken.push_str(statement.value.as_deref().unwrap_or(""));
    let outer = included(variables(&lines, &kinds, start), &spoken, &own);
    statement.outer = outer.len();
    statement.hyps.splice(0..0, outer);
    Some(statement)
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// What each line is: comments followed through the whole text, so a
/// keyword inside one starts nothing.
fn classify(lines: &[&str]) -> Vec<Line> {
    let mut kinds = Vec::with_capacity(lines.len());
    // How deep inside block comments, and whether the block is a doc
    // comment (which leads into the declaration after it).
    let (mut depth, mut doc) = (0usize, false);
    for line in lines {
        let starts_inside = depth > 0;
        let started_doc = doc;
        let trimmed = line.trim_start();
        let opens_doc = !starts_inside && trimmed.starts_with("/--");
        if opens_doc {
            doc = true;
        }
        // Follow the comment marks on the line.
        let bytes = line.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i..].starts_with(b"/-") {
                depth += 1;
                i += 2;
            } else if depth > 0 && bytes[i..].starts_with(b"-/") {
                depth -= 1;
                i += 2;
                if depth == 0 {
                    doc = false;
                }
            } else if depth == 0 && bytes[i..].starts_with(b"--") {
                break;
            } else if depth == 0 && bytes[i] == b'"' {
                // A string: to its closing quote.
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
                i += 1;
            } else {
                i += 1;
            }
        }
        kinds.push(if starts_inside {
            match started_doc {
                true => Line::Lead,
                false => Line::Other,
            }
        } else if opens_doc {
            Line::Lead
        } else {
            starts(trimmed)
        });
    }
    kinds
}

/// What a line outside comments starts.
fn starts(mut line: &str) -> Line {
    let mut led = false;
    loop {
        line = line.trim_start();
        if let Some(rest) = line.strip_prefix("@[") {
            // An attribute: to its closing bracket.
            let mut depth = 1;
            let end = rest.char_indices().find_map(|(i, c)| {
                match c {
                    '[' => depth += 1,
                    ']' => depth -= 1,
                    _ => {}
                }
                (depth == 0).then_some(i + 1)
            });
            match end {
                Some(end) => line = &rest[end..],
                None => return Line::Lead,
            }
            led = true;
            continue;
        }
        let word: &str = line
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .next()
            .unwrap_or("");
        if MODIFIERS.contains(&word) {
            line = &line[word.len()..];
            led = true;
            continue;
        }
        return if DECLS.contains(&word) {
            Line::Decl
        } else if COMMANDS.contains(&word) || line.starts_with('#') {
            Line::Command
        } else if led && line.is_empty() {
            Line::Lead
        } else {
            Line::Other
        };
    }
}

/// `text` without its comments, each run of blanks one space, each line
/// break kept as one (a `|` at a line's start ends a signature).
fn clean(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let (mut i, mut depth) = (0, 0usize);
    while i < chars.len() {
        let two = |a: char, b: char| chars[i] == a && chars.get(i + 1) == Some(&b);
        if two('/', '-') {
            depth += 1;
            i += 2;
        } else if depth > 0 {
            if two('-', '/') {
                depth -= 1;
                i += 1;
            }
            i += 1;
        } else if two('-', '-') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if chars[i] == '"' {
            out.push('"');
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                out.push(chars[i]);
                if chars[i] == '\\' && i + 1 < chars.len() {
                    out.push(chars[i + 1]);
                    i += 1;
                }
                i += 1;
            }
            out.push('"');
            i += 1;
        } else if chars[i] == '\n' {
            while out.ends_with(' ') {
                out.pop();
            }
            if !out.ends_with('\n') {
                out.push('\n');
            }
            i += 1;
        } else if chars[i].is_whitespace() {
            if !out.ends_with([' ', '\n']) {
                out.push(' ');
            }
            i += 1;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// A declaration's keyword, past its attributes and modifiers, and the
/// text after it.
fn keyword(text: &str) -> Option<(&str, &str)> {
    let mut rest = text;
    loop {
        rest = rest.trim_start();
        if let Some(after) = rest.strip_prefix("@[") {
            rest = &after[after.find(']')? + 1..];
            continue;
        }
        let word = rest
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .next()?;
        if MODIFIERS.contains(&word) {
            rest = &rest[word.len()..];
            continue;
        }
        return DECLS.contains(&word).then(|| (word, &rest[word.len()..]));
    }
}

fn opens(c: char) -> bool {
    matches!(c, '(' | '[' | '{' | '⦃' | '⟨')
}

fn closes(c: char) -> bool {
    matches!(c, ')' | ']' | '}' | '⦄' | '⟩')
}

/// Where the bracket opened at `from` closes: the index after it.
fn group_end(chars: &[char], from: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (i, c) in chars.iter().enumerate().skip(from) {
        if opens(*c) {
            depth += 1;
        } else if closes(*c) {
            depth = depth.checked_sub(1)?;
            if depth == 0 {
                return Some(i + 1);
            }
        }
    }
    None
}

/// Where `find` first holds outside every bracket, at or after `from`.
fn top_level(chars: &[char], from: usize, find: impl Fn(usize) -> bool) -> Option<usize> {
    let mut depth = 0usize;
    for (i, &c) in chars.iter().enumerate().skip(from) {
        if depth == 0 && find(i) {
            return Some(i);
        }
        if opens(c) {
            depth += 1;
        } else if closes(c) {
            depth = depth.saturating_sub(1);
        }
    }
    None
}

/// Where a type ends, at or after `from`: where `ends` first holds
/// outside every bracket — past the `:=` of each `let` and `have` the
/// type itself is written with (`by haveI := inst; exact P`).
fn type_end(chars: &[char], from: usize, ends: impl Fn(usize) -> bool) -> Option<usize> {
    let mut depth = 0usize;
    let mut own = 0usize;
    for i in from..chars.len() {
        if depth == 0 {
            let binds = ["let", "letI", "have", "haveI"]
                .iter()
                .any(|w| word_at(chars, i, w));
            let assign = chars[i] == ':' && chars.get(i + 1) == Some(&'=');
            if binds {
                own += 1;
            } else if assign && own > 0 {
                own -= 1;
            } else if ends(i) {
                return Some(i);
            }
        }
        if opens(chars[i]) {
            depth += 1;
        } else if closes(chars[i]) {
            depth = depth.saturating_sub(1);
        }
    }
    None
}

/// Whether the word `word` stands at `i`, whole.
fn word_at(chars: &[char], i: usize, word: &str) -> bool {
    let n = word.chars().count();
    let edge = |c: Option<&char>| c.is_none_or(|c| !(c.is_alphanumeric() || *c == '_'));
    chars.len() >= i + n
        && chars[i..i + n].iter().copied().eq(word.chars())
        && edge(i.checked_sub(1).and_then(|p| chars.get(p)))
        && edge(chars.get(i + n))
}

/// What a bracket holds, as a binder: `x y : T`, `inst : C`, or `C`
/// alone in square brackets. `None` for names with no type given.
fn binder(open: char, inside: &[char]) -> Option<Binder> {
    let text = |chars: &[char]| chars.iter().collect::<String>().trim().replace('\n', " ");
    let assign = |i: usize| inside[i] == ':' && inside.get(i + 1) == Some(&'=');
    let colon = top_level(inside, 0, |i| inside[i] == ':' && !assign(i));
    // An instance is named by one name, if at all: in `[∀ i : ι, C i]`
    // the colon is the quantifier's own.
    let named = |colon: &usize| {
        let name = text(&inside[..*colon]);
        open != '['
            || (!name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_alphanumeric() || "_'.".contains(c)))
    };
    match colon.filter(named) {
        Some(colon) => {
            // A default value is not part of the type.
            let end = type_end(inside, colon + 1, assign).unwrap_or(inside.len());
            let names = text(&inside[..colon]);
            let ty = text(&inside[colon + 1..end]);
            let names = match names.contains(['⟨', '(']) {
                true => vec![names],
                false => names.split_whitespace().map(String::from).collect(),
            };
            (!ty.is_empty() && !names.is_empty()).then_some((names, ty))
        }
        None if open == '[' => {
            let ty = text(inside);
            (!ty.is_empty()).then_some((Vec::new(), ty))
        }
        None => None,
    }
}

/// The bracketed binders `chars` begins with, from `*i` on; bare names
/// between them are passed over.
fn binders(chars: &[char], i: &mut usize) -> Vec<Binder> {
    let mut found = Vec::new();
    loop {
        while chars.get(*i).is_some_and(|c| c.is_whitespace()) {
            *i += 1;
        }
        match chars.get(*i) {
            Some(&open) if opens(open) && open != '⟨' => {
                let Some(end) = group_end(chars, *i) else {
                    return found;
                };
                found.extend(binder(open, &chars[*i + 1..end - 1]));
                *i = end;
            }
            // A name with no type of its own.
            Some(c) if c.is_alphabetic() || *c == '_' => {
                let keyword = ["where", "deriving", "in"]
                    .iter()
                    .any(|w| word_at(chars, *i, w));
                if keyword {
                    return found;
                }
                while chars
                    .get(*i)
                    .is_some_and(|c| !c.is_whitespace() && !opens(*c) && *c != ':')
                {
                    *i += 1;
                }
            }
            _ => return found,
        }
    }
}

/// A declaration's signature, from the text after its keyword.
fn signature(keyword: &str, rest: &str) -> Option<Statement> {
    let chars: Vec<char> = rest.chars().collect();
    let mut i = 0;
    while chars.get(i).is_some_and(|c| c.is_whitespace()) {
        i += 1;
    }
    // An instance's priority: `(priority := 100)`.
    if chars.get(i) == Some(&'(')
        && let Some(end) = group_end(&chars, i)
        && chars[i..end]
            .iter()
            .collect::<String>()
            .contains("priority")
    {
        i = end;
        while chars.get(i).is_some_and(|c| c.is_whitespace()) {
            i += 1;
        }
    }
    // Its name, when it has one.
    let mut name = String::new();
    if chars.get(i).is_some_and(|c| !opens(*c) && *c != ':') {
        while let Some(&c) = chars.get(i).filter(|c| !c.is_whitespace() && !opens(**c)) {
            if c == ':' {
                break;
            }
            name.push(c);
            i += 1;
        }
    }
    // `foo.{u, v}`: its universes are no part of the name.
    if name.ends_with('.') && chars.get(i) == Some(&'{') {
        name.pop();
        i = group_end(&chars, i)?;
    }
    let hyps = binders(&chars, &mut i);
    let assign = |k: usize| chars[k] == ':' && chars.get(k + 1) == Some(&'=');
    // Where the signature ends: `:=`, `where`, or the first case of a
    // definition by cases.
    let ends = |k: usize| {
        assign(k)
            || word_at(&chars, k, "where")
            || word_at(&chars, k, "deriving")
            || (chars[k] == '|' && chars[..k].iter().rev().find(|c| **c != ' ') == Some(&'\n'))
    };
    let text = |from: usize, to: usize| {
        let text: String = chars[from..to].iter().collect();
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        (!text.is_empty()).then_some(text)
    };
    let target = match chars.get(i) {
        Some(':') if !assign(i) => {
            let end = type_end(&chars, i + 1, ends).unwrap_or(chars.len());
            let target = text(i + 1, end);
            i = end;
            target
        }
        _ => None,
    };
    let claim = matches!(keyword, "theorem" | "lemma" | "example" | "axiom");
    let value = match chars.get(i) {
        Some(':') if assign(i) && !claim => text(i + 2, chars.len()),
        _ => None,
    };
    if hyps.is_empty() && target.is_none() && value.is_none() {
        return None;
    }
    Some(Statement {
        keyword: keyword.to_string(),
        name,
        hyps,
        target,
        value,
        lines: (0, 0),
        outer: 0,
    })
}

/// The `variable`s in scope at line `at`: each section's and
/// namespace's own, gone when it ends.
fn variables(lines: &[&str], kinds: &[Line], at: usize) -> Vec<Binder> {
    let mut scopes: Vec<Vec<Binder>> = vec![Vec::new()];
    let mut i = 0;
    while i < at {
        if kinds[i] != Line::Command {
            i += 1;
            continue;
        }
        // The command's text: to the next line that starts something.
        let end = (i + 1..at).find(|k| kinds[*k] != Line::Other).unwrap_or(at);
        let text = clean(&lines[i..end].join("\n"));
        let mut words = text.split_whitespace();
        let mut word = words.next().unwrap_or("");
        while MODIFIERS.contains(&word) {
            word = words.next().unwrap_or("");
        }
        match word {
            "section" | "namespace" | "mutual" => scopes.push(Vec::new()),
            // The file's own scope is never closed.
            "end" if scopes.len() > 1 => {
                scopes.pop();
            }
            "variable" | "variables" => {
                let chars: Vec<char> = text.chars().collect();
                let mut k = text
                    .find("variable")
                    .map_or(0, |b| text[..b].chars().count());
                while chars.get(k).is_some_and(|c| c.is_alphabetic()) {
                    k += 1;
                }
                let found = binders(&chars, &mut k);
                // `variable (x : α) in`: the next declaration's alone.
                let only_next = text.trim_end().ends_with(" in");
                if !only_next || end == at {
                    let scope = scopes.last_mut().expect("the file's own scope");
                    for (names, ty) in found {
                        // A name given again replaces what it was.
                        for (old, _) in scope.iter_mut() {
                            old.retain(|n| !names.contains(n));
                        }
                        scope.push((names, ty));
                    }
                }
            }
            _ => {}
        }
        i = end;
    }
    scopes.into_iter().flatten().collect()
}

/// The names a piece of Lean text speaks of.
fn spoken(text: &str) -> HashSet<&str> {
    text.split(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '\'' | '!' | '?')))
        .filter(|w| !w.is_empty())
        .collect()
}

/// The variables a statement takes in: the ones it names, the ones
/// those are given types by, and the instances on them — as Lean
/// includes them.
fn included(variables: Vec<Binder>, text: &str, own: &HashSet<&str>) -> Vec<Binder> {
    let all: HashSet<String> = variables
        .iter()
        .flat_map(|(names, _)| names.iter().cloned())
        .collect();
    let mut wanted: HashSet<String> = spoken(text)
        .into_iter()
        .filter(|w| all.contains(*w) && !own.contains(w))
        .map(String::from)
        .collect();
    // A variable taken in brings the variables its type speaks of.
    loop {
        let mut more = Vec::new();
        for (names, ty) in &variables {
            if names.iter().any(|n| wanted.contains(n)) {
                more.extend(
                    spoken(ty)
                        .into_iter()
                        .filter(|w| all.contains(*w) && !wanted.contains(*w) && !own.contains(w))
                        .map(String::from),
                );
            }
        }
        if more.is_empty() {
            break;
        }
        wanted.extend(more);
    }
    let mut taken = Vec::new();
    for (names, ty) in variables {
        if names.is_empty() {
            // An instance: in when it is about variables, and every one
            // of them is in.
            let about: Vec<&str> = spoken(&ty)
                .into_iter()
                .filter(|w| all.contains(*w))
                .collect();
            if !about.is_empty() && about.iter().all(|w| wanted.contains(*w)) {
                taken.push((names, ty));
            }
        } else {
            let names: Vec<String> = names.into_iter().filter(|n| wanted.contains(n)).collect();
            if !names.is_empty() {
                taken.push((names, ty));
            }
        }
    }
    taken
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hyp(names: &[&str], ty: &str) -> Binder {
        (
            names.iter().map(|n| n.to_string()).collect(),
            ty.to_string(),
        )
    }

    #[test]
    fn a_theorem_has_what_it_assumes_and_what_it_claims() {
        let src = "theorem add_pos' {a b : ℝ} (ha : 0 < a) (hb : 0 < b) :\n    0 < a + b := by\n  linarith\n";
        let s = statement(src, 2).expect("a statement");
        assert_eq!(s.keyword, "theorem");
        assert_eq!(s.name, "add_pos'");
        assert_eq!(
            s.hyps,
            vec![
                hyp(&["a", "b"], "ℝ"),
                hyp(&["ha"], "0 < a"),
                hyp(&["hb"], "0 < b")
            ]
        );
        assert_eq!(s.target.as_deref(), Some("0 < a + b"));
        assert_eq!(s.value, None);
        assert_eq!(s.lines, (0, 2));
        assert!(s.is_claim());
    }

    #[test]
    fn a_definition_has_its_value() {
        let src = "/-- Twice. -/\n@[simp]\ndef double (n : ℕ) : ℕ := 2 * n\n\n#eval double 2\n";
        for line in 0..=2 {
            let s = statement(src, line).expect("a statement");
            assert_eq!(s.hyps, vec![hyp(&["n"], "ℕ")]);
            assert_eq!(s.target.as_deref(), Some("ℕ"));
            assert_eq!(s.value.as_deref(), Some("2 * n"));
            assert_eq!(s.defined(), "double n");
            assert_eq!(s.lines, (0, 2));
        }
        // The blank line and the command after belong to no statement.
        assert_eq!(statement(src, 3), None);
        assert_eq!(statement(src, 4), None);
    }

    #[test]
    fn variables_spoken_of_come_first() {
        let src = "\
variable {α : Type*} [Group α] (n : ℕ)
variable {β : Type*} [Ring β]

section
variable (x : α)

theorem t (a : α) : a * x = x * a := sorry
end

theorem u (a : α) : a = a := rfl
";
        let t = statement(src, 6).expect("a statement");
        assert_eq!(
            t.hyps,
            vec![
                hyp(&["α"], "Type*"),
                hyp(&[], "Group α"),
                hyp(&["x"], "α"),
                hyp(&["a"], "α"),
            ]
        );
        // The section's variable is gone after its `end`.
        let u = statement(src, 9).expect("a statement");
        assert_eq!(
            u.hyps,
            vec![hyp(&["α"], "Type*"), hyp(&[], "Group α"), hyp(&["a"], "α")]
        );
    }

    #[test]
    fn a_signature_ends_at_its_cases_or_its_where() {
        let src = "def fact : ℕ → ℕ\n  | 0 => 1\n  | n + 1 => (n + 1) * fact n\n";
        let s = statement(src, 1).expect("a statement");
        assert_eq!(s.target.as_deref(), Some("ℕ → ℕ"));
        assert_eq!(s.value, None);
        let src = "instance : Inhabited Foo where\n  default := Foo.mk\n";
        let s = statement(src, 0).expect("a statement");
        assert_eq!(s.name, "");
        assert_eq!(s.target.as_deref(), Some("Inhabited Foo"));
    }

    #[test]
    fn comments_and_defaults_are_no_part_of_it() {
        let src =
            "theorem t (x : ℕ := 5) -- a note\n    /- another -/ [inst : Foo x] : x = x := rfl\n";
        let s = statement(src, 0).expect("a statement");
        assert_eq!(s.hyps, vec![hyp(&["x"], "ℕ"), hyp(&["inst"], "Foo x")]);
        assert_eq!(s.target.as_deref(), Some("x = x"));
    }

    #[test]
    fn a_keyword_in_a_comment_starts_nothing() {
        let src = "/-\ntheorem ghost : False := sorry\n-/\ntheorem real : True := trivial\n";
        assert_eq!(statement(src, 1), None);
        assert_eq!(statement(src, 3).map(|s| s.name), Some("real".to_string()));
    }

    #[test]
    fn an_instance_with_a_quantifier_is_not_split_at_its_colon() {
        let src =
            "theorem t {ι : Type} [∀ i : ι, Module R (A i)] [inst : Fintype ι] : True := trivial\n";
        let s = statement(src, 0).expect("a statement");
        assert_eq!(
            s.hyps,
            vec![
                hyp(&["ι"], "Type"),
                hyp(&[], "∀ i : ι, Module R (A i)"),
                hyp(&["inst"], "Fintype ι"),
            ]
        );
    }

    #[test]
    fn a_type_written_with_a_binding_runs_past_its_assignment() {
        let src =
            "theorem t (h : let n := 2; n = 2 := rfl) : by haveI := inst; exact P := by\n  simp\n";
        let s = statement(src, 0).expect("a statement");
        assert_eq!(s.hyps, vec![hyp(&["h"], "let n := 2; n = 2")]);
        assert_eq!(s.target.as_deref(), Some("by haveI := inst; exact P"));
        // A definition's value may bind: its type ends before it.
        let src = "def f : ℕ := let x := 1; x\n";
        let s = statement(src, 0).expect("a statement");
        assert_eq!(s.target.as_deref(), Some("ℕ"));
        assert_eq!(s.value.as_deref(), Some("let x := 1; x"));
    }

    #[test]
    fn universes_are_no_part_of_a_name() {
        let src = "theorem foo.{u, v} {α : Type u} (x : α) : x = x := rfl\n";
        let s = statement(src, 0).expect("a statement");
        assert_eq!(s.name, "foo");
        assert_eq!(s.hyps, vec![hyp(&["α"], "Type u"), hyp(&["x"], "α")]);
        // An example has no name: its first binder is not one.
        let src = "example {c : ℝ} (h : c ≠ 0) : c * c ≠ 0 := by\n  positivity\n";
        let s = statement(src, 1).expect("a statement");
        assert_eq!(s.name, "");
        assert_eq!(s.hyps, vec![hyp(&["c"], "ℝ"), hyp(&["h"], "c ≠ 0")]);
    }

    #[test]
    fn outside_a_declaration_there_is_none() {
        assert_eq!(statement("import Mathlib\n\nopen Nat\n", 2), None);
        assert_eq!(statement("", 0), None);
    }
}
