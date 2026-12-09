//! Lean's goals and statements drawn as mathematics: the terms Lean
//! prints, translated to TeX by rule (`clew_core::leanmath`) and drawn
//! in pieces a line can break between (`ui::mathflow`).
//!
//! Translating is quick and done where a term is first met; drawing is
//! done off the window's thread, under the renderer's guard. A goal's
//! answer is held back the moment its pieces take to draw, so a row
//! does not appear as Lean's text and turn into a formula. A term the
//! translator does not read, or the renderer cannot draw, stays as Lean
//! wrote it.

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::Arc;

use iced::Task;
use iced::widget::svg;

use clew_core::leanmath::{self, Statement};
use clew_core::leanproof;
use clew_core::lsp::client::LeanGoal;

use crate::ai::render::{self, MathPiece};
use crate::{App, Message, ProofMsg};

/// A piece of a formula, drawn: its picture, and its box in ems.
#[derive(Debug, Clone)]
pub(crate) struct Drawn {
    pub(crate) handle: svg::Handle,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) depth: f32,
    /// How far out in its formula the break before it lies
    /// ([`leanmath::Piece`]): where a line is best broken.
    pub(crate) rank: u8,
}

/// What a row begins with, before its term.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Lead {
    /// Nothing: the term alone (an expected type).
    None,
    /// A hypothesis's names: `x y :`. With no names, nothing.
    Names(Vec<String>),
    /// A goal's target: `⊢`.
    Target,
    /// What a definition defines, as Lean text: `f x :`.
    Defined(String),
    /// A definition's value: `:=`.
    Value,
}

/// One row to draw as mathematics: its lead, and its term as Lean text.
pub(crate) type MathRow = (Lead, String);

/// The mark of a hypothesis a step brought, and of one it changed.
pub(crate) const MARK_NEW: &str = "\\mathbf{+}";
pub(crate) const MARK_CHANGED: &str = "\\mathbf{\\sim}";

/// A row's pieces, ready to draw.
pub(crate) struct Flow {
    pub(crate) lead: Option<Drawn>,
    pub(crate) pieces: Vec<Drawn>,
}

/// How many terms are remembered before the memory starts again: a long
/// session meets tens of thousands of goals, most never again.
const MAX_TERMS: usize = 4000;

/// The formulas drawn so far, and those on their way.
#[derive(Debug, Default)]
pub(crate) struct LeanMath {
    /// A term's Lean text to its pieces, each its key and the rank of
    /// the break before it; `None` for a term the translator does not
    /// read.
    terms: HashMap<String, Option<Vec<(u64, u8)>>>,
    /// A lead to the key of its piece; `None` for one with no TeX.
    leads: HashMap<Lead, Option<u64>>,
    /// A piece's key to its picture; `None` for one that would not draw.
    drawn: HashMap<u64, Option<Drawn>>,
    /// Being drawn now, each with its TeX.
    pending: HashMap<u64, String>,
    /// Met and not yet sent to be drawn.
    queue: Vec<u64>,
}

/// A piece's key: its TeX, hashed.
fn key(tex: &str) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    tex.hash(&mut hasher);
    hasher.finish()
}

/// Where `:=` stands outside every bracket of `lean`: a hypothesis with
/// a value (`x : ℕ := 5`) has its type before it and its value after.
fn assigned(lean: &str) -> Option<(&str, &str)> {
    let mut depth = 0usize;
    let bytes = lean.as_bytes();
    for (i, c) in lean.char_indices() {
        match c {
            '(' | '[' | '{' | '⟨' | '⦃' => depth += 1,
            ')' | ']' | '}' | '⟩' | '⦄' => depth = depth.saturating_sub(1),
            ':' if depth == 0 && bytes.get(i + 1) == Some(&b'=') => {
                return Some((&lean[..i], &lean[i + 2..]));
            }
            _ => {}
        }
    }
    None
}

/// `lean` as TeX pieces: a term, or a type and the value given it.
fn translate(lean: &str) -> Option<Vec<leanmath::Piece>> {
    match assigned(lean) {
        Some((ty, value)) => {
            // The `:=` is the outermost place to break: all else lies
            // one deeper.
            let inner = |mut piece: leanmath::Piece| {
                piece.rank = piece.rank.saturating_add(1);
                piece
            };
            let mut pieces: Vec<_> = leanmath::pieces(ty)?.into_iter().map(inner).collect();
            let value: Vec<_> = leanmath::pieces(value)?.into_iter().map(inner).collect();
            pieces.push(leanmath::Piece {
                tex: "{}\\mathrel{:=}{}".to_string(),
                rank: 0,
            });
            pieces.extend(value);
            Some(pieces)
        }
        None => leanmath::pieces(lean),
    }
}

/// A lead as TeX; `None` for one that has none (and so its row is drawn
/// as text), `Some("")` for one that is nothing.
/// The turnstile before what is to be shown, drawn of two strokes as
/// heavy as a letter's stem: the font's own is all hairline, and the
/// row a goal turns on was the faintest thing in it.
const TURNSTILE: &str = "\\mathrel{\\rule{0.065em}{0.69em}\\rule[0.2175em]{0.46em}{0.065em}}";

fn lead_tex(lead: &Lead) -> Option<String> {
    Some(match lead {
        Lead::None => String::new(),
        Lead::Names(names) if names.is_empty() => String::new(),
        Lead::Names(names) => format!("{} :", leanmath::names(names)?),
        Lead::Target => TURNSTILE.to_string(),
        Lead::Defined(text) => format!("{} :", leanmath::term(text)?.join("")),
        Lead::Value => "\\mathrel{:=}".to_string(),
    })
}

impl LeanMath {
    /// The key of `tex`'s piece, queued to be drawn if it is new.
    fn piece(&mut self, tex: String) -> u64 {
        let key = key(&tex);
        if !self.drawn.contains_key(&key) && !self.pending.contains_key(&key) {
            self.pending.insert(key, tex);
            self.queue.push(key);
        }
        key
    }

    /// Meet `rows`: translate what is new in them, and queue its pieces.
    fn want(&mut self, rows: &[MathRow]) {
        if self.terms.len() > MAX_TERMS {
            // Begin again: what is on screen is met again as it is drawn
            // for, and a piece on its way still arrives.
            self.terms.clear();
            self.leads.clear();
            self.drawn.clear();
        }
        for mark in [MARK_NEW, MARK_CHANGED] {
            self.piece(mark.to_string());
        }
        for (lead, lean) in rows {
            if !self.leads.contains_key(lead) {
                let key = lead_tex(lead).map(|tex| match tex.is_empty() {
                    true => 0,
                    false => self.piece(tex),
                });
                self.leads.insert(lead.clone(), key);
            }
            if !self.terms.contains_key(lean) {
                let keys = translate(lean).map(|pieces| {
                    pieces
                        .into_iter()
                        .map(|piece| (self.piece(piece.tex), piece.rank))
                        .collect()
                });
                self.terms.insert(lean.clone(), keys);
            }
        }
    }

    /// Whether nothing `rows` need is still being drawn.
    fn ready(&self, rows: &[MathRow]) -> bool {
        let pending = |key: &u64| self.pending.contains_key(key);
        rows.iter().all(|(lead, lean)| {
            let lead = self.leads.get(lead).copied().flatten();
            let term = self.terms.get(lean).and_then(|keys| keys.as_ref());
            !lead.is_some_and(|key| pending(&key))
                && !term.is_some_and(|keys| keys.iter().any(|(key, _)| pending(key)))
        })
    }

    /// The pieces of the row `lead` and `lean`, when every one is drawn.
    pub(crate) fn flow(&self, lead: &Lead, lean: &str) -> Option<Flow> {
        let drawn = |key: &u64| self.drawn.get(key).cloned().flatten();
        let lead = match (*self.leads.get(lead)?)? {
            0 => None,
            key => Some(drawn(&key)?),
        };
        let pieces = self
            .terms
            .get(lean)?
            .as_ref()?
            .iter()
            .map(|(key, rank)| {
                Some(Drawn {
                    rank: *rank,
                    ..drawn(key)?
                })
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Flow { lead, pieces })
    }

    /// What was met since the last batch, to send to be drawn.
    fn batch(&mut self) -> Vec<(u64, String)> {
        std::mem::take(&mut self.queue)
            .into_iter()
            .filter_map(|key| Some((key, self.pending.get(&key)?.clone())))
            .collect()
    }

    /// A mark's piece ([`MARK_NEW`], [`MARK_CHANGED`]).
    pub(crate) fn mark(&self, mark: &str) -> Option<Drawn> {
        self.drawn.get(&key(mark)).cloned().flatten()
    }

    /// Take in what was drawn.
    fn take(&mut self, drawn: Vec<(u64, Option<MathPiece>)>) {
        for (key, piece) in drawn {
            self.pending.remove(&key);
            self.drawn.insert(
                key,
                piece.map(|piece| Drawn {
                    handle: svg::Handle::from_memory(piece.svg.into_bytes()),
                    width: piece.width,
                    height: piece.height,
                    depth: piece.depth,
                    rank: 0,
                }),
            );
        }
    }
}

/// The rows of `goals`, each as Lean's `plainGoal` gives it.
pub(crate) fn goal_rows(goals: &[String]) -> Vec<MathRow> {
    let mut rows = Vec::new();
    for text in goals {
        let goal = leanproof::parse_goal(text);
        for (names, ty) in goal.hyps {
            rows.push((Lead::Names(names), ty));
        }
        rows.push((Lead::Target, goal.target));
    }
    rows
}

/// The rows of an answer of the Lean server's for the cursor.
fn answer_rows(answer: &LeanGoal) -> Vec<MathRow> {
    match answer {
        LeanGoal::Tactic(goals, term) => {
            let mut rows = goal_rows(goals);
            rows.extend(term.iter().map(|ty| (Lead::None, ty.clone())));
            rows
        }
        LeanGoal::Term(ty) => vec![(Lead::None, ty.clone())],
    }
}

/// The rows of a statement: what it assumes, then what it claims — or,
/// of a definition, what it defines and the value given it.
pub(crate) fn statement_rows(statement: &Statement) -> Vec<MathRow> {
    let mut rows: Vec<MathRow> = statement
        .hyps
        .iter()
        .map(|(names, ty)| (Lead::Names(names.clone()), ty.clone()))
        .collect();
    let defined = || Lead::Defined(statement.defined());
    match (&statement.target, statement.is_claim()) {
        (Some(target), true) => rows.push((Lead::Target, target.clone())),
        (Some(target), false) if !statement.name.is_empty() => {
            rows.push((defined(), target.clone()))
        }
        (Some(target), false) => rows.push((Lead::None, target.clone())),
        (None, _) => {}
    }
    // A value that is one term; a longer body is the code's to show.
    if let Some(value) = statement.value.as_ref().filter(|v| shown_value(v)) {
        rows.push((Lead::Value, value.clone()));
    }
    rows
}

/// Whether a definition's value is shown: one term, of a line's length.
fn shown_value(value: &str) -> bool {
    value.len() <= 400 && leanmath::term(value).is_some()
}

/// The statement read at the cursor, and what it was read from.
#[derive(Debug, Clone)]
pub(crate) struct ShownStatement {
    pub(crate) abs: PathBuf,
    /// The source it was read from: read again when the file's is another.
    source: Arc<String>,
    /// The line last looked at.
    line: usize,
    /// What is stated there; `None` where nothing is.
    pub(crate) statement: Option<Statement>,
}

impl ShownStatement {
    /// Whether this is what `line` of `source` states: the same file as
    /// read, and the line looked at or inside the statement found.
    fn covers(&self, abs: &std::path::Path, source: &Arc<String>, line: usize) -> bool {
        self.abs == abs
            && Arc::ptr_eq(&self.source, source)
            && (self.line == line
                || self
                    .statement
                    .as_ref()
                    .is_some_and(|s| (s.lines.0..=s.lines.1).contains(&line)))
    }
}

impl App {
    /// Meet `rows` and send what is new in them to be drawn. `None` when
    /// nothing was.
    fn math_want(&mut self, rows: &[MathRow]) -> Option<Task<Message>> {
        self.lean_math.want(rows);
        let batch = self.lean_math.batch();
        if batch.is_empty() {
            return None;
        }
        // Should the thread drawing them die, none is drawn — said, so
        // that what waits on them is shown as Lean wrote it and not held
        // for pictures that will not come.
        let keys: Vec<u64> = batch.iter().map(|(key, _)| *key).collect();
        Some(Task::perform(
            async move {
                tokio::task::spawn_blocking(move || render::math_pieces_guarded(batch))
                    .await
                    .unwrap_or_else(|_| keys.into_iter().map(|key| (key, None)).collect())
            },
            |drawn| Message::Proof(ProofMsg::MathDrawn { drawn }),
        ))
    }

    /// The goals at the cursor answered: shown at once, or — their
    /// formulas not all drawn — held until they are.
    pub(crate) fn on_goals(
        &mut self,
        token: u64,
        result: Result<Option<LeanGoal>, String>,
    ) -> Task<Message> {
        if self
            .proj
            .lean_goals
            .as_ref()
            .is_none_or(|g| g.token != token)
        {
            return Task::none();
        }
        let rows = match (&result, self.show_lean_math) {
            (Ok(Some(answer)), true) => answer_rows(answer),
            _ => Vec::new(),
        };
        let task = self.math_want(&rows);
        let ready = self.lean_math.ready(&rows);
        let Some(goals) = self.proj.lean_goals.as_mut() else {
            return Task::none();
        };
        match ready {
            true => {
                goals.asking = false;
                goals.held = None;
                goals.answer = Some((goals.line, result));
            }
            false => goals.held = Some(result),
        }
        task.unwrap_or_else(Task::none)
    }

    /// A proof's goals answered: walked at once, or held until their
    /// formulas are drawn. `None` when they are held.
    pub(crate) fn math_hold_walk(
        &mut self,
        goals: &[Option<Vec<String>>],
    ) -> Option<Task<Message>> {
        if !self.show_lean_math {
            return None;
        }
        let rows = walk_rows(goals);
        let task = self.math_want(&rows);
        (!self.lean_math.ready(&rows)).then(|| task.unwrap_or_else(Task::none))
    }

    /// Pieces drawn: taken in, and what waited on them shown.
    pub(crate) fn on_math_drawn(&mut self, drawn: Vec<(u64, Option<MathPiece>)>) -> Task<Message> {
        self.lean_math.take(drawn);
        // The goals at the cursor.
        if let Some(goals) = self.proj.lean_goals.as_mut()
            && let Some(held) = goals.held.take()
        {
            let rows = match &held {
                Ok(Some(answer)) => answer_rows(answer),
                _ => Vec::new(),
            };
            match self.lean_math.ready(&rows) {
                true => {
                    goals.asking = false;
                    goals.answer = Some((goals.line, held));
                }
                false => goals.held = Some(held),
            }
        }
        // The statement at the cursor.
        if let Some(next) = self.proj.lean_statement_next.take() {
            let rows = next
                .statement
                .as_ref()
                .map(statement_rows)
                .unwrap_or_default();
            match self.lean_math.ready(&rows) {
                true => self.proj.lean_statement = Some(next),
                false => self.proj.lean_statement_next = Some(next),
            }
        }
        // The proof stepped through.
        let walk_ready = self
            .proj
            .proof
            .as_ref()
            .and_then(|walk| walk.held.as_ref())
            .is_some_and(|held| self.lean_math.ready(&walk_rows(held)));
        if walk_ready
            && let Some(walk) = self.proj.proof.as_mut()
            && let Some(held) = walk.held.take()
        {
            return self.proof_walk_ready(held);
        }
        Task::none()
    }

    /// Math Notation, on or off: every goal and statement shown follows.
    pub(crate) fn on_toggle_math(&mut self) -> Task<Message> {
        self.show_lean_math = !self.show_lean_math;
        self.keep_view_pref(crate::app::runtime::VIEW_LEAN_MATH, self.show_lean_math);
        if !self.show_lean_math {
            return Task::none();
        }
        // What is on screen now, met: drawn as text until its formulas
        // arrive.
        let mut rows = Vec::new();
        if let Some((_, Ok(Some(answer)))) = self
            .proj
            .lean_goals
            .as_ref()
            .and_then(|g| g.answer.as_ref())
        {
            rows.extend(answer_rows(answer));
        }
        if let Some(goals) = self.proj.proof.as_ref().and_then(|w| w.goals.as_ref()) {
            rows.extend(walk_rows(goals));
        }
        if let Some(statement) = self
            .proj
            .lean_statement
            .as_ref()
            .and_then(|s| s.statement.as_ref())
        {
            rows.extend(statement_rows(statement));
        }
        self.math_want(&rows).unwrap_or_else(Task::none)
    }

    /// The statement the cursor is in, read from the file's own text as
    /// the cursor moves: there with no Lean server.
    pub(crate) fn sync_lean_statement(&mut self) -> Option<Task<Message>> {
        if !self.reading_lean() {
            self.proj.lean_statement = None;
            self.proj.lean_statement_next = None;
            return None;
        }
        if self.margin_tab_shown() != crate::MarginTab::Goals || !crate::ui::right_panel_shown(self)
        {
            return None;
        }
        let v = self.active_viewer()?;
        let line = v.caret.map_or(0, |(l, _)| l);
        let latest = self
            .proj
            .lean_statement_next
            .as_ref()
            .or(self.proj.lean_statement.as_ref());
        if latest.is_some_and(|s| s.covers(&v.abs, &v.source, line)) {
            return None;
        }
        let next = ShownStatement {
            abs: v.abs.clone(),
            source: v.source.clone(),
            line,
            statement: leanmath::statement(&v.source, line),
        };
        let rows = match (&next.statement, self.show_lean_math) {
            (Some(statement), true) => statement_rows(statement),
            _ => Vec::new(),
        };
        let task = self.math_want(&rows);
        match self.lean_math.ready(&rows) {
            true => {
                self.proj.lean_statement = Some(next);
                self.proj.lean_statement_next = None;
            }
            false => self.proj.lean_statement_next = Some(next),
        }
        task
    }
}

#[cfg(test)]
impl App {
    /// Draw every formula on its way, here and now, and take it in: what
    /// the window's task does off its thread.
    pub(crate) fn math_settle(&mut self) -> Task<Message> {
        self.lean_math.queue.clear();
        let batch: Vec<(u64, String)> = self
            .lean_math
            .pending
            .iter()
            .map(|(key, tex)| (*key, tex.clone()))
            .collect();
        self.on_math_drawn(render::math_pieces_guarded(batch))
    }
}

/// The rows of every step of a proof, each once.
fn walk_rows(goals: &[Option<Vec<String>>]) -> Vec<MathRow> {
    let mut seen = HashSet::new();
    goals
        .iter()
        .flatten()
        .flat_map(|step| goal_rows(step))
        .filter(|row| seen.insert(row.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(lead: Lead, lean: &str) -> MathRow {
        (lead, lean.to_string())
    }

    /// Draw what is queued, as the window's task would.
    fn draw(math: &mut LeanMath) {
        let batch = math.batch();
        math.take(render::math_pieces_guarded(batch));
    }

    #[test]
    fn a_row_is_ready_once_its_pieces_are_drawn() {
        let mut math = LeanMath::default();
        let rows = [
            row(Lead::Names(vec!["h".into()]), "0 < x"),
            row(Lead::Target, "x ^ 2 + 1 > 0"),
        ];
        math.want(&rows);
        assert!(!math.ready(&rows), "its pieces are on their way");
        assert!(math.flow(&rows[0].0, &rows[0].1).is_none());
        draw(&mut math);
        assert!(math.ready(&rows));
        let flow = math.flow(&rows[1].0, &rows[1].1).expect("drawn");
        assert!(flow.lead.is_some(), "the turnstile");
        assert!(!flow.pieces.is_empty());
        assert!(flow.pieces.iter().all(|p| p.width > 0.0 && p.height > 0.0));
        assert!(math.mark(MARK_NEW).is_some());
        // Met again, nothing is queued.
        math.want(&rows);
        assert!(math.queue.is_empty());
    }

    #[test]
    fn what_is_not_read_is_ready_and_has_no_flow() {
        let mut math = LeanMath::default();
        let rows = [row(Lead::Target, "match n with | 0 => 1 | _ => 2")];
        math.want(&rows);
        draw(&mut math);
        assert!(math.ready(&rows), "nothing to wait for");
        assert!(math.flow(&rows[0].0, &rows[0].1).is_none(), "drawn as text");
    }

    #[test]
    fn a_hypothesis_with_a_value_has_both() {
        let mut math = LeanMath::default();
        let rows = [row(Lead::Names(vec!["n".into()]), "ℕ := 2 * k")];
        math.want(&rows);
        draw(&mut math);
        let flow = math.flow(&rows[0].0, &rows[0].1).expect("drawn");
        assert_eq!(flow.pieces.len(), 3, "its type, `:=`, its value");
        assert_eq!(assigned("Foo (x := 1) y"), None);
    }

    #[test]
    fn a_statement_has_a_row_for_each_part() {
        let src = "theorem t (a b : ℝ) (h : a ≤ b) : a / 2 ≤ b / 2 := by linarith\n";
        let statement = leanmath::statement(src, 0).expect("a statement");
        assert_eq!(
            statement_rows(&statement),
            vec![
                row(Lead::Names(vec!["a".into(), "b".into()]), "ℝ"),
                row(Lead::Names(vec!["h".into()]), "a ≤ b"),
                row(Lead::Target, "a / 2 ≤ b / 2"),
            ]
        );
        let src = "def double (n : ℕ) : ℕ := 2 * n\n";
        let statement = leanmath::statement(src, 0).expect("a statement");
        assert_eq!(
            statement_rows(&statement),
            vec![
                row(Lead::Names(vec!["n".into()]), "ℕ"),
                row(Lead::Defined("double n".into()), "ℕ"),
                row(Lead::Value, "2 * n"),
            ]
        );
        // A body that is not one term is the code's to show.
        let src = "def f (n : ℕ) : ℕ := by\n  exact n\n";
        let statement = leanmath::statement(src, 0).expect("a statement");
        assert_eq!(statement_rows(&statement).len(), 2);
    }

    #[test]
    fn a_proofs_rows_are_each_met_once() {
        let step = vec!["h : 0 < x\n⊢ x ≠ 0".to_string()];
        let rows = walk_rows(&[Some(step.clone()), None, Some(step)]);
        assert_eq!(rows.len(), 2);
    }
}
