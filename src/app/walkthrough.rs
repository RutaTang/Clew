//! Walkthroughs: generating a narrated tour for a scope or for the current
//! diff, the per-project library (save, delete, regenerate), and reading a tour
//! step by step.
//!
//! Its messages, [`WalkMsg`], arrive through `App::update_walk`.

use crate::app::prelude::*;
use crate::*;

/// The scope a change-review walkthrough is marked busy under until its review
/// base is resolved (inside the task); the finished tour is keyed
/// `@diff <label>`.
pub(crate) const DIFF_SCOPE_PENDING: &str = "@diff changes";

impl App {
    // ---- Walkthrough-domain handlers (extracted from `update`) ----------------

    /// Generate a scoped AI walkthrough (guided reading tour) of the project.
    pub(crate) fn on_generate_walkthrough(&mut self, scope: String) -> Task<Message> {
        let Some(root) = self.proj.project.as_ref().map(|p| p.root.clone()) else {
            return Task::none();
        };
        let cfg = match self.require_llm() {
            Ok(cfg) => cfg,
            Err(ask_for_key) => return ask_for_key,
        };
        let project_name = root
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("project")
            .to_string();
        let context = self.gather_walkthrough_context();
        let overview = self.proj.overview.content.as_ref().map(|o| o.as_text());
        let scope = scope.trim().to_string();
        // The reading guide: a tree of where to start, what to read next and
        // where reading ends, asked for as its own kind of answer.
        let guide = scope == walkthrough::GUIDE_SCOPE;
        let (system, prompt) = if guide {
            (
                walkthrough::GUIDE_SYSTEM,
                walkthrough::guide_prompt(&project_name, overview.as_deref(), &context),
            )
        } else {
            let scope_opt = (!scope.is_empty()).then(|| scope.clone());
            (
                walkthrough::SYSTEM,
                walkthrough::prompt(
                    &project_name,
                    overview.as_deref(),
                    &context,
                    scope_opt.as_deref(),
                ),
            )
        };
        let system = self.about_the_project(system);
        let seq = self.begin_walkthrough_generation(scope.clone());
        self.status = if guide {
            tr!("Writing the reading guide…")
        } else {
            tr!("Generating walkthrough…")
        }
        .into();
        let ai = self.ai_client();
        let stamp = self.stamp();
        Task::perform(
            async move {
                let resp = ai
                    .complete(cfg, crate::app::usage::WALKTHROUGH, &system, prompt, 4096)
                    .await?;
                let mut wt = walkthrough::parse(&resp)?;
                if guide {
                    walkthrough::shape_guide(&mut wt);
                }
                Ok(wt)
            },
            move |result| {
                Message::Walk(WalkMsg::Done {
                    stamp: stamp.clone(),
                    seq,
                    scope: scope.clone(),
                    result,
                })
            },
        )
    }

    /// A walkthrough of the last debug run, from its trace
    /// ([`walkthrough::from_trace`]): the plain tour is stored at once when
    /// no model is configured, and narrated by the model when one is — with
    /// the plain tour as the fallback, so the run is never lost to a model
    /// that would not answer.
    pub(crate) fn on_generate_trace_walkthrough(&mut self) -> Task<Message> {
        let Some(root) = self.proj.project.as_ref().map(|p| p.root.clone()) else {
            return Task::none();
        };
        let program = self
            .debug
            .trace_program
            .clone()
            .unwrap_or_else(|| "program".to_string());
        let Some(mut plain) = walkthrough::from_trace(&root, &program, &self.debug.trace) else {
            self.status = tr!("The last run never stopped inside this project").into();
            return Task::none();
        };
        plain.made = Some(crate::app::ask_sessions::now());
        let scope = format!("@trace {program}");
        let seq = self.begin_walkthrough_generation(scope.clone());
        let Some(cfg) = self.llm_config() else {
            return self.on_walkthrough_done(seq, scope, Ok(plain));
        };
        let project_name = root
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("project")
            .to_string();
        // What clew already knows about the functions on the path.
        let mut summaries = String::new();
        for step in &plain.steps {
            let Some(symbol) = &step.symbol else { continue };
            let node = explain::Node::Function {
                file: root.join(&step.file),
                name: symbol.clone(),
                ordinal: 0,
            };
            if let Some(cached) = self.proj.explain.cache.get(&node) {
                summaries.push_str(&format!("{} ({}): {}\n", symbol, step.file, cached.summary));
            }
        }
        let prompt = walkthrough::trace_prompt(&project_name, &plain, &summaries);
        self.status = tr!("Narrating the run…").into();
        let ai = self.ai_client();
        let stamp = self.stamp();
        let said = stamp.clone();
        Task::perform(
            async move {
                let narrated = ai
                    .complete(
                        cfg,
                        crate::app::usage::WALKTHROUGH,
                        walkthrough::TRACE_SYSTEM,
                        prompt,
                        4096,
                    )
                    .await
                    .map_err(walkthrough::Failure::from)
                    .and_then(|r| walkthrough::parse(&r));
                // The model's titles and narration on the run's own anchors
                // — a step's file, symbol and line are what happened, not
                // the model's to change — when it kept every step; else the
                // plain tour, which is the run as it happened.
                //
                // The plain tour is said to be one: opened without a word,
                // it read as the AI's story of the run, and a thin one.
                match narrated {
                    Ok(mut wt) if wt.steps.len() == plain.steps.len() => {
                        wt.made = plain.made;
                        for (step, own) in wt.steps.iter_mut().zip(&plain.steps) {
                            step.file = own.file.clone();
                            step.symbol = own.symbol.clone();
                            step.line = own.line;
                        }
                        (Ok(wt), None)
                    }
                    Ok(_) => (
                        Ok(plain),
                        Some(tr!("its narration skipped some of the stops").to_string()),
                    ),
                    Err(why) => (Ok(plain), Some(why.to_string())),
                }
            },
            std::convert::identity,
        )
        .then(move |(result, unnarrated)| {
            let done = Task::done(Message::Walk(WalkMsg::Done {
                stamp: stamp.clone(),
                seq,
                scope: scope.clone(),
                result,
            }));
            match unnarrated {
                Some(why) => done.chain(Task::done(Message::Walk(WalkMsg::Unnarrated {
                    stamp: said.clone(),
                    seq,
                    why,
                }))),
                None => done,
            }
        })
    }

    /// The run's tour was opened as recorded, its narration having failed
    /// (`WalkMsg::Unnarrated`): said, standing, with a way to try again —
    /// unless another generation has started since.
    fn on_walkthrough_unnarrated(&mut self, seq: u64, why: String) -> Task<Message> {
        // Said only of this run's tour, shown: its Done may have kept nothing
        // ("no valid steps"), and that is what the line says then — over
        // another run's tour open, it said "showing its stops as recorded".
        let program = self.debug.trace_program.as_deref().unwrap_or("program");
        let shown = self.proj.walk.open.as_deref() == Some(format!("@trace {program}").as_str());
        if self.proj.walk.seq != seq || !shown {
            return Task::none();
        }
        let about = crate::app::tasks::setting_to_fix(&why);
        self.say_failure_again(
            move || {
                // Plainly, in two sentences: the reason inside brackets,
                // its own in brackets, and two dashes read as a puzzle.
                tr!(
                    "Couldn't narrate the run ({reason}). Showing its stops as recorded.",
                    reason = crate::app::tasks::ai_reason(&why)
                )
            },
            Some(Message::Walk(WalkMsg::GenerateTrace)),
            crate::app::state::FailureOf::Walkthrough,
        );
        self.failure_about(about);
        Task::none()
    }

    /// The tour open is left for `next` (none, `""`): a failure said of it
    /// — its narration that could not be written — goes with it. It stood
    /// on the status line for the rest of the session, over other files,
    /// Settings and later runs, cut to "Impossible de racon…" at 1100.
    fn leave_tour_failure(&mut self, next: &str) {
        if self
            .proj
            .walk
            .open
            .as_deref()
            .is_some_and(|open| open != next)
            && self.proj.walk.generating.is_none()
        {
            self.forget_failure_of(crate::app::state::FailureOf::Walkthrough);
        }
    }

    /// Mark a walkthrough generation for `scope` as the one in flight and mint
    /// its request id: only that request's `WalkMsg::Done` may clear the busy
    /// row, retry, or open the tour.
    /// `task`, stoppable with `WalkMsg::Cancel` when it is a generation that
    /// began (one more request minted since `before`); as it is otherwise —
    /// a key asked for, nothing to do.
    fn stoppable_walk(&mut self, before: u64, task: Task<Message>) -> Task<Message> {
        if self.proj.walk.seq == before {
            return task;
        }
        let (task, abort) = task.abortable();
        // The generation it replaces is stopped: left running, it was
        // billed, could no longer be stopped, and landed as "finished in the
        // background".
        if let Some(earlier) = self.proj.walk.abort.replace(abort) {
            earlier.abort();
        }
        task
    }

    fn begin_walkthrough_generation(&mut self, scope: String) -> u64 {
        self.proj.walk.seq += 1;
        self.proj.walk.pending = Some(self.proj.walk.seq);
        self.proj.walk.failed = None;
        // Asked for again: the failure's Try again, beside it, would ask a
        // second time.
        self.forget_failure_of(crate::app::state::FailureOf::Walkthrough);
        self.proj.walk.generating = Some(scope);
        self.proj.walk.seq
    }

    /// Generate a "review my changes" walkthrough from the diff vs the review base.
    ///
    /// Everything git is asked — the review base included — runs inside the
    /// task, for a local repository exactly as for a remote one (`GitSource`):
    /// resolving the base spawns up to six git processes, which used to run on
    /// the UI thread for a local project. A git failure ends the generation
    /// with that error; it never reaches the (paid) prompt as an empty diff.
    pub(crate) fn on_generate_diff_walkthrough(&mut self) -> Task<Message> {
        let Some(root) = self.proj.project.as_ref().map(|p| p.root.clone()) else {
            return Task::none();
        };
        let cfg = match self.require_llm() {
            Ok(cfg) => cfg,
            Err(ask_for_key) => return ask_for_key,
        };
        let Some(git) = self.git_source() else {
            return Task::none();
        };
        let project_name = root
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("project")
            .to_string();
        // Symbols per file for the changed-file annotations (in memory — fed
        // by the server's snapshot on a remote project).
        let symbols_by_file = self.proj.symbol_index_by_file.clone();
        // The library row shown busy until the base (and so the tour's real
        // scope, `@diff <label>`) is known; the result names its own scope.
        let seq = self.begin_walkthrough_generation(DIFF_SCOPE_PENDING.to_string());
        self.status = tr!("Reviewing changes…").into();
        let ai = self.ai_client();
        let task_root = root;
        let stamp = self.stamp();
        Task::perform(
            async move {
                let root = task_root;
                // A sentinel scope so the library shows it as a change review
                // and Regenerate re-runs the diff (not a normal scoped tour).
                let mut scope = DIFF_SCOPE_PENDING.to_string();
                let result = async {
                    let (base, label) = git
                        .run::<Option<(String, String)>>(clew_protocol::GitOp::ReviewBase)
                        .await?
                        .ok_or_else(|| {
                            tr!("Nothing to review. A review needs a branch off main or master, or an earlier commit")
                                .to_string()
                        })?;
                    scope = format!("@diff {label}");
                    let commits = git
                        .run::<Vec<String>>(clew_protocol::GitOp::CommitSubjects {
                            base: base.clone(),
                        })
                        .await?;
                    let changed = git
                        .run::<Vec<(String, char)>>(clew_protocol::GitOp::ChangedFiles {
                            base: base.clone(),
                        })
                        .await?;
                    let patch = git
                        .run::<String>(clew_protocol::GitOp::RangePatch {
                            base: base.clone(),
                            max_bytes: 12000,
                        })
                        .await?;
                    let mut changed_text = String::new();
                    for (rel, ch) in changed {
                        changed_text.push_str(&format!("{ch} {rel}\n"));
                        if let Some(syms) = symbols_by_file.get(&root.join(&rel)) {
                            for s in syms.iter().filter(|s| {
                                matches!(
                                    s.kind.as_str(),
                                    "function"
                                        | "method"
                                        | "struct"
                                        | "class"
                                        | "enum"
                                        | "trait"
                                        | "table"
                                        | "view"
                                        | "theorem"
                                        | "inductive"
                                ) || clew_core::passages::has_text(&s.kind)
                            }) {
                                changed_text.push_str(&format!(
                                    "    {} {} @ L{}\n",
                                    s.kind, s.name, s.line
                                ));
                            }
                        }
                    }
                    // Read: the share goes now, not when the model has
                    // answered — a watcher batch landing while it is held
                    // copies the window's map before writing it.
                    drop(symbols_by_file);
                    let prompt = walkthrough::diff_prompt(
                        &project_name,
                        &label,
                        &commits,
                        &changed_text,
                        &patch,
                    );
                    let resp = ai
                        .complete(cfg, crate::app::usage::WALKTHROUGH, walkthrough::DIFF_SYSTEM, prompt, 4096)
                        .await?;
                    walkthrough::parse(&resp)
                }
                .await;
                (scope, result)
            },
            move |(scope, result)| {
                Message::Walk(WalkMsg::Done {
                    stamp: stamp.clone(),
                    seq,
                    scope,
                    result,
                })
            },
        )
    }

    /// Fold a finished walkthrough into the library and open it (retry once on a
    /// malformed-JSON parse error).
    pub(crate) fn on_walkthrough_done(
        &mut self,
        seq: u64,
        scope: String,
        result: Result<walkthrough::Walkthrough, walkthrough::Failure>,
    ) -> Task<Message> {
        // Supersession is decided BEFORE any flag is touched. A generation the
        // user has since replaced must not clear the busy row of the one now
        // running, nor spend its retry, nor pull the reader into its tour; a
        // finished one is still saved (it was paid for), just not opened.
        let awaited = self.proj.walk.pending == Some(seq);
        // Stopped: what it brings is not kept, whenever it lands.
        if self.proj.walk.cancelled == Some(seq) {
            return Task::none();
        }
        if awaited {
            self.proj.walk.pending = None;
            self.proj.walk.generating = None;
            self.proj.walk.abort = None;
        } else if result.is_err() {
            return Task::none();
        }
        match result {
            Ok(mut wt) => {
                // A tour made: a failure of an earlier one is past.
                if awaited {
                    self.forget_failure_of(crate::app::state::FailureOf::Walkthrough);
                }
                // Drop steps that don't resolve to a real project file.
                wt.steps
                    .retain(|s| self.resolve_walk_file(&s.file).is_some());
                if wt.steps.is_empty() {
                    if awaited {
                        self.status = tr!("The walkthrough had no valid steps").into();
                    }
                    return Task::none();
                }
                wt.scope = scope.clone();
                // Upsert by scope: regenerating a tour replaces it in place, a
                // fresh scope is appended.
                let stored = wt.clone();
                match self.proj.walk.library.iter().position(|w| w.scope == scope) {
                    Some(i) => self.proj.walk.library[i] = wt,
                    None => self.proj.walk.library.push(wt),
                }
                let saved = if self.local_project_state()
                    && let Some(root) = self.proj.project.as_ref().map(|p| p.root.clone())
                {
                    // Upserted into what is on disk RIGHT NOW, by scope: writing
                    // this window's whole library back erased every tour a
                    // second window on the same project had generated since it
                    // loaded (the same merge `on_walkthrough_delete` makes). The
                    // tour is already in this window's library, so a failed write
                    // still leaves it on screen — only unsaved.
                    let (merged, saved) =
                        walkthrough::edit_library(&root, &self.proj.walk.library, |lib| match lib
                            .iter()
                            .position(|w| w.scope == scope)
                        {
                            Some(i) => lib[i] = stored,
                            None => lib.push(stored),
                        });
                    // The merged library carries the new tour whether or not
                    // the write landed, so adopting it here is what keeps the
                    // generated tour on screen — the promise the comment above
                    // makes. Dropping it would throw away a tour that cost a
                    // full LLM pass.
                    self.proj.walk.library = merged;
                    // The open tour is held by scope, so the merged order
                    // cannot move the reader; one another window deleted
                    // meanwhile is simply no longer open.
                    self.proj.walk.forget_vanished_tour();
                    self.touch_project_state(walkthrough::LIBRARY_REL);
                    match saved {
                        Ok(()) => true,
                        Err(e) => {
                            self.status = tr!(
                                "The walkthrough is shown but could not be saved: {error}",
                                error = e
                            );
                            false
                        }
                    }
                } else {
                    // Remotely the SAME upsert-by-scope, applied to the file
                    // by the server: shipping this window's whole library
                    // erased every tour another client had generated since.
                    // Not taken, it stays on screen, unsaved, and the status
                    // line says why.
                    self.save_walkthrough_scope(&scope, Some(&stored))
                };
                if !awaited {
                    // The reader has moved on to another tour: do not pull
                    // them into this one — and do not cover up that it was
                    // not saved.
                    if saved {
                        self.status = tr!(
                            "Walkthrough “{name}” finished in the background",
                            name = crate::ui::scope_label(&scope)
                        );
                    }
                    return Task::none();
                }
                // The tour on screen says it is done; a save failure said
                // above stays.
                self.settle_walk_status();
                // By scope: the merge re-reads a library another window may
                // have appended to, which moves every index.
                self.sidebar = SidebarTab::Walk;
                self.show_left_sidebar = true;
                self.proj.walk.retried = false;
                // No second save here. The branch above already persisted, and
                // locally it did so by merging under the save lock; following
                // that with a second `save_walkthrough_scope()` writes the same
                // bytes again but outside the lock, reopening the unlocked
                // whole-file window `edit_library` exists to close. Nothing
                // between there and here touches the library — `open`, `step`
                // and `retried` are per-window view state. (What is walked
                // of it is kept by a merge of its own, under the same lock.)
                self.take_up_tour(scope)
            }
            Err(e) => {
                // The model occasionally returns malformed JSON — retry the
                // generation once before surfacing the failure.
                if matches!(e, walkthrough::Failure::Unparsable(_)) && !self.proj.walk.retried {
                    self.proj.walk.retried = true;
                    self.status = tr!("Retrying walkthrough…").into();
                    return if scope.starts_with("@diff") {
                        Task::done(Message::Walk(WalkMsg::GenerateDiff))
                    } else {
                        Task::done(Message::Walk(WalkMsg::Generate(scope)))
                    };
                }
                self.proj.walk.retried = false;
                // Kept where it was asked for, and on the status line until
                // it is read, each with a way to try again — as it failed,
                // said in the language spoken when it is shown.
                let raw = e.to_string();
                let about = crate::app::tasks::setting_to_fix(&raw);
                self.proj.walk.failed = Some((scope.clone(), raw.clone()));
                // Said there, in the walkthroughs' own row, with its Try
                // again: on the status line too, it said the same thing
                // twice, side by side.
                // What was being said of it goes, as an older failure's notice
                // does: "Generating walkthrough…" stood for good beside the
                // row's "Failed: …".
                if self.show_left_sidebar && self.sidebar == crate::SidebarTab::Walk {
                    self.settle_walk_status();
                    self.forget_failure_of(crate::app::state::FailureOf::Walkthrough);
                    return Task::none();
                }
                self.say_failure_again(
                    move || {
                        tr!(
                            "Walkthrough failed: {error}",
                            error = crate::app::tasks::ai_reason(&raw)
                        )
                    },
                    Some(Message::Walk(WalkMsg::again(&scope))),
                    crate::app::state::FailureOf::Walkthrough,
                );
                self.failure_about(about);
                Task::none()
            }
        }
    }

    /// Persist ONE tour change of a REMOTE project's library, by scope:
    /// `Some(tour)` upserts it, `None` deletes it.
    ///
    /// Scope, not index, and one tour, not the library: writing this window's
    /// whole library back erased every tour another client had generated
    /// since it loaded. The local arms of both mutation paths (generate at
    /// `on_walkthrough_done`, delete at `on_walkthrough_delete`) merge through
    /// `walkthrough::edit_library`; this is the same merge for a REMOTE
    /// project, performed at the server. Remote only: a local caller must go
    /// through `edit_library`, or it reintroduces the lost update.
    ///
    /// Returns whether the change is on its way; when it is not, the status
    /// line says why (the journal refused it, or the tour cannot be
    /// serialized) — except with no remote project, where there is nothing
    /// to save it to.
    #[must_use = "a change that was not taken must not be applied to this window's library"]
    pub(crate) fn save_walkthrough_scope(
        &mut self,
        scope: &str,
        tour: Option<&walkthrough::Walkthrough>,
    ) -> bool {
        // With no project open there is nothing to save anywhere, and this
        // would otherwise write the window's leftover tour into whatever
        // project the server has next. A local project never reaches here.
        if self.proj.project.is_none() || self.local_project_state() {
            return false;
        }
        let merge = match tour {
            Some(tour) => walkthrough::merge_upsert(tour),
            None => Some(walkthrough::merge_remove(scope)),
        };
        match merge {
            Some(merge) => self.edit_remote_state(walkthrough::LIBRARY_REL, merge),
            // The tour could not be serialized, so there is nothing to send.
            // Saying so beats a silent no-op the user reads as saved.
            None => {
                self.status =
                    tr!("Could not save the walkthrough because it could not be serialized").into();
                false
            }
        }
    }

    pub(crate) fn on_walkthrough_delete(&mut self, scope: &str) -> Task<Message> {
        let Some(i) = self.proj.walk.library.iter().position(|w| w.scope == scope) else {
            return Task::none();
        };
        let gone = scope.to_string();
        if self.local_project_state()
            && let Some(root) = self.proj.project.as_ref().map(|p| p.root.clone())
        {
            self.proj.walk.library.remove(i);
            // Delete by scope (the key tours are upserted on) against what is
            // on disk now: writing this window's whole library back erased
            // every tour a second window had generated since it loaded.
            let (merged, saved) =
                walkthrough::edit_library(&root, &self.proj.walk.library, |lib| {
                    lib.retain(|w| w.scope != gone);
                });
            // Adopted on failure too, so the deletion the user asked for holds
            // for the session instead of the tour reappearing in the sidebar.
            self.proj.walk.library = merged;
            self.touch_project_state(walkthrough::LIBRARY_REL);
            if let Err(e) = saved {
                self.status = tr!(
                    "The walkthrough is removed for this session only, because the deletion could not be saved: {error}",
                    error = e
                );
            }
        } else if self.save_walkthrough_scope(&gone, None) {
            // Remotely: removed here once the change is on its way. Not
            // taken, the tour stays, and the status line says why.
            self.proj.walk.library.remove(i);
        }
        // The open tour is held by scope: deleting it closes it, deleting
        // another (or the merge reordering the rest) leaves it open.
        self.proj.walk.forget_vanished_tour();
        Task::none()
    }

    /// Whether the tour with `scope` can be made again: any tour the AI
    /// wrote; a debug run's only from the last run of its program, still
    /// recorded.
    pub(crate) fn can_regenerate(&self, scope: &str) -> bool {
        if !scope.starts_with("@trace ") {
            return true;
        }
        self.debug
            .trace_program
            .as_ref()
            .is_some_and(|program| scope == format!("@trace {program}"))
            && !self.debug.trace.is_empty()
    }

    pub(crate) fn on_walkthrough_regenerate(&mut self, scope: String) -> Task<Message> {
        if !self.proj.walk.library.iter().any(|w| w.scope == scope) {
            return Task::none();
        }
        // A change-review tour re-runs the diff; a normal tour re-generates.
        if scope.starts_with("@diff") {
            return Task::done(Message::Walk(WalkMsg::GenerateDiff));
        }
        // A debug run's tour is a recording, and only a run can make it again:
        // the last run of the same program, when there is one. Generated
        // anew, it was a paid model call on the literal text "@trace app",
        // whose made-up tour replaced the recording under the run's label.
        if scope.starts_with("@trace ") {
            if self.can_regenerate(&scope) {
                return Task::done(Message::Walk(WalkMsg::GenerateTrace));
            }
            self.status = tr!(
                "This walkthrough records a debug run. Debug the program again to record a new one"
            )
            .into();
            return Task::none();
        }
        Task::done(Message::Walk(WalkMsg::Generate(scope)))
    }

    pub(crate) fn on_walkthrough_step(&mut self, delta: i32) -> Task<Message> {
        let n = self
            .proj
            .walk
            .open_tour()
            .map(|w| w.steps.len())
            .unwrap_or(0);
        if n == 0 {
            return Task::none();
        }
        if delta < 0 {
            return self.walk_back();
        }
        let i = (self.proj.walk.step as i32 + delta).clamp(0, n as i32 - 1) as usize;
        self.walk_to(i)
    }

    /// Go on to stop `i` of the open tour, and remember it walked.
    pub(crate) fn walk_to(&mut self, i: usize) -> Task<Message> {
        let walk = &mut self.proj.walk;
        if walk.trail.last() != Some(&walk.step) {
            walk.trail.push(walk.step);
        }
        if walk.trail.last() != Some(&i) {
            walk.trail.push(i);
        }
        let shown = self.walkthrough_goto(i);
        self.keep_walk_record();
        shown
    }

    /// Open the tour of `scope` where it was left — the stop and the way
    /// walked there its record keeps (`Walkthrough::walked`) — else at its
    /// first stop. Every way a tour is opened: one just made too, which
    /// kept the trail of the tour open before it.
    pub(crate) fn take_up_tour(&mut self, scope: String) -> Task<Message> {
        let Some((at, trail)) = self
            .proj
            .walk
            .library
            .iter()
            .find(|w| w.scope == scope)
            .map(|tour| tour.left_at())
        else {
            return Task::none();
        };
        self.flush_walk_record();
        self.proj.walk.open = Some(scope);
        self.proj.walk.step = at;
        self.proj.walk.trail = trail;
        let shown = self.walkthrough_goto(at);
        self.keep_walk_record();
        shown
    }

    /// Keep what the reader has walked of the open tour with it
    /// (`Walkthrough::walked`): the stop they are at, the stops walked, the
    /// way walked here — in this window's library and where the library is
    /// saved, so it is taken up where it was left in another session too.
    pub(crate) fn keep_walk_record(&mut self) {
        let Some(scope) = self.proj.walk.open.clone() else {
            return;
        };
        let (at, trail) = (self.proj.walk.step, self.proj.walk.trail.clone());
        let Some(tour) = self.proj.walk.library.iter_mut().find(|w| w.scope == scope) else {
            return;
        };
        if at >= tour.steps.len() {
            return;
        }
        let mut stops = tour
            .walked
            .as_ref()
            .map(|walked| walked.stops.clone())
            .unwrap_or_default();
        if !stops.contains(&at) {
            stops.push(at);
            stops.sort_unstable();
        }
        let record = Some(walkthrough::Walked { at, stops, trail });
        if tour.walked == record {
            return;
        }
        tour.walked = record.clone();
        self.save_walk_record(&scope, record);
    }

    /// Save the record of the tour of `scope` (what was walked of it, or
    /// `None` once cleared) where the library is saved: that one field of
    /// the tour as it is stored now, by scope — the tour itself is left as
    /// another window or client made it.
    ///
    /// Not said when it cannot be saved: the record is a convenience kept
    /// for the session then, and a line on the status bar at every step of
    /// a tour in a folder that cannot be written would say nothing the
    /// tour's own saving has not.
    fn save_walk_record(&mut self, scope: &str, record: Option<walkthrough::Walked>) {
        if self.local_project_state()
            && let Some(root) = self.proj.project.as_ref().map(|p| p.root.clone())
        {
            // Only where there is a library: a tour kept for the session
            // only (its save failed) has none, and its record alone made
            // one — a `.clew` folder in the project, of an empty list.
            if !walkthrough::library_path(&root).is_file() {
                return;
            }
            // Written to the tour on disk, and this window's library left
            // as it is: what the merge gives back is the disk's, which
            // lacks a tour kept for the session only (its save failed) —
            // adopted at every step, it took that tour off the screen.
            let _ = walkthrough::edit_library(&root, &[], |lib| {
                if let Some(tour) = lib.iter_mut().find(|w| w.scope == scope) {
                    tour.walked = record;
                }
            });
            return;
        }
        if self.proj.project.is_none() {
            return;
        }
        // Remotely, one change of the library at a time: a step a second
        // on a slow link would fill the journal with records, each made
        // stale by the next, and the status line then says nothing more
        // can be changed. The one skipped is sent with the next step, or
        // as the tour is put away (`flush_walk_record`).
        let waiting = self
            .proj
            .remote_edits
            .iter()
            .any(|edit| edit.rel == walkthrough::LIBRARY_REL);
        self.proj.walk.record_waits = waiting
            || !self.edit_remote_state(
                walkthrough::LIBRARY_REL,
                walkthrough::merge_walked(scope, &record),
            );
    }

    /// Send the open tour's record if an earlier one could not be
    /// (`WalkState::record_waits`): as the tour is put away or another is
    /// opened, the last chance this window has to save where it was left.
    fn flush_walk_record(&mut self) {
        if !std::mem::take(&mut self.proj.walk.record_waits) {
            return;
        }
        let Some((scope, record)) = self
            .proj
            .walk
            .open_tour()
            .map(|tour| (tour.scope.clone(), tour.walked.clone()))
        else {
            return;
        };
        self.save_walk_record(&scope, record);
    }

    /// Clear what was walked of the tour of `scope`: no stop of it is
    /// ticked, and it opens at its first — the open one goes back there
    /// now, the stop being read the one stop walked.
    fn clear_walk_record(&mut self, scope: String) -> Task<Message> {
        let Some(tour) = self.proj.walk.library.iter_mut().find(|w| w.scope == scope) else {
            return Task::none();
        };
        if tour.walked.take().is_none() {
            return Task::none();
        }
        self.save_walk_record(&scope, None);
        if self.proj.walk.open.as_deref() == Some(scope.as_str()) {
            return self.take_up_tour(scope);
        }
        Task::none()
    }

    /// Back along the way walked: to the stop walked before this one —
    /// after a fork it is not the one before in the list — else the one
    /// before in the list.
    pub(crate) fn walk_back(&mut self) -> Task<Message> {
        let walk = &mut self.proj.walk;
        let here = walk.step;
        while walk.trail.last() == Some(&here) {
            walk.trail.pop();
        }
        let to = match walk.trail.last() {
            Some(&before) => before,
            None => here.saturating_sub(1),
        };
        if to == here {
            return Task::none();
        }
        let shown = self.walkthrough_goto(to);
        self.keep_walk_record();
        shown
    }

    /// Keep the overview's walkthroughs in the walkthroughs' library, in
    /// place of the last overview's: the main one and the features', each
    /// opened and walked there like any tour.
    pub(crate) fn shelve_overview_walkthroughs(
        &mut self,
        walks: &[walkthrough::Walkthrough],
    ) -> Task<Message> {
        let keep: Vec<walkthrough::Walkthrough> = walks.to_vec();
        let gone: Vec<String> = self
            .proj
            .walk
            .library
            .iter()
            .map(|w| w.scope.clone())
            .filter(|s| {
                crate::overview::is_overview_scope(s) && !keep.iter().any(|k| &k.scope == s)
            })
            .collect();
        let swap = |lib: &mut Vec<walkthrough::Walkthrough>| {
            lib.retain(|w| !crate::overview::is_overview_scope(&w.scope));
            lib.extend(keep.iter().cloned());
        };
        if self.local_project_state()
            && let Some(root) = self.proj.project.as_ref().map(|p| p.root.clone())
        {
            swap(&mut self.proj.walk.library);
            let (merged, saved) = walkthrough::edit_library(&root, &self.proj.walk.library, swap);
            self.proj.walk.library = merged;
            self.touch_project_state(walkthrough::LIBRARY_REL);
            if let Err(e) = saved {
                self.status = tr!(
                    "The walkthrough is shown but could not be saved: {error}",
                    error = e
                );
            }
        } else if self.proj.project.is_some() {
            let mut taken = true;
            for scope in &gone {
                taken &= self.save_walkthrough_scope(scope, None);
            }
            for tour in &keep {
                taken &= self.save_walkthrough_scope(&tour.scope, Some(tour));
            }
            if taken {
                swap(&mut self.proj.walk.library);
            }
        }
        self.proj.walk.forget_vanished_tour();
        Task::none()
    }

    /// What the status line said while a walkthrough was being made, gone
    /// once it is done or has failed.
    fn settle_walk_status(&mut self) {
        self.settle_status(&[
            tr!("Generating walkthrough…"),
            tr!("Writing the reading guide…"),
            tr!("Narrating the run…"),
            tr!("Reviewing changes…"),
            tr!("Retrying walkthrough…"),
        ]);
    }

    /// The open tour's step said again in the language spoken now: a run's
    /// stop is said from its facts (`walkthrough::Step::said`), and what
    /// was prepared of it to show was in the language before.
    pub(crate) fn respeak_walk_step(&mut self) -> Task<Message> {
        let said = match self
            .proj
            .walk
            .open_tour()
            .and_then(|w| w.steps.get(self.proj.walk.step))
        {
            Some(step) if step.stop.is_some() && !self.proj.walk.prepared.is_empty() => {
                step.said().into_owned()
            }
            _ => return Task::none(),
        };
        let (prepared, task) = self.prepare_segments(&said);
        self.proj.walk.prepared = prepared;
        task
    }

    /// Navigate to walkthrough step `i`: open its file and jump to the step's
    /// symbol, or its own line when the symbol is not there.
    ///
    /// Resolved against the file's OWN symbols — a pane already showing it
    /// (parsed from the text on screen), else, once the opened file's symbols
    /// land, through `settle_walk_anchor`; the project index only picks where
    /// to open meanwhile, since it may not have reached the file yet (still
    /// building) or skipped it (over a cap), and would call its symbol
    /// missing. Where the step did NOT land where it meant to is kept with the
    /// step (`WalkState::anchor_note`, shown in the WALK panel) as well as
    /// said in the status line — which the file load the step starts
    /// overwrites.
    /// Step `i` of the open tour, as it is to be found in its file. A debug
    /// run's step is where the run stopped: its line, not its function's
    /// first one — found by its function's name, "Stop 1 (breakpoint) in
    /// main" opened on `def main`, four lines above the stop.
    pub(crate) fn tour_step(&self, i: usize) -> Option<walkthrough::Step> {
        let tour = self.proj.walk.open_tour()?;
        let mut step = tour.steps.get(i)?.clone();
        if tour.scope.starts_with("@trace ") && step.line.is_some_and(|l| l >= 1) {
            step.symbol = None;
        }
        Some(step)
    }

    pub(crate) fn walkthrough_goto(&mut self, i: usize) -> Task<Message> {
        let Some(step) = self.tour_step(i) else {
            return Task::none();
        };
        self.proj.walk.step = i;
        self.proj.walk.anchor_note = None;
        self.proj.walk.pending_anchor = None;
        // Prepare the narration (markdown + any mermaid/math → SVG).
        let (prepared, render) = self.prepare_segments(&step.said());
        self.proj.walk.prepared = prepared;
        let Some(abs) = self.resolve_walk_file(&step.file) else {
            self.set_walk_anchor_note(Some(tr!(
                "{file} is not in this project (walkthrough step {step})",
                step = i + 1,
                file = step.file
            )));
            return render;
        };
        let shown = self
            .proj
            .panes
            .iter()
            .flatten()
            .find(|v| v.abs == abs)
            .and_then(|v| walkthrough::resolve_in_viewer(&step, v));
        let (line, pending) = match shown {
            Some(anchor) => {
                self.set_walk_anchor_note(anchor.note(i + 1, &step));
                (anchor.line(), false)
            }
            None => {
                let line = walkthrough::provisional_line(
                    &step,
                    self.proj
                        .symbol_index_by_file
                        .get(&abs)
                        .map(|symbols| symbols.iter().map(|s| (s.name.as_str(), s.line))),
                );
                (line, true)
            }
        };
        let pane = self.proj.active;
        let open = self.open_file(abs.clone(), Some(line), true);
        if pending {
            // Settled once the opened file's own symbols land — for THIS
            // load (see `PendingAnchor`).
            self.proj.walk.pending_anchor = Some(PendingAnchor {
                abs,
                step: i,
                pane,
                load: self.proj.link.pane_pending[pane],
                superseded: false,
            });
        }
        Task::batch([open, render])
    }

    /// Keep `note` with the open step (the WALK panel shows it under the step)
    /// and say it in the status line; `None` clears the step's note.
    fn set_walk_anchor_note(&mut self, note: Option<String>) {
        if let Some(note) = &note {
            self.status = note.clone();
        }
        self.proj.walk.anchor_note = note;
    }

    /// Settle a walkthrough step that was opened before its file's own
    /// symbols were known (`walkthrough_goto`): once a pane shows that file
    /// with its symbols, resolve the step against them, keep (and say) where
    /// it landed, and — when the reader is still on that file in the active
    /// pane and the answer differs from the provisional line — jump there.
    ///
    /// The reader's own moves win over the jump. One made in that file
    /// meanwhile superseded the step (`reader_moved_caret`, `open_file`):
    /// nothing moves, and the status line — which would read as news about
    /// where the reader is — is left alone; the note is still kept with the
    /// step, since what the step points at is the step's to say. Nor does a
    /// step jump into a time-travel session: the jump is `open_file`, which
    /// ends one — nor where it would give up a time-travel start still
    /// loading.
    ///
    /// Run after every update (`App::update`), like the other re-derivations:
    /// symbols land through more than one path (a local highlight pass, a
    /// server's `FileContent`, a notebook's cells), and a hook at each of
    /// them is one easy to forget. Nothing to do while no step waits.
    pub(crate) fn settle_walk_anchor(&mut self) -> Option<Task<Message>> {
        let PendingAnchor {
            abs,
            step: i,
            pane,
            load,
            superseded,
        } = self.proj.walk.pending_anchor.clone()?;
        let step = self.tour_step(i);
        let Some(step) = step.filter(|_| self.proj.walk.step == i) else {
            // The reader moved to another step, or closed the tour.
            self.proj.walk.pending_anchor = None;
            return None;
        };
        // The load of its file it waits for still in flight — its own, or a
        // jump's into that file (`open_file`) — or held back by a time-travel
        // start in its pane, to be carried out should that history bring no
        // session (`SupersededOpen`, which rebinds the step to the load it
        // then issues): wait for it. Taken for gone, the step was dropped as
        // the start took the load off the pane, and the carried-out open
        // landed with no step to settle. Held only while that start is still
        // loading (`ProjectSession::time_start`): an open whose start is gone
        // is never carried out by it, and the step would wait on it for good.
        // (Defence in depth: every end of a start takes what it held back
        // along today — `give_up_time_travel_start`, its history landing,
        // the split closing, the project going.)
        let link = &self.proj.link;
        let loading = self.proj.time_start.as_ref().map(|start| start.generation);
        let held = link.superseded_open.as_ref().is_some_and(|s| {
            s.pane == pane && Some(s.open.req) == load && Some(s.generation) == loading
        });
        if load.is_some() && (link.pane_pending.get(pane).copied().flatten() == load || held) {
            return None;
        }
        // Landed, failed or superseded — and the pane shows another file: the
        // reader moved on, and a later, unrelated opening of the step's file
        // must not have its cursor moved by a step the reader left.
        let Some(viewer) = self
            .proj
            .panes
            .get(pane)
            .and_then(Option::as_ref)
            .filter(|v| v.abs == abs)
        else {
            self.proj.walk.pending_anchor = None;
            return None;
        };
        // `None` until the file's own symbols have landed.
        let anchor = walkthrough::resolve_in_viewer(&step, viewer)?;
        self.proj.walk.pending_anchor = None;
        let note = anchor.note(i + 1, &step);
        if superseded {
            self.proj.walk.anchor_note = note;
            return None;
        }
        self.set_walk_anchor_note(note);
        // A time-travel session belongs to the active pane — the only one
        // this jumps in — and `open_file` ends it, whichever file it is on.
        // Nor does the step jump where that would give up a time-travel
        // start still loading (`jump_gives_up_time_start`): the start is the
        // reader's own request, and newer — a step opened after it gave it
        // up with its own jump. None can be pending there today: a start in
        // this pane holds it on the start's file until it ends, and one on
        // the step's file superseded the step (`on_time_travel_start`); a
        // re-scope comes with a session. Should that change, the step still
        // stays off it, as it stays off a session. A start in the other pane,
        // on another file, is left be by the jump, which happens.
        if self.proj.time_travel.is_some() || self.jump_gives_up_time_start(self.proj.active, &abs)
        {
            return None;
        }
        let line = anchor.line();
        match self.active_viewer() {
            Some(v) if v.abs == abs && v.target_line != Some(line) => {
                Some(self.open_file(abs, Some(line), false))
            }
            _ => None,
        }
    }

    /// Context for the walkthrough planner: the structure + summaries (reused
    /// from the overview inputs) plus the real symbols per file, which the tour
    /// must anchor to (so it can't invent locations).
    pub(crate) fn gather_walkthrough_context(&self) -> String {
        let inputs = self.gather_overview_inputs();
        let mut c = String::new();
        c.push_str("Structure (files, each with a short summary of its role):\n");
        c.push_str(&inputs.structure);
        if !inputs.entry_points.is_empty() {
            c.push_str(match inputs.of_texts {
                true => "\nDocuments:\n",
                false => "\nEntry points:\n",
            });
            for e in &inputs.entry_points {
                c.push_str(&format!("- {e}\n"));
            }
        }
        if inputs.of_texts && !inputs.call_paths.is_empty() {
            c.push_str("\nThe text in the order it is read:\n");
            for file in &inputs.call_paths {
                c.push_str(&format!("- {file}\n"));
            }
        }
        c.push_str("\nSymbols per file — anchor steps to these exact paths and names:\n");
        let mut by_file: Vec<&PathBuf> = self.proj.symbol_index_by_file.keys().collect();
        by_file.sort_by_key(|p| self.rel_of(p));
        for abs in by_file {
            let names: Vec<&str> = self.proj.symbol_index_by_file[abs]
                .iter()
                .filter(|s| {
                    matches!(
                        s.kind.as_str(),
                        "function"
                            | "method"
                            | "struct"
                            | "enum"
                            | "class"
                            | "trait"
                            | "interface"
                            | "table"
                            | "view"
                            | "theorem"
                            | "inductive"
                    ) || clew_core::passages::has_text(&s.kind)
                })
                .map(|s| s.name.as_str())
                .take(40)
                .collect();
            if !names.is_empty() {
                c.push_str(&format!("{}: {}\n", self.rel_of(abs), names.join(", ")));
            }
        }
        c
    }

    /// Resolve a walkthrough step's relative path to an absolute project file.
    pub(crate) fn resolve_walk_file(&self, rel: &str) -> Option<PathBuf> {
        let rel = rel.trim().trim_start_matches("./");
        self.proj
            .project
            .as_ref()?
            .files
            .iter()
            .find(|f| self.rel_of(&f.abs) == rel)
            .map(|f| f.abs.clone())
    }
}

impl App {
    /// Handle a [`WalkMsg`]: this feature's share of what `dispatch` routes
    /// (after its one ownership check and the menu bookkeeping).
    pub(crate) fn update_walk(&mut self, message: WalkMsg) -> Task<Message> {
        let task = self.walk_message(message);
        self.settle_walk_panel();
        task
    }

    /// Whether a walkthrough's step can be read in the bottom panel: a
    /// tour is open — and Clew's own tour is not on, which shows the runs
    /// there.
    pub(crate) fn walk_panel_able(&self) -> bool {
        self.proj.walk.open_tour().is_some() && self.tutorial.is_none()
    }

    /// Whether the open tour's step is read in the bottom panel now
    /// (`PanelKind::Walk`), under the code, and not in the sidebar.
    pub(crate) fn walk_in_panel(&self) -> bool {
        self.show_bottom && self.panel_kind_shown() == crate::app::state::PanelKind::Walk
    }

    /// The bottom panel is not left on a walkthrough's step with no tour
    /// open: put away as the tour is, where no run has a tab to show in it
    /// — it stood on "Nothing Is Running", a third of the window, as a
    /// tour read there was closed.
    pub(crate) fn settle_walk_panel(&mut self) {
        use crate::app::state::PanelKind;
        if self.panel_kind != PanelKind::Walk || self.proj.walk.open_tour().is_some() {
            return;
        }
        self.panel_kind = PanelKind::Runs;
        if self.show_bottom && self.run_tab_faces().is_empty() && self.proj.proof.is_none() {
            self.show_bottom = false;
        }
    }

    fn walk_message(&mut self, message: WalkMsg) -> Task<Message> {
        match message {
            WalkMsg::Generate(scope) => {
                // With no tour yet the header shows New whatever the mode
                // is: made New in fact, so the first tour landing does not
                // turn the field into "Search walkthroughs…" and take its
                // Generate away.
                if self.proj.walk.library.is_empty() {
                    self.walk_ui.mode = WalkMode::Walk;
                }
                let before = self.proj.walk.seq;
                let task = self.on_generate_walkthrough(scope);
                self.stoppable_walk(before, task)
            }
            WalkMsg::GenerateDiff => {
                let before = self.proj.walk.seq;
                let task = self.on_generate_diff_walkthrough();
                self.stoppable_walk(before, task)
            }
            WalkMsg::GenerateTrace => {
                let before = self.proj.walk.seq;
                let task = self.on_generate_trace_walkthrough();
                self.stoppable_walk(before, task)
            }
            WalkMsg::Regenerate(scope) => {
                let before = self.proj.walk.seq;
                let task = self.on_walkthrough_regenerate(scope);
                self.stoppable_walk(before, task)
            }
            WalkMsg::Cancel => {
                if let Some(abort) = self.proj.walk.abort.take() {
                    abort.abort();
                }
                if let Some(seq) = self.proj.walk.pending.take() {
                    self.proj.walk.cancelled = Some(seq);
                    self.status = tr!("Walkthrough stopped").into();
                }
                self.proj.walk.generating = None;
                self.proj.walk.retried = false;
                Task::none()
            }
            WalkMsg::Delete(scope) => self.on_walkthrough_delete(&scope),
            // (A tour generated for another project must not be saved into
            // this one's library — the save also writes to its disk: dropped
            // in `dispatch`.)
            WalkMsg::Done {
                seq, scope, result, ..
            } => self.on_walkthrough_done(seq, scope, result),
            WalkMsg::Unnarrated { seq, why, .. } => self.on_walkthrough_unnarrated(seq, why),
            // Dismissed where it was asked for, it is dismissed: it stood on
            // the status line too, a second thing to dismiss.
            WalkMsg::ForgetFailure => {
                self.proj.walk.failed = None;
                self.forget_failure_of(crate::app::state::FailureOf::Walkthrough);
                Task::none()
            }
            WalkMsg::Open(scope) => {
                if !self.proj.walk.library.iter().any(|w| w.scope == scope) {
                    return Task::none();
                }
                self.leave_tour_failure(&scope);
                self.take_up_tour(scope)
            }
            WalkMsg::Back => {
                self.leave_tour_failure("");
                self.flush_walk_record();
                self.proj.walk.open = None;
                self.proj.walk.forget_vanished_tour();
                Task::none()
            }
            WalkMsg::ToggleMode => {
                self.walk_ui.mode = match self.walk_ui.mode {
                    WalkMode::Search => WalkMode::Walk,
                    WalkMode::Walk => WalkMode::Search,
                };
                Task::none()
            }
            WalkMsg::Goto { scope, step } => {
                // A step index belongs to the tour it was drawn from.
                if self.proj.walk.open.as_deref() != Some(scope.as_str()) {
                    return Task::none();
                }
                self.walk_to(step)
            }
            WalkMsg::Step(delta) => self.on_walkthrough_step(delta),
            WalkMsg::ClearRecord(scope) => self.clear_walk_record(scope),
            WalkMsg::InputChanged(s) => {
                self.walk_ui.input = s;
                Task::none()
            }
            WalkMsg::ResizeNarration(y) => {
                // Narration height = distance from the drag point to the window
                // bottom, clamped so neither block collapses.
                let max = (self.window_height - 160.0).max(120.0);
                self.walk_ui.narration_height = Some((self.window_height - y).clamp(90.0, max));
                Task::none()
            }
        }
    }
}
