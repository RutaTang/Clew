//! The commands a project defines, put in the place of their uses: what
//! `\norm{x}` stands for where `\newcommand{\norm}[1]{\lVert #1 \rVert}` is
//! read. A page knows LaTeX's own commands, and no typesetter of formulas
//! knows a paper's.
//!
//! It is read as TeX reads: what comes next is a stack, a use is taken off
//! it with what it is given, and its body is put in its place and read on.
//! What only a run of TeX can say — a counter's value, a name made of
//! others — is left as it is written.

use std::collections::HashMap;
use std::ops::Range;

use super::packages;
use super::read::{self, Defines, Definition, Group, Piece, Reading};

/// What a project's files define.
#[derive(Debug, Clone, Default)]
pub struct Commands {
    /// By their names, with the backslash.
    commands: HashMap<String, Command>,
    environments: HashMap<String, Environment>,
    /// The column types its tables are set by: `\newcolumntype{M}{>{$}c<{$}}`.
    columns: HashMap<char, String>,
    /// Its switches, and how they are set: `draft` of `\newif\ifdraft`.
    switches: HashMap<String, bool>,
    /// The language the document is set in, as a locale names it.
    language: Option<&'static str>,
}

/// Text, cut into its pieces once: a command's body.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Cut {
    text: String,
    pieces: Vec<(Piece, Range<usize>)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Command {
    takes: Vec<Takes>,
    body: Cut,
    /// What stands round it, for one of `\DeclarePairedDelimiter`.
    pair: Option<Box<Pair>>,
    /// Whether it is only another name of LaTeX's own command `body` is.
    alias: bool,
}

/// What a paired delimiter puts round its body, as tall as it is asked to.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Pair {
    before: Cut,
    left: Cut,
    right: Cut,
    after: Cut,
}

/// What a command reads of what follows it, argument by argument.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Takes {
    /// A group, or one sign: `m`.
    One,
    /// `[ … ]`, and what it is where it is left out: `o`, `O{x}`.
    Option(Option<Cut>),
    /// Whether a sign is there: `s`, `t/`.
    Sign(String),
    /// What stands between two signs: `d()`.
    Between(char, char, Option<Cut>),
    /// `{ … }`, where there is one: `g`.
    Group(Option<Cut>),
    /// What stands after each of these signs: `e{^_}`.
    Scripts(Vec<char>),
    /// All up to a sign: `#1:` of a `\def`.
    Until(String),
    /// A sign that is only read past.
    Literal(String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Environment {
    /// What its statements are headed by: `Theorem`.
    title: Option<String>,
    arguments: usize,
    takes: Vec<Takes>,
    /// What begins and ends it, where that is more than how it looks.
    round: Option<(Cut, Cut)>,
}

/// How long a command's body is at most, how deep commands are in each
/// other, how many uses are read, and how many pieces they may come to for
/// each the file has: past any, a use is left as it is.
const LONGEST: usize = 4000;
const DEEPEST: u8 = 40;
const MOST: usize = 40_000;
const MOST_PIECES: usize = 300_000;
const MOST_PIECES_EACH: usize = 12;

/// How many uses one in the source leads to at most: past them its command
/// goes on for ever, and is left as it is. And how many such are looked for.
const MOST_EACH: usize = 5_000;
const MOST_ENDLESS: usize = 16;

/// How many pieces a command made in another's body is at most, where what
/// it was before is put in it.
const LONGEST_LOCAL: usize = 1_000;

/// How many conditions with no end are looked for to the file's.
const MOST_UNENDED: usize = 32;

/// How many pieces an option holds at most; and in a text where many have no
/// end, how many each is looked through for it.
const REACH: usize = 4096;
const SHORT_REACH: usize = 60;

/// The commands a page reads itself, whatever a project makes of them.
const KEPT: &[&str] = &[
    "addbibresource",
    "appendix",
    "author",
    "autoref",
    "begin",
    "bibitem",
    "bibliography",
    "caption",
    "chapter",
    "cite",
    "citep",
    "citet",
    "cref",
    "date",
    "documentclass",
    "emph",
    "end",
    "eqref",
    "footnote",
    "href",
    "includegraphics",
    "include",
    "input",
    "item",
    "label",
    "maketitle",
    "paragraph",
    "parencite",
    "part",
    "printbibliography",
    "ref",
    "section",
    "subparagraph",
    "subsection",
    "subsubsection",
    "tableofcontents",
    "textbf",
    "textcite",
    "textit",
    "texttt",
    "title",
    "url",
    "usepackage",
    // A derivation's steps.
    "Axiom",
    "AxiomC",
    "BinaryInf",
    "BinaryInfC",
    "Deduce",
    "DeduceC",
    "DisplayProof",
    "LeftLabel",
    "RightLabel",
    "TrinaryInf",
    "TrinaryInfC",
    "UnaryInf",
    "UnaryInfC",
];

/// What in a body only a run of TeX can say.
const ASKS: &[&str] = &[
    "\\csname",
    "\\futurelet",
    "\\catcode",
    "\\afterassignment",
    "\\ifnum",
    "\\ifdim",
    "\\ifcase",
    "\\ifodd",
    "\\loop",
    "\\@for",
    "\\@tfor",
    "\\@while",
    "\\foreach",
    "\\setbox",
    "\\numexpr",
    "\\dimexpr",
    "\\directlua",
    "\\write",
    "\\ExplSyntax",
];

/// LaTeX's commands that take arguments, and how many: one of a project's is
/// taken as one of them with no braces round it, whatever it stands for.
fn takes(name: &str) -> Option<usize> {
    Some(match name {
        "frac" | "dfrac" | "tfrac" | "cfrac" | "binom" | "dbinom" | "tbinom" | "overset"
        | "underset" | "stackrel" | "inferrule" => 2,
        "sqrt" | "mathbf" | "mathrm" | "mathit" | "mathsf" | "mathtt" | "mathcal" | "mathbb"
        | "mathfrak" | "mathscr" | "mathnormal" | "boldsymbol" | "bm" | "pmb" | "text"
        | "textnormal" | "textbf" | "textit" | "textrm" | "textsf" | "texttt" | "mbox" | "hat"
        | "bar" | "tilde" | "vec" | "dot" | "ddot" | "acute" | "grave" | "check" | "breve"
        | "mathring" | "widehat" | "widetilde" | "overline" | "underline" | "overbrace"
        | "underbrace" | "overrightarrow" | "overleftarrow" | "operatorname" | "ensuremath"
        | "phantom" | "hphantom" | "vphantom" | "smash" | "mathop" | "mathbin" | "mathrel"
        | "mathord" | "mathopen" | "mathclose" | "boxed" => 1,
        _ => return None,
    })
}

/// What says nothing to a reader of what it stands in.
const SILENT: &[&str] = &[
    "expandafter",
    "noexpand",
    "protect",
    "relax",
    "xspace",
    "ignorespaces",
    "ignorespacesafterend",
    "unskip",
    "leavevmode",
    "nobreak",
    "null",
    "nonscript",
];

impl Cut {
    fn new(text: &str) -> Cut {
        let mut pieces = Vec::new();
        let mut commented = false;
        for token in read::tokens(text).0 {
            let mut start = token.start;
            if token.piece == Piece::Comment {
                commented = true;
                continue;
            }
            let of = &text[start..token.end];
            if std::mem::take(&mut commented)
                && token.piece == Piece::Text
                && of.starts_with(['\n', '\r'])
            {
                start += of.len() - of.trim_start().len();
            }
            if start < token.end {
                pieces.push((token.piece, start..token.end));
            }
        }
        Cut {
            text: text.to_string(),
            pieces,
        }
    }

    /// Whether the command `name` is used in it.
    fn uses(&self, name: &str) -> bool {
        let mut pieces = self.pieces.iter();
        pieces.any(|(piece, at)| *piece == Piece::Command && &self.text[at.clone()] == name)
    }

    fn tokens(&self, deep: u8) -> impl Iterator<Item = Tok<'_>> {
        self.pieces.iter().map(move |(piece, bytes)| Tok {
            text: &self.text[bytes.clone()],
            piece: *piece,
            deep,
            at: None,
        })
    }
}

impl Commands {
    /// The ones the files `sources` define; of two of one name, the later.
    pub fn of<'a>(sources: impl IntoIterator<Item = &'a str>) -> Commands {
        let mut commands = Commands::default();
        for source in sources {
            commands.read(source);
        }
        commands
    }

    pub fn is_empty(&self) -> bool {
        self.commands.is_empty() && self.environments.is_empty()
    }

    /// The commands that are something else here than `others` make them.
    pub fn other_than<'a>(&'a self, others: &'a Commands) -> impl Iterator<Item = &'a str> {
        let commands = self.commands.iter();
        let other = commands.filter(|(name, of)| others.commands.get(*name) != Some(of));
        other.map(|(name, _)| name.as_str())
    }

    /// Adds those of `others` whose names `which` takes, in the place of
    /// its own.
    pub fn add(&mut self, others: &Commands, which: impl Fn(&str) -> bool) {
        self.language = others.language.or(self.language);
        let of = |name: &&String| which(name.as_str());
        let commands = others.commands.iter().filter(|(name, _)| of(name));
        self.commands
            .extend(commands.map(|(name, of)| (name.clone(), of.clone())));
        let environments = others.environments.iter().filter(|(name, _)| of(name));
        self.environments
            .extend(environments.map(|(name, of)| (name.clone(), of.clone())));
        self.columns
            .extend(others.columns.iter().map(|(name, of)| (*name, of.clone())));
        self.switches
            .extend(others.switches.iter().map(|(name, on)| (name.clone(), *on)));
    }

    /// Adds the ones `source` defines, and those of the packages it loads.
    pub fn read(&mut self, source: &str) {
        let reading = Reading::new(source);
        self.language = language(&reading).or(self.language);
        self.columns(&reading);
        for package in loaded(&reading) {
            if let Some(text) = packages::commands(package) {
                let mut of = Commands::default();
                of.read(text);
                for (name, command) in of.commands {
                    self.commands.entry(name).or_insert(command);
                }
            }
        }
        for definition in reading.definitions.iter().filter(|d| !d.nested) {
            let name = &source[definition.name.clone()];
            match definition.defines {
                Defines::Command | Defines::Alias => {
                    // (One named after a section is one, however it is set.)
                    let bare = name.trim_start_matches('\\');
                    if KEPT.contains(&bare) || read::section_level(bare).is_some() {
                        continue;
                    }
                    let by = reading.command(definition.at);
                    if by == "newif" {
                        let switch = bare.trim_start_matches("if").to_string();
                        self.switches.entry(switch).or_insert(false);
                        continue;
                    }
                    if by == "providecommand" && self.commands.contains_key(name) {
                        continue;
                    }
                    let made = match definition.defines {
                        Defines::Alias => self.alias(&reading, definition),
                        _ => command(&reading, definition),
                    };
                    if let Some(made) = made {
                        self.commands.insert(name.to_string(), made);
                    }
                }
                Defines::Theorem => {
                    let title = definition
                        .title
                        .clone()
                        .map(|title| super::plain_text(&source[title]))
                        .filter(|title| !title.is_empty());
                    let made = Environment {
                        title,
                        ..Environment::default()
                    };
                    self.environments.insert(name.to_string(), made);
                }
                Defines::Environment => {
                    let made = environment(&reading, definition);
                    self.environments.insert(name.to_string(), made);
                }
            }
        }
        self.switched(&reading);
    }

    /// Another name of a command: what that is now, whatever is made of it
    /// after.
    fn alias(&self, reading: &Reading, definition: &Definition) -> Option<Command> {
        let of = reading.source[reading.span(&definition.body)].trim();
        if of.is_empty() || of == &reading.source[definition.name.clone()] {
            return None;
        }
        Some(self.commands.get(of).cloned().unwrap_or_else(|| Command {
            takes: Vec::new(),
            body: Cut::new(of),
            pair: None,
            alias: of.starts_with('\\'),
        }))
    }

    /// How the file sets its switches: `\drafttrue`, `\toggletrue{draft}`.
    fn switched(&mut self, reading: &Reading) {
        for at in 0..reading.tokens.len() {
            let command = reading.command(at);
            let named = || {
                let name = reading.arguments(at).short();
                name.map_or("", |g| reading.inside(g).trim()).to_string()
            };
            let (switch, value) = match command {
                "newtoggle" | "newbool" | "newboolean" => (named(), false),
                "toggletrue" | "booltrue" => (named(), true),
                "togglefalse" | "boolfalse" => (named(), false),
                "setboolean" | "setbool" | "settoggle" => {
                    let mut arguments = reading.arguments(at);
                    arguments.short();
                    let value = arguments.short().map_or("", |g| reading.inside(g).trim());
                    (named(), value == "true")
                }
                _ => {
                    let switch = command
                        .strip_suffix("true")
                        .map(|name| (name, true))
                        .or_else(|| command.strip_suffix("false").map(|name| (name, false)));
                    match switch.filter(|(name, _)| self.switches.contains_key(*name)) {
                        Some((name, value)) => (name.to_string(), value),
                        None => continue,
                    }
                }
            };
            if !switch.is_empty() && !reading.in_definition(at) {
                self.switches.insert(switch, value);
            }
        }
    }

    /// Adds the column types a file makes.
    fn columns(&mut self, reading: &Reading) {
        for at in 0..reading.tokens.len() {
            if reading.command(at) != "newcolumntype" {
                continue;
            }
            let mut arguments = reading.arguments(at);
            let name = arguments.short().map(|g| reading.inside(g).trim());
            while arguments.option().is_some() {}
            if let (Some(name), Some(set)) = (name, arguments.short())
                && let Some(name) = name.chars().next()
            {
                self.columns.insert(name, reading.inside(set).to_string());
            }
        }
    }

    /// What the column type `name` stands for, where the project made it.
    pub(super) fn column(&self, name: char) -> Option<&str> {
        self.columns.get(&name).map(String::as_str)
    }

    /// The language the document is set in: English, where nothing says.
    pub(super) fn language(&self) -> &'static str {
        self.language.unwrap_or("en")
    }

    /// What the statements of the environment `name` are headed by, where
    /// the project says.
    pub(super) fn title(&self, name: &str) -> Option<&str> {
        self.environments.get(name)?.title.as_deref()
    }

    /// How many arguments the environment `name` takes.
    pub(super) fn taken(&self, name: &str) -> usize {
        self.environments.get(name).map_or(0, |e| e.arguments)
    }

    /// `source` with each use of a command replaced by what it stands for.
    /// What defines them is left out, and so are its comments.
    pub fn expand(&self, source: &str) -> String {
        self.expanded(source).text
    }

    /// [`Commands::expand`], with the lines of the source it was.
    pub(super) fn expanded(&self, source: &str) -> Expanded {
        let mut never = Vec::new();
        loop {
            match self.expanded_but(source, &never) {
                Ok(expanded) => return expanded,
                Err(endless) => never.push(endless),
            }
        }
    }

    /// [`Commands::expanded`], with the commands `never` left as they are.
    /// The one that goes on for ever, where there is another.
    fn expanded_but(&self, source: &str, never: &[String]) -> Result<Expanded, String> {
        let reading = Reading::new(source);
        let long = reading.tokens.len();
        let mut reader = Reader {
            commands: self,
            reading,
            at: 0,
            definition: 0,
            commented: false,
            stack: Vec::new(),
            log: Vec::new(),
            keeps: false,
            out: String::with_capacity(source.len()),
            lines: Lines::default(),
            left: MOST.max(long),
            pieces: MOST_PIECES + long * MOST_PIECES_EACH,
            unended: 0,
            open: 0,
            math: false,
            display: false,
            conditions: Vec::new(),
            opened: Vec::new(),
            local: HashMap::new(),
            used: vec![false; long],
            last: ("", 0),
            never,
        };
        while let Some(tok) = reader.next() {
            match tok.piece {
                Piece::Command if reader.left > 0 && tok.deep < DEEPEST => {
                    reader.command(tok);
                    if let Some(endless) = reader.endless() {
                        return Err(endless.to_string());
                    }
                }
                _ => reader.write(tok),
            }
        }
        Ok(Expanded {
            text: reader.out,
            lines: reader.lines.begun,
        })
    }
}

/// A source with its commands put in the place of their uses.
#[derive(Debug, Default)]
pub(super) struct Expanded {
    pub text: String,
    /// Where in it the lines of the source begin, each with its number,
    /// counted from 1: those of which something is written, in their order.
    pub lines: Vec<(usize, usize)>,
}

impl Expanded {
    /// The line of the source that byte `at` of the text is of.
    pub fn line(&self, at: usize) -> usize {
        let after = self.lines.partition_point(|(begins, _)| *begins <= at);
        after.checked_sub(1).map_or(1, |i| self.lines[i].1)
    }
}

/// The source's lines, as they are written.
#[derive(Debug, Default)]
struct Lines {
    begun: Vec<(usize, usize)>,
    /// How much of the source was looked through, and how many lines of it
    /// had ended.
    seen: usize,
    ended: usize,
}

impl Lines {
    /// `text`, of `source`, was written at byte `at`. What is of no source,
    /// or is written after what follows it there, says nothing of a line.
    fn written(&mut self, text: &str, at: usize, source: &str) {
        let from = (text.as_ptr() as usize).wrapping_sub(source.as_ptr() as usize);
        if text.is_empty() || from < self.seen || from >= source.len() {
            return;
        }
        let ends = |text: &str| text.bytes().filter(|b| *b == b'\n').count();
        self.ended += ends(&source[self.seen..from]);
        self.seen = from + text.len();
        if self
            .begun
            .last()
            .is_none_or(|(_, line)| *line != self.ended + 1)
        {
            self.begun.push((at, self.ended + 1));
        }
        for (i, _) in text.match_indices('\n') {
            self.ended += 1;
            self.begun.push((at + i + 1, self.ended + 1));
        }
    }
}

/// A piece of what is read: of the source, or of a command's body.
#[derive(Debug, Clone, Copy)]
struct Tok<'t> {
    text: &'t str,
    piece: Piece,
    /// How deep in commands' bodies it is written.
    deep: u8,
    /// Which of the source's tokens it is, if one.
    at: Option<u32>,
}

impl<'t> Tok<'t> {
    const fn sign(text: &'t str) -> Tok<'t> {
        Tok {
            text,
            piece: Piece::Command,
            deep: DEEPEST,
            at: None,
        }
    }

    /// The name of a command, without its backslash.
    fn name(&self) -> &'t str {
        match self.piece {
            Piece::Command => self.text.strip_prefix('\\').unwrap_or(""),
            _ => "",
        }
    }
}

/// What an argument that is left out is, and a sign that is there or not.
const NO_VALUE: Tok = Tok::sign("\\NoValue");
const TRUE: Tok = Tok::sign("\\BooleanTrue");
const FALSE: Tok = Tok::sign("\\BooleanFalse");

/// A command made in another's body, for what is in it: `\given` of
/// `\Set{x \given x > 0}`.
#[derive(Debug, Clone)]
struct Local<'t> {
    arguments: usize,
    body: Vec<Tok<'t>>,
}

struct Reader<'t> {
    commands: &'t Commands,
    reading: Reading<'t>,
    /// The source's token read next, and the definition not yet passed.
    at: usize,
    definition: usize,
    /// Whether a comment was just read past.
    commented: bool,
    /// What is read before the source goes on, the next last.
    stack: Vec<Tok<'t>>,
    /// What was read for the use that is being read, to be put back where
    /// it is none.
    log: Vec<Tok<'t>>,
    keeps: bool,
    out: String,
    lines: Lines,
    /// How many uses are still read, and how many pieces they may come to.
    left: usize,
    pieces: usize,
    /// How many conditions, and how many options, had no end.
    unended: usize,
    open: usize,
    /// Whether what is written now is in a formula, and one of its own line.
    math: bool,
    display: bool,
    /// The conditions open now: whether each was decided here.
    conditions: Vec<bool>,
    /// The project's environments open now, with what they were given.
    opened: Vec<(&'t str, Vec<Vec<Tok<'t>>>)>,
    local: HashMap<&'t str, Local<'t>>,
    /// Which of the source's pieces were used; the last that was, for the
    /// first time, with how many uses were left then; and the commands that
    /// are left as they are, as they go on for ever.
    used: Vec<bool>,
    last: (&'t str, usize),
    never: &'t [String],
}

impl<'t> Reader<'t> {
    fn next(&mut self) -> Option<Tok<'t>> {
        let tok = match self.stack.pop() {
            Some(tok) => tok,
            None => self.of_the_source()?,
        };
        if self.keeps {
            self.log.push(tok);
        }
        Some(tok)
    }

    /// The next piece of the source, its comments and definitions left out.
    fn of_the_source(&mut self) -> Option<Tok<'t>> {
        loop {
            let at = self.at;
            let token = *self.reading.tokens.get(at)?;
            while let Some(definition) = self.reading.definitions.get(self.definition)
                && (definition.nested || definition.after <= at)
            {
                self.definition += 1;
            }
            if let Some(definition) = self.reading.definitions.get(self.definition)
                && definition.at == at
            {
                self.at = definition.after.max(at + 1);
                continue;
            }
            self.at += 1;
            let mut text = self.reading.text(at);
            if token.piece == Piece::Comment {
                // With the end of its line, and what the next is set in by:
                // in a word cut by one there is no space.
                self.commented = true;
                continue;
            }
            if std::mem::take(&mut self.commented)
                && token.piece == Piece::Text
                && text.starts_with(['\n', '\r'])
            {
                text = text.trim_start();
                if text.is_empty() {
                    continue;
                }
            }
            return Some(Tok {
                text,
                piece: token.piece,
                deep: 0,
                at: u32::try_from(at).ok(),
            });
        }
    }

    /// Puts the piece read last back, from its byte `from` on.
    fn back(&mut self, tok: Tok<'t>, from: usize) {
        match from {
            0 => {
                self.log.pop();
            }
            _ => {
                if let Some(last) = self.log.last_mut() {
                    last.text = &last.text[..from];
                }
            }
        }
        self.stack.push(Tok {
            text: &tok.text[from..],
            ..tok
        });
    }

    /// Puts back all that was read since the log was `mark` long.
    fn rewind(&mut self, mark: usize) {
        while self.log.len() > mark {
            if let Some(tok) = self.log.pop() {
                self.stack.push(tok);
            }
        }
    }

    /// The next piece that is no space; of words, from the first on.
    fn solid(&mut self) -> Option<Tok<'t>> {
        loop {
            let tok = self.next()?;
            if tok.piece != Piece::Text {
                return Some(tok);
            }
            let blank = tok.text.len() - tok.text.trim_start().len();
            if blank == tok.text.len() {
                continue;
            }
            if blank > 0 {
                self.back(tok, blank);
                return self.next();
            }
            return Some(tok);
        }
    }

    /// What [`Reader::solid`] would read, left where it is.
    fn ahead(&mut self) -> Option<Tok<'t>> {
        let mark = self.log.len();
        let tok = self.solid();
        self.rewind(mark);
        tok
    }

    /// One sign: a letter, or a piece that is none of words.
    fn sign(&mut self) -> Option<Tok<'t>> {
        let tok = self.solid()?;
        if tok.piece != Piece::Text {
            return Some(tok);
        }
        let letter = tok.text.chars().next()?.len_utf8();
        if letter < tok.text.len() {
            self.back(tok, letter);
        }
        Some(Tok {
            text: &tok.text[..letter],
            ..tok
        })
    }

    /// The rest of the group whose `{` was read: all before its `}`.
    fn rest_of_group(&mut self, open: Tok<'t>) -> Option<Vec<Tok<'t>>> {
        // (One that is never closed would take the rest of the file.)
        if let Some(at) = open.at {
            self.reading.pair(at as usize)?;
        }
        let mut inner = Vec::new();
        let mut depth = 0usize;
        loop {
            let tok = self.next()?;
            match tok.piece {
                Piece::Open => depth += 1,
                Piece::Close if depth == 0 => return Some(inner),
                Piece::Close => depth -= 1,
                _ => {}
            }
            inner.push(tok);
        }
    }

    /// One argument: a group's inside, or the next sign or command alone.
    fn one(&mut self) -> Option<Vec<Tok<'t>>> {
        let tok = self.sign()?;
        match tok.piece {
            Piece::Open => self.rest_of_group(tok),
            Piece::Text
            | Piece::Command
            | Piece::Parameter
            | Piece::BracketOpen
            | Piece::BracketClose => Some(vec![tok]),
            _ => None,
        }
    }

    /// `{ … }`, where it is what comes next.
    fn group(&mut self) -> Option<Vec<Tok<'t>>> {
        let mark = self.log.len();
        let inner = match self.solid() {
            Some(tok) if tok.piece == Piece::Open => self.rest_of_group(tok),
            _ => None,
        };
        if inner.is_none() {
            self.rewind(mark);
        }
        inner
    }

    /// `[ … ]`, where it is what comes next.
    fn option(&mut self) -> Option<Vec<Tok<'t>>> {
        let mark = self.log.len();
        if self.ahead()?.piece != Piece::BracketOpen {
            return None;
        }
        let inner = self.in_brackets();
        if inner.is_none() {
            self.open += 1;
            self.rewind(mark);
        }
        inner
    }

    /// How many pieces what ends at a sign is looked through for.
    fn reach(&self) -> usize {
        match self.open < MOST_UNENDED {
            true => REACH,
            false => SHORT_REACH,
        }
    }

    fn in_brackets(&mut self) -> Option<Vec<Tok<'t>>> {
        if self.solid()?.piece != Piece::BracketOpen {
            return None;
        }
        let (mut inner, mut depth, mut braces) = (Vec::new(), 0usize, 0usize);
        while inner.len() < self.reach() {
            let tok = self.next()?;
            match tok.piece {
                Piece::Blank => return None,
                Piece::Open => braces += 1,
                Piece::Close if braces == 0 => return None,
                Piece::Close => braces -= 1,
                Piece::BracketOpen if braces == 0 => depth += 1,
                Piece::BracketClose if braces == 0 && depth == 0 => return Some(inner),
                Piece::BracketClose if braces == 0 => depth -= 1,
                _ => {}
            }
            inner.push(tok);
        }
        None
    }

    /// Past `sign`, where it is what comes next.
    fn past(&mut self, sign: &str) -> bool {
        let mark = self.log.len();
        let found = match self.solid() {
            Some(tok) if tok.text == sign => true,
            Some(tok) if tok.piece == Piece::Text && tok.text.starts_with(sign) => {
                self.back(tok, sign.len());
                true
            }
            _ => false,
        };
        if !found {
            self.rewind(mark);
        }
        found
    }

    /// What stands between the signs `open` and `close`, where the first
    /// comes next.
    fn between(&mut self, open: char, close: char) -> Option<Vec<Tok<'t>>> {
        let mut sign = [0; 4];
        if !self.past(open.encode_utf8(&mut sign)) {
            return None;
        }
        let mut depth = 0usize;
        self.up_to(|tok| {
            if !matches!(
                tok.piece,
                Piece::Text | Piece::BracketOpen | Piece::BracketClose
            ) {
                return None;
            }
            for (i, c) in tok.text.char_indices() {
                match c {
                    _ if c == close && depth == 0 => return Some(i..i + c.len_utf8()),
                    _ if c == close => depth -= 1,
                    _ if c == open => depth += 1,
                    _ => {}
                }
            }
            None
        })
    }

    /// All before what `found` finds in a piece that is in no group.
    fn up_to(
        &mut self,
        mut found: impl FnMut(&Tok<'t>) -> Option<Range<usize>>,
    ) -> Option<Vec<Tok<'t>>> {
        let (mut inner, mut braces) = (Vec::new(), 0usize);
        while inner.len() < self.reach() {
            let tok = self.next()?;
            match tok.piece {
                Piece::Blank => return None,
                Piece::Open => braces += 1,
                Piece::Close if braces == 0 => return None,
                Piece::Close => braces -= 1,
                _ if braces == 0 => {
                    if let Some(bytes) = found(&tok) {
                        if bytes.start > 0 {
                            inner.push(Tok {
                                text: &tok.text[..bytes.start],
                                ..tok
                            });
                        }
                        if bytes.end < tok.text.len() {
                            self.back(tok, bytes.end);
                        }
                        return Some(inner);
                    }
                }
                _ => {}
            }
            inner.push(tok);
        }
        None
    }

    /// What a command is given, as `takes` reads it. `None` where one it
    /// needs is missing.
    fn given(&mut self, takes: &'t [Takes], deep: u8) -> Option<Vec<Vec<Tok<'t>>>> {
        let mut given = Vec::new();
        for take in takes {
            let or = |found: Option<Vec<Tok<'t>>>, default: &'t Option<Cut>| {
                found.unwrap_or_else(|| match default {
                    Some(default) => default.tokens(deep + 1).collect(),
                    None => vec![NO_VALUE],
                })
            };
            match take {
                Takes::One => given.push(self.one()?),
                Takes::Option(default) => {
                    let found = self.option();
                    given.push(or(found, default));
                }
                Takes::Group(default) => {
                    let found = self.group();
                    given.push(or(found, default));
                }
                Takes::Between(open, close, default) => {
                    let mark = self.log.len();
                    let found = self.between(*open, *close);
                    if found.is_none() {
                        self.open += usize::from(self.log.len() > mark);
                        self.rewind(mark);
                    }
                    given.push(or(found, default));
                }
                Takes::Sign(sign) => {
                    let there = self.past(sign);
                    given.push(vec![if there { TRUE } else { FALSE }]);
                }
                Takes::Scripts(signs) => {
                    let first = given.len();
                    given.extend(signs.iter().map(|_| vec![NO_VALUE]));
                    let mut sign = [0; 4];
                    while let Some(which) =
                        (0..signs.len()).find(|&n| self.past(signs[n].encode_utf8(&mut sign)))
                    {
                        given[first + which] = self.one()?;
                    }
                }
                Takes::Until(sign) => {
                    let found = self.up_to(|tok| match tok.text == sign {
                        true => Some(0..tok.text.len()),
                        false if tok.piece == Piece::Text => {
                            let at = tok.text.find(sign.as_str())?;
                            Some(at..at + sign.len())
                        }
                        false => None,
                    });
                    let Some(mut found) = found else {
                        self.open += 1;
                        return None;
                    };
                    // (The space after the command's name is none of it.)
                    if let Some(first) = found.first_mut()
                        && first.piece == Piece::Text
                    {
                        first.text = first.text.trim_start();
                    }
                    given.push(found);
                }
                Takes::Literal(sign) => {
                    if !self.past(sign) {
                        return None;
                    }
                }
            }
        }
        Some(given)
    }

    /// Reads the use of a command, or writes it as it is where it is none.
    fn command(&mut self, tok: Tok<'t>) {
        let of_the_source = tok.at.and_then(|at| self.used.get_mut(at as usize));
        if let Some(used) = of_the_source
            && !std::mem::replace(used, true)
        {
            self.last = (tok.text, self.left);
        }
        self.keeps = true;
        self.log.clear();
        let made = self.used(tok);
        match made {
            Some(made) => {
                self.log.clear();
                self.pieces = self.pieces.saturating_sub(made.len());
                if self.pieces == 0 {
                    self.left = 0;
                }
                self.stack.extend(made.into_iter().rev());
            }
            None => {
                self.rewind(0);
                self.write(tok);
            }
        }
        self.keeps = false;
    }

    /// The command the source used last, where it goes on for ever.
    fn endless(&self) -> Option<&'t str> {
        let (name, left) = self.last;
        let uses = left.saturating_sub(self.left);
        let endless = uses > MOST_EACH && self.never.len() < MOST_ENDLESS;
        (endless && !self.never.iter().any(|never| never == name)).then_some(name)
    }

    /// What the use of `tok` stands for, what it is given read.
    fn used(&mut self, tok: Tok<'t>) -> Option<Vec<Tok<'t>>> {
        let name = tok.name();
        if self.never.iter().any(|never| never == tok.text) {
            return None;
        }
        if let Some(local) = self.local.get(tok.text) {
            let local = local.clone();
            let mut given = Vec::new();
            for _ in 0..local.arguments {
                given.push(self.one()?);
            }
            self.left = self.left.saturating_sub(1);
            let body = local.body.into_iter().map(|piece| Tok {
                deep: piece.deep.max(tok.deep + 1),
                ..piece
            });
            return Some(filled(body, &given));
        }
        if matches!(name, "begin" | "end") {
            return self.environment(name == "begin", tok.deep);
        }
        let commands = self.commands;
        if let Some(command) = commands.commands.get(tok.text) {
            // (A name that says no more than itself goes on for ever.)
            let of_itself = tok.deep > 1
                && command.body.uses(tok.text)
                && !["\\@if", "\\if", "\\If"]
                    .iter()
                    .any(|word| command.body.text.contains(word));
            // One that takes a file in is read as that: the import graph has
            // it by what it is written with (`\olimport[sets]{one}`).
            let takes_in =
                super::outline::loads(name) && super::outline::takes_a_file_in(&command.body.text);
            if of_itself || takes_in {
                return None;
            }
            self.left = self.left.saturating_sub(1);
            return self.called(command, tok);
        }
        if SILENT.contains(&name) {
            return Some(Vec::new());
        }
        if let Some(count) = takes(name) {
            return self.in_braces(tok, count);
        }
        self.by_latex(name, tok.deep)
    }

    /// A command of LaTeX's, what it is given in braces. `None` where none of
    /// that is a command of the project's, and so is right as it is.
    fn in_braces(&mut self, tok: Tok<'t>, count: usize) -> Option<Vec<Tok<'t>>> {
        let sign = |text: &'static str, piece: Piece| Tok {
            text,
            piece,
            deep: tok.deep,
            at: None,
        };
        let mut out = vec![Tok {
            deep: DEEPEST,
            ..tok
        }];
        if matches!(tok.name(), "sqrt" | "inferrule" | "operatorname") {
            if self.past("*") {
                out.push(sign("*", Piece::Text));
            }
            if let Some(option) = self.option() {
                out.push(sign("[", Piece::BracketOpen));
                out.extend(option);
                out.push(sign("]", Piece::BracketClose));
            }
        }
        let mut any = false;
        for n in 1..=count {
            let next = self.ahead()?;
            let own = next.piece == Piece::Command
                && (self.local.contains_key(next.text)
                    || self.commands.commands.contains_key(next.text));
            if n == count && !own && !any {
                return None;
            }
            any |= own;
            let given = match own {
                true => {
                    let own = self.solid()?;
                    self.used(own)?
                }
                false => self.one()?,
            };
            out.push(sign("{", Piece::Open));
            out.extend(given);
            out.push(sign("}", Piece::Close));
        }
        Some(out)
    }

    /// The body of a project's command, with what it is given in it.
    fn called(&mut self, command: &'t Command, tok: Tok<'t>) -> Option<Vec<Tok<'t>>> {
        let deep = tok.deep + 1;
        if command.alias {
            // The one LaTeX has by that name, where the project makes
            // another of it by this one.
            let of = command.body.text.as_str();
            let made_by_it = self
                .commands
                .commands
                .get(of)
                .is_some_and(|made| made.body.uses(tok.text));
            let deep = if made_by_it { DEEPEST } else { deep };
            return Some(command.body.tokens(deep).collect());
        }
        let Some(pair) = &command.pair else {
            let given = self.given(&command.takes, tok.deep)?;
            return Some(filled(command.body.tokens(deep), &given));
        };
        let tall = self.past("*");
        let size = if tall { None } else { self.option() };
        let size = size.and_then(|size| size.into_iter().find(|t| t.piece == Piece::Command));
        let given = self.given(&command.takes, tok.deep)?;
        let mut out: Vec<Tok> = filled(pair.before.tokens(deep), &given);
        if tall {
            out.push(Tok::sign("\\left"));
        }
        out.extend(size);
        out.extend(pair.left.tokens(deep));
        // (A space keeps a letter after a command's name apart from it.)
        for piece in filled(command.body.tokens(deep), &given) {
            match piece.text == "\\delimsize" {
                true if tall => out.push(Tok::sign("\\middle")),
                true => out.extend(size),
                false => out.push(piece),
            }
        }
        if tall {
            out.push(Tok::sign("\\right"));
        }
        out.extend(size);
        out.extend(pair.right.tokens(deep));
        out.extend(filled(pair.after.tokens(deep), &given));
        Some(out)
    }

    /// What begins or ends an environment the project makes of others.
    fn environment(&mut self, begins: bool, deep: u8) -> Option<Vec<Tok<'t>>> {
        let name = self.group()?;
        let [Tok { text: name, .. }] = name.as_slice() else {
            return None;
        };
        let name = name.trim();
        if read::is_math(name) {
            (self.math, self.display) = (begins, begins);
        }
        let commands = self.commands;
        let (name, made) = commands.environments.get_key_value(name)?;
        let (first, last) = made.round.as_ref()?;
        self.left = self.left.saturating_sub(1);
        if begins {
            let given = self.given(&made.takes, deep)?;
            let out = filled(first.tokens(deep + 1), &given);
            self.opened.push((name, given));
            return Some(out);
        }
        let given = match self.opened.iter().rposition(|(open, _)| open == name) {
            Some(at) => self.opened.swap_remove(at).1,
            None => Vec::new(),
        };
        Some(filled(last.tokens(deep + 1), &given))
    }

    /// What LaTeX's own commands that choose between two texts choose.
    fn by_latex(&mut self, name: &'t str, deep: u8) -> Option<Vec<Tok<'t>>> {
        if let Some(asked) = name
            .strip_prefix("If")
            .filter(|_| read::asks_of(name).is_none())
        {
            let (asked, branches) = ["TF", "T", "F"]
                .iter()
                .find_map(|end| Some((asked.strip_suffix(end)?, *end)))?;
            let of = match asked {
                "NoValue" | "Value" | "Boolean" | "Blank" => self.one()?,
                _ => return None,
            };
            let is = |sign: Tok| matches!(of.as_slice(), [one] if one.text == sign.text);
            let holds = match asked {
                "NoValue" => is(NO_VALUE),
                "Value" => !is(NO_VALUE),
                "Boolean" => is(TRUE),
                _ => said(&of).trim().is_empty(),
            };
            let first = self.one()?;
            return Some(match (branches, holds) {
                ("TF", true) => {
                    self.one()?;
                    first
                }
                ("TF", false) => self.one()?,
                ("T", true) | ("F", false) => first,
                _ => Vec::new(),
            });
        }
        match name {
            "@ifnextchar" | "kernel@ifnextchar" | "new@ifnextchar" | "@ifstar" => {
                let sign = match name {
                    "@ifstar" => None,
                    _ => Some(*self.one()?.first()?),
                };
                let (yes, no) = (self.one()?, self.one()?);
                let holds = match sign {
                    None => self.past("*"),
                    Some(sign) => self.ahead().is_some_and(|next| match sign.text {
                        "\\bgroup" => next.piece == Piece::Open,
                        "\\egroup" => next.piece == Piece::Close,
                        _ => {
                            next.text == sign.text
                                || next.piece == Piece::Text && next.text.starts_with(sign.text)
                        }
                    }),
                };
                Some(if holds { yes } else { no })
            }
            "ifblank" | "ifstrempty" | "@ifempty" | "notblank" | "@ifnotempty" => {
                let blank = said(&self.one()?).trim().is_empty();
                let yes = self.one()?;
                let no = match name {
                    "@ifnotempty" => Vec::new(),
                    _ => self.one()?,
                };
                Some(
                    match blank == matches!(name, "ifblank" | "ifstrempty" | "@ifempty") {
                        true => yes,
                        false => no,
                    },
                )
            }
            "ifstrequal" => {
                let (a, b) = (said(&self.one()?), said(&self.one()?));
                let (yes, no) = (self.one()?, self.one()?);
                Some(if a.trim() == b.trim() { yes } else { no })
            }
            "ifbool" | "iftoggle" => {
                let switch = said(&self.one()?);
                let holds = self.switch(&switch);
                Some(either(holds, self.one()?, self.one()?))
            }
            "ifthenelse" => {
                let asked = said(&self.one()?);
                let holds = self.holds(&asked);
                Some(either(holds, self.one()?, self.one()?))
            }
            // Each of a list: `\docsvlist{a, b}` is `\do{a}\do{b}`.
            "docsvlist" | "forcsvlist" => {
                let sign = |text: &'static str, piece: Piece| Tok {
                    text,
                    piece,
                    deep: deep + 1,
                    at: None,
                };
                let does = match name {
                    "docsvlist" => vec![sign("\\do", Piece::Command)],
                    _ => self.one()?,
                };
                let mut out = Vec::new();
                for each in listed_pieces(self.one()?) {
                    out.extend(&does);
                    out.push(sign("{", Piece::Open));
                    out.extend(each);
                    out.push(sign("}", Piece::Close));
                }
                Some(out)
            }
            "@firstoftwo" => {
                let first = self.one()?;
                self.one()?;
                Some(first)
            }
            "@secondoftwo" => {
                self.one()?;
                self.one()
            }
            "@firstofone" | "unexpanded" => self.one(),
            "@gobble" => {
                self.one()?;
                Some(Vec::new())
            }
            "mathchoice" => {
                let (display, line) = (self.one()?, self.one()?);
                self.one()?;
                self.one()?;
                Some(if self.display { display } else { line })
            }
            "else" => match self.conditions.last() {
                Some(true) => {
                    while self.skipped()? {}
                    self.conditions.pop();
                    Some(Vec::new())
                }
                _ => None,
            },
            "fi" => match self.conditions.pop() {
                Some(true) => Some(Vec::new()),
                _ => None,
            },
            _ if read::asks_of(name).is_some() => {
                for _ in 0..read::asks_of(name)? {
                    self.one()?;
                }
                Some(either(None, self.one()?, self.one()?))
            }
            _ if read::opens_condition(name) => {
                let mark = self.log.len();
                let holds = match self.condition(name) {
                    Some(false) => self.skipped().map(|other| (false, other)),
                    Some(true) => Some((true, true)),
                    None => None,
                };
                match holds {
                    Some((_, open)) => {
                        if open {
                            self.conditions.push(true);
                        }
                        Some(Vec::new())
                    }
                    None => {
                        self.rewind(mark);
                        self.conditions.push(false);
                        None
                    }
                }
            }
            _ if deep > 0 => self.defined(name),
            _ => None,
        }
    }

    fn switch(&self, name: &str) -> Option<bool> {
        self.commands.switches.get(name.trim()).copied()
    }

    /// Whether a condition holds, where that can be said.
    fn condition(&mut self, name: &str) -> Option<bool> {
        match name {
            "iftrue" => Some(true),
            "iffalse" => Some(false),
            "ifmmode" => Some(self.math),
            "ifhmode" => Some(!self.math),
            "ifvmode" => Some(false),
            "ifinner" if self.math => Some(!self.display),
            "ifx" | "if" => {
                let (a, mut b) = (self.sign()?, self.sign()?);
                // `\if\relax\detokenize{#1}\relax`: whether it is empty.
                if b.text == "\\detokenize" {
                    match self.one()?.first() {
                        Some(_) if a.text == "\\relax" => return Some(false),
                        Some(_) => return None,
                        None => b = self.sign()?,
                    }
                }
                let command = |tok: Tok| {
                    tok.piece == Piece::Command && !matches!(tok.text, "\\relax" | "\\\\")
                };
                match a.text == b.text {
                    true => Some(true),
                    // Two names may be one command's.
                    false if command(a) && command(b) => None,
                    false => Some(false),
                }
            }
            _ => self.switch(name.strip_prefix("if")?),
        }
    }

    /// Whether what `\ifthenelse` asks holds: whether two texts are equal,
    /// or a switch is set.
    fn holds(&self, asked: &str) -> Option<bool> {
        let asked = asked.trim();
        if let Some(rest) = asked.strip_prefix("\\NOT").or(asked.strip_prefix("\\not")) {
            return self.holds(rest).map(|holds| !holds);
        }
        let cut = Reading::new(asked);
        let mut arguments = cut.arguments(0);
        let mut text = || arguments.group().map(|g| cut.inside(g).trim().to_string());
        match cut.command(0) {
            "equal" => {
                let (a, b) = (text()?, text()?);
                match a == b {
                    true => Some(true),
                    false if a.contains('\\') || b.contains('\\') => None,
                    false => Some(false),
                }
            }
            "isempty" => Some(text()?.is_empty()),
            "boolean" => self.switch(&text()?),
            _ => None,
        }
    }

    /// Past the branch of a condition that is not read: whether another
    /// begins there, or `None` where it has no end.
    fn skipped(&mut self) -> Option<bool> {
        if self.unended >= MOST_UNENDED {
            return None;
        }
        let mut depth = 0usize;
        while let Some(tok) = self.next() {
            match tok.name() {
                "fi" if depth == 0 => return Some(false),
                "fi" => depth -= 1,
                "else" if depth == 0 => return Some(true),
                name if read::opens_condition(name) => depth += 1,
                _ => {}
            }
        }
        self.unended += 1;
        None
    }

    /// A command that is made in another's body, for what is after it there.
    fn defined(&mut self, name: &str) -> Option<Vec<Tok<'t>>> {
        let (latex, plain) = match name {
            "newcommand" | "renewcommand" | "providecommand" | "DeclareRobustCommand" => {
                (true, false)
            }
            "def" | "gdef" | "edef" | "xdef" => (false, true),
            "let" => (false, false),
            _ => return None,
        };
        self.past("*");
        let mut made = self.sign()?;
        if made.piece == Piece::Open {
            let inner = self.rest_of_group(made)?;
            made = *inner.iter().find(|tok| tok.piece == Piece::Command)?;
        }
        if made.piece != Piece::Command {
            return None;
        }
        let local = if latex {
            let arguments = match self.option() {
                Some(count) => said(&count).trim().parse().ok()?,
                None => 0,
            };
            if self.option().is_some() {
                return None;
            }
            Local {
                arguments,
                body: self.one()?,
            }
        } else if plain {
            let mut arguments = 0;
            while self.ahead()?.piece == Piece::Parameter {
                self.solid()?;
                arguments += 1;
            }
            let mut body = self.group()?;
            let before = matches!(name, "edef" | "xdef") && arguments == 0;
            if before && body.iter().any(|tok| tok.text == made.text) {
                // What it was goes into what it is.
                let before = self.was(made.text);
                let with = |tok: Tok<'t>| match tok.text == made.text {
                    true => before.clone(),
                    false => vec![tok],
                };
                body = body.into_iter().flat_map(with).collect();
                if body.len() > LONGEST_LOCAL {
                    return None;
                }
            }
            Local { arguments, body }
        } else {
            self.past("=");
            Local {
                arguments: 0,
                body: vec![Tok {
                    deep: DEEPEST,
                    ..self.sign()?
                }],
            }
        };
        self.local.insert(made.text, local);
        Some(Vec::new())
    }

    /// What the command `name` stands for now, if it takes nothing.
    fn was(&self, name: &str) -> Vec<Tok<'t>> {
        if let Some(local) = self.local.get(name) {
            return local.body.clone();
        }
        let commands = self.commands;
        match commands.commands.get(name) {
            Some(made) if made.takes.is_empty() && made.pair.is_none() => {
                made.body.tokens(1).collect()
            }
            _ => Vec::new(),
        }
    }

    fn write(&mut self, tok: Tok<'t>) {
        if tok.piece == Piece::Math {
            let opens = match tok.text {
                "\\(" | "\\[" => true,
                "\\)" | "\\]" => false,
                _ => !self.math,
            };
            self.math = opens;
            self.display = opens && matches!(tok.text, "$$" | "\\[");
        }
        // Two ends of lines with only a command that says nothing between
        // them are none of a paragraph.
        let mut text = tok.text;
        if tok.piece == Piece::Text {
            let solid = text.trim_start();
            let written = self.out.trim_end().len();
            if text[..text.len() - solid.len()].contains('\n') && self.out[written..].contains('\n')
            {
                text = solid;
            }
        }
        join(&mut self.out, text);
        let at = self.out.len() - text.len();
        self.lines.written(text, at, self.reading.source);
    }
}

/// Of the two texts of a condition the one that is chosen: where nothing
/// here says which, the first, unless only the other says anything.
fn either<'t>(holds: Option<bool>, yes: Vec<Tok<'t>>, no: Vec<Tok<'t>>) -> Vec<Tok<'t>> {
    match holds.unwrap_or_else(|| !said(&yes).trim().is_empty()) {
        true => yes,
        false => no,
    }
}

/// What stands between the commas of `pieces`, where anything does.
fn listed_pieces(pieces: Vec<Tok>) -> Vec<Vec<Tok>> {
    let mut out = vec![Vec::new()];
    let mut depth = 0usize;
    for tok in pieces {
        match tok.piece {
            Piece::Open => depth += 1,
            Piece::Close => depth = depth.saturating_sub(1),
            _ => {}
        }
        let parts = match tok.piece {
            Piece::Text if depth == 0 => tok.text.split(',').collect(),
            _ => vec![tok.text],
        };
        for (i, part) in parts.into_iter().enumerate() {
            if i > 0 {
                out.push(Vec::new());
            }
            if let Some(last) = out.last_mut() {
                let text = match last.is_empty() {
                    true => part.trim_start(),
                    false => part,
                };
                if !text.is_empty() {
                    last.push(Tok { text, ..tok });
                }
            }
        }
    }
    out.retain(|part| !part.is_empty());
    out
}

/// `pieces` as they are written.
fn said(pieces: &[Tok]) -> String {
    let mut out = String::new();
    for piece in pieces {
        join(&mut out, piece.text);
    }
    out
}

/// A body with what it is given in the places of `#1`, `#2`.
fn filled<'t>(body: impl Iterator<Item = Tok<'t>>, given: &[Vec<Tok<'t>>]) -> Vec<Tok<'t>> {
    let mut out = Vec::new();
    for piece in body {
        if piece.piece != Piece::Parameter {
            out.push(piece);
            continue;
        }
        match piece.text.strip_prefix('#') {
            // Of a command made in the body.
            Some(inner) if inner.starts_with('#') => out.push(Tok {
                text: inner,
                ..piece
            }),
            Some(number) => {
                let number: usize = number.parse().unwrap_or(0);
                if let Some(given) = number.checked_sub(1).and_then(|n| given.get(n)) {
                    out.extend(given);
                }
            }
            None => {}
        }
    }
    out
}

/// The packages a file loads, and its class.
fn loaded<'a>(reading: &Reading<'a>) -> Vec<&'a str> {
    let mut out = Vec::new();
    for at in 0..reading.tokens.len() {
        if !matches!(
            reading.command(at),
            "usepackage" | "RequirePackage" | "documentclass" | "LoadClass"
        ) {
            continue;
        }
        let mut arguments = reading.arguments(at);
        arguments.option();
        if let Some(names) = arguments.short() {
            out.extend(reading.inside(names).split(',').map(str::trim));
        }
    }
    out
}

/// The language a file sets its document in: what `babel` is loaded with, or
/// a class or a package made for one.
fn language(reading: &Reading) -> Option<&'static str> {
    let named = |name: &str| {
        Some(match name.trim() {
            "english" | "american" | "british" | "UKenglish" | "USenglish" => "en",
            "french" | "francais" | "frenchb" | "acadian" => "fr",
            "german" | "ngerman" | "austrian" | "naustrian" => "de",
            "spanish" => "es",
            "italian" => "it",
            "portuguese" | "brazilian" | "brazil" | "portuges" => "pt",
            "russian" => "ru",
            "japanese" => "ja",
            "korean" => "ko",
            "chinese" | "chinese-simplified" => "zh",
            _ => return None,
        })
    };
    let mut found = None;
    for at in 0..reading.tokens.len() {
        let command = reading.command(at);
        if !matches!(
            command,
            "documentclass"
                | "LoadClass"
                | "usepackage"
                | "RequirePackage"
                | "setmainlanguage"
                | "setdefaultlanguage"
        ) {
            continue;
        }
        let mut arguments = reading.arguments(at);
        let options = arguments.option().map_or("", |g| reading.inside(g));
        let Some(names) = arguments.short().map(|g| reading.inside(g)) else {
            continue;
        };
        if command.starts_with("set") {
            found = named(names).or(found);
            continue;
        }
        let main = options
            .split(',')
            .find_map(|o| o.trim().strip_prefix("main="));
        for name in names.split(',').map(str::trim) {
            found = match name {
                "ctex" | "ctexart" | "ctexbook" | "ctexrep" | "ctexbeamer" | "xeCJK" => Some("zh"),
                "kotex" => Some("ko"),
                "luatexja" | "jsarticle" | "jsbook" | "ltjsarticle" | "ltjsbook"
                | "bxjsarticle" | "jlreq" => Some("ja"),
                // The last it is given is the one it begins in.
                "babel" => main
                    .and_then(named)
                    .or_else(|| options.split(',').filter_map(named).next_back())
                    .or(found),
                _ => found,
            };
        }
    }
    found
}

/// `text` put after `out`: with a space between, where it would go on a
/// command's name.
pub(crate) fn join(out: &mut String, text: &str) {
    /// How long a command's name is at most.
    const LONGEST: usize = 80;
    if text.starts_with(|c: char| c.is_ascii_alphabetic()) {
        let name = out
            .bytes()
            .rev()
            .take(LONGEST)
            .take_while(|b| b.is_ascii_alphabetic() || *b == b'@')
            .count();
        let before = &out[..out.len() - name];
        let slashes = before.bytes().rev().take_while(|b| *b == b'\\').count();
        if name > 0 && slashes % 2 == 1 {
            out.push(' ');
        }
    }
    out.push_str(text);
}

/// `text` cut at the commas that are in no group of its own.
fn listed(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut from) = (0usize, 0);
    for (i, c) in text.char_indices() {
        match c {
            '{' | '[' => depth += 1,
            '}' | ']' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                out.push(&text[from..i]);
                from = i + 1;
            }
            _ => {}
        }
    }
    out.push(&text[from..]);
    out
}

/// What `{a, b}` holds; of anything else, itself.
fn unbraced(text: &str) -> &str {
    let text = text.trim();
    let cut = Reading::new(text);
    let last = cut.tokens.len().saturating_sub(1);
    match cut.pair(0) == Some(last) && last > 0 {
        true => cut.inside(Group {
            open: 0,
            close: last,
        }),
        false => text,
    }
}

/// What a definition makes of its command: `None` where only a run of TeX
/// can say.
fn command(reading: &Reading, definition: &Definition) -> Option<Command> {
    let by = reading.command(definition.at);
    if by.contains(':') {
        return None;
    }
    let body = &reading.source[reading.span(&definition.body)];
    let mut arguments = reading.arguments(definition.at);
    let starred = arguments.star();
    let name = arguments.named_command()?;
    let one = |count: usize| vec![Takes::One; count];
    let mut out = Command {
        takes: Vec::new(),
        body: Cut::default(),
        pair: None,
        alias: false,
    };
    match by {
        "DeclareMathOperator" => {
            let star = if starred { "*" } else { "" };
            out.body = Cut::new(&format!("\\operatorname{star}{{{body}}}"));
        }
        "DeclareTextFontCommand" => {
            out.takes = one(1);
            out.body = Cut::new(&format!("{{{body} #1}}"));
        }
        "DeclareMathAlphabet" => {
            out.takes = one(1);
            let mut set = || arguments.group().map_or("", |g| reading.inside(g).trim());
            let (_, family, series, shape) = (set(), set(), set(), set());
            let has = |of: &[&str]| of.iter().any(|word| family.contains(word));
            let face = match (series, shape) {
                ("b" | "bx" | "sb", _) => "\\boldsymbol",
                _ if has(&["scr", "rsfs"]) => "\\mathscr",
                _ if has(&["cal", "cmsy", "pzc"]) => "\\mathcal",
                _ if has(&["frak", "goth", "euf"]) => "\\mathfrak",
                _ if has(&["msb", "bbm", "bbold", "dsrom"]) => "\\mathbb",
                _ if has(&["ss", "sf", "phv", "lmss"]) => "\\mathsf",
                _ if has(&["tt", "pcr"]) => "\\mathtt",
                (_, "it" | "sl") => "\\mathit",
                _ => "\\mathrm",
            };
            out.body = Cut::new(&format!("{face}{{#1}}"));
        }
        "DeclarePairedDelimiter" | "DeclarePairedDelimiterX" | "DeclarePairedDelimiterXPP" => {
            if let Some(count) = arguments.option() {
                out.takes = one(reading.inside(count).trim().parse().ok()?);
            }
            let mut part = || arguments.one_or_group().map(|text| Cut::new(&text));
            let mut pair = Pair {
                before: Cut::default(),
                left: Cut::default(),
                right: Cut::default(),
                after: Cut::default(),
            };
            if by.ends_with("XPP") {
                pair.before = part()?;
            }
            (pair.left, pair.right) = (part()?, part()?);
            if by.ends_with("XPP") {
                pair.after = part()?;
            }
            out.body = match by.ends_with('r') {
                true => {
                    out.takes = one(1);
                    Cut::new("#1")
                }
                false => part()?,
            };
            out.pair = Some(Box::new(pair));
        }
        "def" | "edef" | "gdef" | "xdef" => {
            let tokens = name + 1..definition.body.start.saturating_sub(1);
            for at in tokens {
                let text = reading.text(at).trim();
                match reading.tokens[at].piece {
                    Piece::Parameter => out.takes.push(Takes::One),
                    Piece::Comment => {}
                    _ if text.is_empty() => {}
                    // What stands after a parameter ends it.
                    _ => match out.takes.last_mut() {
                        Some(last) if *last == Takes::One => *last = Takes::Until(text.to_string()),
                        _ => out.takes.push(Takes::Literal(text.to_string())),
                    },
                }
            }
            out.body = Cut::new(body);
        }
        _ if by.contains("Document") && by != "DeclareDocumentMacro" => {
            out.takes = specified(reading.inside(arguments.group()?))?;
            out.body = Cut::new(body);
        }
        _ => {
            out.takes = one(definition.arguments);
            if let Some(default) = definition.default.clone() {
                let default = &reading.source[default];
                let defaults: Vec<(usize, &str)> = match by.ends_with("commandx") {
                    // `[1=a, 2={b,c}]`
                    true => listed(default)
                        .into_iter()
                        .filter_map(|part| part.split_once('='))
                        .filter_map(|(n, text)| Some((n.trim().parse().ok()?, unbraced(text))))
                        .collect(),
                    false => vec![(1, default)],
                };
                for (n, text) in defaults {
                    if let Some(take) = n.checked_sub(1).and_then(|n| out.takes.get_mut(n)) {
                        *take = Takes::Option(Some(Cut::new(text)));
                    }
                }
            }
            out.body = Cut::new(body);
        }
    }
    let text = &out.body.text;
    let asks = ASKS.iter().any(|word| text.contains(word))
        || out
            .body
            .pieces
            .iter()
            .any(|(piece, at)| *piece == Piece::Command && text[at.clone()].contains(':'));
    // (A name given itself is none: `\let\old\old`.)
    let itself = out.takes.is_empty() && text.trim() == &reading.source[definition.name.clone()];
    (text.len() <= LONGEST && !asks && !itself).then_some(out)
}

/// What a `\NewDocumentCommand`'s specification says it takes: `s o m`.
/// `None` for what cannot be read here.
fn specified(spec: &str) -> Option<Vec<Takes>> {
    let mut takes = Vec::new();
    let mut rest = spec.trim_start();
    /// A text in braces, or one sign.
    fn text<'a>(rest: &mut &'a str) -> Option<&'a str> {
        *rest = rest.trim_start();
        if !rest.starts_with('{') {
            let end = match rest.strip_prefix('\\') {
                Some(name) => {
                    let letters = name.bytes().take_while(u8::is_ascii_alphabetic).count();
                    1 + letters.max(1)
                }
                None => rest.chars().next()?.len_utf8(),
            };
            let (one, after) = rest.split_at_checked(end)?;
            *rest = after;
            return Some(one);
        }
        let mut depth = 0usize;
        for (i, c) in rest.char_indices() {
            match c {
                '{' => depth += 1,
                '}' if depth == 1 => {
                    let inner = &rest[1..i];
                    *rest = &rest[i + 1..];
                    return Some(inner);
                }
                '}' => depth -= 1,
                _ => {}
            }
        }
        None
    }
    while let Some(letter) = rest.chars().next() {
        rest = &rest[letter.len_utf8()..];
        match letter {
            '+' | '!' => {}
            c if c.is_whitespace() => {}
            '>' => {
                text(&mut rest)?;
            }
            'm' | 'v' => takes.push(Takes::One),
            'o' => takes.push(Takes::Option(None)),
            'O' => takes.push(Takes::Option(Some(Cut::new(text(&mut rest)?)))),
            's' => takes.push(Takes::Sign("*".to_string())),
            't' => takes.push(Takes::Sign(text(&mut rest)?.to_string())),
            'g' => takes.push(Takes::Group(None)),
            'G' => takes.push(Takes::Group(Some(Cut::new(text(&mut rest)?)))),
            'd' | 'D' | 'r' | 'R' => {
                let open = text(&mut rest)?.chars().next()?;
                let close = text(&mut rest)?.chars().next()?;
                let default = match letter.is_uppercase() {
                    true => Some(Cut::new(text(&mut rest)?)),
                    false => None,
                };
                takes.push(Takes::Between(open, close, default));
            }
            'e' => takes.push(Takes::Scripts(text(&mut rest)?.chars().collect())),
            'u' => takes.push(Takes::Until(text(&mut rest)?.to_string())),
            _ => return None,
        }
    }
    Some(takes)
}

/// What a definition makes of its environment.
fn environment(reading: &Reading, definition: &Definition) -> Environment {
    let begins = &reading.source[reading.span(&definition.body)];
    let ends = &reading.source[reading.span(&definition.closing)];
    // Of others, whole: what begins one in the first part, the second ends.
    // Any other is told by TeX alone, and what is in it is shown as it is.
    let count = |text: &str, word: &str| text.matches(word).count();
    let opened = count(begins, "\\begin{").checked_sub(count(begins, "\\end{"));
    let closed = count(ends, "\\end{").checked_sub(count(ends, "\\begin{"));
    let told = begins.len() + ends.len() < LONGEST
        && opened == closed
        && opened.is_some()
        && ![
            "\\if",
            "@",
            "\\csname",
            "\\list",
            "\\trivlist",
            "box",
            "\\hrule",
            "\\let",
        ]
        .iter()
        .any(|word| begins.contains(word) || ends.contains(word));
    let mut takes = vec![Takes::One; definition.arguments];
    if let (Some(first), Some(default)) = (takes.first_mut(), definition.default.clone()) {
        *first = Takes::Option(Some(Cut::new(&reading.source[default])));
    }
    if reading.command(definition.at).contains("Document") {
        let mut arguments = reading.arguments(definition.at);
        arguments.star();
        arguments.short();
        let spec = arguments.group().map(|g| reading.inside(g));
        takes = spec.and_then(specified).unwrap_or_default();
    }
    Environment {
        title: None,
        arguments: definition.arguments,
        takes,
        round: told.then(|| (Cut::new(begins), Cut::new(ends))),
    }
}

#[cfg(test)]
mod tests;
