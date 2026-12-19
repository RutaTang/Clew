//! The terms a text defines, for the project's glossary: what its
//! definitions define, what it marks as defined where it stands
//! (`\define{…}`), and its acronyms: those it declares to a package, and
//! those its prose spells out.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::Path;

use super::{Lines, Within, kind, one_line, read, tidy};
use clew_protocol::{DocFile, DocTerm as Term};

use crate::acronyms;
use crate::fs_scan::{self, FileEntry};
use crate::highlight::{self, Lang};

/// A text of a project, by its path from the project's root.
#[derive(Debug, Clone, Copy)]
pub struct Text<'a> {
    pub rel: &'a str,
    pub source: &'a str,
    pub lang: Lang,
}

/// Adds to `docs`, the documented files of the project at `root`, what the
/// texts among its `files` define: each to its own file's, in a new one
/// where that has no other.
pub fn add(docs: &mut Vec<DocFile>, root: &Path, files: &[FileEntry]) {
    let sources: Vec<(&str, Lang, String)> = files
        .iter()
        .filter_map(|file| {
            let lang = highlight::detect(&file.abs).and_then(Lang::from_key)?;
            if !matches!(lang, Lang::Latex | Lang::Typst) {
                return None;
            }
            let most = fs_scan::MAX_INDEX_FILE_BYTES;
            let source = fs_scan::read_confined_capped(root, &file.abs, most)?;
            let written = !fs_scan::is_generated(&file.abs, &source);
            written.then_some((file.rel.as_str(), lang, source))
        })
        .collect();
    let texts: Vec<Text> = sources
        .iter()
        .map(|(rel, lang, source)| Text {
            rel,
            source,
            lang: *lang,
        })
        .collect();
    let mut by: HashMap<&str, Vec<Term>> = texts
        .iter()
        .map(|text| text.rel)
        .zip(terms(&texts))
        .filter(|(_, terms)| !terms.is_empty())
        .collect();
    if by.is_empty() {
        return;
    }
    for file in docs.iter_mut() {
        file.terms = by.remove(file.rel.as_str()).unwrap_or_default();
    }
    docs.extend(by.into_iter().map(|(rel, terms)| DocFile {
        rel: rel.to_string(),
        items: Vec::new(),
        doc: String::new(),
        terms,
    }));
    docs.sort_by(|a, b| a.rel.cmp(&b.rel));
}

/// Words a text sets apart from those around them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Mark {
    /// Their bytes.
    pub text: Range<usize>,
    /// Whether what marks them says that they are defined there
    /// (`\define{…}`, not `\emph{…}`).
    pub defines: bool,
}

/// What a file marks, and the terms it declares for a package to list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Marked {
    /// In the order they stand in.
    pub marks: Vec<Mark>,
    /// Each by the byte it is declared at, its name and what it is, as a
    /// text of the file's would write them.
    pub declared: Vec<(usize, String, String)>,
}

/// The commands and functions by which texts mark a word as defined there.
/// (`\term` marks one wherever it is used.)
pub(crate) const DEFINES: &[&str] = &[
    "define",
    "defined",
    "defn",
    "dfn",
    "defi",
    "deft",
    "defterm",
    "defemph",
    "defword",
    "emphdef",
    "definiendum",
    "newterm",
    "vocab",
    "concept",
];

/// Stands before a term while the text around it is put into plain words.
const HERE: char = '\u{e0ff}';

/// Stands between a formula and the full stop that ends its sentence: `A` in
/// `so is $A$.` is no initial.
const ENDED: char = '\u{e0fe}';

/// What a project's texts define for themselves, and text read by it.
trait Own: Default + Clone {
    fn of_text(source: &str) -> Self;
    fn is_empty(&self) -> bool;
    /// The names that are something else here than `others` make them.
    fn other_than<'a>(&'a self, others: &'a Self) -> impl Iterator<Item = &'a str>;
    /// Adds those of `others` whose names `which` takes, in the place of
    /// its own.
    fn add(&mut self, others: &Self, which: impl Fn(&str) -> bool);
    /// `text` in plain words.
    fn plain(&self, text: &str) -> String;
}

impl Own for crate::latex::Commands {
    fn of_text(source: &str) -> Self {
        Self::of([source])
    }

    fn is_empty(&self) -> bool {
        self.is_empty()
    }

    fn other_than<'a>(&'a self, others: &'a Self) -> impl Iterator<Item = &'a str> {
        self.other_than(others)
    }

    fn add(&mut self, others: &Self, which: impl Fn(&str) -> bool) {
        self.add(others, which);
    }

    fn plain(&self, text: &str) -> String {
        crate::latex::plain_text(&self.expand(text))
    }
}

impl Own for crate::typst::Commands {
    fn of_text(source: &str) -> Self {
        Self::of([source])
    }

    fn is_empty(&self) -> bool {
        self.is_empty()
    }

    fn other_than<'a>(&'a self, others: &'a Self) -> impl Iterator<Item = &'a str> {
        self.other_than(others)
    }

    fn add(&mut self, others: &Self, which: impl Fn(&str) -> bool) {
        self.add(others, which);
    }

    fn plain(&self, text: &str) -> String {
        crate::typst::plain_by(text, self)
    }
}

/// What the texts of one language define, as each of them has it: where two
/// define one name, the one nearest to it.
struct Made<'a, O> {
    all: O,
    /// The names that texts define each as something else, and those texts.
    at_odds: HashSet<String>,
    by: Vec<(Text<'a>, O)>,
    /// What a text has, by the order `by` is in for it.
    by_order: HashMap<Vec<usize>, O>,
}

impl<'a, O: Own> Made<'a, O> {
    fn of(texts: &[Text<'a>]) -> Self {
        let mut all = O::default();
        let mut by: Vec<(Text<'a>, O)> = Vec::new();
        for &text in texts {
            let own = O::of_text(text.source);
            if !own.is_empty() {
                all.add(&own, |_| true);
                by.push((text, own));
            }
        }
        let others = |(_, own): &(Text, O)| -> Vec<String> {
            own.other_than(&all).map(str::to_string).collect()
        };
        let at_odds: HashSet<String> = by.iter().flat_map(others).collect();
        if at_odds.is_empty() {
            by.clear();
        }
        Made {
            all,
            at_odds,
            by,
            by_order: HashMap::new(),
        }
    }

    /// What is defined for the text at `rel`.
    fn around(&mut self, rel: &str) -> &O {
        if self.at_odds.is_empty() {
            return &self.all;
        }
        let shared = |of: &Text| {
            let both = Path::new(of.rel)
                .components()
                .zip(Path::new(rel).components());
            both.take_while(|(a, b)| a == b).count()
        };
        // (The nearest is added last, and wins.)
        let mut order: Vec<usize> = (0..self.by.len()).collect();
        order.sort_by_key(|&i| shared(&self.by[i].0));
        self.by_order.entry(order).or_insert_with_key(|order| {
            let mut own = self.all.clone();
            for &i in order {
                own.add(&self.by[i].1, |name| self.at_odds.contains(name));
            }
            own
        })
    }
}

/// The terms each of a project's `texts` defines, in the order it does.
pub fn terms(texts: &[Text]) -> Vec<Vec<Term>> {
    let of = |lang: Lang| -> Vec<Text> {
        texts
            .iter()
            .copied()
            .filter(|text| text.lang == lang)
            .collect()
    };
    let mut latex: Made<crate::latex::Commands> = Made::of(&of(Lang::Latex));
    let mut typst: Made<crate::typst::Commands> = Made::of(&of(Lang::Typst));
    let terms = |text: &Text| match text.lang {
        Lang::Latex => terms_of(text.source, text.lang, latex.around(text.rel)),
        Lang::Typst => terms_of(text.source, text.lang, typst.around(text.rel)),
        _ => Vec::new(),
    };
    texts.iter().map(terms).collect()
}

/// The terms `source` defines, read by what is its project's `own`.
fn terms_of(source: &str, lang: Lang, own: &impl Own) -> Vec<Term> {
    let Some(tree) = highlight::parse(source, lang) else {
        return Vec::new();
    };
    let document = read(source, &tree, lang);
    let marked = match lang {
        Lang::Typst => crate::typst::marked(source, &tree),
        _ => crate::latex::marked(source),
    };
    let lines = Lines::of(source);
    let mut out: Vec<(usize, Term)> = Vec::new();
    let mut add = |at: usize, name: String, said: String, acronym: bool| {
        let said = said.trim_end_matches(['.', '。']).trim();
        if is_name(&name) && !said.is_empty() && said != name {
            let term = Term {
                name,
                said: said.to_string(),
                line: lines.at(at),
                acronym,
            };
            out.push((at, term));
        }
    };

    // What can name a term, of what is marked.
    let marks: Vec<(Mark, String)> = marked
        .marks
        .into_iter()
        .map(|mark| {
            let name = one_line(&own.plain(&source[mark.text.clone()]));
            let name = name.trim_end_matches([':', '.', ',', ';']).to_string();
            (mark, name)
        })
        .filter(|(_, name)| is_name(name))
        .collect();
    // What is marked as defined, wherever it is.
    let mut within = Within::new(&document.passages, |_| true);
    for (mark, name) in marks.iter().filter(|(mark, _)| mark.defines) {
        let at = mark.text.start;
        let passage = within.at(at).map(|p| &document.passages[p]);
        let around = passage.map_or(0..source.len(), |p| p.head.min(at)..p.end.max(at));
        add(
            at,
            name.clone(),
            sentence(source, at, around, lang, own),
            false,
        );
    }
    // A definition that marks nothing so: what it is of by its title, else
    // the first words it stresses.
    for passage in document
        .passages
        .iter()
        .filter(|p| p.kind == kind::DEFINITION)
    {
        let inside = passage.head..passage.end;
        let first = marks.partition_point(|(m, _)| m.text.start < inside.start);
        let marks = &marks[first..];
        let marks = &marks[..marks.partition_point(|(m, _)| m.text.start < inside.end)];
        if marks.iter().any(|(mark, _)| mark.defines) {
            continue;
        }
        let stressed = marks.first();
        let name = match (passage.titled, stressed) {
            (true, _) => defined_by(&passage.name).to_string(),
            (false, Some((_, name))) => name.clone(),
            (false, None) => continue,
        };
        let at = stressed.map_or_else(
            || {
                let text = &source[inside.clone()];
                inside.start + text.len() - text.trim_start().len()
            },
            |(mark, _)| mark.text.start,
        );
        add(
            passage.start,
            name,
            sentence(source, at, inside, lang, own),
            false,
        );
    }
    for (at, name, said) in marked.declared {
        let [name, said] = [name, said].map(|text| one_line(&own.plain(&text)));
        let acronym = acronyms::is_acronym(&name);
        add(at, name, said, acronym);
    }
    for paragraph in paragraphs(source) {
        let text = &source[paragraph.clone()];
        if !may_spell_out(text) {
            continue;
        }
        for (abbr, long) in acronyms::spelled_in(&own.plain(text)) {
            let at = paragraph.start + text.find(&abbr).unwrap_or(0);
            add(at, abbr, long, true);
        }
    }
    out.sort_by_key(|(at, _)| *at);
    out.into_iter().map(|(_, term)| term).collect()
}

/// What a definition titled `title` defines: `trace` of `Definition of the
/// trace`.
fn defined_by(title: &str) -> &str {
    let Some((first, rest)) = title.split_once([' ', ':']) else {
        return title;
    };
    let rest = rest.trim_start_matches([':', ' ']);
    if !matches!(first.to_lowercase().as_str(), "definition" | "definitions") || rest.is_empty() {
        return title;
    }
    let of = rest.strip_prefix("of ").unwrap_or(rest);
    let bare = ["the ", "a ", "an "]
        .iter()
        .find_map(|article| of.strip_prefix(article));
    bare.unwrap_or(of)
}

/// Whether `name` can name a term: a few words, and not one sign.
fn is_name(name: &str) -> bool {
    let letters = name.chars().filter(|c| c.is_alphabetic()).count();
    let dense = name.chars().any(|c| c.is_alphabetic() && !c.is_ascii());
    (letters > 1 || dense) && name.chars().count() <= 60 && name.split_whitespace().count() <= 7
}

/// Whether `text` may spell an acronym out: it has some capitals together,
/// and a parenthesis.
fn may_spell_out(text: &str) -> bool {
    text.contains('(')
        && text
            .as_bytes()
            .windows(2)
            .any(|two| two.iter().all(u8::is_ascii_uppercase))
}

/// The paragraphs of `source`: what blank lines stand between.
fn paragraphs(source: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut begun: Option<usize> = None;
    let mut at = 0;
    for line in source.split_inclusive('\n') {
        match (line.trim().is_empty(), begun) {
            (true, Some(start)) => {
                out.push(start..at);
                begun = None;
            }
            (false, None) => begun = Some(at),
            _ => {}
        }
        at += line.len();
    }
    out.extend(begun.map(|start| start..at));
    out
}

/// The sentence byte `at` of `source` is in, in plain words: in its own
/// paragraph — or its own item of a list — of the text `around` it.
fn sentence(source: &str, at: usize, around: Range<usize>, lang: Lang, own: &impl Own) -> String {
    // What begins an item of a list, in a line.
    let item = |line: &str| match lang {
        Lang::Typst => {
            let marks = ["- ", "+ ", "/ "];
            marks.iter().any(|mark| line.starts_with(mark)).then_some(2)
        }
        _ => line.starts_with("\\item").then_some("\\item".len()),
    };
    // (Not from before the mark of the item it begins.)
    let at = match item(&source[at..around.end]) {
        Some(mark) => at + mark,
        None => at,
    };
    // Up, line by line, to a blank one or to where the item begins.
    let mut start = around.start;
    let mut from = at;
    for line in source[around.start..at].split_inclusive('\n').rev() {
        if line.trim().is_empty() && line.ends_with('\n') {
            start = from;
            break;
        }
        from -= line.len();
        let space = line.len() - line.trim_start().len();
        if let Some(mark) = item(line.trim_start()) {
            start = from + space + mark;
            break;
        }
    }
    let mut end = around.end;
    let mut to = at;
    for (i, line) in source[at..around.end].split_inclusive('\n').enumerate() {
        if i > 0 && (line.trim().is_empty() || item(line.trim_start()).is_some()) {
            end = to;
            break;
        }
        to += line.len();
    }
    let start = start.min(at);
    let text = format!("{}{HERE}{}", &source[start..at], &source[at..end]);
    let text = own.plain(&formulas_ended(&text));
    let Some(here) = text.find(HERE) else {
        return String::new();
    };
    let (mut first, mut last) = (0, text.len());
    for (i, c) in text.char_indices() {
        // (With what closes after it: `(… here.) The next`.)
        let rest =
            text[i + c.len_utf8()..].trim_start_matches([')', ']', '”', '’', '"', '）', '」']);
        let after = text.len() - rest.len();
        let ends = match c {
            '。' | '！' | '？' => true,
            '.' | '!' | '?' => ends_sentence(&text[..i], rest),
            _ => false,
        };
        if ends && after <= here {
            first = after;
        } else if ends {
            last = after;
            break;
        }
    }
    let sentence = tidy(&text[first..last].replace([HERE, ENDED], ""));
    out_of_parentheses(&sentence).to_string()
}

/// `sentence` without the parentheses it stands in, by itself or with more.
fn out_of_parentheses(sentence: &str) -> &str {
    let mut depth = 0usize;
    // Where the first is closed, and whether the last closes none of these.
    let (mut closed, mut over) = (None, false);
    for (at, c) in sentence.char_indices() {
        match c {
            '(' | '（' => depth += 1,
            ')' | '）' if depth == 0 => over = true,
            ')' | '）' => {
                depth -= 1;
                if depth == 0 && closed.is_none() {
                    closed = Some(at + c.len_utf8());
                }
            }
            _ => {}
        }
    }
    let whole = sentence.trim_end_matches(['.', '。']);
    let ends = |text: &str| text.ends_with([')', '）']);
    let inner = match sentence.starts_with(['(', '（']) {
        true if closed == Some(whole.len()) => whole,
        true if closed.is_none() => sentence,
        _ if over && ends(whole) => return whole.trim_end_matches([')', '）']).trim_end(),
        _ => return sentence,
    };
    let inner = inner.trim_start_matches(['(', '（']).trim_start();
    match closed {
        Some(_) => inner.trim_end_matches([')', '）']).trim_end(),
        None => inner,
    }
}

/// `text`, with [`ENDED`] between each formula and the full stop after it —
/// or that it ends with itself.
fn formulas_ended(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    for (i, c) in text.char_indices() {
        if c == '.' {
            let (before, after) = (&text[..i], text[i + 1..].trim_start());
            let after_one = ["$", "\\)", "\\]"].iter().any(|end| before.ends_with(end));
            let in_one = ["$$", "\\)", "\\]", "\\end{"]
                .iter()
                .any(|end| after.starts_with(end))
                || after
                    .strip_prefix('$')
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace));
            if after_one || in_one {
                out.push(ENDED);
            }
        }
        out.push(c);
    }
    out
}

/// Whether a full stop between `before` and `after` ends a sentence: not one
/// in a number or a name, and not an abbreviation's.
fn ends_sentence(before: &str, after: &str) -> bool {
    /// What texts abbreviate before a name or a number.
    const ABBREVIATIONS: &[&str] = &[
        "cf", "resp", "vs", "fig", "eq", "def", "thm", "prop", "lem", "cor", "sec", "ch", "chap",
        "ex", "no", "dr", "mr", "mrs", "st", "al", "approx", "wrt", "viz", "ref", "refs",
    ];
    let mut next = after.chars();
    match next.next() {
        None => return true,
        Some(c) if !c.is_whitespace() => return false,
        Some(_) => {}
    }
    if next
        .find(|c| !c.is_whitespace())
        .is_some_and(char::is_lowercase)
    {
        return false;
    }
    let word = before
        .rsplit(|c: char| c.is_whitespace() || c == '(')
        .next()
        .unwrap_or("");
    if word.ends_with(ENDED) {
        return true;
    }
    // (`e.g`, `i.e`; an initial.)
    let short =
        word.contains('.') || word.chars().count() == 1 && word.chars().all(char::is_uppercase);
    !short && !ABBREVIATIONS.contains(&word.to_lowercase().as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(term: &Term) -> String {
        let mark = if term.acronym { "*" } else { "" };
        format!("{}{mark} @{}: {}", term.name, term.line, term.said)
    }

    fn of(source: &str, lang: Lang) -> Vec<String> {
        let rel = "a";
        let terms = terms(&[Text { rel, source, lang }]);
        terms.iter().flatten().map(said).collect()
    }

    #[test]
    fn a_latex_texts_definitions_define_its_terms() {
        let source = "\\documentclass{article}\n\\newcommand{\\define}[1]{\\emph{#1}}\n\
            \\begin{document}\n\\section{One}\nA type is a \\define{set} if it is flat. So it is.\n\n\
            \\begin{definition}[Norm]\\label{def:norm}\n  Of $x$, its length, e.g. $|x|$. It is $\\geq 0$.\n\
            \\end{definition}\n\
            \\begin{definition}\n  Let $G$ be a group, cf. Lang. A \\emph{subgroup} of $G$ is a part\n  \
            that is a group. \\emph{Not} any part.\n\\end{definition}\n\
            \\begin{definition}\nNothing is stressed.\n\\end{definition}\n\
            \\begin{theorem}\nIt is \\emph{so}.\n\\end{theorem}\n\
            \\begin{itemize}\n\\item A \\define{full} one.\n\\item And a\n  \\define{faithful} one.\n\
            \\end{itemize}\n\\end{document}\n";
        assert_eq!(
            of(source, Lang::Latex),
            [
                "set @5: A type is a set if it is flat",
                "Norm @7: Of x, its length, e.g. |x|",
                "subgroup @10: A subgroup of G is a part that is a group",
                "full @21: A full one",
                "faithful @23: And a faithful one",
            ]
        );
    }

    #[test]
    fn a_typst_texts_definitions_define_its_terms() {
        let source = "#let defn(body) = emph(body)\n= One\nA type is a #defn[set] if it is flat.\n\n\
            #definition(title: \"Norm\")[\n  Of $x$, its length.\n]\n\
            #definition[\n  Let $G$ be a group. A _subgroup_ of it is a part\n  that is a group.\n]\n\
            #theorem[It is _so_.]\n\n- A #defn[full] one.\n- And a\n  #defn[faithful] one.\n";
        assert_eq!(
            of(source, Lang::Typst),
            [
                "set @3: A type is a set if it is flat",
                "Norm @5: Of x, its length",
                "subgroup @8: A subgroup of it is a part that is a group",
                "full @14: A full one",
                "faithful @16: And a faithful one",
            ]
        );
    }

    #[test]
    fn a_sentence_is_told_from_its_formulas() {
        // One that a formula ends, a fraction, a drawing, a formula set
        // apart, and a title that says it is a definition.
        let source = "So $A$ is as $B$. A \\define{path} is $\\frac{a+b}{2}$ long, by\n\\[ x = y. \\]\n\
            Then it ends.\n\n\
            It has \\[ \\begin{tikzcd} A \\ar[r] & B \\end{tikzcd} \\] \\define{this shape} by S. Lie.\n\n\
            \\begin{definition}[Definition of the trace]\\mylabel{def:t}\nIt is\n\
            \\begin{equation} \\sum_i a_{ii}. \\end{equation}\nSo it is.\n\\end{definition}\n";
        assert_eq!(
            of(source, Lang::Latex),
            [
                "path @1: A path is (a+b)/2 long, by x = y",
                "this shape @5: It has this shape by S. Lie",
                "trace @7: It is ∑ᵢ aᵢᵢ",
            ]
        );
        let source = "So $A$ is as $B$. A #defn[path] is $(a+b)/2$ long, by\n$ x = y. $\nThen it ends.\n\n\
            #defn[Definition of the trace][\n  - It is $sum_i a_(i i)$.\n  - So it is.\n]\n";
        assert_eq!(
            of(source, Lang::Typst),
            [
                "path @1: A path is (a+b)/2 long, by x = y",
                "trace @5: It is ∑ᵢ aᵢᵢ",
            ]
        );
    }

    /// What a project defines for itself is read as it defines it: where
    /// two of its papers define one name, each as its own does.
    #[test]
    fn a_projects_own_commands_are_read() {
        let macros = "\\newcommand{\\defeq}{\\colonequiv}\n\\newcommand{\\X}{\\mathbb{X}}\n";
        let other = "\\newcommand{\\X}{\\Xi}\n";
        let paper = "A \\define{loop} is $\\X \\defeq 0$.\n";
        let texts = [
            ("one/macros.tex", macros),
            ("one/text/paper.tex", paper),
            ("two/macros.tex", other),
            ("two/paper.tex", paper),
        ];
        let texts = texts.map(|(rel, source)| Text {
            rel,
            source,
            lang: Lang::Latex,
        });
        let found: Vec<String> = terms(&texts).iter().flatten().map(said).collect();
        assert_eq!(
            found,
            ["loop @1: A loop is 𝕏 :≡ 0", "loop @1: A loop is Ξ :≡ 0"]
        );
        let source = "#let XX = $cal(X)$\n#let pair(a, b) = $chevron.l #a, #b chevron.r$\n\n\
            A #defn[pair] is $pair(x, y)$ in $XX$.\n";
        assert_eq!(of(source, Lang::Typst), ["pair @4: A pair is ⟨x, y⟩ in X"]);
    }

    #[test]
    fn acronyms_are_declared_or_spelled_out() {
        let source = "\\newacronym{gcd}{GCD}{Greatest Common Divisor}\n\
            \\DeclareAcronym{pde}{short = PDE, long = partial differential equation}\n\
            \\newglossaryentry{field}{name={field}, description={A place to divide in.}}\n\
            \\begin{acronym}\n\\acro{SVM}[SVM]{support vector machine}\n\\end{acronym}\n\n\
            A convolutional neural network (\\textbf{CNN}) is one.\n";
        assert_eq!(
            of(source, Lang::Latex),
            [
                "GCD* @1: Greatest Common Divisor",
                "PDE* @2: partial differential equation",
                "field @3: A place to divide in",
                "SVM* @5: support vector machine",
                "CNN* @8: convolutional neural network",
            ]
        );
        let source = "#let entries = (\n  (key: \"cnn\", short: \"CNN\", long: \"convolutional neural network\"),\n  \
            (key: \"field\", short: \"field\", description: [A place to divide in.]),\n)\n\
            #init-acronyms((\n  \"GCD\": (\"Greatest Common Divisor\", \"Greatest Common Divisors\"),\n))\n\n\
            A support vector machine (*SVM*) is one.\n";
        assert_eq!(
            of(source, Lang::Typst),
            [
                "CNN* @2: convolutional neural network",
                "field @3: A place to divide in",
                "GCD* @6: Greatest Common Divisor",
                "SVM* @9: support vector machine",
            ]
        );
    }

    /// A list of works defines nothing, and neither does code.
    #[test]
    fn other_files_have_none() {
        assert_eq!(of("@book{a, title = {A (AB)}}", Lang::Bibtex), [""; 0]);
        assert_eq!(of("// A big apple (ABA)\n", Lang::Rust), [""; 0]);
    }

    /// By hand: the terms of a real folder's texts.
    #[test]
    #[ignore = "reads the folder TERMS_DIR names"]
    fn terms_of_a_real_folder() {
        let Some(root) = std::env::var_os("TERMS_DIR") else {
            return;
        };
        let root = std::path::PathBuf::from(root);
        let mut folders = vec![root.clone()];
        let mut files = Vec::new();
        while let Some(folder) = folders.pop() {
            let Ok(entries) = std::fs::read_dir(&folder) else {
                continue;
            };
            for path in entries.flatten().map(|entry| entry.path()) {
                if path.is_dir() && !path.is_symlink() {
                    folders.push(path);
                    continue;
                }
                let lang = highlight::detect(&path).and_then(Lang::from_key);
                let Some(lang) = lang.filter(|lang| lang.is_document()) else {
                    continue;
                };
                let Ok(source) = std::fs::read(&path) else {
                    continue;
                };
                let rel = path.strip_prefix(&root).unwrap_or(&path);
                let rel = rel.to_string_lossy().into_owned();
                files.push((rel, String::from_utf8_lossy(&source).into_owned(), lang));
            }
        }
        files.sort_by(|a, b| a.0.cmp(&b.0));
        let texts: Vec<Text> = files
            .iter()
            .map(|(rel, source, lang)| Text {
                rel,
                source,
                lang: *lang,
            })
            .collect();
        let begun = std::time::Instant::now();
        let found = terms(&texts);
        let took = begun.elapsed();
        let mut count = 0;
        for (text, terms) in texts.iter().zip(&found) {
            for term in terms {
                count += 1;
                println!("{} {}", text.rel, said(term));
            }
        }
        println!("{count} terms of {} texts in {took:?}", texts.len());
    }
}
