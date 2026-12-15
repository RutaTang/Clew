//! The keys of the plugins' commands.
//!
//! A command asks for a key in `plugin.toml` (`key = "cmd+alt+b"`); the
//! reader may give it another on Settings' Shortcuts page, kept with
//! Clew's own (`keymap::Keymap`). Which key a command has now is worked
//! out from both each time it is asked ([`App::plugin_keys`]): what a
//! plugin asks for is its command's only while nothing of Clew's, and no
//! command of a plugin installed before it (`Plugins::in_order`), has it.
//! A key a command has is held as any command's is: Settings does not put
//! one of Clew's own on it, and says whose it is.

use super::*;
use crate::keymap::{self, Chord};

/// A command of an enabled plugin, and the key it has now.
pub(crate) struct Keyed<'a> {
    pub(crate) plugin: &'a Installed,
    pub(crate) command: &'a clew_plugin::manifest::Command,
    pub(crate) chord: Option<Chord>,
}

impl Keyed<'_> {
    /// Its name in the keymap.
    pub(crate) fn name(&self) -> String {
        keymap::plugin_name(&self.plugin.id, &self.command.id)
    }
}

/// The key `plugin.toml` asks for, as a chord.
fn asked(key: &str) -> Option<Chord> {
    let key = clew_plugin::manifest::check_key("key", key).ok()?;
    Chord::parse(&key)
}

impl App {
    /// The enabled plugins' commands in the order they are listed — their
    /// plugins as they were first installed, each plugin's as `plugin.toml`
    /// lists them — each with the key it has now.
    pub(crate) fn plugin_keys(&self) -> Vec<Keyed<'_>> {
        let commands: Vec<(&Installed, &clew_plugin::manifest::Command)> = self
            .plugins
            .in_order()
            .into_iter()
            .filter(|p| p.record.enabled)
            .flat_map(|p| p.manifest.commands.iter().map(move |c| (p, c)))
            .collect();
        let wanted: Vec<(String, Option<Chord>)> = commands
            .iter()
            .map(|(p, c)| {
                (
                    keymap::plugin_name(&p.id, &c.id),
                    c.key.as_deref().and_then(asked),
                )
            })
            .collect();
        let given = self.keymap.plugin_chords(&wanted);
        commands
            .into_iter()
            .zip(given)
            .map(|((plugin, command), chord)| Keyed {
                plugin,
                command,
                chord,
            })
            .collect()
    }

    /// The key command `command` of plugin `id` has now.
    pub(crate) fn plugin_chord(&self, id: &str, command: &str) -> Option<Chord> {
        self.plugin_keys()
            .into_iter()
            .find(|k| k.plugin.id == id && k.command.id == command)?
            .chord
    }

    /// The plugin command `chord` runs: its plugin's id and its own.
    pub(crate) fn plugin_command_for(&self, chord: &Chord) -> Option<(String, String)> {
        self.plugin_keys()
            .into_iter()
            .find(|k| k.chord.as_ref() == Some(chord))
            .map(|k| (k.plugin.id.clone(), k.command.id.clone()))
    }

    /// The plugin command that has `chord` now, as lists name it — but
    /// `except`, by its name in the keymap: the one new keys are being
    /// taken for.
    pub(crate) fn plugin_holding(&self, chord: &Chord, except: Option<&str>) -> Option<String> {
        self.plugin_keys()
            .into_iter()
            .find(|k| k.chord.as_ref() == Some(chord) && Some(k.name().as_str()) != except)
            .map(|k| command_label(k.plugin, k.command))
    }

    /// Who has the key plugin `id`'s command `command` asks for, if it
    /// is not the command's to have back: a command of Clew's own, or
    /// another plugin's, as lists name it.
    pub(crate) fn asked_key_holder(&self, id: &str, command: &str) -> Option<String> {
        let chord = self
            .plugins
            .get(id)?
            .manifest
            .command(command)?
            .key
            .as_deref()
            .and_then(asked)?;
        let name = keymap::plugin_name(id, command);
        self.keymap
            .holder(&chord)
            .map(|other| crate::i18n::lookup(other.label()).to_string())
            .or_else(|| self.plugin_holding(&chord, Some(&name)))
    }

    /// Whether the key `chord` is the one plugin command `name` asks for
    /// in its `plugin.toml`.
    pub(crate) fn asks_for(&self, name: &str, chord: &Chord) -> bool {
        self.plugin_keys()
            .iter()
            .find(|k| k.name() == name)
            .and_then(|k| k.command.key.as_deref().and_then(asked))
            .is_some_and(|asked| asked == *chord)
    }

    /// Whether a key on the Shortcuts page is not the one it began with:
    /// one of Clew's own, or of a plugin's command listed there. A key
    /// kept for a plugin turned off is on no row, and Reset All, live for
    /// it alone, changed nothing to see.
    pub(crate) fn any_key_changed(&self) -> bool {
        self.keymap.any_overridden()
            || self
                .plugin_keys()
                .iter()
                .any(|k| self.keymap.plugin_key(&k.name()).is_some())
    }

    /// The keys the commands of a build waiting to be installed would
    /// have, one for each as its `plugin.toml` lists them: what each asks
    /// for (or the reader gave the build it replaces), where nothing of
    /// Clew's and no command before it has it — as [`Self::plugin_keys`]
    /// gives them once it is installed, in the place it will have among
    /// the plugins.
    pub(crate) fn install_keys(&self, pending: &PendingInstall) -> Vec<Option<String>> {
        let manifest = &pending.inspected.manifest;
        let id = &manifest.plugin.id;
        let of = |id: &str, commands: &[clew_plugin::manifest::Command]| {
            commands
                .iter()
                .map(|c| {
                    (
                        keymap::plugin_name(id, &c.id),
                        c.key.as_deref().and_then(asked),
                    )
                })
                .collect::<Vec<_>>()
        };
        let mut wanted = Vec::new();
        let mut at = None;
        for plugin in self.plugins.in_order() {
            if plugin.id == *id {
                // It takes the place of the build it replaces.
                at = Some(wanted.len());
                wanted.extend(of(id, &manifest.commands));
            } else if plugin.record.enabled {
                wanted.extend(of(&plugin.id, &plugin.manifest.commands));
            }
        }
        let at = at.unwrap_or_else(|| {
            let at = wanted.len();
            wanted.extend(of(id, &manifest.commands));
            at
        });
        self.keymap.plugin_chords(&wanted)[at..at + manifest.commands.len()]
            .iter()
            .map(|chord| chord.map(Chord::caps))
            .collect()
    }

    /// The enabled plugins' commands that stand on the tool strip: those
    /// `plugin.toml` gives an icon, in the order they are listed — their
    /// plugins as they were first installed, so a tool does not move for
    /// one installed after it.
    pub(crate) fn plugin_tools(&self) -> Vec<(&Installed, &clew_plugin::manifest::Command)> {
        self.plugins
            .in_order()
            .into_iter()
            .filter(|p| p.record.enabled)
            .flat_map(|p| {
                p.manifest
                    .commands
                    .iter()
                    .filter(|c| c.icon.is_some())
                    .map(move |c| (p, c))
            })
            .collect()
    }
}
