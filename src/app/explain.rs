//! Explanations: the bottom-up explain pass (start, progress, cancel, finish,
//! persist), per-function block walkthroughs, the explanation overlay, and the
//! auto-refresh cooldown that re-runs the pass as files change.
//!
//! Its messages, [`ExplainMsg`], arrive through `App::update_explain`.

use crate::app::prelude::*;
use crate::*;

/// Which pass to start (see `explain::Reuse`).
enum PassKind {
    /// Explain All / Refresh All: every node whose prompt changed.
    Explicit,
    /// The refresh a source change started: code that changed.
    Automatic,
    /// A re-explain: this node, and what quotes it.
    Node(explain::Node),
}

impl App {
    /// Explain the whole project (bottom-up LLM pass), abortable from the UI.
    /// `automatic`: the refresh a source change started, which pays for code
    /// that changed and what quotes it, never for a new prompt wording (see
    /// `explain::Reuse::ChangedSources`); an explicit pass pays for every
    /// node whose prompt changed.
    pub(crate) fn on_explain_project(&mut self, automatic: bool) -> Task<Message> {
        self.start_explain_pass(if automatic {
            PassKind::Automatic
        } else {
            PassKind::Explicit
        })
    }

    fn start_explain_pass(&mut self, kind: PassKind) -> Task<Message> {
        if self.proj.project.is_none() {
            return Task::none();
        }
        // One pass at a time. A second pass would bill every changed node
        // again beside the first, from a baseline that lacks what the first is
        // paying for — and overwriting `explain.abort` below would orphan the
        // first (an iced abort handle does not abort on drop), leaving it
        // running with nothing able to stop it. Every user path that can meet
        // a running pass — the chord, the menu item, the ⋯ row — does
        // nothing while it runs (`run_command_action`, `tools_row`); what
        // still gets here is a refresh or a re-explain racing it, which the
        // running pass covers.
        if self.proj.explain.running {
            self.status = tr!("Explain All is already running").into();
            return Task::none();
        }
        let cfg = match self.require_llm() {
            Ok(cfg) => cfg,
            Err(ask_for_key) => return ask_for_key,
        };
        let Some(project) = &self.proj.project else {
            return Task::none();
        };
        let root = project.root.clone();
        // The file list is shared, not walked here: listing its paths, and
        // picking out the files a pass explains, is work per file, done below
        // off the thread that serves every window.
        let files = project.files.clone();
        let remote = !self.local_project_state();
        // The pass's reuse baseline. Handed over as a shared pointer and
        // copied on the blocking pool below: a project's cache runs to
        // thousands of entries, and deep-copying it here stalled every window.
        let prev = self.proj.explain.cache.clone();
        // Which recorded summaries the pass may keep. The files the watcher
        // reported tell the automatic pass where code without a summary was
        // just written; an explicit pass explains all such code, so it takes
        // them too. Either keeps a copy, handed back if it does not complete.
        // A re-explain leaves them to the next refresh.
        let reported = match kind {
            PassKind::Node(_) => HashSet::new(),
            _ => std::mem::take(&mut self.proj.explain.changed_sources),
        };
        self.proj.explain.pass_sources = reported.clone();
        self.proj.explain.pass_automatic = matches!(kind, PassKind::Automatic);
        self.proj.explain.pass_target = None;
        // Asked for again: what the last attempt said is not the news — nor
        // its Try again, which beside the pass now running would start it
        // twice.
        if !matches!(kind, PassKind::Automatic) {
            self.proj.explain.node_failed = None;
            self.forget_failure_of(crate::app::state::FailureOf::Explain);
        }
        let one_node = matches!(kind, PassKind::Node(_));
        let reuse = match kind {
            PassKind::Explicit => explain::Reuse::SamePrompt,
            PassKind::Automatic => explain::Reuse::ChangedSources(reported),
            PassKind::Node(node) => {
                self.proj.explain.pass_target_new = !self.proj.explain.cache.contains_key(&node);
                self.proj.explain.pass_target = Some(node.clone());
                explain::Reuse::Node(node)
            }
        };
        // What waited in a pass this session waits no more (`explain::Pass`).
        let waited = self.proj.explain.waited.clone();
        let language = self.explain_language();
        let ai = self.ai_client();
        let stop = crate::app::tasks::StopPass::default();
        self.proj.explain.stop = Some(stop.clone());
        self.proj.explain.cancel_asked = false;
        self.proj.explain.generation += 1;
        let generation = self.proj.explain.generation;
        let stamp = self.stamp();
        self.proj.explain.running = true;
        self.proj.explain.progress = Some((0, 0));
        self.proj.explain.failed = 0;
        // What it does, said: a refresh of what changed is not the whole
        // project explained again ("Explaining project… 20/45"). One
        // function or file is said by the chip, by name: "Explaining
        // project…" beside "Explaining subtotal()…" read as a whole paid
        // pass begun. The whole project's pass is said by the chip too
        // ("Explaining 0/45"): "Explaining project…" beside it said it twice.
        self.status = if self.proj.explain.pass_automatic && !one_node {
            tr!("Updating explanations…").into()
        } else {
            String::new()
        };
        let resolving = self.resolver_inputs();
        let stream = iced::stream::channel(256, move |output| {
            let gather_root = root.clone();
            let fetch_ai = ai.clone();
            async move {
                let listed: Vec<PathBuf> = files.iter().map(|f| f.abs.clone()).collect();
                // For a remote project the sources come over the protocol —
                // the abs paths are identities only, never read from this
                // disk — and the same (pure) gather runs over them. Only the
                // files a pass explains are asked for: any other would come
                // back as one the host could not read.
                let fetched = if remote {
                    let rels: Vec<String> = files
                        .iter()
                        .filter(|f| highlight::detect(&f.abs).is_some())
                        .map(|f| f.rel.clone())
                        .collect();
                    Some(fetch_explain_sources(&fetch_ai, &gather_root, &rels).await)
                } else {
                    None
                };
                // The baseline is copied here, off the UI thread; the gather
                // reads it too, for what a file it could not read defines.
                let gathered = tokio::task::spawn_blocking(move || {
                    #[cfg(test)]
                    gather_faults::hit(&gather_root);
                    let prev: explain::Cache = (*prev).clone();
                    let inputs = match fetched {
                        Some(mut sources) => {
                            // A remote project's imports resolve by what
                            // its host sent, as its Import Graph's do.
                            let resolver = match &resolving {
                                Some(inputs) => inputs.build(),
                                None => {
                                    imports::Resolver::with_meta(&gather_root, &listed, None, None)
                                }
                            };
                            sources.listed = listed;
                            Ok(gather_explain_inputs_with(
                                sources,
                                gather_root,
                                &prev,
                                &resolver,
                            ))
                        }
                        None => gather_explain_inputs(listed, gather_root, &prev),
                    };
                    inputs.map(|inputs| (explain::Inputs { language, ..inputs }, prev))
                })
                .await
                .unwrap_or_else(|_| {
                    Err(ExplainFailure::Internal(
                        tr!("while reading the project").into(),
                    ))
                });
                explain_stream(
                    output, gathered, reuse, waited, cfg, ai, stamp, generation, stop,
                )
                .await;
            }
        });
        // Abortable so a long project pass (thousands of LLM calls on a big repo)
        // can be cancelled from the UI; the handle is dropped when the pass
        // finishes (ExplainMsg::Done) or is cancelled. A handle still held here
        // (none should be: no pass is running) is aborted, never just dropped.
        let (task, handle) = Task::run(stream, |m| m).abortable();
        if let Some(previous) = self.proj.explain.abort.replace(handle) {
            previous.abort();
        }
        task
    }

    /// The language this project's explanations are written in, by its
    /// English name: the one chosen for Explain All, else the one most of
    /// them are in, else the interface's. A code change, or Explain on one
    /// note, writes in it too: a project's notes are in one language.
    pub(crate) fn explain_language(&self) -> String {
        let explain = &self.proj.explain;
        explain
            .language
            .clone()
            .or_else(|| explain::languages_of(&explain.cache).into_iter().next())
            .unwrap_or_else(|| crate::i18n::current().english_name().to_string())
    }

    /// Cancel the running explain pass: it makes no more calls, and what it
    /// has paid for so far is kept and saved.
    pub(crate) fn on_cancel_explain(&mut self) -> Task<Message> {
        match self
            .proj
            .explain
            .stop
            .take()
            .filter(|_| self.proj.explain.running)
        {
            // The pass is told to stop (`StopPass`): it cancels its calls
            // in flight and ends as a pass that stopped short does, with
            // what it reached — adopted when its end lands
            // (`on_explain_done`, by this same generation). Aborted, the
            // summaries it had paid for went with it, under a × that says
            // they are kept.
            Some(stop) => {
                stop.stop();
                self.proj.explain.cancel_asked = true;
            }
            // No pass to tell: nothing running, or one begun before it
            // could be told. Abort what there is, and take nothing of it.
            None => {
                if let Some(handle) = self.proj.explain.abort.take() {
                    handle.abort();
                }
                self.proj.explain.generation += 1;
            }
        }
        self.proj.explain.running = false;
        self.proj.explain.progress = None;
        self.return_pass_sources();
        self.proj.explain.pass_automatic = false;
        self.proj.explain.pass_target = None;
        // Stopped, and nothing starts in its place: a refresh that waited
        // for the pass began a paid one of its own on the next tick.
        self.proj.refresh_pending = false;
        self.status = tr!("Explaining stopped").into();
        // What this window changed before the pass, saved now — merged into
        // what is on disk, never written over it: the derived store is
        // shared by every window and every clew process on the project, and
        // cancelling here used to replace fifty summaries another window
        // had just paid for with this window's copy. What the pass itself
        // paid for is saved when its end lands.
        self.persist_explain()
    }

    /// A pass that will not complete leaves the files it was started for to
    /// the next one: code written there may still have no summary, and the
    /// next automatic pass explains such code only where it is told to.
    fn return_pass_sources(&mut self) {
        let sources = std::mem::take(&mut self.proj.explain.pass_sources);
        self.proj.explain.changed_sources.extend(sources);
    }

    /// Note what a pass changed (`written`, each with what it replaced)
    /// among the changes waiting to be saved. One already waiting keeps its
    /// base: that names what the store holds, which the pass's base — taken
    /// from this window's copy since — need not. Folded in the smaller of the
    /// two maps: after an Explain All `written` is the whole project, and
    /// adding it entry by entry to an empty map was that much work on the
    /// thread that serves every window.
    fn note_written(&mut self, written: explain::Unsaved) {
        fold_changes(&mut self.proj.explain.unsaved, written);
    }

    /// Replace the in-memory explanation cache (a new identity for
    /// `ExplainMsg::Persisted`'s staleness check).
    pub(crate) fn set_explain_cache(&mut self, cache: explain::Cache) {
        self.proj.explain.cache = cache.into();
        self.proj.explain.cache_seq += 1;
    }

    /// Whether an Explain All is under way: what is written from all the
    /// explanations — a level's text, a route — waits for the last of them
    /// (`on_explain_done`). Written at the first, it was paid for knowing
    /// next to nothing of the project, and kept.
    pub(crate) fn explaining_all(&self) -> bool {
        let explain = &self.proj.explain;
        explain.running && !explain.pass_automatic && explain.pass_target.is_none()
    }

    /// The in-memory explanation cache, for a change (copy-on-write when a
    /// background merge still holds the previous version). A change made
    /// here is NOT saved: a save writes the entries in
    /// `ExplainState::unsaved`, and only those.
    pub(crate) fn explain_cache_mut(&mut self) -> &mut explain::Cache {
        self.proj.explain.cache_seq += 1;
        &mut self.proj.explain.cache
    }

    /// Save this window's changes — the entries in `ExplainState::unsaved`,
    /// and nothing else (`explain::merge_unsaved`) — into the project's
    /// shared derived store, on the blocking pool (the read-modify-write
    /// re-reads and re-serializes the whole store, which is megabytes on a
    /// big project). What is stored afterwards comes back as
    /// `ExplainMsg::Persisted`.
    ///
    /// One save at a time. Two out at once could each be adopted over the
    /// other's work, or hand back a base the other had just overtaken: memory
    /// went back to a stored summary the window had paid to replace, and
    /// later saves wrote the old one back. Asked for while one is out, a save
    /// joins it: the task running that one runs it next, with every change
    /// asked for since ([`run_saves`]). The queue is the task's, not the
    /// window's — a flag in the window was lost with it when the window
    /// closed, or its project or connection switched, while a save was out,
    /// and what it was to save with it.
    pub(crate) fn persist_explain(&mut self) -> Task<Message> {
        use crate::app::state::{QueuedSave, SaveChain};
        let (Some(store), Some(root)) = (
            self.proj.derived_dir.clone(),
            self.proj.project.as_ref().map(|p| p.root.clone()),
        ) else {
            // Nowhere to save them: they live as long as the session.
            self.proj.explain.unsaved.clear();
            return Task::none();
        };
        // Moved, never copied: the changes run to the whole project after an
        // Explain All, and a copy of them was made on the thread that serves
        // every window.
        let mut changes = std::mem::take(&mut self.proj.explain.unsaved);
        let mine = self.proj.explain.cache.clone();
        let seq = self.proj.explain.cache_seq;
        if let Some(chain) = &self.proj.explain.save {
            let mut queue = chain.lock();
            if queue.open {
                match &mut queue.next {
                    Some(next) => {
                        fold_changes(&mut next.changes, changes);
                        next.mine = mine;
                        next.seq = seq;
                    }
                    None => {
                        queue.next = Some(QueuedSave { changes, mine, seq });
                    }
                }
                return Task::none();
            }
            // Its task is done, and its end has not landed: what it could
            // not save goes with this one, each against what it replaced then.
            let mut left = std::mem::take(&mut queue.left);
            fold_changes(&mut left, changes);
            changes = left;
        }
        let chain = SaveChain::open();
        self.proj.explain.save = Some(chain.clone());
        let stamp = self.stamp();
        Task::perform(
            run_saves(
                store,
                root,
                QueuedSave { changes, mine, seq },
                chain.clone(),
            ),
            move |(seq, merged, saved)| {
                Message::Explain(ExplainMsg::Persisted {
                    stamp: stamp.clone(),
                    seq,
                    merged: Handoff::new(merged),
                    saved,
                    chain: chain.clone(),
                })
            },
        )
    }

    /// The saves of `chain` finished. The store as merged (this window's
    /// changes over every other window's summaries) is adopted only when the
    /// last of them saved, and only if the in-memory cache is still the one
    /// it was asked for from; a newer change stands, and is saved next. What
    /// the saves could not store is handed back to the next save — unless a
    /// save the window started since took it already.
    pub(crate) fn on_explain_persisted(
        &mut self,
        chain: crate::app::state::SaveChain,
        seq: u64,
        merged: Option<explain::Cache>,
        saved: Result<usize, String>,
    ) -> Task<Message> {
        if self
            .proj
            .explain
            .save
            .as_ref()
            .is_some_and(|current| current.is(&chain))
        {
            self.proj.explain.save = None;
            let left = std::mem::take(&mut chain.lock().left);
            // Each against what it replaced then — which the store still
            // holds, as nothing was written — over a later change's.
            let later = std::mem::take(&mut self.proj.explain.unsaved);
            let mut back = left;
            fold_changes(&mut back, later);
            self.proj.explain.unsaved = back;
        }
        self.adopt_save(seq, merged, saved);
        Task::none()
    }

    /// [`on_explain_persisted`](App::on_explain_persisted)'s outcome, once
    /// the window may save again.
    fn adopt_save(
        &mut self,
        seq: u64,
        merged: Option<explain::Cache>,
        saved: Result<usize, String>,
    ) {
        let left_out = match saved {
            Err(e) => {
                self.status = tr!(
                    "Could not save the explanations ({error}). They'll last only for this session.",
                    error = e
                );
                // Nor is what came back adopted: it is not what the store
                // holds (from a store this build cannot read, it is this
                // window's changes alone).
                return;
            }
            Ok(left_out) => left_out,
        };
        // Said where the user sees it — it used to go to stderr, which a GUI
        // app's user never reads, while the next session re-billed the
        // summaries left out — but once a session, and beside whatever the
        // status says (a rejected key, say), never over it.
        if left_out > 0 && !self.proj.explain.cap_reported {
            self.proj.explain.cap_reported = true;
            let note = trn!(
                "The explanation cache is over its size limit, so 1 summary wasn't saved and will last only for this session. You'll pay for it again in a later Explain All.",
                "The explanation cache is over its size limit, so {n} summaries weren't saved and will last only for this session. You'll pay for them again in a later Explain All.",
                left_out
            );
            self.status = if self.status.is_empty() {
                note
            } else {
                crate::i18n::sentences(&self.status, &note)
            };
        }
        // What the store lacks of the window's copy is in it already
        // (`explain::keep_unstored`, in the save).
        let Some(merged) = merged else {
            return;
        };
        if seq == self.proj.explain.cache_seq && !merged.is_empty() {
            self.set_explain_cache(merged);
        }
    }

    /// Fold a finished project explain pass into state and fan out the downstream
    /// refresh (index / overview / open panel), reporting the outcome honestly.
    pub(crate) fn on_explain_done(
        &mut self,
        generation: u64,
        cache: explain::Cache,
        failures: PassFailures,
        tally: explain::Tally,
        written: explain::Unsaved,
    ) -> Task<Message> {
        // Only the latest pass (the project was checked in `dispatch`).
        if generation != self.proj.explain.generation {
            return Task::none();
        }
        self.proj.explain.running = false;
        self.proj.explain.progress = None;
        self.proj.explain.abort = None;
        self.proj.explain.stop = None;
        // Stopped by the reader (`on_cancel_explain`): what it paid for is
        // taken as from any pass that stopped short; it is said as
        // cancelled, not as a failure to read and try again, and nothing
        // is built on it.
        let cancelled = std::mem::take(&mut self.proj.explain.cancel_asked);
        self.proj.explain.failed = failures.failed;
        let automatic = std::mem::take(&mut self.proj.explain.pass_automatic);
        // The pause between automatic passes runs from the end of one.
        // Counted from its start alone, a pass longer than the pause was
        // followed at once by the next, for as long as code was written.
        if automatic {
            self.proj.last_auto_refresh = Some(std::time::Instant::now());
        }
        let reexplained = self.proj.explain.pass_target.take();
        // Whether the node asked for was written: only what builds on it may
        // have failed — said of the pass then, not of the node, which "Couldn't
        // explain helper()" said in red beside helper's new note.
        let target_written = reexplained
            .as_ref()
            .is_some_and(|t| written.contains_key(t));
        // What the pass changed is this window's to save, and nothing else
        // (`explain::merge_unsaved`): every other stored entry is at least as
        // fresh as this window's copy — another window's Refresh All
        // included, which a save of the whole copy used to undo.
        //
        // A pass that RAN TO COMPLETION changed exactly `written`: summaries
        // it paid for, bases it stamped, and entries gone from the project.
        // What it could not explain keeps its entry (`explain::Pass`). Its
        // cache is the new truth, in memory at once and in the store once the
        // merge lands.
        //
        // A pass that STOPPED short — the provider rejected the key, its
        // calls were cancelled, it failed itself — holds only what it
        // reached. Only its new and re-stamped entries are taken, added to
        // this window's cache: replacing the cache with it would delete the
        // stored explanations of everything it never reached because a key
        // expired, thousands of billed calls lost to a recoverable error.
        let completed = failures.stopped.is_none();
        if completed {
            note_waited(
                &mut self.proj.explain.waited,
                written.keys(),
                &tally.waiting,
            );
            // A file the pass could not read was not explained, whatever it
            // holds now: what was recorded under it is kept, and the next
            // pass reads it again. Code there that has no summary is explained
            // by the next automatic pass wherever this one would have: in any
            // such file after Explain All, in one the watcher reported after a
            // refresh, in none after a re-explain. A file that cannot be
            // explained is not read again until it changes, which the watcher
            // reports.
            let explicit = !automatic && reexplained.is_none();
            for path in &tally.unread {
                if explicit || self.proj.explain.pass_sources.contains(path) {
                    self.proj.explain.changed_sources.insert(path.clone());
                }
            }
            self.proj.explain.pass_sources.clear();
            // What it could not explain is retried by the next automatic
            // pass, which explains code without a summary where it is told
            // to — whatever that code had recorded.
            self.proj
                .explain
                .changed_sources
                .extend(tally.retry.iter().cloned());
            self.set_explain_cache(cache);
            self.note_written(written);
        } else {
            self.return_pass_sources();
            let mut cache = cache;
            let mut taken = Vec::new();
            let memory = self.explain_cache_mut();
            for (node, base) in written {
                if let Some(entry) = cache.remove(&node) {
                    memory.insert(node.clone(), entry);
                    taken.push((node, base));
                }
            }
            let adopted = taken.iter().map(|(node, _)| node);
            note_waited(&mut self.proj.explain.waited, adopted, &tally.waiting);
            for (node, base) in taken {
                self.proj.explain.unsaved.entry(node).or_insert(base);
            }
        }
        let persist = self.persist_explain();
        // Report honestly: a pass that stopped short says why, in words that
        // tell the provider's refusal from its outage, the network, a
        // cancellation and clew's own failure; a partial run names how many
        // calls failed and why, and what it explained without them or left
        // waiting; only a clean pass claims unqualified success — and one
        // that kept or left summaries says which, and names the files it
        // could not read or can no longer explain.
        let n = self.proj.explain.cache.len();
        // A node asked for on its own and still without a note: why, on
        // its card, until it is asked for again.
        if let Some(target) = reexplained
            .as_ref()
            .filter(|t| !self.proj.explain.cache.contains_key(*t))
        {
            // Kept as what failed, not as its words: said in the language
            // spoken when the card is drawn — switched to French, the card
            // kept the English reason beside "Réessayer".
            let why: Option<crate::app::state::SayAgain> = match &failures.stopped {
                Some(stopped) => {
                    let stopped = stopped.clone();
                    Some(crate::app::state::SayAgain(std::sync::Arc::new(
                        move || stopped.describe(),
                    )))
                }
                None if failures.failed > 0 => {
                    let calls = failures.calls.clone();
                    Some(crate::app::state::SayAgain(std::sync::Arc::new(
                        move || {
                            calls
                                .iter()
                                .map(|f| f.describe())
                                .collect::<Vec<_>>()
                                .join("; ")
                        },
                    )))
                }
                None => None,
            };
            // The setting to look at, where the failure names one: an
            // address nothing answered at, a key or model refused.
            let fix = failures
                .stopped
                .iter()
                .chain(&failures.calls)
                .find_map(|f| f.field());
            self.proj.explain.node_failed = why.map(|why| (target.clone(), why, fix));
        }
        let said = PassSaid {
            failures: failures.clone(),
            target: reexplained.clone(),
            target_written,
            not_read: reexplained.as_ref().is_some_and(|target| {
                let file = target.path();
                tally.unread.iter().any(|p| p == file)
                    || tally.dropped.iter().any(|(p, _)| p == file)
            }),
            regenerated: tally.regenerated,
            n,
            unquoted: tally.unquoted,
            waiting: tally.waiting.len(),
            outdated: tally.outdated,
            unverified: tally.unverified,
            unexplained: tally.unexplained,
            held: tally.held.iter().map(|p| self.shown_path(p)).collect(),
            dropped: if completed {
                tally
                    .dropped
                    .iter()
                    .map(|(p, why)| (self.shown_path(p), *why))
                    .collect()
            } else {
                Vec::new()
            },
        };
        let status = pass_said(&said);
        // A pass that fell short stands on the status line until it is
        // read, with a way to try it again: the same pass, asked for again.
        if cancelled && failures.stopped == Some(ExplainFailure::Cancelled) {
            self.status = tr!("Explaining stopped").into();
        } else if failures.stopped.is_some() || failures.failed > 0 {
            // A re-explain is asked for again from its note, which may no
            // longer be the one shown: no way back to it from here.
            //
            // A node explained, only what builds on it failed: nothing of it
            // to ask for again (Explain would only show its note). Explain
            // All goes by its cost sheet, as every way to it does: stopped
            // after three calls, a retry pays for the whole project.
            let retry = match &reexplained {
                Some(node)
                    if self.proj.explain.pass_target_new
                        && !self.proj.explain.cache.contains_key(node) =>
                {
                    Some(Message::Explain(ExplainMsg::Explain(node.clone())))
                }
                Some(_) => None,
                None if automatic => Some(Message::Explain(ExplainMsg::Refresh)),
                None => Some(crate::ui::explain_all_message(self)),
            };
            let about = failures
                .stopped
                .iter()
                .chain(&failures.calls)
                .find_map(ExplainFailure::field);
            // A node asked for on its own says why on its card, with Try
            // again and Settings: on the status bar too only where that card
            // is not to be seen — both at once said the one failure twice.
            let on_card = reexplained.as_ref().is_some_and(|node| {
                self.proj
                    .explain
                    .node_failed
                    .as_ref()
                    .is_some_and(|(of, ..)| of == node)
                    && self.proj.explain.view.as_ref() == Some(node)
                    && self.margin_tab_shown() == crate::MarginTab::Notes
                    && crate::ui::right_panel_shown(self)
            });
            if on_card {
                self.forget_failure_of(crate::app::state::FailureOf::Explain);
            } else {
                self.say_failure_again(
                    move || pass_said(&said),
                    retry,
                    crate::app::state::FailureOf::Explain,
                );
                self.failure_about(about);
            }
        } else {
            // Done again, and done: the failure it stood for is past — once
            // the model answered. A pass that asked it nothing (every note
            // up to date) proves nothing of a key it rejected.
            if tally.regenerated > 0 {
                self.forget_failure_of(crate::app::state::FailureOf::Explain);
            }
            self.status = status;
        }

        // Propagate the refreshed summaries to the downstream artifacts already in
        // use, each guarded so an unchanged input stays cheap. These run in the
        // background — they never switch the user's view. After an automatic
        // pass that paid for nothing — every change was to how prompts are
        // rendered, not to what they describe — nothing downstream changed
        // either: the overview is not re-billed for a new prompt wording.
        let mut tasks = vec![persist];
        // Not after a pass that fell short: built on what it could not
        // explain, and paid for with the AI that just failed, the index and
        // the overview would say "Building semantic index…" over the failure
        // the reader is to see, and likely fail the same way. The next pass
        // that completes brings them up to date. Only a pass that stopped,
        // or whose calls failed for a while (the provider down, out of reach)
        // fell short so: one that will fail the same way every time — a
        // function too long for the model — held the index back for good.
        let fell_short = failures.stopped.is_some()
            || (failures.failed > 0 && failures.calls.iter().any(ExplainFailure::may_pass_later));
        let downstream = (!automatic || tally.regenerated > 0) && !fell_short && !cancelled;
        // The search index follows what was asked for: built after a pass
        // someone started (the cost they agreed to says so), kept fresh
        // after an automatic one — never built the first time by one, but
        // with its view on screen, which is waiting for it
        // (`keep_embed_index_in_use`).
        let index_wanted = !automatic
            || !self.proj.embed_index.entries.is_empty()
            || self.proj.building_embeddings
            || self.semantic_view_showing();
        if downstream && index_wanted && self.embed_available && !self.proj.explain.cache.is_empty()
        {
            tasks.push(Task::done(Message::Semantic(SemanticMsg::BuildIndex)));
        }
        let overview_due = if self.proj.overview.content.is_some() {
            self.overview_inputs_changed()
        } else {
            // None written yet: a pass someone started writes it — the
            // project explained is what it is written from, and the
            // Overview was left empty after Explain All. Not after an
            // automatic one, which writes nothing nobody asked for.
            !automatic && !self.proj.explain.cache.is_empty() && !self.proj.overview.generating
        };
        if downstream && overview_due {
            tasks.push(Task::done(Message::Overview(OverviewMsg::Generate)));
        }
        // The architecture page open on a level nothing is written of: it
        // has what it is written from now.
        if downstream {
            tasks.push(self.auto_write_arch_level());
            // The roadmap too: its route is planned from what the
            // explanations say its stops are for.
            tasks.push(self.auto_plan_road());
        }
        // A refresh waiting is not run over a failure either: what it would
        // explain waits in `changed_sources` for the next change or pass.
        if fell_short || cancelled {
            self.proj.refresh_pending = false;
        } else if self.proj.refresh_pending {
            tasks.push(self.request_auto_refresh());
        }
        if let Some(node) = self.proj.explain.view.clone() {
            let fresh_detail = self
                .proj
                .explain
                .showing_detail
                .then(|| {
                    self.proj
                        .explain
                        .cache
                        .get(&node)
                        .and_then(|c| c.detail.clone())
                })
                .flatten();
            tasks.push(match fresh_detail {
                Some(detail) => self.show_detail(node, detail),
                None => self.show_explanation(node),
            });
        }
        Task::batch(tasks)
    }

    /// `path` as the status line names a file: relative to the project.
    fn shown_path(&self, path: &Path) -> String {
        let root = self.proj.project.as_ref().map(|p| p.root.as_path());
        clew_core::rel_string(
            root.and_then(|root| path.strip_prefix(root).ok())
                .unwrap_or(path),
        )
    }

    pub(crate) fn request_auto_refresh(&mut self) -> Task<Message> {
        // Switched off, a change spends nothing by itself: the status bar
        // says the explanations are out of date, and the changed code
        // waits for a pass the reader asks for (and is told the cost of).
        if !self.llm_available
            || self.proj.explain.cache.is_empty()
            || !self.keep_explanations_fresh
        {
            // Nothing is left queued to fire on a later tick.
            self.proj.refresh_pending = false;
            return Task::none();
        }
        // Let any running pass finish, then re-check on completion / next tick.
        if self.proj.explain.running
            || self.proj.overview.generating
            || self.proj.building_embeddings
        {
            self.proj.refresh_pending = true;
            return Task::none();
        }
        // Nor over a change still landing: a batch is read a chunk at a
        // time, and a file just made is the project's once the tree has
        // been walked again. Begun at the first chunk, the pass paid for
        // what that chunk held and a second pass for the rest; begun before
        // the walk was back, it left a new file's code to whatever changed
        // next.
        if self.changes_landing() {
            self.proj.refresh_pending = true;
            return Task::none();
        }
        let cooled = self
            .proj
            .last_auto_refresh
            .map(|t| t.elapsed() >= AUTO_REFRESH_MIN_INTERVAL)
            .unwrap_or(true);
        if cooled {
            self.begin_refresh(true)
        } else {
            self.proj.refresh_pending = true;
            Task::none()
        }
    }

    /// Whether a change the watcher reported is still being applied: files
    /// of a batch not read yet, or the tree walked again and not back.
    pub(crate) fn changes_landing(&self) -> bool {
        self.proj.registry.reading_any() || self.proj.tree_rescans.0 > self.proj.tree_rescans.1
    }

    /// Begin a refresh pass now, resetting the cooldown. Shared by the auto path
    /// (`automatic`: a source change started it) and the manual force-refresh.
    /// The explain pass is cache-aware (only changed nodes hit the LLM — for
    /// an automatic one, only nodes whose code changed, and what quotes
    /// them); on completion it chains the semantic index and overview when
    /// those already exist (see `ExplainMsg::Done`).
    pub(crate) fn begin_refresh(&mut self, automatic: bool) -> Task<Message> {
        self.proj.last_auto_refresh = Some(std::time::Instant::now());
        self.proj.refresh_pending = false;
        Task::done(Message::Explain(if automatic {
            ExplainMsg::Refresh
        } else {
            ExplainMsg::Project
        }))
    }

    pub(crate) fn on_refresh_all(&mut self) -> Task<Message> {
        if let Err(ask_for_key) = self.require_llm() {
            return ask_for_key;
        }
        // Already refreshing — let it finish (the chip is disabled too).
        if self.proj.explain.running
            || self.proj.overview.generating
            || self.proj.building_embeddings
        {
            return Task::none();
        }
        // Manual: bypass the 30s cooldown entirely.
        self.status = tr!("Refreshing…").into();
        self.begin_refresh(false)
    }

    /// The name of the function the caret is in when no commit has it yet:
    /// every line of it added since HEAD. Its History has nothing of its own
    /// — the file's commits are not its — and "Travel Function"
    /// only answered that git had no history for it.
    pub(crate) fn caret_function_uncommitted(&self) -> Option<String> {
        let v = self.active_viewer()?;
        let git = v.git.as_ref()?;
        let line1 = v.caret.map(|(l, _)| l + 1)?;
        let sym = v
            .symbols
            .iter()
            .filter(|s| outline::is_callable(&s.kind))
            .filter(|s| s.line <= line1 && line1 <= s.end_line)
            .min_by_key(|s| s.end_line.saturating_sub(s.line))?;
        let added = (sym.line.saturating_sub(1)..sym.end_line)
            .all(|l| git.status_for(l) == Some(crate::git::ChangeKind::Added));
        added.then(|| sym.name.clone())
    }

    /// The explanation target for the active pane's caret: what it sits in
    /// that has an explanation of its own ([`explain::explained_as`]) — a
    /// function, a theorem, a type — or the file itself when it's between
    /// them. Drives the always-on explanation panel.
    pub(crate) fn cursor_target(&self) -> Option<explain::Node> {
        let v = self.active_viewer()?;
        let line1 = v.caret.map(|(l, _)| l + 1)?;
        Some(self.node_at(v, line1))
    }

    /// What line `line1` (1-based) of `v` is in that has an explanation of
    /// its own, or the file. In a Rust `impl` or a Haskell `instance`,
    /// between its methods, the type it is of, where the file declares it:
    /// the block has no explanation but its methods' and that.
    fn node_at(&self, v: &Viewer, line1: usize) -> explain::Node {
        if let Some((index, explained)) = explain::explained_at(&v.abs, &v.symbols, line1) {
            return explained.node(&v.abs, &v.symbols[index].name);
        }
        let groups = self.outline_groups(v);
        let of = groups
            .iter()
            .filter(|block| (block.line..=block.end_line).contains(&line1))
            .min_by_key(|block| block.end_line - block.line)
            .map(|block| type_of_block(&block.label));
        of.and_then(|name| {
            let index = v
                .symbols
                .iter()
                .position(|s| s.name == name && outline::TYPE_KINDS.contains(&s.kind.as_str()))?;
            explain::explained_as(&v.abs, &v.symbols)[index]
                .map(|explained| explained.node(&v.abs, name))
        })
        .unwrap_or_else(|| explain::Node::File(v.abs.clone()))
    }

    /// Explain what line `line1` (1-based) of `file` is in, as the margin
    /// follows the caret ([`cursor_target`](Self::cursor_target)): the
    /// function, the theorem or the type, or the file where it is in none.
    /// Used by the Outline Cmd+click and the code context menu. (Only a
    /// function was looked for: of a Lean theorem, an inductive type or a
    /// class, the menu said there was no function here to explain.)
    pub(crate) fn explain_symbol_at(&mut self, file: PathBuf, line1: usize) -> Task<Message> {
        self.show_right_panel = true; // explicit action → reveal the panel
        let found = self
            .proj
            .panes
            .iter()
            .flatten()
            .find(|v| v.abs == file)
            .map(|v| self.node_at(v, line1));
        // Its explanation, as the file's Explain gives the file's: shown,
        // and written — this function alone, one call — when it has none.
        // It used to write the block walkthrough, which the card showed
        // under the function's name as if it were the function's
        // explanation, a few lines of it, cut off; the walkthrough is
        // View → Explanation in blocks.
        self.on_explain_node(found.unwrap_or(explain::Node::File(file)))
    }

    /// The explanation on screen once more, when Clew wrote some of it — the
    /// "Not explained" placeholder, the note before an unchecked summary
    /// — so it speaks the language just chosen: it was laid out once, in the
    /// one spoken then. A summary or walkthrough the model wrote stays.
    pub(crate) fn respeak_explanation(&mut self) -> Task<Message> {
        let Some(node) = self.proj.explain.view.clone() else {
            return Task::none();
        };
        if self.proj.explain.showing_detail
            || self
                .proj
                .explain
                .cache
                .get(&node)
                .is_some_and(|c| !is_unchecked(c))
        {
            return Task::none();
        }
        self.show_explanation(node)
    }

    /// Open the explanation overlay for `node`, showing its summary.
    pub(crate) fn show_explanation(&mut self, node: explain::Node) -> Task<Message> {
        let text = explanation_text(self.proj.explain.cache.get(&node));
        self.present(node, &text, false)
    }

    /// Show a function's block-by-block walkthrough (`detail`) in the overlay.
    pub(crate) fn show_detail(&mut self, node: explain::Node, detail: String) -> Task<Message> {
        self.present(node, &detail, true)
    }

    /// Prepare `content` (an LLM markdown string) into ordered segments — markdown
    /// pre-parsed, math/mermaid keyed — load any already-rendered SVGs from the
    /// session/disk cache, and kick off a background pass to render the rest.
    pub(crate) fn present(
        &mut self,
        node: explain::Node,
        content: &str,
        detail: bool,
    ) -> Task<Message> {
        let (prepared, task) = self.prepare_segments(content);
        self.proj.explain.prepared = prepared;
        self.proj.explain.view = Some(node);
        self.proj.explain.showing_detail = detail;
        self.proj.explain.shown_seq = self.proj.explain.cache_seq;
        self.proj.explain.shown_said = crate::incremental::content_hash(content.as_bytes());
        let build = self.margin_calls_wanted();
        Task::batch([task, build])
    }

    /// The project's call graph, built once the margin shows a function:
    /// its note counts who calls it, and its Calls lists them. Built only
    /// as a note was laid out with the margin showing, a margin opened
    /// afterwards said "Calls" with no count, and its Calls tab stood
    /// blank until the caret moved.
    pub(crate) fn margin_calls_wanted(&mut self) -> Task<Message> {
        if self.show_right_panel
            && matches!(self.proj.explain.view, Some(explain::Node::Function { .. }))
        {
            self.ensure_call_graph()
        } else {
            Task::none()
        }
    }

    /// The note on screen, laid out again when the explanations changed
    /// under it and it would say something else. Read from the store after
    /// the file was opened, or written by another window, a note stood as
    /// "Not explained." — set as an explanation, with no Explain under it —
    /// until the caret left its function. `None` when it says the same: an
    /// update that asks for nothing returns no task.
    pub(crate) fn sync_shown_note(&mut self) -> Option<Task<Message>> {
        let explain = &mut self.proj.explain;
        if explain.shown_seq == explain.cache_seq {
            return None;
        }
        explain.shown_seq = explain.cache_seq;
        // The blocks are shown as they were written; the pass that writes
        // them again shows them itself.
        if explain.showing_detail {
            return None;
        }
        let node = explain.view.clone()?;
        let said = explanation_text(explain.cache.get(&node));
        let changed = crate::incremental::content_hash(said.as_bytes()) != explain.shown_said;
        changed.then(|| self.show_explanation(node))
    }

    pub(crate) fn on_explain_from_menu(&mut self) -> Task<Message> {
        let Some(menu) = self.proj.context_menu.take() else {
            return Task::none();
        };
        let file = self
            .proj
            .panes
            .get(menu.pane)
            .and_then(Option::as_ref)
            .map(|v| v.abs.clone());
        match file {
            // menu.line is 0-based; explain_symbol_at wants 1-based.
            Some(file) => self.explain_symbol_at(file, menu.line + 1),
            None => Task::none(),
        }
    }

    /// The file's Explain, and a function's (its context menu, ⌘-click):
    /// show the node's explanation, and when it has none, write it — this
    /// node alone, one call: what it quotes keeps what it has
    /// (`explain::Reuse::Node`). Explain All is the way to explain all of
    /// it, bottom up.
    pub(crate) fn on_explain_node(&mut self, node: explain::Node) -> Task<Message> {
        // An empty file has nothing to explain: said so — the pass found
        // nothing in it to write about, and said it was no longer part of
        // the project.
        if let explain::Node::File(abs) = &node
            && self
                .proj
                .panes
                .iter()
                .flatten()
                .any(|v| &v.abs == abs && v.source.is_empty())
        {
            self.status = tr!("This file is empty, so there's nothing to explain.").into();
            return Task::none();
        }
        // Nor one in no language Clew reads (notes, a licence): the pass
        // found nothing in it, and said it was no longer part of the
        // project.
        if let explain::Node::File(abs) = &node
            && highlight::detect(abs).is_none()
        {
            self.status = tr!(
                "{file} has no code in it to explain.",
                file = self.rel_of(abs)
            );
            return Task::none();
        }
        let shown = self.update_explain(ExplainMsg::Show(node.clone()));
        if self.proj.explain.cache.contains_key(&node) {
            return shown;
        }
        // Asked for, with no model to write it: Settings, where one is
        // added, as every other AI action opens it.
        if let Err(ask_for_key) = self.require_llm() {
            return Task::batch([shown, ask_for_key]);
        }
        // One pass at a time: Explain All writes it along its way. A pass
        // on one note, or the refresh after a change, does not: "Explain
        // All is running" was said over a single function being explained.
        if self.proj.explain.running {
            let explain = &self.proj.explain;
            self.status = if explain.pass_target.is_none() && !explain.pass_automatic {
                tr!("Explain All is running and will explain this along the way")
            } else {
                tr!("Another explanation is being written")
            }
            .into();
            return shown;
        }
        // Its chip says "Explaining pricing.py…" while it runs: the status
        // line said "Explaining…" beside it, the same thing twice.
        let pass = self.start_explain_pass(PassKind::Node(node));
        Task::batch([shown, pass])
    }

    /// The note in the open panel, written again: a pass that pays for this
    /// node and for what quotes its summary, and keeps every other entry as
    /// it is (`explain::Reuse::Node`) — it used to run Explain All, which
    /// re-billed every summary an older prompt wrote. One name with the
    /// first writing, "Explain": said as "Re-explain", "Re-explaining…" and
    /// "Re-explained", it was a second tool to learn.
    pub(crate) fn on_reexplain_node(&mut self) -> Task<Message> {
        let Some(node) = self.proj.explain.view.clone() else {
            return Task::none();
        };
        // Its note gone since the control was drawn: explained as its first
        // Explain would — this node alone, never the project. (It said
        // "Nothing to re-explain. Run Explain All…" and did nothing.)
        if !self.proj.explain.cache.contains_key(&node) {
            return self.on_explain_node(node);
        }
        if let Err(ask_for_key) = self.require_llm() {
            return ask_for_key;
        }
        // A second pass is refused while one runs (`start_explain_pass`).
        if self.proj.explain.running {
            self.status = tr!("Another explanation is being written").into();
            return Task::none();
        }
        // Its chip names it while it runs, as a first Explain's does.
        self.start_explain_pass(PassKind::Node(node))
    }

    /// Generate (or show the cached) block-by-block walkthrough for a function.
    pub(crate) fn on_explain_blocks(&mut self, node: explain::Node) -> Task<Message> {
        let stamp = self.stamp();
        let explain::Node::Function {
            file,
            name,
            ordinal,
        } = node.clone()
        else {
            return Task::none(); // block detail only applies to functions
        };
        // Already generated? Show the cached walkthrough immediately.
        if let Some(detail) = self.blocks_written(&node) {
            return self.show_detail(node, detail);
        }
        let cfg = match self.require_llm() {
            Ok(cfg) => cfg,
            Err(ask_for_key) => return ask_for_key,
        };
        if !self.proj.explain.blocks_in_flight.insert(node.clone()) {
            self.status = tr!("Already explaining blocks…").into();
            return Task::none();
        }
        // Unique-name → summary map so the off-thread gather can attach callee
        // context (ambiguous names resolve to None and are skipped).
        let mut summaries: HashMap<String, Option<String>> = HashMap::new();
        for (n, c) in self.proj.explain.cache.iter() {
            if let explain::Node::Function { name: fname, .. } = n {
                summaries
                    .entry(fname.clone())
                    .and_modify(|e| *e = None)
                    .or_insert_with(|| Some(c.summary.clone()));
            }
        }
        self.status = tr!("Explaining blocks…").into();
        let system = written_in(EXPLAIN_BLOCKS_SYSTEM, &self.explain_language());
        let ai = self.ai_client();
        // Remote: the function's source comes over the protocol, never from
        // a same-pathed local file.
        let remote_rel = (!self.local_project_state())
            .then(|| self.proj.project.as_ref().map(|p| p.root.clone()))
            .flatten()
            .and_then(|root| file.strip_prefix(&root).ok().map(clew_core::rel_string));
        // The local gather reads this disk, so it needs the project root to
        // confine that read to.
        let root = self.proj.project.as_ref().map(|p| p.root.clone());
        let model = cfg.model.clone();
        Task::perform(
            async move {
                let prompt = match remote_rel {
                    Some(rel) => match ai
                        .request(clew_protocol::Request::ReadSources { rels: vec![rel] })
                        .await
                    {
                        Ok(clew_protocol::Event::Sources { files, .. }) if !files.is_empty() => {
                            let (_, content) = &files[0];
                            match gather_fn_detail_from(&file, content, &name, ordinal, &summaries)
                            {
                                Some((asked, sig, body, callees)) => {
                                    Ok(explain::detail_prompt(&name, asked, &sig, &body, &callees))
                                }
                                None => Err(tr!("function body not found").to_string()),
                            }
                        }
                        _ => Err(tr!("could not read the remote source").to_string()),
                    },
                    None => tokio::task::spawn_blocking(move || {
                        let Some(root) = root else {
                            return Err::<String, String>(tr!("no project open").to_string());
                        };
                        let Some((asked, sig, body, callees)) =
                            gather_fn_detail_input(&root, file, &name, ordinal, &summaries)
                        else {
                            return Err::<String, String>(
                                tr!("function body not found").to_string(),
                            );
                        };
                        Ok(explain::detail_prompt(&name, asked, &sig, &body, &callees))
                    })
                    .await
                    .unwrap_or_else(|_| Err(tr!("an internal task failed").into())),
                };
                match prompt {
                    // A failed call says what failed and what to do, as a
                    // pass does (`ExplainFailure`).
                    Ok(p) => ai
                        .complete_typed(cfg, crate::app::usage::EXPLAIN, &system, p, 1024)
                        .await
                        .map_err(|e| ExplainFailure::of_call(&e, &model).describe()),
                    Err(e) => Err(e),
                }
            },
            move |detail| {
                Message::Explain(ExplainMsg::BlocksExplained {
                    stamp: stamp.clone(),
                    node: node.clone(),
                    detail,
                })
            },
        )
    }

    /// Persist a generated block walkthrough and show it if still on that node.
    pub(crate) fn on_blocks_explained(
        &mut self,
        node: explain::Node,
        detail: Result<String, String>,
    ) -> Task<Message> {
        self.proj.explain.blocks_in_flight.remove(&node);
        match detail {
            Ok(md) => {
                // Persist the walkthrough alongside the summary (dropped
                // automatically when the entry is regenerated).
                let persist = match self.proj.explain.cache.get(&node).map(|c| c.identity()) {
                    Some(identity) => {
                        if let Some(c) = self.explain_cache_mut().get_mut(&node) {
                            c.detail = Some(md.clone());
                        }
                        // Saved on its own, beside that same summary: writing
                        // this window's whole cache back to store ONE block
                        // walkthrough dropped every summary another window had
                        // added since this one loaded the file.
                        self.proj
                            .explain
                            .unsaved
                            .entry(node.clone())
                            .or_insert(Some(identity));
                        self.persist_explain()
                    }
                    // No summary to keep them with: kept for the session.
                    None => {
                        let kept = &mut self.proj.explain.loose_blocks;
                        if kept.len() >= MAX_LOOSE_BLOCKS {
                            kept.clear();
                        }
                        kept.insert(node.clone(), md.clone());
                        Task::none()
                    }
                };
                self.status = tr!("Explained blocks").into();
                // Only swap the view if the user is still on this node.
                if self.proj.explain.view.as_ref() == Some(&node) {
                    return Task::batch([persist, self.show_detail(node, md)]);
                }
                persist
            }
            Err(e) => {
                self.status = tr!("Could not explain the blocks: {error}", error = e);
                Task::none()
            }
        }
    }
}

/// Most functions whose blocks are kept without a summary
/// (`ExplainState::loose_blocks`).
const MAX_LOOSE_BLOCKS: usize = 256;

impl App {
    /// The function whose explanation the View menu's "Explanation in
    /// Blocks" is of: the one the margin's note is on and, with the margin
    /// away, the one the caret is in. (Read off the note alone, which
    /// follows the caret only while the margin shows, the row was faded
    /// with the caret in a function, or acted on the one read before.)
    pub(crate) fn blocks_node(&self) -> Option<explain::Node> {
        if ui::right_panel_shown(self) {
            return self
                .proj
                .explain
                .view
                .clone()
                .filter(|n| matches!(n, explain::Node::Function { .. }));
        }
        self.caret_fn_node()
    }

    /// Whether a function's explanation can be shown in blocks now: the
    /// margin it is read in has a place, and the caret is in a function.
    pub(crate) fn blocks_able(&self) -> bool {
        ui::right_panel_fits(self) && self.blocks_node().is_some()
    }

    /// Whether the margin's note is shown block by block.
    pub(crate) fn blocks_shown(&self) -> bool {
        ui::right_panel_shown(self)
            && self.proj.explain.showing_detail
            && matches!(self.proj.explain.view, Some(explain::Node::Function { .. }))
    }

    /// Whether asking for the blocks now spends an AI call: none are
    /// written of the function they would be of.
    pub(crate) fn blocks_cost(&self) -> bool {
        !self.blocks_shown()
            && self.blocks_able()
            && self
                .blocks_node()
                .is_some_and(|node| self.blocks_written(&node).is_none())
    }

    /// Whether the blocks asked for are being written.
    pub(crate) fn blocks_busy(&self) -> bool {
        self.blocks_node()
            .is_some_and(|node| self.proj.explain.blocks_in_flight.contains(&node))
    }

    /// The blocks written of `node`: kept with its summary, or — of a
    /// function not explained — for this session.
    pub(crate) fn blocks_written(&self, node: &explain::Node) -> Option<String> {
        let explain = &self.proj.explain;
        explain
            .cache
            .get(node)
            .and_then(|c| c.detail.clone())
            .or_else(|| explain.loose_blocks.get(node).cloned())
    }

    /// The blocks kept without a summary are of `file` as it was: changed,
    /// they go.
    pub(crate) fn forget_loose_blocks(&mut self, file: &Path) {
        self.proj.explain.loose_blocks.retain(
            |node, _| !matches!(node, explain::Node::Function { file: of, .. } if of == file),
        );
    }
}

/// Most nodes a window remembers as having waited ([`note_waited`]).
const MAX_WAITED: usize = 65_536;

/// Fold what a pass left waiting (`waiting`) into what has waited this
/// session (`ExplainState::waited`), which does not wait again: the next pass
/// pays for it without a summary that failed again (`explain::Pass`). What
/// the pass wrote (`written`) — paid for, stamped, or gone — is done
/// waiting, and may wait again for a failure to come. Kept across passes:
/// replaced by each
/// one that completed, it was emptied by a re-explain or an Explain All,
/// which leave nothing waiting, and what had waited for a call that kept
/// failing waited again. Bounded: past [`MAX_WAITED`] it starts over, and
/// what it forgot may wait once more.
fn note_waited<'a>(
    waited: &mut HashSet<explain::Node>,
    written: impl Iterator<Item = &'a explain::Node>,
    waiting: &[explain::Node],
) {
    for node in written {
        waited.remove(node);
    }
    if waited.len() + waiting.len() > MAX_WAITED {
        waited.clear();
    }
    waited.extend(waiting.iter().cloned());
}

/// Fold `newer` changes into `older` ones: a node in both keeps its base in
/// `older`, which names what the store held when it was first asked to be
/// saved. Folded in the smaller of the two maps: after an Explain All a
/// pass's changes are the whole project, and adding them entry by entry to
/// an empty map was that much work on the thread that serves every window.
fn fold_changes(older: &mut explain::Unsaved, mut newer: explain::Unsaved) {
    if older.len() >= newer.len() {
        for (node, base) in newer {
            older.entry(node).or_insert(base);
        }
    } else {
        newer.extend(std::mem::take(older));
        *older = newer;
    }
}

/// Run the saves of `chain` one at a time — `first`, then each asked for
/// while one ran — into the derived store at `store`, off the UI thread. A
/// save that failed goes on with the next one, each change against what it
/// replaced then; with none after it, it waits in `chain` for the window
/// (`SaveQueue::left`). The last save's sequence number, the store as it
/// merged, and whether it was saved: what `ExplainMsg::Persisted` reports.
///
/// Every save asked for runs, whatever becomes of the window that asked:
/// the queue is this task's, and a window gone — closed, its project or
/// connection switched — only no longer hears how it ended.
async fn run_saves(
    store: PathBuf,
    root: PathBuf,
    first: crate::app::state::QueuedSave,
    chain: crate::app::state::SaveChain,
) -> (u64, explain::Cache, Result<usize, String>) {
    let mut save = first;
    // The most any save of the chain left out to fit the cap: the note says
    // so, though a later save of the chain had nothing more to leave out.
    let mut most_left_out = 0;
    loop {
        let crate::app::state::QueuedSave { changes, mine, seq } = save;
        // Shared with the save rather than moved into it: the changes come
        // back whole, returned or unwound, for a save that failed.
        let changes = Arc::new(changes);
        let (store_now, root_now, for_save) = (store.clone(), root.clone(), changes.clone());
        let (merged, saved) = tokio::task::spawn_blocking(move || {
            let (mut merged, saved) = explain::edit(&store_now, &root_now, |disk| {
                explain::merge_unsaved(disk, &mine, &for_save);
            });
            // What the window holds and the store does not — left out to fit
            // its cap, by this save, an earlier one of the chain, or another
            // window's — stays in what the window adopts.
            if saved.is_ok() {
                explain::keep_unstored(&mut merged, &mine);
            }
            (merged, saved.map_err(|e| e.to_string()))
        })
        .await
        .unwrap_or_else(|e| (explain::Cache::new(), Err(e.to_string())));
        let changes = Arc::try_unwrap(changes).unwrap_or_else(|shared| (*shared).clone());
        if let Ok(left_out) = &saved {
            most_left_out = most_left_out.max(*left_out);
        }
        let mut queue = chain.lock();
        if saved.is_err() {
            let mut carried = changes;
            match &mut queue.next {
                Some(next) => {
                    fold_changes(&mut carried, std::mem::take(&mut next.changes));
                    next.changes = carried;
                }
                None => {
                    fold_changes(&mut carried, std::mem::take(&mut queue.left));
                    queue.left = carried;
                }
            }
        }
        match queue.next.take() {
            Some(next) => save = next,
            None => {
                queue.open = false;
                return (seq, merged, saved.map(|_| most_left_out));
            }
        }
    }
}

/// What the status line says a file is that is not a plain UTF-8 text file
/// of the project, in a list. Each as what it is: a Latin-1 file and a link
/// out of the project were both "not a text file".
fn refusal_words(why: explain::Refusal) -> &'static str {
    match why {
        explain::Refusal::NotUtf8 => tr!("not UTF-8"),
        explain::Refusal::NotPlainFile => tr!("not a plain file"),
        explain::Refusal::OutsideProject => tr!("outside the project"),
    }
}

/// The status line's note on the one file (`file`, as named there) whose
/// summaries a pass drops because of `why`: a whole sentence for each.
fn refused_note(why: explain::Refusal, file: &str) -> String {
    match why {
        explain::Refusal::NotUtf8 => tr!(
            "{file} isn't UTF-8 text, so its summaries were removed",
            file = file
        ),
        explain::Refusal::NotPlainFile => tr!(
            "{file} isn't a plain file, so its summaries were removed",
            file = file
        ),
        explain::Refusal::OutsideProject => tr!(
            "{file} points outside the project, so its summaries were removed",
            file = file
        ),
    }
}

/// The type the block `label` heads is of: `Point` for Rust's `impl Display
/// for Point<T>`, `Pandoc` for Haskell's `instance HasMeta Pandoc`.
fn type_of_block(label: &str) -> &str {
    let named = match label.rsplit_once(" for ") {
        Some((_, ty)) => ty,
        None => label.split_once(' ').map_or(label, |(_, ty)| ty),
    };
    let start = named.find(|c: char| c.is_alphabetic() || c == '_');
    let named = &named[start.unwrap_or(0)..];
    let end = named.find(|c: char| !(c.is_alphanumeric() || c == '_'));
    &named[..end.unwrap_or(named.len())]
}

/// The function `name` of `file` as the app says it where its name stands
/// alone: with its brackets (`total()`), which tell it from a module or a
/// field of that name — but not in Lean, which writes none: `add`, and the
/// theorem `zero_add`, by their names; nor in a document, of a section
/// ("Introduction") or of a command it defines (`\norm`).
pub(crate) fn called_said(file: &Path, name: &str) -> String {
    match highlight::detect(file) {
        Some("lean") => name.to_string(),
        _ if highlight::is_document(file) => name.to_string(),
        _ => format!("{name}()"),
    }
}

/// A node as the status line names it: a function as it is said
/// ([`called_said`]), a type by its name, a file or folder by its own.
pub(crate) fn node_said(node: &explain::Node) -> String {
    match node {
        explain::Node::Function { file, name, .. } => called_said(file, name),
        explain::Node::Type { name, .. } => name.clone(),
        explain::Node::File(path) | explain::Node::Folder(path) => path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        ),
    }
}

/// Most files the status line names in one note; the rest are counted.
const NAMED_FILES: usize = 3;

/// `names` as the status line lists them: the first few, and how many more.
fn some_of(names: &[String]) -> String {
    let shown = names
        .iter()
        .take(NAMED_FILES)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    match names.len().saturating_sub(NAMED_FILES) {
        0 => shown,
        more => tr!("{files} and {more} more", files = shown, more = more),
    }
}

/// What the explanation overlay shows for a node's entry: its summary — with
/// a word before it when it was kept from an earlier clew unchecked
/// (`explain::Basis::unchecked`), so it never reads as current — or how to
/// get one.
pub(crate) fn explanation_text(cached: Option<&explain::Cached>) -> String {
    match cached {
        Some(c) if is_unchecked(c) => format!(
            "*{}*\n\n{}",
            tr!(
                "Written by an earlier version of Clew and not checked against the code since. Run Explain All to explain it again."
            ),
            c.summary
        ),
        Some(c) => c.summary.clone(),
        // What explains it is offered beside this, where it is shown — not
        // named by where it is: "the ⋯ menu" was no menu on screen once its
        // tools were laid on the strip.
        None => tr!("Not explained.").to_string(),
    }
}

/// Whether `cached` was kept from an earlier clew without being checked
/// against the code (`explain::Basis::unchecked`).
pub(crate) fn is_unchecked(cached: &explain::Cached) -> bool {
    cached.basis.is_some_and(|b| b.unchecked)
}

/// What marks such a summary wherever a short view shows it (in the
/// reader's language there).
pub(crate) const UNCHECKED_MARK: &str = tr_noop!("(unchecked)");

/// A summary as a short view shows it — the hover, the
/// outline, a list of results, callers or contents — trimmed, and marked
/// when it was kept unchecked ([`is_unchecked`]): it must not read as
/// current there any more than in the overlay ([`explanation_text`]). Each
/// of those is plain text, so the summary's code marks go: the margin's
/// notes and the banner showed `` `Cart.total` `` backticks and all.
pub(crate) fn shown_summary(cached: &explain::Cached) -> std::borrow::Cow<'_, str> {
    let summary = cached.summary.trim();
    let summary: std::borrow::Cow<'_, str> = if summary.contains('`') {
        summary.replace('`', "").into()
    } else {
        summary.into()
    };
    if is_unchecked(cached) {
        format!("{} {summary}", crate::i18n::lookup(UNCHECKED_MARK)).into()
    } else {
        summary
    }
}

impl App {
    /// Handle a [`ExplainMsg`]: this feature's share of what `dispatch` routes
    /// (after its one ownership check and the menu bookkeeping).
    pub(crate) fn update_explain(&mut self, message: ExplainMsg) -> Task<Message> {
        match message {
            ExplainMsg::FromMenu => self.on_explain_from_menu(),
            ExplainMsg::Project => self.on_explain_project(false),
            ExplainMsg::Refresh => self.on_explain_project(true),
            ExplainMsg::Cancel => self.on_cancel_explain(),
            ExplainMsg::Progress {
                generation,
                done,
                total,
                failed,
                ..
            } => {
                // (Not of a pass told to stop, its end still to come.)
                if generation == self.proj.explain.generation && self.proj.explain.running {
                    self.proj.explain.progress = Some((done, total));
                    self.proj.explain.failed = failed;
                }
                Task::none()
            }
            ExplainMsg::Done {
                generation,
                cache,
                failures,
                tally,
                written,
                ..
            } => self.on_explain_done(generation, cache, failures, *tally, written),
            ExplainMsg::RefreshAll => self.on_refresh_all(),
            ExplainMsg::Show(node) => {
                // A note is shown on the margin's Notes: left on Calls or
                // History, the margin opened on them and the note asked for
                // (a row of CONTAINS, the file's Explain) did not show.
                self.show_right_panel = true;
                self.margin_tab = MarginTab::Notes;
                let unexplained = !self.proj.explain.cache.contains_key(&node);
                let shown = self.show_explanation(node);
                // Nothing written of it, and nothing to write it with: where
                // a key is added, as every other way to explain goes — the
                // margin said "Not explained." and no more.
                if unexplained && let Err(settings) = self.require_llm() {
                    return Task::batch([shown, settings]);
                }
                shown
            }
            ExplainMsg::Explain(node) => self.on_explain_node(node),
            ExplainMsg::ReexplainNode => self.on_reexplain_node(),
            ExplainMsg::Caret => self.follow_caret(Task::none()),
            ExplainMsg::Blocks(node) => self.on_explain_blocks(node),
            ExplainMsg::ToggleBlocks => {
                let Some(node) = self.blocks_node().filter(|_| self.blocks_able()) else {
                    return Task::none();
                };
                let shown = self.blocks_shown();
                // Read in the margin, on its notes: asked for with the
                // margin away, or on its calls, the blocks were written
                // and nothing on screen changed.
                self.show_right_panel = true;
                self.margin_tab = MarginTab::Notes;
                if shown {
                    return self.show_explanation(node);
                }
                // The note on that function first, where the margin had
                // not followed the caret: its blocks come under its name.
                let note = if self.proj.explain.view.as_ref() == Some(&node) {
                    Task::none()
                } else {
                    self.show_explanation(node.clone())
                };
                Task::batch([note, self.on_explain_blocks(node)])
            }
            ExplainMsg::BlocksExplained { node, detail, .. } => {
                self.on_blocks_explained(node, detail)
            }
            ExplainMsg::Persisted {
                seq,
                merged,
                saved,
                chain,
                ..
            } => self.on_explain_persisted(chain, seq, merged.take(), saved),
        }
    }
}

/// A fault a unit test injects into the start of a pass: the task reading
/// the project panics, as a bug would make it. Keyed by root, so tests
/// running in parallel never trip each other's.
#[cfg(test)]
pub(crate) mod gather_faults {
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    static ARMED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

    /// Make the next pass over `root` fail to read it.
    pub(crate) fn arm(root: &Path) {
        ARMED
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(root.to_path_buf());
    }

    /// Panic when armed for `root` (the lock is released first).
    pub(crate) fn hit(root: &Path) {
        let armed = ARMED
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .any(|r| r == root);
        if armed {
            panic!("injected fault reading {}", root.display());
        }
    }
}

/// What a pass said when it ended, kept: said again in the language spoken
/// whenever it is shown while it stands as a failure
/// (`FailureNotice::again`) — after Display language changed, it stood on
/// in the language it was said in, beside buttons in the new one.
#[derive(Debug, Clone)]
struct PassSaid {
    failures: PassFailures,
    /// The node asked for on its own, if it was.
    target: Option<explain::Node>,
    target_written: bool,
    /// Its file could not be read, or can no longer be explained.
    not_read: bool,
    regenerated: usize,
    /// Notes the project has.
    n: usize,
    unquoted: usize,
    waiting: usize,
    outdated: usize,
    unverified: usize,
    unexplained: usize,
    /// Files that could not be read and hold summaries, as named.
    held: Vec<String>,
    /// Files whose summaries the pass dropped, as named (only a pass that
    /// ran to its end drops any).
    dropped: Vec<(String, explain::Unexplainable)>,
}

/// What a pass that ended says on the status line ([`PassSaid`]).
fn pass_said(said: &PassSaid) -> String {
    let failures = &said.failures;
    let reexplained = &said.target;
    let mut status = if let Some(stopped) = &failures.stopped {
        // Not "stopped": it read as the reader having stopped it.
        tr!(
            "Explain couldn't continue: {reason}",
            reason = stopped.describe()
        )
    } else if let Some(target) = reexplained
        .as_ref()
        .filter(|_| failures.failed > 0 && !said.target_written)
    {
        // One function or file asked for: said of it, not of the whole
        // project ("Explained 345 functions, files and folders; 1
        // failed" for an Explain that explained nothing).
        let why: Vec<String> = failures.calls.iter().map(|f| f.describe()).collect();
        tr!(
            "Couldn't explain {name}: {reasons}",
            name = node_said(target),
            reasons = why.join("; ")
        )
    } else if let Some(target) = reexplained.as_ref().filter(|_| failures.failed > 0) {
        // It was explained; what builds on it was not. Said of it — not
        // "Couldn't explain helper()" beside helper's new note, nor
        // "Explained 345 functions…" of the whole project.
        let why: Vec<String> = failures.calls.iter().map(|f| f.describe()).collect();
        trn!(
            "Explained {name}, but 1 summary built on it failed: {reasons}",
            "Explained {name}, but {n} summaries built on it failed: {reasons}",
            failures.failed,
            name = node_said(target),
            reasons = why.join("; ")
        )
    } else if reexplained.is_some() && failures.failed == 0 {
        match said.regenerated {
            // Its file could not be read, or can no longer be explained:
            // the note below says so.
            0 if said.not_read => tr!("Nothing explained").to_string(),
            0 => {
                tr!("It's no longer part of the project, so there's nothing to explain").to_string()
            }
            1 => tr!("Explained").to_string(),
            paid => trn!(
                "Explained, along with 1 summary built on it",
                "Explained, along with {n} summaries built on it",
                paid - 1
            ),
        }
    } else {
        // Nothing to name as explained: not "Explained 0 functions".
        let mut status = if said.n == 0 {
            tr!("Nothing explained").to_string()
        } else {
            trn!(
                "Explained 1 function, file or folder",
                "Explained {n} functions, files and folders",
                said.n
            )
        };
        // Each sentence after the first says one thing whole.
        if failures.failed > 0 {
            let why: Vec<String> = failures.calls.iter().map(|f| f.describe()).collect();
            status = crate::i18n::sentences(
                &status,
                &trn!(
                    "1 failed: {reasons}",
                    "{n} failed: {reasons}",
                    failures.failed,
                    reasons = why.join("; ")
                ),
            );
        }
        if said.unquoted > 0 {
            status = crate::i18n::sentences(
                &status,
                &trn!(
                    "1 explained without the failed summaries it builds on",
                    "{n} explained without the failed summaries they build on",
                    said.unquoted
                ),
            );
        }
        if said.waiting > 0 {
            status = crate::i18n::sentences(
                &status,
                &trn!(
                    "1 left for the next refresh",
                    "{n} left for the next refresh",
                    said.waiting
                ),
            );
        }
        let mut left = Vec::new();
        if said.outdated > 0 {
            left.push(trn!(
                "1 kept but out of date",
                "{n} kept but out of date",
                said.outdated
            ));
        }
        if said.unverified > 0 {
            left.push(trn!(
                "1 kept from an earlier version of Clew but not rechecked",
                "{n} kept from an earlier version of Clew but not rechecked",
                said.unverified
            ));
        }
        if said.unexplained > 0 {
            left.push(trn!(
                "1 not explained",
                "{n} not explained",
                said.unexplained
            ));
        }
        if !left.is_empty() {
            status = crate::i18n::sentences(
                &status,
                &tr!(
                    "{list} (run Explain All to update them)",
                    list = left.join(", ")
                ),
            );
        }
        status
    };
    // Named where they hold something: a file that could not be read and
    // holds no summary loses nothing by it.
    let held = &said.held;
    if !held.is_empty() {
        status = crate::i18n::sentences(
            &status,
            &trn!(
                "1 file could not be read ({files}), so its summaries stay until it can be read",
                "{n} files could not be read ({files}), so their summaries stay until they can be read",
                held.len(),
                files = some_of(held)
            ),
        );
    }
    // Dropped only by a pass that ran to its end.
    if let Some(note) = dropped_note(&said.dropped) {
        status = crate::i18n::sentences(&status, &note);
    }
    status
}

/// What the status line says of the files whose summaries a pass drops
/// because they can no longer be explained (`explain::Tally::dropped`):
/// each by name — a few of several — with why.
fn dropped_note(dropped: &[(String, explain::Unexplainable)]) -> Option<String> {
    use explain::Unexplainable::{Refused, TooLarge};
    let size = |bytes: u64| crate::ui::human_size(bytes);
    match dropped {
        [] => None,
        [(path, TooLarge(bytes))] => Some(tr!(
            "{file} is too large to explain ({size}), so its summaries were removed",
            file = path.clone(),
            size = size(*bytes)
        )),
        [(path, Refused(why))] => Some(refused_note(*why, path)),
        several => {
            let named: Vec<String> = several
                .iter()
                .map(|(path, why)| match why {
                    TooLarge(bytes) => {
                        tr!(
                            "{file} (too large, {size})",
                            file = path.clone(),
                            size = size(*bytes)
                        )
                    }
                    Refused(why) => {
                        format!("{} ({})", path.clone(), refusal_words(*why))
                    }
                })
                .collect();
            Some(trn!(
                "1 file can no longer be explained ({files}), so its summaries were removed",
                "{n} files can no longer be explained ({files}), so their summaries were removed",
                several.len(),
                files = some_of(&named)
            ))
        }
    }
}
