//! The two project "homes": the architecture overview (generation, freshness,
//! the architecture diagram) and the code statistics.
//!
//! Its messages, [`OverviewMsg`], arrive through `App::update_overview`.

use crate::app::prelude::*;
use crate::*;

/// The "this is not a real registry revision" stamp for `stats.rev`. The same
/// value `on_scan_done` writes on project load to force one recompute: the
/// freshness test is `stats.rev == registry.revision()`, and the revision
/// counter starts at 0 and only climbs, so this can never look fresh.
pub(crate) const STATS_REV_STALE: u64 = u64::MAX;

/// How many entry points the overview prompt names (mains first, then
/// routes, commands and handlers); the rest are counted, not listed.
pub(crate) const ENTRY_POINTS_SHOWN: usize = 48;

/// A document the overview reads: its path and its opening.
type Document = (String, String);

impl App {
    /// Whether the overview's inputs changed since it was generated, so a chained
    /// refresh regenerates it only when the result would actually differ (an
    /// overview pass is a full LLM call, unlike the incremental explain/index).
    pub(crate) fn overview_inputs_changed(&self) -> bool {
        let hash =
            incremental::content_hash(overview::prompt(&self.gather_overview_inputs()).as_bytes());
        self.proj.overview.prompt_hash != Some(hash)
    }

    /// Show `overview`: its prose prepared under its headings, its
    /// walkthroughs where the walkthroughs' library has them.
    pub(crate) fn install_overview(
        &mut self,
        overview: crate::overview::Overview,
    ) -> Task<Message> {
        let (what, a) = self.prepare_segments(&overview.what);
        let (why, b) = self.prepare_segments(&overview.why);
        let (how, c) = self.prepare_segments(&overview.how);
        self.proj.overview.prose = crate::app::state::OverviewProse { what, why, how };
        self.proj.overview.content = Some(Arc::new(overview));
        self.proj.overview.outdated = false;
        Task::batch([a, b, c])
    }

    /// The project's architecture, read from its files, its import graph,
    /// its manifests and doc comments (a local project's: a remote one's
    /// files are not here to read) and the AI's summaries of its folders;
    /// `None` with no project open.
    pub(crate) fn compute_architecture(&self) -> Option<crate::architecture::Architecture> {
        let project = self.proj.project.as_ref()?;
        let root = project.root.clone();
        let graph = &self.proj.import_graph;
        let rel_of = |p: &Path| {
            p.strip_prefix(&root)
                .ok()
                .map(|r| r.to_string_lossy().replace('\\', "/"))
        };
        let mut imports: Vec<(String, String)> = Vec::new();
        let mut externals: Vec<(String, String)> = Vec::new();
        for f in project.files.iter() {
            for e in graph.imports(&f.abs) {
                if !e.kind.is_dependency() {
                    continue;
                }
                match &e.target {
                    imports::Target::Internal(to) => {
                        if let Some(to) = rel_of(to) {
                            imports.push((f.rel.clone(), to));
                        }
                    }
                    imports::Target::External(name) => {
                        externals.push((f.rel.clone(), name.clone()))
                    }
                    imports::Target::Unresolved(_) => {}
                }
            }
        }
        let summaries = self
            .proj
            .explain
            .cache
            .iter()
            .filter_map(|(node, cached)| match node {
                explain::Node::Folder(p) => rel_of(p).map(|rel| (rel, cached.summary.clone())),
                _ => None,
            })
            .collect();
        let mains = self
            .proj
            .symbol_index_by_file
            .values()
            .flat_map(|syms| syms.iter())
            .filter(|s| s.entry == Some(index::EntryKind::Main))
            .map(|s| s.rel.clone())
            .collect();
        let local = !self.connection.is_remote();
        let read = |rel: &str| -> Option<String> {
            local
                .then(|| {
                    clew_core::fs_scan::read_confined_capped(&root, &root.join(rel), 256 * 1024)
                })
                .flatten()
        };
        let files: Vec<&str> = project.files.iter().map(|f| f.rel.as_str()).collect();
        let mut arch = crate::architecture::read(&crate::architecture::Inputs {
            files: files.clone(),
            imports,
            externals,
            read: &read,
            summaries,
            mains,
        });
        crate::architecture::name_calls(&mut arch, &files, &self.architecture_calls(&root));
        Some(arch)
    }

    /// The project's calls as the architecture names its links by: (the
    /// caller's file, the callee's, the callee as Go to Symbol names it —
    /// `Router::push`), each call once; none until the call graph is built.
    fn architecture_calls(&self, root: &Path) -> Vec<(String, String, String)> {
        let calls = &self.proj.project_calls;
        if !calls.built || calls.graph.is_empty() {
            return Vec::new();
        }
        let graph = &calls.graph;
        let shown: HashMap<(&Path, usize), String> = self
            .proj
            .symbol_index_by_file
            .values()
            .flat_map(|syms| syms.iter())
            .map(|s| ((s.abs.as_path(), s.line), s.shown_name()))
            .collect();
        let rel = |p: &Path| {
            p.strip_prefix(root)
                .ok()
                .map(|r| r.to_string_lossy().replace('\\', "/"))
        };
        let mut out = Vec::new();
        for caller in 0..graph.node_count() {
            let from = graph.node(caller);
            let Some(from_rel) = rel(&from.file) else {
                continue;
            };
            for &callee in graph.callees_of(caller) {
                let to = graph.node(callee);
                if to.file == from.file {
                    continue;
                }
                let Some(to_rel) = rel(&to.file) else {
                    continue;
                };
                let name = shown
                    .get(&(to.file.as_path(), to.line))
                    .cloned()
                    .unwrap_or_else(|| to.name.clone());
                out.push((from_rel.clone(), to_rel, name));
            }
        }
        out
    }

    /// Read the architecture anew — the import graph resolved, the overview
    /// written — while the overview is shown; else let it go, to be read
    /// on Show: it reads manifests and doc comments, which a project being
    /// edited need not pay for at every save while nobody looks.
    pub(crate) fn refresh_architecture(&mut self) {
        if self.proj.overview.showing {
            self.set_architecture();
        } else if self.proj.overview.architecture.take().is_some() {
            self.proj.overview.arch_rev = ui::next_layout_rev();
        }
    }

    /// Zoom the architecture diagram to `zoom`, within its bounds, about the
    /// point `about` on its frame (`None`: its middle).
    pub(crate) fn zoom_architecture(&mut self, zoom: f32, about: Option<iced::Point>) {
        if !zoom.is_finite() {
            return;
        }
        self.proj.overview.arch_zoom = crate::app::state::ArchZoom {
            zoom: zoom.clamp(ui::ARCH_MIN_ZOOM, ui::ARCH_MAX_ZOOM),
            about,
        };
    }

    /// Whether the zoom keys zoom the architecture diagram: the overview is
    /// shown, with a diagram on it.
    pub(crate) fn zooms_architecture(&self) -> bool {
        self.proj.overview.showing
            && self
                .proj
                .overview
                .architecture
                .as_ref()
                .is_some_and(|a| !a.components.is_empty())
    }

    /// Read the overview's architecture.
    pub(crate) fn set_architecture(&mut self) {
        self.proj.overview.architecture = self.compute_architecture().map(Arc::new);
        self.proj.overview.arch_rev = ui::next_layout_rev();
    }

    /// Assemble the overview prompt inputs from clew's existing artifacts:
    /// folder/file summaries (the explanation cache), entry points and key types
    /// (the symbol index), and a computed module-dependency diagram (imports).
    pub(crate) fn gather_overview_inputs(&self) -> overview::Inputs {
        let root = self
            .proj
            .project
            .as_ref()
            .map(|p| p.root.clone())
            .unwrap_or_default();
        let project_name = root
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("project")
            .to_string();

        // Structure: folders then files, each with its summary (rel paths so the
        // model can link them).
        let mut folders: Vec<(String, String)> = Vec::new();
        let mut files: Vec<(String, String)> = Vec::new();
        for (node, cached) in &self.proj.explain.cache {
            match node {
                explain::Node::Folder(p) => folders.push((self.rel_of(p), cached.summary.clone())),
                explain::Node::File(p) => files.push((self.rel_of(p), cached.summary.clone())),
                explain::Node::Function { .. } => {}
            }
        }
        folders.sort();
        files.sort();
        let mut structure = String::new();
        for (rel, sum) in &folders {
            structure.push_str(&format!("📁 {rel} — {sum}\n"));
        }
        if !folders.is_empty() {
            structure.push('\n');
        }
        for (rel, sum) in &files {
            structure.push_str(&format!("{rel} — {sum}\n"));
        }

        // Entry points: every function the index classifies as one — mains
        // first, then routes, commands and handlers (see
        // `clew_core::outline::entry_kind`) — capped, so a service with
        // hundreds of routes does not turn the prompt into its route table;
        // the cap says how many it left out.
        let mut entries: Vec<(index::EntryKind, &str, &str)> = self
            .proj
            .symbol_index_by_file
            .values()
            .flat_map(|syms| syms.iter())
            .filter_map(|s| s.entry.map(|kind| (kind, s.rel.as_str(), s.name.as_str())))
            .collect();
        entries.sort();
        entries.dedup();
        let mut entry_points: Vec<String> = entries
            .iter()
            .take(ENTRY_POINTS_SHOWN)
            .map(|(kind, rel, name)| match kind {
                index::EntryKind::Main => format!("`fn main` in {rel}"),
                kind => format!("{} `{name}` in {rel}", kind.label()),
            })
            .collect();
        if entries.len() > ENTRY_POINTS_SHOWN {
            entry_points.push(format!("… and {} more", entries.len() - ENTRY_POINTS_SHOWN));
        }

        // Key types: struct/enum/class/trait symbols (capped, deterministic).
        let mut all_types: Vec<&SymbolEntry> = self
            .proj
            .symbol_index_by_file
            .values()
            .flat_map(|syms| syms.iter())
            .filter(|s| {
                matches!(
                    s.kind.as_str(),
                    "struct" | "enum" | "class" | "trait" | "interface" | "table" | "inductive"
                )
            })
            .collect();
        all_types.sort_by(|a, b| a.name.cmp(&b.name).then(a.rel.cmp(&b.rel)));
        let mut seen = HashSet::new();
        let key_types: Vec<String> = all_types
            .into_iter()
            .filter(|s| seen.insert(s.name.clone()))
            .take(24)
            .map(|s| format!("`{}` ({})", s.name, s.rel))
            .collect();

        let (readme, design_docs) = self.overview_documents();
        overview::Inputs {
            project_name,
            structure,
            entry_points,
            key_types,
            readme,
            design_docs,
            components: self.overview_components(),
            call_paths: self.overview_call_paths(),
        }
    }

    /// The README's opening, and any design documents', for the overview's
    /// why: what the authors say of it in their own words (a local
    /// project's: a remote one's files are not here to read).
    fn overview_documents(&self) -> (Option<Document>, Vec<Document>) {
        const README_CHARS: usize = 4000;
        const DOC_CHARS: usize = 2500;
        let Some(project) = self.proj.project.as_ref() else {
            return (None, Vec::new());
        };
        if self.connection.is_remote() {
            return (None, Vec::new());
        }
        let root = &project.root;
        let read = |rel: &str, chars: usize| -> Option<String> {
            clew_core::fs_scan::read_confined_capped(root, &root.join(rel), 256 * 1024)
                .map(|t| t.chars().take(chars).collect::<String>())
                .filter(|t| !t.trim().is_empty())
        };
        let readme = [
            "README.md",
            "README",
            "readme.md",
            "README.rst",
            "README.txt",
        ]
        .iter()
        .find(|name| project.files.iter().any(|f| f.rel == **name))
        .and_then(|name| read(name, README_CHARS).map(|t| (name.to_string(), t)));
        let design = |rel: &str| {
            let lower = rel.to_lowercase();
            let name = lower.rsplit('/').next().unwrap_or(&lower);
            let depth = rel.matches('/').count();
            (name.ends_with(".md") || name.ends_with(".rst"))
                && depth <= 1
                && (name.starts_with("architecture")
                    || name.starts_with("design")
                    || name == "overview.md"
                    || name == "internals.md")
        };
        let mut docs: Vec<&str> = project
            .files
            .iter()
            .map(|f| f.rel.as_str())
            .filter(|rel| design(rel))
            .collect();
        docs.sort_by_key(|rel| (rel.matches('/').count(), rel.to_string()));
        let design_docs = docs
            .into_iter()
            .take(2)
            .filter_map(|rel| read(rel, DOC_CHARS).map(|t| (rel.to_string(), t)))
            .collect();
        (readme, design_docs)
    }

    /// The architecture's components, a line each, for the overview to
    /// group by purpose by their exact names.
    fn overview_components(&self) -> Vec<String> {
        let Some(arch) = self.proj.overview.architecture.as_ref() else {
            return Vec::new();
        };
        let roles = crate::architecture::roles(arch);
        arch.components
            .iter()
            .zip(roles)
            .filter(|(c, role)| {
                !crate::architecture::is_other(c) && *role != crate::architecture::Role::Around
            })
            .map(|(c, role)| {
                let about = c.about.as_deref().unwrap_or("");
                format!("{} ({}) — {}", c.name, role.word(), about)
                    .trim_end_matches(" — ")
                    .to_string()
            })
            .collect()
    }

    /// Paths through the call graph from the project's entry points, and
    /// its most called functions: the code's main lines, for the main
    /// walkthrough to follow. Empty until the call graph is read.
    fn overview_call_paths(&self) -> Vec<String> {
        const PATHS: usize = 8;
        const DEPTH: usize = 6;
        const BRANCH: usize = 3;
        let calls = &self.proj.project_calls;
        let Some(root) = self.proj.project.as_ref().map(|p| p.root.clone()) else {
            return Vec::new();
        };
        if !calls.built || calls.graph.is_empty() {
            return Vec::new();
        }
        let graph = &calls.graph;
        let rel = |p: &Path| {
            p.strip_prefix(&root)
                .map(|r| r.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default()
        };
        let around = |rel: &str| {
            rel.split('/').any(|seg| {
                matches!(
                    seg,
                    "examples" | "example" | "tests" | "test" | "benches" | "benchmarks" | "fuzz"
                )
            })
        };
        // The entry points: the project's own mains first, then its
        // examples' (the smallest first: the plainest use of it).
        let mut mains: Vec<(bool, usize, usize)> = self
            .proj
            .symbol_index_by_file
            .values()
            .flat_map(|syms| syms.iter())
            .filter(|s| s.entry == Some(index::EntryKind::Main))
            .filter_map(|s| {
                graph
                    .id_of(&s.abs, &s.name)
                    .map(|id| (around(&s.rel), graph.callees_of(id).len(), id))
            })
            .collect();
        mains.sort_by_key(|&(around, callees, id)| (around, std::cmp::Reverse(callees), id));
        let said = |id: usize| {
            let n = graph.node(id);
            format!("{} ({})", n.name, rel(&n.file))
        };
        let mut out: Vec<String> = Vec::new();
        for &(_, _, start) in mains.iter().take(3) {
            // Depth first, the callees that call most first, a path a line.
            let mut stack: Vec<Vec<usize>> = vec![vec![start]];
            while let Some(path) = stack.pop() {
                if out.len() >= PATHS {
                    break;
                }
                let last = *path.last().unwrap_or(&start);
                let mut next: Vec<usize> = graph
                    .callees_of(last)
                    .iter()
                    .copied()
                    .filter(|c| !path.contains(c) && !around(&rel(&graph.node(*c).file)))
                    .collect();
                next.sort_by_key(|&c| (std::cmp::Reverse(graph.callees_of(c).len()), c));
                next.truncate(BRANCH);
                if next.is_empty() || path.len() >= DEPTH {
                    if path.len() > 1 {
                        out.push(
                            path.iter()
                                .map(|&i| said(i))
                                .collect::<Vec<_>>()
                                .join(" → "),
                        );
                    }
                    continue;
                }
                for c in next.into_iter().rev() {
                    let mut longer = path.clone();
                    longer.push(c);
                    stack.push(longer);
                }
            }
        }
        for id in graph.most_called(10) {
            let n = graph.node(id);
            if around(&rel(&n.file)) {
                continue;
            }
            out.push(format!(
                "called from {} places: {}",
                graph.callers_of(id).len(),
                said(id)
            ));
        }
        out
    }

    /// Where `symbol` is defined, by the symbol index: in `file` when it
    /// is there, else the one file that defines it; its file and line.
    /// `Type::method`, `Type.method` and `#[attr]` are read for their last
    /// name and its owner.
    pub(crate) fn locate_symbol(&self, file: &str, symbol: &str) -> Option<(String, usize)> {
        let bare = symbol
            .trim()
            .trim_start_matches("#[")
            .trim_end_matches(']')
            .trim_end_matches("()");
        let mut parts: Vec<&str> = bare.split([':', '.']).filter(|p| !p.is_empty()).collect();
        let name = parts.pop()?.trim();
        let owner = parts.pop().map(str::trim);
        let fits = |s: &SymbolEntry| {
            s.name == name
                && match owner {
                    Some(o) => s.owner.as_deref() == Some(o) || s.owner.is_none(),
                    None => true,
                }
        };
        let all = || {
            self.proj
                .symbol_index_by_file
                .values()
                .flat_map(|syms| syms.iter())
        };
        if !file.is_empty()
            && let Some(s) = all().filter(|s| s.rel == file).find(|s| fits(s))
        {
            return Some((s.rel.clone(), s.line));
        }
        // Elsewhere: only where one place defines it; its owner's, where two do.
        let found: Vec<&SymbolEntry> = all().filter(|s| fits(s) && !s.is_test).collect();
        let owned: Vec<&&SymbolEntry> = found
            .iter()
            .filter(|s| owner.is_some() && s.owner.as_deref() == owner)
            .collect();
        match (found.as_slice(), owned.as_slice()) {
            ([one], _) => Some((one.rel.clone(), one.line)),
            (_, [one]) => Some((one.rel.clone(), one.line)),
            _ => None,
        }
    }

    /// Whether `a`'s code calls `b`'s, by the call graph: `None` where it
    /// cannot say — not read yet, or `a` no function it has.
    pub(crate) fn symbol_calls(&self, a: (&str, &str), b: (&str, &str)) -> Option<bool> {
        let calls = &self.proj.project_calls;
        let root = self.proj.project.as_ref()?.root.clone();
        if !calls.built {
            return None;
        }
        let last = |s: &str| {
            s.trim()
                .trim_start_matches("#[")
                .trim_end_matches(']')
                .rsplit([':', '.'])
                .next()
                .unwrap_or("")
                .to_string()
        };
        let (fa, na) = (root.join(a.0), last(a.1));
        let (fb, nb) = (root.join(b.0), last(b.1));
        let graph = &calls.graph;
        let ids: Vec<usize> = (0..32u32)
            .map_while(|ord| graph.id_of_key(&fa, &na, ord))
            .collect();
        if ids.is_empty() {
            return None;
        }
        Some(ids.iter().any(|&id| {
            graph.callees_of(id).iter().any(|&c| {
                let n = graph.node(c);
                n.name == nb && n.file == fb
            })
        }))
    }

    /// Generate the overview: all of it, in the language it was last written
    /// in — or, asked for before the project was explained, what was asked
    /// for then.
    pub(crate) fn on_generate_overview(&mut self) -> Task<Message> {
        let asked = if self.proj.overview.after_explain {
            self.proj.overview.asked.clone()
        } else {
            // The architecture with it, read from the project as it is now.
            self.refresh_architecture();
            crate::app::state::Asked {
                parts: overview::Parts::ALL,
                language: self
                    .proj
                    .overview
                    .content
                    .as_ref()
                    .and_then(|o| o.language.clone()),
            }
        };
        self.generate_overview(asked)
    }

    /// The language the regenerate menu writes in, by its English name: the
    /// one it chose, else the overview's own, else the interface's.
    pub(crate) fn regen_language(&self) -> String {
        let overview = &self.proj.overview;
        overview
            .regen
            .language
            .clone()
            .or_else(|| overview.content.as_ref().and_then(|o| o.language.clone()))
            .unwrap_or_else(|| crate::i18n::current().english_name().to_string())
    }

    /// Regenerate what the menu has ticked: the architecture read again from
    /// the project, and the parts written by the model in the language it
    /// chose.
    pub(crate) fn on_regenerate(&mut self) -> Task<Message> {
        self.proj.overview.regen.open = false;
        if self.proj.project.is_none() {
            return Task::none();
        }
        let choice = self.proj.overview.regen.clone();
        if choice.architecture {
            self.set_architecture();
        }
        let parts = choice.parts();
        if !parts.any() {
            if choice.architecture {
                self.status = tr!("Architecture regenerated").into();
            }
            return Task::none();
        }
        let language = Some(self.regen_language());
        self.generate_overview(crate::app::state::Asked { parts, language })
    }

    /// Write `asked` of the overview: a key or the project's explanations
    /// asked for first where there are none.
    fn generate_overview(&mut self, asked: crate::app::state::Asked) -> Task<Message> {
        if self.proj.project.is_none() {
            return Task::none();
        }
        let cfg = match self.require_llm() {
            Ok(cfg) => cfg,
            Err(ask_for_key) => return ask_for_key,
        };
        self.proj.overview.asked = asked;
        if self.proj.explain.cache.is_empty() {
            // Written from the explanations: their pass first, with what it
            // will cost, and the overview once it is done.
            self.proj.overview.after_explain = true;
            self.status = tr!("Run Explain All first").into();
            return Task::done(Message::Project(ProjectMsg::SetupShow(
                crate::app::setup::SetupMode::Explain,
            )));
        }
        self.proj.overview.after_explain = false;
        // The main walkthrough follows the call graph's paths from the
        // entry points: read it first, and write once it is in.
        let read = self.ensure_call_graph();
        if self.proj.project_calls.building {
            self.proj.overview.awaiting_calls = true;
            self.proj.overview.generating = true;
            self.proj.overview.failed = None;
            self.status = tr!("Generating overview…").into();
            return read;
        }
        Task::batch([read, self.write_overview(cfg)])
    }

    /// The call graph landed: an overview asked for while it was read is
    /// written now — with its paths, or, where it could not be read,
    /// without them.
    pub(crate) fn overview_after_calls(&mut self) -> Task<Message> {
        if !self.proj.overview.awaiting_calls {
            return Task::none();
        }
        self.proj.overview.awaiting_calls = false;
        match self.require_llm() {
            Ok(cfg) => self.write_overview(cfg),
            Err(_) => {
                self.proj.overview.generating = false;
                Task::none()
            }
        }
    }

    /// Ask the model for the overview.
    fn write_overview(&mut self, cfg: llm::Config) -> Task<Message> {
        // The architecture names the components the overview groups.
        if self.proj.overview.architecture.is_none() {
            self.set_architecture();
        }
        let inputs = self.gather_overview_inputs();
        let mut prompt = overview::prompt(&inputs);
        // Hashed whole, as the overview's inputs: a part written alone is
        // of the same inputs.
        let prompt_hash = incremental::content_hash(prompt.as_bytes());
        let asked = self.proj.overview.asked.clone();
        if let Some(only) = overview::only(asked.parts) {
            prompt.push_str(only);
        }
        let system = overview::system(asked.language.as_deref());
        self.proj.overview.generating = true;
        self.proj.overview.failed = None;
        // This request supersedes any still in flight (see `OverviewMsg::Done`).
        self.proj.overview.seq += 1;
        let seq = self.proj.overview.seq;
        // Don't force the overview into view: a chained/background
        // regeneration must not interrupt someone reading code. The
        // manual entry points are already on the overview page.
        self.status = tr!("Generating overview…").into();
        let ai = self.ai_client();
        let stamp = self.stamp();
        Task::perform(
            async move {
                // Room for a line on every component besides the prose and
                // the walkthroughs: an answer cut short is no JSON at all.
                ai.complete(cfg, crate::app::usage::OVERVIEW, &system, prompt, 8192)
                    .await
            },
            move |result| {
                Message::Overview(OverviewMsg::Done {
                    stamp: stamp.clone(),
                    seq,
                    prompt_hash,
                    result,
                })
            },
        )
    }

    /// (Project ownership is checked in `dispatch`, from the stamp.)
    pub(crate) fn on_overview_done(
        &mut self,
        prompt_hash: incremental::Version,
        result: Result<String, String>,
    ) -> Task<Message> {
        self.proj.overview.generating = false;
        let parsed = result.and_then(|answer| {
            let files: HashSet<&str> = self
                .proj
                .project
                .as_ref()
                .map(|p| p.files.iter().map(|f| f.rel.as_str()).collect())
                .unwrap_or_default();
            let components: Vec<String> = self
                .proj
                .overview
                .architecture
                .as_ref()
                .map(|a| a.components.iter().map(|c| c.name.clone()).collect())
                .unwrap_or_default();
            let has_file = |f: &str| files.contains(f);
            let locate = |file: &str, sym: &str| self.locate_symbol(file, sym);
            let calls = |a: (&str, &str), b: (&str, &str)| self.symbol_calls(a, b);
            overview::parse_parts(
                &answer,
                &overview::Checks {
                    has_file: &has_file,
                    locate: &locate,
                    calls: &calls,
                    components: &components,
                },
                self.proj.overview.asked.parts,
            )
        });
        match parsed {
            Ok(mut written) => {
                // What was not written again kept as it was.
                let asked = self.proj.overview.asked.clone();
                written.language = asked.language;
                let written =
                    overview::merge(self.proj.overview.content.as_deref(), written, asked.parts);
                // Persist what was written; the architecture is drawn live
                // beside it, never cached with it.
                let saved = match &self.proj.derived_dir {
                    Some(store) => overview::save(
                        store,
                        &overview::Cached {
                            format: overview::FORMAT,
                            overview: written.clone(),
                            prompt_hash,
                        },
                    ),
                    None => Ok(()),
                };
                let shelved = self.shelve_overview_walkthroughs(&written.walkthroughs);
                let shown = self.install_overview(written);
                self.refresh_architecture();
                self.proj.overview.prompt_hash = Some(prompt_hash);
                self.status = match saved {
                    Ok(()) => tr!("Overview ready").into(),
                    Err(e) => tr!(
                        "Overview ready, but it couldn't be saved: {error}",
                        error = e
                    ),
                };
                Task::batch([shown, shelved])
            }
            Err(e) => {
                self.status = tr!("Could not generate the overview: {error}", error = e);
                self.proj.overview.failed = Some(crate::app::tasks::ai_reason(&e));
                Task::none()
            }
        }
    }

    /// Kick off a stats computation off the UI thread when it's stale (or
    /// `force`d). Single-flight: never launches a second run while one is in
    /// flight. Stamps `stats_rev` with the registry revision so a later file
    /// change (which bumps the revision) marks the result stale.
    pub(crate) fn start_stats(&mut self, force: bool) -> Task<Message> {
        let Some(root) = self.proj.project.as_ref().map(|p| p.root.clone()) else {
            return Task::none();
        };
        let rev = self.proj.registry.revision();
        let fresh = self.proj.stats.report.is_some() && self.proj.stats.rev == rev;
        if self.proj.stats.building || (!force && fresh) {
            return Task::none();
        }
        self.proj.stats.building = true;
        self.proj.stats.rev = rev;
        let stamp = self.stamp();
        if self.proj.stats.report.is_none() {
            self.status = tr!("Computing code statistics…").into();
        }
        // Remote project: the walk happens where the files live — this
        // machine's disk at the same path is another project's data.
        if !self.local_project_state() {
            let ai = self.ai_client();
            return Task::perform(
                async move {
                    // A dead transport, the RPC timeout, a refusal: none of
                    // them is an answer, and each is reported as what it is —
                    // turning them into a report of zero files is what
                    // claimed a repo full of code had none.
                    match ai.request(clew_protocol::Request::Stats).await? {
                        clew_protocol::Event::Stats { report, .. } => Ok(report),
                        other => Err(format!(
                            "unexpected reply to Stats: {}",
                            crate::app::rpc::event_name(&other)
                        )),
                    }
                },
                move |report| {
                    Message::Overview(OverviewMsg::StatsDone {
                        stamp: stamp.clone(),
                        rev,
                        report,
                    })
                },
            );
        }
        let compute_root = root;
        Task::perform(
            // A panicked or cancelled compute is not an empty project either.
            async move {
                tokio::task::spawn_blocking(move || stats::compute(&compute_root))
                    .await
                    .map_err(|_| tr!("the statistics run failed unexpectedly").to_string())
            },
            move |report| {
                Message::Overview(OverviewMsg::StatsDone {
                    stamp: stamp.clone(),
                    rev,
                    report,
                })
            },
        )
    }

    /// (Project ownership is checked in `dispatch`, from the stamp.)
    pub(crate) fn on_stats_done(
        &mut self,
        rev: u64,
        report: Result<stats::StatsReport, String>,
    ) -> Task<Message> {
        if self.proj.project.is_none() {
            return Task::none();
        }
        // The run FAILED. Commit nothing: any report already shown stays, the
        // derived cache keeps whatever it had, and stamping `rev` stale is
        // what makes the next entry into the view retry instead of trusting
        // an answer that never came. Handing the failure over as an ordinary
        // empty report instead made the Stats view claim "No code files to
        // count in this project." for a repo full of code, announce "Code
        // statistics ready", cache the empty report, and stamp it fresh — so
        // re-entering the view never retried.
        let report = match report {
            Ok(report) => report,
            Err(e) => {
                self.proj.stats.building = false;
                self.proj.stats.rev = crate::app::overview::STATS_REV_STALE;
                self.status = tr!("Couldn't compute code statistics: {error}", error = e);
                return Task::none();
            }
        };
        self.proj.stats.building = false;
        self.proj.stats.rev = rev;
        let saved = match &self.proj.derived_dir {
            Some(store) => stats::save(
                store,
                &stats::Cached {
                    report: report.clone(),
                    rev,
                },
            ),
            None => Ok(()),
        };
        self.proj.stats.report = Some(report);
        // A cache write that failed costs the next launch a recompute; say so
        // rather than claim the report was kept.
        self.status = match saved {
            Ok(()) => tr!("Code statistics ready").into(),
            Err(e) => tr!(
                "Code statistics ready, but they couldn't be saved: {error}",
                error = e
            ),
        };
        Task::none()
    }
}

impl App {
    /// Put away the page covering the code — a doc page, the overview, the
    /// statistics, the glossary, a plugin's — and say whether there was one: Esc, and
    /// Back over a file, go to the code under it first.
    pub(crate) fn put_away_page(&mut self) -> bool {
        let covered = self.proj.docs.page.is_some()
            || self.proj.overview.showing
            || self.proj.stats.showing
            || self.proj.weak.showing
            || self.proj.glossary.showing
            || self.proj.plugin_page.is_some();
        self.proj.docs.page = None;
        self.proj.plugin_page = None;
        self.proj.overview.showing = false;
        self.proj.stats.showing = false;
        self.proj.weak.showing = false;
        self.proj.glossary.showing = false;
        covered
    }

    /// Handle a [`OverviewMsg`]: this feature's share of what `dispatch` routes
    /// (after its one ownership check and the menu bookkeeping).
    pub(crate) fn update_overview(&mut self, message: OverviewMsg) -> Task<Message> {
        match message {
            OverviewMsg::Show => {
                // The architecture, drawn from the imports, is there before
                // any prose is written about it.
                if self.proj.overview.architecture.is_none() {
                    self.set_architecture();
                }
                self.proj.overview.showing = true;
                self.proj.stats.showing = false;
                self.proj.weak.showing = false;
                self.proj.glossary.showing = false;
                self.proj.docs.page = None;
                self.proj.plugin_page = None;
                Task::none()
            }
            OverviewMsg::ShowStats => {
                self.proj.stats.showing = true;
                self.proj.overview.showing = false;
                self.proj.glossary.showing = false;
                self.proj.docs.page = None;
                self.proj.plugin_page = None;
                // Compute on entry when there's nothing to show or the file set
                // changed since the last run; otherwise the cached report stays.
                self.start_stats(false)
            }
            OverviewMsg::RefreshStats => self.start_stats(true),
            OverviewMsg::Close => {
                self.proj.overview.regen.open = false;
                self.proj.overview.showing = false;
                self.proj.stats.showing = false;
                self.proj.weak.showing = false;
                Task::none()
            }
            OverviewMsg::ArchZoom { zoom, about } => {
                self.zoom_architecture(zoom, about);
                Task::none()
            }
            OverviewMsg::ArchZoomBy { factor, about } => {
                let zoom = self.proj.overview.arch_zoom.zoom * factor;
                self.zoom_architecture(zoom, about);
                Task::none()
            }
            OverviewMsg::StartWalk(scope) => self.start_overview_walkthrough(&scope),
            OverviewMsg::OpenStop { scope, stop } => {
                let Some(step) = self
                    .proj
                    .overview
                    .content
                    .as_ref()
                    .and_then(|o| o.walkthroughs.iter().find(|w| w.scope == scope))
                    .and_then(|w| w.steps.get(stop))
                    .cloned()
                else {
                    return Task::none();
                };
                self.update(Message::Editor(EditorMsg::OpenRel {
                    rel: step.file,
                    line: step.line,
                }))
            }
            OverviewMsg::StatsDone { rev, report, .. } => self.on_stats_done(rev, report),
            OverviewMsg::Generate => self.on_generate_overview(),
            OverviewMsg::RegenMenu(open) => {
                self.proj.overview.regen.open = open;
                Task::none()
            }
            OverviewMsg::RegenPart(part, on) => {
                self.proj.overview.regen.set(part, on);
                Task::none()
            }
            OverviewMsg::RegenLanguage(language) => {
                self.proj.overview.regen.language = Some(language);
                Task::none()
            }
            OverviewMsg::Regenerate => self.on_regenerate(),
            OverviewMsg::Done {
                seq,
                prompt_hash,
                result,
                ..
            } => {
                // Supersession is decided BEFORE any flag is touched: an older
                // generation landing after a newer one started must neither
                // install its prose nor clear the newer one's busy flag.
                if seq != self.proj.overview.seq {
                    return Task::none();
                }
                self.on_overview_done(prompt_hash, result)
            }
        }
    }
}
