//! The tokens the user gave plugins for the services they connect to.
//!
//! `<data>/plugins/tokens.json` keeps them, readable by the user alone, by
//! the plugin each was given for and the address it goes to: the one in its
//! `plugin.toml`, or, for a server of the user's own, the one they gave with
//! it. A token goes with its plugin, and with the service there. Nothing here
//! gives one out but to [`crate::connect`], which sends it to that address
//! and nowhere else.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use crate::manifest::{Connection, Manifest};

/// The longest token kept, and the most the file of them may hold.
const MAX_TOKEN: usize = 4096;
const MAX_FILE_BYTES: u64 = 1024 * 1024;

/// The tokens, by plugin, then by the address each goes to; and those for
/// the user's own servers, by the connection's id.
#[derive(Default, Serialize, Deserialize)]
struct Tokens {
    #[serde(default)]
    plugins: BTreeMap<String, BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    own: BTreeMap<String, BTreeMap<String, Given>>,
}

/// A token, and where it goes.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Given {
    pub(crate) address: String,
    pub(crate) token: String,
}

/// One writer in this process at a time; the file's lock extends it to
/// other Clew processes.
static LOCK: Mutex<()> = Mutex::new(());

fn path(data: &Path) -> PathBuf {
    crate::store::plugins_dir(data).join("tokens.json")
}

/// The tokens kept: none where there is no file, and an error for one that
/// cannot be read, which is never written over.
fn read(data: &Path) -> Result<Tokens, String> {
    let path = path(data);
    let unread = |why: String| format!("{} cannot be read: {why}", path.display());
    match clew_core::statefile::read_capped_checked(&path, MAX_FILE_BYTES) {
        Ok(None) => Ok(Tokens::default()),
        // Its own words name a line and a column, never what is there.
        Ok(Some(text)) => serde_json::from_str(&text)
            .map_err(|e| unread(format!("line {}, column {}", e.line(), e.column()))),
        Err(e) => Err(unread(e.to_string())),
    }
}

/// Change the tokens kept, read afresh under the file's lock. A file there
/// is nothing to change in is not written.
fn edit(data: &Path, change: impl FnOnce(&mut Tokens) -> bool) -> Result<(), String> {
    let _held = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    clew_core::derived::ensure_private_dir(data).map_err(|e| e.to_string())?;
    clew_core::derived::ensure_private_dir(&crate::store::plugins_dir(data))
        .map_err(|e| e.to_string())?;
    let path = path(data);
    let _file = clew_core::statefile::lock(&path).map_err(|e| e.to_string())?;
    let mut tokens = read(data)?;
    if !change(&mut tokens) {
        return Ok(());
    }
    tokens.plugins.retain(|_, of| !of.is_empty());
    tokens.own.retain(|_, of| !of.is_empty());
    let text = serde_json::to_string_pretty(&tokens).map_err(|e| e.to_string())?;
    clew_core::statefile::write_atomic_secret(&path, text.as_bytes()).map_err(|e| e.to_string())
}

/// The token `plugin` was given for `connection`, if any.
pub(crate) fn token(data: &Path, plugin: &str, connection: &Connection) -> Option<Given> {
    let mut tokens = read(data).ok()?;
    let given = match connection.is_own() {
        true => tokens.own.get_mut(plugin)?.remove(&connection.id)?,
        false => Given {
            token: tokens
                .plugins
                .get_mut(plugin)?
                .remove(&connection.address)?,
            address: connection.address.clone(),
        },
    };
    is_token(&given.token).then_some(given)
}

/// Whether `token` is one a request can carry: one word of plain
/// characters.
pub(crate) fn is_token(token: &str) -> bool {
    (1..=MAX_TOKEN).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_graphic())
}

/// Whether the user gave a token for `plugin`'s `connection`.
pub fn connected(data: &Path, plugin: &str, connection: &Connection) -> bool {
    token(data, plugin, connection).is_some()
}

/// Where `plugin`'s `connection` goes, for one it is connected to.
pub fn address(data: &Path, plugin: &str, connection: &Connection) -> Option<String> {
    token(data, plugin, connection).map(|given| given.address)
}

/// Forget the token of `plugin`'s `connection`.
pub fn disconnect(data: &Path, plugin: &str, connection: &Connection) -> Result<(), String> {
    edit(data, |tokens| match connection.is_own() {
        true => {
            let of = tokens.own.get_mut(plugin);
            of.is_some_and(|of| of.remove(&connection.id).is_some())
        }
        false => {
            let of = tokens.plugins.get_mut(plugin);
            of.is_some_and(|of| of.remove(&connection.address).is_some())
        }
    })
}

/// Keep of `plugin`'s tokens only those for a service `manifest` lists; of
/// one removed (no manifest), none.
pub(crate) fn keep_only(
    data: &Path,
    plugin: &str,
    manifest: Option<&Manifest>,
) -> Result<(), String> {
    // Nothing of any plugin is kept: no file, and none made for it.
    if !path(data).exists() {
        return Ok(());
    }
    let listed = |address: &String| {
        manifest.is_some_and(|m| m.connections.iter().any(|c| c.address == *address))
    };
    let own = |id: &String| {
        let listed = manifest.and_then(|m| m.connection(id));
        listed.is_some_and(Connection::is_own)
    };
    edit(data, |tokens| {
        let mut gone = 0;
        if let Some(of) = tokens.plugins.get_mut(plugin) {
            gone += of.len();
            of.retain(|address, _| listed(address));
            gone -= of.len();
        }
        if let Some(of) = tokens.own.get_mut(plugin) {
            gone += of.len();
            of.retain(|id, _| own(id));
            gone -= of.len();
        }
        gone > 0
    })
}

/// Keep `given` for `plugin`'s `connection`, in place of any before it.
/// Only what asks a service does, which is left out with the runtime.
#[cfg(any(feature = "runtime", test))]
pub(crate) fn keep(
    data: &Path,
    plugin: &str,
    connection: &Connection,
    given: Given,
) -> Result<(), String> {
    let plugin = plugin.to_string();
    edit(data, |tokens| {
        match connection.is_own() {
            true => {
                let of = tokens.own.entry(plugin).or_default();
                of.insert(connection.id.clone(), given);
            }
            false => {
                let of = tokens.plugins.entry(plugin).or_default();
                of.insert(connection.address.clone(), given.token);
            }
        }
        true
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::tests_support;
    use clew_core::testutil::TempDir;

    fn service(host: &str) -> Connection {
        Connection {
            id: "api".into(),
            title: "Service".into(),
            address: format!("https://{host}"),
            get: vec!["/v1/projects".into()],
            post: Vec::new(),
            token: "https://example.com/tokens".into(),
            header: String::new(),
            field: String::new(),
            probe: String::new(),
            refused: Vec::new(),
            description: String::new(),
            translations: Default::default(),
        }
    }

    fn given(to: &Connection, token: &str) -> Given {
        Given {
            address: to.address.clone(),
            token: token.into(),
        }
    }

    /// Each token is one plugin's for one address: another plugin, or the
    /// same one after its service moved, has none.
    #[test]
    fn a_token_is_one_plugins_for_one_address() {
        let data = TempDir::new("plugin-tokens");
        let data = data.path();
        let (a, b) = (service("a.example.com"), service("b.example.com"));
        assert!(!connected(data, "live", &a));
        keep(data, "live", &a, given(&a, "one")).unwrap();
        keep(data, "other", &a, given(&a, "two")).unwrap();
        assert_eq!(token(data, "live", &a).unwrap().token, "one");
        assert!(!connected(data, "live", &b));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(path(data)).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "the user's alone");
        }
        disconnect(data, "live", &a).unwrap();
        disconnect(data, "live", &a).unwrap();
        assert!(!connected(data, "live", &a) && connected(data, "other", &a));
    }

    /// What a new build no longer connects to is forgotten, and all of a
    /// plugin removed; the others' stay.
    #[test]
    fn tokens_go_with_what_they_are_for() {
        let data = TempDir::new("plugin-tokens-gone");
        let data = data.path();
        keep_only(data, "live", None).unwrap();
        assert!(!path(data).exists(), "no file is made to take nothing out");
        let (a, b) = (service("a.example.com"), service("b.example.com"));
        keep(data, "live", &a, given(&a, "one")).unwrap();
        keep(data, "live", &b, given(&b, "two")).unwrap();
        keep(data, "other", &a, given(&a, "three")).unwrap();
        let mut manifest = tests_support::manifest();
        manifest.connections = vec![b.clone()];
        keep_only(data, "live", Some(&manifest)).unwrap();
        assert!(!connected(data, "live", &a) && connected(data, "live", &b));
        keep_only(data, "live", None).unwrap();
        assert!(!connected(data, "live", &b) && connected(data, "other", &a));
    }

    /// The one for the user's own server is kept with where that is, apart
    /// from those for a service's address, and goes as they do.
    #[test]
    fn a_token_for_ones_own_server_is_kept_with_its_address() {
        let data = TempDir::new("plugin-tokens-own");
        let data = data.path();
        let a = service("a.example.com");
        let mut own = service("own");
        own.id = "own".into();
        own.address = String::new();
        // At the very address of the other: neither is taken for it.
        let mine = Given {
            address: a.address.clone(),
            token: "mine".into(),
        };
        keep(data, "live", &own, mine).unwrap();
        assert!(connected(data, "live", &own) && !connected(data, "live", &a));
        keep(data, "live", &a, given(&a, "one")).unwrap();
        assert_eq!(token(data, "live", &own).unwrap().token, "mine");
        assert_eq!(address(data, "live", &own), Some(a.address.clone()));
        let mut manifest = tests_support::manifest();
        manifest.connections = vec![own.clone()];
        keep_only(data, "live", Some(&manifest)).unwrap();
        assert!(connected(data, "live", &own) && !connected(data, "live", &a));
        // One that went to the user's server, and now goes to its author's.
        manifest.connections[0].address = "https://b.example.com".into();
        keep_only(data, "live", Some(&manifest)).unwrap();
        assert!(!connected(data, "live", &own));
        let mine = Given {
            address: "http://localhost:8000".into(),
            token: "mine".into(),
        };
        keep(data, "live", &own, mine).unwrap();
        disconnect(data, "live", &own).unwrap();
        assert!(!connected(data, "live", &own));
    }

    /// A file that cannot be read is said so, without what is in it, and
    /// is never written over.
    #[test]
    fn a_damaged_file_is_left_alone() {
        let data = TempDir::new("plugin-tokens-damaged");
        let data = data.path();
        std::fs::create_dir_all(crate::store::plugins_dir(data)).unwrap();
        std::fs::write(path(data), "{\"plugins\": sbp_secret").unwrap();
        let a = service("a.example.com");
        let why = keep(data, "live", &a, given(&a, "one")).unwrap_err();
        assert!(
            why.contains("line 1") && !why.contains("sbp_secret"),
            "{why}"
        );
        assert!(!connected(data, "live", &a));
        let left = std::fs::read_to_string(path(data)).unwrap();
        assert!(left.ends_with("sbp_secret"));
    }
}
