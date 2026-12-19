//! What a LaTeX file holds: its sections, theorems, definitions, figures
//! and labelled formulas, the commands it defines, its labels, and what it
//! refers to and loads.
//!
//! One pass over the file's pieces ([`Reading`]), holding the passages that
//! are open: a caption is its figure's, a label the innermost's, a proof
//! the theorem's before it.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use super::expand::Commands;
use super::plain::plain;
use super::read::{self, Defines, Definition, Group, Piece, Reading};
use crate::imports::RawImport;
use crate::passages::{Document, Label, Names, Passage, Reference, kind, one_line, opening_words};

/// `source` read as a document.
pub fn document(source: &str) -> Document {
    let reading = Reading::new(source);
    let mut reader = Reader::new(&reading);
    reader.read();
    reader.untitled();
    let (passages, labels) = reader.finish();
    Document {
        passages,
        labels,
        references: references(&reading),
        imports: imports(&reading),
    }
}

/// What an environment holds, to the outline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Holds {
    /// A passage of this kind: a theorem, a definition, a slide.
    Passage(&'static str),
    /// A figure, a table, a listing: named by its caption.
    Float(&'static str),
    /// One formula, or several in rows.
    Formula,
    /// Nothing the outline lists.
    Nothing,
}

/// A passage being read.
struct Open {
    /// Its place in the outline.
    passage: usize,
    /// The token it ends before.
    end: usize,
    holds: Holds,
    named: bool,
    /// The first label in it, and in no passage inside it.
    label: Option<String>,
    /// Whether it is an environment's, and so ends with it.
    environment: bool,
    /// A heading's level.
    level: Option<u8>,
    /// The tokens of its text.
    text: Range<usize>,
}

/// A formula being read: its rows, each with its label.
struct Formula {
    /// The token of its `\begin`, and the one after its `\end`.
    begin: usize,
    after: usize,
    /// The token its row starts at.
    row: usize,
    /// How many environments are open with it.
    depth: usize,
    /// The labelled rows read, by their tokens.
    rows: Vec<(Range<usize>, String)>,
    label: Option<String>,
}

/// How far after a statement its proof begins at most, in bytes: what
/// stands between them is read with it.
const FARTHEST_PROOF: usize = 1500;

/// The last statement read — a theorem, an exercise — which a proof after
/// it is of.
struct Statement {
    passage: usize,
    /// How many passages there were when it ended: with more, something
    /// else stands between it and the proof.
    passages: usize,
    label: Option<String>,
}

struct Reader<'r, 'a> {
    reading: &'r Reading<'a>,
    /// The kinds of the environments the file itself makes.
    own: HashMap<&'a str, Holds>,
    out: Vec<Option<Passage>>,
    labels: Vec<Label>,
    open: Vec<Open>,
    formulas: Vec<Formula>,
    /// The environments open, by the token of their `\end` and the one after
    /// it.
    environments: Vec<(usize, usize)>,
    statement: Option<Statement>,
    /// Whether the section read is one of exercises.
    exercises: bool,
}

impl<'r, 'a> Reader<'r, 'a> {
    fn new(reading: &'r Reading<'a>) -> Self {
        let own = reading
            .definitions
            .iter()
            .filter(|d| d.defines == Defines::Theorem)
            .filter_map(|d| {
                let name = &reading.source[d.name.clone()];
                let word = &reading.source[d.title.clone()?];
                Some((
                    name,
                    statement_kind(word).map_or(Holds::Nothing, Holds::Passage),
                ))
            })
            // (A word that says nothing of its kind leaves it to its name.)
            .filter(|(_, holds)| *holds != Holds::Nothing)
            .collect();
        Reader {
            reading,
            own,
            out: Vec::new(),
            labels: Vec::new(),
            open: Vec::new(),
            formulas: Vec::new(),
            environments: Vec::new(),
            statement: None,
            exercises: false,
        }
    }

    /// What the environment `name` holds.
    fn holds(&self, name: &str) -> Holds {
        let bare = name.trim_end_matches('*');
        if let Some(own) = self.own.get(name).or_else(|| self.own.get(bare)) {
            return *own;
        }
        if read::is_math(bare) || bare == "subequations" {
            return Holds::Formula;
        }
        match bare {
            "figure" | "wrapfigure" | "sidewaysfigure" | "marginfigure" | "SCfigure"
            | "floatingfigure" => Holds::Float(kind::FIGURE),
            "table" | "wraptable" | "sidewaystable" | "margintable" | "SCtable" | "longtable"
            | "longtblr" => Holds::Float(kind::TABLE),
            "listing" | "codelisting" | "lstlisting" => Holds::Float(kind::LISTING),
            "algorithm" | "algorithm2e" | "algo" | "procedure" => Holds::Float(kind::ALGORITHM),
            "frame" => Holds::Passage(kind::SLIDE),
            "abstract" => Holds::Passage(kind::HEADING),
            // A section of exercises' `ex` is one, any other's an example.
            "ex" if self.exercises => Holds::Passage(kind::EXERCISE),
            _ => statement_kind(bare).map_or(Holds::Nothing, Holds::Passage),
        }
    }

    fn read(&mut self) {
        let reading = self.reading;
        let mut environments = reading.environments.iter().peekable();
        let mut definitions = reading.definitions.iter().filter(|d| !d.nested).peekable();
        let mut at = 0;
        while at < reading.tokens.len() {
            self.close(at);
            while definitions.next_if(|d| d.at < at).is_some() {}
            if let Some(definition) = definitions.next_if(|d| d.at == at) {
                self.definition(definition);
                at = definition.after.max(at + 1);
                continue;
            }
            while environments.next_if(|e| e.begin < at).is_some() {}
            if let Some(environment) = environments.next_if(|e| e.begin == at) {
                let after = self.begin(environment);
                self.environments.push((environment.end, environment.after));
                at = after.max(at + 1);
                continue;
            }
            let name = reading.command(at);
            match name {
                "" => {}
                "caption" => self.caption(at),
                "\\" => self.row(at),
                "frametitle" => {
                    let title = self.title_after(at);
                    self.name_innermost(|o| o.holds == Holds::Passage(kind::SLIDE), title);
                }
                "bibitem" => self.bibitem(at),
                _ => {
                    // `\sectionExercises`: a section whose title its own
                    // command has.
                    if let Some(title) = name.strip_prefix("section")
                        && title.starts_with(|c: char| c.is_ascii_uppercase())
                        && reading.arguments(at).group().is_none()
                    {
                        let end = reading.tokens[at].end;
                        self.heading(at, 2, title.to_string(), end, at + 1);
                    } else if let Some(level) = read::section_level(name) {
                        self.section(at, level);
                    } else if is_label(name) {
                        let mut arguments = reading.arguments(at);
                        arguments.option();
                        if let Some(group) = arguments.short() {
                            self.label(reading.inside(group), reading.bytes(group).start);
                        }
                    }
                }
            }
            at += 1;
        }
        self.close(usize::MAX);
    }

    /// The byte token `at` starts at; the file's end for none.
    fn byte(&self, at: usize) -> usize {
        self.reading
            .tokens
            .get(at)
            .map_or(self.reading.source.len(), |t| t.start)
    }

    /// The byte after the last token before `at` that is more than space.
    fn end_before(&self, at: usize) -> usize {
        let mut i = at.min(self.reading.tokens.len());
        while i > 0 {
            let token = self.reading.tokens[i - 1];
            let blank = match token.piece {
                Piece::Blank => true,
                Piece::Text => self.reading.source[token.start..token.end]
                    .trim()
                    .is_empty(),
                _ => false,
            };
            if !blank {
                let text = &self.reading.source[token.start..token.end];
                return token.start + text.trim_end().len();
            }
            i -= 1;
        }
        0
    }

    /// Ends what ends at or before token `at`.
    fn close(&mut self, at: usize) {
        while self.formulas.last().is_some_and(|f| f.after <= at) {
            self.end_formula();
        }
        while self.environments.last().is_some_and(|&(_, end)| end <= at) {
            self.environments.pop();
        }
        while self.open.last().is_some_and(|o| o.end <= at) {
            self.end_passage();
        }
    }

    /// The innermost open passage, ended: named if nothing in it did.
    fn end_passage(&mut self) {
        let Some(open) = self.open.pop() else { return };
        let end = match open.environment {
            true => self.byte(open.end),
            false => self.end_before(open.end),
        };
        let label = open.label.clone();
        let body = open.text.start..open.text.end.max(open.text.start);
        let Some(passage) = self.out[open.passage].as_mut() else {
            return;
        };
        passage.end = end.max(passage.head);
        if !open.named {
            let name = match (label.as_ref(), open.holds) {
                (Some(label), _) => label.clone(),
                // A statement with neither a title nor a label is the one
                // that begins so.
                (None, Holds::Passage(kind)) if kind != kind::SLIDE => {
                    opening_words(&plain(self.reading, opening(self.reading, body)))
                }
                _ => String::new(),
            };
            passage.name = one_line(&name);
        }
        // (A picture with no caption, a slide with no title: nothing to
        // call it by, and nothing refers to it.)
        if passage.name.is_empty() {
            self.out[open.passage] = None;
            return;
        }
        let provable = matches!(
            passage.kind,
            kind::THEOREM | kind::EXERCISE | kind::ASSUMPTION | kind::EXAMPLE | kind::DEFINITION
        );
        if open.environment && provable {
            self.statement = Some(Statement {
                passage: open.passage,
                passages: self.out.len(),
                label,
            });
        }
    }

    fn push(&mut self, kind: &'static str, name: String, start: usize, head: usize) -> usize {
        self.out.push(Some(Passage {
            kind,
            name,
            start,
            end: head,
            head,
            titled: false,
        }));
        self.out.len() - 1
    }

    /// [`Reader::push`] of a passage whose name is its author's title.
    fn push_titled(
        &mut self,
        kind: &'static str,
        name: String,
        start: usize,
        head: usize,
    ) -> usize {
        let passage = self.push(kind, name, start, head);
        if let Some(p) = self.out[passage].as_mut() {
            p.titled = true;
        }
        passage
    }

    /// A sectioning command at token `at`.
    fn section(&mut self, at: usize, level: u8) {
        let reading = self.reading;
        // `\titleformat{\section}`, `\let\oldsection\section`: its name.
        let mut before = at;
        while before > 0 && reading.text(before - 1).trim().is_empty() {
            before -= 1;
        }
        let named = before > 0 && {
            let mut by = before - 1;
            if reading.tokens[by].piece == Piece::Open && by > 0 {
                by -= 1;
            }
            matches!(
                reading.command(by),
                "titleformat"
                    | "titlespacing"
                    | "titleclass"
                    | "titlecontents"
                    | "patchcmd"
                    | "apptocmd"
                    | "pretocmd"
                    | "let"
                    | "expandafter"
                    | "csname"
            )
        };
        if named {
            return;
        }
        let Some((short, title)) = title_given(reading, at) else {
            return;
        };
        let mut name = one_line(&plain(reading, title.open + 1..title.close));
        if name.is_empty()
            && let Some(short) = short
        {
            name = one_line(&plain(reading, short.open + 1..short.close));
        }
        if name.is_empty() {
            return;
        }
        if level >= 5 {
            name = name.trim_end_matches(['.', ':']).to_string();
        }
        let head = reading.tokens[title.close].end;
        self.heading(at, level, name, head, title.close + 1);
    }

    /// A heading of `level` named `name`, whose text begins at token
    /// `text`: the ones open of its level and below end before it.
    fn heading(&mut self, at: usize, level: u8, name: String, head: usize, text: usize) {
        while let Some(last) = self.open.last()
            && last.level.is_some_and(|l| l >= level)
        {
            let i = self.open.len() - 1;
            self.open[i].end = at;
            self.end_passage();
        }
        let lower = name.to_lowercase();
        self.exercises = [
            "exercise", "problem", "übung", "aufgabe", "exercice", "习题", "練習",
        ]
        .iter()
        .any(|word| lower.contains(word));
        self.statement = None;
        let start = self.byte(at);
        let passage = self.push_titled(kind::HEADING, name, start, head);
        let end = self.held_to();
        self.open.push(Open {
            passage,
            end,
            holds: Holds::Nothing,
            named: true,
            label: None,
            environment: false,
            level: Some(level),
            text: text..end,
        });
    }

    /// As far as what begins here can go: to the `\end` of the environment
    /// around it, or the file's end.
    fn held_to(&self) -> usize {
        self.environments
            .last()
            .map_or(self.reading.tokens.len(), |&(end, _)| end)
    }

    /// The environment that begins here; the token its body is read from.
    fn begin(&mut self, environment: &read::Environment) -> usize {
        let reading = self.reading;
        let mut name = reading.name(environment);
        let mut arguments = reading.arguments(environment.body.saturating_sub(1));
        let mut title = None;
        if matches!(name, "restatable" | "restatable*") {
            title = arguments.option();
            if let Some(of) = arguments.short() {
                name = reading.inside(of).trim();
            }
            arguments.short();
        }
        let holds = self.holds(name);
        let start = self.byte(environment.begin);
        match holds {
            Holds::Nothing => return environment.body,
            Holds::Formula => {
                self.formulas.push(Formula {
                    begin: environment.begin,
                    after: environment.after,
                    row: environment.body,
                    depth: self.environments.len() + 1,
                    rows: Vec::new(),
                    label: None,
                });
                return environment.body;
            }
            Holds::Float(of) => {
                // An algorithm in a figure is the figure's.
                let held = self.open.iter().any(|o| matches!(o.holds, Holds::Float(_)));
                if held {
                    return environment.body;
                }
                let options = arguments.option();
                let head = self.byte(arguments.at);
                let passage = self.push(of, String::new(), start, head);
                self.open.push(Open {
                    passage,
                    end: environment.after,
                    holds,
                    named: false,
                    label: None,
                    environment: true,
                    level: None,
                    text: arguments.at..environment.end,
                });
                self.options(options);
                return arguments.at;
            }
            Holds::Passage(_) => {}
        }
        let Holds::Passage(of) = holds else {
            return environment.body;
        };
        let mut options = None;
        if of == kind::SLIDE {
            // `<overlay>[options]{Title}{Subtitle}`
            if reading
                .tokens
                .get(arguments.at)
                .is_some_and(|t| t.piece == Piece::Text)
                && reading.text(arguments.at).trim().starts_with('<')
                && reading.text(arguments.at).trim().ends_with('>')
            {
                arguments.at += 1;
            }
            while let Some(option) = arguments.option() {
                options = Some(option);
            }
            title = arguments.short();
            if title.is_some() {
                arguments.short();
            }
        } else if title.is_none() {
            title = arguments.option();
            // thmtools' `[name=…, label=…]`, and any other options.
            if title.is_some_and(|group| are_options(reading.inside(group))) {
                options = title.take();
            }
            // A `tcolorbox`'s theorem takes its title in braces.
            if title.is_none() && self.titled_in_braces(name) {
                title = arguments.short();
                arguments.short();
            }
        }
        let mut words = title.map_or_else(String::new, |g| {
            one_line(&plain(reading, g.open + 1..g.close))
        });
        if words.is_empty()
            && let Some(group) = options
            && let Some(value) = read::option_value(reading, group, &["name", "title"])
        {
            words = one_line(&super::plain_text(&reading.source[value]));
        }
        if name == "abstract" {
            words = "Abstract".to_string();
        }
        if of == kind::PROOF
            && let Some(of) = self.statement_proved(start, title)
        {
            // The theorem goes on to its proof's end.
            let passage = of.passage;
            self.open.push(Open {
                passage,
                end: environment.after,
                holds,
                named: true,
                label: None,
                environment: true,
                level: None,
                text: arguments.at..environment.end,
            });
            return arguments.at;
        }
        let head = self.byte(arguments.at).max(start);
        let named = !words.is_empty();
        let passage = match named {
            true => self.push_titled(of, words, start, head),
            false => self.push(of, words, start, head),
        };
        self.open.push(Open {
            passage,
            end: environment.after,
            holds,
            named,
            label: None,
            environment: true,
            level: None,
            text: arguments.at..environment.end,
        });
        self.options(options);
        arguments.at
    }

    /// Whether the file's own definition of `name` takes a title in braces.
    fn titled_in_braces(&self, name: &str) -> bool {
        self.reading
            .definitions
            .iter()
            .filter(|d| d.defines == Defines::Theorem)
            .any(|d| {
                self.reading.source[d.name.clone()] == *name
                    && self
                        .reading
                        .command(d.at)
                        .eq_ignore_ascii_case("newtcbtheorem")
            })
    }

    /// The statement a proof that begins at byte `at`, titled so, is of: the
    /// one right before it — unless it says it proves another. A formula or
    /// a figure between them is the theorem's as well.
    fn statement_proved(&mut self, at: usize, title: Option<Group>) -> Option<Statement> {
        let statement = self.statement.as_ref()?;
        let between = self.out[statement.passages..].iter().flatten();
        let alone = between.into_iter().all(|p| {
            matches!(
                p.kind,
                kind::EQUATION | kind::FIGURE | kind::TABLE | kind::LISTING
            )
        });
        let near = self.out[statement.passage]
            .as_ref()
            .is_some_and(|p| at.saturating_sub(p.end) <= FARTHEST_PROOF);
        if !alone || !near {
            return None;
        }
        if let Some(title) = title {
            let label = statement.label.as_deref();
            for at in title.open + 1..title.close {
                if !refers(self.reading.command(at)) {
                    continue;
                }
                let of = self.reading.arguments(at).short();
                let of = of.map(|g| self.reading.inside(g).trim());
                if of.is_some() && of != label {
                    return None;
                }
            }
        }
        self.statement.take()
    }

    /// The label among an environment's options.
    fn options(&mut self, options: Option<Group>) {
        let Some(group) = options else { return };
        let reading = self.reading;
        if let Some(label) = read::option_value(reading, group, &["label"]) {
            let at = label.start;
            self.label(&reading.source[label], at);
        }
        if let Some(caption) = read::option_value(reading, group, &["caption"]) {
            let words = one_line(&super::plain_text(&reading.source[caption]));
            self.name_innermost(|o| matches!(o.holds, Holds::Float(_)), words);
        }
    }

    /// Names the innermost open passage of those `which` takes, where it
    /// has no name.
    fn name_innermost(&mut self, which: impl Fn(&Open) -> bool, name: String) {
        if name.is_empty() {
            return;
        }
        if let Some(open) = self.open.iter_mut().rev().find(|o| which(o))
            && !open.named
            && let Some(passage) = self.out[open.passage].as_mut()
        {
            open.named = true;
            passage.name = name;
            passage.titled = true;
        }
    }

    /// The title in braces after the command at `at`.
    fn title_after(&self, at: usize) -> String {
        let mut arguments = self.reading.arguments(at);
        arguments.star();
        arguments.option();
        arguments.group().map_or_else(String::new, |g| {
            one_line(&plain(
                self.reading,
                opening(self.reading, g.open + 1..g.close),
            ))
        })
    }

    fn caption(&mut self, at: usize) {
        let title = self.title_after(at);
        self.name_innermost(|o| matches!(o.holds, Holds::Float(_)), sentence(&title));
    }

    fn label(&mut self, name: &str, at: usize) {
        let name = name.trim();
        // (One with a `#1` in it is made where its command is used.)
        if name.is_empty() || name.contains(['#', '\\', '{']) {
            return;
        }
        self.labels.push(Label {
            name: name.to_string(),
            at,
        });
        if let Some(formula) = self.formulas.last_mut() {
            formula.label.get_or_insert_with(|| name.to_string());
            return;
        }
        if let Some(open) = self.open.last_mut() {
            open.label.get_or_insert_with(|| name.to_string());
        }
    }

    /// `\\`: the row of the formula read ends, where it is its own and not
    /// a matrix's in it.
    fn row(&mut self, at: usize) {
        let depth = self.environments.len();
        let Some(formula) = self.formulas.last_mut().filter(|f| f.depth == depth) else {
            return;
        };
        let row = formula.row..at + 1;
        formula.row = at + 1;
        if let Some(label) = formula.label.take() {
            formula.rows.push((row, label));
        }
    }

    fn end_formula(&mut self) {
        let Some(mut formula) = self.formulas.pop() else {
            return;
        };
        if let Some(label) = formula.label.take() {
            formula.rows.push((formula.row..formula.after, label));
        }
        // One label is the whole formula's.
        if let [(row, _)] = formula.rows.as_mut_slice() {
            *row = formula.begin..formula.after;
        }
        for (row, label) in formula.rows {
            // (From the row's first sign, not its line break.)
            let mut first = row.start;
            while first + 1 < row.end && self.reading.text(first).trim().is_empty() {
                first += 1;
            }
            let text = self.reading.text(first);
            let start = self.byte(first) + (text.len() - text.trim_start().len());
            let end = self.end_before(row.end).max(start);
            let passage = self.push(kind::EQUATION, one_line(&label), start, start);
            if let Some(p) = self.out[passage].as_mut() {
                p.end = end;
            }
        }
    }

    /// `\bibitem[label]{key}`: a work, as far as the next.
    fn bibitem(&mut self, at: usize) {
        let mut arguments = self.reading.arguments(at);
        arguments.option();
        let Some(key) = arguments.short() else { return };
        if self.open.last().is_some_and(|o| {
            self.out[o.passage]
                .as_ref()
                .is_some_and(|p| p.kind == kind::WORK)
        }) {
            let i = self.open.len() - 1;
            self.open[i].end = at;
            self.end_passage();
        }
        let name = self.reading.inside(key).trim().to_string();
        let start = self.byte(at);
        let head = self.reading.tokens[key.close].end;
        let passage = self.push(kind::WORK, name, start, head);
        let end = self.held_to();
        self.open.push(Open {
            passage,
            end,
            holds: Holds::Nothing,
            named: true,
            label: None,
            environment: false,
            level: None,
            text: key.close + 1..end,
        });
    }

    /// A command or an environment the file defines: one of several lines
    /// is a function, which others call and Explain explains; one of a
    /// line, a macro.
    fn definition(&mut self, definition: &Definition) {
        let reading = self.reading;
        let name = &reading.source[definition.name.clone()];
        let start = self.byte(definition.at);
        let last = definition.after.max(definition.at + 1) - 1;
        let end = reading.tokens[last].end;
        let lines = reading.line(end.saturating_sub(1).max(start)) - reading.line(start) + 1;
        let of = match definition.defines {
            Defines::Environment | Defines::Theorem => kind::ENVIRONMENT,
            Defines::Alias => "macro",
            Defines::Command if lines > 1 => "function",
            Defines::Command => "macro",
        };
        let head = match definition.body.is_empty() {
            true => end,
            false => self.byte(definition.body.start),
        };
        let passage = self.push(of, name.trim().to_string(), start, head);
        if let Some(p) = self.out[passage].as_mut() {
            p.end = end;
        }
    }

    /// The text before the first section, or with none at all — a section
    /// of a paper in a file of its own, whose title is where the file is
    /// taken in — as a passage called by its first words.
    fn untitled(&mut self) {
        let reading = self.reading;
        let commands = |name: &str| (0..reading.tokens.len()).any(|at| reading.command(at) == name);
        let document = reading
            .environments
            .iter()
            .find(|e| reading.name(e) == "document");
        let (first, mut last) = match document {
            Some(document) => (document.body, document.end),
            // A class, a package, the settings of a document.
            None if [
                "documentclass",
                "ProvidesPackage",
                "ProvidesClass",
                "ProvidesFile",
                "endpreamble",
            ]
            .into_iter()
            .any(commands) =>
            {
                return;
            }
            None => (0, reading.tokens.len()),
        };
        // The passages so far, in the order they begin. (What a command
        // stands for is none.)
        let mut held: Vec<Range<usize>> = Vec::new();
        let mut abstract_ends = 0;
        for passage in self.out.iter().flatten() {
            let heading = passage.kind == kind::HEADING;
            if heading && !reading.source[passage.start..].starts_with("\\begin") {
                let at = reading.tokens.partition_point(|t| t.start < passage.start);
                last = last.min(at);
            } else if heading {
                abstract_ends = abstract_ends.max(passage.end);
            }
            held.push(passage.start..passage.end);
        }
        held.sort_by_key(|h| (h.start, std::cmp::Reverse(h.end)));
        let mut definitions = reading.definitions.iter().filter(|d| !d.nested).peekable();
        // (What draws a picture or sets a table is no text.)
        let mut drawn = reading
            .environments
            .iter()
            .filter(|e| {
                [
                    "picture",
                    "tikz",
                    "tabular",
                    "tabl",
                    "tblr",
                    "axis",
                    "forest",
                    "prooftree",
                ]
                .iter()
                .any(|word| reading.name(e).contains(word))
            })
            .peekable();
        let mut inside = held.iter().peekable();
        let mut runs: Vec<usize> = Vec::new();
        let mut at = first;
        while at < last {
            let token = reading.tokens[at];
            while drawn.next_if(|e| e.after <= at).is_some() {}
            if let Some(picture) = drawn.next_if(|e| e.begin <= at) {
                at = picture.after.max(at + 1);
                continue;
            }
            while definitions.next_if(|d| d.after <= at).is_some() {}
            if let Some(definition) = definitions.next_if(|d| d.at <= at) {
                at = definition.after.max(at + 1);
                continue;
            }
            while inside.next_if(|h| h.end <= token.start).is_some() {}
            let within = inside.peek().is_some_and(|h| h.start <= token.start);
            match token.piece {
                Piece::Open if !within => {
                    at = reading.pair(at).filter(|&close| close > at).unwrap_or(at);
                }
                // (Options: `\\tikzstyle{start} = [rectangle, rounded corners]`.)
                Piece::BracketOpen if !within && at > 0 => {
                    if let Some(options) = reading.arguments(at - 1).option() {
                        at = options.close;
                    }
                }
                Piece::Text if !within && token.start >= abstract_ends => runs.push(at),
                _ => {}
            }
            at += 1;
        }
        if !crate::passages::is_prose(runs.iter().map(|&at| reading.text(at))) {
            return;
        }
        // From the start of the paragraph its first words are in.
        let Some(&words) = runs
            .iter()
            .find(|&&at| crate::passages::run_length(reading.text(at)) != (0, 0))
        else {
            return;
        };
        let before = held
            .iter()
            .filter(|h| h.end <= reading.tokens[words].start)
            .map(|h| h.end)
            .max()
            .unwrap_or(0);
        let mut from = words;
        while from > first
            && reading.tokens[from - 1].piece != Piece::Blank
            && reading.tokens[from - 1].start >= before
        {
            from -= 1;
        }
        while from < words
            && (reading.text(from).trim().is_empty()
                || matches!(reading.tokens[from].piece, Piece::Comment | Piece::Blank))
        {
            from += 1;
        }
        let text = reading.text(from);
        let start = reading.tokens[from].start + (text.len() - text.trim_start().len());
        let name = opening_words(&plain(reading, opening(reading, from..last)));
        let end = self.end_before(last);
        if name.is_empty() || end <= start {
            return;
        }
        let passage = self.push(kind::HEADING, one_line(&name), start, start);
        if let Some(p) = self.out[passage].as_mut() {
            p.end = end;
        }
    }

    /// The passages, in the order they begin, and the labels.
    fn finish(self) -> (Vec<Passage>, Vec<Label>) {
        let mut passages: Vec<Passage> = self.out.into_iter().flatten().collect();
        passages.sort_by(|a, b| a.start.cmp(&b.start).then(b.end.cmp(&a.end)));
        (passages, self.labels)
    }
}

/// The title the sectioning command at token `at` is given: its short form,
/// where it has one, and the title.
pub(super) fn title_given(reading: &Reading, at: usize) -> Option<(Option<Group>, Group)> {
    let mut arguments = reading.arguments(at);
    arguments.star();
    let short = arguments.option();
    let mut title = arguments.short()?;
    // A project's own may take more than its title, which is the one that
    // reads as a title: `\olchapter{fol}{com}{Completeness}`.
    if !read::is_section(reading.command(at)) {
        let titled = |group: Group| {
            let text = reading.inside(group).trim();
            text.contains(' ') || text.starts_with(|c: char| c.is_uppercase() || !c.is_ascii())
        };
        let mut next = arguments;
        while !titled(title)
            && next.at == title.close + 1
            && let Some(group) = next.short()
            && group.open == title.close + 1
        {
            title = group;
        }
    }
    Some((short, title))
}

/// The first tokens of `body`, enough for its opening words.
fn opening(reading: &Reading, body: Range<usize>) -> Range<usize> {
    let mut at = body.start;
    // Past its label, its blank lines.
    while at < body.end {
        let blank = match reading.tokens[at].piece {
            Piece::Comment | Piece::Blank => true,
            Piece::Text => reading.text(at).trim().is_empty(),
            Piece::Command if is_label(reading.command(at)) => {
                let mut arguments = reading.arguments(at);
                match arguments.short() {
                    Some(group) => {
                        at = group.close + 1;
                        continue;
                    }
                    None => false,
                }
            }
            _ => false,
        };
        if !blank {
            break;
        }
        at += 1;
    }
    at..body.end.min(at + 120)
}

/// The first sentence of a caption.
pub(crate) fn sentence(caption: &str) -> String {
    let end = caption
        .match_indices(". ")
        .map(|(at, _)| at)
        // (Not after `Fig` or an initial.)
        .find(|&at| {
            let word = caption[..at].rsplit(' ').next().unwrap_or("");
            word.chars().count() > 3 && at > 12
        });
    match end {
        Some(end) => caption[..end].to_string(),
        None => caption.trim_end_matches('.').to_string(),
    }
}

/// Whether the command `name` labels the place it is at: LaTeX's `\label`,
/// and a project's own named after it.
pub(super) fn is_label(name: &str) -> bool {
    name == "label"
        || (name.ends_with("label")
            && !name.contains('@')
            && !matches!(
                name,
                "xlabel"
                    | "ylabel"
                    | "zlabel"
                    | "clabel"
                    | "makelabel"
                    | "newlabel"
                    | "itemlabel"
                    | "enumlabel"
                    | "descriptionlabel"
                    | "itemizelabel"
                    | "axislabel"
                    | "nolabel"
                    | "theoremlabel"
                    | "sectionlabel"
                    | "thelabel"
                    | "mathlabel"
                    | "RightLabel"
                    | "LeftLabel"
            ))
}

/// Whether the command `name` refers to a label: `\ref`, `\cref`,
/// `\autoref`, and a project's own (`\olref`, `\thmref`).
pub(super) fn refers(name: &str) -> bool {
    matches!(
        name,
        "crefrange" | "Crefrange" | "hyperref" | "labelcref" | "labelcpageref"
    ) || (name.ends_with("ref") && !name.contains('@') && name != "href")
        || name.ends_with("Ref")
        || (name.starts_with("ref") && matches!(&name[3..], "range" | "eq" | "sec" | "fig" | "tab"))
}

/// Whether the command `name` cites works by their keys.
pub(super) fn cites(name: &str) -> bool {
    let cites = name == "nocite"
        || name.starts_with("cite")
        || name.ends_with("cite")
        || name.ends_with("cites")
        || (name.starts_with("Cite") || name.contains("cite") && !name.contains('@'));
    cites
        && !matches!(
            name,
            "citestyle"
                | "setcitestyle"
                | "defcitealias"
                | "bibcite"
                | "DeclareCiteCommand"
                | "citecolor"
                | "citenum"
                | "citereset"
                | "citetitlefont"
        )
        && !name.contains("setup")
}

/// What kind of statement an environment named `word` — or headed by it —
/// is.
pub(crate) fn statement_kind(word: &str) -> Option<&'static str> {
    statement_name(word).map(|(kind, _)| kind)
}

/// The same, and which of the names it has that papers give theirs, whole or
/// short, in the languages they are written in.
pub(crate) fn statement_name(word: &str) -> Option<(&'static str, &'static str)> {
    const NAMES: &[(&str, &[&str])] = &[
        (
            kind::THEOREM,
            &[
                "thm",
                "theo",
                "thrm",
                "theorem",
                "maintheorem",
                "mainthm",
                "lem",
                "lemm",
                "lemma",
                "prop",
                "propn",
                "prp",
                "proposition",
                "cor",
                "coro",
                "corol",
                "crl",
                "corollary",
                "clm",
                "claim",
                "subclaim",
                "conj",
                "conjecture",
                "cnj",
                "fact",
                "fct",
                "law",
                "principle",
                "observation",
                "obs",
                "result",
                "property",
                "criterion",
                "satz",
                "hilfssatz",
                "korollar",
                "folgerung",
                "behauptung",
                "vermutung",
                "théorème",
                "theoreme",
                "lemme",
                "corollaire",
                "conjecture",
                "teorema",
                "lema",
                "corolario",
                "proposición",
                "proposicion",
                "corollario",
                "proposizione",
                "теорема",
                "лемма",
                "следствие",
                "утверждение",
                "предложение",
                "定理",
                "引理",
                "命题",
                "命題",
                "推论",
                "推論",
                "系",
                "断言",
                "猜想",
                "予想",
                "補題",
                "补题",
                "性质",
                "性質",
                "정리",
                "보조정리",
                "명제",
                "따름정리",
                "추측",
            ],
        ),
        (
            kind::DEFINITION,
            &[
                "def",
                "defn",
                "defi",
                "dfn",
                "df",
                "defin",
                "definition",
                "defish",
                "notation",
                "notn",
                "nota",
                "convention",
                "conv",
                "terminology",
                "construction",
                "constr",
                "définition",
                "definición",
                "definicion",
                "definizione",
                "definição",
                "definicao",
                "определение",
                "обозначение",
                "定义",
                "定義",
                "记号",
                "記号",
                "约定",
                "정의",
            ],
        ),
        (
            kind::ASSUMPTION,
            &[
                "axiom",
                "axm",
                "ax",
                "assumption",
                "assump",
                "assum",
                "asm",
                "ass",
                "asmp",
                "hypothesis",
                "hyp",
                "hypo",
                "postulate",
                "condition",
                "cond",
                "annahme",
                "voraussetzung",
                "hypothèse",
                "hypothese",
                "axiome",
                "axioma",
                "аксиома",
                "公理",
                "假设",
                "假設",
                "仮定",
                "공리",
                "가정",
            ],
        ),
        (
            kind::EXAMPLE,
            &[
                "ex",
                "eg",
                "exa",
                "exam",
                "exmp",
                "exmpl",
                "expl",
                "example",
                "examples",
                "counterexample",
                "cexample",
                "cex",
                "illustration",
                "beispiel",
                "bsp",
                "exemple",
                "ejemplo",
                "esempio",
                "exemplo",
                "пример",
                "例",
                "例子",
                "例题",
                "例題",
                "예",
                "예제",
            ],
        ),
        (
            kind::EXERCISE,
            &[
                "exer",
                "exr",
                "exc",
                "exo",
                "xca",
                "exercise",
                "exercises",
                "prob",
                "prb",
                "problem",
                "pbm",
                "probd",
                "ques",
                "qst",
                "question",
                "task",
                "aufgabe",
                "übung",
                "uebung",
                "exercice",
                "ejercicio",
                "esercizio",
                "exercício",
                "exercicio",
                "упражнение",
                "задача",
                "练习",
                "習題",
                "习题",
                "問題",
                "问题",
                "演習",
                "練習",
                "연습문제",
                "문제",
            ],
        ),
        (
            kind::REMARK,
            &[
                "rem",
                "rmk",
                "rk",
                "remk",
                "remark",
                "remarks",
                "note",
                "notes",
                "nb",
                "comment",
                "discussion",
                "intuition",
                "warning",
                "caution",
                "bemerkung",
                "bem",
                "anmerkung",
                "remarque",
                "observación",
                "observacion",
                "osservazione",
                "observação",
                "observacao",
                "замечание",
                "注",
                "注意",
                "注记",
                "注記",
                "备注",
                "備考",
                "비고",
                "참고",
            ],
        ),
        (
            kind::PROOF,
            &[
                "proof",
                "pf",
                "prf",
                "prooof",
                "proofof",
                "proofsketch",
                "sketch",
                "solution",
                "sol",
                "soln",
                "answer",
                "ans",
                "beweis",
                "lösung",
                "loesung",
                "démonstration",
                "demonstration",
                "preuve",
                "demostración",
                "demostracion",
                "dimostrazione",
                "demonstração",
                "доказательство",
                "решение",
                "证明",
                "證明",
                "証明",
                "解",
                "解答",
                "答案",
                "증명",
                "풀이",
            ],
        ),
    ];
    let word = super::plain_text(word).trim().to_lowercase();
    let mut names = NAMES
        .iter()
        .flat_map(|(kind, names)| names.iter().map(move |n| (*kind, *n)));
    if let Some(whole) = names.clone().find(|(_, name)| *name == word) {
        return Some(whole);
    }
    // `mytheorem`, `theorem-A`, `unnumbered definition`, `lemma2`: by a whole
    // name in it, the longest — `proofoftheorem` is a proof. (Not a box a
    // slide has, `exampleblock`.)
    if word.chars().count() > 24 || word.ends_with("block") {
        return None;
    }
    if word.contains("proof") {
        return names.find(|(_, name)| *name == "proof");
    }
    const WITHIN: &[&str] = &[
        "theorem",
        "lemma",
        "proposition",
        "corollary",
        "conjecture",
        "claim",
        "definition",
        "assumption",
        "axiom",
        "hypothesis",
        "example",
        "exercise",
        "problem",
        "question",
        "remark",
        "solution",
    ];
    names
        .filter(|(_, name)| match name.is_ascii() {
            true => WITHIN.contains(name) && (word.starts_with(name) || word.ends_with(name)),
            false => name.chars().count() > 1 && word.contains(name),
        })
        .max_by_key(|(_, name)| name.len())
}

/// What the file refers to: labels, works, and the commands it uses that
/// LaTeX itself does not have.
pub(super) fn references(reading: &Reading) -> Vec<Reference> {
    let mut out = Vec::new();
    // The command each definition names, and its own command: no use.
    let mut named: HashSet<usize> = HashSet::new();
    for definition in &reading.definitions {
        named.insert(definition.at);
        let at = reading
            .tokens
            .partition_point(|t| t.start < definition.name.start);
        named.insert(at);
    }
    let keys = |group: Group, names: Names, out: &mut Vec<Reference>| {
        for key in listed(reading, group) {
            let name = &reading.source[key.clone()];
            // (`\nocite{*}`: every work there is.)
            if !name.is_empty() && name != "*" && !name.contains(['#', '\\', '{', '\n']) {
                out.push(Reference {
                    names,
                    name: name.to_string(),
                    at: key.start,
                    on: None,
                });
            }
        }
    };
    for at in 0..reading.tokens.len() {
        if reading.tokens[at].piece != Piece::Command || named.contains(&at) {
            continue;
        }
        let name = reading.command(at);
        let mut arguments = reading.arguments(at);
        if name == "hyperref" {
            if let Some(label) = arguments.option() {
                keys(label, Names::Label, &mut out);
            }
        } else if name == "crefrange" || name == "Crefrange" || name == "refrange" {
            arguments.star();
            for _ in 0..2 {
                if let Some(label) = arguments.short() {
                    keys(label, Names::Label, &mut out);
                }
            }
        } else if refers(name) {
            arguments.star();
            while arguments.option().is_some() {}
            if let Some(label) = arguments.short() {
                keys(label, Names::Label, &mut out);
            }
        } else if cites(name) {
            arguments.star();
            loop {
                while arguments.option().is_some() {}
                let Some(key) = arguments.short() else { break };
                keys(key, Names::Work, &mut out);
                // `\cites[1]{a}[2]{b}` goes on; `\cite{a} {text}` does not.
                if !name.ends_with("cites") {
                    break;
                }
            }
        }
        if name.len() > 1 && !super::is_builtin(name) {
            out.push(Reference {
                names: Names::Command,
                name: reading.text(at).to_string(),
                at: reading.tokens[at].start,
                on: None,
            });
        }
    }
    out
}

/// The mark of a package in an import's module: `\usepackage{amsmath}`.
pub const PACKAGE: &str = "package:";
/// Of a class: `\documentclass{article}`.
pub const CLASS: &str = "class:";
/// Of a bibliography: `\addbibresource{refs.bib}`.
pub const BIBLIOGRAPHY: &str = "bibliography:";
/// Of a file taken as it is written: `\lstinputlisting{main.py}`.
pub const VERBATIM: &str = "file:";
/// Of a name a command of the project's own is given, which may be a file's:
/// an import where there is one, and nothing where there is none.
pub const PERHAPS: &str = "perhaps:";
/// Of the document a file is a part of: `\documentclass[../main]{subfiles}`.
pub const PART_OF: &str = "part-of:";

/// A file or a package the file loads.
pub(crate) struct Loaded {
    /// It, as [`RawImport::module`] says it.
    pub module: String,
    /// The bytes its name is written in.
    pub name: Range<usize>,
    /// The token of the command that loads it.
    pub at: usize,
}

/// What the file loads.
fn imports(reading: &Reading) -> Vec<RawImport> {
    let import = |module: String, line: usize| RawImport {
        module,
        line,
        is_mod_decl: false,
    };
    let mut out: Vec<RawImport> = loaded(reading)
        .into_iter()
        .map(|loaded| import(loaded.module, reading.line(reading.tokens[loaded.at].start)))
        .collect();
    // By a command it makes itself, of what that is given: `\chap{intro}`
    // of `\newcommand{\chap}[1]{\input{chapters/#1}}`.
    let takes_in = |definition: &Definition| {
        let body = &reading.source[reading.span(&definition.body)];
        !definition.nested && body.contains('#') && takes_a_file_in(body)
    };
    if reading.definitions.iter().any(takes_in) {
        let made = Commands::of([reading.source]).expanded(reading.source);
        let inner = Reading::new(&made.text);
        for loaded in loaded(&inner) {
            if !out.iter().any(|known| known.module == loaded.module) {
                let line = made.line(inner.tokens[loaded.at].start);
                out.push(import(loaded.module, line));
            }
        }
        out.sort_by_key(|import| import.line);
    }
    out
}

/// The names a group holds, between its commas, in bytes.
pub(super) fn listed(reading: &Reading, group: Group) -> Vec<Range<usize>> {
    let bytes = reading.bytes(group);
    let mut at = bytes.start;
    reading.source[bytes]
        .split(',')
        .map(|name| {
            let start = at + (name.len() - name.trim_start().len());
            at += name.len() + 1;
            start..start + name.trim().len()
        })
        .collect()
}

/// What the file loads, and where each is named.
pub(crate) fn loaded(reading: &Reading) -> Vec<Loaded> {
    let mut out = Vec::new();
    let mut add = |mark: &str, name: &str, written: Range<usize>, at: usize| {
        let mut name = name.trim().trim_matches('"');
        let mut mark = mark;
        // `\input{\chapters/intro}`: in a folder a command names.
        if mark.is_empty()
            && name.starts_with('\\')
            && let Some((folder, rest)) = name.split_once('/')
            && folder[1..]
                .chars()
                .all(|c| c.is_ascii_alphabetic() || c == '@')
        {
            mark = PERHAPS;
            name = rest;
        }
        if name.is_empty() || name.contains(['#', '\\', '{', '\n']) {
            return;
        }
        out.push(Loaded {
            module: format!("{mark}{name}"),
            name: written,
            at,
        });
    };
    let class = reading.class();
    for at in 0..reading.tokens.len() {
        let name = reading.command(at);
        let mut arguments = reading.arguments(at);
        match name {
            "documentclass" | "documentstyle" if class != Some(at) => {}
            "input" | "include" | "subfile" | "subfileinclude" | "includestandalone"
            | "InputIfFileExists" | "loadglsentries" | "@input" => {
                arguments.option();
                if let Some(file) = arguments.short() {
                    add("", reading.inside(file), reading.bytes(file), at);
                } else if name == "input"
                    && let Some(next) = reading.tokens.get(at + 1)
                    && next.piece == Piece::Text
                {
                    // TeX's own form: `\input macros`.
                    let text = &reading.source[next.start..next.end];
                    let word = text.split_whitespace().next().unwrap_or("");
                    if text.starts_with(' ') && word.chars().all(is_path) {
                        let start = next.start + (text.len() - text.trim_start().len());
                        add("", word, start..start + word.len(), at);
                    }
                }
            }
            "import" | "subimport" | "includefrom" | "subincludefrom" | "inputfrom"
            | "subinputfrom" => {
                arguments.star();
                if let (Some(folder), Some(file)) = (arguments.short(), arguments.short()) {
                    let written = reading.bytes(folder).start..reading.bytes(file).end;
                    let folder = reading.inside(folder).trim().trim_end_matches('/');
                    let file = reading.inside(file).trim();
                    match folder.is_empty() {
                        true => add("", file, written, at),
                        false => add("", &format!("{folder}/{file}"), written, at),
                    }
                }
            }
            "usepackage"
            | "RequirePackage"
            | "RequirePackageWithOptions"
            | "usetheme"
            | "usecolortheme"
            | "usefonttheme"
            | "useinnertheme"
            | "useoutertheme" => {
                arguments.option();
                let Some(names) = arguments.short() else {
                    continue;
                };
                let before = match name {
                    "usetheme" => "beamertheme",
                    "usecolortheme" => "beamercolortheme",
                    "usefonttheme" => "beamerfonttheme",
                    "useinnertheme" => "beamerinnertheme",
                    "useoutertheme" => "beameroutertheme",
                    _ => "",
                };
                for written in listed(reading, names) {
                    let package = &reading.source[written.clone()];
                    if !package.is_empty() {
                        let (folder, file) = package.rsplit_once('/').unwrap_or(("", package));
                        let slash = if folder.is_empty() { "" } else { "/" };
                        let name = format!("{folder}{slash}{before}{file}");
                        add(PACKAGE, &name, written, at);
                    }
                }
            }
            "documentclass" | "documentstyle" | "LoadClass" | "LoadClassWithOptions" => {
                let options = arguments.option();
                if let Some(group) = arguments.short() {
                    let class = reading.inside(group).trim();
                    // `\documentclass[../main.tex]{subfiles}`: of that
                    // document, which is what it loads.
                    if let Some(main) = options.filter(|_| class == "subfiles") {
                        add(PART_OF, reading.inside(main), reading.bytes(main), at);
                        continue;
                    }
                    add(CLASS, class, reading.bytes(group), at);
                }
            }
            "bibliography" | "addbibresource" | "addglobalbib" | "addsectionbib" => {
                arguments.option();
                if let Some(files) = arguments.short() {
                    for written in listed(reading, files) {
                        add(BIBLIOGRAPHY, &reading.source[written.clone()], written, at);
                    }
                }
            }
            // A project's own (`\olimport[folder/]{file}`): a file, where
            // there is one of the name.
            _ if loads(name) => {
                let folder = arguments
                    .option()
                    .map_or("", |g| reading.inside(g).trim())
                    .trim_end_matches('/');
                if let Some(group) = arguments.short() {
                    let file = reading.inside(group).trim();
                    let path = match folder.is_empty() {
                        true => file.to_string(),
                        false => format!("{folder}/{file}"),
                    };
                    if path.chars().all(is_path) {
                        add(PERHAPS, &path, reading.bytes(group), at);
                    }
                }
            }
            "lstinputlisting" | "verbatiminput" | "VerbatimInput" | "BVerbatimInput" => {
                arguments.option();
                if let Some(file) = arguments.short() {
                    add(VERBATIM, reading.inside(file), reading.bytes(file), at);
                }
            }
            "inputminted" => {
                arguments.option();
                arguments.short();
                if let Some(file) = arguments.short() {
                    add(VERBATIM, reading.inside(file), reading.bytes(file), at);
                }
            }
            _ => {}
        }
    }
    out
}

/// Whether what stands in an environment's brackets is its options
/// (`width=3cm`), not its title.
fn are_options(text: &str) -> bool {
    let word = |key: &str| {
        let key = key.trim();
        !key.is_empty()
            && key
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '/' | '.'))
    };
    // `standalone, paperwidth=6cm`: the words before the first `=`.
    text.split_once('=')
        .is_some_and(|(keys, _)| keys.split(',').all(word))
}

/// Whether a command whose body is `text` takes a file in.
pub(super) fn takes_a_file_in(text: &str) -> bool {
    let commands = [
        "\\input",
        "\\include",
        "\\subfile",
        "\\import",
        "\\subimport",
        "\\InputIfFileExists",
    ];
    commands.iter().any(|command| {
        text.match_indices(command).any(|(at, _)| {
            let after = text[at + command.len()..].chars().next();
            !after.is_some_and(|c| c.is_ascii_alphabetic() || c == '@')
        })
    })
}

/// Whether the command `name`, none of LaTeX's, loads a file by its name.
pub(super) fn loads(name: &str) -> bool {
    ["import", "input", "include"]
        .iter()
        .any(|end| name.len() > end.len() && name.ends_with(end))
        && !name.contains('@')
        && !super::is_builtin(name)
}

fn is_path(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '.' | '/' | '_' | '-')
}

/// How an import reads as the command that wrote it.
pub fn statement(module: &str) -> String {
    for (mark, command) in [
        (PACKAGE, "usepackage"),
        (CLASS, "documentclass"),
        (BIBLIOGRAPHY, "bibliography"),
        (VERBATIM, "lstinputlisting"),
        (PERHAPS, "input"),
    ] {
        if let Some(name) = module.strip_prefix(mark) {
            return format!("\\{command}{{{name}}}");
        }
    }
    if let Some(main) = module.strip_prefix(PART_OF) {
        return format!("\\documentclass[{main}]{{subfiles}}");
    }
    format!("\\input{{{module}}}")
}
