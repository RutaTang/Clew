//! Rich content and the reading context: preparing LLM markdown for display
//! (formulas typeset, mermaid rendered to SVG, citation links), the session
//! SVG cache,
//! opening links, and keeping the side panels in step with the caret.
//!
//! Its messages, [`ContentMsg`], arrive through `App::update_content`.

use crate::app::prelude::*;
use crate::*;

impl App {
    /// The project's rel-path lookup tables (see [`CitationIndex`]), built
    /// once per file list — a project open or a rescan installs a new one,
    /// and identity is the freshness test — rather than once per use: the
    /// callers run per caret move or per watcher publication, over up to a
    /// hundred thousand files.
    pub(crate) fn fresh_citation_index(&mut self) -> Option<&CitationIndex> {
        let files = self.proj.project.as_ref()?.files.clone();
        let stale = self
            .proj
            .citation_index
            .as_ref()
            .is_none_or(|idx| !Arc::ptr_eq(&idx.files, &files));
        if stale {
            self.proj.citation_index = Some(CitationIndex::build(files));
        }
        self.proj.citation_index.as_ref()
    }

    /// Segment `content` (LLM markdown) for display: parse its markdown, have
    /// its formulas typeset, key its diagrams, load cached SVGs, and return a
    /// background task for what is not there yet. Shared by everything that
    /// shows such text: explanations, answers, the overview, notebooks.
    pub(crate) fn prepare_segments(&mut self, content: &str) -> (Vec<PreparedSeg>, Task<Message>) {
        // `path:line` citations become clickable jumps — but only for paths
        // that resolve to a real project file (an exact rel, or a bare file
        // name that is unique in the project), so type names stay code chips.
        //
        // The two lookup tables are built once per file list (a project open
        // or a rescan installs a new one) and kept: this runs on every caret
        // move that changes the explained symbol, and rebuilding two maps over
        // up to a hundred thousand files each time was pure waste.
        let content = match self.fresh_citation_index() {
            Some(idx) => richmd::linkify_citations(content, |path| idx.resolve(path)),
            None => content.to_string(),
        };
        let segments = richmd::segment(&content);
        let root = self.proj.project.as_ref().map(|p| p.root.clone());

        // Pull cached SVGs into memory; collect what still needs rendering. A
        // source the renderer already failed on this session is not tried
        // again (it shows as source; the next session retries it).
        let mut missing: Vec<richmd::Renderable> = Vec::new();
        for r in richmd::renderables(&segments) {
            if self.proj.explain.svgs.contains_key(&r.key)
                || self.proj.explain.svg_failed.contains_key(&r.key)
            {
                continue;
            }
            let cached = self
                .proj
                .derived_dir
                .as_deref()
                .and_then(|store| richmd::load_raw(store, r.key));
            if let Some(raw) = cached {
                self.insert_svg(r.key, richmd::prepare_svg(&raw));
            } else {
                missing.push(r);
            }
        }

        let formulas: Vec<crate::formula::Formula> = segments
            .iter()
            .flat_map(|s| s.formulas())
            .cloned()
            .collect();
        let typesetting = self.typeset(&formulas);

        // Prepare segments for display (parse markdown once).
        let prepared = segments
            .into_iter()
            .map(|s| match s {
                richmd::Segment::Markdown { text, .. } => {
                    PreparedSeg::Markdown(iced::widget::markdown::parse(&text).collect())
                }
                richmd::Segment::Mermaid(src) => {
                    PreparedSeg::Mermaid(richmd::mermaid_key(&src), src)
                }
                richmd::Segment::Code { lang, code } => {
                    // Same tree-sitter pipeline (and palette) as the editor;
                    // unknown languages fall back to plain monospace lines.
                    let lines = highlight::highlight_lines(&code, highlight::lang_for_fence(&lang));
                    PreparedSeg::Code(lines)
                }
            })
            .collect();

        // Render any missing diagrams in the background.
        let store = self.proj.derived_dir.clone();
        let task = match root {
            Some(_) if !missing.is_empty() => {
                self.proj.explain.svg_gen += 1;
                let generation = self.proj.explain.svg_gen;
                self.status = tr!("Rendering diagrams…").into();
                let stamp = self.stamp();
                // Kept to report the batch if its task itself fails: an empty
                // batch (`unwrap_or_default`) read as "Rendered diagrams"
                // while none were, and nothing marked them failed, so the
                // next draw ran the same renders again.
                let keys: Vec<u64> = missing.iter().map(|r| r.key).collect();
                Task::perform(
                    run_render_batch(keys, move || generate_svgs(missing, store)),
                    move |map| {
                        Message::Content(ContentMsg::SvgsGenerated {
                            stamp: stamp.clone(),
                            generation,
                            map,
                        })
                    },
                )
            }
            _ => Task::none(),
        };
        let task = match typesetting {
            Some(typesetting) => Task::batch([typesetting, task]),
            None => task,
        };
        (prepared, task)
    }

    /// Insert a prepared SVG into the session cache, building its iced handle.
    pub(crate) fn insert_svg(&mut self, key: u64, prepared: richmd::PreparedSvg) {
        self.proj.explain.svgs.insert(
            key,
            ExplainSvg {
                handle: iced::widget::svg::Handle::from_memory(prepared.svg.into_bytes()),
                width: prepared.width,
                height: prepared.height,
                full_width: prepared.full_width,
            },
        );
    }

    /// Re-color every cached mermaid SVG for the current theme. Their raw
    /// sources are theme-independent (mermaid keeps its slate palette), so
    /// reloading and re-preparing each is enough to make an already-open
    /// explanation follow a light/dark switch.
    pub(crate) fn restyle_svgs(&mut self) {
        // No store means the SVGs were only ever in memory; they keep their
        // colors until re-rendered.
        let Some(store) = self.proj.derived_dir.clone() else {
            return;
        };
        let keys: Vec<u64> = self.proj.explain.svgs.keys().copied().collect();
        for key in keys {
            if let Some(raw) = richmd::load_raw(&store, key) {
                self.insert_svg(key, richmd::prepare_svg(&raw));
            }
        }
    }

    /// Have the Mermaid files on screen drawn, those that are not; and the
    /// diagrams of the pages on screen (`mddoc::Doc::diagrams`).
    pub(crate) fn draw_mermaid(&mut self) -> Task<Message> {
        use crate::editor::data::Drawing;
        let mut wanted: Vec<(u64, Arc<String>)> = Vec::new();
        for v in self.proj.panes.iter().flatten() {
            let chart = v.shows_data().and_then(|data| data.chart());
            if let Some(Drawing::Mermaid { key, .. }) = chart.map(|chart| &chart.drawing)
                && !self.proj.explain.svgs.contains_key(key)
                && !wanted.iter().any(|(other, _)| other == key)
            {
                wanted.push((*key, v.source.clone()));
            }
            let diagrams = v.shows_page().map_or(&[][..], |doc| &doc.diagrams);
            for (key, text) in diagrams {
                if !self.proj.explain.svgs.contains_key(key)
                    && !wanted.iter().any(|(other, _)| other == key)
                {
                    wanted.push((*key, Arc::new(text.clone())));
                }
            }
        }
        let store = self.proj.derived_dir.clone();
        let mut missing = Vec::new();
        for (key, src) in wanted {
            if self.proj.explain.svg_failed.contains_key(&key) {
                self.mermaid_failed(key);
                continue;
            }
            let cached = store
                .as_deref()
                .and_then(|store| richmd::load_raw(store, key));
            if let Some(raw) = cached {
                self.insert_svg(key, richmd::prepare_svg(&raw));
            } else if self.proj.explain.svg_drawing.insert(key) {
                missing.push(richmd::Renderable {
                    key,
                    src: src.to_string(),
                });
            }
        }
        if missing.is_empty() {
            return Task::none();
        }
        let stamp = self.stamp();
        let keys: Vec<u64> = missing.iter().map(|r| r.key).collect();
        Task::perform(
            run_render_batch(keys, move || generate_svgs(missing, store)),
            move |map| {
                Message::Content(ContentMsg::SvgsGenerated {
                    stamp: stamp.clone(),
                    generation: OF_A_FILE,
                    map,
                })
            },
        )
    }

    /// What is Mermaid's under `key` could not be drawn: the files it is of
    /// are shown as their text.
    fn mermaid_failed(&mut self, key: u64) {
        use crate::editor::data::Drawing;
        for v in self.proj.panes.iter_mut().flatten() {
            let chart = v.data.as_mut().and_then(|data| data.chart.as_mut());
            if let Some(Drawing::Mermaid {
                key: of, failed, ..
            }) = chart.map(|chart| &mut chart.drawing)
                && *of == key
            {
                *failed = true;
            }
        }
    }

    pub(crate) fn on_svgs_generated(&mut self, generation: u64, batch: SvgBatch) -> Task<Message> {
        for key in batch.rendered.keys() {
            self.proj.explain.svg_drawing.remove(key);
        }
        for failure in &batch.failed {
            if self.proj.explain.svg_drawing.remove(&failure.key) {
                self.mermaid_failed(failure.key);
                self.status = tr!("Could not draw the diagram").into();
            }
        }
        // SVGs are keyed by content hash (and disk-cached), so inserting
        // is idempotent — accept them even from a superseded generation,
        // otherwise a concurrent `prepare_segments` bumping the counter
        // can strand a diagram as a perpetual placeholder.
        let rendered = batch.rendered.len();
        for (key, prepared) in batch.rendered {
            self.insert_svg(key, prepared);
        }
        // A failure is remembered (the view shows the source in its place),
        // so `prepare_segments` does not re-run a renderer that already failed
        // (or panicked) on this source every time the panel is drawn.
        let failed = batch.failed.len();
        let first_reason = batch.failed.first().map(|f| f.reason.clone());
        for failure in batch.failed {
            self.proj
                .explain
                .svg_failed
                .insert(failure.key, failure.reason);
        }
        if generation == self.proj.explain.svg_gen {
            self.status = match first_reason {
                None => tr!("Rendered diagrams").into(),
                Some(reason) if rendered == 0 => trn!(
                    "Could not render the diagram ({reason})",
                    "Could not render any of the {n} diagrams ({reason})",
                    failed,
                    reason = reason
                ),
                Some(reason) => tr!(
                    "Rendered {rendered}, {failed} failed ({reason})",
                    rendered = rendered,
                    failed = failed,
                    reason = reason
                ),
            };
        }
        Task::none()
    }

    pub(crate) fn on_open_link(&mut self, url: String) -> Task<Message> {
        // clew:<rel>[:line] — the citation scheme `linkify_citations` mints;
        // jump to that file (and line) in the editor. Provenance is NOT
        // guaranteed, see the check below.
        if let Some(target) = url.strip_prefix("clew:") {
            let Some(root) = self.proj.project.as_ref().map(|p| p.root.clone()) else {
                return Task::none();
            };
            let (rel, line) = match target.rsplit_once(':') {
                Some((p, n)) => match n.parse::<usize>() {
                    Ok(n) => (p, Some(n)),
                    Err(_) => (target, None),
                },
                None => (target, None),
            };
            // The scheme is only ever MINTED by `linkify_citations`, but nothing
            // forces a `clew:` URL to have come from there: iced's markdown
            // widget passes any link destination through verbatim, and the
            // markdown we render is untrusted — a repository README, a `///`
            // doc comment shown in the Docs tab, a prompt-injected LLM answer.
            // So `rel` is attacker data. `Path::join` DISCARDS the root when the
            // argument is absolute, so `[Setup](clew:/Users/me/.ssh/id_rsa)`
            // used to open that file in the editor under a project-looking
            // breadcrumb, from one click on innocuous link text.
            //
            // This test is purely lexical, so it holds identically for a REMOTE
            // project, where probing this machine's disk at the remote's paths
            // is itself forbidden. It rejects exactly what `linkify_citations`
            // never emits: empty, absolute, and any `.`/`..` component.
            if !clew_core::statefile::safe_rel(rel) {
                self.status = tr!("Blocked a link outside the project: {url}", url = url);
                return Task::none();
            }
            let abs = root.join(rel);
            // Local only, and only defence in depth: a repo-shipped symlinked
            // DIRECTORY component (`link/x` with `link -> /etc`) passes every
            // lexical test, and the fallback read used when clew-server isn't
            // up (`tasks::read_text_file`) has no containment check of its own.
            // A remote target must never be resolved against this filesystem,
            // so remote keeps the lexical result alone and relies on the
            // server's own `confine` in `ReadFile`. Decided from the path, and
            // the read that follows resolves it again, so a component swapped
            // in between stays open — the same residual `.clew` documents.
            if self.local_project_state() && !clew_core::fs_scan::is_inside(&root, &abs) {
                self.status = tr!(
                    "Couldn't open {file} because it's a symlink or isn't inside the project",
                    file = rel
                );
                return Task::none();
            }
            return self.open_file(abs, line, true);
        }
        // http(s): hand a validated plain URL to the OS opener — never
        // file://, javascript:, a leading '-' (flag injection), etc.
        if url.starts_with("http://") || url.starts_with("https://") {
            if let Err(e) = open_in_browser(&url) {
                self.status = e;
            }
            return Task::none();
        }
        // Otherwise treat it as a project-file reference (the overview's
        // links), e.g. `src/find.rs` or `find.rs#L20` — jump to it.
        if let Some((abs, line)) = self.resolve_project_link(&url) {
            self.proj.overview.showing = false;
            self.proj.stats.showing = false;
            self.proj.weak.showing = false;
            self.proj.arch.showing = false;
            self.proj.road.showing = false;
            self.proj.glossary.showing = false;
            // A heading of it, gone to by its name once it is open.
            let name = url
                .rsplit_once('#')
                .map(|(_, name)| name.trim().to_string());
            let name = name.filter(|name| line.is_none() && !name.is_empty());
            self.proj.heading_next = name.map(|name| (abs.clone(), name));
            return self.open_file(abs, line, true);
        }
        self.status = tr!("Couldn't resolve link: {url}", url = url);
        Task::none()
    }

    /// Resolve an overview markdown link (a project-relative path, optionally with
    /// a `#Lnn` line suffix) to an absolute file + line. Falls back to matching by
    /// file name when the exact path doesn't exist.
    pub(crate) fn resolve_project_link(&self, url: &str) -> Option<(PathBuf, Option<usize>)> {
        let project = self.proj.project.as_ref()?;
        let (path_part, frag) = match url.rsplit_once('#') {
            Some((p, frag)) => (p.trim(), Some(frag.trim())),
            None => (url.trim(), None),
        };
        // The link text comes from an LLM answer or the repository's own
        // markdown, so it is untrusted: `../../etc/passwd` must not resolve,
        // and for a REMOTE project nothing here may probe this machine's disk
        // at the remote's paths.
        let path_part = path_part.trim_start_matches("./");
        if path_part.is_empty() || !clew_core::statefile::safe_rel(path_part) {
            return None;
        }
        let candidate = project.root.join(path_part);
        // Match against the project's own file list first — that works
        // identically for a local and a remote project. A disk probe is only
        // meaningful, and only allowed, for a local one.
        let listed = project.files.iter().any(|f| f.abs == candidate);
        // On disk, a file that really is the project's: `is_file` followed a
        // linked directory on the way out of it, as the `clew:` branch of
        // `on_open_link` knows.
        let on_disk = || clew_core::fs_scan::is_inside(&project.root, &candidate);
        // A page named without its extension, or a folder by its README:
        // as the Import Graph reads the link (`Resolver::resolve_markdown`).
        let named = || {
            clew_core::markdown::files_named(&candidate)
                .into_iter()
                .skip(1)
                .find(|named| project.files.iter().any(|f| &f.abs == named))
        };
        let abs = if listed {
            candidate
        } else if let Some(named) = named() {
            named
        } else if self.local_project_state() && on_disk() {
            candidate
        } else {
            let base = std::path::Path::new(path_part).file_name()?;
            project
                .files
                .iter()
                .find(|f| f.abs.file_name() == Some(base))?
                .abs
                .clone()
        };
        // The fragment is a line number (`L68` / `68`), or a symbol name we
        // resolve to its line against the file's index (`#recompute`).
        let line = frag.and_then(|f| {
            f.trim_start_matches(['L', 'l'])
                .parse::<usize>()
                .ok()
                .or_else(|| {
                    self.proj
                        .symbol_index_by_file
                        .get(&abs)
                        .and_then(|syms| syms.iter().find(|s| s.name == f).map(|s| s.line))
                })
        });
        Some((abs, line))
    }

    /// Point the explanation panel at the function/file under the caret. No-op if
    /// it already shows that target (so moving within one function is free).
    /// `extra` is the caller's own task (e.g. a scroll), run alongside.
    pub(crate) fn follow_caret(&mut self, extra: Task<Message>) -> Task<Message> {
        let Some(target) = self.cursor_target() else {
            return extra;
        };
        if self.proj.explain.view.as_ref() == Some(&target) {
            return extra;
        }
        Task::batch([extra, self.show_explanation(target)])
    }

    /// Follow the reading cursor: keep the context panel showing the function
    /// or type (or, between them, the file) the caret is in. A cheap no-op when the
    /// panel is closed or the enclosing symbol hasn't changed, so it is safe to
    /// call on every caret move. Never opens the panel on its own — that stays a
    /// deliberate act (toggle, or Cmd+click to explain).
    pub(crate) fn sync_reading_context(&mut self) -> Task<Message> {
        // The peek Show Info opened is of the caret's word: the caret gone
        // from it, the peek goes too — it stood over the code, of a word
        // the caret had left.
        let left = self.proj.hover_keyed == Some(self.proj.hover_gen)
            && self.proj.hover.as_ref().is_some_and(|h| {
                self.active_viewer().and_then(|v| v.caret) != Some((h.line, h.col))
            });
        if left {
            self.invalidate_hover();
        }
        if !self.show_right_panel || self.proj.split {
            return Task::none();
        }
        let Some(target) = self.cursor_target() else {
            return Task::none();
        };
        if self.proj.explain.view.as_ref() == Some(&target) {
            return Task::none();
        }
        let show = self.show_explanation(target);
        Task::batch([show, self.outline_scroll_task()])
    }

    /// What the caret is in that a document's text refers to and that says
    /// nothing by itself — a figure, a table, a formula, a cited work
    /// ([`clew_core::passages::is_item`]): the margin's Calls is of it.
    pub(crate) fn caret_item_node(&self) -> Option<explain::Node> {
        let v = self.active_viewer()?;
        let line1 = v.caret?.0 + 1;
        let item = v
            .symbols
            .iter()
            .filter(|s| clew_core::passages::is_item(&s.kind))
            .filter(|s| s.line <= line1 && line1 <= s.end_line)
            .min_by_key(|s| s.end_line.saturating_sub(s.line))?;
        Some(explain::Node::Function {
            file: v.abs.clone(),
            name: item.name.clone(),
            ordinal: outline::fn_ordinal(&v.symbols, item),
        })
    }

    /// What Time Travel's way through the commits of what the caret is in
    /// is named, in English.
    pub(crate) fn travel_scope_name(&self) -> &'static str {
        let document = self
            .active_viewer()
            .is_some_and(|v| highlight::is_document(&v.abs));
        if document {
            tr_noop!("Travel Section")
        } else {
            tr_noop!("Travel Function")
        }
    }

    /// The function the caret of the code on screen is in: the innermost
    /// function, method or theorem whose lines hold it.
    pub(crate) fn caret_fn_node(&self) -> Option<explain::Node> {
        let v = self.active_viewer()?;
        let (line0, _) = v.caret?;
        let line1 = line0 + 1;
        v.symbols
            .iter()
            .filter(|s| outline::is_callable(&s.kind) && !clew_core::passages::is_item(&s.kind))
            .filter(|s| s.line <= line1 && line1 <= s.end_line)
            .min_by_key(|s| s.end_line.saturating_sub(s.line))
            .map(|s| explain::Node::Function {
                file: v.abs.clone(),
                name: s.name.clone(),
                ordinal: outline::fn_ordinal(&v.symbols, s),
            })
    }

    /// Scroll the outline so the caret's current symbol is in view (approximate —
    /// row heights are estimated — which is enough to bring it on screen). A no-op
    /// unless the caret is inside a function or type shown in the outline.
    pub(crate) fn outline_scroll_task(&self) -> Task<Message> {
        let Some(v) = self.active_viewer() else {
            return Task::none();
        };
        let (name, explained) = match &self.proj.explain.view {
            Some(explain::Node::Function {
                file,
                name,
                ordinal,
            }) if *file == v.abs => (name, explain::As::Function(*ordinal)),
            Some(explain::Node::Type {
                file,
                name,
                ordinal,
            }) if *file == v.abs => (name, explain::As::Type(*ordinal)),
            _ => return Task::none(),
        };
        let Some(y) = self.outline_offset(v, name, explained) else {
            return Task::none();
        };
        let y = (y - 48.0).max(0.0); // keep a little context above the symbol
        operation::scroll_to(ui::outline_scroll_id(), AbsoluteOffset { x: 0.0, y })
    }

    /// The blocks heading the items of `v`'s outline — a Rust file's `impl`
    /// blocks, a Haskell file's instances — read once per text of it.
    pub(crate) fn outline_groups(&self, v: &Viewer) -> Arc<Vec<clew_core::outline::ImplBlock>> {
        let read: fn(&str) -> Vec<clew_core::outline::ImplBlock> = match v.lang_key {
            Some("rust") => clew_core::outline::rust_impl_blocks,
            Some("rattle") => clew_core::outline::rattle_impl_blocks,
            Some("haskell") => clew_core::outline::haskell_instance_blocks,
            _ => return Arc::default(),
        };
        self.proj
            .view_memo
            .outline_groups
            .get_or((v.abs.clone(), Arc::clone(&v.source)), || read(&v.source))
    }

    /// Where the function or type `name` (which of the name, `wanted` says)
    /// starts in `v`'s outline, estimated from its rows' lines as
    /// `ui::outline_content` lays them out: a label line, and a summary line
    /// where the symbol has a real one; an `impl` block's heading a label
    /// line.
    pub(crate) fn outline_offset(
        &self,
        v: &Viewer,
        name: &str,
        wanted: explain::As,
    ) -> Option<f32> {
        let mut y = 0.0f32;
        let mut found = false;
        // One pass for what every symbol is explained as: `fn_ordinal` per
        // symbol inside this loop scanned the whole list per symbol —
        // quadratic, on every caret move.
        let explained = explain::explained_as(&v.abs, &v.symbols);
        let groups = self.outline_groups(v);
        for entry in outline_entries(&v.symbols, &groups) {
            let OutlineEntry::Symbol { index, .. } = entry else {
                y += OUTLINE_LINE_H;
                continue;
            };
            let (s, explained) = (&v.symbols[index], explained[index]);
            if explained == Some(wanted) && s.name == name {
                found = true;
                break;
            }
            // Mirror ui::outline_content's row layout: a row, taller where
            // the symbol — a function, a method or a type — has a summary
            // said under its name. (Counted for functions alone, and 14 for
            // a line drawn taller, the row followed drifted off the caret's
            // by a little more per explained symbol above it.)
            let node = explained.map(|explained| explained.node(&v.abs, &s.name));
            let has_summary = node.is_some_and(|node| {
                self.proj
                    .explain
                    .cache
                    .get(&node)
                    .is_some_and(|c| !explain::is_error_summary(&c.summary))
            });
            y += ui::outline_row_h(has_summary);
        }
        found.then_some(y)
    }
}

/// An outline row's label line: a tree row's height, as the Files,
/// Calls and Imports trees' rows are (`ui::sidebar::TREE_ROW_H`).
const OUTLINE_LINE_H: f32 = 28.0;

/// One row of a file's outline: a symbol, or the `impl` block heading the
/// items in it — each with how deep it sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OutlineEntry {
    /// `groups[group]`.
    Group { group: usize, depth: usize },
    /// `symbols[index]`.
    Symbol { index: usize, depth: usize },
}

/// Whether one of `kind` is in a `holder` written before it on the same
/// line, which is all of that one: `type Point = { x: number; y: number }`.
/// The lines of the two, which tell it otherwise, are the same.
fn is_in_on_one_line(kind: &str, holder: &str) -> bool {
    match holder {
        "variant" => matches!(kind, "field" | "property"),
        "rule" => kind == "variable",
        "class" | "struct" | "interface" | "trait" | "enum" | "type" | "union" => matches!(
            kind,
            "field" | "property" | "method" | "constant" | "variant"
        ),
        _ => false,
    }
}

/// A file's outline rows in order: its `symbols` (in the order they are
/// written), and each of the `groups` before the first item in it; each row
/// as deep as the symbols and blocks that hold it — a method under its class
/// or its `impl`, a module's items under the module, a nested function under
/// its function. A notebook's cells and headings hold nothing.
pub(crate) fn outline_entries(
    symbols: &[Symbol],
    groups: &[clew_core::outline::ImplBlock],
) -> Vec<OutlineEntry> {
    let mut out = Vec::with_capacity(symbols.len() + groups.len());
    // What holds the row being placed, innermost last: the last line of
    // each, and what it is where that is its first too.
    let mut open: Vec<(usize, Option<&str>)> = Vec::new();
    let mut place = |line: usize, end: usize, kind| -> usize {
        while open.last().is_some_and(|&(last, one_line)| {
            last < line || one_line.is_some_and(|holder| !is_in_on_one_line(kind, holder))
        }) {
            open.pop();
        }
        let depth = open.len();
        if !matches!(kind, "cell" | "section") {
            open.push((end, (end <= line).then_some(kind)));
        }
        depth
    };
    let mut next = 0;
    for (index, s) in symbols.iter().enumerate() {
        while let Some(g) = groups.get(next).filter(|g| g.line <= s.line) {
            let depth = place(g.line, g.end_line, "");
            out.push(OutlineEntry::Group { group: next, depth });
            next += 1;
        }
        let depth = place(s.line, s.end_line, &s.kind);
        out.push(OutlineEntry::Symbol { index, depth });
    }
    for (group, g) in groups.iter().enumerate().skip(next) {
        let depth = place(g.line, g.end_line, "");
        out.push(OutlineEntry::Group { group, depth });
    }
    out
}

/// The generation of a batch drawn for a file and no explanation: nothing is
/// said of it once it is drawn.
const OF_A_FILE: u64 = u64::MAX;

impl App {
    /// Handle a [`ContentMsg`]: this feature's share of what `dispatch` routes
    /// (after its one ownership check and the menu bookkeeping).
    pub(crate) fn update_content(&mut self, message: ContentMsg) -> Task<Message> {
        match message {
            ContentMsg::SvgsGenerated {
                generation, map, ..
            } => self.on_svgs_generated(generation, map),
            ContentMsg::FormulasDrawn { pieces } => {
                self.on_formulas_drawn(pieces);
                Task::none()
            }
            ContentMsg::OpenLink(url) => self.on_open_link(url),
            ContentMsg::WebPicture { url, picture } => {
                self.web_pictures.insert(url, picture);
                Task::none()
            }
            ContentMsg::Copy(words) => {
                let n = words.lines().count();
                self.status = trn!("Copied 1 line", "Copied {n} lines", n);
                iced::clipboard::write(words)
            }
        }
    }
}

/// The file at `rel` — a project path written with '/', as the tree
/// writes it — under `root`, joined part by part: on Windows `root.join`
/// kept the slashes ("C:\\proj\\src/app/main.rs"), which Explorer's
/// `/select` does not read.
pub(crate) fn rel_abs(root: &std::path::Path, rel: &str) -> std::path::PathBuf {
    rel.split('/')
        .filter(|part| !part.is_empty())
        .fold(root.to_path_buf(), |path, part| path.join(part))
}

/// `path` as people write it: without Windows' `\\?\` long-path prefix,
/// which a canonical path carries and Explorer does not read.
pub(crate) fn plain_path(path: &std::path::Path) -> String {
    let shown = path.display().to_string();
    if let Some(share) = shown.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{share}")
    } else if let Some(local) = shown.strip_prefix(r"\\?\") {
        local.to_string()
    } else {
        shown
    }
}

/// Show `path` in the system's file manager: selected in its folder where
/// the manager can (Finder, Explorer), else its folder opened. On this
/// computer only — a remote project's files are not here.
pub(crate) fn reveal_in_file_manager(path: &std::path::Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let mut open = {
        let mut open = clew_core::spawn::command("/usr/bin/open");
        open.arg("-R").arg(path);
        open
    };
    #[cfg(windows)]
    let mut open = {
        let program = clew_core::linerpc::resolve_program("explorer").ok_or_else(|| {
            tr!(
                "Couldn't show it because {program} wasn't found",
                program = "explorer"
            )
        })?;
        let mut open = clew_core::spawn::command(program);
        // Explorer reads `/select,"…"` itself: std's quoting of the whole
        // argument would hide a path with a space from it.
        std::os::windows::process::CommandExt::raw_arg(
            &mut open,
            format!("/select,\"{}\"", plain_path(path)),
        );
        open
    };
    #[cfg(not(any(target_os = "macos", windows)))]
    let mut open = {
        // The folder it is in: Linux's file managers have no common way
        // to select a file.
        let folder = if path.is_dir() {
            path
        } else {
            path.parent().unwrap_or(path)
        };
        let program = clew_core::linerpc::resolve_program("xdg-open").ok_or_else(|| {
            tr!(
                "Couldn't show it because {program} wasn't found",
                program = "xdg-open"
            )
        })?;
        let mut open = clew_core::spawn::command(program);
        open.arg(folder);
        open
    };
    open.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    spawn_reaped(open)
        .map(|_| ())
        .map_err(|e| tr!("Couldn't show it: {error}", error = e))
}

/// The kinds of file whose opening starts something rather than shows it,
/// whatever their permissions: a program, an installer, a launcher, a
/// script its system runs on a double-click.
const STARTS_SOMETHING: &[&str] = &[
    // macOS
    "command",
    "tool",
    "terminal",
    "app",
    "jar",
    "pkg",
    "mpkg",
    "dmg",
    "workflow",
    "action",
    "shortcut",
    "prefpane",
    "mobileconfig",
    "osax",
    "inetloc",
    "fileloc",
    "webloc",
    // Windows
    "exe",
    "com",
    "bat",
    "cmd",
    "msi",
    "msp",
    "msix",
    "appx",
    "scr",
    "pif",
    "lnk",
    "url",
    "vbs",
    "vbe",
    "jse",
    "wsf",
    "wsh",
    "hta",
    "reg",
    "cpl",
    "application",
    // Linux
    "desktop",
    "appimage",
    "run",
    "deb",
    "rpm",
];

/// Whether the system may be asked to open `path` in the application it
/// keeps for its kind. Not what opening would run: a project read here is
/// someone else's code, and reading it must not start it. So not a kind
/// that starts something ([`STARTS_SOMETHING`]), and not a file that may be
/// run — one with an execute bit goes to the terminal where its name says
/// no more of it — unless its name says it is a picture or a PDF. Nor a
/// link, which is opened as what it points to, nor a folder.
pub(crate) fn opens_in_its_app(path: &std::path::Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    let starts = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| STARTS_SOMETHING.contains(&e.to_ascii_lowercase().as_str()));
    if starts {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o111 != 0 {
            return clew_core::filekind::by_name(path).is_some();
        }
    }
    true
}

/// The system's opener, asked for `path`: what [`open_in_default_app`]
/// starts.
pub(crate) fn default_app_command(path: &std::path::Path) -> Result<std::process::Command, String> {
    #[cfg(target_os = "macos")]
    let program = std::path::PathBuf::from("/usr/bin/open");
    #[cfg(not(target_os = "macos"))]
    let program = {
        // Explorer opens a file it is given in the application for it.
        let name = if cfg!(windows) {
            "explorer"
        } else {
            "xdg-open"
        };
        clew_core::linerpc::resolve_program(name).ok_or_else(|| {
            tr!(
                "Couldn't open it because {program} wasn't found",
                program = name
            )
        })?
    };
    let mut open = clew_core::spawn::command(program);
    open.arg(path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    Ok(open)
}

/// Open `path` in the application the system keeps for its kind — a PDF in
/// its reader, a spreadsheet in its own program. Only what
/// [`opens_in_its_app`] lets through, looked at again here: the file may
/// have changed since the control that asks was drawn. On this computer
/// only — a remote project's files are not here.
pub(crate) fn open_in_default_app(path: &std::path::Path) -> Result<(), String> {
    if !opens_in_its_app(path) {
        return Err(tr!("Clew won't open this file because opening it could run it").to_string());
    }
    spawn_reaped(default_app_command(path)?)
        .map(|_| ())
        .map_err(|e| tr!("Couldn't open it: {error}", error = e))
}

/// Hand a plain http(s) URL to the system's opener — never `file://`,
/// `javascript:`, a leading `-` (flag injection), an embedded line break.
pub(crate) fn open_in_browser(url: &str) -> Result<(), String> {
    let plain = (url.starts_with("http://") || url.starts_with("https://"))
        && !url.contains(['\n', '\r', '\0'])
        && url.len() < 8192;
    if !plain {
        return Err(tr!("Clew won't open this link: {url}", url = url));
    }
    // By absolute path where the system ships one, and else found on the
    // absolute directories of PATH: a bare name is resolved through PATH,
    // whose relative entries name the directory clew was started in (a
    // project's, perhaps).
    let opener = if cfg!(target_os = "macos") {
        std::path::PathBuf::from("/usr/bin/open")
    } else {
        let name = if cfg!(target_os = "windows") {
            "explorer"
        } else {
            "xdg-open"
        };
        clew_core::linerpc::resolve_program(name).ok_or_else(|| {
            tr!(
                "Couldn't open the link because {program} wasn't found",
                program = name
            )
        })?
    };
    // The opener not starting is a failure to report, not a no-op: the click
    // otherwise looks broken with no explanation.
    let mut open = clew_core::spawn::command(opener);
    open.arg(url).stdin(std::process::Stdio::null());
    spawn_reaped(open)
        .map(|_| ())
        .map_err(|e| tr!("Couldn't open the link: {error}", error = e))
}

/// Start `cmd` without waiting for it, and reap it when it exits (on a
/// thread of its own), returning its pid. A child that is spawned and dropped
/// is never waited for, and every link click left an exited `open` behind as
/// a zombie for the rest of the session.
pub(crate) fn spawn_reaped(mut cmd: std::process::Command) -> std::io::Result<u32> {
    let mut child = cmd.spawn()?;
    let pid = child.id();
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(pid)
}

/// Run a render batch on the blocking pool. When the batch's task itself fails
/// (it panicked), EVERY item it was rendering is reported failed, with why —
/// `keys` are those items. An empty batch in its place read as "Rendered
/// diagrams" while none were, and nothing marked them failed, so the next
/// draw ran the same renders again.
pub(crate) async fn run_render_batch(
    keys: Vec<u64>,
    render: impl FnOnce() -> SvgBatch + Send + 'static,
) -> SvgBatch {
    tokio::task::spawn_blocking(render)
        .await
        .unwrap_or_else(|e| SvgBatch {
            rendered: HashMap::new(),
            failed: keys
                .into_iter()
                .map(|key| SvgFailure {
                    key,
                    reason: tr!("the render task failed: {error}", error = e),
                })
                .collect(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A19: a program started for a link click is reaped once it exits, not
    /// left a zombie: its pid stops naming a process at all.
    #[cfg(unix)]
    #[test]
    fn a_started_opener_is_reaped_when_it_exits() {
        let pid = spawn_reaped(std::process::Command::new("/usr/bin/true")).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        // SAFETY: kill(2) with signal 0 only checks that the pid exists.
        while unsafe { libc::kill(pid as libc::pid_t, 0) } == 0 {
            assert!(
                std::time::Instant::now() < deadline,
                "the exited opener is still a process: a zombie nobody reaps"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    /// B-findings #8, through the real mapping: a render task that panics
    /// comes back as a batch in which every item it was rendering failed —
    /// saying so — not as an empty batch that reads as success.
    #[tokio::test]
    async fn a_render_task_that_panics_fails_every_item_it_held() {
        let batch = run_render_batch(vec![3, 5], || panic!("the renderer crashed")).await;
        assert!(batch.rendered.is_empty());
        let failed: Vec<(u64, bool)> = batch
            .failed
            .iter()
            .map(|f| (f.key, f.reason.starts_with("the render task failed")))
            .collect();
        assert_eq!(failed, [(3, true), (5, true)]);

        // A batch that ran is passed through as it came.
        let fine = run_render_batch(vec![7], SvgBatch::default).await;
        assert!(fine.rendered.is_empty() && fine.failed.is_empty());
    }
}

#[cfg(test)]
mod path_tests {
    use super::{plain_path, rel_abs};
    use std::path::Path;

    /// A canonical Windows path is shown as people write it; any other
    /// path as it is.
    #[test]
    fn a_long_path_prefix_is_not_shown() {
        assert_eq!(plain_path(Path::new(r"\\?\C:\proj\a.rs")), r"C:\proj\a.rs");
        assert_eq!(
            plain_path(Path::new(r"\\?\UNC\server\share\a.rs")),
            r"\\server\share\a.rs"
        );
        assert_eq!(plain_path(Path::new("/home/ada/a.rs")), "/home/ada/a.rs");
    }

    /// A tree path is joined part by part under the root: no slash of its
    /// own survives on Windows, and an empty part adds nothing.
    #[test]
    fn a_tree_path_is_joined_part_by_part() {
        let root = Path::new("/proj");
        assert_eq!(
            rel_abs(root, "src/app/main.rs"),
            root.join("src").join("app").join("main.rs")
        );
        assert_eq!(rel_abs(root, "README.md"), root.join("README.md"));
        // Pinned on every OS, not only where `\` is the separator: joined
        // whole, a path with a slash before it left the root behind, and
        // one with two together kept them.
        assert_eq!(
            rel_abs(root, "/etc/passwd"),
            root.join("etc").join("passwd")
        );
        assert_eq!(
            rel_abs(root, "src//app/main.rs").display().to_string(),
            root.join("src")
                .join("app")
                .join("main.rs")
                .display()
                .to_string()
        );
        #[cfg(windows)]
        assert_eq!(
            rel_abs(Path::new(r"C:\proj"), "src/app/main.rs")
                .display()
                .to_string(),
            r"C:\proj\src\app\main.rs"
        );
    }
}

#[cfg(test)]
mod outline_rows_tests {
    use super::*;

    fn symbol(name: &str, kind: &str, line: usize, end_line: usize) -> Symbol {
        Symbol {
            name: name.into(),
            kind: kind.into(),
            line,
            end_line,
        }
    }

    /// Each row as deep as what holds it — a class's methods, a function's
    /// nested function, an impl block's items — and back out after it; an
    /// impl block before its first item, an empty one in its place, one
    /// after the last symbol at the end; a notebook's cells and headings
    /// hold nothing.
    #[test]
    fn outline_rows_sit_as_deep_as_what_holds_them() {
        use OutlineEntry::{Group, Symbol as S};
        let symbols = [
            symbol("Cart", "class", 1, 8),
            symbol("add", "method", 2, 5),
            symbol("check", "function", 3, 4),
            symbol("total", "method", 6, 8),
            symbol("free", "function", 10, 11),
            symbol("new", "method", 14, 14),
        ];
        let block = |line, end_line| clew_core::outline::ImplBlock {
            line,
            end_line,
            label: "impl Cart".into(),
            kind: "implementation",
        };
        let groups = [block(12, 12), block(13, 15), block(20, 20)];
        assert_eq!(
            outline_entries(&symbols, &groups),
            [
                S { index: 0, depth: 0 },
                S { index: 1, depth: 1 },
                S { index: 2, depth: 2 },
                S { index: 3, depth: 1 },
                S { index: 4, depth: 0 },
                Group { group: 0, depth: 0 },
                Group { group: 1, depth: 0 },
                S { index: 5, depth: 1 },
                Group { group: 2, depth: 0 },
            ]
        );
        let cells = [
            symbol("Setup", "section", 1, 9),
            symbol("cell 1", "cell", 2, 4),
        ];
        assert_eq!(
            outline_entries(&cells, &[]),
            [S { index: 0, depth: 0 }, S { index: 1, depth: 0 }]
        );
    }

    /// A type on one line says by no line of its what is in it: that is told
    /// by what may be in what. Nothing else is in a thing of one line.
    #[test]
    fn what_a_one_line_type_holds_is_under_it() {
        let depths = |symbols: &[clew_protocol::Symbol]| -> Vec<usize> {
            let depth = |entry| match entry {
                OutlineEntry::Symbol { depth, .. } | OutlineEntry::Group { depth, .. } => depth,
            };
            let entries = outline_entries(symbols, &[]);
            entries.into_iter().map(depth).collect()
        };
        // `enum Message {`, `Open { pane: usize, at: usize },`, `Close,`.
        let message = [
            symbol("Message", "enum", 1, 5),
            symbol("Open", "variant", 2, 2),
            symbol("pane", "field", 2, 2),
            symbol("at", "field", 2, 2),
            symbol("Close", "variant", 3, 3),
            symbol("LIMIT", "constant", 7, 7),
        ];
        assert_eq!(depths(&message), [0, 1, 2, 2, 1, 0]);
        // `enum Kind { A, B }`, `struct Point { x: f32 } struct Id(u64);`,
        // and `a { --x: 1 } b { --y: 2 }`.
        let one_line = [
            symbol("Kind", "enum", 1, 1),
            symbol("A", "constant", 1, 1),
            symbol("B", "constant", 1, 1),
            symbol("Point", "struct", 2, 2),
            symbol("x", "field", 2, 2),
            symbol("Id", "struct", 2, 2),
            symbol("a", "rule", 3, 3),
            symbol("--x", "variable", 3, 3),
            symbol("b", "rule", 3, 3),
            symbol("--y", "variable", 3, 3),
        ];
        assert_eq!(depths(&one_line), [0, 1, 1, 0, 1, 0, 0, 1, 0, 1]);
        // `let a = 1, b = 2;`, and a function after a type.
        let beside = [
            symbol("a", "variable", 1, 1),
            symbol("b", "variable", 1, 1),
            symbol("Row", "type", 2, 2),
            symbol("read", "function", 2, 4),
            symbol("row", "constant", 3, 3),
        ];
        assert_eq!(depths(&beside), [0, 0, 0, 0, 1]);
    }
}
