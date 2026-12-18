//! The formulas of the markdown files being read (`editor::mddoc`),
//! typeset: each drawn once, off the window's thread and under the
//! renderer's guard, and kept by its TeX — the same formula in another
//! file, or in the file read again, is there already.

use std::collections::{HashMap, HashSet};

use iced::Task;
use iced::widget::svg;

use crate::ai::render::{self, MathPiece};
use crate::{App, ContentMsg, Message};

/// How many formulas are drawn in one go: a long paper's come in the
/// order they are read, the first page's first, not all at the end.
const BATCH: usize = 48;

/// A formula, typeset: its picture, and its box in ems — how wide, how
/// far above the baseline, how far below.
#[derive(Debug, Clone)]
pub(crate) struct Typeset {
    pub(crate) handle: svg::Handle,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) depth: f32,
}

/// Every formula asked for so far.
#[derive(Debug, Default)]
pub(crate) struct DocMath {
    /// Those answered, by key: typeset, or `None` for what is not TeX the
    /// renderer reads.
    drawn: HashMap<u64, Option<Typeset>>,
    /// Those on their way.
    asked: HashSet<u64>,
}

/// What is known of a formula.
pub(crate) enum Known<'a> {
    /// Asked for, not yet answered.
    Coming,
    Typeset(&'a Typeset),
    /// Not TeX the renderer reads: shown as it is written.
    Unread,
}

impl DocMath {
    pub(crate) fn known(&self, key: u64) -> Known<'_> {
        match self.drawn.get(&key) {
            None => Known::Coming,
            Some(Some(typeset)) => Known::Typeset(typeset),
            Some(None) => Known::Unread,
        }
    }

    /// Whether most of `doc`'s formulas are still on their way: a file
    /// just opened, not one read again with a formula more in it.
    pub(crate) fn mostly_coming(&self, doc: &crate::editor::mddoc::Doc) -> bool {
        if doc.math_done.get() {
            return false;
        }
        let coming = doc
            .math
            .iter()
            .filter(|formula| !self.drawn.contains_key(&formula.key))
            .count();
        2 * coming > doc.math.len()
    }

    fn take(&mut self, drawn: Vec<(u64, Option<MathPiece>)>) {
        for (key, piece) in drawn {
            self.asked.remove(&key);
            self.drawn.insert(
                key,
                piece.map(|piece| Typeset {
                    handle: svg::Handle::from_memory(piece.svg.into_bytes()),
                    width: piece.width,
                    height: piece.height,
                    depth: piece.depth,
                }),
            );
        }
    }
}

impl App {
    /// The formulas of the markdown files in the panes, asked for: a file
    /// is opened, and read again, from many places, none of which has a
    /// task to give back, so this runs after every update — and looks
    /// through a document once, till all of its formulas are answered.
    pub(crate) fn sync_markdown_math(&mut self) -> Option<Task<Message>> {
        let mut wanted: Vec<(u64, String, bool)> = Vec::new();
        for viewer in self.proj.panes.iter().flatten() {
            let Some(doc) = viewer.md.as_ref() else {
                continue;
            };
            if doc.math_done.get() {
                continue;
            }
            let mut done = true;
            for formula in &doc.math {
                if self.doc_math.drawn.contains_key(&formula.key) {
                    continue;
                }
                done = false;
                if self.doc_math.asked.insert(formula.key) {
                    wanted.push((formula.key, formula.tex.clone(), formula.inline));
                }
            }
            doc.math_done.set(done);
        }
        if wanted.is_empty() {
            return None;
        }
        let tasks = wanted.chunks(BATCH).map(|batch| {
            let batch = batch.to_vec();
            // Should the thread drawing them die, none is drawn — said, so
            // that each is shown as it is written and not waited for.
            let keys: Vec<u64> = batch.iter().map(|(key, ..)| *key).collect();
            Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || render::formula_pieces_guarded(batch))
                        .await
                        .unwrap_or_else(|_| keys.into_iter().map(|key| (key, None)).collect())
                },
                |drawn| Message::Content(ContentMsg::FormulasDrawn { drawn }),
            )
        });
        Some(Task::batch(tasks))
    }

    /// Formulas typeset: taken in, and drawn where they stand.
    pub(crate) fn on_formulas_drawn(&mut self, drawn: Vec<(u64, Option<MathPiece>)>) {
        self.doc_math.take(drawn);
    }
}

#[cfg(test)]
impl App {
    /// Typeset every formula on its way, here and now: what the window's
    /// task does off its thread.
    pub(crate) fn markdown_math_settle(&mut self) {
        let _ = self.sync_markdown_math();
        let batch: Vec<(u64, String, bool)> = self
            .proj
            .panes
            .iter()
            .flatten()
            .filter_map(|viewer| viewer.md.as_ref())
            .flat_map(|doc| doc.math.iter())
            .filter(|formula| self.doc_math.asked.contains(&formula.key))
            .map(|formula| (formula.key, formula.tex.clone(), formula.inline))
            .collect();
        self.on_formulas_drawn(render::formula_pieces_guarded(batch));
    }
}
