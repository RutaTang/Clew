//! A document as a page to read: its markup turned into Markdown, for what
//! sets Markdown — a peek at a theorem where it is referred to, a paper
//! with no TeX at hand.
//!
//! A formula is no Markdown. Each stands in the text as one letter of those
//! kept for private use, so that what is round it is read as round any
//! word, and its TeX is kept beside the text ([`Page::with`]).
//!
//! Each of its blocks is known by the line it is written at ([`Place`]), so
//! that a page is read on from where its file was, and one place in it
//! leads to another.

use std::fmt::Write;
use std::sync::Arc;

/// A text in Markdown, and the formulas in it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Page {
    text: String,
    formulas: Vec<Tex>,
    /// Where in the text the blocks begin that are written somewhere.
    places: Vec<(usize, Place)>,
}

/// Where a block of a page is written.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Place {
    /// The file, as the page was given it ([`Taken::Text`]): none for the
    /// page's own.
    pub file: Option<Arc<str>>,
    /// Its line, counted from 1.
    pub line: usize,
}

/// A formula, as TeX.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tex {
    pub tex: String,
    /// In a line of text, not on its own.
    pub inline: bool,
}

/// The letter the first formula stands as, and how many have one.
const FIRST: u32 = 0x10_0000;
const MOST: usize = 0xE000;

/// What stands between a mark of Markdown's and a sign or another mark: to
/// Markdown a letter, and nothing to a reader. Beside a sign, a star that
/// opens bold is a star.
const GUARD: char = '\u{200B}';

/// A place in the project a word of the page leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leads {
    /// What it is called there: a theorem's title, a work's author and year.
    pub words: String,
    pub url: String,
    /// What it is ([`super::kind`]), for a text that does not say.
    pub what: Option<&'static str>,
}

/// A file a document takes in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Taken {
    /// Its text: part of the page, at places of the file called `file`.
    Text { text: String, file: Arc<str> },
    /// The way to it, in its place.
    Link(Leads),
}

/// A work, as a list of those a document cites has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// What it says of it, in Markdown.
    pub words: String,
    /// Where it is written.
    pub place: Place,
}

/// What a page asks of the project its document is in. A document on its
/// own ([`Alone`]) is answered nothing, and says what it has written.
///
/// A file or a picture is named `from` a file the page took in, as it was
/// given it ([`Taken::Text`]), or from the page's own.
pub trait Around {
    /// What `label` is on.
    fn label(&self, _label: &str) -> Option<Leads> {
        None
    }
    /// The work cited by `key`.
    fn work(&self, _key: &str) -> Option<Leads> {
        None
    }
    /// The work cited by `key` as a list of works has it.
    fn entry(&self, _key: &str) -> Option<Entry> {
        None
    }
    /// The keys of all the works it could cite.
    fn works(&self) -> Vec<String> {
        Vec::new()
    }
    /// The file it takes in by the name `module`.
    fn file(&self, _module: &str, _from: Option<&str>) -> Option<Taken> {
        None
    }
    /// The address of the picture it names.
    fn picture(&self, _name: &str, _from: Option<&str>) -> Option<String> {
        None
    }
}

/// A document with no project round it.
#[derive(Debug, Clone, Copy)]
pub struct Alone;

impl Around for Alone {}

/// How much of a document a page has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Much {
    /// All of it, with its notes and the works it cites.
    All,
    /// How it begins, about as many letters of it: a peek.
    Letters(usize),
}

impl Page {
    /// Its Markdown, each formula written as `written` says.
    pub fn with(&self, written: impl Fn(&Tex) -> String) -> String {
        self.laid(written).0
    }

    /// [`Page::with`], and where in it what is written at each place begins.
    pub fn laid(&self, written: impl Fn(&Tex) -> String) -> (String, Vec<(usize, Place)>) {
        let mut out = String::with_capacity(self.text.len());
        let mut places = Vec::with_capacity(self.places.len());
        let mut next = self.places.iter().peekable();
        for (at, c) in self.text.char_indices() {
            while let Some((_, place)) = next.next_if(|(begins, _)| *begins <= at) {
                places.push((out.len(), place.clone()));
            }
            let formula = u32::from(c)
                .checked_sub(FIRST)
                .and_then(|i| self.formulas.get(i as usize));
            match formula {
                Some(formula) => out.push_str(&written(formula)),
                None => out.push(c),
            }
        }
        (out, places)
    }

    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty()
    }

    pub fn formulas(&self) -> &[Tex] {
        &self.formulas
    }

    /// Keeps a formula: the letter it stands as.
    pub(crate) fn formula(&mut self, tex: &str, inline: bool) -> String {
        let tex = trimmed(tex);
        if tex.is_empty() {
            return String::new();
        }
        let letter = char::from_u32(FIRST + self.formulas.len() as u32)
            .filter(|_| self.formulas.len() < MOST);
        let Some(letter) = letter else {
            return code(tex);
        };
        self.formulas.push(Tex {
            tex: tex.to_string(),
            inline,
        });
        letter.to_string()
    }

    pub(crate) fn set(&mut self, blocks: &[Block]) {
        self.text.clear();
        self.places.clear();
        for block in blocks {
            if !self.text.is_empty() {
                self.text.push_str("\n\n");
            }
            let places = block.taken.iter().chain(&block.place).cloned();
            let at = self.text.len();
            self.places.extend(places.map(|place| (at, place)));
            self.text.push_str(&unguarded(&block.text));
        }
    }

    /// The heading it begins with as a line in bold: the title of a peek,
    /// not of a page.
    pub(crate) fn title_in_bold(&mut self) {
        let (first, rest) = self.text.split_once('\n').unwrap_or((&self.text, ""));
        let title = first.trim_start_matches('#');
        if title.len() < first.len() && title.starts_with(' ') {
            let mut bold = Words::default();
            bold.styled("**", title.trim());
            self.text = unguarded(&format!("{}\n{rest}", bold.text))
                .trim_end()
                .to_string();
            self.places.clear();
        }
    }

    /// All of it from the left: a peek has no middle.
    pub(crate) fn keep_left(&mut self) {
        let blocks = self.text.split("\n\n");
        let blocks: Vec<&str> = blocks.filter(|b| *b != CENTRED && *b != UP_TO).collect();
        self.text = blocks.join("\n\n");
        self.places.clear();
    }
}

/// `tex` without the spaces round it: one after a backslash is a sign.
pub(crate) fn trimmed(tex: &str) -> &str {
    let tex = tex.trim_start();
    let bare = tex.trim_end();
    let slashes = bare.bytes().rev().take_while(|b| *b == b'\\').count();
    let space = tex[bare.len()..].chars().next().map_or(0, char::len_utf8);
    match slashes % 2 {
        1 => &tex[..bare.len() + space],
        _ => bare,
    }
}

/// `text` without the guards that guard nothing: a mark beside a space or a
/// sign opens and closes by itself.
fn unguarded(text: &str) -> String {
    let marks = |c: &char| matches!(c, '*' | '~');
    let apart = |c: Option<char>| c.is_none_or(|c| c.is_whitespace() || c.is_ascii_punctuation());
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(GUARD) {
        let after = &rest[at + GUARD.len_utf8()..];
        out.push_str(&rest[..at]);
        let before = out.trim_end_matches(|c| marks(&c));
        let opens = before.len() < out.len();
        let closed = after.trim_start_matches(|c| marks(&c));
        let closes = closed.len() < after.len();
        let needed = match (opens, closes) {
            (true, false) => !apart(before.chars().next_back()),
            (false, true) => !apart(closed.chars().next()),
            _ => true,
        };
        if needed {
            out.push(GUARD);
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// A block of the page: a paragraph, or anything else — a list, a table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Block {
    pub text: String,
    /// Whether it is words alone, which may follow others in their line.
    pub words: bool,
    /// Where it is written, once that is known.
    pub place: Option<Place>,
    /// Where the files it is the first block of are taken in: the page's
    /// own first, then the one taken in there.
    pub taken: Vec<Place>,
}

impl Block {
    /// A paragraph of `words`, Markdown already; none for none.
    pub fn words(words: &str) -> Option<Block> {
        let mut words = words.trim_start_matches([' ', '\n']);
        loop {
            let shorter = words.trim_end_matches(' ');
            let shorter = shorter.strip_suffix("\\\n").unwrap_or(shorter);
            if shorter.len() == words.len() {
                break;
            }
            words = shorter;
        }
        (!words.is_empty()).then(|| Block {
            words: true,
            ..Block::other(begun(words))
        })
    }

    pub fn other(text: impl Into<String>) -> Block {
        Block {
            text: text.into(),
            words: false,
            place: None,
            taken: Vec::new(),
        }
    }

    pub fn heading(level: usize, words: &str) -> Option<Block> {
        let words = words.replace("\\\n", " ");
        (!words.trim().is_empty()).then(|| {
            Block::other(format!(
                "{} {}",
                "#".repeat(level.clamp(1, 6)),
                words.trim()
            ))
        })
    }
}

/// `blocks` are written at `line` of the file being read: the first of them
/// begins there, and so does each that says nothing of where it is. Those
/// of a file it takes in are where they are, the first of them taken in at
/// `line`.
pub(crate) fn written_at(blocks: &mut [Block], line: usize) {
    if line == 0 {
        return;
    }
    let text = |b: &&mut Block| b.words || (b.text != CENTRED && b.text != UP_TO);
    for (i, block) in blocks.iter_mut().filter(text).enumerate() {
        let here = Place { file: None, line };
        let own = block
            .place
            .as_ref()
            .is_none_or(|place| place.file.is_none());
        if own && (i == 0 || block.place.is_none()) {
            block.place = Some(here);
        } else if !own && i == 0 {
            match block.taken.first_mut().filter(|at| at.file.is_none()) {
                Some(at) => *at = here,
                None => block.taken.insert(0, here),
            }
        }
    }
}

/// `blocks` are of the file called `file`: none for the page's own.
pub(crate) fn are_of(blocks: &mut [Block], file: Option<&Arc<str>>) {
    for block in blocks {
        for place in block.taken.iter_mut().chain(&mut block.place) {
            if place.file.is_none() {
                place.file = file.cloned();
            }
        }
    }
}

/// Blocks one under another.
pub(crate) fn joined(blocks: &[Block]) -> String {
    let texts: Vec<&str> = blocks.iter().map(|b| b.text.as_str()).collect();
    texts.join("\n\n")
}

/// `blocks` after `head`, in its line where they begin with words.
pub(crate) fn headed(head: &str, mut blocks: Vec<Block>) -> Vec<Block> {
    match blocks.first_mut() {
        Some(first) if first.words => first.text = format!("{head} {}", first.text),
        _ => blocks.splice(0..0, Block::words(head)).for_each(drop),
    }
    blocks
}

/// What begins and ends blocks in the middle of a page.
const CENTRED: &str = "<div align=\"center\">";
const UP_TO: &str = "</div>";

/// `blocks`, each centred.
pub(crate) fn centred(blocks: Vec<Block>) -> Vec<Block> {
    if blocks.is_empty() {
        return blocks;
    }
    let mut out = vec![Block::other(CENTRED)];
    out.extend(
        blocks
            .into_iter()
            .filter(|b| b.words || (b.text != CENTRED && b.text != UP_TO)),
    );
    out.push(Block::other(UP_TO));
    out
}

/// A list of `items`, numbered from `first` or not.
pub(crate) fn list(items: Vec<Vec<Block>>, first: Option<usize>) -> Option<Block> {
    let mut out = String::new();
    for (i, item) in items.iter().filter(|item| !item.is_empty()).enumerate() {
        let mark = match first {
            Some(first) => format!("{}. ", first + i),
            None => "- ".to_string(),
        };
        let mut lines = joined(item);
        let inner = " ".repeat(mark.len());
        lines = lines
            .split('\n')
            .enumerate()
            .map(|(i, line)| match i == 0 || line.is_empty() {
                true => line.to_string(),
                false => format!("{inner}{line}"),
            })
            .collect::<Vec<_>>()
            .join("\n");
        if !out.is_empty() {
            out.push('\n');
        }
        let _ = write!(out, "{mark}{lines}");
    }
    (!out.is_empty()).then(|| Block::other(out))
}

/// `blocks` as a quotation.
pub(crate) fn quoted(blocks: &[Block]) -> Option<Block> {
    if blocks.is_empty() {
        return None;
    }
    let lines: Vec<String> = joined(blocks)
        .split('\n')
        .map(|line| format!("> {line}").trim_end().to_string())
        .collect();
    Some(Block::other(lines.join("\n")))
}

/// Code in a block of its own, in the language a fence names `language`.
pub(crate) fn listing(code: &str, language: &str) -> Option<Block> {
    let code = code.trim_matches('\n').trim_end();
    if code.trim().is_empty() {
        return None;
    }
    // Further in than it stands, by as much as all its lines are.
    let indent = code
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.len() - line.trim_start_matches(' ').len())
        .min()
        .unwrap_or(0);
    let lines: Vec<&str> = code
        .lines()
        .map(|line| line.get(indent..).unwrap_or(""))
        .collect();
    let longest = lines
        .iter()
        .map(|line| line.trim_start().chars().take_while(|c| *c == '`').count())
        .max()
        .unwrap_or(0);
    let fence = "`".repeat(longest.max(2) + 1);
    Some(Block::other(format!(
        "{fence}{language}\n{}\n{fence}",
        lines.join("\n")
    )))
}

/// How a table's column is set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    Left,
    Centre,
    Right,
}

/// A table; its first row heads it.
pub(crate) fn table(rows: &[Vec<String>], sides: &[Side]) -> Option<Block> {
    let wide = rows.iter().map(Vec::len).max()?;
    let written = |row: &[String]| {
        let mut line = String::from("|");
        for i in 0..wide {
            let cell = row.get(i).map_or("", |cell| cell.trim());
            let cell = cell.replace("\\\n", " ").replace('\n', " ");
            let _ = write!(line, " {cell} |");
        }
        line
    };
    let filled = rows.iter().flatten().any(|cell| !cell.trim().is_empty());
    if !filled {
        return None;
    }
    let mut lines = vec![written(&rows[0])];
    let rule: String = (0..wide)
        .map(|i| match sides.get(i).unwrap_or(&Side::Left) {
            Side::Left => " --- |",
            Side::Centre => " :-: |",
            Side::Right => " --: |",
        })
        .collect();
    lines.push(format!("|{rule}"));
    lines.extend(rows[1..].iter().map(|row| written(row)));
    Some(Block::other(lines.join("\n")))
}

/// The words a document writes by itself, at the head of what it numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Own {
    Figure,
    Table,
    Algorithm,
    Listing,
    Abstract,
    Proof,
    Works,
}

impl Own {
    /// As a document set in `language` has it.
    pub fn said(self, language: &str) -> &'static str {
        let at = ["en", "zh", "ja", "ko", "fr", "de", "es", "it", "pt", "ru"]
            .iter()
            .position(|known| *known == language)
            .unwrap_or(0);
        let words: [&'static str; 10] = match self {
            Own::Figure => [
                "Figure",
                "图",
                "図",
                "그림",
                "Figure",
                "Abbildung",
                "Figura",
                "Figura",
                "Figura",
                "Рис.",
            ],
            Own::Table => [
                "Table",
                "表",
                "表",
                "표",
                "Tableau",
                "Tabelle",
                "Cuadro",
                "Tabella",
                "Tabela",
                "Таблица",
            ],
            Own::Algorithm => [
                "Algorithm",
                "算法",
                "アルゴリズム",
                "알고리즘",
                "Algorithme",
                "Algorithmus",
                "Algoritmo",
                "Algoritmo",
                "Algoritmo",
                "Алгоритм",
            ],
            Own::Listing => [
                "Listing",
                "代码",
                "リスト",
                "코드",
                "Code",
                "Listing",
                "Código",
                "Listato",
                "Código",
                "Листинг",
            ],
            Own::Abstract => [
                "Abstract",
                "摘要",
                "概要",
                "요약",
                "Résumé",
                "Zusammenfassung",
                "Resumen",
                "Sommario",
                "Resumo",
                "Аннотация",
            ],
            Own::Proof => [
                "Proof",
                "证明",
                "証明",
                "증명",
                "Démonstration",
                "Beweis",
                "Demostración",
                "Dimostrazione",
                "Demonstração",
                "Доказательство",
            ],
            Own::Works => [
                "References",
                "参考文献",
                "参考文献",
                "참고문헌",
                "Références",
                "Literatur",
                "Referencias",
                "Riferimenti bibliografici",
                "Referências",
                "Список литературы",
            ],
        };
        words[at].trim_end_matches('.')
    }
}

/// The notes of a page, which stand under its text.
#[derive(Debug, Default)]
pub(crate) struct Notes(Vec<String>);

impl Notes {
    /// Keeps `note`: the number it has, raised.
    pub fn keep(&mut self, note: &str) -> String {
        self.0.push(note.replace("\\\n", " "));
        let number = self.0.len().to_string();
        number.chars().filter_map(crate::latex::raised).collect()
    }

    pub fn under(self, blocks: &mut Vec<Block>) {
        let items: Vec<Vec<Block>> = self
            .0
            .iter()
            .map(|note| Block::words(note).into_iter().collect())
            .collect();
        if let Some(list) = list(items, Some(1)) {
            blocks.extend([Block::other("***"), list]);
        }
    }
}

/// The works a page cites, in the order it does.
#[derive(Debug, Default)]
pub(crate) struct Cited(Vec<String>);

impl Cited {
    pub fn keep(&mut self, key: &str) {
        if !self.0.iter().any(|cited| cited == key) {
            self.0.push(key.to_string());
        }
    }

    /// Their list, as it stands at a document's end.
    pub fn listed(&self, around: &dyn Around, language: &str) -> Vec<Block> {
        let works: Vec<Block> = self
            .0
            .iter()
            .filter_map(|key| around.entry(key))
            .filter_map(|entry| {
                let block = Block::words(&entry.words)?;
                let place = Some(entry.place);
                Some(Block { place, ..block })
            })
            .collect();
        let heading = Block::heading(2, Own::Works.said(language)).filter(|_| !works.is_empty());
        heading.into_iter().chain(works).collect()
    }
}

/// What a reference writes before the name of what it leads to: `Theorem`,
/// `Figure`. `made` says what the project calls the statements of an
/// environment, by its name.
pub(crate) fn kind_word(
    label: &str,
    leads: Option<&Leads>,
    language: &str,
    made: impl Fn(&str) -> Option<String>,
) -> Option<String> {
    use super::kind;
    // (Where it is not known, the label may say it.)
    let what = leads
        .and_then(|leads| leads.what)
        .or_else(|| said_by(label));
    let own = match what {
        Some(kind::FIGURE) => Some(Own::Figure),
        Some(kind::TABLE) => Some(Own::Table),
        Some(kind::ALGORITHM) => Some(Own::Algorithm),
        Some(kind::LISTING) => Some(Own::Listing),
        _ => None,
    };
    if let Some(own) = own {
        return Some(own.said(language).to_string());
    }
    // A lemma is told by its label alone, `lem:bound`, whatever the kind of
    // what it is on.
    if let Some((before, _)) = label.split_once(':')
        && let Some(word) = made(before)
    {
        return Some(word);
    }
    let word = super::word(what?);
    let mut letters = word.chars();
    let first = letters.next()?;
    (language == "en").then(|| first.to_uppercase().chain(letters).collect())
}

/// Whether `label` says it is on an item of a list, or a line of code: not
/// on the passage it stands in, whose name is not the item's.
pub fn is_on_an_item(label: &str) -> bool {
    let (of, _) = label
        .split_once([':', '-', '_', '.'])
        .unwrap_or(("", label));
    let of = of.trim_end_matches(|c: char| c.is_ascii_digit());
    matches!(
        of.to_ascii_lowercase().as_str(),
        "item" | "itm" | "it" | "items" | "enum" | "enu" | "li" | "line" | "ln" | "step" | "cond"
    )
}

/// What `label` says by how it begins that it is on: a figure, for
/// `fig:parts` and `fig-parts`.
fn said_by(label: &str) -> Option<&'static str> {
    let (of, name) = label.split_once([':', '-', '_', '.'])?;
    (!name.trim().is_empty()).then(|| on_by(of))?
}

/// What the labels begun `of` are on: a figure, for `fig`.
fn on_by(of: &str) -> Option<&'static str> {
    use super::kind;
    Some(match of.to_ascii_lowercase().as_str() {
        "fig" | "figure" => kind::FIGURE,
        "tab" | "tbl" | "table" => kind::TABLE,
        "lst" | "listing" => kind::LISTING,
        "alg" | "algo" | "algorithm" => kind::ALGORITHM,
        "eq" | "eqn" | "equation" => kind::EQUATION,
        "sec" | "ssec" | "subsec" | "section" | "subsection" | "ch" | "cha" | "chap"
        | "chapter" | "part" | "app" | "appendix" => kind::HEADING,
        _ => return None,
    })
}

/// Whether `label`, on a section, says it is on something else in it: a
/// figure that a function of the document's own makes.
pub fn is_on_a_part(label: &str) -> bool {
    said_by(label).is_some_and(|of| of != super::kind::HEADING)
}

/// Whether `label` is made as the keys of cited works are, with the year of
/// the work in it: `knuth84`, `Streicher93a`, `capmany_programmable_2016`.
pub fn is_a_works(label: &str) -> bool {
    let of = label.split([':', '-', '_', '.']).next().unwrap_or(label);
    let of = of.trim_end_matches(|c: char| c.is_ascii_digit());
    if on_by(of).is_some() || statement_word(of).is_some() {
        return false;
    }
    let numbers = label.split(|c: char| !c.is_ascii_digit());
    let year = |n: &str| n.len() == 4 && (n.starts_with("19") || n.starts_with("20"));
    if label.contains("nodate") || numbers.into_iter().any(year) {
        return true;
    }
    let key = label
        .strip_suffix(|c: char| c.is_ascii_lowercase())
        .unwrap_or(label);
    let name = key.trim_end_matches(|c: char| c.is_ascii_digit());
    let letters = name.chars().rev().take_while(|c| c.is_alphabetic());
    key.len() - name.len() == 2 && letters.count() >= 3
}

/// A label as words, where nothing is known of what it is on:
/// `thm:main-bound` as `main bound`, `fig_parts` as `parts`.
pub fn own_words(label: &str) -> String {
    let name = label.rsplit(':').next().unwrap_or(label);
    let name = if name.trim().is_empty() { label } else { name };
    let name = match said_by(name) {
        Some(_) => name
            .split_once(['-', '_', '.'])
            .map_or(name, |(_, rest)| rest),
        None => name,
    };
    name.replace(['_', '-'], " ").trim().to_string()
}

/// What the statements of an environment, or a function, called `name` are
/// headed by, where the project does not say: `Lemma` for `lem`, and for a
/// `mylemma` too.
pub(crate) fn statement_word(name: &str) -> Option<String> {
    let (_, name) = crate::latex::statement_name(name)?;
    let whole = match name {
        "thm" | "theo" | "thrm" | "maintheorem" | "mainthm" => "Theorem",
        "lem" | "lemm" => "Lemma",
        "prop" | "propn" | "prp" => "Proposition",
        "cor" | "coro" | "corol" | "crl" => "Corollary",
        "conj" | "cnj" => "Conjecture",
        "clm" => "Claim",
        "fct" => "Fact",
        "obs" => "Observation",
        "def" | "defn" | "defi" | "dfn" | "df" | "defin" => "Definition",
        "notn" | "nota" => "Notation",
        "conv" => "Convention",
        "constr" => "Construction",
        "rem" | "rmk" | "rk" | "remk" => "Remark",
        "ex" | "eg" | "exa" | "exam" | "exmp" | "exmpl" | "expl" => "Example",
        "cexample" | "cex" => "Counterexample",
        "exer" | "exr" | "exc" | "exo" | "xca" => "Exercise",
        "prob" | "prb" | "pbm" | "probd" => "Problem",
        "ques" | "qst" => "Question",
        "asm" | "assum" | "ass" | "assump" | "asmp" => "Assumption",
        "ax" | "axm" => "Axiom",
        "hyp" | "hypo" => "Hypothesis",
        "cond" => "Condition",
        "sol" | "soln" => "Solution",
        "ans" => "Answer",
        name => {
            let mut letters = name.chars();
            let first = letters.next()?;
            return Some(first.to_uppercase().chain(letters).collect());
        }
    };
    Some(whole.to_string())
}

/// Words being written, as Markdown.
#[derive(Debug, Default)]
pub(crate) struct Words {
    pub text: String,
}

impl Words {
    /// `text` as it reads: its spaces one each, and none of it Markdown.
    pub fn say(&mut self, text: &str) {
        for c in text.chars() {
            match c {
                ' ' | '\n' | '\t' | '\r' => self.space(),
                _ => {
                    // No space stands between two words of a script that has
                    // none: a line of Chinese goes on in the next.
                    if is_unspaced(c)
                        && let Some(before) = self.text.strip_suffix(' ')
                        && before.ends_with(is_unspaced)
                    {
                        self.text.pop();
                    }
                    escape(c, &mut self.text);
                }
            }
        }
    }

    pub fn space(&mut self) {
        if !self.text.is_empty() && !self.text.ends_with([' ', '\n']) {
            self.text.push(' ');
        }
    }

    /// `markdown`, as it is.
    pub fn put(&mut self, markdown: &str) {
        self.text.push_str(markdown);
    }

    /// A line's end in a paragraph.
    pub fn line_break(&mut self) {
        let long = self.text.trim_end_matches(' ').len();
        self.text.truncate(long);
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.text.push_str("\\\n");
        }
    }

    /// `inner`, Markdown itself, between two of `mark`: bold, struck out.
    pub fn styled(&mut self, mark: &str, inner: &str) {
        let core = inner.trim_matches([' ', '\n']);
        if inner.starts_with([' ', '\n']) {
            self.space();
        }
        if core.is_empty() {
            return;
        }
        if self.text.ends_with(['*', '~']) {
            self.text.push(GUARD);
        }
        self.text.push_str(mark);
        if !core.starts_with(is_letter) {
            self.text.push(GUARD);
        }
        // (A paragraph's end ends what is marked in it.)
        self.text.push_str(core);
        if !core.ends_with(is_letter) {
            self.text.push(GUARD);
        }
        self.text.push_str(mark);
        if inner.ends_with([' ', '\n']) {
            self.space();
        }
    }

    /// Words that lead to `url`.
    pub fn link(&mut self, words: &str, url: &str) {
        let words = words.trim();
        if words.is_empty() || url.contains(['<', '>', '\n']) {
            return self.text.push_str(words);
        }
        let _ = write!(self.text, "[{words}](<{url}>)");
    }

    pub fn leads(&mut self, to: &Leads) {
        self.link(&said(&to.words), &to.url);
    }

    pub fn code(&mut self, text: &str) {
        if !text.trim().is_empty() {
            self.text.push_str(&code(text));
        }
    }
}

/// Whether `c` is of a script written without spaces: Chinese and
/// Japanese, with their signs.
fn is_unspaced(c: char) -> bool {
    matches!(u32::from(c),
        0x2E80..=0x2FDF | 0x3001..=0x30FF | 0x31F0..=0x31FF | 0x3400..=0x4DBF
        | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0xFF01..=0xFF60 | 0x20000..=0x3FFFF)
}

/// A letter to Markdown, of a word or a formula's: no mark, no sign and no
/// space.
fn is_letter(c: char) -> bool {
    c.is_alphanumeric() || u32::from(c) >= FIRST
}

/// `text` as Markdown that reads as it.
pub(crate) fn said(text: &str) -> String {
    let mut words = Words::default();
    words.say(text);
    words.text
}

/// Code in a line.
pub(crate) fn code(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let marks = "`".repeat(longest + 1);
    match longest {
        0 => format!("{marks}{text}{marks}"),
        _ => format!("{marks} {text} {marks}"),
    }
}

/// `c`, where Markdown would read it as a mark, so that it reads as itself.
/// (A bracket by its number: after a backslash it opens a formula.)
fn escape(c: char, out: &mut String) {
    match c {
        '\\' | '*' | '_' | '`' | '~' | '|' | '#' | '$' | '!' => {
            out.push('\\');
            out.push(c);
        }
        '[' => out.push_str("&#91;"),
        ']' => out.push_str("&#93;"),
        '<' => out.push_str("&lt;"),
        '>' => out.push_str("&gt;"),
        '&' => out.push_str("&amp;"),
        c => out.push(c),
    }
}

/// A paragraph whose lines begin with nothing Markdown takes for a list's
/// mark or a rule: `- a`, `1. a`.
fn begun(words: &str) -> String {
    let line = |line: &str| -> String {
        let digits = line.chars().take_while(char::is_ascii_digit).count();
        let after = &line[digits..];
        let ended = |rest: &str| rest.is_empty() || rest.starts_with(' ');
        if line.starts_with(['-', '+', '=']) {
            format!("\\{line}")
        } else if digits > 0 && after.starts_with(['.', ')']) && ended(&after[1..]) {
            format!("{}\\{after}", &line[..digits])
        } else {
            line.to_string()
        }
    };
    words.split('\n').map(line).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_read_as_they_are_written() {
        let mut words = Words::default();
        words.say("a_b * [c] <d> $5 & #1\n  `e` | f!");
        assert_eq!(
            words.text,
            r"a\_b \* &#91;c&#93; &lt;d&gt; \$5 &amp; \#1 \`e\` \| f\!"
        );
        assert_eq!(Block::words("- no list").unwrap().text, "\\- no list");
        assert_eq!(Block::words("1. no list").unwrap().text, "1\\. no list");
        assert_eq!(Block::words("2024 was").unwrap().text, "2024 was");
        assert_eq!(Block::words("9.8 m").unwrap().text, "9.8 m");
        assert_eq!(code("a`b"), "`` a`b ``");
        assert_eq!(said("一行\n接着 and\n另一"), "一行接着 and 另一");
        assert_eq!(Block::words("a\\\n \\\n").unwrap().text, "a");
    }

    #[test]
    fn a_mark_is_kept_apart_from_signs_and_marks() {
        let mut words = Words::default();
        words.say("so");
        words.styled("**", "(a)");
        words.styled("**", "b ");
        words.say("c");
        assert_eq!(words.text, "so**\u{200B}(a)\u{200B}**\u{200B}**b** c");
    }

    #[test]
    fn a_guard_stays_where_it_is_needed() {
        let g = GUARD;
        assert_eq!(unguarded(&format!("**a.{g}** b")), "**a.** b");
        assert_eq!(unguarded(&format!("**a.{g}**b")), format!("**a.{g}**b"));
        assert_eq!(unguarded(&format!("a **{g}(b)**")), "a **(b)**");
        assert_eq!(unguarded(&format!("a**{g}(b)**")), format!("a**{g}(b)**"));
        assert_eq!(unguarded(&format!("*a*{g}**b**")), format!("*a*{g}**b**"));
    }

    #[test]
    fn a_list_holds_the_blocks_of_its_items() {
        let words = |text: &str| Block::words(text).unwrap();
        let inner = list(vec![vec![words("x")], vec![words("y")]], None).unwrap();
        let outer = list(
            vec![vec![words("a"), inner], vec![], vec![words("b")]],
            Some(1),
        );
        assert_eq!(outer.unwrap().text, "1. a\n\n   - x\n   - y\n2. b");
    }

    #[test]
    fn a_formula_is_one_letter_of_the_text() {
        let mut page = Page::default();
        let letter = page.formula(" x^2 ", true);
        assert_eq!(letter.chars().count(), 1);
        assert_eq!(page.formula("  ", true), "");
        page.set(&[Block::words(&format!("so {letter} is")).unwrap()]);
        assert_eq!(page.with(|f| format!("${}$", f.tex)), "so $x^2$ is");
    }

    /// The first block of a file taken in is where the file is, and at the
    /// line of each file on the way that takes it in: the outermost of what
    /// is round that line there, as any block's.
    #[test]
    fn a_file_is_at_the_line_that_takes_it_in() {
        let mut blocks = vec![Block::other("# One"), Block::other("Words.")];
        written_at(&mut blocks[..1], 1);
        written_at(&mut blocks[1..], 3);
        are_of(&mut blocks, Some(&"section.tex".into()));
        // In an environment of a file that is taken in itself.
        written_at(&mut blocks, 8);
        written_at(&mut blocks, 7);
        are_of(&mut blocks, Some(&"chapter.tex".into()));
        written_at(&mut blocks, 20);
        let mut page = Page::default();
        page.set(&blocks);
        let (text, places) = page.laid(|_| String::new());
        let said = |(at, place): &(usize, Place)| {
            let file = place.file.as_deref().unwrap_or("its own");
            format!("{}: {file} {}", &text[*at..*at + 3], place.line)
        };
        let said: Vec<String> = places.iter().map(said).collect();
        assert_eq!(
            said,
            [
                "# O: its own 20",
                "# O: chapter.tex 7",
                "# O: section.tex 1",
                "Wor: section.tex 3",
            ]
        );
    }
}
