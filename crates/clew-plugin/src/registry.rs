//! The plugin registry (github.com/RutaTang/Clew-Plugin-Registry): its list
//! of plugins, and a listed plugin's file.
//!
//! The registry keeps one file, `index.json`, made from an entry for each
//! plugin: where its file is, the SHA-256 of that file, and what the file
//! says of itself. It is read when the user opens the list, and a copy is
//! kept so that the list is there at once the next time, and offline.
//!
//! Nothing here installs anything, and nothing the index says is believed
//! of a plugin: a file is taken only if it is the one listed, by its
//! SHA-256, and what it is and may do is then read from the file itself
//! ([`crate::inspect()`]), as for a file the user picked, before the user is
//! asked.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::inspect::{Api, Inspected, MAX_PLUGIN_BYTES, hex};
use crate::manifest::{permission_bits, version_order};

/// Where the index is. `CLEW_PLUGIN_REGISTRY` names another, for a registry
/// of one's own and for tests.
const INDEX_URL: &str =
    "https://raw.githubusercontent.com/RutaTang/Clew-Plugin-Registry/index/index.json";

/// The layout of the index this Clew reads.
const FORMAT: u64 = 1;

/// The largest index read: thousands of plugins.
const MAX_INDEX_BYTES: u64 = 8 * 1024 * 1024;

/// How long reading the index may take.
const INDEX_DEADLINE: Duration = Duration::from_secs(30);

/// How long a plugin's file may take.
const FILE_DEADLINE: Duration = Duration::from_secs(5 * 60);

/// Why the index was not read, in words the app can say in the reader's
/// language.
pub const NEWER_FORMAT: &str = "its list needs a newer Clew";
pub const NOT_AN_INDEX: &str = "its list could not be understood";
/// Why a listed plugin's file was not taken.
pub const NOT_THE_FILE: &str = "its file is not the one the registry lists";

/// A plugin the registry lists.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Listing {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    /// The name and description in other languages, by code.
    #[serde(default)]
    pub translations: BTreeMap<String, Translated>,
    /// What it may do, by name.
    #[serde(default)]
    pub permissions: Vec<String>,
    /// The hosts it connects to, for one that may (`api.supabase.com`), and
    /// [`crate::manifest::OWN_SERVER`] for a server of the user's own.
    #[serde(default)]
    pub connects: Vec<String>,
    /// The version of the plugin API it was built for (`0.2`).
    pub api: String,
    /// SHA-256 of its file, hex.
    pub sha256: String,
    /// The repository its source is in (`https://github.com/ada/todo-map`).
    pub repo: String,
    /// Where its file is.
    pub download: String,
    #[serde(default)]
    pub commands: Vec<Titled>,
    #[serde(default)]
    pub graphs: Vec<Titled>,
    #[serde(default)]
    pub views: Vec<Titled>,
}

/// A listed plugin's name and description in another language. What a later
/// registry says besides is passed over, as in the rest of the index; a
/// `plugin.toml` is held to the fields it may have.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Translated {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
}

/// Something a plugin adds, as the index names it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Titled {
    pub title: String,
    #[serde(default)]
    pub translations: BTreeMap<String, String>,
}

impl Listing {
    /// Its name in `lang`, else as its author wrote it.
    pub fn name_in(&self, lang: &str) -> &str {
        self.translations
            .get(lang)
            .and_then(|t| t.name.as_deref())
            .unwrap_or(&self.name)
    }

    /// Its description in `lang`, else as its author wrote it.
    pub fn description_in(&self, lang: &str) -> &str {
        self.translations
            .get(lang)
            .and_then(|t| t.description.as_deref())
            .unwrap_or(&self.description)
    }

    /// Whether this Clew runs plugins of the API it was built for.
    pub fn runs_here(&self) -> bool {
        Api::of(&self.api).is_some()
    }

    /// What it may do, as bits (`clew_rules::plugin`).
    pub fn needs(&self) -> u8 {
        permission_bits(&self.permissions)
    }

    /// Its repository without the scheme: `github.com/ada/todo-map`.
    pub fn source(&self) -> &str {
        source_of(&self.repo)
    }

    /// Whether it is a later version than `version`.
    pub fn newer_than(&self, version: &str) -> bool {
        version_order(&self.version, version) == std::cmp::Ordering::Greater
    }

    /// Whether each of `words` (lower-case) is in its name, its
    /// description, its id, its repository or what it adds, in `lang` or as
    /// its author wrote them.
    pub fn has_words(&self, words: &[String], lang: &str) -> bool {
        let mut said = vec![
            self.name.as_str(),
            self.name_in(lang),
            &self.description,
            self.description_in(lang),
            &self.id,
            self.source(),
        ];
        for added in [&self.commands, &self.graphs, &self.views] {
            for one in added {
                said.push(&one.title);
                said.extend(one.translations.get(lang).map(String::as_str));
            }
        }
        let said = said.join("\n").to_lowercase();
        words.iter().all(|word| said.contains(word.as_str()))
    }

    /// Whether the index gives what Clew shows and acts on in the form the
    /// registry's checks hold it to.
    fn is_well_formed(&self) -> bool {
        let line = |text: &str, most: usize| {
            !text.trim().is_empty()
                && text.chars().count() <= most
                && !text.chars().any(char::is_control)
        };
        let titles = [&self.commands, &self.graphs, &self.views];
        clew_rules::plugin::id_ok(self.id.as_bytes(), 3)
            && line(&self.name, 60)
            && line(&self.version, 40)
            && line(&self.description, 300)
            && self.translations.values().all(|t| {
                t.name.as_deref().is_none_or(|n| line(n, 60))
                    && t.description.as_deref().is_none_or(|d| line(d, 300))
            })
            && titles.iter().all(|all| {
                all.iter().all(|one| {
                    line(&one.title, 60) && one.translations.values().all(|t| line(t, 60))
                })
            })
            && self
                .connects
                .iter()
                .all(|host| host == crate::manifest::OWN_SERVER || crate::manifest::is_host(host))
            && self.sha256.len() == 64
            && self
                .sha256
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            && is_released_by(&self.repo, &self.download)
    }
}

/// Whether `repo` is a GitHub repository and `download` a `.wasm` file of
/// one of its releases, in the registry's own form: no `..`, no escape, no
/// other path that a server could read as another repository's, which is
/// what an update with nobody asked is held to (`Record::may_update`).
fn is_released_by(repo: &str, download: &str) -> bool {
    // A segment of a path: GitHub's letters, and not a dot first.
    let segment = |text: &str, also: &[u8]| {
        (1..=100).contains(&text.len())
            && !text.starts_with('.')
            && text
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || also.contains(&b))
    };
    let named = repo
        .strip_prefix("https://github.com/")
        .and_then(|at| at.split_once('/'))
        .is_some_and(|(owner, name)| {
            segment(owner, b"-") && segment(name.trim_start_matches('.'), b"-_.")
        });
    let released = download
        .strip_prefix(repo)
        .and_then(|rest| rest.strip_prefix("/releases/download/"))
        .and_then(|rest| rest.split_once('/'))
        .is_some_and(|(tag, file)| {
            segment(tag, b"-_.+") && segment(file, b"-_.+") && file.ends_with(".wasm")
        });
    named && released
}

/// `address` without its scheme, and, of a listed plugin's file, only the
/// repository it is in: what the user is told a plugin came from.
pub fn source_of(address: &str) -> &str {
    let bare = address.strip_prefix("https://").unwrap_or(address);
    bare.split_once("/releases/download/")
        .map_or(bare, |(repo, _)| repo)
}

/// The index's plugins, by id. One the index gives in a form the registry
/// would not take is left out, and the others stand.
fn parse(body: &[u8]) -> Result<Vec<Listing>, String> {
    #[derive(Deserialize)]
    struct Index {
        format: u64,
        #[serde(default)]
        plugins: Vec<serde_json::Value>,
    }
    let index: Index = serde_json::from_slice(body).map_err(|_| NOT_AN_INDEX.to_string())?;
    if index.format > FORMAT {
        return Err(NEWER_FORMAT.into());
    }
    let mut seen = BTreeSet::new();
    let mut plugins: Vec<Listing> = index
        .plugins
        .into_iter()
        .filter_map(|one| serde_json::from_value::<Listing>(one).ok())
        .filter(|one| one.is_well_formed() && seen.insert(one.id.clone()))
        .collect();
    plugins.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(plugins)
}

/// Where the last index read is kept.
fn kept_path(data: &Path) -> PathBuf {
    crate::store::plugins_dir(data).join("registry.json")
}

/// The plugins of the last index read, if one was and it still reads.
pub fn kept(data: &Path) -> Option<Vec<Listing>> {
    let text = clew_core::statefile::read_checked(&kept_path(data)).ok()??;
    parse(text.as_bytes()).ok()
}

/// The address of the index.
pub fn index_url() -> String {
    std::env::var("CLEW_PLUGIN_REGISTRY").unwrap_or_else(|_| INDEX_URL.to_string())
}

/// Read the index at `url`, and keep it. Blocking; run off the UI thread.
pub fn fetch(data: &Path, url: &str) -> Result<Vec<Listing>, String> {
    let body = clew_core::net::get(
        url,
        &[("Accept", "application/json")],
        clew_core::net::Limits {
            max_bytes: MAX_INDEX_BYTES,
            deadline: INDEX_DEADLINE,
        },
    )?;
    let plugins = parse(&body)?;
    // Not kept, the list is still the one read: only the next opening
    // waits for it.
    let path = kept_path(data);
    if let Err(why) = clew_core::derived::ensure_private_dir(data)
        .and_then(|()| clew_core::derived::ensure_private_dir(&crate::store::plugins_dir(data)))
        .map_err(|e| e.to_string())
        .and_then(|()| clew_core::statefile::write_atomic(&path, &body).map_err(|e| e.to_string()))
    {
        eprintln!("[clew] the plugin registry's list could not be kept: {why}");
    }
    Ok(plugins)
}

/// Download the file of `listing` and read it as a plugin: only the very
/// file listed, and only if it is the plugin and the version listed.
/// Blocking; run off the UI thread. Stopped when `cancel` is set.
pub fn download(listing: &Listing, cancel: &AtomicBool) -> Result<(Vec<u8>, Inspected), String> {
    let bytes = clew_core::net::get_cancellable(
        &listing.download,
        &[],
        clew_core::net::Limits {
            max_bytes: MAX_PLUGIN_BYTES as u64,
            deadline: FILE_DEADLINE,
        },
        cancel,
    )?;
    let inspected = take(listing, &bytes)?;
    Ok((bytes, inspected))
}

/// `bytes` read as the plugin `listing` lists.
fn take(listing: &Listing, bytes: &[u8]) -> Result<Inspected, String> {
    if hex(&Sha256::digest(bytes)) != listing.sha256 {
        return Err(NOT_THE_FILE.into());
    }
    let inspected = crate::inspect(bytes)?;
    let plugin = &inspected.manifest.plugin;
    if plugin.id != listing.id || plugin.version != listing.version {
        return Err(NOT_THE_FILE.into());
    }
    Ok(inspected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clew_core::testutil::{EnvVars, TempDir};
    use serde_json::{Value, json};

    /// A test plugin's file, as built.
    fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("fixtures/{name}.wasm")))
            .unwrap()
    }

    /// The index's entry for the plugin file `bytes`, as the registry makes
    /// it: what `clew-server plugin inspect` says, and where it is.
    fn listed(bytes: &[u8]) -> Value {
        let mut one = crate::inspect(bytes).unwrap().to_json();
        let id = one["id"].as_str().unwrap().to_string();
        one["repo"] = json!(format!("https://github.com/ada/{id}"));
        one["download"] = json!(format!(
            "https://github.com/ada/{id}/releases/download/v0.1.0/{id}.wasm"
        ));
        one["size"] = json!(bytes.len());
        one
    }

    fn index(plugins: &[Value]) -> Vec<u8> {
        serde_json::to_vec(&json!({"format": 1, "plugins": plugins})).unwrap()
    }

    fn views() -> Listing {
        parse(&index(&[listed(&fixture("views"))]))
            .unwrap()
            .remove(0)
    }

    #[test]
    fn the_index_the_registry_makes_is_read() {
        let body = index(&[listed(&fixture("views")), listed(&fixture("git-log"))]);
        let plugins = parse(&body).unwrap();
        let ids: Vec<&str> = plugins.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["git-log", "views"], "by id");
        let views = &plugins[1];
        assert_eq!(views.permissions, ["read"]);
        assert_eq!(views.needs(), clew_rules::plugin::READ);
        assert_eq!(views.source(), "github.com/ada/views");
        assert_eq!(source_of(&views.download), "github.com/ada/views");
        assert!(views.runs_here());
        assert!(!views.newer_than("0.1.0") && views.newer_than("0.1.0-beta"));
        assert_eq!(parse(&index(&[])), Ok(Vec::new()));
    }

    /// One built for an API this Clew has not is listed, and known not to
    /// run here.
    #[test]
    fn a_plugin_of_a_later_api_is_listed() {
        let mut one = listed(&fixture("views"));
        one["api"] = json!("0.9");
        let plugins = parse(&index(&[one])).unwrap();
        assert!(!plugins[0].runs_here());
    }

    /// A field added to the index later is passed over; an index of a later
    /// layout, and what is no index, are said to be so.
    #[test]
    fn an_index_this_clew_cannot_read_is_said_so() {
        let mut one = listed(&fixture("views"));
        one["stars"] = json!(5);
        one["translations"] = json!({"zh": {"name": "视图", "keywords": ["表"]}});
        let plugins = parse(&index(&[one])).unwrap();
        assert_eq!(plugins[0].name_in("zh"), "视图");
        assert_eq!(
            parse(br#"{"format": 2, "plugins": []}"#),
            Err(NEWER_FORMAT.into())
        );
        for body in ["", "[]", "{}", "<html>rate limited</html>"] {
            assert_eq!(parse(body.as_bytes()), Err(NOT_AN_INDEX.into()), "{body}");
        }
    }

    /// What a plugin connects to is listed as its file says it: hosts, and
    /// `*` for a server of the user's own.
    #[test]
    fn what_a_plugin_connects_to_is_listed() {
        let one = listed(&fixture("service"));
        let said = one["connects"].clone();
        let plugins = parse(&index(&[one])).unwrap();
        assert!(plugins[0].connects.iter().any(|host| host == "*"));
        assert_eq!(json!(plugins[0].connects), said);
        assert!(views().connects.is_empty());
    }

    /// An entry the registry would not have taken is left out alone.
    #[test]
    fn an_entry_out_of_form_is_left_out() {
        let good = listed(&fixture("git-log"));
        for (field, value) in [
            ("id", json!("../views")),
            ("name", json!("")),
            ("name", json!("Two\nlines")),
            ("description", json!("x".repeat(301))),
            ("version", json!(1)),
            ("sha256", json!("ABC")),
            ("repo", json!("https://example.com/ada/views")),
            ("connects", json!(["api.example.com/v1"])),
            ("connects", json!(["**"])),
            ("repo", json!("http://github.com/ada/views")),
            ("download", json!("https://github.com/eve/views/x.wasm")),
            ("download", json!("file:///etc/passwd")),
            ("repo", json!("https://github.com/ada/..")),
            ("repo", json!("https://github.com/ada/views/tree")),
            (
                "download",
                json!(
                    "https://github.com/ada/views/releases/download/../../../../eve/x/releases/download/v1/x.wasm"
                ),
            ),
            (
                "download",
                json!("https://github.com/ada/views/releases/download/%2e%2e/x.wasm"),
            ),
            (
                "download",
                json!("https://github.com/ada/views/releases/download/v1/x.wasm?to=eve"),
            ),
            (
                "download",
                json!("https://github.com/ada/views/archive/main.zip"),
            ),
            ("commands", json!([{"title": "a\u{1b}[31mb"}])),
        ] {
            let mut bad = listed(&fixture("views"));
            bad[field] = value.clone();
            let plugins = parse(&index(&[bad, good.clone()])).unwrap();
            let ids: Vec<&str> = plugins.iter().map(|p| p.id.as_str()).collect();
            assert_eq!(ids, ["git-log"], "{field}: {value}");
        }
        // Listed twice, the first stands.
        let plugins = parse(&index(&[good.clone(), good])).unwrap();
        assert_eq!(plugins.len(), 1);
    }

    /// A plugin is found by its words in any case, in the reader's language
    /// and its author's.
    #[test]
    fn a_plugin_is_found_by_what_is_said_of_it() {
        let mut one = listed(&fixture("views"));
        one["translations"] = json!({"zh": {"name": "视图"}});
        let one = parse(&index(&[one])).unwrap().remove(0);
        let found = |query: &str, lang: &str| {
            let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
            one.has_words(&words, lang)
        };
        for query in ["", "VIEWS", "视图", "every answer", "ada", "all memory"] {
            assert!(found(query, "zh"), "{query}");
        }
        assert!(!found("视图", "fr"), "a language the reader has not");
        assert!(!found("views kafka", "en"), "every word");
        assert_eq!(one.name_in("zh"), "视图");
        assert_eq!(one.name_in("fr"), "Views");
        assert_eq!(one.description_in("zh"), one.description);
    }

    /// Only the file listed is taken, and only as the plugin listed.
    #[test]
    fn only_the_file_listed_is_taken() {
        let bytes = fixture("views");
        let listing = views();
        assert_eq!(
            take(&listing, &bytes).unwrap(),
            crate::inspect(&bytes).unwrap()
        );
        assert_eq!(
            take(&listing, &fixture("git-log")),
            Err(NOT_THE_FILE.into())
        );
        // Another plugin's file under its SHA-256, or another version's.
        for (id, version) in [("git-log", "0.1.0"), ("views", "0.2.0")] {
            let other = Listing {
                id: id.into(),
                version: version.into(),
                ..listing.clone()
            };
            assert_eq!(take(&other, &bytes), Err(NOT_THE_FILE.into()));
        }
        // What is no plugin, though it is the file listed.
        let text = b"hello";
        let other = Listing {
            sha256: hex(&Sha256::digest(text)),
            ..listing
        };
        assert_eq!(
            take(&other, text),
            Err(crate::inspect::NOT_A_COMPONENT.into())
        );
    }

    /// Serve `bodies`, one a request, on this machine.
    fn serve(bodies: Vec<Vec<u8>>) -> String {
        use std::io::Write;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for body in bodies {
                let Ok((mut conn, _)) = listener.accept() else {
                    return;
                };
                clew_core::testutil::read_http(&mut conn);
                let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len());
                let _ = conn.write_all(head.as_bytes());
                let _ = conn.write_all(&body);
            }
        });
        format!("http://{address}/file")
    }

    /// The index read is kept, and the last one that read stands when the
    /// next does not.
    #[test]
    fn the_last_index_read_is_kept() {
        let data = TempDir::new("plugin-registry");
        assert_eq!(kept(data.path()), None, "none read before");
        let url = serve(vec![
            index(&[listed(&fixture("views"))]),
            b"<html>rate limited</html>".to_vec(),
        ]);
        let read = fetch(data.path(), &url).unwrap();
        assert_eq!(read, [views()]);
        assert_eq!(kept(data.path()), Some(read.clone()));
        assert_eq!(fetch(data.path(), &url), Err(NOT_AN_INDEX.into()));
        assert_eq!(kept(data.path()), Some(read));
    }

    #[test]
    fn a_listed_plugin_is_downloaded_and_read() {
        let bytes = fixture("views");
        let listing = Listing {
            download: serve(vec![bytes.clone(), fixture("git-log")]),
            ..views()
        };
        let never = AtomicBool::new(false);
        let (got, inspected) = download(&listing, &never).unwrap();
        assert_eq!(got, bytes);
        assert_eq!(inspected.manifest.plugin.id, "views");
        // Its file replaced since it was listed.
        assert_eq!(download(&listing, &never), Err(NOT_THE_FILE.into()));
        // Stopped before it began.
        assert!(download(&listing, &AtomicBool::new(true)).is_err());
    }

    #[test]
    fn another_registry_is_named_by_the_environment() {
        let _env = EnvVars::new().remove("CLEW_PLUGIN_REGISTRY");
        assert_eq!(index_url(), INDEX_URL);
        let _env = _env.set("CLEW_PLUGIN_REGISTRY", "https://example.com/index.json");
        assert_eq!(index_url(), "https://example.com/index.json");
    }
}
