//! The plugins the user installed: what they approved of each, and the
//! copy of each file Clew runs.
//!
//! `<data>/plugins.toml` records, per plugin id, the fingerprint of the file
//! the user approved, the permissions they granted, whether it is on, where
//! it came from, and its manifest (so Clew lists a plugin's commands at
//! startup without reading any plugin). It is a file of its own, not a table
//! of `trust.toml`: an older Clew rewriting `trust.toml` would drop a table
//! it does not know.
//!
//! The bytes the user approved are copied to
//! `<data>/plugins/installed/<fingerprint>.wasm`, read-only, and Clew runs
//! that copy and nothing else, checking its digest each time it reads it.
//! A rebuild after the approval cannot change what runs: a new build is a
//! new fingerprint, and a new question.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::inspect::{Inspected, MAX_PLUGIN_BYTES, fingerprint, hex};
use crate::manifest::{Manifest, permission_bits};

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
#[serde(rename_all = "lowercase")]
pub enum Origin {
    /// Made by Clew's Ask agent.
    Ask,
    /// Made by an agent over ACP, by its name.
    Agent(String),
    /// A file the user picked, by its path.
    File(String),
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
    /// When it was approved, in seconds since 1970.
    pub installed: u64,
    /// When its id was first approved, kept through every build installed
    /// over it since: its place among the plugins ([`Record::since`]). 0
    /// in a record written before this was kept.
    #[serde(default)]
    pub first_installed: u64,
    pub origin: Origin,
    /// Its `plugin.toml`, as its file carries it.
    pub manifest: String,
    /// Fields a later Clew wrote, kept as they are when this one rewrites
    /// the record.
    #[serde(flatten)]
    pub later: toml::Table,
}

impl Record {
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

    /// The store; an error when it exists but cannot be read or parsed, so
    /// that it is never overwritten with less than it holds.
    pub fn load_checked(data: &Path) -> Result<Store, String> {
        let path = store_path(data);
        match clew_core::statefile::read_checked(&path) {
            Ok(None) => Ok(Store::default()),
            Ok(Some(text)) => {
                toml::from_str(&text).map_err(|e| format!("{}: {}", path.display(), e.message()))
            }
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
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
        let mut store = Store::load_checked(data)?;
        let out = change(&mut store)?;
        let text = toml::to_string(&store).map_err(|e| e.to_string())?;
        clew_core::statefile::write_atomic(&path, text.as_bytes()).map_err(|e| e.to_string())?;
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

/// Install `bytes` — the file the user just approved, as [`crate::inspect()`]
/// read it — granting what its code needs: copy it where Clew runs it from,
/// and record the approval. Replaces an earlier version of the same id.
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
        later: toml::Table::new(),
    };
    let id = inspected.manifest.plugin.id.clone();
    // The copy, its record and the sweep under one lock: no other install
    // or remove sweeps between the copy written and its record.
    Store::update_and_sweep(data, move |store| {
        // A new build of a plugin installed: its place among the others
        // is the one it had.
        if let Some(before) = store.plugin.get(&id) {
            record.first_installed = before.since();
        }
        write_copy(data, &record.fingerprint, bytes)?;
        store.plugin.insert(id, record.clone());
        Ok(record)
    })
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
fn read_capped(path: &Path) -> Result<Vec<u8>, String> {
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
/// the file approved (changed on disk since) — each fixed the same way. Said to the user, who can do what it says:
/// installed again, the copy is written anew. Removed first, as this said
/// to, the plugin's saved data went with it, for nothing.
pub const CHANGED: &str = "Clew's copy of the plugin is missing or has changed since you approved it. Install the plugin again from its file, or ask the agent that made it to install it again.";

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

/// Remove the plugin `id`, and its file.
pub fn remove(data: &Path, id: &str) -> Result<(), String> {
    Store::update_and_sweep(data, |store| {
        store
            .plugin
            .remove(id)
            .map(drop)
            .ok_or_else(|| format!("no plugin \"{id}\" is installed"))
    })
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
            api: crate::inspect::Api::V0_2,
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
