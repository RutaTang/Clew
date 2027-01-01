//! The roadmap page: the project as stops to read and the roads between
//! them ([`crate::roadmap`]) — its parts first, as the architecture page
//! draws them, and a click into each: a part's own, its files, down to
//! what is read through in a file. Each stop shows how much of it is
//! ticked as understood, as the Progress view counts it; the stops whose
//! way is open stand out from those further on, and one is marked as the
//! next to read.
//!
//! The order a level is read in is the model's to plan
//! ([`crate::roadplan`]): its stages, which stops the level turns on and
//! which a glance is enough for, and why each matters where it stands —
//! asked for unasked once the project is explained, as the architecture
//! page's words are, kept in the project's store, and what the map is
//! drawn along. Until then the level is read as the code leads.
//!
//! Its messages, [`RoadMsg`], arrive through `App::update_road`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use crate::app::prelude::*;
use crate::app::reading::{OutlineFile, ProjectOutline};
use crate::app::state::ArchZoom;
use crate::archhow;
use crate::archlevel;
use crate::roadmap::{self, Kind, Map, Reading, Step};
use crate::roadplan;
use crate::*;

/// The most source files a level shows each as a stop of its own, in
/// place of the parts that hold them: a small project's first level is its
/// files, not two boxes to click through.
const FILES_AT_ONCE: usize = 16;

/// The most names a file's card says it holds: a line's worth.
const HOLDS_SAID: usize = 6;

/// The roadmap page.
#[derive(Debug, Default)]
pub struct RoadPage {
    /// The page covers the code.
    pub(crate) showing: bool,
    /// The way in to the level shown, from the whole project.
    pub(crate) path: Vec<Step>,
    /// The level shown.
    pub(crate) map: Option<Arc<Map>>,
    /// Its revision (`ui::next_layout_rev`): what tells the map's layout
    /// and hover it is another.
    pub(crate) map_rev: u64,
    /// The names of the levels on the way to it, the whole project's first.
    pub(crate) trail: Vec<String>,
    /// The stop the side panel says: the one picked last, by a click.
    pub(crate) pointed: Option<usize>,
    /// How far the map is zoomed.
    pub(crate) zoom: ArchZoom,
    /// What the level shown was read from ([`App::road_sources`]).
    read_at: Option<Sources>,
    /// The routes the model planned across the levels, by their keys
    /// ([`roadplan::key`]); `None` until read from the store.
    pub(crate) planned: Option<BTreeMap<String, roadplan::Route>>,
    /// The store is one this clew must leave alone: a route planned is the
    /// run's alone, and is planned only where asked for.
    pub(crate) unkept: bool,
    /// How often they changed: the level shown is read again by it.
    planned_rev: u64,
    /// The level a route is being planned across: its key, and the map
    /// the model was shown.
    pub(crate) planning: Option<(String, Arc<Map>)>,
    /// The planning asked for last (`RoadMsg::Planned`'s `seq`).
    pub(crate) seq: u64,
    /// The level whose planning failed last, and why.
    pub(crate) failed: Option<(String, String)>,
}

impl RoadPage {
    /// The key of the level shown.
    pub(crate) fn key(&self) -> String {
        roadplan::key(&self.path)
    }

    /// Whether a route is planned across the level shown.
    pub(crate) fn planned_here(&self) -> bool {
        self.planned
            .as_ref()
            .is_some_and(|p| p.contains_key(&self.key()))
    }

    /// Whether the model is planning the route across the level shown.
    pub(crate) fn planning_here(&self) -> bool {
        self.planning
            .as_ref()
            .is_some_and(|(k, _)| *k == self.key())
    }

    /// Why planning the route across the level shown failed, where it
    /// did.
    pub(crate) fn failed_here(&self) -> Option<&str> {
        self.failed
            .as_ref()
            .filter(|(k, _)| *k == self.key())
            .map(|(_, why)| why.as_str())
    }
}

/// What a level is read from, as it stood.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Sources {
    /// The architecture's revision.
    arch: u64,
    /// The symbol index's, and how many files the project has: its stops.
    index: u64,
    files: usize,
    /// The import graph's and the call graph's: its roads.
    imports: u64,
    calls: u64,
    /// What its stops are said to be for: the explanations as they
    /// stand, the overview, and what the architecture page had written.
    explained: u64,
    overview: usize,
    written: u64,
    /// The routes planned ([`RoadPage::planned_rev`]).
    planned: u64,
}

/// What an explanation says something is for, as plain words: its code
/// ticks, its emphasis and its links' addresses taken out, its lines run
/// together. A card and a panel draw no markdown, and its marks stood in
/// the words ("`src/lib.rs` is the entire crate").
fn plain(summary: &str) -> String {
    let one = summary.split_whitespace().collect::<Vec<_>>().join(" ");
    crate::app::glossary::strip_inline_markup(&one)
}

/// The file `rel` of `outline`, where it has something read through.
fn outlined<'a>(outline: &'a ProjectOutline, rel: &str) -> Option<&'a OutlineFile> {
    outline
        .files
        .binary_search_by(|f| f.rel.as_str().cmp(rel))
        .ok()
        .map(|i| &outline.files[i])
}

/// What the way in to a level ends at, past the architecture's own steps.
enum Shown {
    /// A level of the architecture's.
    Level,
    /// These files.
    Files(Vec<String>),
    /// This file's symbols.
    File(String),
}

impl App {
    /// What the roadmap is read from, as it is now.
    fn road_sources(&self) -> Sources {
        use std::hash::{Hash, Hasher};
        let mut written = std::collections::hash_map::DefaultHasher::new();
        for (key, w) in self.proj.arch.written.iter().flatten() {
            key.hash(&mut written);
            w.abouts.hash(&mut written);
            w.key.hash(&mut written);
            for (name, _) in &w.path {
                name.hash(&mut written);
            }
        }
        Sources {
            arch: self.proj.overview.arch_rev,
            index: self.proj.symbol_index_rev,
            files: self.proj.project.as_ref().map_or(0, |p| p.files.len()),
            imports: self.proj.import_graph_rev,
            calls: self.proj.project_calls.rev,
            explained: self.proj.explain.cache_seq,
            overview: self
                .proj
                .overview
                .content
                .as_ref()
                .map_or(0, |o| Arc::as_ptr(o) as usize),
            written: written.finish(),
            planned: self.proj.road.planned_rev,
        }
    }

    /// Read the level shown again where the project changed under it: the
    /// architecture read anew, a file indexed, the call graph landed — or
    /// where what a stop is for was written: a card kept saying where its
    /// file is, the file explained while the page was shown.
    pub(crate) fn keep_road_fresh(&mut self) {
        if !self.proj.road.showing || self.proj.project.is_none() {
            return;
        }
        let now = self.road_sources();
        let was = self.proj.road.read_at;
        // A file made, gone or indexed anew, or its imports resolved: the
        // architecture itself is read again. Its facts were of the files
        // and imports it was first read with — a file written since was a
        // stop of nothing, and no road led from it.
        let files_changed = was.is_some_and(|was| {
            (was.index, was.files, was.imports) != (now.index, now.files, now.imports)
        });
        if self.proj.overview.architecture.is_none()
            || self.proj.overview.arch_facts.is_none()
            || files_changed
        {
            // Reads the level too, the page shown.
            self.set_architecture();
        } else if was != Some(now) {
            self.resolve_road();
        }
    }

    /// What the explanations say a symbol of the file `abs` is for, by the
    /// line it starts on.
    fn road_symbol_abouts(&self, abs: &Path) -> HashMap<usize, String> {
        let Some(entries) = self.proj.symbol_index_by_file.get(abs) else {
            return HashMap::new();
        };
        let symbols: Vec<clew_protocol::Symbol> = entries
            .iter()
            .map(|s| clew_protocol::Symbol {
                name: s.name.clone(),
                kind: s.kind.clone(),
                line: s.line,
                end_line: s.end_line.max(s.line),
            })
            .collect();
        let mut out = HashMap::new();
        for (s, explained) in symbols.iter().zip(explain::explained_as(abs, &symbols)) {
            let node = explained.map(|explained| explained.node(abs, &s.name));
            if let Some(cached) = node.and_then(|node| self.proj.explain.cache.get(&node)) {
                out.insert(s.line, plain(&cached.summary));
            }
        }
        out
    }

    /// The calls inside the file `abs`, as the call graph has them: the
    /// line of the function calling, the line of the one called. None
    /// until the graph is built.
    fn road_calls_in(&self, abs: &Path) -> Vec<(usize, usize)> {
        let calls = &self.proj.project_calls;
        if !calls.built || calls.graph.is_empty() {
            return Vec::new();
        }
        let graph = &calls.graph;
        let mut out = Vec::new();
        for caller in 0..graph.node_count() {
            let from = graph.node(caller);
            if from.file != abs {
                continue;
            }
            for &callee in graph.callees_of(caller) {
                let to = graph.node(callee);
                if to.file == abs && to.line != from.line {
                    out.push((from.line, to.line));
                }
            }
        }
        out
    }

    /// The level the page's path leads to, read: the architecture's
    /// levels on the way, then a stop's files, then a file's symbols. A
    /// step that leads nowhere now ends the path there.
    pub(crate) fn resolve_road(&mut self) {
        self.proj.road.read_at = Some(self.road_sources());
        let path = self.proj.road.path.clone();
        let arch_steps: Vec<archlevel::Step> = path
            .iter()
            .map_while(|s| match s {
                Step::Arch(a) => Some(a.clone()),
                _ => None,
            })
            .collect();
        let Some((level, mut trail, frame, valid)) = self.arch_level_at(&arch_steps) else {
            let page = &mut self.proj.road;
            if page.map.take().is_some() {
                page.map_rev = ui::next_layout_rev();
            }
            page.pointed = None;
            return;
        };
        let facts = self.proj.overview.arch_facts.clone().unwrap_or_default();
        let outline = self.project_outline();
        let read_through = |rel: &str| outlined(&outline, rel).map_or(0, |f| f.total);
        let root = self
            .proj
            .project
            .as_ref()
            .map(|p| p.root.clone())
            .unwrap_or_default();
        let mut kept: Vec<Step> = arch_steps[..valid]
            .iter()
            .cloned()
            .map(Step::Arch)
            .collect();
        let mut shown = Shown::Level;
        if valid == arch_steps.len() {
            let known: HashSet<&str> = facts.files.iter().map(String::as_str).collect();
            for step in &path[valid..] {
                match (step, &shown) {
                    (Step::Files { name, files }, Shown::Level) => {
                        // The part's files as it holds them now — one
                        // added since it was gone into is a stop of it —
                        // else those it was gone into with, that are left.
                        let now = roadmap::of_level(&level, &frame, &kept, &read_through)
                            .0
                            .into_iter()
                            .find(|s| s.name == *name)
                            .and_then(|s| match s.enter?.pop()? {
                                Step::Files { files, .. } => Some(files),
                                _ => None,
                            });
                        let files: Vec<String> = now.unwrap_or_else(|| {
                            files
                                .iter()
                                .filter(|f| known.contains(f.as_str()))
                                .cloned()
                                .collect()
                        });
                        if files.is_empty() {
                            break;
                        }
                        trail.push(name.clone());
                        kept.push(Step::Files {
                            name: name.clone(),
                            files: files.clone(),
                        });
                        shown = Shown::Files(files);
                    }
                    (Step::File(rel), Shown::Level | Shown::Files(_)) => {
                        if read_through(rel) == 0 {
                            break;
                        }
                        trail.push(rel.rsplit('/').next().unwrap_or(rel).to_string());
                        kept.push(step.clone());
                        shown = Shown::File(rel.clone());
                    }
                    _ => break,
                }
            }
        }
        // What a file is for, as its explanation says.
        let file_about = |rel: &str| -> Option<String> {
            self.proj
                .explain
                .cache
                .get(&explain::Node::File(root.join(rel)))
                .map(|c| plain(&c.summary))
        };
        // The parts the architecture page had written that the level turns
        // on, where its stops are that page's boxes.
        let mut turns_on: Option<Vec<String>> = None;
        // The sections of a text's file, the way through it while none is
        // planned.
        let mut sections = None;
        let (mut stops, mut uses, first) = match &shown {
            Shown::Level => {
                let (stops, uses) = roadmap::of_level(&level, &frame, &kept, &read_through);
                // A level of few files: the files themselves, each a stop,
                // not the two or three parts that hold them.
                let held: usize = stops.iter().map(|s| s.sources).sum();
                let as_files = held <= FILES_AT_ONCE && stops.len() < held;
                let (stops, uses) = if as_files {
                    let files: Vec<String> =
                        stops.iter().flat_map(|s| s.held.iter().cloned()).collect();
                    roadmap::of_files(&files, &facts, &kept, &read_through, &file_about)
                } else {
                    (stops, uses)
                };
                // What the architecture page had written of the level, and
                // the overview says of the parts: what each is for, and
                // the main path's order.
                let mut said: Vec<(String, String)> = Vec::new();
                let mut first: Vec<String> = Vec::new();
                let key = archhow::key(&arch_steps[..valid]);
                if let Some(w) = self.proj.arch.written.as_ref().and_then(|w| w.get(&key)) {
                    said.extend(w.abouts.iter().cloned());
                    first = w.path.iter().map(|(n, _)| n.clone()).collect();
                    if !as_files {
                        turns_on = w.key.clone();
                    }
                }
                if let Some(o) = self.proj.overview.content.as_ref() {
                    said.extend(o.abouts.iter().map(|a| (a.name.clone(), a.about.clone())));
                }
                let stops = stops
                    .into_iter()
                    .map(|mut s| {
                        if let Some((_, about)) = said.iter().find(|(n, _)| *n == s.name) {
                            s.about = Some(about.clone());
                        }
                        s
                    })
                    .collect();
                (stops, uses, first)
            }
            Shown::Files(files) => {
                let (stops, uses) =
                    roadmap::of_files(files, &facts, &kept, &read_through, &file_about);
                (stops, uses, Vec::new())
            }
            Shown::File(rel) => {
                let abs = root.join(rel);
                let abouts = self.road_symbol_abouts(&abs);
                let mains: HashSet<usize> = self
                    .proj
                    .symbol_index_by_file
                    .get(&abs)
                    .into_iter()
                    .flat_map(|entries| entries.iter())
                    .filter(|s| s.entry == Some(index::EntryKind::Main))
                    .map(|s| s.line)
                    .collect();
                // Each method's name with what owns it, by its line.
                let owned: HashMap<usize, String> = self
                    .proj
                    .symbol_index_by_file
                    .get(&abs)
                    .into_iter()
                    .flat_map(|entries| entries.iter())
                    .filter(|s| s.owner.is_some())
                    .map(|s| (s.line, s.shown_name()))
                    .collect();
                let listed: Vec<roadmap::Listed> = outlined(&outline, rel)
                    .into_iter()
                    .flat_map(|f| f.symbols.iter())
                    .map(|s| roadmap::Listed {
                        name: s.name.clone(),
                        full: owned.get(&s.line).cloned(),
                        kind: s.kind.clone(),
                        key: s.key.clone(),
                        line: s.line,
                        depth: s.depth,
                        read_through: s.read_through,
                        about: abouts.get(&s.line).cloned(),
                        entry: mains.contains(&s.line),
                    })
                    .collect();
                let (stops, uses) = roadmap::of_symbols(rel, &listed, &self.road_calls_in(&abs));
                if clew_core::highlight::is_document(&abs) {
                    sections = Some(roadmap::as_written_in(&stops, &listed));
                }
                (stops, uses, Vec::new())
            }
        };
        // A file said by nothing else: by its explanation.
        for s in stops.iter_mut().filter(|s| s.kind == Kind::File) {
            if s.about.is_none() {
                s.about = file_about(&s.rel);
            }
        }
        // What a file holds, for the card of one nothing says anything
        // of: its outermost names, else whatever is read through in it.
        for s in stops.iter_mut().filter(|s| s.kind == Kind::File) {
            let Some(file) = outlined(&outline, &s.rel) else {
                continue;
            };
            let named = |outer: bool| -> Vec<String> {
                file.symbols
                    .iter()
                    .filter(|y| y.read_through && (!outer || y.depth == 0))
                    .take(HOLDS_SAID)
                    .map(|y| y.name.clone())
                    .collect()
            };
            s.holds = named(true);
            if s.holds.is_empty() {
                s.holds = named(false);
            }
        }
        let title = trail.last().cloned().unwrap_or_default();
        // The route planned across it, where one was: the order it is
        // read in, and what stands first where the roads leave it open.
        let route = self
            .proj
            .road
            .planned
            .as_ref()
            .and_then(|p| p.get(&roadplan::key(&kept)))
            .map(|r| {
                // In plain words, as what a stop is for is: the panel
                // draws no markdown, and a model ticks the names it says.
                let said = |(name, stops): &(String, Vec<roadmap::Planned>)| {
                    let stops: Vec<roadmap::Planned> = stops
                        .iter()
                        .map(|p| roadmap::Planned {
                            why: plain(&p.why),
                            ..p.clone()
                        })
                        .collect();
                    (plain(name), stops)
                };
                r.stages.iter().map(said).collect::<Vec<_>>()
            });
        // The order the author of a text wrote it in. (A paper beside code
        // is one of the code's parts.)
        let written = match &sections {
            None if frame.arch.of_texts => roadmap::as_written(&stops, &mut uses, &facts.texts),
            _ => None,
        };
        let mut map = Map::new(title, stops, uses, &first);
        let order = written
            .as_ref()
            .map(|written| &written.stages)
            .or(sections.as_ref());
        map.written = order.map_or(Vec::new(), |order| map.places(order));
        // (A text's map runs as the text does, whoever planned its route.)
        map = match (&route, &sections, &written) {
            (None, Some(stages), _) => map.by_sections(stages),
            (Some(stages), Some(_), _) => map.by_order(stages, &[]),
            (Some(stages), None, Some(written)) => map.by_order(stages, &written.begins),
            (None, None, Some(written)) => map.by_order(&written.stages, &written.begins),
            (Some(stages), None, None) => map.planned(stages),
            (None, None, None) => map,
        };
        // One page's word for what a level turns on is the other's: where
        // the architecture page had it written, a part is key here as it
        // is there, whatever the route made of it.
        if let Some(names) = &turns_on {
            for stop in &mut map.stops {
                let key = names.contains(&stop.name);
                stop.weight = match stop.weight {
                    _ if key => roadmap::Weight::Key,
                    roadmap::Weight::Key => roadmap::Weight::Normal,
                    other => other,
                };
            }
        }
        let map = Arc::new(map);
        let page = &mut self.proj.road;
        page.path = kept;
        page.trail = trail;
        if page.map.as_deref() != Some(&*map) {
            page.map = Some(map);
            page.map_rev = ui::next_layout_rev();
            page.pointed = None;
        }
    }

    /// How far the reader is along the level shown: what is ticked of each
    /// stop, and the stop holding the code on screen.
    pub(crate) fn road_reading(&self) -> Option<Reading> {
        let map = self.proj.road.map.as_ref()?;
        let outline = self.project_outline();
        // What is ticked, by file.
        let mut ticked: HashMap<&str, HashSet<&str>> = HashMap::new();
        for n in self.proj.notes.iter().filter(|n| n.understood) {
            ticked.entry(&n.rel).or_default().insert(&n.symbol);
        }
        let done: Vec<usize> = map
            .stops
            .iter()
            .map(|stop| match &stop.symbol {
                Some(symbol) => ticked
                    .get(stop.rel.as_str())
                    .is_some_and(|keys| keys.contains(symbol.key.as_str()))
                    as usize,
                None => stop
                    .files
                    .iter()
                    .filter_map(|rel| Some((ticked.get(rel.as_str())?, outlined(&outline, rel)?)))
                    .map(|(keys, file)| {
                        file.symbols
                            .iter()
                            .filter(|s| s.read_through && keys.contains(s.key.as_str()))
                            .count()
                    })
                    .sum(),
            })
            .collect();
        Some(map.reading(done, self.road_here(map)))
    }

    /// The stop of `map` holding the code on screen: the symbol the caret
    /// is in, on a file's level; else the stop holding the file.
    fn road_here(&self, map: &Map) -> Option<usize> {
        let viewer = self.active_viewer()?;
        let root = &self.proj.project.as_ref()?.root;
        let rel = viewer
            .abs
            .strip_prefix(root)
            .ok()?
            .to_string_lossy()
            .replace('\\', "/");
        let in_file = |s: &roadmap::Stop| s.rel == rel || s.files.contains(&rel);
        if map.stops.iter().any(|s| s.symbol.is_some()) {
            let (line0, _) = viewer.caret?;
            let at = notes::read_through_at(&viewer.symbols, line0 + 1)?;
            // By what its tick is kept under: two that start on one line
            // were the first of them both.
            let key = notes::note_keys(&viewer.symbols).into_iter().nth(at)?;
            return map
                .stops
                .iter()
                .position(|s| in_file(s) && s.symbol.as_ref().is_some_and(|y| y.key == key));
        }
        map.stops.iter().position(in_file)
    }

    /// Where stop `n`'s code is read next: the first of what is read
    /// through in it that is not ticked — a symbol's own line — else where
    /// its code opens.
    pub(crate) fn road_opens_at(&self, n: usize) -> Option<(String, Option<usize>)> {
        let stop = self.proj.road.map.as_ref()?.stops.get(n)?;
        if let Some(symbol) = &stop.symbol {
            return Some((stop.rel.clone(), Some(symbol.line)));
        }
        let outline = self.project_outline();
        let unread = stop.files.iter().find_map(|rel| {
            let file = outlined(&outline, rel)?;
            file.symbols
                .iter()
                .filter(|s| s.read_through)
                .find(|s| !notes::find(&self.proj.notes, rel, &s.key).is_some_and(|n| n.understood))
                .map(|s| (rel.clone(), Some(s.line)))
        });
        unread.or_else(|| stop.open.clone().map(|rel| (rel, None)))
    }

    /// Read the routes the model planned across the project's levels,
    /// once.
    pub(crate) fn load_road_planned(&mut self) {
        if self.proj.road.planned.is_some() {
            return;
        }
        let (planned, kept) = self.load_levels();
        self.proj.road.planned = Some(planned);
        self.proj.road.unkept = !kept;
        self.proj.road.planned_rev += 1;
    }

    /// Whether the model can be asked to plan the route across the level
    /// shown: there is code to plan across, a level of two stops or more
    /// and no more than an answer holds.
    pub(crate) fn road_can_be_planned(&self) -> bool {
        !self.no_code()
            && self
                .proj
                .road
                .map
                .as_ref()
                .is_some_and(|m| (2..=roadplan::MOST_STOPS).contains(&m.stops.len()))
    }

    /// Plan the route across the level shown, unasked, where none is
    /// planned yet: once the project is explained — Explain All run, the
    /// AI chosen for it — and a key is set, as the architecture's levels
    /// are written. Not while another level's is being planned (its
    /// answer, paid for, would be dropped: this one is planned once that
    /// lands), nor again where planning this one failed — its mark tries
    /// again. A route planned is kept: a level is planned once, and not
    /// unasked where it could not be ([`RoadPage::unkept`]).
    pub(crate) fn auto_plan_road(&mut self) -> Task<Message> {
        if !self.proj.road.showing || self.proj.road.map.is_none() {
            return Task::none();
        }
        self.load_road_planned();
        let page = &self.proj.road;
        // A route kept that names none of the level's stops — its files
        // then, its parts now — is no route for it: planned anew.
        let lost = page.map.as_ref().is_some_and(|m| m.stages.is_empty());
        if page.unkept
            || page.planning.is_some()
            || (page.planned_here() && !lost)
            || page.failed_here().is_some()
        {
            return Task::none();
        }
        if !self.road_can_be_planned()
            || self.proj.explain.cache.is_empty()
            || self.explaining_all()
            || !self.llm_available
            || self.llm_config().is_none()
        {
            return Task::none();
        }
        self.plan_road()
    }

    /// Have the model plan the route across the level shown, in the
    /// overview's language (else the interface's).
    fn plan_road(&mut self) -> Task<Message> {
        let Some(map) = self.proj.road.map.clone() else {
            return Task::none();
        };
        if self.proj.road.planning_here() || !self.road_can_be_planned() {
            return Task::none();
        }
        let cfg = match self.require_llm() {
            Ok(cfg) => cfg,
            Err(ask_for_key) => return ask_for_key,
        };
        let what = self.proj.overview.content.as_ref().map(|o| o.what.clone());
        let prompt = roadplan::prompt(
            &self.arch_project_name(),
            &self.proj.road.trail,
            &map,
            what.as_deref(),
        );
        let hash = incremental::content_hash(prompt.as_bytes());
        let system = self.about_the_project(&roadplan::system(&self.road_language()));
        let tokens = roadplan::tokens(map.stops.len());
        let key = self.proj.road.key();
        self.proj.road.seq += 1;
        let seq = self.proj.road.seq;
        self.proj.road.planning = Some((key.clone(), map));
        self.proj.road.failed = None;
        self.status = tr!("Planning the route…").into();
        let ai = self.ai_client();
        let stamp = self.stamp();
        Task::perform(
            async move {
                ai.complete(cfg, crate::app::usage::ROADMAP, &system, prompt, tokens)
                    .await
            },
            move |result| {
                Message::Road(RoadMsg::Planned {
                    stamp: stamp.clone(),
                    seq,
                    key: key.clone(),
                    hash,
                    result,
                })
            },
        )
    }

    /// The language a route is planned in: the overview's, else the
    /// interface's.
    fn road_language(&self) -> String {
        self.proj
            .overview
            .content
            .as_ref()
            .and_then(|o| o.language.clone())
            .unwrap_or_else(|| crate::i18n::current().english_name().to_string())
    }

    /// The model's answer for the level `key`, planned from a prompt
    /// hashed `hash`: kept, and the level read by it where it is shown.
    fn on_road_planned(
        &mut self,
        seq: u64,
        key: String,
        hash: incremental::Version,
        result: Result<String, String>,
    ) -> Task<Message> {
        if seq != self.proj.road.seq {
            return Task::none();
        }
        let Some((_, map)) = self.proj.road.planning.take() else {
            return Task::none();
        };
        let language = self.road_language();
        match result.and_then(|answer| roadplan::parse(&answer, &map)) {
            Ok(mut route) => {
                route.hash = hash;
                route.language = Some(language);
                self.load_road_planned();
                let mut mine = self.proj.road.planned.take().unwrap_or_default();
                let (all, saved) = match &self.proj.derived_dir {
                    Some(store) => levels::keep(store, mine, key, route),
                    None => {
                        mine.insert(key, route);
                        (mine, Ok(()))
                    }
                };
                self.proj.road.planned = Some(all);
                self.proj.road.planned_rev += 1;
                self.status = match saved {
                    Ok(()) => tr!("Route planned").into(),
                    Err(e) => tr!(
                        "Route planned, but it couldn't be saved: {error}",
                        error = crate::i18n::message(&e.to_string())
                    ),
                };
                if self.proj.road.showing {
                    self.resolve_road();
                }
            }
            Err(e) => {
                self.status = tr!("Could not plan the route: {error}", error = e);
                self.proj.road.failed = Some((key, crate::app::tasks::ai_reason(&e)));
            }
        }
        // The reader went on to another level while this one was planned.
        self.auto_plan_road()
    }

    /// Zoom the map to `zoom`, within its bounds, about the point `about`
    /// on its frame (`None`: its middle).
    fn zoom_road(&mut self, zoom: f32, about: Option<iced::Point>) {
        if !zoom.is_finite() {
            return;
        }
        self.proj.road.zoom = ArchZoom {
            zoom: zoom.clamp(ui::ARCH_MIN_ZOOM, ui::ARCH_MAX_ZOOM),
            about,
            fit: false,
        };
    }

    /// How far the map is zoomed as drawn: fitted to its frame, what the
    /// frame made it.
    pub(crate) fn road_zoom_now(&self) -> f32 {
        if self.proj.road.zoom.fit {
            ui::road_shown_zoom()
        } else {
            self.proj.road.zoom.zoom
        }
    }

    /// Whether the zoom keys zoom the roadmap: it is shown, with a level
    /// on it.
    pub(crate) fn zooms_road_page(&self) -> bool {
        self.proj.road.showing && self.proj.road.map.is_some()
    }

    /// Go to the level at `path`: drawn whole, nothing picked.
    fn go_to_road_level(&mut self, path: Vec<Step>) {
        self.proj.road.path = path;
        self.proj.road.pointed = None;
        self.proj.road.zoom = ArchZoom::default();
        self.resolve_road();
    }

    /// Handle a [`RoadMsg`].
    pub(crate) fn update_road(&mut self, message: RoadMsg) -> Task<Message> {
        match message {
            RoadMsg::Show => {
                if self.proj.project.is_none() {
                    return Task::none();
                }
                self.proj.road.showing = true;
                self.proj.arch.showing = false;
                self.proj.overview.showing = false;
                self.proj.stats.showing = false;
                self.proj.weak.showing = false;
                self.proj.glossary.showing = false;
                self.proj.docs.page = None;
                self.proj.plugin_page = None;
                // What the architecture page had written of its levels
                // says what each part is for here too.
                self.load_arch_written();
                // And the routes planned: the level is read by its own.
                self.load_road_planned();
                if self.proj.overview.architecture.is_none()
                    || self.proj.overview.arch_facts.is_none()
                {
                    self.set_architecture();
                } else {
                    self.resolve_road();
                }
                // A file's own level is joined by its calls.
                let calls = self.ensure_call_graph();
                Task::batch([calls, self.auto_plan_road()])
            }
            RoadMsg::Close => {
                self.proj.road.showing = false;
                Task::none()
            }
            RoadMsg::Up(depth) => {
                let mut path = self.proj.road.path.clone();
                path.truncate(depth);
                self.go_to_road_level(path);
                self.auto_plan_road()
            }
            RoadMsg::Enter(n) => {
                let Some(stop) = self
                    .proj
                    .road
                    .map
                    .as_ref()
                    .and_then(|m| m.stops.get(n))
                    .cloned()
                else {
                    return Task::none();
                };
                let Some(path) = stop.enter else {
                    return Task::none();
                };
                let asked = path.len();
                self.go_to_road_level(path);
                if self.proj.road.path.len() < asked {
                    self.status = tr!("{name} has no parts of its own to show", name = stop.name);
                }
                self.auto_plan_road()
            }
            RoadMsg::Point(n) => {
                self.proj.road.pointed = n;
                Task::none()
            }
            RoadMsg::Open(n) => match self.road_opens_at(n) {
                Some((rel, line)) => self.update(Message::Editor(EditorMsg::OpenRel { rel, line })),
                None => Task::none(),
            },
            RoadMsg::Tick(n) => {
                let symbol = self
                    .proj
                    .road
                    .map
                    .as_ref()
                    .and_then(|m| m.stops.get(n))
                    .and_then(|s| Some((s.rel.clone(), s.symbol.as_ref()?.key.clone())));
                match symbol {
                    Some((rel, symbol)) => {
                        self.update(Message::Reading(ReadingMsg::NoteToggleUnderstood {
                            rel,
                            symbol,
                        }))
                    }
                    None => Task::none(),
                }
            }
            RoadMsg::Zoom { zoom, about } => {
                self.zoom_road(zoom, about);
                Task::none()
            }
            RoadMsg::ZoomBy { factor, about } => {
                let zoom = self.road_zoom_now() * factor;
                self.zoom_road(zoom, about);
                Task::none()
            }
            RoadMsg::Plan => {
                self.load_road_planned();
                self.plan_road()
            }
            RoadMsg::Planned {
                seq,
                key,
                hash,
                result,
                ..
            } => self.on_road_planned(seq, key, hash, result),
        }
    }
}
