//! A LaTeX file cut into its pieces: commands, groups, comments, formulas,
//! and what is taken as written.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

/// What a piece of a LaTeX file is to TeX.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Piece {
    /// Words and signs, and the spaces between them.
    Text,
    /// One blank line or more: where a paragraph ends. No formula in a line
    /// and no short argument reaches past it.
    Blank,
    /// `%` to the end of its line — or what is commented out whole: a
    /// `comment` environment, `\iffalse … \fi`, all after `\end{document}`.
    Comment,
    /// `\name`, or `\` and one sign.
    Command,
    /// `{` and `}`.
    Open,
    Close,
    /// `[` and `]`.
    BracketOpen,
    BracketClose,
    /// `$`, `$$`, `\(`, `\)`, `\[`, `\]`: a formula begins or ends.
    Math,
    /// `&`: a table's cells and an alignment's columns.
    Align,
    /// `#1`.
    Parameter,
    /// Text taken as it is written: a `\verb`'s, a listing's, an address.
    Raw,
}

/// A piece, and where it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Token {
    pub piece: Piece,
    pub start: usize,
    pub end: usize,
}

/// `{ … }` or `[ … ]`, by the indices of its two tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Group {
    pub open: usize,
    pub close: usize,
}

/// `\begin{name} … \end{name}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Environment {
    /// The bytes of its name.
    pub name: Range<usize>,
    /// The token of its `\begin`.
    pub begin: usize,
    /// Its body's first token.
    pub body: usize,
    /// The token of its `\end` — or, where it has none, of what it ends
    /// before: the `\end` of what holds it, the next section, the file's
    /// end.
    pub end: usize,
    /// The token after its `\end{name}`.
    pub after: usize,
    /// Whether it has an `\end`.
    pub closed: bool,
}

/// What a definition defines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Defines {
    /// A command: `\newcommand`, `\def`, `\DeclareMathOperator`.
    Command,
    /// Another name of a command: `\let`.
    Alias,
    /// An environment: `\newenvironment`, `\newtcolorbox`.
    Environment,
    /// An environment of numbered statements: `\newtheorem`.
    Theorem,
}

/// A command or an environment a file defines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Definition {
    pub defines: Defines,
    /// The bytes of its name, a command's with its backslash.
    pub name: Range<usize>,
    /// The token of the command that defines it.
    pub at: usize,
    /// The token after it.
    pub after: usize,
    /// How many arguments it takes, as far as its definition says.
    pub arguments: usize,
    /// What its first argument is where it is left out (`[1]` of
    /// `\newcommand{\norm}[2][1]{…}`), in bytes.
    pub default: Option<Range<usize>>,
    /// What a use of it is replaced by: its body's tokens — an
    /// environment's `\begin` part — without the braces around them.
    pub body: Range<usize>,
    /// An environment's `\end` part.
    pub closing: Range<usize>,
    /// The bytes of the word a [`Defines::Theorem`]'s statements are
    /// headed with: `Theorem` of `\newtheorem{thm}{Theorem}`.
    pub title: Option<Range<usize>>,
    /// Whether it is written in another definition's body: made each time
    /// that one is used, not when the file is read.
    pub nested: bool,
}

/// A LaTeX file, read.
#[derive(Debug, Clone)]
pub struct Reading<'a> {
    pub source: &'a str,
    pub tokens: Vec<Token>,
    /// Each brace's other one; its own index for one that has none.
    pairs: Vec<u32>,
    pub definitions: Vec<Definition>,
    /// In the order they begin.
    pub environments: Vec<Environment>,
    /// The formulas that signs open (`$`, `\[`), by their two tokens, in
    /// order: those of environments are [`Reading::environments`].
    pub formulas: Vec<Group>,
    /// Where each line starts.
    lines: Vec<usize>,
}

/// The environments whose body is taken as it is written.
const RAW_ENVIRONMENTS: &[&str] = &[
    "verbatim",
    "verbatim*",
    "Verbatim",
    "Verbatim*",
    "BVerbatim",
    "LVerbatim",
    "SaveVerbatim",
    "VerbatimOut",
    "verbatimtab",
    "alltt",
    "lstlisting",
    "minted",
    "filecontents",
    "filecontents*",
    "tcblisting",
    "tcboutputlisting",
    "luacode",
    "luacode*",
    "pycode",
    "pyconsole",
    "sageblock",
    "sagesilent",
    "asy",
    "asydef",
];

/// The commands that define an environment whose body is taken as written,
/// by the argument that names it.
const RAW_DEFINERS: &[&str] = &[
    "lstnewenvironment",
    "DefineVerbatimEnvironment",
    "newtcblisting",
    "DeclareTCBListing",
    "NewTCBListing",
];

/// The environments that are one formula.
const MATH_ENVIRONMENTS: &[&str] = &[
    "math",
    "displaymath",
    "equation",
    "align",
    "alignat",
    "flalign",
    "xalignat",
    "gather",
    "multline",
    "eqnarray",
    "IEEEeqnarray",
    "IEEEeqnarraybox",
    "dmath",
    "dgroup",
    "darray",
    "empheq",
    "mathpar",
    "mathparpagebreakable",
];

/// Whether the environment `name` is one formula.
pub fn is_math(name: &str) -> bool {
    MATH_ENVIRONMENTS.contains(&name.trim_end_matches('*'))
}

impl<'a> Reading<'a> {
    pub fn new(source: &'a str) -> Reading<'a> {
        let (tokens, formulas) = tokens(source);
        let pairs = pairs(&tokens);
        let mut lines = vec![0];
        lines.extend(source.match_indices('\n').map(|(at, _)| at + 1));
        let mut reading = Reading {
            source,
            tokens,
            pairs,
            definitions: Vec::new(),
            environments: Vec::new(),
            formulas,
            lines,
        };
        reading.definitions = definitions(&reading);
        reading.environments = environments(&reading);
        reading
    }

    /// The 1-based line of byte `at`.
    pub fn line(&self, at: usize) -> usize {
        self.lines.partition_point(|&start| start <= at)
    }

    /// The text of token `index`.
    pub fn text(&self, index: usize) -> &'a str {
        self.tokens
            .get(index)
            .map_or("", |t| &self.source[t.start..t.end])
    }

    /// The name of the command at token `index`, without its backslash;
    /// nothing for another piece.
    pub fn command(&self, index: usize) -> &'a str {
        match self.tokens.get(index) {
            Some(t) if t.piece == Piece::Command => &self.source[t.start + 1..t.end],
            _ => "",
        }
    }

    /// The token of the command that gives the document its class; none of
    /// one in an example that a text on LaTeX prints, which comes after some
    /// of that text.
    pub fn class(&self) -> Option<usize> {
        let is_class = |at: &usize| matches!(self.command(*at), "documentclass" | "documentstyle");
        let class = (0..self.tokens.len()).find(is_class)?;
        let is_text = |at: usize| section_level(self.command(at)).is_some();
        // (A file it writes for itself may stand before it.)
        let holds_text = |env: &&Environment| !self.name(env).starts_with("filecontents");
        let begun = self
            .environments
            .iter()
            .filter(holds_text)
            .any(|env| env.begin < class);
        (!begun && !(0..class).any(is_text)).then_some(class)
    }

    /// What is written between a group's two ends.
    pub fn inside(&self, group: Group) -> &'a str {
        let bytes = self.bytes(group);
        &self.source[bytes]
    }

    /// The bytes between a group's two ends.
    pub fn bytes(&self, group: Group) -> Range<usize> {
        self.tokens[group.open].end..self.tokens[group.close].start
    }

    /// The bytes of the tokens `range`.
    pub fn span(&self, range: &Range<usize>) -> Range<usize> {
        match range.is_empty() {
            true => {
                let at = self
                    .tokens
                    .get(range.start)
                    .map_or(self.source.len(), |t| t.start);
                at..at
            }
            false => self.tokens[range.start].start..self.tokens[range.end - 1].end,
        }
    }

    /// The brace that closes the one at `open`, or opens the one closed
    /// there.
    pub fn pair(&self, brace: usize) -> Option<usize> {
        let other = *self.pairs.get(brace)? as usize;
        (other != brace).then_some(other)
    }

    /// What follows token `index`, argument by argument.
    pub fn arguments(&self, index: usize) -> Arguments<'_, 'a> {
        Arguments {
            reading: self,
            at: index + 1,
        }
    }

    /// The environment whose `\begin` is token `index`.
    pub fn begun(&self, index: usize) -> Option<&Environment> {
        let at = self.environments.binary_search_by_key(&index, |e| e.begin);
        at.ok().map(|at| &self.environments[at])
    }

    /// The name of environment `environment`.
    pub fn name(&self, environment: &Environment) -> &'a str {
        &self.source[environment.name.clone()]
    }

    /// Whether token `index` is in the body of a definition: what is there
    /// is done where the definition is used, not where it is written.
    pub fn in_definition(&self, index: usize) -> bool {
        let after = self.definitions.partition_point(|d| d.at <= index);
        self.definitions[..after]
            .iter()
            .rev()
            // (The nested ones are in the one that holds them.)
            .find(|d| !d.nested)
            .is_some_and(|d| index < d.after)
    }
}

/// A command's arguments, read one after another.
#[derive(Debug, Clone, Copy)]
pub struct Arguments<'r, 'a> {
    reading: &'r Reading<'a>,
    /// The token read next.
    pub at: usize,
}

impl Arguments<'_, '_> {
    /// Past spaces and comments, never past a paragraph's end.
    fn skip(&mut self) {
        while let Some(token) = self.reading.tokens.get(self.at) {
            let blank = match token.piece {
                Piece::Comment => true,
                Piece::Text => self.reading.source[token.start..token.end]
                    .trim()
                    .is_empty(),
                _ => false,
            };
            if !blank {
                return;
            }
            self.at += 1;
        }
    }

    /// The `*` after a command's name, where there is one alone.
    pub fn star(&mut self) -> bool {
        let before = self.at;
        self.skip();
        let starred = self.reading.tokens.get(self.at).is_some_and(|t| {
            t.piece == Piece::Text && self.reading.source[t.start..t.end].trim() == "*"
        });
        match starred {
            true => self.at += 1,
            false => self.at = before,
        }
        starred
    }

    /// `{ … }`, where it is what comes next.
    pub fn group(&mut self) -> Option<Group> {
        let before = self.at;
        self.skip();
        let open = self.at;
        let close = self
            .reading
            .tokens
            .get(open)
            .filter(|t| t.piece == Piece::Open)
            .and_then(|_| self.reading.pair(open));
        match close {
            Some(close) => {
                self.at = close + 1;
                Some(Group { open, close })
            }
            None => {
                self.at = before;
                None
            }
        }
    }

    /// [`Arguments::group`], where it is of one paragraph: a title, a label.
    /// A brace left out would take the rest of the file for it.
    pub fn short(&mut self) -> Option<Group> {
        let before = self.at;
        let group = self.group()?;
        let whole = group.close - group.open <= REACH
            && self.reading.tokens[group.open..group.close]
                .iter()
                .all(|t| t.piece != Piece::Blank);
        if !whole {
            self.at = before;
            return None;
        }
        Some(group)
    }

    /// `[ … ]`, where it is what comes next.
    pub fn option(&mut self) -> Option<Group> {
        let before = self.at;
        self.skip();
        let open = self.at;
        let found = self
            .reading
            .tokens
            .get(open)
            .filter(|t| t.piece == Piece::BracketOpen)
            .and_then(|_| {
                let mut at = open + 1;
                let mut depth = 0;
                loop {
                    let token = self.reading.tokens.get(at)?;
                    if at > open + REACH {
                        return None;
                    }
                    match token.piece {
                        Piece::Blank | Piece::Close => return None,
                        Piece::Open => at = self.reading.pair(at)?,
                        Piece::BracketOpen => depth += 1,
                        Piece::BracketClose if depth == 0 => return Some(at),
                        Piece::BracketClose => depth -= 1,
                        _ => {}
                    }
                    at += 1;
                }
            });
        match found {
            Some(close) => {
                self.at = close + 1;
                Some(Group { open, close })
            }
            None => {
                self.at = before;
                None
            }
        }
    }

    /// The tokens of what comes next: a group with its braces, or one
    /// command or bracket alone.
    pub fn either(&mut self) -> Option<Range<usize>> {
        if let Some(group) = self.group() {
            return Some(group.open..group.close + 1);
        }
        let before = self.at;
        self.skip();
        let at = self.at;
        let alone = self.reading.tokens.get(at).is_some_and(|t| {
            matches!(
                t.piece,
                Piece::Command | Piece::BracketOpen | Piece::BracketClose
            )
        });
        self.at = if alone { at + 1 } else { before };
        alone.then_some(at..at + 1)
    }

    /// The text of [`Arguments::either`], without a group's braces.
    pub fn one_or_group(&mut self) -> Option<String> {
        let tokens = self.either()?;
        let bytes = match tokens.len() {
            1 => self.reading.span(&tokens),
            _ => self.reading.span(&(tokens.start + 1..tokens.end - 1)),
        };
        Some(self.reading.source[bytes].to_string())
    }

    /// The command that comes next, in braces or not: `{\foo}`, `\foo`.
    pub fn named_command(&mut self) -> Option<usize> {
        let before = self.at;
        self.skip();
        match self.reading.tokens.get(self.at).map(|t| t.piece) {
            Some(Piece::Command) => {
                self.at += 1;
                Some(self.at - 1)
            }
            Some(Piece::Open) => {
                let mut inner = *self;
                inner.at += 1;
                inner.skip();
                let name = inner.at;
                let command = self
                    .reading
                    .tokens
                    .get(name)
                    .is_some_and(|t| t.piece == Piece::Command);
                inner.at += 1;
                inner.skip();
                let closed = self.reading.pair(self.at) == Some(inner.at);
                if !(command && closed) {
                    self.at = before;
                    return None;
                }
                self.at = inner.at + 1;
                Some(name)
            }
            _ => {
                self.at = before;
                None
            }
        }
    }
}

/// `source` cut into its pieces, and its formulas by their two signs.
pub(super) fn tokens(source: &str) -> (Vec<Token>, Vec<Group>) {
    let mut cutter = Cutter {
        source,
        bytes: source.as_bytes(),
        out: Vec::with_capacity(source.len() / 6),
        at: 0,
        expl: false,
        raw: HashSet::new(),
        depth: 0,
        begun: 0,
        math: Vec::new(),
        formulas: Vec::new(),
        unended: 0,
    };
    while cutter.at < cutter.bytes.len() {
        cutter.next();
    }
    cutter.leave_formulas(0);
    cutter.formulas.sort_by_key(|f| f.open);
    (cutter.out, cutter.formulas)
}

/// A formula being read: what opened it.
struct OpenFormula {
    token: usize,
    sign: Sign,
    /// How many braces were open there.
    depth: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sign {
    Dollar,
    Dollars,
    Parenthesis,
    Bracket,
}

struct Cutter<'a> {
    source: &'a str,
    bytes: &'a [u8],
    out: Vec<Token>,
    at: usize,
    /// Whether `_` and `:` are letters of a command's name: LaTeX3's code.
    expl: bool,
    /// Environments this file makes whose body is taken as written.
    raw: HashSet<Cow<'a, str>>,
    /// How many braces are open.
    depth: usize,
    /// How many environments are.
    begun: usize,
    math: Vec<OpenFormula>,
    formulas: Vec<Group>,
    /// How many `\iffalse` were looked for to their `\fi` in vain.
    unended: usize,
}

/// How far what a command takes on its own line is looked for, in bytes: a
/// file of one long line with no end to any of them is still read once.
const REACH: usize = 4096;

/// How many `\iffalse` with no `\fi` a file is read to the end for.
const MOST_UNENDED: usize = 32;

impl<'a> Cutter<'a> {
    fn push(&mut self, piece: Piece, end: usize) {
        if end > self.at {
            self.out.push(Token {
                piece,
                start: self.at,
                end,
            });
            self.at = end;
        }
    }

    fn next(&mut self) {
        match self.bytes[self.at] {
            b'\\' => self.command(),
            b'%' => {
                let end = self.line_end(self.at);
                self.push(Piece::Comment, end);
            }
            b'{' => {
                self.depth += 1;
                self.push(Piece::Open, self.at + 1);
            }
            b'}' => {
                self.depth = self.depth.saturating_sub(1);
                // A formula opened in the group and not ended in it is none:
                // the sign is a stray one.
                self.leave_formulas(self.depth + 1);
                self.push(Piece::Close, self.at + 1);
            }
            b'[' => self.push(Piece::BracketOpen, self.at + 1),
            b']' => self.push(Piece::BracketClose, self.at + 1),
            b'$' => self.dollar(),
            b'&' => self.push(Piece::Align, self.at + 1),
            b'#' => {
                let mut end = self.at + 1;
                while self.bytes.get(end) == Some(&b'#') {
                    end += 1;
                }
                if self.bytes.get(end).is_some_and(u8::is_ascii_digit) {
                    end += 1;
                }
                self.push(Piece::Parameter, end);
            }
            _ => self.words(),
        }
    }

    /// Text up to the next sign TeX reads, or the paragraph's end.
    fn words(&mut self) {
        let mut at = self.at;
        loop {
            match self.bytes.get(at) {
                None => break,
                Some(b'\\' | b'%' | b'{' | b'}' | b'[' | b']' | b'$' | b'&' | b'#') => break,
                Some(b'\n') => {
                    if let Some(end) = self.blank_lines(at) {
                        self.push(Piece::Text, at);
                        self.leave_formulas(0);
                        self.push(Piece::Blank, end);
                        return;
                    }
                    at += 1;
                }
                Some(_) => at += 1,
            }
        }
        self.push(Piece::Text, at);
    }

    /// Where the blank lines after the line break at `at` end, where there
    /// is one at least.
    fn blank_lines(&self, at: usize) -> Option<usize> {
        let mut end = None;
        let mut i = at + 1;
        while let Some(b) = self.bytes.get(i) {
            match b {
                b'\n' => {
                    i += 1;
                    end = Some(i);
                }
                b' ' | b'\t' | b'\r' => i += 1,
                _ => break,
            }
        }
        end
    }

    fn line_end(&self, at: usize) -> usize {
        self.source[at..]
            .find('\n')
            .map_or(self.source.len(), |n| at + n)
    }

    fn dollar(&mut self) {
        let double = self.bytes.get(self.at + 1) == Some(&b'$');
        let innermost = self
            .math
            .last()
            .filter(|f| f.depth == self.depth)
            .map(|f| f.sign);
        match innermost {
            Some(Sign::Dollar) => self.close_formula(self.at + 1),
            Some(Sign::Dollars) if double => self.close_formula(self.at + 2),
            // A lone sign in a formula of its own line: a slip.
            Some(Sign::Dollars) => self.push(Piece::Text, self.at + 1),
            _ if double => self.open_formula(Sign::Dollars, self.at + 2),
            _ => self.open_formula(Sign::Dollar, self.at + 1),
        }
    }

    fn open_formula(&mut self, sign: Sign, end: usize) {
        self.math.push(OpenFormula {
            token: self.out.len(),
            sign,
            depth: self.depth,
        });
        self.push(Piece::Math, end);
    }

    fn close_formula(&mut self, end: usize) {
        if let Some(open) = self.math.pop() {
            self.formulas.push(Group {
                open: open.token,
                close: self.out.len(),
            });
        }
        self.push(Piece::Math, end);
    }

    /// `\)` and `\]`: the end of the formula its own sign opened.
    fn close_by(&mut self, sign: Sign) {
        let end = self.at + 2;
        if self.math.last().is_some_and(|f| f.sign == sign) {
            return self.close_formula(end);
        }
        self.push(Piece::Command, end);
    }

    /// Forgets the formulas open in `depth` braces or more: what opened
    /// each is a sign on its own.
    fn leave_formulas(&mut self, depth: usize) {
        while self.math.last().is_some_and(|f| f.depth >= depth) {
            if let Some(open) = self.math.pop() {
                let token = &mut self.out[open.token];
                token.piece = match open.sign {
                    Sign::Dollar | Sign::Dollars => Piece::Text,
                    Sign::Parenthesis | Sign::Bracket => Piece::Command,
                };
            }
        }
    }

    /// The end of the name that starts at `at`: letters, `@`, and in
    /// LaTeX3's code `_` and `:`.
    fn name_end(&self, at: usize) -> usize {
        let letter = |b: &u8| {
            b.is_ascii_alphabetic() || *b == b'@' || (self.expl && matches!(b, b'_' | b':'))
        };
        at + self.bytes[at..].iter().take_while(|b| letter(b)).count()
    }

    fn command(&mut self) {
        let name = self.at + 1;
        let end = self.name_end(name);
        if end == name {
            // `\` and one sign. A line break after it is left to the line.
            let Some(sign) = self.source[name..].chars().next() else {
                return self.push(Piece::Text, name);
            };
            return match sign {
                '(' => self.open_formula(Sign::Parenthesis, name + 1),
                '[' => self.open_formula(Sign::Bracket, name + 1),
                ')' => self.close_by(Sign::Parenthesis),
                ']' => self.close_by(Sign::Bracket),
                '\n' | '\r' => self.push(Piece::Command, name),
                _ => self.push(Piece::Command, name + sign.len_utf8()),
            };
        }
        let source = self.source;
        match &source[name..end] {
            "begin" => self.begin(end),
            "end" => self.end(end),
            "verb" | "Verb" | "lstinline" => {
                self.push(Piece::Command, end);
                self.option();
                self.raw_argument();
            }
            "mintinline" => {
                self.push(Piece::Command, end);
                self.option();
                self.brace_argument();
                self.raw_argument();
            }
            "url" | "path" | "nolinkurl" | "href" | "hyperlinkfile" => {
                self.push(Piece::Command, end);
                self.option();
                self.address();
            }
            "iffalse" => match self.false_branch(end) {
                Some(after) => self.push(Piece::Comment, after),
                None => self.push(Piece::Command, end),
            },
            "ExplSyntaxOn" | "ProvidesExplPackage" | "ProvidesExplClass" | "ProvidesExplFile" => {
                self.push(Piece::Command, end);
                self.expl = true;
            }
            "ExplSyntaxOff" => {
                self.push(Piece::Command, end);
                self.expl = false;
            }
            definer if RAW_DEFINERS.contains(&definer) => {
                self.push(Piece::Command, end);
                if let Some(made) = self.peek_argument(end) {
                    self.raw.insert(Cow::Borrowed(made));
                }
            }
            // `\newminted{python}{…}` makes `pythoncode`, or the name its
            // option gives.
            "newminted" => {
                self.push(Piece::Command, end);
                let near = self.near(end);
                let own = near
                    .strip_prefix('[')
                    .and_then(|rest| rest.split_once(']'))
                    .map(|(name, _)| name.trim());
                let language = self.peek_argument(end);
                if let Some(made) = own {
                    self.raw.insert(Cow::Borrowed(made));
                } else if let Some(language) = language {
                    self.raw.insert(Cow::Owned(format!("{language}code")));
                }
            }
            _ => self.push(Piece::Command, end),
        }
    }

    /// The source from byte `at`, as far as [`REACH`].
    fn near(&self, at: usize) -> &'a str {
        let mut end = self.source.len().min(at + REACH);
        while !self.source.is_char_boundary(end) {
            end -= 1;
        }
        &self.source[at..end]
    }

    /// What stands in the braces after byte `at`, past an option.
    fn peek_argument(&self, at: usize) -> Option<&'a str> {
        let mut rest = self.near(at).trim_start_matches([' ', '*']);
        if rest.starts_with('[') {
            rest = rest[rest.find(']')? + 1..].trim_start();
        }
        let inner = rest.strip_prefix('{')?;
        Some(inner[..inner.find('}')?].trim())
    }

    /// `\begin{name}`, and the body of an environment taken as written.
    fn begin(&mut self, end: usize) {
        let Some(name) = self.peek_argument(end) else {
            return self.push(Piece::Command, end);
        };
        let source = self.source;
        let closing = format!("\\end{{{name}}}");
        if name == "comment" {
            let after = source[end..]
                .find(&closing)
                .map_or(source.len(), |n| end + n + closing.len());
            return self.push(Piece::Comment, after);
        }
        self.begun += 1;
        self.push(Piece::Command, end);
        if !RAW_ENVIRONMENTS.contains(&name) && !self.raw.contains(name) {
            return;
        }
        self.brace_argument();
        // Its options and, of a `minted`, its language: what is left of the
        // line is the first of its text.
        self.option();
        if matches!(
            name,
            "minted" | "filecontents" | "filecontents*" | "VerbatimOut"
        ) {
            self.brace_argument();
        }
        let body_end = source[self.at..]
            .find(&closing)
            .map_or(source.len(), |n| self.at + n);
        self.push(Piece::Raw, body_end);
    }

    /// `\end{name}`; all after the document's is no part of it. (Not after
    /// that of a document an example shows.)
    fn end(&mut self, end: usize) {
        self.begun = self.begun.saturating_sub(1);
        let document =
            self.depth == 0 && self.begun == 0 && self.peek_argument(end) == Some("document");
        self.push(Piece::Command, end);
        if document {
            self.brace_argument();
            let rest = &self.source[self.at..];
            if !rest.trim().is_empty() {
                self.push(Piece::Comment, self.source.len());
            }
        }
    }

    /// `{ … }` right after, on its line, as text between two braces.
    fn brace_argument(&mut self) {
        let spaces = self.spaces();
        let rest = self.near(self.at + spaces);
        let Some(inner) = rest.strip_prefix('{') else {
            return;
        };
        let Some(close) = inner.find(['}', '\n']) else {
            return;
        };
        if !inner[close..].starts_with('}') {
            return;
        }
        self.push(Piece::Text, self.at + spaces);
        self.push(Piece::Open, self.at + 1);
        self.push(Piece::Text, self.at + close);
        self.push(Piece::Close, self.at + 1);
    }

    /// `[ … ]` right after, on its lines, as text between two brackets.
    fn option(&mut self) {
        let spaces = self.spaces();
        let start = self.at + spaces;
        if self.bytes.get(start) != Some(&b'[') {
            return;
        }
        let mut depth = 0usize;
        let mut end = None;
        for (i, b) in self.bytes[start + 1..].iter().take(REACH).enumerate() {
            match b {
                b'{' | b'[' => depth += 1,
                b']' if depth == 0 => {
                    end = Some(start + 1 + i);
                    break;
                }
                b'}' | b']' => depth = depth.saturating_sub(1),
                b'\n' if self.blank_lines(start + 1 + i).is_some() => break,
                _ => {}
            }
        }
        let Some(end) = end else { return };
        self.push(Piece::Text, start);
        self.push(Piece::BracketOpen, start + 1);
        self.push(Piece::Text, end);
        self.push(Piece::BracketClose, end + 1);
    }

    /// How many spaces stand here.
    fn spaces(&self) -> usize {
        self.bytes[self.at..]
            .iter()
            .take_while(|b| matches!(b, b' ' | b'\t'))
            .count()
    }

    /// What a `\verb` takes as written: between two of any one sign, or
    /// between braces. To the line's end where the second is missing.
    fn raw_argument(&mut self) {
        let start = self.at + usize::from(self.bytes.get(self.at) == Some(&b'*'));
        let Some(sign) = self.source[start..].chars().next() else {
            return;
        };
        if sign.is_whitespace() || sign.is_alphanumeric() {
            return;
        }
        let inner = start + sign.len_utf8();
        let line = self.line_end(inner).min(inner + self.near(inner).len());
        let end = match sign {
            '{' => self.balanced(inner, line).map(|close| close + 1),
            _ => self.source[inner..line]
                .find(sign)
                .map(|n| inner + n + sign.len_utf8()),
        };
        self.push(Piece::Raw, end.unwrap_or(line));
    }

    /// The `}` that closes the group whose inside starts at `at`, before
    /// byte `limit`.
    fn balanced(&self, at: usize, limit: usize) -> Option<usize> {
        let mut depth = 0usize;
        let mut i = at;
        while i < limit {
            match self.bytes[i] {
                b'\\' => i += 1,
                b'{' => depth += 1,
                b'}' if depth == 0 => return Some(i),
                b'}' => depth -= 1,
                _ => {}
            }
            i += 1;
        }
        None
    }

    /// An address in braces, taken as it is written: its `%` begins no
    /// comment, its `#` and `_` are no signs of TeX's.
    fn address(&mut self) {
        let spaces = self.spaces();
        let start = self.at + spaces;
        if self.bytes.get(start) != Some(&b'{') {
            return;
        }
        let limit = start + self.near(start).len();
        let Some(close) = self.balanced(start + 1, self.line_end(start).min(limit)) else {
            return;
        };
        self.push(Piece::Text, start);
        self.push(Piece::Open, start + 1);
        self.push(Piece::Raw, close);
        self.push(Piece::Close, close + 1);
    }

    /// Where `\iffalse` is ended: past its own `\fi` (or `\else`, whose
    /// branch is the one that is read).
    fn false_branch(&mut self, at: usize) -> Option<usize> {
        if self.unended >= MOST_UNENDED {
            return None;
        }
        let mut depth = 0usize;
        let mut i = at;
        while let Some(n) = self.source[i..].find('\\') {
            let name = i + n + 1;
            let end = self.name_end(name);
            match &self.source[name..end] {
                "fi" if depth == 0 => return Some(end),
                "fi" => depth -= 1,
                word if opens_condition(word) => depth += 1,
                _ => {}
            }
            // (Past a sign alone, whatever its length.)
            i = match end > name {
                true => end,
                false => name + self.source[name..].chars().next().map_or(0, char::len_utf8),
            };
        }
        self.unended += 1;
        None
    }
}

/// Whether the command `name` is a condition a `\fi` ends: TeX's own and
/// those `\newif` makes, not `\iff` and not the commands that take their
/// branches as arguments.
pub(super) fn opens_condition(name: &str) -> bool {
    const WITH_ARGUMENTS: &[&str] = &[
        "iff",
        "ifthenelse",
        "ifstrequal",
        "ifstrempty",
        "ifblank",
        "ifbool",
        "iftoggle",
        "iftag",
        "ifPDFTeX",
    ];
    name.starts_with("if") && !WITH_ARGUMENTS.contains(&name) && asks_of(name).is_none()
}

/// How many texts the condition `name` is asked of, where it takes its two
/// branches as arguments after them and what it asks is not known here:
/// `\ifdefempty{\x}{yes}{no}`.
pub(super) fn asks_of(name: &str) -> Option<usize> {
    Some(match name {
        "ifdef" | "ifcsdef" | "ifundef" | "ifcsundef" | "ifdefmacro" | "ifcsmacro"
        | "ifdefempty" | "ifcsempty" | "ifdefvoid" | "ifcsvoid" | "ifboolexpr" | "ifboolexpe"
        | "ifnumodd" | "IfFileExists" | "@ifundefined" | "@ifpackageloaded" | "@ifclassloaded" => 1,
        "ifdefstring" | "ifcsstring" | "ifdefstrequal" | "ifcsstrequal" | "ifdefequal"
        | "ifcsequal" | "ifnumequal" | "ifnumgreater" | "ifnumless" | "ifdimequal"
        | "ifdimgreater" | "ifdimless" | "ifinlist" | "ifinlistcs" | "@ifpackagelater"
        | "@ifclasslater" => 2,
        "ifnumcomp" | "ifdimcomp" => 3,
        _ => return None,
    })
}

/// Each brace's other one; a brace without one, itself.
fn pairs(tokens: &[Token]) -> Vec<u32> {
    let mut pairs: Vec<u32> = (0..tokens.len() as u32).collect();
    let mut open: Vec<usize> = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        match token.piece {
            Piece::Open => open.push(i),
            Piece::Close => {
                if let Some(start) = open.pop() {
                    pairs[start] = i as u32;
                    pairs[i] = start as u32;
                }
            }
            _ => {}
        }
    }
    pairs
}

/// How the commands that define something name it and give its body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    /// `\newcommand{\foo}[2][default]{body}`.
    Latex,
    /// `\NewDocumentCommand{\foo}{m o}{body}`.
    Document,
    /// `\def\foo#1#2{body}`.
    Plain,
    /// `\cs_new:Nn \foo:n {body}`.
    Signature,
    /// `\let\foo\bar`.
    Let,
    /// `\DeclareMathOperator{\foo}{text}`.
    Text,
    /// `\DeclareMathAlphabet{\foo}{encoding}{family}{series}{shape}`.
    Alphabet,
    /// `\DeclarePairedDelimiter{\foo}{left}{right}`.
    Delimiters,
    /// `\DeclarePairedDelimiterX{\foo}[1]{left}{right}{body}`.
    DelimitersWithBody,
    /// `\newif\ifdraft`, `\newcolumntype`.
    Switch,
    /// `\newenvironment{foo}[2][default]{begin}{end}`.
    Environment,
    /// `\NewDocumentEnvironment{foo}{m o}{begin}{end}`.
    DocumentEnvironment,
    /// `\newtcolorbox[…]{foo}[2][default]{options}`.
    Box,
    /// `\newtheorem{foo}[like]{Title}[within]`.
    Theorem,
    /// `\declaretheorem[name=Title]{foo}`.
    DeclaredTheorem,
}

/// Whether the command `name` defines another, or an environment.
pub(super) fn defines(name: &str) -> bool {
    defining(name).is_some()
}

/// What the command `name` defines, and how, when it does.
fn defining(name: &str) -> Option<(Defines, Form)> {
    Some(match name {
        "newcommand"
        | "renewcommand"
        | "providecommand"
        | "DeclareRobustCommand"
        | "newrobustcmd"
        | "renewrobustcmd"
        | "providerobustcmd"
        | "newcommandx"
        | "renewcommandx"
        | "DeclareTextFontCommand"
        | "newcommandtwoopt"
        // (One of the kind, as projects make it for names with no arguments.)
        | "DeclareDocumentMacro" => (Defines::Command, Form::Latex),
        "NewDocumentCommand"
        | "RenewDocumentCommand"
        | "ProvideDocumentCommand"
        | "DeclareDocumentCommand"
        | "NewExpandableDocumentCommand"
        | "RenewExpandableDocumentCommand"
        | "DeclareExpandableDocumentCommand"
        | "ProvideExpandableDocumentCommand" => (Defines::Command, Form::Document),
        "def" | "edef" | "gdef" | "xdef" => (Defines::Command, Form::Plain),
        "let" | "NewCommandCopy" | "RenewCommandCopy" | "DeclareCommandCopy" => {
            (Defines::Alias, Form::Let)
        }
        "DeclareMathOperator" => (Defines::Command, Form::Text),
        "DeclareMathAlphabet" => (Defines::Command, Form::Alphabet),
        "DeclarePairedDelimiter" => (Defines::Command, Form::Delimiters),
        "DeclarePairedDelimiterX" | "DeclarePairedDelimiterXPP" => {
            (Defines::Command, Form::DelimitersWithBody)
        }
        "newif" => (Defines::Command, Form::Switch),
        "newenvironment" | "renewenvironment" | "newenvironmentx" | "lstnewenvironment" => {
            (Defines::Environment, Form::Environment)
        }
        "NewDocumentEnvironment"
        | "RenewDocumentEnvironment"
        | "ProvideDocumentEnvironment"
        | "DeclareDocumentEnvironment" => (Defines::Environment, Form::DocumentEnvironment),
        "newtcolorbox"
        | "renewtcolorbox"
        | "DeclareTColorBox"
        | "NewTColorBox"
        | "newtcblisting"
        | "DeclareTCBListing"
        | "NewTCBListing"
        | "DefineVerbatimEnvironment"
        | "newmdenv"
        | "newlist" => (Defines::Environment, Form::Box),
        "newtheorem" | "spnewtheorem" | "newmdtheoremenv" | "newshadetheorem"
        | "newframedtheorem" | "newtcbtheorem" | "NewTcbTheorem" => {
            (Defines::Theorem, Form::Theorem)
        }
        "declaretheorem" => (Defines::Theorem, Form::DeclaredTheorem),
        _ => {
            // LaTeX3: `\cs_new:Npn`, `\cs_set_protected:Nn`.
            let (verb, signature) = name.split_once(':')?;
            let defines = verb.starts_with("cs_new")
                || verb.starts_with("cs_set") && !verb.starts_with("cs_set_eq")
                || verb.starts_with("cs_gset") && !verb.starts_with("cs_gset_eq");
            if !defines || verb.ends_with("_eq") {
                return None;
            }
            match signature {
                "Npn" | "Npx" | "Npe" | "cpn" | "cpx" | "cpe" => (Defines::Command, Form::Plain),
                "Nn" | "Nx" | "Ne" | "cn" | "cx" => (Defines::Command, Form::Signature),
                _ => return None,
            }
        }
    })
}

/// How many arguments a `\NewDocumentCommand`'s specification lists: a
/// letter each, what a letter takes in braces aside.
fn specified(spec: &str) -> usize {
    let mut count = 0;
    let mut depth = 0usize;
    for c in spec.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            'm' | 'o' | 'O' | 's' | 'd' | 'D' | 'r' | 'R' | 't' | 'v' | 'b' | 'g' | 'G' | 'l'
            | 'u' | 'e' | 'E'
                if depth == 0 =>
            {
                count += 1;
            }
            _ => {}
        }
    }
    count
}

/// The definitions of a file, in order.
fn definitions(reading: &Reading) -> Vec<Definition> {
    let mut out: Vec<Definition> = Vec::new();
    // Where the last definition that is in no other ends.
    let mut outermost_end = 0;
    for at in 0..reading.tokens.len() {
        let Some((defines, form)) = defining(reading.command(at)) else {
            continue;
        };
        let Some(mut definition) = definition(reading, at, defines, form) else {
            continue;
        };
        // A name made of other names (`\csname#1\endcsname`, `\@#1`) is
        // known where the definition is used.
        if reading.source[definition.name.clone()].contains('#') {
            continue;
        }
        definition.nested = at < outermost_end;
        if !definition.nested {
            outermost_end = definition.after;
        }
        out.push(definition);
    }
    out
}

fn definition(reading: &Reading, at: usize, defines: Defines, form: Form) -> Option<Definition> {
    let mut arguments = reading.arguments(at);
    let none = 0..0;
    let inner = |group: Option<Group>| group.map_or(none.clone(), |g| g.open + 1..g.close);
    let token_bytes = |index: usize| reading.tokens[index].start..reading.tokens[index].end;
    let mut out = Definition {
        defines,
        name: 0..0,
        at,
        after: at + 1,
        arguments: 0,
        default: None,
        body: 0..0,
        closing: 0..0,
        title: None,
        nested: false,
    };
    arguments.star();
    match form {
        Form::Latex => {
            out.name = token_bytes(arguments.named_command()?);
            if let Some(count) = arguments.option() {
                out.arguments = reading.inside(count).trim().parse().unwrap_or(0);
                out.default = arguments.option().map(|g| reading.bytes(g));
            }
            out.body = inner(Some(arguments.group()?));
        }
        Form::Document => {
            out.name = token_bytes(arguments.named_command()?);
            out.arguments = specified(reading.inside(arguments.group()?));
            out.body = inner(Some(arguments.group()?));
        }
        Form::Plain => {
            out.name = token_bytes(arguments.named_command()?);
            // Its parameters, and what stands between them, up to its body.
            let mut open = arguments.at;
            while let Some(token) = reading.tokens.get(open) {
                match token.piece {
                    Piece::Open => break,
                    Piece::Parameter => out.arguments += 1,
                    Piece::Blank | Piece::Close | Piece::Raw => return None,
                    _ => {}
                }
                if open > arguments.at + 60 {
                    return None;
                }
                open += 1;
            }
            let close = reading.pair(open)?;
            out.body = open + 1..close;
            arguments.at = close + 1;
        }
        Form::Signature => {
            let name = arguments.named_command()?;
            out.name = token_bytes(name);
            out.arguments = reading
                .command(name)
                .split_once(':')
                .map_or(0, |(_, signature)| signature.len());
            out.body = inner(Some(arguments.group()?));
        }
        Form::Let => {
            out.name = token_bytes(arguments.named_command()?);
            let mut copied = arguments;
            if let Some(value) = copied.named_command() {
                out.body = value..value + 1;
                out.after = copied.at;
                return Some(out);
            }
            let mut value = arguments.at;
            while let Some(token) = reading.tokens.get(value) {
                let text = reading.source[token.start..token.end].trim();
                let between = token.piece == Piece::Text && matches!(text, "" | "=");
                if !between {
                    break;
                }
                value += 1;
            }
            if value >= reading.tokens.len() {
                return None;
            }
            out.body = value..value + 1;
            arguments.at = value + 1;
        }
        Form::Text => {
            out.name = token_bytes(arguments.named_command()?);
            out.body = inner(Some(arguments.group()?));
        }
        Form::Alphabet => {
            out.name = token_bytes(arguments.named_command()?);
            out.arguments = 1;
            let first = arguments.group()?;
            let mut last = first;
            for _ in 0..3 {
                last = arguments.group()?;
            }
            out.body = first.open..last.close + 1;
        }
        Form::Delimiters => {
            out.name = token_bytes(arguments.named_command()?);
            out.arguments = 1;
            let left = arguments.either()?;
            let right = arguments.either()?;
            out.body = left.start..right.end;
        }
        Form::DelimitersWithBody => {
            out.name = token_bytes(arguments.named_command()?);
            if let Some(count) = arguments.option() {
                out.arguments = reading.inside(count).trim().parse().unwrap_or(0);
            }
            // Its delimiters, what stands around them, and its body last.
            let before = if reading.command(at).ends_with("XPP") {
                4
            } else {
                2
            };
            for _ in 0..before {
                arguments.either()?;
            }
            out.body = inner(Some(arguments.group()?));
        }
        Form::Switch => out.name = token_bytes(arguments.named_command()?),
        Form::Environment | Form::DocumentEnvironment => {
            out.name = trimmed(reading, arguments.short()?);
            if form == Form::DocumentEnvironment {
                out.arguments = specified(reading.inside(arguments.group()?));
            } else if let Some(count) = arguments.option() {
                out.arguments = reading.inside(count).trim().parse().unwrap_or(0);
                out.default = arguments.option().map(|g| reading.bytes(g));
            }
            out.body = inner(Some(arguments.group()?));
            out.closing = inner(arguments.group());
        }
        Form::Box => {
            arguments.option();
            out.name = trimmed(reading, arguments.short()?);
            if let Some(count) = arguments.option() {
                out.arguments = reading.inside(count).trim().parse().unwrap_or(0);
                arguments.option();
            }
            let mut body = arguments.group();
            while let Some(next) = arguments.group() {
                body = Some(next);
            }
            out.body = inner(body);
        }
        Form::Theorem => {
            arguments.option();
            out.name = trimmed(reading, arguments.short()?);
            arguments.option();
            out.title = arguments.short().map(|g| reading.bytes(g));
            arguments.option();
            // (A `tcolorbox`'s and Springer's name more: its options, its
            // label's beginning, the fonts of its heading and its body.)
            if reading.command(at) != "newtheorem" {
                while arguments.group().is_some() {}
            }
        }
        Form::DeclaredTheorem => {
            let options = arguments.option();
            out.name = trimmed(reading, arguments.short()?);
            // (Its options may follow its name, too.)
            let after = arguments.option();
            out.title = [options, after]
                .into_iter()
                .flatten()
                .find_map(|g| option_value(reading, g, &["name", "title"]));
        }
    }
    if out.name.is_empty() {
        return None;
    }
    out.after = arguments.at;
    Some(out)
}

/// The bytes inside a group, the spaces around them left out.
fn trimmed(reading: &Reading, group: Group) -> Range<usize> {
    let bytes = reading.bytes(group);
    let text = &reading.source[bytes.clone()];
    let start = bytes.start + (text.len() - text.trim_start().len());
    start..start + text.trim().len()
}

/// The bytes of what `keys` is given among the options in `group`: `Thm` of
/// `[name=Thm, parent=section]`, the braces around it left out.
pub(super) fn option_value(reading: &Reading, group: Group, keys: &[&str]) -> Option<Range<usize>> {
    let bytes = reading.bytes(group);
    let text = &reading.source[bytes.clone()];
    let mut depth = 0usize;
    let mut start = 0;
    let mut parts = Vec::new();
    for (i, c) in text.char_indices() {
        match c {
            '{' | '[' => depth += 1,
            '}' | ']' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(start..i);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(start..text.len());
    parts.into_iter().find_map(|part| {
        let (key, value) = text[part.clone()].split_once('=')?;
        if !keys.contains(&key.trim()) {
            return None;
        }
        let mut from = bytes.start + part.start + key.len() + 1;
        from += value.len() - value.trim_start().len();
        let value = value.trim();
        let bare = value
            .strip_prefix('{')
            .and_then(|v| v.strip_suffix('}'))
            .unwrap_or(value);
        if bare.len() < value.len() {
            from += 1;
        }
        Some(from..from + bare.len())
    })
}

/// Whether the command `name` is LaTeX's own for a section, not one of a
/// project's named after it.
pub fn is_section(name: &str) -> bool {
    matches!(
        name,
        "part"
            | "chapter"
            | "section"
            | "subsection"
            | "subsubsection"
            | "paragraph"
            | "subparagraph"
            | "addpart"
            | "addchap"
            | "addsec"
            | "minisec"
    )
}

/// The levels of a document's sections, the outermost first. A command
/// named after one (`\olsection`, `\mychapter`) is taken for it, as a
/// project that has its own writes it.
pub fn section_level(name: &str) -> Option<u8> {
    Some(match name {
        "part" | "addpart" => 0,
        "chapter" | "addchap" => 1,
        "section" | "addsec" => 2,
        "subsection" => 3,
        "subsubsection" => 4,
        "paragraph" | "minisec" => 5,
        "subparagraph" => 6,
        _ => {
            let own = |word: &str| {
                name.len() > word.len()
                    && name.ends_with(word)
                    && !name.contains('@')
                    && ![
                        "the", "title", "current", "last", "next", "new", "clear", "if", "phantom",
                    ]
                    .iter()
                    .any(|start| name.starts_with(start))
            };
            // (`\subpart` is a question's, and `\counterpart` a word.)
            let of_a_book = || {
                let others = [
                    "subpart",
                    "counterpart",
                    "apart",
                    "depart",
                    "impart",
                    "compart",
                ];
                let does = ["set", "print", "start", "end", "every"];
                !others.iter().any(|word| name.ends_with(word))
                    && !does.iter().any(|word| name.starts_with(word))
            };
            if own("part") && of_a_book() {
                0
            } else if own("chapter") {
                1
            } else if own("subsubsection") {
                4
            } else if own("subsection") {
                3
            } else if own("section") {
                2
            } else {
                return None;
            }
        }
    })
}

/// The environments of a file, in the order they begin.
fn environments(reading: &Reading) -> Vec<Environment> {
    let mut out: Vec<Environment> = Vec::new();
    // The ones not ended yet, the innermost last, and how many of each name.
    let mut open: Vec<usize> = Vec::new();
    let mut named: HashMap<&str, usize> = HashMap::new();
    // How many of them the last section was already after.
    let mut passed = 0;
    let mut at = 0;
    let mut definitions = reading.definitions.iter().filter(|d| !d.nested).peekable();
    while at < reading.tokens.len() {
        // A definition's `\begin` is ended where its user ends it.
        while definitions.next_if(|d| d.after <= at).is_some() {}
        if let Some(definition) = definitions.next_if(|d| d.at <= at) {
            at = definition.after.max(at + 1);
            continue;
        }
        match reading.command(at) {
            "begin" => {
                let mut arguments = reading.arguments(at);
                if let Some(name) = arguments.short() {
                    open.push(out.len());
                    *named.entry(reading.inside(name).trim()).or_default() += 1;
                    out.push(Environment {
                        name: trimmed(reading, name),
                        begin: at,
                        body: arguments.at,
                        end: reading.tokens.len(),
                        after: reading.tokens.len(),
                        closed: false,
                    });
                    at = arguments.at;
                    continue;
                }
            }
            "end" => {
                let mut arguments = reading.arguments(at);
                if let Some(name) = arguments.short() {
                    let name = reading.inside(name).trim();
                    let found = named
                        .get(name)
                        .filter(|n| **n > 0)
                        .and_then(|_| open.iter().rposition(|&e| reading.name(&out[e]) == name));
                    if let Some(found) = found {
                        for &left in &open[found..] {
                            if let Some(n) = named.get_mut(reading.name(&out[left])) {
                                *n -= 1;
                            }
                        }
                        for &left in &open[found + 1..] {
                            out[left].end = out[left].end.min(at);
                            out[left].after = out[left].end;
                        }
                        let ended = &mut out[open[found]];
                        ended.end = at;
                        ended.after = arguments.at;
                        ended.closed = true;
                        open.truncate(found);
                        passed = passed.min(found);
                    }
                    at = arguments.at;
                    continue;
                }
            }
            name if section_level(name).is_some() => {
                // What was left open above ends here: a section is in no
                // theorem, and the next one's environments are its own.
                for &left in &open[passed..] {
                    out[left].end = out[left].end.min(at);
                    out[left].after = out[left].end;
                }
                passed = open.len();
            }
            _ => {}
        }
        at += 1;
    }
    out
}
