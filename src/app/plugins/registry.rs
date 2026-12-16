//! The plugin registry in Settings → Plugins: the plugins other people
//! listed, read when that page opens, and one of them installed or
//! updated.
//!
//! The list comes from `clew_plugin::registry`. Installing one downloads
//! its file, which is taken only if it is the file listed, and then asks as
//! installing a file does ([`App::offer_install`]): what the card says is
//! read from the file, never from the list.
//!
//! A plugin installed from here is kept up to date with nobody asked, until
//! the user turns that off on its page: as Clew starts, and whenever the
//! list is read, a later version listed is downloaded and takes the place of
//! the one installed ([`App::update_unasked`]) — where it asks for nothing
//! new (`clew_plugin::store::Record::may_update`) and loads. Any other is
//! offered on the plugin's row, and asked about.

use std::time::{Duration, Instant};

use clew_plugin::registry::{self, Listing};

use super::*;

/// How long a list read stands before opening the page reads it again.
const FRESH: Duration = Duration::from_secs(5 * 60);

/// The registry's list, as this window has read it.
pub struct Registry {
    /// Where the list is; `None` in a test that serves none, which is then
    /// off the network.
    pub(crate) address: Option<String>,
    /// The plugins listed: the list read last, or the copy kept of it.
    /// `None` until one is read.
    pub(crate) listed: Option<Vec<Listing>>,
    pub(crate) reading: bool,
    /// When the list was last read.
    read_at: Option<Instant>,
    /// Why the last reading of it gave nothing. Shown only where there is
    /// no list to show.
    pub(crate) failed: Option<String>,
    /// The listed plugins being downloaded, by id.
    pub(crate) getting: HashSet<String>,
    /// Why a listed plugin's file was not taken, by id, until it is asked
    /// for again.
    pub(crate) refused: HashMap<String, String>,
    /// What is typed in the page's search, of the plugins installed and
    /// the ones listed.
    pub(crate) query: String,
    /// Later versions are being installed with nobody asked.
    updating: bool,
    /// The versions that could not be installed so, by their files' digests:
    /// each is offered on its plugin's row, and not tried again unasked by
    /// this window.
    left_to_user: HashSet<String>,
}

/// A later version of plugin `id`, installed with nobody asked, or why not.
#[derive(Debug, Clone)]
pub struct Updated {
    id: String,
    version: String,
    /// The file's digest, as it is listed.
    sha256: String,
    result: Result<(), String>,
}

/// Looked for once a process, as the first of its windows opens: every
/// window opens its own `App`.
static LOOKED: AtomicBool = AtomicBool::new(false);

impl Default for Registry {
    fn default() -> Self {
        Registry {
            address: (!cfg!(test)).then(registry::index_url),
            listed: None,
            reading: false,
            read_at: None,
            failed: None,
            getting: HashSet::new(),
            refused: HashMap::new(),
            query: String::new(),
            updating: false,
            left_to_user: HashSet::new(),
        }
    }
}

impl Registry {
    /// Settings closes, or shows another page: what the page was searched
    /// for goes, and what was said under its rows has been read.
    pub(crate) fn leave(&mut self) {
        self.query.clear();
        self.refused.clear();
    }
}

/// What can be done with a listed plugin here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Offer {
    /// Not installed.
    Install,
    /// Another plugin has its id — one an agent made, a file picked, or one
    /// from another repository — and stays until the user removes it.
    Taken,
    /// Installed from the registry, which lists a later version now, for
    /// the user to say.
    Update,
    /// Installed; a later version listed takes its place by itself.
    Installed,
    /// Built for a later Clew's plugin API.
    NeedsNewerClew,
}

impl Plugins {
    /// What can be done with `listing`.
    pub(crate) fn offer_of(&self, listing: &Listing) -> Offer {
        let runs = |offer| match listing.runs_here() {
            true => offer,
            false => Offer::NeedsNewerClew,
        };
        let Some(p) = self.get(&listing.id) else {
            return runs(Offer::Install);
        };
        let from = Source::Registry(listing.download.clone());
        if p.record.is_another(&listing.sha256, &from) {
            return Offer::Taken;
        }
        if p.record.sha256 == listing.sha256 {
            // Its copy changed on disk: installed again, it is made anew.
            return match self.damaged.contains(&p.id) {
                true => runs(Offer::Install),
                false => Offer::Installed,
            };
        }
        let newer = listing.newer_than(&p.manifest.plugin.version);
        match newer && !self.updates_itself(p, listing) {
            true => runs(Offer::Update),
            false => Offer::Installed,
        }
    }

    /// Whether `listing` is a later version of `plugin` that takes its
    /// place with nobody asked.
    fn updates_itself(&self, plugin: &Installed, listing: &Listing) -> bool {
        let lang = crate::i18n::current().code();
        listing.id == plugin.id
            && listing.runs_here()
            && !self.registry.left_to_user.contains(&listing.sha256)
            && plugin.record.may_update(clew_plugin::store::Offered {
                from: &listing.download,
                version: &listing.version,
                needs: listing.needs(),
                manifest: None,
                name: &listing.name,
                name_here: listing.name_in(lang),
                lang,
            })
    }

    /// The later version of `plugin` the registry lists, if it came from
    /// there, this Clew runs it, and it is the user's to say.
    pub(crate) fn update_of(&self, plugin: &Installed) -> Option<&Listing> {
        self.registry
            .listed
            .iter()
            .flatten()
            .find(|l| l.id == plugin.id)
            .filter(|l| self.offer_of(l) == Offer::Update)
    }
}

impl Installed {
    /// Whether each of `words` (lower-case) is in its name, its
    /// description, its id or the titles of what it adds, in the reader's
    /// language or as its author wrote them: the search of Settings →
    /// Plugins, as [`Listing::has_words`] is of the ones listed.
    pub(crate) fn has_words(&self, words: &[String]) -> bool {
        let plugin = &self.manifest.plugin;
        let mut said = vec![
            self.id.clone(),
            self.name(),
            self.description(),
            plugin.name.clone(),
            plugin.description.clone(),
        ];
        for c in &self.manifest.commands {
            said.extend([c.title.clone(), command_title(c)]);
        }
        for v in &self.manifest.views {
            said.extend([v.title.clone(), view_title(v)]);
        }
        let lang = crate::i18n::current().code();
        for g in &self.manifest.graphs {
            said.extend([g.title.clone(), g.title_in(lang).to_string()]);
        }
        let said = said.join("\n").to_lowercase();
        words.iter().all(|word| said.contains(word.as_str()))
    }
}

impl App {
    /// Settings → Plugins opens: the list is read, unless it was a moment
    /// ago — the copy kept of it first, so it is there while the registry
    /// answers, and when it does not.
    pub(crate) fn open_registry(&mut self) -> Task<Message> {
        let fresh = self
            .plugins
            .registry
            .read_at
            .is_some_and(|at| at.elapsed() < FRESH);
        if fresh {
            return Task::none();
        }
        self.read_registry()
    }

    /// Read the registry's list.
    pub(crate) fn read_registry(&mut self) -> Task<Message> {
        let registry = &mut self.plugins.registry;
        let Some(address) = registry.address.clone().filter(|_| !registry.reading) else {
            return Task::none();
        };
        let data = match data() {
            Ok(data) => data,
            Err(why) => {
                registry.failed = Some(why);
                return Task::none();
            }
        };
        registry.reading = true;
        let kept = match registry.listed {
            Some(_) => Task::none(),
            None => {
                let data = data.clone();
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || registry::kept(&data))
                            .await
                            .ok()
                            .flatten()
                    },
                    |kept| Message::Plugin(PluginMsg::RegistryKept(kept.map(Arc::new))),
                )
            }
        };
        kept.chain(Task::perform(
            async move {
                tokio::task::spawn_blocking(move || registry::fetch(&data, &address))
                    .await
                    .unwrap_or_else(|_| Err(tr!("an internal task failed").into()))
            },
            |read| Message::Plugin(PluginMsg::RegistryRead(Arc::new(read))),
        ))
    }

    /// The copy kept of the list, until the registry answers.
    pub(super) fn on_registry_kept(&mut self, kept: Option<Arc<Vec<Listing>>>) -> Task<Message> {
        let registry = &mut self.plugins.registry;
        if let Some(kept) = kept.filter(|_| registry.listed.is_none()) {
            registry.listed = Some(kept.to_vec());
        }
        Task::none()
    }

    /// The registry answered, or did not.
    pub(super) fn on_registry_read(
        &mut self,
        read: &Result<Vec<Listing>, String>,
    ) -> Task<Message> {
        let registry = &mut self.plugins.registry;
        registry.reading = false;
        match read {
            Ok(listed) => {
                registry.listed = Some(listed.clone());
                registry.failed = None;
                registry.read_at = Some(Instant::now());
            }
            // The list read before stands, and the next opening asks again.
            Err(why) => {
                eprintln!("[clew] the plugin registry's list was not read: {why}");
                registry.failed = Some(without_address(why).to_string());
            }
        }
        self.update_unasked()
    }

    /// Clew starts: the list is read if a plugin from it is to be kept up
    /// to date, once for all of the process's windows. With none, the
    /// registry is not asked anything.
    pub(crate) fn startup_plugin_updates(&mut self) -> Task<Message> {
        let kept_up = |p: &Installed| p.listed() && p.record.auto_update;
        if !self.plugins.installed.iter().any(kept_up)
            || LOOKED.swap(true, std::sync::atomic::Ordering::Relaxed)
        {
            return Task::none();
        }
        self.read_registry()
    }

    /// Install the later versions listed that take their plugins' places
    /// with nobody asked, one after another, off the window's thread.
    pub(super) fn update_unasked(&mut self) -> Task<Message> {
        let plugins = &self.plugins;
        // A list kept from before is not what the registry lists now.
        if plugins.registry.updating
            || plugins.registry.read_at.is_none()
            || plugins.list_error.is_some()
        {
            return Task::none();
        }
        let due: Vec<Listing> = plugins
            .registry
            .listed
            .iter()
            .flatten()
            .filter(|l| {
                plugins.get(&l.id).is_some_and(|p| {
                    plugins.updates_itself(p, l) && !plugins.registry.getting.contains(&l.id)
                })
            })
            .cloned()
            .collect();
        if due.is_empty() {
            return Task::none();
        }
        let (Ok(runtime), Ok(data)) = (self.plugin_runtime(), data()) else {
            return Task::none();
        };
        self.plugins.registry.updating = true;
        let lang = crate::i18n::current().code();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    due.iter()
                        .map(|listing| Updated {
                            id: listing.id.clone(),
                            version: listing.version.clone(),
                            sha256: listing.sha256.clone(),
                            result: update(&runtime, &data, listing, lang),
                        })
                        .collect()
                })
                .await
                .unwrap_or_default()
            },
            |done: Vec<Updated>| Message::Plugin(PluginMsg::Updated(Arc::new(done))),
        )
    }

    /// The later versions came, or did not.
    pub(super) fn on_updated(&mut self, done: &[Updated]) -> Task<Message> {
        self.plugins.registry.updating = false;
        let mut updated = Vec::new();
        for one in done {
            match &one.result {
                Ok(()) => updated.push(one),
                Err(why) => {
                    // Nobody asked for it: said in the log, and on its row
                    // as the Update it can be asked for by.
                    eprintln!(
                        "[clew] plugin {} was not updated to {}: {why}",
                        one.id, one.version
                    );
                    self.plugins
                        .registry
                        .left_to_user
                        .insert(one.sha256.clone());
                }
            }
        }
        if !updated.is_empty() {
            store_changed();
        }
        let read = self.reload_plugins();
        match updated[..] {
            [] => {}
            [one] => {
                let name = self.plugins.get(&one.id).map(Installed::name);
                self.status = tr!(
                    "{plugin} is updated to version {version}",
                    plugin = name.unwrap_or_else(|| one.id.clone()),
                    version = one.version.clone()
                );
            }
            _ => {
                self.status = trn!(
                    "1 plugin is updated",
                    "{n} plugins are updated",
                    updated.len()
                );
            }
        }
        // One left to Clew while these came is its to bring too. Each that
        // came is up to date now or left to the user, so this ends.
        match done {
            [] => read,
            _ => Task::batch([read, self.update_unasked()]),
        }
    }

    /// Download the listed plugin `id`, to ask about installing it.
    pub(super) fn get_listed(&mut self, id: &str) -> Task<Message> {
        let plugins = &mut self.plugins;
        let listing = plugins
            .registry
            .listed
            .iter()
            .flatten()
            .find(|l| l.id == id)
            .filter(|l| plugins.list_error.is_none() && l.runs_here())
            .cloned();
        let Some(listing) = listing else {
            return Task::none();
        };
        plugins.registry.refused.remove(id);
        if !plugins.registry.getting.insert(id.to_string()) {
            return Task::none();
        }
        let id = id.to_string();
        let address = listing.download.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    registry::download(&listing, &AtomicBool::new(false))
                })
                .await
                .unwrap_or_else(|_| Err(tr!("an internal task failed").into()))
                .map(|(bytes, inspected)| Prepared {
                    bytes: Arc::new(bytes),
                    inspected,
                })
            },
            move |got| {
                Message::Plugin(PluginMsg::GotListed {
                    id: id.clone(),
                    address: address.clone(),
                    got: Arc::new(got),
                })
            },
        )
    }

    /// A listed plugin's file came: asked about, as a file picked is.
    pub(super) fn on_got_listed(
        &mut self,
        id: String,
        address: String,
        got: &Result<Prepared, String>,
    ) -> Task<Message> {
        self.plugins.registry.getting.remove(&id);
        match got {
            Ok(prepared) => {
                self.offer_install(prepared.clone(), Source::Registry(address), Reply::None)
            }
            Err(why) => {
                eprintln!("[clew] plugin {id} was not taken from the registry: {why}");
                let why = without_address(why).to_string();
                self.plugins.registry.refused.insert(id, why);
            }
        }
        Task::none()
    }
}

/// `why` without the web address it begins with, as a download's failures
/// do: the page says what was asked for, and a whole address is in the log.
fn without_address(why: &str) -> &str {
    match why.split_once(": ") {
        Some((at, rest)) if at.starts_with("https://") || at.starts_with("http://") => rest,
        _ => why,
    }
}

/// Download `listing` and put it in the place of the version installed: one
/// that does not load is not put in place of one that does.
fn update(runtime: &Runtime, data: &Path, listing: &Listing, lang: &str) -> Result<(), String> {
    let (bytes, inspected) = registry::download(listing, &AtomicBool::new(false))?;
    runtime.load(&bytes, &inspected, inspected.needs)?;
    clew_plugin::store::update(data, &bytes, &inspected, &listing.download, lang).map(|_| ())
}
