//! A plugin's view in the sidebar: which one shows, what it built, and
//! when it is built again.
//!
//! A plugin lists its views in `plugin.toml` (`[[view]]`); each is a row of
//! the sidebar's More Views menu and of the palette, after Clew's own.
//! Shown, it is built by the plugin (`Loaded::view`) and drawn by Clew
//! (`ui::plugin_side`); it is built again when the project's files change,
//! when another file is shown (it is told which, and may be of it), when
//! its plugin is replaced, and after a command of its plugin ran — what a
//! row's action did is then in it. Its plugin turned off or removed, the
//! sidebar is the Files view's again.

use super::*;

/// One of the plugins' sidebar views: its plugin's id, and its own.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SideRef {
    pub(crate) plugin: String,
    pub(crate) view: String,
}

/// What a plugin's sidebar view built to, for which files and which copy
/// of the plugin. What it built is kept while it is built again.
#[derive(Debug, Clone, Default)]
pub struct SideView {
    /// The file registry's revision it was asked for at.
    pub(crate) rev: u64,
    /// The copy of the plugin it was asked of.
    pub(crate) fingerprint: String,
    /// The file shown as it was asked for, which it is told.
    pub(crate) file: Option<String>,
    pub(crate) building: bool,
    /// What it built last, as a page is kept: its Markdown parsed and its
    /// code coloured once.
    pub(crate) page: Option<PluginPage>,
    /// What the plugin answered in its own words instead of a view ("No
    /// Tables"): shown in the view's middle, not a failure.
    pub(crate) said: Option<String>,
    /// Why the last build gave nothing, in the reader's language.
    pub(crate) failed: Option<String>,
    /// Set to stop the build running: a view no longer shown is not built
    /// on beside the one that is.
    pub(crate) stop: Option<Arc<AtomicBool>>,
    /// Which build was started last ([`next_build`]): only its result is
    /// this view's.
    pub(crate) serial: u64,
    /// A command of its plugin ran while it was being built: what that
    /// build shows may be from before it, so it is built once more.
    pub(crate) again: bool,
}

/// Where a plugin's sidebar view stands, for the sidebar to draw.
pub(crate) enum SideStatus<'a> {
    /// Asked for, and nothing built before to show meanwhile.
    Building,
    /// The last build gave nothing; why.
    Failed(&'a str),
    /// The plugin answered in its own words instead of a view.
    Said(&'a str),
    /// Built: what it showed last, still shown while it is built again.
    Built(&'a PluginPage),
}

/// A sidebar view's build, back.
pub struct ViewRan {
    pub(crate) outcome: Result<View, Failure>,
    /// The plugin, if this build loaded it.
    pub(crate) loaded: Option<(String, Arc<Loaded>)>,
    pub(crate) log: Vec<HostEvent>,
}

impl std::fmt::Debug for ViewRan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ViewRan")
            .field("outcome", &self.outcome)
            .finish_non_exhaustive()
    }
}

/// A view's title, in the reader's language.
pub(crate) fn view_title(view: &clew_plugin::manifest::ViewDecl) -> String {
    view.title_in(crate::i18n::current().code()).to_string()
}

impl App {
    /// The enabled plugins' sidebar views, in the order their plugins were
    /// first installed (`Plugins::in_order`) and `plugin.toml` lists them:
    /// the rows the sidebar's More Views menu and the palette add after
    /// Clew's own.
    pub(crate) fn plugin_views(&self) -> Vec<(&Installed, &clew_plugin::manifest::ViewDecl)> {
        self.plugins
            .in_order()
            .into_iter()
            .filter(|p| p.record.enabled)
            .flat_map(|p| p.manifest.views.iter().map(move |v| (p, v)))
            .collect()
    }

    /// The plugin view the sidebar shows, while its plugin is installed,
    /// turned on and still lists it.
    pub(crate) fn shown_side(&self) -> Option<(&Installed, &clew_plugin::manifest::ViewDecl)> {
        if self.sidebar != SidebarTab::Plugin {
            return None;
        }
        let side = self.side_plugin.as_ref()?;
        let plugin = self
            .plugins
            .get(&side.plugin)
            .filter(|p| p.record.enabled)?;
        Some((plugin, plugin.manifest.view(&side.view)?))
    }

    /// Where the view shown stands; `None` when no plugin's view shows, or
    /// before its first build was asked for.
    pub(crate) fn side_status(&self) -> Option<SideStatus<'_>> {
        self.shown_side()?;
        let built = self.proj.side_views.get(self.side_plugin.as_ref()?)?;
        Some(match built {
            SideView {
                failed: Some(why), ..
            } => SideStatus::Failed(why),
            SideView {
                said: Some(words), ..
            } => SideStatus::Said(words),
            SideView {
                page: Some(page), ..
            } => SideStatus::Built(page),
            _ => SideStatus::Building,
        })
    }

    /// Show plugin view `side` in the sidebar.
    pub(crate) fn show_side_view(&mut self, side: SideRef) -> Task<Message> {
        if self.side_plugin.as_ref() != Some(&side) {
            // Another view's search is not this one's.
            self.side_search.clear();
        }
        self.side_plugin = Some(side);
        let picked = self.on_sidebar_tab_picked(SidebarTab::Plugin);
        Task::batch([picked, self.sync_side_view().unwrap_or_else(Task::none)])
    }

    /// Every sidebar view of plugin `id` is asked for again when next
    /// shown: a command of its plugin ran, and what it changed is the
    /// view's to show.
    pub(crate) fn side_views_stale(&mut self, id: &str) {
        for (side, view) in self.proj.side_views.iter_mut() {
            if side.plugin != id {
                continue;
            }
            if view.building {
                // The build running may have read what the command then
                // changed: built once more when it ends.
                view.again = true;
            } else {
                view.rev = u64::MAX;
            }
        }
    }

    /// Stop the sidebar views being built, but `keep`: not shown any more
    /// (or their project left), each is asked for again when next shown.
    pub(crate) fn stop_side_builds(&mut self, keep: Option<&SideRef>) {
        for (side, view) in self.proj.side_views.iter_mut() {
            if !view.building || keep == Some(side) {
                continue;
            }
            if let Some(stop) = view.stop.take() {
                stop.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            view.building = false;
            view.again = false;
            view.rev = u64::MAX;
        }
    }

    /// Keep the plugin view shown in step with what it is of: gone with
    /// its plugin, and built for the project's files and the plugin's copy
    /// as they are now. Looked at after every update, as the other views
    /// that follow the project are.
    pub(crate) fn sync_side_view(&mut self) -> Option<Task<Message>> {
        if self.sidebar != SidebarTab::Plugin {
            self.stop_side_builds(None);
            return None;
        }
        let Some((plugin, decl)) = self.shown_side() else {
            // Its plugin turned off or removed, or the view dropped by a
            // new build: nothing of it to show, and no row to come back
            // by. The sidebar is the Files view's again.
            self.stop_side_builds(None);
            self.sidebar = SidebarTab::Files;
            self.side_plugin = None;
            self.side_search.clear();
            return None;
        };
        // Its search, named for it in the reader's language.
        let hint = tr!("Search {view}", view = view_title(decl));
        let fingerprint = plugin.record.fingerprint.clone();
        let record = plugin.record.clone();
        let record_id = plugin.id.clone();
        let view = decl.id.clone();
        if self.side_hint != hint {
            self.side_hint = hint;
        }
        let side = self.side_plugin.clone()?;
        self.stop_side_builds(Some(&side));
        // Built for a project, while it can be seen.
        if !self.show_left_sidebar || self.proj.project.is_none() {
            return None;
        }
        let rev = self.proj.registry.revision();
        // The file shown, which the view is told: not the caret or what
        // is selected, which move without it being built again.
        let file = self
            .active_viewer()
            .map(|v| v.rel.clone())
            .filter(|rel| !rel.is_empty());
        if let Some(v) = self.proj.side_views.get(&side)
            && v.fingerprint == fingerprint
            && (v.building || (v.rev == rev && v.file == file))
        {
            return None;
        }
        let entry = self.proj.side_views.entry(side.clone()).or_default();
        if entry.fingerprint != fingerprint {
            // Another copy of the plugin: what the last one built is not
            // this one's, and a build of the last one still going stops.
            if let Some(stop) = entry.stop.take() {
                stop.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            *entry = SideView {
                fingerprint: fingerprint.clone(),
                ..Default::default()
            };
        }
        entry.rev = rev;
        entry.file.clone_from(&file);
        let prepared = match (self.project_host(), self.plugin_runtime(), data()) {
            (Some(host), Ok(runtime), Ok(data)) => Ok((host, runtime, data)),
            (None, ..) => Err(tr!("open a project to build it").to_string()),
            (_, Err(why), _) | (_, _, Err(why)) => Err(why),
        };
        let entry = self.proj.side_views.get_mut(&side).expect("just made");
        let (host, runtime, data) = match prepared {
            Ok(prepared) => prepared,
            Err(why) => {
                entry.failed = Some(why);
                return None;
            }
        };
        entry.building = true;
        let stop = Arc::new(AtomicBool::new(false));
        entry.stop = Some(stop.clone());
        let serial = next_build();
        entry.serial = serial;
        let loaded = self.plugins.loaded.get(&fingerprint).cloned();
        let stamp = self.stamp();
        let done_fp = fingerprint.clone();
        Some(Task::perform(
            async move {
                let handle = tokio::runtime::Handle::current();
                tokio::task::spawn_blocking(move || {
                    if let Some(why) = withdrawn(&data, &record_id, &record) {
                        return ViewRan {
                            outcome: Err(Failure::Stopped(why.to_string())),
                            loaded: None,
                            log: Vec::new(),
                        };
                    }
                    let host = host(handle).with_stop(stop);
                    let host = host.with_settings(record.settings.clone());
                    let host = Arc::new(host.with_tokens(data.clone(), record_id));
                    let (loaded, fresh) = match loaded {
                        Some(loaded) => (loaded, false),
                        None => match load(&runtime, &data, &record) {
                            Ok(loaded) => (Arc::new(loaded), true),
                            Err(why) => {
                                return ViewRan {
                                    outcome: Err(Failure::Stopped(why)),
                                    loaded: None,
                                    log: Vec::new(),
                                };
                            }
                        },
                    };
                    let outcome =
                        loaded.view(host.clone(), &view, file.as_deref(), Limits::COMMAND);
                    ViewRan {
                        outcome,
                        loaded: fresh.then(|| (record.fingerprint.clone(), loaded)),
                        log: host.take_events(),
                    }
                })
                .await
                .unwrap_or_else(|_| ViewRan {
                    outcome: Err(Failure::Stopped(
                        tr!("the plugin's run failed unexpectedly").to_string(),
                    )),
                    loaded: None,
                    log: Vec::new(),
                })
            },
            move |ran| {
                Message::Plugin(PluginMsg::SideBuilt {
                    stamp: stamp.clone(),
                    side: side.clone(),
                    rev,
                    fingerprint: done_fp.clone(),
                    serial,
                    ran: Arc::new(std::sync::Mutex::new(Some(ran))),
                })
            },
        ))
    }

    /// A sidebar view's build ended: kept if it is still for the copy of
    /// the plugin installed, and the build last asked for.
    pub(super) fn on_side_built(
        &mut self,
        side: SideRef,
        rev: u64,
        fingerprint: String,
        serial: u64,
        ran: ViewRan,
    ) -> Task<Message> {
        // Its plugin removed while it was built — which stopped it, the
        // view gone with the plugin: what it saved after the removal took
        // its store goes too. A later install of the same id found it.
        if self.plugins.get(&side.plugin).is_none() {
            removed_store_of(&side.plugin);
        }
        // Stopped because it was no longer shown: nothing to say of it,
        // and built again when next shown — unless a newer build runs.
        if matches!(&ran.outcome, Err(Failure::Stopped(why)) if why == clew_plugin::runtime::STOPPED_BY_USER)
        {
            if let Some(entry) = self
                .proj
                .side_views
                .get_mut(&side)
                .filter(|v| v.fingerprint == fingerprint && v.serial == serial)
                && !entry.building
            {
                entry.rev = u64::MAX;
            }
            return Task::none();
        }
        // A build of a copy replaced meanwhile: what it printed, and its
        // loaded code, are not the new copy's.
        let current = self
            .plugins
            .get(&side.plugin)
            .is_some_and(|p| p.record.fingerprint == fingerprint);
        if current {
            self.plugins.hear(&side.plugin, ran.log);
            if let Some((fp, loaded)) = ran.loaded {
                self.plugins.loaded.insert(fp, loaded);
            }
        }
        let Some(entry) = self
            .proj
            .side_views
            .get_mut(&side)
            .filter(|v| v.fingerprint == fingerprint && v.serial == serial)
        else {
            // A newer build is the one it waits for, or the copy changed.
            return Task::none();
        };
        entry.building = false;
        entry.stop = None;
        // Not built at all: turned off, removed or replaced since this
        // window read the list. The list is read again, which takes the
        // view away or builds the new copy's.
        if let Err(failure) = &ran.outcome
            && is_withdrawn(failure)
        {
            if matches!(failure, Failure::Stopped(why) if why == WITHDRAWN[3]) {
                // The list unreadable: said where the view is, and built
                // again when the files change — not asked for again at
                // once, and refused again.
                entry.failed = Some(failure_words(failure));
                entry.rev = rev;
            } else {
                entry.rev = u64::MAX;
            }
            return self.reload_plugins();
        }
        if !current {
            entry.rev = u64::MAX;
            return Task::none();
        }
        // A command of its plugin ran meanwhile: shown as built, then
        // built once more (the `sync_side_view` below).
        entry.rev = if std::mem::take(&mut entry.again) {
            u64::MAX
        } else {
            rev
        };
        let name = self
            .plugins
            .get(&side.plugin)
            .map(Installed::name)
            .unwrap_or_default();
        let entry = self.proj.side_views.get_mut(&side).expect("kept above");
        match ran.outcome {
            Ok(view) => {
                let mut page = PluginPage::new(side.plugin.clone(), name, view);
                // Built again, its tables are in the order they were put in.
                if let Some(before) = entry.page.take() {
                    page.keep_choices(&before, true);
                }
                entry.page = Some(page);
                entry.failed = None;
                entry.said = None;
                self.plugins.damaged.remove(&side.plugin);
            }
            // Why it shows nothing, in its own words, is its answer: it
            // works, and what it showed before is not what it says now.
            Err(Failure::Plugin(said)) => {
                entry.said = Some(said.clone());
                entry.failed = None;
                entry.page = None;
                self.plugins.note(&side.plugin, Level::Info, said);
                self.plugins.damaged.remove(&side.plugin);
            }
            Err(failure) => {
                let words = failure_words(&failure);
                entry.failed = Some(words.clone());
                entry.said = None;
                entry.page = None;
                if matches!(&failure, Failure::Stopped(why) if why == clew_plugin::store::CHANGED) {
                    self.plugins.damaged.insert(side.plugin.clone());
                }
                self.plugins.note(&side.plugin, Level::Error, words);
            }
        }
        // The project moved while it was built: built again for it.
        self.sync_side_view().unwrap_or_else(Task::none)
    }

    /// What row `row` of block `block` of `view` does when pressed: the
    /// command it runs, else the place it opens.
    pub(crate) fn row_press(view: &View, block: usize, row: usize) -> Option<RowPress> {
        use clew_plugin::runtime::Block;
        let mut link = None;
        let block = clew_plugin::runtime::all_blocks(view).nth(block)?;
        let (action, at) = match block {
            Block::Items(items) | Block::Index(clew_plugin::runtime::Index { items, .. }) => {
                let item = items.get(row)?;
                link = item.link.clone();
                (item.action.clone(), item.at.clone())
            }
            Block::Tree(rows) => {
                let r = rows.get(row)?;
                (r.action.clone(), r.at.clone())
            }
            Block::Table(table) => {
                let r = table.rows.get(row)?;
                link = r.link.clone();
                (r.action.clone(), r.at.clone())
            }
            Block::Tiles(tiles) => (tiles.tiles.get(row)?.action.clone(), None),
            Block::Stats(stats) => (stats.get(row)?.action.clone(), None),
            Block::Diagram(diagram) => {
                let card = diagram.cards.get(row)?;
                (card.action.clone(), card.at.clone())
            }
            Block::Code(code) => (None, code.at.clone()),
            _ => (None, None),
        };
        match (action, at) {
            (Some(action), _) => Some(RowPress::Run(action)),
            (None, Some(at)) => Some(RowPress::Open(at)),
            (None, None) => link.map(RowPress::Link),
        }
    }

    /// Run what a row's action names: a command of plugin `id`, given what
    /// the row gives it — and what the user types, where the action asks for
    /// it; never asked for what the command asks of the user in the palette.
    /// `on`: the page it is on ([`PluginPage::serial`]), where it is on one.
    pub(super) fn run_row_action(
        &mut self,
        id: &str,
        action: clew_plugin::runtime::Action,
        on: Option<u64>,
    ) -> Task<Message> {
        let run = Again {
            id: id.to_string(),
            command: action.command,
            input: Some(action.input.unwrap_or_default()),
            at: None,
            context: None,
            row: true,
            shows: action.only_shows,
        };
        let press = Press { run, on };
        let Some(asks) = action.ask else {
            return self.run_plugin(press);
        };
        let Some((plugin, _)) = self.able_to_run(&press.run) else {
            return Task::none();
        };
        self.plugins.prompt = Some(Prompt {
            press,
            title: plugin.name(),
            asks,
            text: String::new(),
        });
        iced::widget::operation::focus(crate::ui::plugin_prompt_id())
    }

    /// Whether what is on screen is a plugin's page with a search at its
    /// head: what Find finds in.
    pub(crate) fn page_search_on_screen(&self) -> bool {
        let page = self.proj.plugin_page.as_ref();
        page.is_some_and(|page| crate::ui::pagesearch::index_of(page).is_some())
            && self.proj.overlay.is_none()
            && !self.settings.open
    }

    /// A choice, a tool or a panel of the page shown was pressed.
    pub(super) fn press_on_page(&mut self, pressed: Pressed) -> Task<Message> {
        let Some((id, action)) = self.proj.plugin_page.as_ref().and_then(|page| {
            let action = page_action(&page.view, pressed)?;
            Some((page.id.clone(), action.clone()))
        }) else {
            return Task::none();
        };
        self.run_row_action(&id, action, self.page_shown())
    }
}

/// The panels of a page showing `view`, as their places are counted.
pub(super) fn panels(view: &View) -> impl Iterator<Item = &clew_plugin::runtime::Panel> {
    let rows = view.board.iter().flat_map(|board| &board.rows);
    let columns = rows.flat_map(|row| &row.columns);
    columns.flat_map(|column| &column.panels)
}

/// What pressing `pressed` on a page showing `view` runs.
fn page_action(view: &View, pressed: Pressed) -> Option<&clew_plugin::runtime::Action> {
    let board = view.board.as_ref()?;
    let panel = |n: usize| panels(view).nth(n);
    match pressed {
        Pressed::Choice(None, n) => Some(&board.choices.get(n)?.action),
        Pressed::Choice(Some(at), n) => Some(&panel(at)?.choices.get(n)?.action),
        Pressed::Tool(None, n) => Some(&board.tools.get(n)?.action),
        Pressed::Tool(Some(at), n) => Some(&panel(at)?.tools.get(n)?.action),
        Pressed::Panel(at) => panel(at)?.action.as_ref(),
    }
}

/// What a row of a plugin's page or sidebar view does when pressed.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum RowPress {
    /// Run a command of its plugin.
    Run(clew_plugin::runtime::Action),
    /// Open a place in the project.
    Open(clew_plugin::runtime::Location),
    /// Open a page of the web, once the user has seen its address.
    Link(String),
}
