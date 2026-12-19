//! The formulas in what is read — a markdown file, an answer, an
//! explanation, a notebook, a doc comment — typeset: each once, under the
//! renderer's guard, and kept by its TeX. The same formula in another text,
//! or in a text read again, is there already.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use iced::Task;

use crate::formula::{Formula, Typeset};
use crate::render::{Pieces, Typesetting, formula_piece};
use crate::{App, ContentMsg, Message};

/// How many formulas are typeset in one go: a long paper's come in the
/// order they are read, the first page's first, not all at the end.
const BATCH: usize = 48;

/// How long the window waits for formulas it has asked for before it goes on
/// without them. A page of them takes a millisecond or two: waited for, the
/// page is drawn once, whole; not waited for, it was drawn with gaps where
/// they go, and again when they came. A test says itself when it waits
/// (`App::settle_formulas`).
const AT_ONCE: Duration = Duration::from_millis(if cfg!(test) { 0 } else { 40 });

/// Every formula asked for so far.
#[derive(Debug, Default)]
pub(crate) struct Formulas {
    /// Those answered, by key: typeset, or `None` for what is not TeX the
    /// renderer reads.
    answered: HashMap<u64, Option<Typeset>>,
    /// Those on their way.
    asked: HashMap<u64, Formula>,
}

/// What is known of a formula.
pub(crate) enum Known<'a> {
    /// Asked for, not yet answered.
    Coming,
    Typeset(&'a Typeset),
    /// Not TeX the renderer reads: shown as it is written.
    Unread,
}

impl Formulas {
    pub(crate) fn known(&self, formula: &Formula) -> Known<'_> {
        match self.answered.get(&formula.key) {
            None => Known::Coming,
            Some(Some(typeset)) => Known::Typeset(typeset),
            Some(None) => Known::Unread,
        }
    }

    fn coming(&self, formulas: &[Formula]) -> usize {
        let answered = |formula: &&Formula| self.answered.contains_key(&formula.key);
        formulas.len() - formulas.iter().filter(answered).count()
    }

    /// Whether most of `doc`'s formulas are still on their way: a file
    /// just opened, not one read again with a formula more in it.
    pub(crate) fn mostly_coming(&self, doc: &crate::editor::mddoc::Doc) -> bool {
        !doc.math_done.get() && 2 * self.coming(&doc.math) > doc.math.len()
    }

    fn take(&mut self, pieces: Pieces) {
        for (key, piece) in pieces {
            self.asked.remove(&key);
            self.answered.insert(key, piece.map(Typeset::from));
        }
    }
}

impl App {
    /// Have `formulas` typeset, those not asked for before: here and now
    /// where they are ready [`AT_ONCE`], else in the background, the task
    /// then bringing them. `None` when there is nothing to wait for.
    pub(crate) fn typeset(&mut self, formulas: &[Formula]) -> Option<Task<Message>> {
        self.typeset_within(formulas, AT_ONCE)
    }

    fn typeset_within(&mut self, formulas: &[Formula], wait: Duration) -> Option<Task<Message>> {
        let known = &mut self.formulas;
        let mut met = HashSet::new();
        let wanted: Vec<(u64, Formula)> = formulas
            .iter()
            .filter(|formula| {
                !known.answered.contains_key(&formula.key)
                    && !known.asked.contains_key(&formula.key)
                    && met.insert(formula.key)
            })
            .map(|formula| (formula.key, formula.clone()))
            .collect();
        let until = Instant::now() + wait;
        let mut tasks = Vec::new();
        for batch in wanted.chunks(BATCH) {
            known.asked.extend(batch.iter().cloned());
            let typesetting = Typesetting::start(batch.to_vec(), formula_piece);
            let left = until.saturating_duration_since(Instant::now());
            let typesetting = match left.is_zero() {
                true => typesetting,
                false => match typesetting.within(left) {
                    Ok(pieces) => {
                        known.take(pieces);
                        continue;
                    }
                    Err(typesetting) => typesetting,
                },
            };
            // Should the thread waiting for them die, none is typeset —
            // said, so that each is shown as it is written and not waited
            // for.
            let keys: Vec<u64> = batch.iter().map(|(key, _)| *key).collect();
            tasks.push(Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || typesetting.finish())
                        .await
                        .unwrap_or_else(|_| keys.into_iter().map(|key| (key, None)).collect())
                },
                |pieces| Message::Content(ContentMsg::FormulasDrawn { pieces }),
            ));
        }
        (!tasks.is_empty()).then(|| Task::batch(tasks))
    }

    /// The formulas of the markdown files in the panes, asked for: a file
    /// is opened, and read again, from many places, none of which has a
    /// task to give back, so this runs after every update — and looks
    /// through a document till all of its formulas are answered, no more.
    pub(crate) fn sync_markdown_math(&mut self) -> Option<Task<Message>> {
        let waiting: Vec<_> = self
            .proj
            .panes
            .iter()
            .flatten()
            .filter(|viewer| !viewer.show_source || viewer.page.wanted)
            .filter_map(|viewer| viewer.md.clone())
            .filter(|doc| !doc.math_done.get())
            .collect();
        let mut tasks = Vec::new();
        for doc in waiting {
            tasks.extend(self.typeset(&doc.math));
            doc.math_done.set(self.formulas.coming(&doc.math) == 0);
        }
        (!tasks.is_empty()).then(|| Task::batch(tasks))
    }

    /// Formulas typeset: taken in, and drawn where they stand.
    pub(crate) fn on_formulas_drawn(&mut self, pieces: Pieces) {
        self.formulas.take(pieces);
    }
}

#[cfg(test)]
impl App {
    /// Wait for every formula on its way: what the window's task does in the
    /// background.
    pub(crate) fn settle_formulas(&mut self) {
        let _ = self.sync_markdown_math();
        let batch: Vec<(u64, Formula)> = self.formulas.asked.clone().into_iter().collect();
        self.on_formulas_drawn(Typesetting::start(batch, formula_piece).finish());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::blank_app;

    /// Formulas ready in time are there when they are asked for, with
    /// nothing left to wait for; those that are not are brought by a task,
    /// and asked for once however often they are met.
    #[test]
    fn formulas_ready_in_time_are_there_at_once() {
        let mut app = blank_app();
        let formulas = [
            Formula::new("x^2", true),
            Formula::new("\\frac{", true),
            Formula::new("x^2", true),
        ];
        let patient = Duration::from_secs(120);
        assert!(app.typeset_within(&formulas, patient).is_none());
        assert!(matches!(
            app.formulas.known(&formulas[0]),
            Known::Typeset(_)
        ));
        assert!(matches!(app.formulas.known(&formulas[1]), Known::Unread));
        assert!(app.formulas.asked.is_empty());

        let late = [Formula::new("y", true)];
        let asked = app.typeset_within(&late, Duration::ZERO);
        assert!(asked.is_some(), "a task to bring it");
        assert!(matches!(app.formulas.known(&late[0]), Known::Coming));
        assert!(
            app.typeset_within(&late, patient).is_none(),
            "asked for twice"
        );
        app.settle_formulas();
        assert!(matches!(app.formulas.known(&late[0]), Known::Typeset(_)));
        // The same TeX on its own is another formula.
        let own = [Formula::new("y", false)];
        assert!(matches!(app.formulas.known(&own[0]), Known::Coming));
    }
}
