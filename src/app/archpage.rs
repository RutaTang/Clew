//! The architecture page: the project as a whole inside its boundary,
//! between who uses it and what it is built on — and each of its parts, a
//! click in, drawn the same way ([`crate::archlevel`]). Beside the
//! diagram, how the level shown works, as the model writes it
//! ([`crate::archhow`]), and what the box picked is.
//!
//! Its messages, [`ArchMsg`], arrive through `App::update_arch`.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use clew_core::kept::Kept;

use crate::app::prelude::*;
use crate::app::state::{ArchZoom, Unused};
use crate::archhow;
use crate::archlevel::{self, Frame, Level, Step};
use crate::*;

/// The most the model writes of a level, in tokens.
const WRITE_TOKENS: u32 = 2048;

/// The architecture page.
#[derive(Debug, Default)]
pub struct ArchPage {
    /// The page covers the code.
    pub(crate) showing: bool,
    /// The way in to the level shown, from the whole project.
    pub(crate) path: Vec<Step>,
    /// The project's frame, read off the overview's architecture at the
    /// revision `root_rev`.
    root: Option<Arc<Frame>>,
    root_rev: u64,
    /// The frames read inside components, by the path to them: a
    /// component's files read again only once the project changed.
    frames: HashMap<Vec<Step>, Arc<Frame>>,
    /// The level shown.
    pub(crate) level: Option<Arc<Level>>,
    /// Its revision (`ui::next_layout_rev`): what tells the diagram's
    /// layout and hover it is another.
    pub(crate) level_rev: u64,
    /// The names of the levels on the way to it, the whole project's first.
    pub(crate) trail: Vec<String>,
    /// The box the side panel says: the one picked last, by a click.
    pub(crate) pointed: Option<usize>,
    /// How far the diagram is zoomed.
    pub(crate) zoom: ArchZoom,
    /// What the model wrote of each level, by its key
    /// ([`archhow::key`]); `None` until read from the store.
    pub(crate) written: Option<BTreeMap<String, archhow::Written>>,
    /// The store is one this clew must leave alone: what the model writes is
    /// the run's alone, and is written only where asked for.
    pub(crate) unkept: bool,
    /// The level the model is writing of, by its key, and the level as it
    /// was asked of: what its answer is read by.
    pub(crate) writing: Option<(String, Arc<Level>)>,
    /// The writing asked for last (`ArchMsg::Written`'s `seq`).
    pub(crate) seq: u64,
    /// Why writing the level of the key failed.
    pub(crate) failed: Option<(String, String)>,
    /// The side panel's "How It Works" is folded: the parts under it come
    /// up to the top. Kept from level to level, as the reader left it.
    pub(crate) how_folded: bool,
}

impl ArchPage {
    /// The key of the level shown.
    pub(crate) fn key(&self) -> String {
        archhow::key(&self.path)
    }

    /// What the model wrote of the level shown.
    pub(crate) fn written_here(&self) -> Option<&archhow::Written> {
        self.written.as_ref()?.get(&self.key())
    }

    /// Whether the model is writing of the level shown.
    pub(crate) fn writing_here(&self) -> bool {
        self.writing.as_ref().is_some_and(|(k, _)| *k == self.key())
    }
}

impl App {
    /// The overview's groups, as the system's level gathers its parts by.
    fn arch_groups(&self) -> Vec<(String, Vec<String>)> {
        self.proj
            .overview
            .content
            .as_ref()
            .map(|o| {
                o.groups
                    .iter()
                    .map(|g| (g.name.clone(), g.members.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The project's name, as the whole project's level is titled.
    pub(crate) fn arch_project_name(&self) -> String {
        self.proj
            .project
            .as_ref()
            .and_then(|p| p.root.file_name())
            .and_then(|s| s.to_str())
            .unwrap_or("project")
            .to_string()
    }

    /// The level the architecture's `path` leads to, read: each component
    /// on the way read from its own files, once. With it, the names of
    /// the levels on the way, the frame its boxes inside are of, and how
    /// many steps of `path` led somewhere: a step that leads nowhere now —
    /// the project changed, or a part is one file — ends the way there.
    /// `None` with no architecture read.
    pub(crate) fn arch_level_at(
        &mut self,
        path: &[Step],
    ) -> Option<(Level, Vec<String>, Arc<Frame>, usize)> {
        let arch = self.proj.overview.architecture.clone()?;
        let facts = self.proj.overview.arch_facts.clone().unwrap_or_default();
        let rev = self.proj.overview.arch_rev;
        if self.proj.arch.root.is_none() || self.proj.arch.root_rev != rev {
            let files: Vec<&str> = facts.files.iter().map(String::as_str).collect();
            self.proj.arch.root = Some(Arc::new(Frame::new((*arch).clone(), &files)));
            self.proj.arch.root_rev = rev;
            self.proj.arch.frames.clear();
        }
        let root = self.proj.arch.root.clone()?;
        let groups = self.arch_groups();
        let name = self.arch_project_name();
        let read = self.architecture_reader();
        let mut level = archlevel::system(&name, &root, &groups);
        let mut trail = vec![name];
        let mut frame = root.clone();
        // The outside of the project reaches the levels of what it uses.
        let mut outside = true;
        let mut valid = 0;
        for (k, step) in path.iter().enumerate() {
            match step {
                Step::Group(g) if k == 0 => match archlevel::group(&root, &groups, g) {
                    Some(l) => level = l,
                    None => break,
                },
                Step::Group(_) => break,
                Step::Part { name, rel } => {
                    let Some(c) = archlevel::find(&frame, name, rel) else {
                        break;
                    };
                    let at = path[..=k].to_vec();
                    let inner = match self.proj.arch.frames.get(&at) {
                        Some(f) => f.clone(),
                        None => match archlevel::read_inside(&facts, &frame, c, &read) {
                            Some(f) => {
                                let f = Arc::new(f);
                                self.proj.arch.frames.insert(at.clone(), f.clone());
                                f
                            }
                            None => break,
                        },
                    };
                    outside = outside && archlevel::reaches(&frame, c);
                    level = archlevel::part(&frame, c, &inner, &facts, &at, outside);
                    frame = inner;
                }
            }
            trail.push(level.title.clone());
            valid = k + 1;
        }
        Some((level, trail, frame, valid))
    }

    /// The level the page's path leads to, read ([`App::arch_level_at`]):
    /// a step that leads nowhere now ends the path there.
    pub(crate) fn resolve_arch_level(&mut self) {
        let path = self.proj.arch.path.clone();
        let Some((level, trail, _, valid)) = self.arch_level_at(&path) else {
            self.proj.arch.level = None;
            self.proj.arch.level_rev = ui::next_layout_rev();
            return;
        };
        let page = &mut self.proj.arch;
        page.path.truncate(valid);
        page.trail = trail;
        let level = Arc::new(level);
        if page.level.as_deref() != Some(&*level) {
            page.level = Some(level);
            page.level_rev = ui::next_layout_rev();
            page.pointed = None;
        }
    }

    /// Read what the model wrote of the project's levels, once.
    pub(crate) fn load_arch_written(&mut self) {
        if self.proj.arch.written.is_some() {
            return;
        }
        let (written, kept) = self.load_levels();
        self.proj.arch.written = Some(written);
        self.proj.arch.unkept = !kept;
    }

    /// What the model wrote of the project's levels, as its store keeps it,
    /// and whether more can be kept there: one to be left alone is said.
    pub(crate) fn load_levels<T>(&mut self) -> (BTreeMap<String, T>, bool)
    where
        levels::Levels<T>: Kept + Default,
    {
        let Some(store) = &self.proj.derived_dir else {
            return (BTreeMap::new(), true);
        };
        match levels::load(store) {
            Ok(levels) => (levels, true),
            Err(e) => {
                let mut unused = Unused::default();
                unused.add(&store.join(levels::Levels::<T>::FILE), &e);
                self.status = unused.said().unwrap_or_default();
                (BTreeMap::new(), false)
            }
        }
    }

    /// Zoom the diagram to `zoom`, within its bounds, about the point
    /// `about` on its frame (`None`: its middle).
    fn zoom_arch(&mut self, zoom: f32, about: Option<iced::Point>) {
        if !zoom.is_finite() {
            return;
        }
        self.proj.arch.zoom = ArchZoom {
            zoom: zoom.clamp(ui::ARCH_MIN_ZOOM, ui::ARCH_MAX_ZOOM),
            about,
            fit: false,
        };
    }

    /// How far the diagram is zoomed as drawn: fitted to its frame, what
    /// the frame made it.
    pub(crate) fn arch_zoom_now(&self) -> f32 {
        if self.proj.arch.zoom.fit {
            ui::arch_shown_zoom()
        } else {
            self.proj.arch.zoom.zoom
        }
    }

    /// Whether the zoom keys zoom the architecture page's diagram: it is
    /// shown, with a level on it.
    pub(crate) fn zooms_arch_page(&self) -> bool {
        self.proj.arch.showing && self.proj.arch.level.is_some()
    }

    /// Go to the level at `path`: drawn whole, nothing picked.
    pub(crate) fn go_to_arch_level(&mut self, path: Vec<Step>) {
        self.proj.arch.path = path;
        self.proj.arch.pointed = None;
        self.proj.arch.zoom = ArchZoom::default();
        self.resolve_arch_level();
    }

    /// Box `n` of the level shown.
    fn arch_node(&self, n: usize) -> Option<archlevel::Node> {
        self.proj.arch.level.as_ref()?.nodes.get(n).cloned()
    }

    /// Write how the level shown works, unasked, where nothing is written
    /// of it yet: once the project is explained — Explain All run, the AI
    /// chosen for it — and a key is set. A level opened read "Not explained
    /// yet." until its ✦ was pressed, each one. Not while another level is
    /// being written (its answer, paid for, would be dropped: it is written
    /// once that one lands), nor again where writing this one failed — its
    /// ✦ tries again. What is written is kept: a level is written once, and
    /// not unasked where it could not be ([`ArchPage::unkept`]), which would
    /// pay for it again at every run.
    pub(crate) fn auto_write_arch_level(&mut self) -> Task<Message> {
        self.load_arch_written();
        let page = &self.proj.arch;
        if !page.showing || page.level.is_none() || page.writing.is_some() {
            return Task::none();
        }
        let key = page.key();
        if page.unkept
            || page.written.as_ref().is_some_and(|w| w.contains_key(&key))
            || page.failed.as_ref().is_some_and(|(k, _)| *k == key)
        {
            return Task::none();
        }
        if self.proj.explain.cache.is_empty()
            || self.explaining_all()
            || !self.llm_available
            || self.llm_config().is_none()
        {
            return Task::none();
        }
        self.write_arch_level()
    }

    /// Have the model write how the level shown works, in the overview's
    /// language (else the interface's).
    fn write_arch_level(&mut self) -> Task<Message> {
        let Some(level) = self.proj.arch.level.clone() else {
            return Task::none();
        };
        if self.proj.arch.writing_here() {
            return Task::none();
        }
        let cfg = match self.require_llm() {
            Ok(cfg) => cfg,
            Err(ask_for_key) => return ask_for_key,
        };
        let what = self.proj.overview.content.as_ref().map(|o| o.what.clone());
        let prompt = archhow::prompt(
            &self.arch_project_name(),
            &self.proj.arch.trail,
            &level,
            what.as_deref(),
        );
        let hash = incremental::content_hash(prompt.as_bytes());
        let language = self
            .proj
            .overview
            .content
            .as_ref()
            .and_then(|o| o.language.clone())
            .unwrap_or_else(|| crate::i18n::current().english_name().to_string());
        let system = self.about_the_project(&archhow::system(&language));
        let key = self.proj.arch.key();
        self.proj.arch.seq += 1;
        let seq = self.proj.arch.seq;
        self.proj.arch.writing = Some((key.clone(), level));
        self.proj.arch.failed = None;
        self.status = tr!("Writing how it works…").into();
        let ai = self.ai_client();
        let stamp = self.stamp();
        Task::perform(
            async move {
                ai.complete(
                    cfg,
                    crate::app::usage::ARCHITECTURE,
                    &system,
                    prompt,
                    WRITE_TOKENS,
                )
                .await
            },
            move |result| {
                Message::Arch(ArchMsg::Written {
                    stamp: stamp.clone(),
                    seq,
                    key: key.clone(),
                    hash,
                    result,
                })
            },
        )
    }

    /// The model's answer for the level `key`, written from a prompt
    /// hashed `hash`: kept, and shown where that level is.
    fn on_arch_written(
        &mut self,
        seq: u64,
        key: String,
        hash: incremental::Version,
        result: Result<String, String>,
    ) -> Task<Message> {
        if seq != self.proj.arch.seq {
            return Task::none();
        }
        let Some((_, level)) = self.proj.arch.writing.take() else {
            return Task::none();
        };
        let language = self
            .proj
            .overview
            .content
            .as_ref()
            .and_then(|o| o.language.clone())
            .unwrap_or_else(|| crate::i18n::current().english_name().to_string());
        match result.and_then(|answer| archhow::parse(&answer, &level)) {
            Ok(mut written) => {
                written.hash = hash;
                written.language = Some(language);
                self.load_arch_written();
                let mut mine = self.proj.arch.written.take().unwrap_or_default();
                let (all, saved) = match &self.proj.derived_dir {
                    Some(store) => levels::keep(store, mine, key, written),
                    None => {
                        mine.insert(key, written);
                        (mine, Ok(()))
                    }
                };
                self.proj.arch.written = Some(all);
                self.status = match saved {
                    Ok(()) => tr!("Architecture explained").into(),
                    Err(e) => tr!(
                        "Architecture explained, but it couldn't be saved: {error}",
                        error = crate::i18n::message(&e.to_string())
                    ),
                };
            }
            Err(e) => {
                self.status = tr!("Could not explain the architecture: {error}", error = e);
                self.proj.arch.failed = Some((key, crate::app::tasks::ai_reason(&e)));
            }
        }
        // The reader went on to another level while this one was written.
        self.auto_write_arch_level()
    }

    /// Walk through `node`: the library's walkthrough of it, else one
    /// written for it.
    fn walk_arch_node(&mut self, node: &archlevel::Node) -> Task<Message> {
        let Some(scope) = node.walk.clone() else {
            return Task::none();
        };
        if self.proj.walk.library.iter().any(|w| w.scope == scope) {
            self.update(Message::Walk(WalkMsg::Open(scope)))
        } else {
            self.update(Message::Walk(WalkMsg::Generate(scope)))
        }
    }

    /// Handle an [`ArchMsg`].
    pub(crate) fn update_arch(&mut self, message: ArchMsg) -> Task<Message> {
        match message {
            ArchMsg::Show => {
                if self.proj.project.is_none() {
                    return Task::none();
                }
                self.proj.arch.showing = true;
                self.proj.road.showing = false;
                self.proj.overview.showing = false;
                self.proj.stats.showing = false;
                self.proj.weak.showing = false;
                self.proj.glossary.showing = false;
                self.proj.docs.page = None;
                self.proj.plugin_page = None;
                self.load_arch_written();
                // Drawn from the imports, there before anything is written
                // about it; read again where the project changed since.
                if self.proj.overview.architecture.is_none()
                    || self.proj.overview.arch_facts.is_none()
                {
                    self.set_architecture();
                } else {
                    self.resolve_arch_level();
                }
                // A text's chapters are joined by what they refer to.
                let architecture = self.proj.overview.architecture.as_ref();
                let calls = match architecture.is_some_and(|read| read.of_texts) {
                    true => self.ensure_call_graph(),
                    false => Task::none(),
                };
                Task::batch([calls, self.auto_write_arch_level()])
            }
            ArchMsg::Close => {
                self.proj.arch.showing = false;
                Task::none()
            }
            ArchMsg::Up(depth) => {
                let mut path = self.proj.arch.path.clone();
                path.truncate(depth);
                self.go_to_arch_level(path);
                self.auto_write_arch_level()
            }
            ArchMsg::Enter(n) => {
                let Some(node) = self.arch_node(n) else {
                    return Task::none();
                };
                let Some(path) = node.enter.clone() else {
                    return Task::none();
                };
                let asked = path.len();
                self.go_to_arch_level(path);
                if self.proj.arch.path.len() < asked {
                    self.status = tr!(
                        "{name} has no parts of its own to show",
                        name = node.name.clone()
                    );
                }
                self.auto_write_arch_level()
            }
            ArchMsg::Point(n) => {
                self.proj.arch.pointed = n;
                Task::none()
            }
            ArchMsg::Open(n) => {
                let Some(rel) = self.arch_node(n).and_then(|node| node.open) else {
                    return Task::none();
                };
                self.update(Message::Editor(EditorMsg::OpenRel { rel, line: None }))
            }
            ArchMsg::Walk(n) => match self.arch_node(n) {
                Some(node) => self.walk_arch_node(&node),
                None => Task::none(),
            },
            ArchMsg::Zoom { zoom, about } => {
                self.zoom_arch(zoom, about);
                Task::none()
            }
            ArchMsg::ZoomBy { factor, about } => {
                let zoom = self.arch_zoom_now() * factor;
                self.zoom_arch(zoom, about);
                Task::none()
            }
            ArchMsg::FoldHow => {
                self.proj.arch.how_folded = !self.proj.arch.how_folded;
                Task::none()
            }
            ArchMsg::Write => {
                // What is written is shown as it comes: not folded away.
                self.proj.arch.how_folded = false;
                self.write_arch_level()
            }
            ArchMsg::Written {
                seq,
                key,
                hash,
                result,
                ..
            } => self.on_arch_written(seq, key, hash, result),
        }
    }
}
