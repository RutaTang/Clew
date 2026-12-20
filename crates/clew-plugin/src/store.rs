//! The plugins the user installed: what they approved of each, and the
//! copy of each file Clew runs.
//!
//! `<data>/plugins.toml` records, per plugin id, the fingerprint of the file
//! the user approved, the permissions they granted, whether it is on, where
//! it came from, and its manifest (so Clew lists a plugin's commands at
//! startup without reading any plugin). It is a file of its own, not a table
//! of `trust.toml`: Clew 0.14 and older drop a table they do not know when
//! they rewrite that one.
//!
//! The bytes the user approved are copied to
//! `<data>/plugins/installed/<fingerprint>.wasm`, read-only, and Clew runs
//! that copy and nothing else, checking its digest each time it reads it.
//! A rebuild after the approval cannot change what runs: a new build is a
//! new fingerprint, and a new question.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use clew_core::kept::{self, Format, Held};
use clew_core::statefile::StoreError;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::inspect::{Inspected, MAX_PLUGIN_BYTES, fingerprint, hex};
use crate::manifest::{Manifest, SettingValue, permission_bits, version_order};

/// `<data>/plugins.toml`.
pub fn store_path(data: &Path) -> PathBuf {
    data.join("plugins.toml")
}

/// `<data>/plugins`: everything else of the plugins'.
pub fn plugins_dir(data: &Path) -> PathBuf {
    data.join("plugins")
}

/// `id`, if it is a plugin's id (`clew_rules::plugin::id_ok`): what every
/// folder of a plugin's is named by goes through this first, so a name an
/// agent passes can only ever be one plain name under Clew's own folder.
pub fn checked_id(id: &str) -> Result<&str, String> {
    if clew_rules::plugin::id_ok(id.as_bytes(), 3) {
        Ok(id)
    } else {
        Err(format!(
            "\"{}\" is not a plugin's id: an id is 3 to 40 of a-z, 0-9 and -, starting with a letter",
            id.chars().take(60).collect::<String>()
        ))
    }
}

/// Where the approved copies are.
pub fn installed_dir(data: &Path) -> PathBuf {
    plugins_dir(data).join("installed")
}

/// The approved copy of the file whose fingerprint is `fingerprint`.
pub(crate) fn installed_path(data: &Path, fingerprint: &str) -> PathBuf {
    installed_dir(data).join(format!("{fingerprint}.wasm"))
}

/// Where a plugin came from, as the user is told.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "KeptOrigin", into = "KeptOrigin")]
pub enum Origin {
    /// Made by Clew's Ask agent.
    Ask,
    /// Made by an agent over ACP, by its name.
    Agent(String),
    /// A file the user picked, by its path.
    File(String),
    /// The plugin registry ([`crate::registry`]), by the address its file
    /// was downloaded from.
    Registry(String),
}

impl Origin {
    /// Whether a plugin of one id from `other` is another build of the one
    /// from here: both the user's own, or both listed by the registry from
    /// one repository (GitHub's names are the same in any case). Else it is
    /// another plugin that has its id.
    pub fn same_source(&self, other: &Origin) -> bool {
        use crate::registry::source_of;
        match (self, other) {
            (Origin::Registry(a), Origin::Registry(b)) => {
                source_of(a).eq_ignore_ascii_case(source_of(b))
            }
            (Origin::Registry(_), _) | (_, Origin::Registry(_)) => false,
            _ => true,
        }
    }
}

/// A version of a plugin the registry lists, as its listing or its file
/// says it: what [`Record::may_update`] is asked about.
#[derive(Debug, Clone, Copy)]
pub struct Offered<'a> {
    /// Where its file is.
    pub from: &'a str,
    pub version: &'a str,
    /// The permissions it needs.
    pub needs: u8,
    /// Its `plugin.toml`, once its file is read: what it connects to.
    pub manifest: Option<&'a Manifest>,
    /// Its name as its author wrote it, and in `lang`, the reader's
    /// language.
    pub name: &'a str,
    pub name_here: &'a str,
    pub lang: &'a str,
}

/// [`Origin`] as `plugins.toml` keeps it. One from the registry is kept as a
/// file of its address, which no file picked has: an origin a Clew from
/// before the registry does not know would be a list it cannot read, and
/// none of its plugins would run.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum KeptOrigin {
    Ask,
    Agent(String),
    File(String),
}

impl From<KeptOrigin> for Origin {
    fn from(kept: KeptOrigin) -> Origin {
        match kept {
            KeptOrigin::Ask => Origin::Ask,
            KeptOrigin::Agent(name) => Origin::Agent(name),
            // `http` too: a registry served on this machine, to try one.
            KeptOrigin::File(at) if at.starts_with("https://") || at.starts_with("http://") => {
                Origin::Registry(at)
            }
            KeptOrigin::File(path) => Origin::File(path),
        }
    }
}

impl From<Origin> for KeptOrigin {
    fn from(origin: Origin) -> KeptOrigin {
        match origin {
            Origin::Ask => KeptOrigin::Ask,
            Origin::Agent(name) => KeptOrigin::Agent(name),
            Origin::File(at) | Origin::Registry(at) => KeptOrigin::File(at),
        }
    }
}

/// What the user approved of one plugin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    /// The approved file's fingerprint (`inspect::fingerprint`).
    pub fingerprint: String,
    /// SHA-256 of the approved file, hex: what its copy is checked against.
    pub sha256: String,
    /// The permissions granted, by name.
    pub permissions: Vec<String>,
    pub enabled: bool,
    /// When this copy of it was installed, in seconds since 1970: when it
    /// was approved, or updated since ([`update`]).
    pub installed: u64,
    /// When its id was first approved, kept through every build installed
    /// over it since: its place among the plugins ([`Record::since`]). 0
    /// in a record written before this was kept.
    #[serde(default)]
    pub first_installed: u64,
    pub origin: Origin,
    /// Its `plugin.toml`, as its file carries it.
    pub manifest: String,
    /// Whether a later version of it the registry lists is installed with
    /// nobody asked, while it asks for nothing new ([`Record::may_update`]).
    /// On until the user turns it off. Of one not from the registry, it
    /// says nothing.
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub auto_update: bool,
    /// What the user set its settings to, by their ids: those not at their
    /// default ([`crate::manifest::Setting::value`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub settings: BTreeMap<String, SettingValue>,
    /// Fields a later Clew wrote, kept as they are when this one rewrites
    /// the record.
    #[serde(flatten)]
    pub later: toml::Table,
}

fn yes() -> bool {
    true
}

fn is_yes(on: &bool) -> bool {
    *on
}

impl Record {
    /// Whether `offered` may be installed over it with nobody asked. The
    /// user left it to be kept up to date; it came from the registry, and
    /// this does from the same repository; and all they approved stays as
    /// it was: its name, as they read it too, no permission it did not
    /// have, and no service asked for what it did not ask. Anything else is
    /// for them to say.
    pub fn may_update(&self, offered: Offered<'_>) -> bool {
        self.auto_update
            && matches!(self.origin, Origin::Registry(_))
            && self
                .origin
                .same_source(&Origin::Registry(offered.from.to_string()))
            && clew_rules::plugin::may_link(offered.needs, self.granted())
            && self.manifest().is_some_and(|m| {
                m.plugin.name == offered.name
                    && offered.manifest.is_none_or(|new| new.connects_within(&m))
                    && m.name_in(offered.lang) == offered.name_here
                    && version_order(offered.version, &m.plugin.version)
                        == std::cmp::Ordering::Greater
            })
    }

    /// Whether the file of SHA-256 `sha256` from `origin`, which has its id,
    /// is another plugin: from elsewhere, and not the very same file. It is
    /// not installed over this one ([`TAKEN`]).
    pub fn is_another(&self, sha256: &str, origin: &Origin) -> bool {
        self.sha256 != sha256 && !self.origin.same_source(origin)
    }

    /// Its manifest, read. `None` for one this Clew cannot read (written by
    /// a later one): the plugin is left alone, not run.
    pub fn manifest(&self) -> Option<Manifest> {
        Manifest::parse(&self.manifest).ok()
    }

    /// The permissions granted, as bits.
    pub fn granted(&self) -> u8 {
        permission_bits(&self.permissions)
    }

    /// Since when this plugin is installed: what the plugins are put in
    /// order by where two of them want one thing, a key above all. A new
    /// build installed over it keeps it; removed and installed again, it
    /// is new. A record from before it was kept gives when it was last
    /// approved.
    pub fn since(&self) -> u64 {
        match self.first_installed {
            0 => self.installed,
            at => at,
        }
    }
}

/// How `plugins.toml` is kept. What a later Clew adds to a plugin's record is
/// the record's own ([`Record::later`]), and not carried over by the plugin's
/// id: another build installed in its place begins without it.
const FORMAT: Format = Format {
    toml: true,
    ..Format::numbered_in("format")
};

/// Every plugin installed, by id.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Store {
    #[serde(default)]
    pub plugin: BTreeMap<String, Record>,
    #[serde(flatten)]
    pub later: toml::Table,
}

/// One writer in this process at a time; the file lock extends it to other
/// Clew processes.
static SAVE_LOCK: Mutex<()> = Mutex::new(());

impl Store {
    /// The store, or an empty one when there is none or it cannot be read.
    /// For reading what is installed; never for writing back.
    pub fn load(data: &Path) -> Store {
        Store::load_checked(data).unwrap_or_default()
    }

    /// The store; its file, and why not, when there is one that cannot be
    /// used, so that it is never overwritten with less than it holds.
    pub fn load_checked(data: &Path) -> Result<Store, (PathBuf, StoreError)> {
        kept::read_or_default(store_path(data), &FORMAT)
    }

    /// Change the store under its lock, read afresh, and write it back
    /// atomically: two Clew windows, or two Clew processes, add to it
    /// rather than overwrite each other.
    pub fn update<T>(
        data: &Path,
        change: impl FnOnce(&mut Store) -> Result<T, String>,
    ) -> Result<T, String> {
        Self::locked(data, change, false)
    }

    /// [`Store::update`], then — still under the lock — the copies no
    /// record names any more removed. Swept outside it, an install between
    /// another's copy and its record lost its copy to the sweep.
    fn update_and_sweep<T>(
        data: &Path,
        change: impl FnOnce(&mut Store) -> Result<T, String>,
    ) -> Result<T, String> {
        Self::locked(data, change, true)
    }

    fn locked<T>(
        data: &Path,
        change: impl FnOnce(&mut Store) -> Result<T, String>,
        sweep: bool,
    ) -> Result<T, String> {
        let _serialized = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clew_core::derived::ensure_private_dir(data).map_err(|e| e.to_string())?;
        let path = store_path(data);
        let _exclusive = clew_core::statefile::lock_named(&path, "plugins.toml.lock")
            .map_err(|e| format!("cannot lock {}: {e}", path.display()))?;
        let held = kept::read(&path, &FORMAT).map_err(|e| e.at(&path))?;
        let (mut store, original) = Held::<Store>::parts(held);
        let out = change(&mut store)?;
        kept::write(&path, &store, original.as_ref(), &FORMAT).map_err(|e| e.to_string())?;
        if sweep {
            sweep_unused(data, &store);
        }
        Ok(out)
    }

    /// The plugins that are on, with their manifests, by id.
    pub fn enabled(&self) -> impl Iterator<Item = (&str, &Record, Manifest)> {
        self.plugin.iter().filter_map(|(id, record)| {
            (record.enabled)
                .then(|| record.manifest())
                .flatten()
                .map(|m| (id.as_str(), record, m))
        })
    }
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Why [`install`] installed nothing: an id names one plugin, and the one
/// installed under it is the user's until they remove it.
pub const TAKEN: &str = "another plugin with its ID is installed";

/// Install `bytes` — the file the user just approved, as [`crate::inspect()`]
/// read it — granting what its code needs: copy it where Clew runs it from,
/// and record the approval. Takes the place of another version of the same
/// plugin, never of another plugin of its id ([`Record::is_another`]).
pub fn install(
    data: &Path,
    bytes: &[u8],
    inspected: &Inspected,
    origin: Origin,
) -> Result<Record, String> {
    let sha256: [u8; 32] = Sha256::digest(bytes).into();
    if sha256 != inspected.sha256 {
        return Err(FILE_CHANGED.into());
    }
    let fingerprint = fingerprint(&sha256);
    let installed = now();
    let mut record = Record {
        fingerprint,
        sha256: hex(&sha256),
        permissions: inspected.permissions(),
        enabled: true,
        installed,
        first_installed: installed,
        origin,
        manifest: inspected.manifest.to_toml(),
        auto_update: true,
        settings: BTreeMap::new(),
        later: toml::Table::new(),
    };
    let id = inspected.manifest.plugin.id.clone();
    let named = id.clone();
    // The copy, its record and the sweep under one lock: no other install
    // or remove sweeps between the copy written and its record.
    Store::update_and_sweep(data, move |store| {
        // A new build of a plugin installed: its place among the others
        // is the one it had.
        if let Some(before) = store.plugin.get(&id) {
            if before.is_another(&record.sha256, &record.origin) {
                return Err(TAKEN.into());
            }
            record.first_installed = before.since();
            // And how the user set it up.
            record.auto_update = before.auto_update;
            record.settings = before.settings.clone();
        }
        write_copy(data, &record.fingerprint, bytes)?;
        store.plugin.insert(id, record.clone());
        Ok(record)
    })
    .inspect(|_| forget_tokens(data, &named, Some(&inspected.manifest)))
}

/// The tokens of the plugin `id` that nothing of `manifest` asks for any
/// more go, and with none — it was removed — all of them. One that cannot
/// be taken out is said in the log: the plugin itself is as asked.
fn forget_tokens(data: &Path, id: &str, manifest: Option<&Manifest>) {
    if let Err(why) = crate::tokens::keep_only(data, id, manifest) {
        eprintln!("[clew] the tokens of the plugin {id} were not taken out: {why}");
    }
}

/// Why [`update`] installed nothing: what it was asked to install is for the
/// user to say, or is there already.
pub const NOT_AN_UPDATE: &str = "it is for the user to say whether to install it";

/// Install `bytes`, a later version the registry lists at `from` of a plugin
/// installed, with nobody asked: only where [`Record::may_update`] says so
/// of the record as it is now, under the store's lock; `lang` is the
/// reader's language. All that is the user's stays — on or off, its
/// settings, its place.
pub fn update(
    data: &Path,
    bytes: &[u8],
    inspected: &Inspected,
    from: &str,
    lang: &str,
) -> Result<Record, String> {
    let sha256: [u8; 32] = Sha256::digest(bytes).into();
    if sha256 != inspected.sha256 {
        return Err(FILE_CHANGED.into());
    }
    let plugin = &inspected.manifest.plugin;
    let offered = Offered {
        from,
        version: &plugin.version,
        needs: inspected.needs,
        manifest: Some(&inspected.manifest),
        name: &plugin.name,
        name_here: inspected.manifest.name_in(lang),
        lang,
    };
    Store::update_and_sweep(data, |store| {
        let before = store
            .plugin
            .get(&plugin.id)
            .filter(|r| r.may_update(offered))
            .ok_or(NOT_AN_UPDATE)?;
        let record = Record {
            fingerprint: fingerprint(&sha256),
            sha256: hex(&sha256),
            permissions: inspected.permissions(),
            installed: now(),
            origin: Origin::Registry(from.to_string()),
            manifest: inspected.manifest.to_toml(),
            ..before.clone()
        };
        write_copy(data, &record.fingerprint, bytes)?;
        store.plugin.insert(plugin.id.clone(), record.clone());
        Ok(record)
    })
    .inspect(|_| forget_tokens(data, &plugin.id, Some(&inspected.manifest)))
}

/// Write the approved copy, read-only, unless it is there already with the
/// same bytes (the same fingerprint is the same file).
fn write_copy(data: &Path, fingerprint: &str, bytes: &[u8]) -> Result<(), String> {
    let dir = installed_dir(data);
    clew_core::derived::ensure_private_dir(&plugins_dir(data)).map_err(|e| e.to_string())?;
    clew_core::derived::ensure_private_dir(&dir).map_err(|e| e.to_string())?;
    let path = installed_path(data, fingerprint);
    if let Ok(existing) = read_capped(&path) {
        if Sha256::digest(&existing)[..] == Sha256::digest(bytes)[..] {
            return Ok(());
        }
        // A copy that is not what its name says: replace it.
        make_writable(&path);
    }
    clew_core::statefile::write_atomic(&path, bytes).map_err(|e| format!("{NOT_KEPT}: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o400));
    }
    #[cfg(not(unix))]
    {
        if let Ok(meta) = std::fs::metadata(&path) {
            let mut permissions = meta.permissions();
            permissions.set_readonly(true);
            let _ = std::fs::set_permissions(&path, permissions);
        }
    }
    Ok(())
}

/// Let `path` be replaced or removed (a read-only file cannot be on
/// Windows).
pub(crate) fn make_writable(path: &Path) {
    #[cfg(not(unix))]
    if let Ok(meta) = std::fs::metadata(path) {
        let mut permissions = meta.permissions();
        #[expect(clippy::permissions_set_readonly_false, reason = "Windows only")]
        permissions.set_readonly(false);
        let _ = std::fs::set_permissions(path, permissions);
    }
    #[cfg(unix)]
    let _ = path;
}

/// `path`'s bytes: a plain file (no symlink, no FIFO), [`MAX_PLUGIN_BYTES`]
/// at most.
pub fn read_capped(path: &Path) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let file = clew_core::statefile::open_plain_checked(path)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "it is not there".to_string())?;
    let mut bytes = Vec::new();
    file.take(MAX_PLUGIN_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > MAX_PLUGIN_BYTES {
        return Err("it is larger than a plugin may be".into());
    }
    Ok(bytes)
}

/// Why a plugin's approved copy is not run: it is gone, unreadable, or not
/// the file approved (changed on disk since) — each fixed the same way. Said
/// to the user, who can do what it says: installed again, the copy is
/// written anew. Removed first, as this said to, the plugin's saved data
/// went with it, for nothing.
pub const CHANGED: &str = "Clew's copy of the plugin is missing or has changed since you approved it. Install the plugin again from the registry or its file, or ask the agent that made it to install it again.";

/// Why a plugin was not installed: its file changed between being read and
/// approved, or could not be written (followed by ": " and why).
pub const FILE_CHANGED: &str = "the plugin's file changed after it was read";
pub const NOT_KEPT: &str = "could not save the plugin";

/// The approved copy of `record`'s plugin, checked to be the file approved.
pub fn read_approved(data: &Path, record: &Record) -> Result<Vec<u8>, String> {
    let path = installed_path(data, &record.fingerprint);
    // Gone or unreadable is no crash to try again, nor its source's fault:
    // installed again, the copy is written anew.
    let bytes = read_capped(&path).map_err(|_| CHANGED.to_string())?;
    let sha256: [u8; 32] = Sha256::digest(&bytes).into();
    if hex(&sha256) != record.sha256 || fingerprint(&sha256) != record.fingerprint {
        return Err(CHANGED.into());
    }
    Ok(bytes)
}

/// Turn the plugin `id` on or off.
pub fn set_enabled(data: &Path, id: &str, on: bool) -> Result<(), String> {
    Store::update(data, |store| {
        let record = store
            .plugin
            .get_mut(id)
            .ok_or_else(|| format!("no plugin \"{id}\" is installed"))?;
        record.enabled = on;
        Ok(())
    })
}

/// Keep the plugin `id` up to date with nobody asked, or not
/// ([`Record::auto_update`]).
pub fn set_auto_update(data: &Path, id: &str, on: bool) -> Result<(), String> {
    Store::update(data, |store| {
        let record = store
            .plugin
            .get_mut(id)
            .ok_or_else(|| format!("no plugin \"{id}\" is installed"))?;
        record.auto_update = on;
        Ok(())
    })
}

/// Set the setting `setting` of the plugin `id` to `value`: refused where
/// the version installed has no such setting, or it takes no such value.
pub fn set_setting(
    data: &Path,
    id: &str,
    setting: &str,
    value: SettingValue,
) -> Result<(), String> {
    Store::update(data, |store| {
        let record = store
            .plugin
            .get_mut(id)
            .ok_or_else(|| format!("no plugin \"{id}\" is installed"))?;
        let manifest = record.manifest();
        let declared = manifest
            .as_ref()
            .and_then(|m| m.setting(setting))
            .filter(|s| s.takes(&value))
            .ok_or_else(|| {
                format!("the plugin \"{id}\" has no setting \"{setting}\" that takes this")
            })?;
        // Kept only where it is not the default: one put back follows the
        // default of the versions to come.
        if value == declared.initial() {
            record.settings.remove(setting);
        } else {
            record.settings.insert(setting.to_string(), value);
        }
        Ok(())
    })
}

/// Remove the plugin `id`, its file, and the tokens it was given.
pub fn remove(data: &Path, id: &str) -> Result<(), String> {
    Store::update_and_sweep(data, |store| {
        store
            .plugin
            .remove(id)
            .map(drop)
            .ok_or_else(|| format!("no plugin \"{id}\" is installed"))
    })?;
    forget_tokens(data, id, None);
    Ok(())
}

/// Remove the copies no record names any more. Best effort: a copy left
/// behind is never run.
pub fn sweep(data: &Path) {
    // Under the store's lock, as installs and removes sweep.
    let _ = Store::update_and_sweep(data, |_| Ok(()));
}

/// Remove the copies `store` names none of. Called under the store's lock.
fn sweep_unused(data: &Path, store: &Store) {
    let keep: Vec<String> = store
        .plugin
        .values()
        .map(|r| format!("{}.wasm", r.fingerprint))
        .collect();
    let Ok(entries) = std::fs::read_dir(installed_dir(data)) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".wasm") && !keep.contains(&name) {
            make_writable(&entry.path());
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::tests_support;

    /// A directory of the test's own, removed when it ends, a failing
    /// test's included.
    fn temp(name: &str) -> clew_core::testutil::TempDir {
        clew_core::testutil::TempDir::new(&format!("plugin-store-{name}"))
    }

    /// An `Inspected` for `bytes`, as if read from a plugin file.
    fn inspected(bytes: &[u8], needs: u8) -> Inspected {
        Inspected {
            manifest: tests_support::manifest(),
            imports: Vec::new(),
            exports: Vec::new(),
            needs,
            sha256: Sha256::digest(bytes).into(),
            api: crate::inspect::Api::V0_5,
        }
    }

    #[test]
    fn an_installed_plugin_is_recorded_and_its_copy_read_back() {
        let data = temp("install");
        let bytes = b"plugin bytes, version one";
        let record = install(
            &data,
            bytes,
            &inspected(bytes, clew_rules::plugin::READ),
            Origin::Ask,
        )
        .unwrap();
        assert_eq!(record.permissions, ["read"]);
        assert_eq!(record.granted(), clew_rules::plugin::READ);
        let store = Store::load_checked(&data).unwrap();
        assert_eq!(store.plugin["sample"], record);
        assert_eq!(store.enabled().count(), 1);
        assert_eq!(read_approved(&data, &record).unwrap(), bytes);

        // A new version replaces the old, whose copy goes.
        let two = b"plugin bytes, version two";
        let newer = install(&data, two, &inspected(two, 0), Origin::File("x".into())).unwrap();
        assert!(!installed_path(&data, &record.fingerprint).exists());
        assert_eq!(read_approved(&data, &newer).unwrap(), two);
        assert_eq!(Store::load(&data).plugin.len(), 1);
    }

    #[test]
    fn a_copy_changed_after_approval_is_refused() {
        let data = temp("tamper");
        let bytes = b"approved";
        let record = install(&data, bytes, &inspected(bytes, 0), Origin::Ask).unwrap();
        let path = installed_path(&data, &record.fingerprint);
        make_writable(&path);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        std::fs::write(&path, b"changed").unwrap();
        assert_eq!(read_approved(&data, &record).unwrap_err(), CHANGED);
        // Gone is the same: installed again, not tried again.
        std::fs::remove_file(&path).unwrap();
        assert_eq!(read_approved(&data, &record).unwrap_err(), CHANGED);
    }

    #[test]
    fn bytes_that_are_not_what_was_inspected_are_not_installed() {
        let data = temp("mismatch");
        let err = install(&data, b"other", &inspected(b"inspected", 0), Origin::Ask).unwrap_err();
        assert!(err.contains("changed after it was read"));
        assert!(Store::load(&data).plugin.is_empty());
    }

    #[test]
    fn a_plugin_is_turned_off_and_removed() {
        let data = temp("toggle");
        let bytes = b"toggle me";
        let record = install(&data, bytes, &inspected(bytes, 0), Origin::Ask).unwrap();
        set_enabled(&data, "sample", false).unwrap();
        let store = Store::load(&data);
        assert!(!store.plugin["sample"].enabled);
        assert_eq!(store.enabled().count(), 0);
        remove(&data, "sample").unwrap();
        assert!(Store::load(&data).plugin.is_empty());
        assert!(!installed_path(&data, &record.fingerprint).exists());
        assert!(remove(&data, "sample").unwrap_err().contains("no plugin"));
        assert!(set_enabled(&data, "nope", true).is_err());
    }

    #[test]
    fn an_unreadable_store_is_never_overwritten() {
        let data = temp("unreadable");
        std::fs::write(store_path(&data), "[plugin.x\n").unwrap();
        let bytes = b"anything";
        assert!(install(&data, bytes, &inspected(bytes, 0), Origin::Ask).is_err());
        assert_eq!(
            std::fs::read_to_string(store_path(&data)).unwrap(),
            "[plugin.x\n"
        );
    }

    const LISTED: &str = "https://github.com/ada/sample/releases/download/v1/sample.wasm";

    /// `bytes` as the version `version` of the sample plugin, needing
    /// `needs`.
    fn version(bytes: &[u8], version: &str, needs: u8) -> Inspected {
        let mut one = inspected(bytes, needs);
        one.manifest.plugin.version = version.into();
        one
    }

    /// [`super::update`], for a reader of Chinese.
    fn update(
        data: &Path,
        bytes: &[u8],
        inspected: &Inspected,
        from: &str,
    ) -> Result<Record, String> {
        super::update(data, bytes, inspected, from, "zh")
    }

    /// A later version of a plugin from the registry is installed with
    /// nobody asked while nothing they approved changes, and what they set
    /// stays; anything else is theirs to say, and the plugin stays as it is.
    #[test]
    fn only_what_changes_nothing_approved_updates_unasked() {
        use clew_rules::plugin::{GIT, READ};
        let data = temp("update");
        let next = "https://github.com/ada/sample/releases/download/v2/sample.wasm";
        let from = Origin::Registry(LISTED.into());
        install(&data, b"one", &version(b"one", "1.0.0", READ), from).unwrap();
        set_enabled(&data, "sample", false).unwrap();
        let before = Store::load_checked(&data).unwrap().plugin["sample"].clone();

        let refused = |bytes: &[u8], inspected: &Inspected, at: &str| {
            assert_eq!(
                update(&data, bytes, inspected, at).unwrap_err(),
                NOT_AN_UPDATE
            );
            let now = Store::load_checked(&data).unwrap();
            assert_eq!(now.plugin["sample"], before, "as it was");
            assert!(read_approved(&data, &before).is_ok(), "its copy too");
        };
        // A permission it did not have.
        refused(b"two", &version(b"two", "2.0.0", READ | GIT), next);
        // From somewhere else.
        refused(
            b"two",
            &version(b"two", "2.0.0", READ),
            "https://github.com/eve/sample/releases/download/v2/sample.wasm",
        );
        // No later, or the same.
        refused(b"two", &version(b"two", "1.0.0", READ), next);
        refused(b"two", &version(b"two", "0.9.0", READ), next);
        // Another name under its id.
        let mut renamed = version(b"two", "2.0.0", READ);
        renamed.manifest.plugin.name = "Clew Helper".into();
        refused(b"two", &renamed, next);
        // Or another one in the reader's language alone.
        let named_in = |lang: &str| {
            let mut one = version(b"two", "2.0.0", READ);
            let name = crate::manifest::Translation {
                name: Some("Clew 助手".into()),
                description: None,
            };
            one.manifest.plugin.translations.insert(lang.into(), name);
            one
        };
        refused(b"two", &named_in("zh"), next);
        assert!(before.may_update(Offered {
            from: "https://github.com/Ada/Sample/releases/download/v2/sample.wasm",
            version: "2.0.0",
            needs: READ,
            manifest: None,
            name: &before.manifest().unwrap().plugin.name,
            name_here: named_in("ja").manifest.name_in("zh"),
            lang: "zh",
        }));
        // A file that is not the one read.
        assert_eq!(
            update(&data, b"other", &version(b"two", "2.0.0", READ), next).unwrap_err(),
            FILE_CHANGED
        );

        // The same permissions, or fewer: updated, and still off.
        let after = update(&data, b"two", &version(b"two", "2.0.0", READ), next).unwrap();
        assert!(!after.enabled);
        assert_eq!(after.first_installed, before.first_installed);
        assert_eq!(after.origin, Origin::Registry(next.into()));
        assert_eq!(read_approved(&data, &after).unwrap(), b"two");
        assert!(
            read_approved(&data, &before).is_err(),
            "the old copy is gone"
        );
        let after = update(&data, b"three", &version(b"three", "3.0.0", 0), next).unwrap();
        assert_eq!(after.granted(), 0, "what it gave up is asked for again");
        assert_eq!(
            update(&data, b"four", &version(b"four", "4.0.0", READ), next).unwrap_err(),
            NOT_AN_UPDATE
        );

        // Told not to: never.
        set_auto_update(&data, "sample", false).unwrap();
        let four = version(b"four", "4.0.0", 0);
        assert_eq!(
            update(&data, b"four", &four, next).unwrap_err(),
            NOT_AN_UPDATE
        );
        // Installed by the user's word, it is still told not to.
        let record = install(&data, b"four", &four, Origin::Registry(next.into())).unwrap();
        assert!(!record.auto_update);
        set_auto_update(&data, "sample", true).unwrap();
        // One not from the registry, or not installed, is never updated.
        let five = version(b"five", "5.0.0", 0);
        install(&data, b"four", &four, Origin::File("/tmp/s.wasm".into())).unwrap();
        assert_eq!(
            update(&data, b"five", &five, next).unwrap_err(),
            NOT_AN_UPDATE
        );
        remove(&data, "sample").unwrap();
        assert_eq!(
            update(&data, b"five", &five, next).unwrap_err(),
            NOT_AN_UPDATE
        );
    }

    /// A later version that asks more of the service it connects to, or
    /// another, is the user's to say; the token given for it stays with
    /// what still asks for it, and goes with the plugin.
    #[test]
    fn a_wider_connection_is_not_an_update() {
        use clew_rules::plugin::NET;
        let data = temp("connects");
        let next = "https://github.com/ada/sample/releases/download/v2/sample.wasm";
        let connects = |bytes: &[u8], number: &str, host: &str, paths: &[&str]| {
            let mut one = version(bytes, number, NET);
            one.manifest.plugin.permissions = vec!["network".into()];
            one.manifest.connections = vec![crate::manifest::Connection {
                id: "api".into(),
                title: "Service".into(),
                address: format!("https://{host}"),
                get: paths.iter().map(|p| p.to_string()).collect(),
                post: Vec::new(),
                token: "https://example.com".into(),
                header: String::new(),
                field: String::new(),
                probe: String::new(),
                refused: Vec::new(),
                description: String::new(),
                translations: BTreeMap::new(),
            }];
            one
        };
        let one = connects(b"one", "1.0.0", "a.example.com", &["/x"]);
        let from = Origin::Registry(LISTED.into());
        install(&data, b"one", &one, from).unwrap();
        let service = one.manifest.connections[0].clone();
        let given = crate::tokens::Given {
            address: service.address.clone(),
            token: "abc".into(),
        };
        crate::tokens::keep(&data, "sample", &service, given).unwrap();
        for wider in [
            connects(b"two", "2.0.0", "a.example.com", &["/x", "/y"]),
            connects(b"two", "2.0.0", "b.example.com", &["/x"]),
        ] {
            let why = update(&data, b"two", &wider, next).unwrap_err();
            assert_eq!(why, NOT_AN_UPDATE);
        }
        let same = connects(b"two", "2.0.0", "a.example.com", &["/x"]);
        update(&data, b"two", &same, next).unwrap();
        assert!(crate::tokens::connected(&data, "sample", &service));
        // Approved by the user, it connects elsewhere from now on.
        let moved = connects(b"three", "3.0.0", "b.example.com", &["/x"]);
        let record = install(&data, b"three", &moved, Origin::Registry(next.into())).unwrap();
        assert!(!crate::tokens::connected(&data, "sample", &service));
        let service = record.manifest().unwrap().connections[0].clone();
        let given = crate::tokens::Given {
            address: service.address.clone(),
            token: "abc".into(),
        };
        crate::tokens::keep(&data, "sample", &service, given).unwrap();
        remove(&data, "sample").unwrap();
        assert!(!crate::tokens::connected(&data, "sample", &service));
    }

    /// What the user set a plugin's settings to is kept through its new
    /// versions, and not given to another plugin that takes its id; only a
    /// value the setting takes is kept, and one put back to its default is
    /// not.
    #[test]
    fn what_the_user_set_is_kept() {
        use SettingValue::{Number, Switch, Text};
        let data = temp("settings");
        let mut one = inspected(b"one", 0);
        one.manifest = Manifest::parse(&format!(
            "{}\n[[setting]]\nid = \"all\"\ntitle = \"All\"\ntype = \"switch\"\n\n\
             [[setting]]\nid = \"most\"\ntitle = \"Most\"\ntype = \"number\"\nmax = 9\n",
            one.manifest.to_toml()
        ))
        .unwrap();
        install(&data, b"one", &one, Origin::Ask).unwrap();
        let settings = |data: &Path| {
            Store::load_checked(data).unwrap().plugin["sample"]
                .settings
                .clone()
        };
        set_setting(&data, "sample", "all", Switch(true)).unwrap();
        set_setting(&data, "sample", "most", Number(7)).unwrap();
        for (id, setting, value) in [
            ("sample", "most", Number(10)),
            ("sample", "most", Text("7".into())),
            ("sample", "none", Switch(true)),
            ("other", "all", Switch(true)),
        ] {
            assert!(set_setting(&data, id, setting, value).is_err(), "{setting}");
        }
        assert_eq!(
            settings(&data),
            BTreeMap::from([("all".into(), Switch(true)), ("most".into(), Number(7))])
        );
        set_setting(&data, "sample", "all", Switch(false)).unwrap();
        assert_eq!(
            settings(&data),
            BTreeMap::from([("most".into(), Number(7))])
        );

        // A new build of it, and a version with nothing to set.
        let mut two = one.clone();
        two.sha256 = Sha256::digest(b"two").into();
        install(&data, b"two", &two, Origin::Ask).unwrap();
        assert_eq!(settings(&data).len(), 1);
        // Another plugin of its id is not put in its place: the registry's
        // over one's own, nor one of another repository over the registry's.
        // The very same file is the same plugin, wherever it is from.
        let mut three = one.clone();
        three.sha256 = Sha256::digest(b"three").into();
        let refused = |from: &str| {
            let before = Store::load_checked(&data).unwrap();
            let origin = Origin::Registry(from.into());
            assert_eq!(install(&data, b"three", &three, origin), Err(TAKEN.into()));
            assert_eq!(Store::load_checked(&data).unwrap(), before);
        };
        refused(LISTED);
        install(&data, b"two", &two, Origin::Registry(LISTED.into())).unwrap();
        assert_eq!(settings(&data).len(), 1);
        refused(&LISTED.replace("/ada/", "/eve/"));
        install(&data, b"three", &three, Origin::Registry(LISTED.into())).unwrap();
        assert_eq!(settings(&data).len(), 1);
    }

    /// A list written before plugins had settings reads: kept up to date,
    /// and nothing set. What says no more than that is not written.
    #[test]
    fn a_list_from_before_settings_reads() {
        let data = temp("before-settings");
        install(&data, b"one", &inspected(b"one", 0), Origin::Ask).unwrap();
        let text = std::fs::read_to_string(store_path(&data)).unwrap();
        assert!(
            !text.contains("auto_update") && !text.contains("settings"),
            "{text}"
        );
        let store = Store::load_checked(&data).unwrap();
        assert!(store.plugin["sample"].auto_update);
        set_auto_update(&data, "sample", false).unwrap();
        assert!(!Store::load_checked(&data).unwrap().plugin["sample"].auto_update);
    }

    /// One from the registry is known again as such, and is kept as a
    /// Clew from before the registry reads it.
    #[test]
    fn where_a_plugin_came_from_is_kept() {
        #[derive(Serialize, Deserialize)]
        struct Of {
            origin: Origin,
        }
        let address = "https://github.com/ada/todo-map/releases/download/v1/todo-map.wasm";
        for (origin, kept) in [
            (Origin::Ask, "origin = \"ask\"\n".to_string()),
            (
                Origin::Agent("Claude Code".into()),
                "[origin]\nagent = \"Claude Code\"\n".into(),
            ),
            (
                Origin::File("/tmp/a.wasm".into()),
                "[origin]\nfile = \"/tmp/a.wasm\"\n".into(),
            ),
            (
                Origin::Registry(address.into()),
                format!("[origin]\nfile = \"{address}\"\n"),
            ),
        ] {
            let of = Of {
                origin: origin.clone(),
            };
            assert_eq!(toml::to_string(&of).unwrap(), kept);
            assert_eq!(toml::from_str::<Of>(&kept).unwrap().origin, origin);
        }
    }

    /// A plugin keeps its place among the plugins — since when it is
    /// installed — through every build installed over it; removed and
    /// installed again, it is new. A record from before the place was
    /// kept reads, and gives when it was last approved.
    #[test]
    fn a_new_build_keeps_since_when_its_plugin_is_installed() {
        let data = temp("since");
        let one = b"build one";
        let first = install(&data, one, &inspected(one, 0), Origin::Ask).unwrap();
        assert_eq!(first.first_installed, first.installed);
        // Long ago, as the record has it.
        Store::update(&data, |store| {
            let record = store.plugin.get_mut("sample").unwrap();
            record.installed = 1_000;
            record.first_installed = 1_000;
            Ok(())
        })
        .unwrap();
        let two = b"build two";
        let second = install(&data, two, &inspected(two, 0), Origin::Ask).unwrap();
        assert!(second.installed > 1_000, "approved now");
        assert_eq!(second.since(), 1_000, "in the place it had");
        assert_eq!(Store::load_checked(&data).unwrap().plugin["sample"], second);

        // Written before the place was kept: no such field.
        let text = std::fs::read_to_string(store_path(&data)).unwrap();
        let old: String = text
            .lines()
            .filter(|l| !l.starts_with("first_installed"))
            .map(|l| format!("{l}\n"))
            .collect();
        assert_ne!(old, text);
        std::fs::write(store_path(&data), old).unwrap();
        let read = Store::load_checked(&data).unwrap().plugin["sample"].clone();
        assert_eq!((read.first_installed, read.since()), (0, read.installed));
        // A build over it starts from when it was last approved.
        let three = b"build three";
        let third = install(&data, three, &inspected(three, 0), Origin::Ask).unwrap();
        assert_eq!(third.since(), read.installed);

        remove(&data, "sample").unwrap();
        let again = install(&data, one, &inspected(one, 0), Origin::Ask).unwrap();
        assert_eq!(again.since(), again.installed, "new once removed");
    }

    #[test]
    fn what_a_later_clew_wrote_is_kept() {
        let data = temp("later");
        let bytes = b"kept";
        install(&data, bytes, &inspected(bytes, 0), Origin::Ask).unwrap();
        let text = std::fs::read_to_string(store_path(&data)).unwrap();
        let text = format!("future = 1\n{}\nsignature = \"abc\"\n", text);
        std::fs::write(store_path(&data), text).unwrap();
        set_enabled(&data, "sample", false).unwrap();
        let store = Store::load_checked(&data).unwrap();
        assert_eq!(
            store.later.get("future").and_then(|v| v.as_integer()),
            Some(1)
        );
        assert_eq!(
            store.plugin["sample"]
                .later
                .get("signature")
                .and_then(|v| v.as_str()),
            Some("abc")
        );
    }
}
