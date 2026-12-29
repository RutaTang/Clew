//! What the language servers say is wrong with the code: where each
//! problem is marked in its file ([`marked`]), the list of them the
//! Problems view shows ([`App::problems`]), and the keys that step through
//! a file's ([`App::step_problem`]).
//!
//! They are the servers' own diagnostics, kept as they publish them
//! (`clew_core::lsp::client`): Clew works out none. A language with no
//! server running has none, and most servers speak only of the files they
//! have been shown.

use clew_core::lsp::client::Diag;

use crate::app::prelude::*;
use crate::viewer::{Col, PositionEncoding};
use crate::*;

/// The most lines one problem is marked on. A range longer than this is a
/// whole item's — a function with something missing — and is marked on its
/// first line, which names it: underlined from top to bottom it said
/// nothing of where.
pub(crate) const MARKED_LINES_MOST: usize = 100;

/// The gravest a problem is and is still listed: LSP's severities run from
/// 1, an error, to 4, a hint — which is underlined faintly, and is no
/// problem.
pub(crate) const LISTED_UP_TO: u8 = 3;

/// Where `d` is underlined in `v`: on each line of its range, the columns
/// it covers there — from its start to the line's end on the first of
/// several, a line's own words (its indentation left clear) on those
/// between, and up to its end on the last. The peek answers on the same
/// columns (`App::problem_at`).
pub(crate) fn marked(v: &Viewer, d: &Diag, encoding: PositionEncoding) -> Vec<(usize, Col, Col)> {
    let (last_line, last_char) = d.last;
    if last_line <= d.line {
        let (c0, c1) = v.lsp_span(d.line, d.char_start, d.char_end, encoding);
        return vec![(d.line, c0, c1)];
    }
    let (start, _) = v.lsp_span(d.line, d.char_start, d.char_start, encoding);
    let first = (d.line, start, Col(v.line_len(d.line).max(start.0 + 1)));
    if last_line - d.line >= MARKED_LINES_MOST {
        return vec![first];
    }
    let mut out = vec![first];
    for line in d.line + 1..=last_line {
        let from = v.first_non_blank(line);
        let to = match line == last_line {
            // (Ending at a line's start, it ends with the line before.)
            true if last_char == 0 => 0,
            true => v.lsp_span(line, 0, last_char, encoding).1.0,
            false => v.line_len(line),
        };
        if from < to {
            out.push((line, Col(from), Col(to)));
        }
    }
    out
}

/// One problem of the list: where it is and what its server says of it.
#[derive(Debug, Clone)]
pub(crate) struct Problem<'a> {
    /// Its file, and the file's name in the project.
    pub abs: PathBuf,
    pub rel: String,
    pub said: &'a Diag,
    /// The encoding its server counts columns in.
    pub encoding: PositionEncoding,
}

impl Problem<'_> {
    /// Its message as a list says it: on one line, its runs of blanks and
    /// line breaks each a space — a compiler's message is set in lines for a
    /// terminal as wide as it likes.
    pub(crate) fn words(&self) -> String {
        self.said
            .message
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Which of the Problems view's problems show: all of them, the errors,
/// or the warnings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProblemFilter {
    All,
    Errors,
    Warnings,
}

impl ProblemFilter {
    /// Whether a problem as grave as `severity` shows.
    pub(crate) fn shows(self, severity: u8) -> bool {
        match self {
            ProblemFilter::All => true,
            ProblemFilter::Errors => severity == 1,
            ProblemFilter::Warnings => severity == 2,
        }
    }
}

impl App {
    /// What the language servers say is wrong, as they have said it by
    /// now: of the file being read, or of every file of the project they
    /// have spoken of — file by file, and down each file. Hints are left
    /// out ([`LISTED_UP_TO`]), and so is what a server says of files
    /// outside the project, which it reads on the project's behalf.
    pub(crate) fn problems(&self, level: ReadLevel) -> Vec<Problem<'_>> {
        let open = self.active_viewer().map(|v| v.abs.as_path());
        if level == ReadLevel::File && open.is_none() {
            return Vec::new();
        }
        let root = self.proj.project.as_ref().map(|p| p.root.as_path());
        // A notebook's are said of its script: listed under the notebook.
        let scripts: HashMap<PathBuf, &Path> = self
            .proj
            .panes
            .iter()
            .flatten()
            .filter(|v| v.notebook.is_some())
            .map(|v| (v.lsp_path(), v.abs.as_path()))
            .collect();
        let mut out = Vec::new();
        for (key, snapshot) in &self.proj.link.lsp_snapshots {
            let (Ok(snapshot), Some(LspSlot::Ready(client))) =
                (snapshot, self.proj.link.lsp.get(key))
            else {
                continue;
            };
            for (path, said) in snapshot.files() {
                let abs = scripts.get(path).copied().unwrap_or(path);
                let listed = match level {
                    ReadLevel::File => open == Some(abs),
                    ReadLevel::Project => root.is_some_and(|root| abs.starts_with(root)),
                };
                if !listed {
                    continue;
                }
                let rel = self.rel_of(abs);
                out.extend(
                    said.iter()
                        .filter(|d| d.severity <= LISTED_UP_TO)
                        .map(|d| Problem {
                            abs: abs.to_path_buf(),
                            rel: rel.clone(),
                            said: d,
                            encoding: client.encoding,
                        }),
                );
            }
        }
        out.sort_by(|a, b| {
            let at = |p: &Problem<'_>| (p.said.line, p.said.char_start, p.said.severity);
            a.rel
                .cmp(&b.rel)
                .then(at(a).cmp(&at(b)))
                .then_with(|| a.said.message.cmp(&b.said.message))
        });
        out
    }

    /// Whether a server is still to say what it found in what the list is
    /// of: the list waits for it, where "No Diagnosis" would be said too
    /// soon.
    pub(crate) fn problems_coming(&self, level: ReadLevel) -> bool {
        let link = &self.proj.link;
        let coming = |key: &str| match link.lsp.get(key) {
            Some(LspSlot::Starting) => true,
            Some(LspSlot::Ready(_)) => matches!(
                link.lsp_snapshots.get(key),
                Some(Ok(server))
                    if server.awaiting_diagnostics || server.busy || server.progress.is_some()
            ),
            _ => false,
        };
        match level {
            ReadLevel::File => self
                .active_viewer()
                .and_then(|v| v.lsp_lang())
                .is_some_and(|lang| coming(lang) || coming(&super::lsp::also_key(lang))),
            ReadLevel::Project => link.lsp.keys().any(|key| coming(key)),
        }
    }

    /// The Problems view's list, read from its top: what a search, the
    /// filter or the switch leaves of it is another list.
    pub(crate) fn problems_from_the_top(&self) -> Task<Message> {
        operation::scroll_to(ui::problems_list_id(), AbsoluteOffset { x: 0.0, y: 0.0 })
    }

    /// The Problems view, shown of the file being read: what the status
    /// bar's counts open.
    pub(crate) fn on_problems_show(&mut self) -> Task<Message> {
        self.proj.problems_level = ReadLevel::File;
        self.on_sidebar_tab_picked(SidebarTab::Problems)
    }

    /// To a problem of the list: its file, at the place its server named.
    pub(crate) fn on_problem_open(
        &mut self,
        abs: PathBuf,
        line: usize,
        character: usize,
        encoding: PositionEncoding,
    ) -> Task<Message> {
        self.open_search_hit(abs, line + 1, Some((character, encoding)))
    }

    /// To the next problem of the file being read after the caret, or
    /// (`forward` false) to the one before it, round from its last to its
    /// first — and what is wrong there said at the caret, as Show Info says
    /// it. With none in the file, said so.
    pub(crate) fn step_problem(&mut self, forward: bool) -> Task<Message> {
        let Some(v) = self.active_viewer() else {
            return Task::none();
        };
        let caret = v.caret.unwrap_or((0, 0));
        let mut places: Vec<(usize, usize)> = self
            .problems(ReadLevel::File)
            .iter()
            .map(|p| {
                let d = p.said;
                let (col, _) = v.lsp_span(d.line, d.char_start, d.char_end, p.encoding);
                (d.line, col.0)
            })
            .collect();
        places.sort_unstable();
        places.dedup();
        let to = match forward {
            true => places.iter().find(|at| **at > caret).or(places.first()),
            false => places
                .iter()
                .rev()
                .find(|at| **at < caret)
                .or(places.last()),
        };
        let Some(&(line, col)) = to else {
            self.status = tr!("No Diagnosis").into();
            return Task::none();
        };
        let moved = self.caret_to(line, col);
        self.invalidate_hover();
        let said = self.peek_at_caret();
        Task::batch([moved, said])
    }
}
