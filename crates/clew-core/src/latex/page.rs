//! A LaTeX document as a page to read ([`crate::passages::page`]).
//!
//! Read off the same pieces the outline is ([`Reading`]), with the
//! project's own commands put in the place of their uses first
//! ([`Commands::expand`]). What TeX alone can do — a drawing, a box's
//! measures — is left out, and the text it holds is not: a command this
//! does not know says what it is given.

use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use super::expand::{Commands, Expanded};
use super::outline::{BIBLIOGRAPHY, PERHAPS, VERBATIM, is_label, loaded, title_given};
use super::read::{self, Environment, Group, Piece, Reading};
use crate::highlight::{self, Lang};
use crate::passages::page::{
    Around, Block, Cited, Much, Notes, Own, Page, Side, Taken, Words, are_of, centred, headed,
    list, listing, quoted, said, statement_word, table, written_at,
};

mod proofs;
mod words;

/// `source` as a page; `commands` are its project's, `around` the rest of it.
pub fn page(source: &str, commands: &Commands, around: &dyn Around, much: Much) -> Page {
    let mut writer = Writer {
        page: Page::default(),
        commands,
        around,
        much,
        long: 0,
        title: String::new(),
        authors: String::new(),
        date: String::new(),
        lead: (String::new(), 0),
        notes: Notes::default(),
        cited: Cited::default(),
        float: None,
        files: 0,
        within: 0,
        from: None,
    };
    let mut blocks = writer.file(source);
    writer.notes.under(&mut blocks);
    let mut page = writer.page;
    page.set(&blocks);
    page
}

/// How deep blocks are followed in each other, and files in files.
const DEEPEST: usize = 24;

/// How many files a page takes in at most.
const MOST_FILES: usize = 400;

/// The sign a proof ends with.
const QED: &str = "□";

/// A file being read.
struct File<'a> {
    r: Reading<'a>,
    /// What it loads, by the token of the command that does.
    loaded: HashMap<usize, String>,
    /// Where its listings of a language Clew knows are, in bytes.
    code: Vec<(Range<usize>, Lang)>,
    /// Each formula's last token, by its first.
    formulas: HashMap<usize, usize>,
    /// Each environment's place among them, by the token that begins it.
    environments: HashMap<usize, usize>,
    expanded: &'a Expanded,
}

impl<'a> File<'a> {
    fn new(expanded: &'a Expanded) -> File<'a> {
        let r = Reading::new(&expanded.text);
        File {
            expanded,
            loaded: loaded(&r).into_iter().map(|l| (l.at, l.module)).collect(),
            code: super::shade::code_in(&r),
            formulas: r.formulas.iter().map(|f| (f.open, f.close)).collect(),
            environments: (0..)
                .zip(&r.environments)
                .map(|(i, e)| (e.begin, i))
                .collect(),
            r,
        }
    }

    /// The environment that begins at token `at`.
    fn begun(&self, at: usize) -> Option<&Environment> {
        self.r.environments.get(*self.environments.get(&at)?)
    }

    /// The line the source has the first word from token `at` on at.
    fn line(&self, at: usize) -> usize {
        let first = self.r.tokens[at.min(self.r.tokens.len())..]
            .iter()
            .find_map(|token| {
                let text = &self.r.source[token.start..token.end];
                let solid = text.find(|c: char| !c.is_whitespace());
                solid
                    .filter(|_| token.piece != Piece::Comment)
                    .map(|i| token.start + i)
            });
        first.map_or(0, |at| self.expanded.line(at))
    }
}

/// Whether the command `name` begins a file that is a document.
fn begins_one(name: &str) -> bool {
    matches!(name, "documentclass" | "documentstyle" | "RequirePackage")
}

/// The tokens between a group's two ends.
fn inside(group: Group) -> Range<usize> {
    group.open + 1..group.close
}

struct Writer<'w> {
    page: Page,
    commands: &'w Commands,
    around: &'w dyn Around,
    much: Much,
    /// How many letters are written.
    long: usize,
    /// What `\title`, `\author` and `\date` say.
    title: String,
    authors: String,
    date: String,
    /// What begins the next paragraph's first line, a `\paragraph`'s title,
    /// and the line it is at.
    lead: (String, usize),
    /// Its footnotes, and the works it cites, in their order.
    notes: Notes,
    cited: Cited,
    /// What a caption read now is of, as it is headed: nothing for a part
    /// of a figure.
    float: Option<&'static str>,
    files: usize,
    /// How many files the one read is in, and what it is called: nothing,
    /// the page's own.
    within: usize,
    from: Option<Arc<str>>,
}

/// What is no more of the paragraph before it.
enum Part {
    /// Its end, and nothing else. (Each with the token after it.)
    End(usize),
    /// A formula on its own, by the tokens between its signs.
    Formula(Range<usize>, usize),
    /// A derivation that begins here, and the end of what it may be in.
    Derivation(Range<usize>),
    /// An environment, by its place.
    Environment(usize),
    Heading(u8, Group),
    /// The title, where it is made.
    Title(usize),
    Caption(Group, usize),
    /// A part of a figure, and its caption.
    Sub(Option<Group>, Group),
    /// A file it takes in, as it is named.
    File(String, usize),
    /// The works it cites, listed.
    Works(usize),
    /// A box, or any command given more than words: what it holds.
    Inside(Range<usize>, usize),
}

impl Writer<'_> {
    fn full(&self) -> bool {
        matches!(self.much, Much::Letters(most) if self.long >= most)
    }

    /// A word LaTeX itself writes, in the document's language.
    fn own(&self, word: Own) -> &'static str {
        word.said(self.commands.language())
    }

    /// The page of a file, or of a piece of one.
    fn file(&mut self, source: &str) -> Vec<Block> {
        self.files += 1;
        let expanded = without_overlays(self.commands.expanded(source));
        let file = File::new(&expanded);
        self.title_page(&file);
        // (One in another is an example of a document, shown in this one.)
        let first = file.r.environments.first();
        let document = file
            .r
            .environments
            .iter()
            .find(|e| file.r.name(e) == "document")
            .filter(|e| {
                let within = |o: &Environment| o.body <= e.begin && o.end >= e.after;
                !file.r.environments.iter().any(within)
                    && (first == Some(*e) || (0..e.begin).any(|t| begins_one(file.r.command(t))))
            });
        let body = document.map_or(0..file.r.tokens.len(), |e| e.body..e.end);
        self.blocks(&file, body, 0)
    }

    /// Keeps what the title page says, for where it is made.
    fn title_page(&mut self, f: &File) {
        for at in 0..f.r.tokens.len() {
            let name = f.r.command(at);
            if !matches!(name, "title" | "icmltitle" | "author" | "date") {
                continue;
            }
            let mut arguments = f.r.arguments(at);
            arguments.option();
            let Some(group) = arguments.group() else {
                continue;
            };
            let words = self.words(f, inside(group));
            match name {
                "date" => self.date = words,
                "author" if self.authors.is_empty() => self.authors = words,
                "author" => self.authors = format!("{}, {words}", self.authors),
                _ => self.title = words,
            }
        }
    }

    fn titled(&mut self) -> Vec<Block> {
        let mut out = Vec::new();
        out.extend(Block::heading(1, &std::mem::take(&mut self.title)));
        out.extend(Block::words(&std::mem::take(&mut self.authors)));
        out.extend(Block::words(&std::mem::take(&mut self.date)));
        centred(out)
    }

    fn blocks(&mut self, f: &File, range: Range<usize>, depth: usize) -> Vec<Block> {
        let mut out: Vec<Block> = Vec::new();
        if depth > DEEPEST {
            return out;
        }
        let (mut at, mut from) = (range.start, range.start);
        while at < range.end && !self.full() {
            let Some(part) = part(f, at, range.end) else {
                at = past(&f.r, at, range.end);
                continue;
            };
            self.paragraph(f, from..at, &mut out);
            if !matches!(part, Part::End(_)) {
                self.lead_alone(&mut out);
            }
            let (before, line) = (out.len(), f.line(at));
            at = self.part(f, part, depth, &mut out).max(at + 1);
            written_at(&mut out[before..], line);
            from = at;
        }
        if !self.full() {
            self.paragraph(f, from..range.end.max(from), &mut out);
        }
        self.lead_alone(&mut out);
        out
    }

    fn paragraph(&mut self, f: &File, range: Range<usize>, out: &mut Vec<Block>) {
        let mut line = f.line(range.start);
        let words = self.words(f, range);
        let Some(block) = Block::words(&words) else {
            return;
        };
        self.long += words.chars().count();
        let mut blocks = vec![block];
        let (lead, at) = std::mem::take(&mut self.lead);
        if !lead.is_empty() {
            blocks = headed(&lead, blocks);
            line = at;
        }
        written_at(&mut blocks, line);
        out.append(&mut blocks);
    }

    /// A title no paragraph follows is one by itself.
    fn lead_alone(&mut self, out: &mut Vec<Block>) {
        let (lead, line) = std::mem::take(&mut self.lead);
        let before = out.len();
        out.extend(Block::words(&lead));
        written_at(&mut out[before..], line);
    }

    /// Writes `part`; the token after it.
    fn part(&mut self, f: &File, part: Part, depth: usize, out: &mut Vec<Block>) -> usize {
        match part {
            Part::End(after) => after,
            Part::Formula(tokens, after) => {
                // (A table in a formula's place is one.)
                let solid = |&t: &usize| {
                    f.r.tokens[t].piece != Piece::Comment && !f.r.text(t).trim().is_empty()
                };
                let last = tokens.clone().rev().find(solid);
                let table = tokens
                    .clone()
                    .find(solid)
                    .and_then(|first| f.begun(first))
                    .filter(|e| f.r.name(e).starts_with("tabular") && last < Some(e.after));
                match table {
                    Some(table) => out.extend(self.environment(f, table, depth + 1)),
                    None => out.extend(self.formula(f, tokens)),
                }
                after
            }
            Part::Derivation(tokens) => match self.derivation(f, tokens.start, tokens.end) {
                Some((tex, after)) => {
                    out.extend(Block::words(&self.page.formula(&tex, false)));
                    after
                }
                None => given_end(&f.r, tokens.start),
            },
            Part::Environment(place) => {
                let environment = &f.r.environments[place];
                let blocks = self.environment(f, environment, depth + 1);
                out.extend(blocks);
                environment.after
            }
            Part::Heading(level, title) => {
                let words = self.words(f, inside(title));
                self.long += words.chars().count();
                if level >= 5 {
                    let said = words.trim().trim_end_matches(['.', ':']);
                    let mut lead = Words::default();
                    if !said.is_empty() {
                        lead.styled("**", &format!("{said}."));
                    }
                    self.lead = (lead.text, f.line(title.open));
                } else {
                    out.extend(Block::heading(usize::from(level.max(1)), &words));
                }
                title.close + 1
            }
            Part::Title(after) => {
                out.extend(self.titled());
                after
            }
            Part::Caption(words, after) => {
                let words = self.words(f, inside(words));
                out.extend(self.caption(&words));
                after
            }
            Part::Sub(caption, held) => {
                let before = self.float.replace("");
                out.extend(self.blocks(f, inside(held), depth + 1));
                if let Some(caption) = caption {
                    let words = self.words(f, inside(caption));
                    out.extend(self.caption(&words));
                }
                self.float = before;
                held.close + 1
            }
            Part::File(module, after) => {
                out.extend(self.taken(&module));
                after
            }
            Part::Works(after) => {
                out.extend(self.cited.listed(self.around, self.commands.language()));
                after
            }
            Part::Inside(tokens, after) => {
                out.extend(self.blocks(f, tokens, depth + 1));
                after
            }
        }
    }

    fn caption(&mut self, words: &str) -> Option<Block> {
        self.long += words.chars().count();
        let mut out = Words::default();
        if let Some(word) = self.float.filter(|word| !word.is_empty()) {
            out.styled("**", &format!("{word}."));
            out.space();
        }
        out.put(words.trim());
        Block::words(&out.text)
    }

    /// A file it takes in: its own page in the place of its name, or the way
    /// to it.
    fn taken(&mut self, module: &str) -> Vec<Block> {
        if self.files >= MOST_FILES || self.within >= DEEPEST {
            return Vec::new();
        }
        match self.around.file(module, self.from.as_deref()) {
            Some(Taken::Text { text, file }) => match module.strip_prefix(VERBATIM) {
                Some(name) => {
                    let language = highlight::detect(Path::new(name)).unwrap_or("");
                    listing(&text, language).into_iter().collect()
                }
                None => {
                    self.within += 1;
                    let from = self.from.replace(file.clone());
                    let mut blocks = self.file(&text);
                    self.from = from;
                    self.within -= 1;
                    are_of(&mut blocks, Some(&file));
                    blocks
                }
            },
            Some(Taken::Link(leads)) => {
                let mut words = Words::default();
                words.leads(&leads);
                Block::words(&words.text).into_iter().collect()
            }
            None => Vec::new(),
        }
    }

    fn environment(&mut self, f: &File, e: &Environment, depth: usize) -> Vec<Block> {
        let r = &f.r;
        let name = r.name(e);
        let bare = name.trim_end_matches('*');
        if read::is_math(bare) {
            return self.formula(f, e.begin..e.after);
        }
        if let Some(raw) = taken_as_written(r, e) {
            if RUN.contains(&bare) {
                return Vec::new();
            }
            let bytes = r.tokens[raw].start..r.tokens[raw].end;
            let language = f
                .code
                .iter()
                .find(|(code, _)| code.start == bytes.start)
                .map_or("", |(_, language)| language.key());
            // (What is left of the line that begins it is no line of it.)
            let code = &r.source[bytes];
            let code = match code.split_once('\n') {
                Some((first, rest)) if first.trim().is_empty() => rest,
                _ => code,
            };
            self.long += code.len();
            return listing(code, language).into_iter().collect();
        }
        // What it is given, after its name.
        let mut given = r.arguments(e.body.saturating_sub(1));
        match bare {
            "abstract" | "onecolabstract" => {
                let mut out: Vec<Block> = Block::heading(3, self.own(Own::Abstract))
                    .into_iter()
                    .collect();
                out.extend(self.blocks(f, e.body..e.end, depth));
                out
            }
            "itemize" | "compactitem" | "asparaitem" | "inparaitem" | "itemize1" | "tablenotes" => {
                self.list(f, e.body..e.end, None, depth)
            }
            "enumerate" | "compactenum" | "asparaenum" | "inparaenum" | "steps" | "questions"
            | "parts" | "subparts" => {
                let first = given
                    .option()
                    .and_then(|g| read::option_value(r, g, &["start"]))
                    .and_then(|value| r.source[value].trim().parse().ok());
                self.list(f, e.body..e.end, Some(first.unwrap_or(1)), depth)
            }
            "description" | "compactdesc" | "asparadesc" | "labeling" => {
                self.list(f, e.body..e.end, None, depth)
            }
            "thebibliography" => {
                let mut out: Vec<Block> = Block::heading(2, self.own(Own::Works))
                    .into_iter()
                    .collect();
                for (_, work) in items(f, e.body..e.end) {
                    let line = f.line(work.start.saturating_sub(1));
                    let mut blocks = self.blocks(f, work, depth);
                    written_at(&mut blocks, line);
                    out.append(&mut blocks);
                }
                out
            }
            "quote" | "quotation" | "displayquote" | "displaycquote" | "verse" => {
                quoted(&self.blocks(f, e.body..e.end, depth))
                    .into_iter()
                    .collect()
            }
            "center" => centred(self.blocks(f, e.body..e.end, depth)),
            "prooftree" | "prooftree*" => {
                let tex = self.derivation(f, e.body, e.end).map(|(tex, _)| tex);
                let letter = self.page.formula(&tex.unwrap_or_default(), false);
                Block::words(&letter).into_iter().collect()
            }
            "tabular" | "tabularx" | "tabulary" | "xltabular" | "longtable" | "supertabular"
            | "tblr" | "longtblr" | "talltblr" | "NiceTabular" | "tabu" | "longtabu" => {
                self.tabular(f, e).into_iter().collect()
            }
            "algorithmic" | "algpseudocode" => {
                given.option();
                self.algorithm(f, given.at..e.end)
            }
            "frame" => {
                given.option();
                let titled = (e.body..e.end).any(|t| r.command(t) == "frametitle");
                let title = given.short().filter(|_| !titled);
                let from = title.map_or(e.body, |title| title.close + 1);
                let mut out = Vec::new();
                if let Some(title) = title {
                    let words = self.words(f, inside(title));
                    out.extend(Block::heading(3, &words));
                }
                out.extend(self.blocks(f, from..e.end, depth));
                out
            }
            "block" | "alertblock" | "exampleblock" => {
                let title = given.short();
                let from = title.map_or(e.body, |title| title.close + 1);
                let mut head = Words::default();
                if let Some(title) = title {
                    let words = self.words(f, inside(title));
                    head.styled("**", &words);
                }
                let mut out: Vec<Block> = Block::words(&head.text).into_iter().collect();
                out.extend(self.blocks(f, from..e.end, depth));
                out
            }
            _ if DRAWN.contains(&bare) => {
                // (One drawn over the page points at what is in it.)
                if given
                    .option()
                    .is_some_and(|g| proofs::over_the_page(r.inside(g)))
                {
                    return Vec::new();
                }
                let name = if bare == "tikzcd" || bare.contains("tikz") || bare == "axis" {
                    "TikZ"
                } else {
                    bare
                };
                let mut words = Words::default();
                words.styled("*", &said(name));
                centred(Block::words(&words.text).into_iter().collect())
            }
            _ => match float(bare) {
                Some(word) => self.figure(f, e, word, depth),
                None => self.statement(f, e, depth),
            },
        }
    }

    /// A figure, a table, an algorithm: what it holds, and its caption.
    fn figure(&mut self, f: &File, e: &Environment, word: Own, depth: usize) -> Vec<Block> {
        let r = &f.r;
        let name = r.name(e);
        let mut given = r.arguments(e.body.saturating_sub(1));
        while given.option().is_some() {}
        if name.starts_with("wrap") || name == "floatingfigure" {
            given.short();
            given.option();
            given.short();
        }
        let body = given.at..e.end;
        let own = self.own(word);
        let before = self.float.replace(own);
        let lines = word == Own::Algorithm
            && body
                .clone()
                .any(|t| matches!(r.command(t), ";" | "KwIn" | "KwData" | "SetAlgoLined"));
        let out = if lines {
            // (Its lines are written by commands of their own, its caption
            // anywhere among them.)
            let caption = body
                .clone()
                .find(|&t| r.command(t) == "caption")
                .and_then(|t| captioned(r, t));
            let mut out = Vec::new();
            if let Some((words, _)) = caption {
                let words = self.words(f, inside(words));
                out.extend(self.caption(&words));
            }
            out.extend(self.algorithm(f, body));
            out
        } else {
            self.blocks(f, body, depth)
        };
        self.float = before;
        match word {
            Own::Algorithm | Own::Listing => out,
            _ => centred(out),
        }
    }

    /// A theorem, a proof, or an environment with nothing of its own to
    /// say: what it holds.
    fn statement(&mut self, f: &File, e: &Environment, depth: usize) -> Vec<Block> {
        let r = &f.r;
        let mut name = r.name(e);
        let mut given = r.arguments(e.body.saturating_sub(1));
        let mut title = None;
        if matches!(name, "restatable" | "restatable*") {
            title = given.option();
            if let Some(of) = given.short() {
                name = r.inside(of).trim();
            }
            given.short();
        }
        let bare = name.trim_end_matches('*');
        let proof = matches!(bare, "proof" | "proof*" | "pf");
        let word = match proof {
            true => Some(self.own(Own::Proof).to_string()),
            false => self
                .commands
                .title(name)
                .or_else(|| self.commands.title(bare))
                .map(str::to_string)
                .or_else(|| statement_word(bare)),
        };
        let Some(word) = word else {
            // Past what it is given to look by.
            while given.option().is_some() {}
            let taken = match bare {
                "minipage" | "multicols" | "column" | "subfigure" | "subtable"
                | "subcaptionblock" | "adjustbox" | "spacing" | "otherlanguage" | "turn"
                | "rotate" => 1,
                "adjustwidth" | "CJK" => 2,
                _ => self.commands.taken(name),
            };
            for _ in 0..taken {
                if given.short().is_none() {
                    break;
                }
            }
            let before = self.float;
            if matches!(bare, "subfigure" | "subtable" | "subcaptionblock") {
                self.float = Some("");
            }
            let body = given.at..e.end;
            let out = match items(f, body.clone()).is_empty() {
                true => self.blocks(f, body, depth),
                false => self.list(f, body, None, depth),
            };
            self.float = before;
            return out;
        };
        let title = title.or_else(|| given.option());
        let title = title.map(|title| self.words(f, inside(title)));
        let mut head = Words::default();
        match title
            .as_deref()
            .map(str::trim)
            .filter(|title| !title.is_empty())
        {
            // `\begin{proof}[Proof of Theorem 2]` is headed by that alone.
            Some(title) if proof => head.styled("*", &format!("{}.", title.trim_end_matches('.'))),
            Some(title) => head.styled("**", &format!("{} ({title}).", said(&word))),
            None => head.styled(if proof { "*" } else { "**" }, &format!("{}.", said(&word))),
        }
        self.long += head.text.chars().count();
        let mut out = headed(&head.text, self.blocks(f, given.at..e.end, depth));
        if proof && !self.full() {
            match out.last_mut() {
                Some(last) if last.text.ends_with(QED) => {}
                Some(last) if last.words => last.text.push_str(&format!(" {QED}")),
                _ => out.extend(Block::words(QED)),
            }
        }
        out
    }

    fn list(
        &mut self,
        f: &File,
        body: Range<usize>,
        first: Option<usize>,
        depth: usize,
    ) -> Vec<Block> {
        let mut out = Vec::new();
        let mut first = first;
        for (mark, item) in items(f, body) {
            if self.full() {
                break;
            }
            let mark = mark.map_or(String::new(), |mark| self.words(f, inside(mark)));
            // (Another dot, a dash: how it looks, and nothing it says.)
            let says = mark.chars().any(char::is_alphanumeric);
            // One that names its items does not count them as well.
            first = first.filter(|_| !says);
            let blocks = self.blocks(f, item, depth);
            out.push(match says {
                true => {
                    let mut head = Words::default();
                    head.styled("**", mark.trim());
                    headed(&head.text, blocks)
                }
                false => blocks,
            });
        }
        list(out, first).into_iter().collect()
    }

    fn tabular(&mut self, f: &File, e: &Environment) -> Option<Block> {
        let r = &f.r;
        let name = r.name(e);
        let mut given = r.arguments(e.body.saturating_sub(1));
        given.option();
        if matches!(name, "tabular*" | "tabularx" | "tabulary" | "xltabular") {
            given.short();
            given.option();
        }
        let spec = given.short().map_or("", |spec| r.inside(spec));
        let columns = columns(spec, self.commands, 0);
        given.option();
        let mut rows: Vec<Vec<String>> = Vec::new();
        for row in rows_of(f, given.at..e.end) {
            let mut cells = Vec::new();
            for cell in row {
                let set = columns.get(cells.len());
                let (words, wide) = match set.is_some_and(|set| set.formulas) {
                    true => self.formula_cell(f, cell),
                    false => self.cell(f, cell),
                };
                self.long += words.chars().count();
                cells.push(words);
                cells.extend((1..wide).map(|_| String::new()));
            }
            if cells.iter().any(|cell| !cell.trim().is_empty()) {
                rows.push(cells);
            }
        }
        let sides: Vec<Side> = columns.iter().map(|column| column.side).collect();
        table(&rows, &sides)
    }

    /// A cell of a column set as formulas: one, with no signs round it.
    fn formula_cell(&mut self, f: &File, cell: Range<usize>) -> (String, usize) {
        let spans = cell.clone().any(|t| f.r.command(t) == "multicolumn");
        let signs = cell.clone().any(|t| f.r.tokens[t].piece == Piece::Math);
        if spans || signs {
            return self.cell(f, cell);
        }
        let tex = self.tex(f, cell);
        (self.page.formula(&tex, true), 1)
    }

    /// A table's cell: its words, and how many columns it takes.
    fn cell(&mut self, f: &File, cell: Range<usize>) -> (String, usize) {
        let r = &f.r;
        let spans = cell.clone().find(|&t| r.command(t) == "multicolumn");
        if let Some(at) = spans {
            let mut arguments = r.arguments(at);
            let wide = arguments
                .short()
                .and_then(|g| r.inside(g).trim().parse().ok());
            arguments.group();
            if let (Some(wide), Some(words)) = (wide, arguments.group()) {
                return (self.words(f, inside(words)), usize::clamp(wide, 1, 100));
            }
        }
        (self.words(f, cell), 1)
    }

    /// An algorithm's lines, each as far in as it is nested.
    fn algorithm(&mut self, f: &File, range: Range<usize>) -> Vec<Block> {
        let mut lines: Vec<(usize, String)> = Vec::new();
        self.steps(f, range, 0, &mut lines);
        let mut out = String::new();
        for (depth, line) in &lines {
            let line = line.trim().trim_end_matches("\\\n").trim();
            if line.is_empty() {
                continue;
            }
            self.long += line.chars().count();
            if !out.is_empty() {
                out.push_str("\\\n");
            }
            out.push_str(&"\u{2003}".repeat((*depth).min(12)));
            out.push_str(line);
        }
        match out.is_empty() {
            true => Vec::new(),
            false => vec![Block {
                words: true,
                ..Block::other(out)
            }],
        }
    }

    /// The lines of `range`, `depth` in.
    fn steps(
        &mut self,
        f: &File,
        range: Range<usize>,
        depth: usize,
        lines: &mut Vec<(usize, String)>,
    ) {
        if depth > DEEPEST {
            return;
        }
        let r = &f.r;
        let mut depth = depth;
        let (mut at, mut from) = (range.start, range.start);
        while at < range.end {
            let Some(step) = step(r.command(at)) else {
                at = match r.tokens[at].piece {
                    Piece::Open => r.pair(at).filter(|&c| c < range.end).unwrap_or(at) + 1,
                    _ => at + 1,
                };
                continue;
            };
            let before = self.words(f, from..at);
            match lines.last_mut() {
                // What follows a line's command is the rest of the line.
                Some((_, line)) if from > range.start => {
                    if !line.is_empty() {
                        line.push(' ');
                    }
                    line.push_str(&before);
                }
                _ => lines.push((depth, before)),
            }
            let mut arguments = r.arguments(at);
            arguments.star();
            arguments.option();
            let bold = |word: &str| {
                let mut words = Words::default();
                words.styled("**", word);
                words.text
            };
            match step {
                Step::Line => lines.push((depth, String::new())),
                Step::Word(word) => lines.push((depth, bold(word))),
                Step::Note => {
                    let note = arguments.group().map(|g| self.words(f, inside(g)));
                    let mut words = Words::default();
                    words.styled("*", &format!("▷ {}", note.unwrap_or_default().trim()));
                    match lines.last_mut() {
                        Some((_, line)) if !line.trim().is_empty() => {
                            *line = format!("{} {}", line.trim_end(), words.text);
                        }
                        _ => lines.push((depth, words.text)),
                    }
                }
                Step::Middle(word, then) | Step::Opens(word, then) => {
                    let mut line = bold(word);
                    let mut given = Vec::new();
                    while given.len() < 3
                        && let Some(group) = arguments.group()
                    {
                        given.push(group);
                    }
                    // `\For{i}{…}`: what it does is given to it, too.
                    let does = match word {
                        "function" | "procedure" => None,
                        "else" | "loop" => Some(0),
                        _ => Some(1),
                    };
                    let does = does.filter(|&does| does < given.len());
                    if matches!(step, Step::Middle(..)) && does.is_none() {
                        depth = depth.saturating_sub(1);
                    }
                    for &group in &given[..does.unwrap_or(given.len())] {
                        line.push(' ');
                        line.push_str(self.words(f, inside(group)).trim());
                    }
                    if !then.is_empty() && !given.is_empty() {
                        line.push(' ');
                        line.push_str(&bold(then));
                    }
                    lines.push((depth, line));
                    if let Some(does) = does {
                        self.steps(f, inside(given[does]), depth + 1, lines);
                        if let Some(&other) = given.get(does + 1) {
                            lines.push((depth, bold("else")));
                            self.steps(f, inside(other), depth + 1, lines);
                        }
                        lines.push((depth, String::new()));
                    } else {
                        depth += 1;
                    }
                }
                Step::Closes => {
                    depth = depth.saturating_sub(1);
                    lines.push((depth, String::new()));
                }
                Step::Ends(word) => {
                    depth = depth.saturating_sub(1);
                    let mut line = bold(word);
                    if let Some(group) = arguments.group() {
                        line.push(' ');
                        line.push_str(self.words(f, inside(group)).trim());
                    }
                    lines.push((depth, line));
                }
                Step::Nothing => {
                    while arguments.option().is_some() || arguments.group().is_some() {}
                }
            }
            at = arguments.at.max(at + 1).min(range.end);
            from = at;
        }
        let rest = self.words(f, from..range.end.max(from));
        match lines.last_mut() {
            Some((_, line)) if from > range.start => {
                if !line.is_empty() {
                    line.push(' ');
                }
                line.push_str(&rest);
            }
            _ => lines.push((depth, rest)),
        }
    }
}

/// What a command of an algorithm does to its lines.
#[derive(Clone, Copy)]
enum Step {
    /// Begins another.
    Line,
    /// One that begins with this word.
    Word(&'static str),
    /// A note after the line.
    Note,
    /// One with a condition, and the word after it; what follows is in it.
    Opens(&'static str, &'static str),
    /// The same, where it ends what is before it: `else if`.
    Middle(&'static str, &'static str),
    Closes,
    /// What it closes ends with a condition: `until`.
    Ends(&'static str),
    Nothing,
}

fn step(command: &str) -> Option<Step> {
    Some(match command {
        "State" | "STATE" | "Statex" | "STATEx" | ";" => Step::Line,
        "Return" | "RETURN" | "KwRet" => Step::Word("return"),
        "Require" | "REQUIRE" => Step::Word("Require:"),
        "Ensure" | "ENSURE" => Step::Word("Ensure:"),
        "Input" | "INPUT" | "KwIn" => Step::Word("Input:"),
        "Output" | "OUTPUT" | "KwOut" => Step::Word("Output:"),
        "KwData" => Step::Word("Data:"),
        "KwResult" => Step::Word("Result:"),
        "Comment" | "COMMENT" | "tcp" | "tcc" | "tcr" => Step::Note,
        "If" | "IF" | "uIf" | "lIf" | "eIf" => Step::Opens("if", "then"),
        "For" | "FOR" | "lFor" => Step::Opens("for", "do"),
        "ForAll" | "FORALL" => Step::Opens("for all", "do"),
        "ForEach" | "lForEach" => Step::Opens("for each", "do"),
        "While" | "WHILE" | "lWhile" => Step::Opens("while", "do"),
        "Repeat" | "REPEAT" => Step::Opens("repeat", ""),
        "Loop" | "LOOP" => Step::Opens("loop", ""),
        "Function" | "FUNCTION" => Step::Opens("function", ""),
        "Procedure" | "PROCEDURE" => Step::Opens("procedure", ""),
        "ElsIf" | "ELSIF" | "ElseIf" | "uElseIf" => Step::Middle("else if", "then"),
        "Else" | "ELSE" => Step::Middle("else", ""),
        "EndIf" | "ENDIF" | "EndFor" | "ENDFOR" | "EndWhile" | "ENDWHILE" | "EndLoop"
        | "ENDLOOP" | "EndFunction" | "ENDFUNCTION" | "EndProcedure" | "ENDPROCEDURE" => {
            Step::Closes
        }
        "Until" | "UNTIL" => Step::Ends("until"),
        "caption" | "label" | "SetAlgoLined" | "DontPrintSemicolon" | "SetKwInOut"
        | "SetKwFunction" | "SetKwData" | "SetKwInput" | "LinesNumbered" | "algrenewcommand"
        | "SetKwProg" | "SetKw" | "SetAlgoNoLine" | "algsetup" | "SetKwComment" => Step::Nothing,
        _ => return None,
    })
}

/// The environments that are no text: code that is run, files written.
const RUN: &[&str] = &[
    "filecontents",
    "luacode",
    "pycode",
    "sagesilent",
    "asy",
    "asydef",
    "VerbatimOut",
    "tcboutputlisting",
];

/// The environments that draw.
const DRAWN: &[&str] = &[
    "tikzpicture",
    "tikzcd",
    "pgfpicture",
    "pspicture",
    "picture",
    "forest",
    "circuitikz",
    "axis",
    "overpic",
    "chemfig",
    "xy",
    "dependency",
    "quantikz",
    "gnuplot",
];

/// What the environment `name` is captioned as, where it is one that is.
fn float(name: &str) -> Option<Own> {
    Some(match name {
        "figure" | "wrapfigure" | "sidewaysfigure" | "marginfigure" | "SCfigure"
        | "floatingfigure" | "teaserfigure" => Own::Figure,
        "table" | "wraptable" | "sidewaystable" | "margintable" | "SCtable" => Own::Table,
        "algorithm" | "algorithm2e" | "algo" => Own::Algorithm,
        "listing" | "codelisting" => Own::Listing,
        _ => return None,
    })
}

/// The token of what environment `e` holds, where that is taken as it is
/// written.
fn taken_as_written(r: &Reading, e: &Environment) -> Option<usize> {
    let last = e.end.checked_sub(1).filter(|&t| t >= e.body)?;
    let raw = r.tokens[last].piece == Piece::Raw;
    let begins = last == e.body
        || matches!(
            r.tokens[last - 1].piece,
            Piece::Close | Piece::BracketClose | Piece::Text
        );
    (raw && begins).then_some(last)
}

/// A caption's words, and the token after it.
fn captioned(r: &Reading, at: usize) -> Option<(Group, usize)> {
    let mut arguments = r.arguments(at);
    arguments.star();
    if r.command(at) == "captionof" {
        arguments.short()?;
    }
    arguments.option();
    let words = arguments.group()?;
    Some((words, arguments.at))
}

/// The token after all the command at `at` is given.
fn given_end(r: &Reading, at: usize) -> usize {
    let mut arguments = r.arguments(at);
    arguments.star();
    while arguments.option().is_some() || arguments.group().is_some() {}
    arguments.at
}

/// The token after the command at `at`, given `groups` groups.
fn given_groups(r: &Reading, at: usize, groups: usize) -> usize {
    let mut arguments = r.arguments(at);
    arguments.star();
    while arguments.option().is_some() {}
    for _ in 0..groups {
        if arguments.group().is_none() {
            break;
        }
        while arguments.option().is_some() {}
    }
    arguments.at
}

/// Past the piece at `at`, with what it is given: it is in a line of words.
fn past(r: &Reading, at: usize, end: usize) -> usize {
    let after = match r.tokens[at].piece {
        Piece::Command => given_end(r, at),
        Piece::Open => r.pair(at).unwrap_or(at) + 1,
        _ => at + 1,
    };
    if after > end {
        at + 1
    } else {
        after.max(at + 1)
    }
}

/// Whether what a group holds is more than words.
fn holds_blocks(f: &File, group: Group) -> bool {
    let r = &f.r;
    inside(group).any(|t| match r.tokens[t].piece {
        Piece::Blank => true,
        Piece::Math => matches!(r.text(t), "$$" | "\\["),
        Piece::Command => match r.command(t) {
            "begin" => f.begun(t).is_some_and(|e| r.name(e) != "math"),
            "maketitle" | "titlepage" | "par" | "item" | "includegraphics" => true,
            name => read::section_level(name).is_some(),
        },
        _ => false,
    })
}

/// The commands whose words go on in the line they are in, whatever they
/// hold.
const IN_LINE: &[&str] = &[
    "footnote",
    "footnotetext",
    "thanks",
    "marginpar",
    "todo",
    "textbf",
    "textit",
    "emph",
    "texttt",
    "textsc",
    "underline",
    "href",
    "text",
    "marginnote",
    "sidenote",
    "hyperref",
];

/// How many groups the command `name` is given, where a page leaves it out
/// with them: how the document is set, what it is made with, its lists of
/// contents.
fn left_out(name: &str) -> Option<usize> {
    Some(match name {
        "allowdisplaybreaks" | "appendix" | "backmatter" | "bigskip" | "cleardoublepage"
        | "clearpage" | "frontmatter" | "hfill" | "hline" | "hrule" | "listoffigures"
        | "listoftables" | "mainmatter" | "makeglossaries" | "makeindex" | "medskip"
        | "newpage" | "pagebreak" | "par" | "printglossaries" | "printglossary" | "printindex"
        | "smallskip" | "tableofcontents" | "vfill" => 0,
        "address" | "affil" | "affiliation" | "author" | "bibliographystyle" | "captionsetup"
        | "date" | "documentclass" | "email" | "framesubtitle" | "geometry" | "graphicspath"
        | "hypersetup" | "hyphenation" | "icmltitle" | "icmltitlerunning" | "institute"
        | "lstset" | "markright" | "newcounter" | "newlength" | "orcid" | "pagenumbering"
        | "pagestyle" | "pgfplotsset" | "setcitestyle" | "setminted" | "setstretch" | "sisetup"
        | "subjclass" | "subtitle" | "theoremstyle" | "thispagestyle" | "tikzset" | "title"
        | "titlerunning" | "authorrunning" | "usetikzlibrary" => 1,
        "addtocontents" | "colorlet" | "counterwithin" | "markboth" | "numberwithin"
        | "setbeamercolor" | "setbeamerfont" | "setbeamertemplate" | "setcounter" | "setlength" => {
            2
        }
        "newcolumntype" => 2,
        "column" => 1,
        "addcontentsline" | "definecolor" | "providecolor" => 3,
        "titlespacing" => 4,
        "titleformat" => 5,
        _ => return None,
    })
}

/// The commands a box is made by, with how many groups come before what it
/// holds.
fn boxed(name: &str) -> Option<usize> {
    Some(match name {
        "fbox" | "framebox" | "makebox" | "mbox" | "centerline" | "shadowbox" | "doublebox"
        | "ovalbox" | "leftline" | "rightline" | "only" | "onslide" | "uncover" | "visible"
        | "alert" | "makecell" | "twocolumn" => 0,
        "scalebox" | "rotatebox" | "adjustbox" | "parbox" | "raisebox" | "colorbox"
        | "textcolor" | "cbox" | "subcaptionbox" | "foreignlanguage" | "multirowcell" => 1,
        "resizebox" | "fcolorbox" | "multirow" => 2,
        _ => return None,
    })
}

/// What the piece at `at` begins, where that is no more of the paragraph
/// before it.
fn part(f: &File, at: usize, end: usize) -> Option<Part> {
    let r = &f.r;
    match r.tokens[at].piece {
        Piece::Blank => return Some(Part::End(at + 1)),
        Piece::Math => {
            let own = matches!(r.text(at), "$$" | "\\[");
            let close = *f.formulas.get(&at).filter(|&&close| own && close < end)?;
            return Some(Part::Formula(at + 1..close, close + 1));
        }
        Piece::Open => {
            let close = r.pair(at).filter(|&close| close > at && close < end)?;
            let group = Group { open: at, close };
            return holds_blocks(f, group).then(|| Part::Inside(inside(group), close + 1));
        }
        Piece::Command => {}
        _ => return None,
    }
    let name = r.command(at);
    if let Some(module) = f.loaded.get(&at) {
        let after = given_end(r, at).min(end);
        if module.starts_with(BIBLIOGRAPHY) {
            return Some(match name {
                "bibliography" => Part::Works(after),
                _ => Part::End(after),
            });
        }
        let taken = module.strip_prefix(PERHAPS).unwrap_or(module);
        return Some(match taken.contains(':') && !taken.starts_with(VERBATIM) {
            true => Part::End(after),
            false => Part::File(module.clone(), after),
        });
    }
    match name {
        "begin" => {
            let place = *f.environments.get(&at)?;
            let environment = &r.environments[place];
            let whole = environment.after <= end && r.name(environment) != "math";
            return whole.then_some(Part::Environment(place));
        }
        "end" => return Some(Part::End(given_end(r, at).min(end))),
        "printbibliography" => return Some(Part::Works(given_end(r, at).min(end))),
        "maketitle" | "titlepage" | "makecover" => return Some(Part::Title(at + 1)),
        "caption" | "captionof" | "subcaption" => {
            let (words, after) = captioned(r, at).filter(|(_, after)| *after <= end)?;
            return Some(Part::Caption(words, after));
        }
        "subfloat" | "subfigure" | "subtable" => {
            let mut arguments = r.arguments(at);
            let caption = arguments.option();
            let held = arguments.group().filter(|held| held.close < end)?;
            return Some(Part::Sub(caption, held));
        }
        "frametitle" => {
            let mut arguments = r.arguments(at);
            arguments.option();
            let title = arguments.short().filter(|title| title.close < end)?;
            return Some(Part::Heading(3, title));
        }
        _ => {}
    }
    if proofs::begins(name) {
        return Some(Part::Derivation(at..end));
    }
    if let Some(groups) = left_out(name) {
        return Some(Part::End(given_groups(r, at, groups).min(end)));
    }
    if let Some(level) = read::section_level(name)
        && let Some((_, title)) = title_given(r, at)
        && title.close < end
    {
        return Some(Part::Heading(level, title));
    }
    if IN_LINE.contains(&name) || is_label(name) {
        return None;
    }
    // A command given more than words holds blocks of its own.
    let mut arguments = r.arguments(at);
    arguments.star();
    while let Some(option) = arguments.option() {
        if holds_blocks(f, option) && option.close < end {
            return Some(Part::Inside(inside(option), option.close + 1));
        }
    }
    for _ in 0..boxed(name).unwrap_or(0) {
        arguments.group()?;
        while arguments.option().is_some() {}
    }
    while let Some(group) = arguments.group() {
        if holds_blocks(f, group) && group.close < end {
            return Some(Part::Inside(inside(group), group.close + 1));
        }
        while arguments.option().is_some() {}
    }
    None
}

/// The items of a list: each one's own mark, and its tokens.
fn items(f: &File, body: Range<usize>) -> Vec<(Option<Group>, Range<usize>)> {
    let r = &f.r;
    let mut out: Vec<(Option<Group>, Range<usize>)> = Vec::new();
    let mut at = body.start;
    while at < body.end {
        if let Some(environment) = f.begun(at) {
            at = environment.after.max(at + 1);
            continue;
        }
        match r.command(at) {
            "item" | "bibitem" | "question" | "part" | "subpart" => {
                if let Some((_, last)) = out.last_mut() {
                    last.end = at;
                }
                let mut arguments = r.arguments(at);
                let mut mark = arguments.option();
                if r.command(at) == "bibitem" {
                    arguments.short();
                    mark = None;
                }
                out.push((mark, arguments.at.min(body.end)..body.end));
                at = arguments.at.max(at + 1);
            }
            _ => {
                at = match r.tokens[at].piece {
                    Piece::Open => r.pair(at).unwrap_or(at) + 1,
                    _ => at + 1,
                }
            }
        }
    }
    out
}

/// The commands that rule a table, or end its repeated head.
const RULES: &[&str] = &[
    "hline",
    "toprule",
    "midrule",
    "bottomrule",
    "cline",
    "cmidrule",
    "specialrule",
    "addlinespace",
    "rowcolor",
    "arrayrulecolor",
    "endhead",
    "endfirsthead",
    "endfoot",
    "endlastfoot",
    "hhline",
    "noalign",
    "morecmidrules",
    "rowfont",
    "caption",
    "label",
    "Xhline",
    "thickhline",
    "SetRow",
];

/// A table's rows, each by the tokens of its cells.
fn rows_of(f: &File, body: Range<usize>) -> Vec<Vec<Range<usize>>> {
    let r = &f.r;
    // (The head a long table repeats on each page is there once.)
    let first = body.clone().find(|&t| r.command(t) == "endfirsthead");
    let again = first.and_then(|first| {
        (first..body.end)
            .find(|&t| r.command(t) == "endhead")
            .map(|last| first..last)
    });
    let mut rows: Vec<Vec<Range<usize>>> = vec![Vec::new()];
    let (mut at, mut from) = (body.start, body.start);
    while at < body.end {
        if again.as_ref().is_some_and(|again| again.contains(&at)) {
            at = again.as_ref().map_or(at, |again| again.end) + 1;
            from = at;
            continue;
        }
        if let Some(environment) = f.begun(at) {
            at = environment.after.max(at + 1);
            continue;
        }
        let name = r.command(at);
        match r.tokens[at].piece {
            Piece::Align => {
                if let Some(row) = rows.last_mut() {
                    row.push(from..at);
                }
                at += 1;
                from = at;
            }
            Piece::Math => at = f.formulas.get(&at).copied().unwrap_or(at) + 1,
            Piece::Open => at = r.pair(at).unwrap_or(at) + 1,
            Piece::Command if matches!(name, "\\" | "tabularnewline" | "cr") => {
                if let Some(row) = rows.last_mut() {
                    row.push(from..at);
                }
                rows.push(Vec::new());
                let mut arguments = r.arguments(at);
                arguments.star();
                arguments.option();
                at = arguments.at;
                from = at;
            }
            Piece::Command if RULES.contains(&name) => {
                // What stands before it in its row is the row's.
                let mut arguments = r.arguments(at);
                arguments.star();
                while arguments.option().is_some() {}
                // `\cmidrule(lr){2-3}`
                if r.tokens
                    .get(arguments.at)
                    .is_some_and(|t| t.piece == Piece::Text)
                    && r.text(arguments.at).starts_with('(')
                    && r.text(arguments.at).ends_with(')')
                {
                    arguments.at += 1;
                }
                while arguments.group().is_some() {}
                if r.text(from).trim().is_empty() || from == at {
                    from = arguments.at;
                }
                at = arguments.at.max(at + 1);
            }
            _ => at += 1,
        }
    }
    if let Some(row) = rows.last_mut() {
        row.push(from.min(body.end)..body.end);
    }
    rows
}

/// How a table's column is set.
#[derive(Clone, Copy)]
struct Column {
    side: Side,
    /// Whether its cells are formulas: `>{$}c<{$}`.
    formulas: bool,
}

/// A table's columns: `{l|c|r}`.
fn columns(spec: &str, commands: &Commands, depth: usize) -> Vec<Column> {
    let mut out = Vec::new();
    let mut formulas = false;
    let mut rest = spec;
    // Past a `{…}` after the sign that takes it.
    let group = |text: &str| -> usize {
        let text = text.trim_start();
        let mut depth = 0usize;
        for (i, c) in text.char_indices() {
            match c {
                '{' => depth += 1,
                '}' => depth = depth.saturating_sub(1),
                _ => {}
            }
            if depth == 0 {
                return i + c.len_utf8();
            }
        }
        text.len()
    };
    while let Some(c) = rest.chars().next() {
        rest = &rest[c.len_utf8()..];
        let mut column = |side: Side| {
            out.push(Column { side, formulas });
            formulas = false;
        };
        match c {
            _ if depth < 4
                && let Some(made) = commands.column(c) =>
            {
                let made = columns(made, commands, depth + 1);
                out.extend(made);
            }
            'l' | 'X' | 'L' | 'Q' => column(Side::Left),
            'c' | 'C' => column(Side::Centre),
            'r' | 'R' | 'S' => column(Side::Right),
            'p' | 'm' | 'b' | 'w' => {
                column(Side::Left);
                rest = rest.trim_start();
                rest = &rest[group(rest).min(rest.len())..];
            }
            '@' | '!' | '>' | '<' => {
                rest = rest.trim_start();
                let (with, after) = rest.split_at(group(rest).min(rest.len()));
                formulas |= c == '>'
                    && ["$", "{math}", "\\(", "\\displaystyle"]
                        .iter()
                        .any(|sign| with.contains(sign));
                rest = after;
            }
            '*' => {
                // `*{3}{c}`
                rest = rest.trim_start();
                let (count, after) = rest.split_at(group(rest).min(rest.len()));
                let after = after.trim_start();
                let (of, after) = after.split_at(group(after).min(after.len()));
                let count: usize = count.trim_matches(['{', '}']).trim().parse().unwrap_or(1);
                let of = of.trim().trim_start_matches('{').trim_end_matches('}');
                // (A star in a star is none: each is shorter than its own.)
                let each = columns(of, commands, depth);
                for _ in 0..count.min(60) {
                    out.extend(&each);
                }
                rest = after;
            }
            _ => {}
        }
        if out.len() > 400 {
            break;
        }
    }
    out
}

/// `text` without what says on which slides of a frame a thing is:
/// `\item<2->`.
fn without_overlays(expanded: Expanded) -> Expanded {
    let text = expanded.text.as_str();
    if !(text.contains("{frame}") || text.contains("\\frame")) {
        return expanded;
    }
    let mut left_out: Vec<Range<usize>> = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find('<').map(|at| from + at) {
        let (before, after) = text.split_at(at);
        let name = before.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '*');
        let command = name.ends_with('\\') && name.len() < before.len();
        let overlay = after[1..].split_once('>').filter(|(said, _)| {
            !said.is_empty()
                && said.len() < 24
                && said.contains(|c: char| c.is_ascii_digit() || c == '+' || c == '.')
                && said
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-+.,|@: ".contains(c))
        });
        // (After a frame's begin, or an item's mark, too.)
        from = at + 1;
        if let Some((said, _)) = overlay.filter(|_| command || before.ends_with(['}', ']'])) {
            from += said.len() + 1;
            left_out.push(at..from);
        }
    }
    let mut out = Expanded::default();
    let (mut at, mut lines) = (0, expanded.lines.iter().peekable());
    for piece in left_out.iter().chain([&(text.len()..text.len())]) {
        let kept = &text[at..piece.start];
        // (A line that begins in what is left out begins after it.)
        while let Some((begins, line)) = lines.next_if(|(begins, _)| *begins < piece.end) {
            let into = begins.saturating_sub(at).min(kept.len());
            out.lines.push((out.text.len() + into, *line));
        }
        out.text.push_str(kept);
        at = piece.end;
    }
    out
}

#[cfg(test)]
mod tests;
