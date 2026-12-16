//! One plugin's own page in Settings → Plugins: the settings its
//! `plugin.toml` lists, and whether Clew keeps it up to date.
//!
//! What is set there is kept in the plugin's record
//! (`clew_plugin::store::Record::settings`) and told to each run of it
//! (`ProjectHost::with_settings`); what it made by its settings as they were
//! — its sidebar views, its graphs — is made again. The plugin itself is
//! never asked what its settings are: they are in the file that was
//! approved, and Clew draws them.

use std::time::Duration;

use clew_plugin::manifest::{Setting, SettingValue};

use super::*;

/// How long typing must rest before what was typed is kept: each keystroke
/// kept would build the plugin's views again.
const REST: Duration = Duration::from_millis(600);

/// The plugin whose page is shown, and what is being typed there.
#[derive(Debug, Clone, Default)]
pub struct Page {
    pub(crate) id: String,
    /// What each field edited holds, by its setting's id, until it is kept
    /// or the page goes: a number half typed is no number yet.
    pub(crate) typed: HashMap<String, String>,
    /// What was typed when each was last kept: not kept again as the page
    /// goes, over what another window set since.
    kept: HashMap<String, String>,
    /// Counts the edits, to know when typing rests.
    edits: u64,
    /// The services it connects to.
    pub(crate) services: super::connecting::Connecting,
}

/// What `typed` sets `setting` to; `None` where it says no value the
/// setting takes. Nothing typed is the setting's default, which its field
/// then shows as its hint.
pub(crate) fn typed_value(setting: &Setting, typed: &str) -> Option<SettingValue> {
    if typed.is_empty() {
        return Some(setting.initial());
    }
    setting.read(typed)
}

impl Installed {
    /// What `setting` of it is set to.
    pub(crate) fn set_to(&self, setting: &Setting) -> SettingValue {
        setting.value(self.record.settings.get(&setting.id))
    }

    /// Whether it came from the registry: what Clew keeps up to date.
    pub(crate) fn listed(&self) -> bool {
        matches!(self.record.origin, Source::Registry(_))
    }
}

impl Plugins {
    /// The plugin whose page Settings shows, and what is being typed there.
    pub(crate) fn shown_page(&self) -> Option<(&Installed, &Page)> {
        let page = self.page.as_ref()?;
        Some((self.get(&page.id)?, page))
    }

    /// The page goes with its plugin, and with what there was to set: the
    /// list is shown again.
    pub(super) fn drop_lost_page(&mut self) {
        let lost = |page: &Page| self.get(&page.id).is_none();
        if self.page.as_ref().is_some_and(lost) {
            self.page = None;
        }
    }
}

impl App {
    /// Show plugin `id`'s page, from its top.
    pub(super) fn open_plugin_page(&mut self, id: String) -> Task<Message> {
        if self.plugins.get(&id).is_none() {
            return Task::none();
        }
        // What the list said is not this page's to say.
        self.plugins.failure = None;
        self.plugins.page = Some(Page {
            id,
            ..Default::default()
        });
        self.read_connections();
        crate::app::settings::settings_to_top()
    }

    /// Back to the list of plugins, at the row the page was opened from.
    pub(super) fn leave_plugin_page(&mut self) -> Task<Message> {
        let Some(id) = self.plugins.page.as_ref().map(|p| p.id.clone()) else {
            return Task::none();
        };
        let kept = self.put_plugin_page_away();
        Task::batch([
            kept,
            crate::app::settings::settings_to_top().chain(crate::ui::reveal_container(
                crate::ui::settings_scroll_id(),
                crate::ui::plugin_settings_row_id(&id),
            )),
        ])
    }

    /// Settings → Plugins is left — for the list, another page, or the
    /// code: what was typed and not kept yet is kept, and the list is what
    /// opens next. Where that cannot be kept is said under the list, or, as
    /// Settings closes, in the status bar.
    pub(crate) fn put_plugin_page_away(&mut self) -> Task<Message> {
        if self.plugins.page.is_none() {
            return Task::none();
        }
        self.plugins.failure = None;
        let kept = self.keep_fields();
        if let Some(why) = self
            .plugins
            .failure
            .as_ref()
            .filter(|_| !self.settings.open)
        {
            self.status = why.clone();
        }
        self.plugins.page = None;
        kept
    }

    /// What is typed in the field of `setting` changed.
    pub(super) fn edit_field(&mut self, setting: String, typed: String) -> Task<Message> {
        let Some(page) = self.plugins.page.as_mut() else {
            return Task::none();
        };
        page.typed.insert(setting, typed);
        page.edits += 1;
        let edit = page.edits;
        Task::perform(async { tokio::time::sleep(REST).await }, move |()| {
            Message::Plugin(PluginMsg::FieldsRested(edit))
        })
    }

    /// No key came for a while after the edit numbered `edit`: kept, if it
    /// is still the last.
    pub(super) fn on_fields_rested(&mut self, edit: u64) -> Task<Message> {
        match self.plugins.page.as_ref().is_some_and(|p| p.edits == edit) {
            true => self.keep_fields(),
            false => Task::none(),
        }
    }

    /// Keep what is typed in the page's fields, where each says a value its
    /// setting takes. One that does not stays as typed, and its setting as
    /// it was.
    pub(super) fn keep_fields(&mut self) -> Task<Message> {
        let Some((plugin, page)) = self.plugins.shown_page() else {
            return Task::none();
        };
        let mut typed = Vec::new();
        let mut set = Vec::new();
        for s in &plugin.manifest.settings {
            let Some(said) = page
                .typed
                .get(&s.id)
                .filter(|said| page.kept.get(&s.id) != Some(said))
            else {
                continue;
            };
            let Some(value) = typed_value(s, said) else {
                continue;
            };
            typed.push((s.id.clone(), said.clone()));
            if value != plugin.set_to(s) {
                set.push((s.id.clone(), value));
            }
        }
        let was = self.plugins.failure.take();
        let read = match set.is_empty() {
            true => {
                self.plugins.failure = was;
                Task::none()
            }
            false => self.set_settings(set),
        };
        if self.plugins.failure.is_none()
            && let Some(page) = self.plugins.page.as_mut()
        {
            page.kept.extend(typed);
        }
        read
    }

    /// Set the page's plugin's settings, as `set` pairs them.
    pub(super) fn set_settings(&mut self, set: Vec<(String, SettingValue)>) -> Task<Message> {
        let Some(id) = self.plugins.page.as_ref().map(|p| p.id.clone()) else {
            return Task::none();
        };
        if set.is_empty() {
            return Task::none();
        }
        let done = data().and_then(|data| {
            set.into_iter()
                .try_for_each(|(s, value)| clew_plugin::store::set_setting(&data, &id, &s, value))
        });
        self.said_of_page(&id, done)
    }

    /// Keep plugin `id` up to date with nobody asked, or not; a later
    /// version already listed is installed at once.
    pub(super) fn set_auto_update(&mut self, id: &str, on: bool) -> Task<Message> {
        let done = data().and_then(|d| clew_plugin::store::set_auto_update(&d, id, on));
        let read = self.said_of_page(id, done);
        Task::batch([read, self.update_unasked()])
    }

    /// What was set on plugin `id`'s page was kept, or not (its list
    /// unreadable, its folder not written to): said on the page, by its
    /// name, as the list may be shown by then.
    fn said_of_page(&mut self, id: &str, done: Result<(), String>) -> Task<Message> {
        let name = self.plugins.get(id).map(Installed::name);
        self.plugins.failure = match done {
            Ok(()) => {
                store_changed();
                None
            }
            Err(why) => Some(tr!(
                "The settings of {plugin} could not be saved: {reason}",
                plugin = name.unwrap_or_else(|| id.to_string()),
                reason = why
            )),
        };
        self.reload_plugins()
    }

    /// What plugin `id` made by its settings as they were — its sidebar
    /// views, its graphs — is asked for again; a build under way, which was
    /// told the old ones, too.
    pub(super) fn made_by_old_settings(&mut self, id: &str) {
        self.side_views_stale(id);
        for (map, entry) in self.proj.plugin_maps.iter_mut() {
            if map_of(map).is_some_and(|(plugin, _)| plugin == id) {
                entry.stop_building();
            }
        }
    }
}
