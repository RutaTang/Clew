//! Connecting a plugin to the service its `plugin.toml` lists, on its page
//! in Settings → Plugins: the user makes a token on the service's own page
//! and pastes it here — with where it is, for a server of their own.
//!
//! The token is kept by `clew_plugin::tokens` once the service has taken it
//! (`clew_plugin::connect`), and put in no setting, log or message that is
//! printed ([`Secret`]). The plugin is told only whether there is one.

use std::collections::BTreeMap;

use clew_plugin::connect::{NOT_A_TOKEN, NOT_AN_ADDRESS, NOT_SAFE, NOT_THERE, NotConnected};

use super::*;

/// What is typed in a token's field: printed as nothing but that.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(pub(crate) String);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(…)")
    }
}

/// The services of the plugin whose page is shown, and where each stands.
#[derive(Debug, Clone, Default)]
pub struct Connecting {
    /// Where each goes that there is a token for, by the connection's id.
    pub(crate) connected: BTreeMap<String, String>,
    pub(crate) typed: HashMap<String, Secret>,
    /// Where a server of the user's own is, as they type it.
    pub(crate) addresses: HashMap<String, String>,
    /// The one being asked whether it takes its token, and which asking.
    pub(crate) asking: Option<(String, u64)>,
    pub(crate) failed: HashMap<String, Wrong>,
    /// The connection a command asked for, and that command, run again once
    /// there is one.
    pub(crate) wanted: Option<(String, Again)>,
}

/// Why one was not connected, in the reader's language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wrong {
    pub(crate) why: String,
    /// It is the address given that is wrong, not the token.
    pub(crate) address: bool,
}

impl Connecting {
    /// Whether the field for the token of `connection` is shown: there is
    /// none, or the one there is was asked for anew.
    pub(crate) fn asks_for(&self, connection: &str) -> bool {
        let wanted = self.wanted.as_ref().is_some_and(|(id, _)| id == connection);
        wanted || !self.connected.contains_key(connection)
    }

    /// What the field for the address of `connection` holds: what is typed,
    /// or where it goes now.
    pub(crate) fn address(&self, connection: &str) -> &str {
        let typed = self.addresses.get(connection);
        let there = || self.connected.get(connection);
        typed.or_else(there).map_or("", String::as_str)
    }
}

/// The services of `plugin` the user gave it a token for, and where each
/// goes.
fn connected(plugin: &Installed) -> BTreeMap<String, String> {
    let Ok(data) = data() else {
        return BTreeMap::new();
    };
    let all = plugin.manifest.connections.iter();
    let there = |c: &clew_plugin::manifest::Connection| {
        let address = clew_plugin::tokens::address(&data, &plugin.id, c)?;
        Some((c.id.clone(), address))
    };
    all.filter_map(there).collect()
}

impl App {
    /// What the page shown says of its plugin's services is read again: as
    /// it opens, and as they change here or in another window.
    pub(super) fn read_connections(&mut self) {
        let Some((plugin, _)) = self.plugins.shown_page() else {
            return;
        };
        let there = connected(plugin);
        if let Some(page) = self.plugins.page.as_mut() {
            page.services.connected = there;
        }
    }

    /// A command of plugin `id` (`again`) asked for `connection`: its page
    /// in Settings, with the keyboard in the token's field. One its
    /// `plugin.toml` does not list is not asked for.
    pub(crate) fn ask_to_connect(
        &mut self,
        id: &str,
        connection: String,
        again: Again,
    ) -> Task<Message> {
        let plugin = self.plugins.get(id);
        let Some(service) = plugin.and_then(|p| p.manifest.connection(&connection)) else {
            return Task::none();
        };
        let own = service.is_own();
        let opened = self.update(Message::Settings(crate::app::message::SettingsMsg::OpenAt(
            crate::app::state::SettingsPage::Plugins,
        )));
        let shown = self.open_plugin_page(id.to_string());
        let mut field = crate::ui::plugin_token_id(&connection);
        if let Some(page) = self.plugins.page.as_mut() {
            if own && page.services.address(&connection).is_empty() {
                field = crate::ui::plugin_address_id(&connection);
            }
            page.services.wanted = Some((connection, again));
        }
        self.code_focused = false;
        Task::batch([opened, shown, iced::widget::operation::focus(field)])
    }

    pub(super) fn edit_token(&mut self, connection: String, typed: Secret) -> Task<Message> {
        if let Some(page) = self.plugins.page.as_mut() {
            page.services.failed.remove(&connection);
            page.services.typed.insert(connection, typed);
        }
        Task::none()
    }

    pub(super) fn edit_address(&mut self, connection: String, typed: String) -> Task<Message> {
        if let Some(page) = self.plugins.page.as_mut() {
            page.services.failed.remove(&connection);
            page.services.addresses.insert(connection, typed);
        }
        Task::none()
    }

    /// Ask the service whether it takes the token typed for it, and keep
    /// the token if so.
    pub(super) fn connect_service(&mut self, connection: String) -> Task<Message> {
        self.plugins.connects += 1;
        let number = self.plugins.connects;
        let Some((plugin, page)) = self.plugins.shown_page() else {
            return Task::none();
        };
        let (Some(service), Some(typed)) = (
            plugin.manifest.connection(&connection).cloned(),
            page.services.typed.get(&connection).cloned(),
        ) else {
            return Task::none();
        };
        if typed.0.trim().is_empty() || page.services.asking.is_some() {
            return Task::none();
        }
        let address = page.services.address(&connection).to_string();
        let id = plugin.id.clone();
        let data = match data() {
            Ok(data) => data,
            Err(why) => {
                self.plugins.failure = Some(why);
                return Task::none();
            }
        };
        if let Some(page) = self.plugins.page.as_mut() {
            page.services.failed.remove(&connection);
            page.services.asking = Some((connection.clone(), number));
        }
        let of = id.clone();
        Task::perform(
            async move {
                let ask =
                    move || clew_plugin::connect::connect(&data, &of, &service, &address, &typed.0);
                tokio::task::spawn_blocking(ask)
                    .await
                    .unwrap_or_else(|e| Err(NotConnected::Failed(e.to_string())))
            },
            move |result| {
                Message::Plugin(PluginMsg::Connected {
                    id: id.clone(),
                    connection: connection.clone(),
                    number,
                    result,
                })
            },
        )
    }

    /// The service took its token, or why not. What the plugin shows by it
    /// is made again; the command that asked for it runs, with Settings out
    /// of its way.
    pub(super) fn on_connected(
        &mut self,
        id: &str,
        connection: String,
        number: u64,
        result: Result<(), NotConnected>,
    ) -> Task<Message> {
        let kept = result.is_ok();
        if kept {
            store_changed();
            self.made_by_old_settings(id);
        }
        let Some((plugin, page)) = self.plugins.shown_page() else {
            return Task::none();
        };
        // Another page by now, or the same one opened again.
        if plugin.id != id || page.services.asking != Some((connection.clone(), number)) {
            self.read_connections();
            return Task::none();
        }
        let service = plugin.manifest.connection(&connection);
        let own = service.is_some_and(|c| c.is_own());
        let lang = crate::i18n::current().code();
        let service = service.map_or(connection.clone(), |c| c.title_in(lang).to_string());
        let Some(page) = self.plugins.page.as_mut() else {
            return Task::none();
        };
        let services = &mut page.services;
        services.asking = None;
        // Where a server of the user's own is may be what is wrong with
        // anything but its refusing the token.
        let mut address = own;
        let why = match result {
            Ok(()) => {
                services.typed.remove(&connection);
                services.addresses.remove(&connection);
                // Asked for one service, and given another of the plugin's:
                // which will do is for the command to say.
                let wanted = services.wanted.take();
                self.read_connections();
                let Some((_, again)) = wanted else {
                    return Task::none();
                };
                let closed = self.close_settings();
                self.plugins.just_connected = Some(again.clone());
                return Task::batch([closed, self.run_again(again)]);
            }
            Err(NotConnected::Refused) => {
                address = false;
                match own {
                    true => tr!("{service} does not accept this key.", service = service),
                    false => tr!("{service} does not accept this token.", service = service),
                }
            }
            Err(NotConnected::Failed(why)) if why == NOT_A_TOKEN => {
                address = false;
                match own {
                    true => tr!("This is not a key.").to_string(),
                    false => tr!("This is not a token.").to_string(),
                }
            }
            Err(NotConnected::Failed(why)) if why == NOT_AN_ADDRESS => {
                tr!("This is not an address.").to_string()
            }
            Err(NotConnected::Failed(why)) if why == NOT_THERE => {
                tr!("{service} is not at this address.", service = service)
            }
            Err(NotConnected::Failed(why)) if why == NOT_SAFE => {
                tr!("A server on the internet needs https://.").to_string()
            }
            Err(NotConnected::Answered(status)) => tr!(
                "{service} could not be connected: it answered {status}",
                service = service,
                status = status
            ),
            Err(NotConnected::Failed(why)) => tr!(
                "{service} could not be connected: {reason}",
                service = service,
                reason = crate::i18n::message(&why)
            ),
        };
        services.failed.insert(connection, Wrong { why, address });
        Task::none()
    }

    /// Forget the token of the shown plugin's `connection`.
    pub(super) fn disconnect_service(&mut self, connection: &str) -> Task<Message> {
        let Some((plugin, _)) = self.plugins.shown_page() else {
            return Task::none();
        };
        let Some(service) = plugin.manifest.connection(connection) else {
            return Task::none();
        };
        let id = plugin.id.clone();
        let done = data().and_then(|data| clew_plugin::tokens::disconnect(&data, &id, service));
        match done {
            Ok(()) => {
                store_changed();
                self.made_by_old_settings(&id);
            }
            Err(why) => self.plugins.failure = Some(why),
        }
        self.read_connections();
        Task::none()
    }
}
