//! What is said of a LaTeX run. A compiler writes a line for every file it
//! loads, and all of it again for every pass: some two hundred lines for a
//! paper of one page, its one error among them. Said here are the programs
//! that run, the errors — each once, with the line it is on — and what is
//! still so at the end: the words of the program that gathers the works,
//! and the warnings of the last pass. What fails with no error of its own
//! is said as it was written.

use std::collections::{HashSet, VecDeque};

/// The lines of a run kept for one that fails and says no error.
const MOST_HELD: usize = 200;

/// The lines an error's own context takes at most.
const LONGEST_ERROR: usize = 14;

/// Whose words a run writes now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Speaker {
    /// latexmk, between two programs.
    Latexmk,
    Tex,
    Bibtex,
    Biber,
    /// A driver that makes the PDF of what TeX wrote, an index's program:
    /// their errors alone are of use.
    Other,
}

/// A LaTeX run, as it is heard.
pub(super) struct Heard<'a> {
    said: &'a mut dyn FnMut(&str, bool),
    speaker: Speaker,
    /// The programs run.
    steps: usize,
    /// What the run wrote last.
    held: VecDeque<String>,
    /// What was said: every pass writes an error again.
    told: HashSet<String>,
    /// The error being read, line by line, and whether its source line was.
    error: Vec<String>,
    source_line: bool,
    /// Whether an error was said.
    failed: bool,
    /// The warnings of the pass that runs, whether the last line was one's,
    /// and whether the pass asks for another.
    warnings: Vec<String>,
    warning: bool,
    again: bool,
    /// What BibTeX or Biber last said, each time it was called another way
    /// (a book may have a list of works for each chapter), and which of it
    /// is an error. Run again it says all of it again, or is content by
    /// then: the first time there may be no citation written down for it.
    works: Vec<(String, Vec<(String, bool)>)>,
    /// The file a pass says it wrote, with what it says of it; and the one
    /// latexmk names.
    written: Option<(String, String)>,
    named: Option<String>,
    /// Nothing had changed since the run before, which had failed: its
    /// errors were not written again.
    hushed: bool,
}

/// What a run left.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Left {
    /// The file it says it made, a PDF or what one is made of.
    pub file: Option<String>,
    /// What it says of it (`1 page, 93149 bytes`), where it is the PDF.
    pub about: String,
    /// Nothing was to do: it is as a run before made it.
    pub kept: bool,
}

impl<'a> Heard<'a> {
    pub fn new(said: &'a mut dyn FnMut(&str, bool)) -> Heard<'a> {
        Heard {
            said,
            speaker: Speaker::Latexmk,
            steps: 0,
            held: VecDeque::new(),
            told: HashSet::new(),
            error: Vec::new(),
            source_line: false,
            failed: false,
            warnings: Vec::new(),
            warning: false,
            again: false,
            works: Vec::new(),
            written: None,
            named: None,
            hushed: false,
        }
    }

    /// A program starts, called as `command`.
    pub fn step(&mut self, command: &str) {
        self.end_error();
        self.steps += 1;
        // (The options every pass is given say nothing of this one.)
        let words: Vec<&str> = command
            .split_whitespace()
            .filter(|word| {
                !matches!(
                    *word,
                    "-interaction=nonstopmode" | "-file-line-error" | "-recorder"
                )
            })
            .collect();
        let program = words.first().copied().unwrap_or_default();
        let program = program.trim_matches('"').rsplit(['/', '\\']).next();
        let program = program.unwrap_or_default().to_ascii_lowercase();
        let program = program.strip_suffix(".exe").unwrap_or(&program);
        self.speaker = match program {
            "biber" => Speaker::Biber,
            _ if program.contains("bibtex") => Speaker::Bibtex,
            _ if program.contains("tex") && !program.contains("latexmk") => Speaker::Tex,
            _ => Speaker::Other,
        };
        let words = words.join(" ").replace('"', "");
        match self.speaker {
            Speaker::Tex => {
                self.warnings.clear();
                self.again = false;
            }
            Speaker::Bibtex | Speaker::Biber => {
                self.works.retain(|(called, _)| *called != words);
                self.works.push((words.clone(), Vec::new()));
            }
            Speaker::Latexmk | Speaker::Other => {}
        }
        (self.said)(&words, false);
    }

    /// A line the run wrote, `stderr` on its stderr.
    pub fn line(&mut self, line: &str, stderr: bool) {
        let line = line.trim_end();
        if self.held.len() == MOST_HELD {
            self.held.pop_front();
        }
        self.held.push_back(line.to_string());
        if line.contains("gave an error in previous invocation of latexmk") {
            self.hushed = self.steps == 0;
        }
        // latexmk's remarks to itself, and heard on a stream of their own:
        // no part of what a program is saying.
        if stderr {
            return;
        }
        let quoted = |start: &str| line.strip_prefix(start)?.strip_suffix('\'');
        if let Some(command) = quoted("Running '") {
            return self.step(command);
        }
        if let Some(file) = quoted("Latexmk: Log file says output to '") {
            self.named = Some(file.to_string());
        }
        if let Some(files) = line.strip_prefix("Latexmk: All targets (") {
            let files = files.split(") ").next().unwrap_or(files);
            self.named = last_pdf(files).or(self.named.take());
        }
        if line.starts_with("Latexmk: ") || line.starts_with("Rule '") {
            self.end_error();
            self.speaker = Speaker::Latexmk;
        }
        match self.speaker {
            Speaker::Latexmk => {}
            Speaker::Tex => self.tex(line),
            Speaker::Bibtex => self.bibtex(line),
            Speaker::Biber => {
                let error = line.starts_with("ERROR - ");
                if error || line.starts_with("WARN - ") {
                    self.of_works(line, error);
                }
            }
            Speaker::Other => {
                let lower = line.to_ascii_lowercase();
                let error = lower.contains("fatal:") || lower.contains("error:");
                if error || lower.contains("warning:") {
                    self.tell(line, error);
                }
            }
        }
    }

    /// A line of TeX's.
    fn tex(&mut self, line: &str) {
        if let Some((file, about)) = wrote(line) {
            self.end_error();
            // (The size of XeTeX's `main.xdv` is not the PDF's.)
            let about = match file.ends_with(".pdf") {
                true => about,
                false => about.split(',').next().unwrap_or_default(),
            };
            self.written = Some((file.to_string(), about.to_string()));
            return;
        }
        if is_error(line) {
            self.end_error();
            self.error.push(line.to_string());
            return;
        }
        if !self.error.is_empty() {
            // The source's line, cut where TeX stopped, its rest on the
            // line below: the last of what is said of an error.
            let rest = std::mem::replace(&mut self.source_line, false);
            if rest && !line.starts_with(' ') && !line.is_empty() {
                self.end_error();
            } else {
                let empty = match rest {
                    true => matches!(line.trim(), "" | "^^M"),
                    false => is_advice(line),
                };
                if !empty {
                    self.error.push(line.to_string());
                }
                self.source_line = !rest && is_source_line(line);
                if rest || self.error.len() >= LONGEST_ERROR {
                    self.end_error();
                }
                return;
            }
        }
        let goes_on = std::mem::replace(&mut self.warning, false);
        if goes_on
            && let Some(rest) = continued(line)
            && let Some(warning) = self.warnings.last_mut()
        {
            warning.push(' ');
            warning.push_str(rest);
            self.warning = true;
            return;
        }
        if !is_warning(line) {
            return;
        }
        // What asks for another pass, and what sums the others up.
        if line.contains("erun") || line.contains("may have changed") {
            self.again = true;
        } else if !line.contains("There were ") && !line.contains(" Font Warning: ") {
            self.warnings.push(line.to_string());
            self.warning = true;
        }
    }

    /// A line of BibTeX's.
    fn bibtex(&mut self, line: &str) {
        const ASIDE: &[&str] = &[
            "This is ",
            "The top-level auxiliary file",
            "A level-",
            "The style file",
            "Database file #",
            "Reallocat",
            "Capacity: ",
            "(There w",
            "----",
            "======",
        ];
        if line.trim().is_empty() || ASIDE.iter().any(|start| line.starts_with(start)) {
            return;
        }
        let warning = line.starts_with("Warning--") || line.starts_with("--line ");
        self.of_works(line, !warning);
    }

    /// A word of the program that gathers the works.
    fn of_works(&mut self, line: &str, error: bool) {
        if let Some((_, said)) = self.works.last_mut() {
            said.push((line.to_string(), error));
        }
    }

    /// Say `line`, once in a run.
    fn tell(&mut self, line: &str, error: bool) {
        self.failed |= error;
        if self.told.insert(line.to_string()) {
            (self.said)(line, error);
        }
    }

    /// The error being read is whole: said, unless a pass before said it.
    fn end_error(&mut self) {
        self.source_line = false;
        let error = std::mem::take(&mut self.error);
        if error.is_empty() {
            return;
        }
        self.failed = true;
        if self.told.insert(error.join("\n")) {
            for line in error {
                (self.said)(&line, true);
            }
        }
    }

    /// Whether the last pass asks for another.
    pub fn asks_again(&self) -> bool {
        self.again
    }

    /// Whether the run did nothing, and kept to itself that the one before
    /// had failed.
    pub fn hushed(&self) -> bool {
        self.hushed
    }

    /// The run is over, well or not.
    pub fn end(mut self, well: bool) -> Left {
        self.end_error();
        for (_, said) in std::mem::take(&mut self.works) {
            for (line, error) in said {
                self.tell(&line, error);
            }
        }
        for warning in std::mem::take(&mut self.warnings) {
            self.tell(&warning, false);
        }
        if !well && !self.failed {
            for line in std::mem::take(&mut self.held) {
                (self.said)(&line, false);
            }
        }
        let kept = self.steps == 0;
        match (self.named, self.written) {
            (Some(file), Some((_, about))) => Left {
                file: Some(file),
                about,
                kept,
            },
            (Some(file), None) => Left {
                file: Some(file),
                about: String::new(),
                kept,
            },
            (None, written) => {
                let (file, about) = written.unzip();
                Left {
                    file,
                    about: about.unwrap_or_default(),
                    kept,
                }
            }
        }
    }
}

/// The PDF of `files`, the names latexmk says are made, a blank between
/// them: `main.xdv build dir/main.pdf`.
fn last_pdf(files: &str) -> Option<String> {
    let before = files.strip_suffix(".pdf")?;
    let start = [".xdv ", ".dvi ", ".ps ", ".pdf "]
        .iter()
        .filter_map(|end| Some(before.rfind(end)? + end.len()))
        .max();
    Some(files[start.unwrap_or(0)..].to_string())
}

/// What TeX says it wrote, and what it says of it: `Output written on
/// main.pdf (1 page, 93149 bytes).`
fn wrote(line: &str) -> Option<(&str, &str)> {
    let rest = line.strip_prefix("Output written on ")?;
    let rest = rest.strip_suffix('.').unwrap_or(rest);
    Some(match rest.rsplit_once(" (") {
        Some((file, about)) => (file, about.strip_suffix(')').unwrap_or(about)),
        None => (rest, ""),
    })
}

/// Whether an error starts on `line`: `! Emergency stop.`, or the file and
/// the line it is on before it — `./main.tex:5: Undefined control
/// sequence.`
fn is_error(line: &str) -> bool {
    if line.starts_with('!') {
        return true;
    }
    // (A Windows path has a colon of its own.)
    line.match_indices(':').take(3).any(|(at, _)| {
        let (file, rest) = (&line[..at], &line[at + 1..]);
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        digits > 0 && rest[digits..].starts_with(": ") && file.contains('.') && !is_warning(file)
    })
}

/// Whether `line` is the source's own, of an error: `l.5 See \undefined`.
fn is_source_line(line: &str) -> bool {
    line.strip_prefix("l.")
        .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
}

/// Whether `line` is TeX's advice to one who sits before it, the same for
/// every error — or nothing.
fn is_advice(line: &str) -> bool {
    const ADVICE: &[&str] = &[
        "See the ",
        "Type ",
        "or enter new name.",
        "Enter file name:",
        "<read ",
        "<to be read again>",
        "For immediate help ",
        "Transcript written on ",
    ];
    let line = line.trim();
    matches!(line, "" | "...") || ADVICE.iter().any(|start| line.starts_with(start))
}

/// Whether a warning starts on `line`: LaTeX's, a package's, a class's.
fn is_warning(line: &str) -> bool {
    let whose = ["LaTeX ", "Package ", "Class ", "Module "];
    whose.iter().any(|whose| line.starts_with(whose)) && line.contains("Warning:")
}

/// The rest of a warning that goes on, on a line that begins with who
/// warns: `(hyperref)                removing `math shift' on …`.
fn continued(line: &str) -> Option<&str> {
    let (_, rest) = line.strip_prefix('(')?.split_once(')')?;
    rest.starts_with("  ").then(|| rest.trim())
}
