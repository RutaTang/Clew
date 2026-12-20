//! `plugin.toml`: what a plugin is and what it adds. An agent writes it
//! beside the plugin's code; the build checks it ([`Manifest::parse`]) and
//! embeds it in the plugin's file (`inspect::embed`), where Clew reads it
//! before anything of the plugin runs.
//!
//! Every refusal names the field and says what it takes, in a sentence an
//! agent can act on.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// The most bytes a manifest may take.
pub const MAX_MANIFEST_BYTES: usize = 64 * 1024;
/// The most commands one plugin may add.
pub const MAX_COMMANDS: usize = 32;
/// The most graphs one plugin may add.
pub const MAX_GRAPHS: usize = 16;
/// The most sidebar views one plugin may add.
pub const MAX_VIEWS: usize = 8;
/// The most settings one plugin may have: they share one page.
pub const MAX_SETTINGS: usize = 24;
/// The most choices one setting may offer.
pub const MAX_CHOICES: usize = 24;
/// The longest text a setting may hold, in characters.
pub const MAX_SETTING_TEXT: usize = 500;
/// The most crates a plugin may depend on.
pub const MAX_DEPENDENCIES: usize = 32;

/// The most services one plugin may connect to, and the most paths one may
/// list of each kind.
pub const MAX_CONNECTIONS: usize = 4;
pub const MAX_PATHS: usize = 32;

/// The permissions a plugin may hold, as `plugin.toml` names them.
pub const PERMISSIONS: [&str; 3] = ["read", "git", "network"];

/// The icons a plugin's view or command may wear, as `plugin.toml` names
/// them: Clew's own drawings, kept for plugins — none is, or is drawn like,
/// the icon of a feature of Clew's (a globe is its remote project's, a
/// stack of sheets its Project Graphs'). A view that names none wears
/// [`DEFAULT_VIEW_ICON`]; a command that names none is not on the tool
/// strip.
///
/// A name not here is refused, as a field not known is: a plugin built
/// for a later Clew that names a new icon is not installed by this one to
/// wear another. So a name is added here with a new version of the API
/// (`inspect::Api`), never to a version that shipped.
pub const ICONS: [&str; 35] = [
    "plug",
    "database",
    "cloud",
    "server",
    "bolt",
    "key",
    "shield",
    "bell",
    "chart",
    "users",
    "user",
    "globe",
    "lock",
    "filter",
    "eye",
    "pencil",
    "check",
    "minus",
    "question",
    "code",
    "table",
    "bucket",
    "function",
    "warning",
    "cross",
    // From 0.5 on.
    "star",
    "candles",
    "calendar",
    "news",
    "coins",
    "certificate",
    "hourglass",
    "bank",
    "previous",
    "next",
];
/// The icon of a sidebar view that names none.
pub const DEFAULT_VIEW_ICON: &str = "plug";
/// The most commands one plugin may put on the tool strip (an `icon` each):
/// the strip is the window's height, and every plugin's tools share it.
pub const MAX_STRIP_COMMANDS: usize = 2;

/// `plugin.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub plugin: Info,
    #[serde(default, rename = "command", skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<Command>,
    #[serde(default, rename = "graph", skip_serializing_if = "Vec::is_empty")]
    pub graphs: Vec<GraphDecl>,
    #[serde(default, rename = "view", skip_serializing_if = "Vec::is_empty")]
    pub views: Vec<ViewDecl>,
    #[serde(default, rename = "setting", skip_serializing_if = "Vec::is_empty")]
    pub settings: Vec<Setting>,
    #[serde(default, rename = "connection", skip_serializing_if = "Vec::is_empty")]
    pub connections: Vec<Connection>,
    /// crates.io crates and their version requirements (`regex = "1"`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub dependencies: BTreeMap<String, String>,
}

/// `[plugin]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Info {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    /// `read`, `git`, `network`: what the code uses, which the build checks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub permissions: Vec<String>,
    /// The name and description in other languages, by code (`zh`, `fr`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub translations: BTreeMap<String, Translation>,
}

/// `[plugin.translations.<lang>]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Translation {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// Where a command is offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    /// The command palette (and so voice and the agent).
    #[default]
    Palette,
    /// The palette, and the code's right-click menu: run there, it is told
    /// the file, the line and the selection.
    Code,
}

/// `[[command]]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    pub id: String,
    pub title: String,
    #[serde(default, rename = "where")]
    pub place: Place,
    /// Ask the user for a line of text before running, with this prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
    /// The keys that run it unless the user gives it others, as
    /// `cmd+shift+t` ([`check_key`]): its while no command of Clew's and
    /// no plugin installed before has them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// With an icon, one of [`ICONS`], the command is a tool on the tool
    /// strip too, among the plugins' tools: pressed, it is run, and what it
    /// shows opens over the code as Clew's own tools' pages do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// The title in other languages, by code.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub translations: BTreeMap<String, String>,
}

/// `[[graph]]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraphDecl {
    pub id: String,
    pub title: String,
    /// One line on how to read it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// The title in other languages, by code.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub translations: BTreeMap<String, String>,
}

impl GraphDecl {
    /// Its title in `lang`, or as written.
    pub fn title_in(&self, lang: &str) -> &str {
        self.translations
            .get(lang)
            .map(String::as_str)
            .unwrap_or(&self.title)
    }
}

/// `[[view]]`: a view of the plugin's own in the sidebar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewDecl {
    pub id: String,
    pub title: String,
    /// The icon it wears among the sidebar's views, one of [`ICONS`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// The title in other languages, by code.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub translations: BTreeMap<String, String>,
}

impl ViewDecl {
    /// Its title in `lang`, or as written.
    pub fn title_in(&self, lang: &str) -> &str {
        self.translations
            .get(lang)
            .map(String::as_str)
            .unwrap_or(&self.title)
    }

    /// The icon it wears, by its name in [`ICONS`].
    pub fn icon(&self) -> &str {
        self.icon.as_deref().unwrap_or(DEFAULT_VIEW_ICON)
    }
}

/// What a setting is, and so how Clew draws it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SettingKind {
    /// On or off.
    Switch,
    /// A whole number, within `min` and `max` where they are given.
    Number,
    /// A line of text.
    Text,
    /// One of the `[[setting.choice]]`s.
    Choice,
}

/// What a setting is set to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    untagged,
    expecting = "a setting's default is true or false, a whole number, or text"
)]
pub enum SettingValue {
    Switch(bool),
    Number(i64),
    /// A text setting's text, or the id of the choice chosen.
    Text(String),
}

/// `[[setting]]`: something of the plugin's the user may change, drawn by
/// Clew on the plugin's page in Settings and read by the plugin
/// (`clew_plugin_sdk::settings`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Setting {
    pub id: String,
    pub title: String,
    #[serde(rename = "type")]
    pub kind: SettingKind,
    /// One line on what it does.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// What it is until the user changes it: off, 0 (or the nearest number
    /// in its bounds), no text or the first choice where none is given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<SettingValue>,
    /// The least and the most a number may be.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<i64>,
    #[serde(default, rename = "choice", skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<Choice>,
    /// The title and description in other languages, by code.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub translations: BTreeMap<String, SettingWords>,
}

/// `[[setting.choice]]`: one of the choices a setting offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    /// What the plugin is told when it is chosen.
    pub id: String,
    pub title: String,
    /// The title in other languages, by code.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub translations: BTreeMap<String, String>,
}

impl Choice {
    /// Its title in `lang`, or as written.
    pub fn title_in(&self, lang: &str) -> &str {
        self.translations
            .get(lang)
            .map(String::as_str)
            .unwrap_or(&self.title)
    }
}

/// `[setting.translations.<lang>]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingWords {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// `[[connection]]`: a service on the internet the plugin may send requests
/// to (`clew_plugin_sdk::net`), and what of it. Clew sends them, with the
/// token the user gives it on the plugin's page in Settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Connection {
    pub id: String,
    /// The service's name, as it calls itself.
    pub title: String,
    /// `https://` and its host, and nothing after: `https://api.supabase.com`.
    /// Left out, the service is one its users each run their own of, and
    /// Clew asks for the address along with the token.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub address: String,
    /// The paths a GET may ask for: `/v1/projects`, `/v1/projects/*/health`.
    /// `*` is any one part of a path.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub get: Vec<String>,
    /// The paths a POST may be sent to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub post: Vec<String>,
    /// The page of the service where the user makes a token. It may be left
    /// out with the address: such a service has no page at one place.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub token: String,
    /// A header the token goes in too, beside `Authorization: Bearer`, for a
    /// service that looks for it there: `apikey`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub header: String,
    /// The field at the top of the JSON a POST sends that the token goes
    /// in, for a service that looks for it there (`token`): in that field
    /// alone, and in no header.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub field: String,
    /// The JSON to send, to the first path `post` lists, to see whether a
    /// token is taken: for a service with nothing a GET may ask for.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub probe: String,
    /// What the service says when it does not take a token, for one that
    /// answers with status 200 all the same: any of these in its answer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refused: Vec<String>,
    /// What to give the token, for the user to read as they make it: "Only
    /// this project, and only to read".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// The title and description in other languages, by code.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub translations: BTreeMap<String, SettingWords>,
}

impl Connection {
    /// Its title in `lang`, or as written.
    pub fn title_in(&self, lang: &str) -> &str {
        let words = self.translations.get(lang);
        words
            .and_then(|t| t.title.as_deref())
            .unwrap_or(&self.title)
    }

    /// Its description in `lang`, or as written.
    pub fn description_in(&self, lang: &str) -> &str {
        let words = self.translations.get(lang);
        words
            .and_then(|t| t.description.as_deref())
            .unwrap_or(&self.description)
    }

    /// The host it connects to (`api.supabase.com`), or [`OWN_SERVER`].
    pub fn host(&self) -> &str {
        match self.is_own() {
            true => OWN_SERVER,
            false => self.address.strip_prefix(HTTPS).unwrap_or(&self.address),
        }
    }

    /// Whether it is to a service each user runs their own of, where they
    /// say.
    pub fn is_own(&self) -> bool {
        self.address.is_empty()
    }

    /// Whether a request for `path` may be sent: one with something to send
    /// (`post`) or not. Why not, where it may not.
    pub fn allows(&self, path: &str, post: bool) -> Result<(), String> {
        let (listed, kind) = match post {
            true => (&self.post, "post"),
            false => (&self.get, "get"),
        };
        match listed.iter().any(|pattern| fits(pattern, path)) {
            true => Ok(()),
            false => Err(format!(
                "\"{}\" is not a path that `{kind}` of the [[connection]] \"{}\" lists in plugin.toml",
                path.chars().take(200).collect::<String>(),
                self.id
            )),
        }
    }

    /// Whether it reaches no more than `other` does: the same service, and
    /// no path it does not list.
    pub fn within(&self, other: &Connection) -> bool {
        self.id == other.id
            && self.address == other.address
            && self.get.iter().all(|path| other.get.contains(path))
            && self.post.iter().all(|path| other.post.contains(path))
    }

    /// What shows whether a token is taken: the path to ask for, and what
    /// to send there. The first a GET may ask for that has nothing to fill
    /// in, or the first a POST may, with the connection's own `probe`.
    pub fn probe(&self) -> Option<(&str, Option<&str>)> {
        let plain = |path: &&String| !path.contains('*');
        if !self.probe.is_empty() {
            let path = self.post.iter().find(plain)?;
            return Some((path, Some(&self.probe)));
        }
        let path = self.get.iter().find(plain)?;
        Some((path, None))
    }

    /// Whether it is one Clew connects to: named, at one host of the
    /// internet, with the paths asked for there.
    fn check(&self) -> Result<(), String> {
        let this = format!("[[connection]] \"{}\"", self.id);
        check_line(&format!("{this} title"), &self.title, 40)?;
        if !self.description.is_empty() {
            check_line(&format!("{this} description"), &self.description, 300)?;
        }
        for (lang, words) in &self.translations {
            if let Some(title) = &words.title {
                check_line(&format!("{this} translations.{lang} title"), title, 40)?;
            }
            if let Some(d) = &words.description {
                check_line(&format!("{this} translations.{lang} description"), d, 300)?;
            }
        }
        if !self.is_own() && !self.address.strip_prefix(HTTPS).is_some_and(is_host) {
            return Err(format!(
                "{this}: address \"{}\" is not https:// and the name of a host, with nothing after it (\"https://api.example.com\"); leave it out for a service each user runs their own of",
                self.address.chars().take(200).collect::<String>()
            ));
        }
        if self.get.is_empty() && self.post.is_empty() {
            return Err(format!(
                "{this} asks for nothing: list the paths it may ask for as get = [\"/v1/projects\"]"
            ));
        }
        for (kind, paths) in [("get", &self.get), ("post", &self.post)] {
            if paths.len() > MAX_PATHS {
                return Err(format!(
                    "{this}: {kind} lists {} paths; it may list {MAX_PATHS} at most",
                    paths.len()
                ));
            }
            for path in paths {
                if !is_path_pattern(path) {
                    return Err(format!(
                        "{this}: {kind} \"{}\" is not a path: it starts with /, and each part is a name (letters, digits and -._~) or * for any one name (\"/v1/projects/*/health\")",
                        path.chars().take(200).collect::<String>()
                    ));
                }
            }
        }
        if !self.header.is_empty() && !is_token_header(&self.header) {
            return Err(format!(
                "{this}: header \"{}\" is not one a token goes in: small letters, digits and dashes (\"apikey\"), and none that says something else of a request",
                self.header.chars().take(80).collect::<String>()
            ));
        }
        if !self.field.is_empty() && !is_token_field(&self.field) {
            return Err(format!(
                "{this}: field \"{}\" is not the name of a field: letters, digits, - and _ (\"token\"), {MAX_FIELD} at most",
                self.field.chars().take(80).collect::<String>()
            ));
        }
        if !self.field.is_empty() && !self.header.is_empty() {
            return Err(format!(
                "{this}: a token goes in a field or in a header: leave out `field` or `header`"
            ));
        }
        // Tried with a GET, which has no field to put it in, any would have
        // been taken.
        if !self.field.is_empty() && self.probe.is_empty() {
            return Err(format!(
                "{this}: a token that goes in a field is tried with a POST: give what to send as probe (\"{{}}\"), and what the service says when it does not take one as refused"
            ));
        }
        if !self.probe.is_empty() {
            let sent = serde_json::from_str::<serde_json::Value>(&self.probe);
            if self.probe.len() > MAX_PROBE || !sent.is_ok_and(|sent| sent.is_object()) {
                return Err(format!(
                    "{this}: probe is not a JSON object of {MAX_PROBE} bytes at most"
                ));
            }
            if !self.post.iter().any(|path| !path.contains('*')) {
                return Err(format!(
                    "{this}: probe is sent to the first path of `post` with no * in it, and there is none"
                ));
            }
        }
        if self.refused.len() > MAX_REFUSED {
            return Err(format!(
                "{this}: refused lists {} answers; it may list {MAX_REFUSED} at most",
                self.refused.len()
            ));
        }
        for said in &self.refused {
            check_line(&format!("{this} refused"), said, 200)?;
        }
        if self.is_own() && self.token.is_empty() {
            return Ok(());
        }
        check_line(&format!("{this} token"), &self.token, 300)?;
        let page = self.token.strip_prefix(HTTPS).unwrap_or_default();
        let (host, _) = page.split_once('/').unwrap_or((page, ""));
        if !is_host(host) || !self.token.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(format!(
                "{this}: token \"{}\" is not the https:// address of the page where a token is made",
                self.token
            ));
        }
        Ok(())
    }
}

const HTTPS: &str = "https://";

/// What is said in place of a host where it is the user's own server.
pub const OWN_SERVER: &str = "*";

/// The longest name of the field a token goes in, the longest JSON sent to
/// see whether one is taken, and how many ways a service may say it is not.
const MAX_FIELD: usize = 40;
const MAX_PROBE: usize = 2000;
const MAX_REFUSED: usize = 8;

/// Whether `name` is one a JSON field goes by: `token`, `access_key`.
fn is_token_field(name: &str) -> bool {
    let of = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
    (1..=MAX_FIELD).contains(&name.len()) && name.bytes().all(of)
}

/// Whether `name` is a header made up for a token: `apikey`, `x-api-key`.
fn is_token_header(name: &str) -> bool {
    const OTHERS: [&str; 9] = [
        "accept",
        "authorization",
        "connection",
        "cookie",
        "expect",
        "host",
        "te",
        "upgrade",
        "via",
    ];
    let not = ["content-", "proxy-", "sec-", "transfer-", "x-forwarded-"];
    name.len() <= 40
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !OTHERS.contains(&name)
        && !not.iter().any(|start| name.starts_with(start))
}

/// Whether `host` is the name of a host on the internet, in small letters:
/// `api.example.com`. Not an address in numbers, not this computer, and no
/// port or name before an `@`.
pub(crate) fn is_host(host: &str) -> bool {
    let label = |l: &str| {
        (1..=63).contains(&l.len())
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    let last = host.rsplit('.').next().unwrap_or_default();
    host.len() <= 253
        && host.contains('.')
        && host.split('.').all(label)
        && last.bytes().any(|b| b.is_ascii_lowercase())
        && !["localhost", "local", "internal"].contains(&last)
}

/// Whether `path` is one a connection may list: its parts plain names, or
/// `*` for one.
fn is_path_pattern(path: &str) -> bool {
    let part = |p: &str| {
        p == "*"
            || !["", ".", ".."].contains(&p)
                && p.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
    };
    path.len() <= 200
        && path
            .strip_prefix('/')
            .is_some_and(|p| p.is_empty() || p.split('/').all(part))
}

/// Whether `path` is one `pattern` stands for: part by part, `*` being any
/// one. A part that is empty, `.` or `..` is none: a server may read it as
/// another path than the one written. `/` alone is itself: a service may take
/// every question at its address, and read in the body what is asked.
fn fits(pattern: &str, path: &str) -> bool {
    if pattern == "/" {
        return path == "/";
    }
    let (Some(pattern), Some(path)) = (pattern.strip_prefix('/'), path.strip_prefix('/')) else {
        return false;
    };
    let (mut wanted, mut parts) = (pattern.split('/'), path.split('/'));
    loop {
        match (wanted.next(), parts.next()) {
            (None, None) => return true,
            (Some(want), Some(part)) => {
                let real = !["", ".", ".."].contains(&part) && !part.chars().any(char::is_control);
                if !real || want != "*" && want != part {
                    return false;
                }
            }
            _ => return false,
        }
    }
}

impl Setting {
    /// Its title in `lang`, or as written.
    pub fn title_in(&self, lang: &str) -> &str {
        self.translations
            .get(lang)
            .and_then(|t| t.title.as_deref())
            .unwrap_or(&self.title)
    }

    /// Its description in `lang`, or as written.
    pub fn description_in(&self, lang: &str) -> &str {
        self.translations
            .get(lang)
            .and_then(|t| t.description.as_deref())
            .unwrap_or(&self.description)
    }

    /// Whether `value` is one it may be set to.
    pub fn takes(&self, value: &SettingValue) -> bool {
        match (self.kind, value) {
            (SettingKind::Switch, SettingValue::Switch(_)) => true,
            (SettingKind::Number, SettingValue::Number(n)) => {
                self.min.is_none_or(|min| *n >= min) && self.max.is_none_or(|max| *n <= max)
            }
            (SettingKind::Text, SettingValue::Text(words)) => {
                words.chars().count() <= MAX_SETTING_TEXT && !words.chars().any(char::is_control)
            }
            (SettingKind::Choice, SettingValue::Text(id)) => {
                self.choices.iter().any(|c| c.id == *id)
            }
            _ => false,
        }
    }

    /// The value `words` write, if it takes one so written: `true` or
    /// `false`, a whole number, a text as it is, a choice by its id.
    pub fn read(&self, words: &str) -> Option<SettingValue> {
        Some(match self.kind {
            SettingKind::Switch => SettingValue::Switch(words.trim().parse().ok()?),
            SettingKind::Number => SettingValue::Number(words.trim().parse().ok()?),
            SettingKind::Text | SettingKind::Choice => SettingValue::Text(words.to_string()),
        })
        .filter(|value| self.takes(value))
    }

    /// What a value it takes is, for whoever writes one.
    fn taken(&self) -> String {
        match self.kind {
            SettingKind::Switch => "a switch is true or false".into(),
            SettingKind::Number => "a number is a whole one, within min and max".into(),
            SettingKind::Text => {
                format!("a text is one line, {MAX_SETTING_TEXT} characters at most")
            }
            SettingKind::Choice => format!(
                "a choice is the id of one: {}",
                self.choices
                    .iter()
                    .map(|c| format!("\"{}\"", c.id))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }

    /// What it is until the user changes it.
    pub fn initial(&self) -> SettingValue {
        self.default.clone().unwrap_or_else(|| match self.kind {
            SettingKind::Switch => SettingValue::Switch(false),
            SettingKind::Number => SettingValue::Number(
                0.max(self.min.unwrap_or(i64::MIN))
                    .min(self.max.unwrap_or(i64::MAX)),
            ),
            SettingKind::Text => SettingValue::Text(String::new()),
            SettingKind::Choice => SettingValue::Text(
                self.choices
                    .first()
                    .map(|c| c.id.clone())
                    .unwrap_or_default(),
            ),
        })
    }

    /// What it is, the user having set it to `set`: that, or its default
    /// where they set nothing — or what they set is no value of this
    /// version of it (a choice since taken away, a number now out of
    /// bounds).
    pub fn value(&self, set: Option<&SettingValue>) -> SettingValue {
        set.filter(|v| self.takes(v))
            .cloned()
            .unwrap_or_else(|| self.initial())
    }

    /// Its own rules, beside its words'.
    fn check(&self) -> Result<(), String> {
        let this = format!("[[setting]] \"{}\"", self.id);
        if self.kind != SettingKind::Number && (self.min.is_some() || self.max.is_some()) {
            return Err(format!("{this}: min and max are for type = \"number\""));
        }
        if let (Some(min), Some(max)) = (self.min, self.max)
            && min > max
        {
            return Err(format!("{this}: min ({min}) is more than max ({max})"));
        }
        if self.kind == SettingKind::Choice {
            if !(2..=MAX_CHOICES).contains(&self.choices.len()) {
                return Err(format!(
                    "{this} offers {} choices; type = \"choice\" takes 2 to {MAX_CHOICES} [[setting.choice]]s",
                    self.choices.len()
                ));
            }
        } else if !self.choices.is_empty() {
            return Err(format!(
                "{this}: [[setting.choice]]s are for type = \"choice\""
            ));
        }
        let (mut ids, mut titles) = (BTreeSet::new(), BTreeSet::new());
        for c in &self.choices {
            check_id(&format!("{this} choice id"), &c.id, 1)?;
            check_line(&format!("{this} choice \"{}\" title", c.id), &c.title, 60)?;
            for (lang, title) in &c.translations {
                let field = format!("{this} choice \"{}\" translations", c.id);
                check_lang(&field, lang)?;
                check_line(&format!("{field}.{lang}"), title, 60)?;
            }
            if !ids.insert(c.id.as_str()) {
                return Err(format!("{this}: two choices have the id \"{}\"", c.id));
            }
            if !titles.insert(c.title.as_str()) {
                return Err(format!(
                    "{this}: two choices have the title \"{}\"",
                    c.title
                ));
            }
        }
        if let Some(default) = &self.default
            && !self.takes(default)
        {
            return Err(format!(
                "{this}: its default is not one it takes; {}",
                self.taken()
            ));
        }
        Ok(())
    }
}

impl Manifest {
    /// The name `plugin.toml`'s text gives its plugin, read as loosely as it
    /// can be: from a manifest [`Manifest::parse`] refuses (a later Clew's,
    /// with fields this one does not know), so a list can still name it.
    pub fn name_of(text: &str) -> Option<String> {
        let value: toml::Table = toml::from_str(text).ok()?;
        let name = value.get("plugin")?.get("name")?.as_str()?.trim();
        // As a name read whole is checked: one short line.
        check_line("name", name, 60).ok()?;
        Some(name.to_string())
    }

    /// Read and check `plugin.toml`'s text.
    pub fn parse(text: &str) -> Result<Manifest, String> {
        if text.len() > MAX_MANIFEST_BYTES {
            return Err(format!(
                "plugin.toml is {} bytes; it may take {MAX_MANIFEST_BYTES} at most",
                text.len()
            ));
        }
        let manifest: Manifest =
            toml::from_str(text).map_err(|e| format!("plugin.toml: {}", e.message()))?;
        manifest.check()?;
        Ok(manifest)
    }

    /// The manifest as `plugin.toml` text.
    pub fn to_toml(&self) -> String {
        // Every field is a string, a list or a table of them: this cannot
        // fail.
        toml::to_string(self).unwrap_or_default()
    }

    /// The permissions it declares, as bits (`clew_rules::plugin`).
    pub fn declared(&self) -> u8 {
        permission_bits(&self.plugin.permissions)
    }

    /// The command `id`, if it adds one.
    pub fn command(&self, id: &str) -> Option<&Command> {
        self.commands.iter().find(|c| c.id == id)
    }

    /// The graph `id`, if it adds one.
    pub fn graph(&self, id: &str) -> Option<&GraphDecl> {
        self.graphs.iter().find(|g| g.id == id)
    }

    /// The service `id`, if it connects to one.
    pub fn connection(&self, id: &str) -> Option<&Connection> {
        self.connections.iter().find(|c| c.id == id)
    }

    /// Whether it connects to nothing that `other` does not list too, and
    /// asks nothing more of it ([`Connection::within`]).
    pub fn connects_within(&self, other: &Manifest) -> bool {
        self.connections
            .iter()
            .all(|c| other.connections.iter().any(|o| c.within(o)))
    }

    /// The sidebar view `id`, if it adds one.
    pub fn view(&self, id: &str) -> Option<&ViewDecl> {
        self.views.iter().find(|v| v.id == id)
    }

    /// Command `command`'s name in the command palette, in English, as an
    /// agent finds it there: "{plugin}: {command}", or the one name when
    /// both are the same.
    pub fn palette_title(&self, command: &Command) -> String {
        if command.title == self.plugin.name {
            command.title.clone()
        } else {
            format!("{}: {}", self.plugin.name, command.title)
        }
    }

    /// What an agent is told once the user installed this plugin: where
    /// each command and graph it adds now is.
    pub fn installed_words(&self) -> String {
        self.installed_words_as(&[])
    }

    /// [`Manifest::installed_words`], its commands named as the palette
    /// names them, a title each in the order of its `[[command]]`s: the
    /// window tells two plugins' commands named alike apart by the
    /// plugin's id, and an agent told the name without it ran the other
    /// one. Empty (or not one each), by their [`Manifest::palette_title`]s.
    pub fn installed_words_as(&self, palette: &[String]) -> String {
        let quoted = |names: Vec<String>| {
            names
                .into_iter()
                .map(|n| format!("\"{n}\""))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut said = format!("The user installed {}.", self.plugin.name);
        if !self.commands.is_empty() {
            said.push_str(&format!(
                " Its commands are in Clew's command palette as {}.",
                quoted(match palette.len() == self.commands.len() {
                    true => palette.to_vec(),
                    false => self
                        .commands
                        .iter()
                        .map(|c| self.palette_title(c))
                        .collect(),
                })
            ));
        }
        if !self.graphs.is_empty() {
            said.push_str(&format!(
                " Its graphs are in Project Graphs as {}.",
                quoted(self.graphs.iter().map(|g| g.title.clone()).collect())
            ));
        }
        if !self.views.is_empty() {
            said.push_str(&format!(
                " Its views are among the sidebar's views as {}.",
                quoted(self.views.iter().map(|v| v.title.clone()).collect())
            ));
        }
        if !self.settings.is_empty() {
            said.push_str(" Its settings are behind its settings button in Settings → Plugins.");
        }
        said
    }

    /// The plugin's name in `lang` (`zh`, `fr`, …), or as written.
    pub fn name_in(&self, lang: &str) -> &str {
        self.plugin
            .translations
            .get(lang)
            .and_then(|t| t.name.as_deref())
            .unwrap_or(&self.plugin.name)
    }

    /// The plugin's description in `lang`, or as written.
    pub fn description_in(&self, lang: &str) -> &str {
        self.plugin
            .translations
            .get(lang)
            .and_then(|t| t.description.as_deref())
            .unwrap_or(&self.plugin.description)
    }

    /// The setting `id`, if it has one.
    pub fn setting(&self, id: &str) -> Option<&Setting> {
        self.settings.iter().find(|s| s.id == id)
    }

    /// What `set` sets of its settings, each as `id=value`: how an agent
    /// trying it says what the user would have chosen.
    pub fn read_settings(&self, set: &[String]) -> Result<BTreeMap<String, SettingValue>, String> {
        set.iter()
            .map(|one| {
                let (id, words) = one
                    .split_once('=')
                    .ok_or_else(|| format!("\"{one}\" is not a setting as id=value"))?;
                let setting = self
                    .setting(id.trim())
                    .ok_or_else(|| format!("plugin.toml has no [[setting]] \"{}\"", id.trim()))?;
                let value = setting
                    .read(words)
                    .ok_or_else(|| format!("\"{one}\" is not one it takes; {}", setting.taken()))?;
                Ok((setting.id.clone(), value))
            })
            .collect()
    }

    /// Every rule a manifest must keep.
    pub fn check(&self) -> Result<(), String> {
        let p = &self.plugin;
        check_id("[plugin] id", &p.id, 3)?;
        check_line("[plugin] name", &p.name, 60)?;
        check_version(&p.version)?;
        check_line("[plugin] description", &p.description, 300)?;
        let mut seen = BTreeSet::new();
        for permission in &p.permissions {
            if !PERMISSIONS.contains(&permission.as_str()) {
                return Err(format!(
                    "[plugin] permissions: \"{permission}\" is not one Clew grants; the permissions are {}",
                    quoted(&PERMISSIONS)
                ));
            }
            if !seen.insert(permission) {
                return Err(format!(
                    "[plugin] permissions: \"{permission}\" is listed twice"
                ));
            }
        }
        for (lang, t) in &p.translations {
            check_lang(&format!("[plugin.translations.{lang}]"), lang)?;
            if let Some(name) = &t.name {
                check_line(&format!("[plugin.translations.{lang}] name"), name, 60)?;
            }
            if let Some(description) = &t.description {
                check_line(
                    &format!("[plugin.translations.{lang}] description"),
                    description,
                    300,
                )?;
            }
        }

        if self.commands.is_empty() && self.graphs.is_empty() && self.views.is_empty() {
            return Err(
                "plugin.toml adds nothing: give it a [[command]] (or a [[graph]] or a [[view]])"
                    .into(),
            );
        }
        if self.commands.len() > MAX_COMMANDS {
            return Err(format!(
                "plugin.toml adds {} commands; a plugin may add {MAX_COMMANDS} at most",
                self.commands.len()
            ));
        }
        let (mut ids, mut titles) = (BTreeSet::new(), BTreeSet::new());
        let mut keys: BTreeMap<String, &str> = BTreeMap::new();
        for c in &self.commands {
            check_id("[[command]] id", &c.id, 1)?;
            check_line(&format!("[[command]] \"{}\" title", c.id), &c.title, 60)?;
            if let Some(input) = &c.input {
                check_line(&format!("[[command]] \"{}\" input", c.id), input, 80)?;
            }
            if let Some(icon) = &c.icon {
                check_icon(&format!("[[command]] \"{}\" icon", c.id), icon)?;
            }
            if let Some(key) = &c.key {
                let keys_of = check_key(&format!("[[command]] \"{}\" key", c.id), key)?;
                if let Some(other) = keys.insert(keys_of, &c.id) {
                    return Err(format!(
                        "the [[command]]s \"{other}\" and \"{}\" have the same key \"{key}\"",
                        c.id
                    ));
                }
            }
            for (lang, title) in &c.translations {
                check_lang(&format!("[[command]] \"{}\" translations", c.id), lang)?;
                check_line(
                    &format!("[[command]] \"{}\" translations.{lang}", c.id),
                    title,
                    60,
                )?;
            }
            if !ids.insert(c.id.as_str()) {
                return Err(format!("two [[command]]s have the id \"{}\"", c.id));
            }
            if !titles.insert(c.title.as_str()) {
                return Err(format!("two [[command]]s have the title \"{}\"", c.title));
            }
        }
        let on_strip = self.commands.iter().filter(|c| c.icon.is_some()).count();
        if on_strip > MAX_STRIP_COMMANDS {
            return Err(format!(
                "{on_strip} [[command]]s have an icon; a plugin may put {MAX_STRIP_COMMANDS} on the tool strip at most"
            ));
        }
        // Two commands listed by names of the same words — in English, or
        // in a language they are translated to — are told apart by neither
        // the voice nor their rows: both would carry the plugin's id.
        let langs: BTreeSet<&str> = std::iter::once("")
            .chain(
                self.commands
                    .iter()
                    .flat_map(|c| c.translations.keys().map(String::as_str)),
            )
            .chain(p.translations.keys().map(String::as_str))
            .collect();
        for lang in langs {
            let name = self.name_in(lang);
            // Each as listed in `lang`, and where its title there is
            // written: what to change.
            let mut listed: BTreeMap<String, String> = BTreeMap::new();
            for c in &self.commands {
                let title = c.translations.get(lang).unwrap_or(&c.title);
                let as_listed = if title == name {
                    title.clone()
                } else {
                    format!("{name}: {title}")
                };
                let written = match lang {
                    "" => "its title".to_string(),
                    lang if c.translations.contains_key(lang) => {
                        format!("its translations.{lang}")
                    }
                    lang => format!("its title, as it has no translations.{lang}"),
                };
                let this = format!("\"{}\" as \"{as_listed}\" ({written})", c.id);
                if let Some(other) = listed.insert(words_of(&as_listed), this.clone()) {
                    let r#in = match lang {
                        "" => String::new(),
                        lang => format!(" in {lang}"),
                    };
                    return Err(format!(
                        "two [[command]]s are listed{in} by the same words: {other} and {this}; \
                         name them apart by a word, not only by case or punctuation",
                        r#in = r#in,
                    ));
                }
            }
        }

        if self.graphs.len() > MAX_GRAPHS {
            return Err(format!(
                "plugin.toml adds {} graphs; a plugin may add {MAX_GRAPHS} at most",
                self.graphs.len()
            ));
        }
        let mut graph_ids = BTreeSet::new();
        for g in &self.graphs {
            check_id("[[graph]] id", &g.id, 1)?;
            check_line(&format!("[[graph]] \"{}\" title", g.id), &g.title, 60)?;
            for (lang, title) in &g.translations {
                check_lang(&format!("[[graph]] \"{}\" translations", g.id), lang)?;
                check_line(
                    &format!("[[graph]] \"{}\" translations.{lang}", g.id),
                    title,
                    60,
                )?;
            }
            if !g.description.is_empty() {
                check_line(
                    &format!("[[graph]] \"{}\" description", g.id),
                    &g.description,
                    200,
                )?;
            }
            if !graph_ids.insert(g.id.as_str()) {
                return Err(format!("two [[graph]]s have the id \"{}\"", g.id));
            }
        }

        if self.views.len() > MAX_VIEWS {
            return Err(format!(
                "plugin.toml adds {} views; a plugin may add {MAX_VIEWS} at most",
                self.views.len()
            ));
        }
        let mut view_ids = BTreeSet::new();
        for v in &self.views {
            check_id("[[view]] id", &v.id, 1)?;
            check_line(&format!("[[view]] \"{}\" title", v.id), &v.title, 40)?;
            if let Some(icon) = &v.icon {
                check_icon(&format!("[[view]] \"{}\" icon", v.id), icon)?;
            }
            for (lang, title) in &v.translations {
                check_lang(&format!("[[view]] \"{}\" translations", v.id), lang)?;
                check_line(
                    &format!("[[view]] \"{}\" translations.{lang}", v.id),
                    title,
                    40,
                )?;
            }
            if !view_ids.insert(v.id.as_str()) {
                return Err(format!("two [[view]]s have the id \"{}\"", v.id));
            }
        }
        // Two views of one name — in English, or in a language they are
        // translated to — are two rows of the sidebar's views no reader,
        // and no voice, tells apart.
        let langs: BTreeSet<&str> = std::iter::once("")
            .chain(
                self.views
                    .iter()
                    .flat_map(|v| v.translations.keys().map(String::as_str)),
            )
            .collect();
        for lang in langs {
            let mut named: BTreeMap<String, &str> = BTreeMap::new();
            for v in &self.views {
                let title = v.translations.get(lang).unwrap_or(&v.title);
                if let Some(other) = named.insert(words_of(title), &v.id) {
                    let r#in = match lang {
                        "" => String::new(),
                        lang => format!(" in {lang}"),
                    };
                    return Err(format!(
                        "the [[view]]s \"{other}\" and \"{}\" are named{in} by the same words, \"{title}\"; name them apart by a word",
                        v.id,
                        r#in = r#in,
                    ));
                }
            }
        }

        if self.settings.len() > MAX_SETTINGS {
            return Err(format!(
                "plugin.toml lists {} settings; a plugin may have {MAX_SETTINGS} at most",
                self.settings.len()
            ));
        }
        let (mut ids, mut titles) = (BTreeSet::new(), BTreeSet::new());
        for s in &self.settings {
            check_id("[[setting]] id", &s.id, 1)?;
            let this = format!("[[setting]] \"{}\"", s.id);
            check_line(&format!("{this} title"), &s.title, 60)?;
            if !s.description.is_empty() {
                check_line(&format!("{this} description"), &s.description, 200)?;
            }
            for (lang, words) in &s.translations {
                check_lang(&format!("{this} translations"), lang)?;
                if let Some(title) = &words.title {
                    check_line(&format!("{this} translations.{lang} title"), title, 60)?;
                }
                if let Some(description) = &words.description {
                    check_line(
                        &format!("{this} translations.{lang} description"),
                        description,
                        200,
                    )?;
                }
            }
            s.check()?;
            if !ids.insert(s.id.as_str()) {
                return Err(format!("two [[setting]]s have the id \"{}\"", s.id));
            }
            if !titles.insert(s.title.as_str()) {
                return Err(format!("two [[setting]]s have the title \"{}\"", s.title));
            }
        }

        if self.connections.len() > MAX_CONNECTIONS {
            return Err(format!(
                "plugin.toml lists {} connections; a plugin may have {MAX_CONNECTIONS} at most",
                self.connections.len()
            ));
        }
        let mut ids = BTreeSet::new();
        for c in &self.connections {
            check_id("[[connection]] id", &c.id, 1)?;
            c.check()?;
            if !ids.insert(c.id.as_str()) {
                return Err(format!("two [[connection]]s have the id \"{}\"", c.id));
            }
        }
        let network = p.permissions.iter().any(|name| name == "network");
        match (network, self.connections.is_empty()) {
            (true, true) => {
                return Err(
                    "[plugin] permissions lists \"network\": list the service it connects to as a [[connection]], for a plugin reaches no other"
                        .into(),
                );
            }
            (false, false) => {
                return Err(
                    "plugin.toml has a [[connection]]: add \"network\" to [plugin] permissions"
                        .into(),
                );
            }
            _ => {}
        }

        if self.dependencies.len() > MAX_DEPENDENCIES {
            return Err(format!(
                "[dependencies] lists {} crates; a plugin may use {MAX_DEPENDENCIES} at most",
                self.dependencies.len()
            ));
        }
        for (name, version) in &self.dependencies {
            check_crate(name, version)?;
            // Cargo would take a crates.io crate of the plugin's own name
            // for a second copy of it.
            if name.replace('_', "-") == self.plugin.id {
                return Err(format!(
                    "[dependencies] lists \"{name}\", the plugin's own id: a plugin cannot depend on a crate named like itself. Give the plugin another id."
                ));
            }
        }
        Ok(())
    }
}

/// An icon's name, one of [`ICONS`].
fn check_icon(field: &str, icon: &str) -> Result<(), String> {
    if ICONS.contains(&icon) {
        return Ok(());
    }
    Err(format!(
        "{field}: \"{icon}\" is not an icon Clew has for plugins; the icons are {}",
        quoted(&ICONS)
    ))
}

/// The keys `key` names, checked, in one spelling whatever order they were
/// written in (`shift+cmd+t` and `cmd+shift+t` are the same keys):
/// modifiers of `cmd` (⌘ on a Mac, Ctrl elsewhere), `ctrl` (the Mac's
/// Control), `alt` and `shift`, then one key — a letter, a digit, a
/// punctuation mark, or `left`, `right`, `up`, `down` — joined by `+`. With
/// `cmd`, `ctrl` or `alt` among them: a key alone, or with Shift, is what
/// the reader types and reads with. This is how Clew's own `[keymap]`
/// writes a shortcut.
pub fn check_key(field: &str, key: &str) -> Result<String, String> {
    const HOW: &str = "a key is written as modifiers and one key joined by +, in lowercase, as \"cmd+shift+t\" or \"alt+up\" (modifiers: cmd, ctrl, alt, shift; cmd is Ctrl off the Mac)";
    let refuse = |why: &str| Err(format!("{field}: \"{key}\" {why}; {HOW}"));
    let mut parts: Vec<&str> = key.split('+').collect();
    // `cmd++` is ⌘ and the plus key.
    if key.ends_with("++") {
        parts.truncate(parts.len() - 2);
        parts.push("+");
    }
    let Some(last) = parts.pop() else {
        return refuse("names no key");
    };
    let named = matches!(last, "left" | "right" | "up" | "down");
    let mut chars = last.chars();
    let one = match (chars.next(), chars.next()) {
        (Some(c), None) => c.is_ascii_graphic() && !c.is_ascii_uppercase(),
        _ => false,
    };
    if !named && !one {
        return refuse("does not end in one key");
    }
    // `+` and `=` are one key, which Clew reads as `=` whichever is typed:
    // the Shift that types `+` on most keyboards is spent on it.
    let plus = last == "+";
    let last = if plus { "=" } else { last };
    let mut held = [false; 4];
    for part in parts {
        let Some(at) = ["cmd", "ctrl", "alt", "shift"]
            .iter()
            .position(|m| *m == part)
        else {
            return refuse(&format!("has \"{part}\", which is not a modifier"));
        };
        if std::mem::replace(&mut held[at], true) {
            return refuse(&format!("names {part} twice"));
        }
    }
    if !(held[0] || held[1] || held[2]) {
        return refuse("needs cmd, ctrl or alt");
    }
    if plus {
        held[3] = false;
    }
    let mut out = String::new();
    for (name, held) in ["cmd", "ctrl", "alt", "shift"].iter().zip(held) {
        if held {
            out.push_str(name);
            out.push('+');
        }
    }
    out.push_str(last);
    Ok(out)
}

/// `names` (as `plugin.toml` spells permissions) as bits; a name that is not
/// a permission adds none.
pub fn permission_bits<S: AsRef<str>>(names: &[S]) -> u8 {
    names.iter().fold(0, |bits, name| {
        bits | match name.as_ref() {
            "read" => clew_rules::plugin::READ,
            "git" => clew_rules::plugin::GIT,
            "network" => clew_rules::plugin::NET,
            _ => 0,
        }
    })
}

/// The permission names of `bits`, in [`PERMISSIONS`]' order.
pub fn permission_names(bits: u8) -> Vec<String> {
    let mut names = Vec::new();
    if bits & clew_rules::plugin::READ != 0 {
        names.push("read".to_string());
    }
    if bits & clew_rules::plugin::GIT != 0 {
        names.push("git".to_string());
    }
    if bits & clew_rules::plugin::NET != 0 {
        names.push("network".to_string());
    }
    names
}

fn quoted(names: &[&str]) -> String {
    names
        .iter()
        .map(|n| format!("\"{n}\""))
        .collect::<Vec<_>>()
        .join(", ")
}

/// An id: `a`-`z`, `0`-`9` and `-`, starting with a letter, not ending with
/// or doubling `-`, `min` to 40 characters.
fn check_id(field: &str, id: &str, min: usize) -> Result<(), String> {
    if clew_rules::plugin::id_ok(id.as_bytes(), min) {
        Ok(())
    } else {
        Err(format!(
            "{field} \"{id}\": an id is {min} to 40 of a-z, 0-9 and -, starting with a letter (\"todo-authors\")"
        ))
    }
}

/// One line of text: not empty, no control characters, `max` characters at
/// most.
/// `text`'s words as the voice reads them: lowercase, without
/// apostrophes, whatever else stands between them.
fn words_of(text: &str) -> String {
    text.to_lowercase()
        .replace(['\'', '’'], "")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn check_line(field: &str, text: &str, max: usize) -> Result<(), String> {
    if text.trim().is_empty() {
        return Err(format!("{field} is empty"));
    }
    if text.chars().any(char::is_control) {
        return Err(format!(
            "{field} has a line break or a control character; it is one line"
        ));
    }
    let n = text.chars().count();
    if n > max {
        return Err(format!(
            "{field} is {n} characters; it may be {max} at most"
        ));
    }
    Ok(())
}

/// A version as Cargo takes one: `1.2.3`, a pre-release or build after it.
fn check_version(version: &str) -> Result<(), String> {
    let (core, _) = version.split_once(['-', '+']).unwrap_or((version, ""));
    let parts: Vec<&str> = core.split('.').collect();
    let numbers = parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 9 && p.bytes().all(|b| b.is_ascii_digit()));
    let rest = version
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"-+.".contains(&b));
    if numbers && rest && version.len() <= 40 {
        Ok(())
    } else {
        Err(format!(
            "[plugin] version \"{version}\": a version is three numbers, as \"0.1.0\""
        ))
    }
}

/// How plugin version `a` stands to `b`, as Cargo orders versions: by
/// their three numbers, then a pre-release (`1.0.0-beta`) before its
/// release, two of them part by part, a number by its value (`beta.9`
/// before `beta.10`) and before a word; what follows a `+` is not compared.
/// Both as a manifest's version is checked to be (`check_version`).
pub fn version_order(a: &str, b: &str) -> std::cmp::Ordering {
    fn parts(version: &str) -> ([u64; 3], Option<&str>) {
        let version = version.split_once('+').map_or(version, |(v, _)| v);
        let (core, pre) = match version.split_once('-') {
            Some((core, pre)) => (core, Some(pre)),
            None => (version, None),
        };
        let mut numbers = [0; 3];
        for (slot, part) in numbers.iter_mut().zip(core.split('.')) {
            *slot = part.parse().unwrap_or(0);
        }
        (numbers, pre)
    }
    // A number of any length, by how many digits it has, then by them.
    fn part(one: &str) -> (bool, usize, &str) {
        let word = one.is_empty() || !one.bytes().all(|b| b.is_ascii_digit());
        let said = match word {
            true => one,
            false => one.trim_start_matches('0'),
        };
        (word, if word { 0 } else { said.len() }, said)
    }
    let (a_numbers, a_pre) = parts(a);
    let (b_numbers, b_pre) = parts(b);
    a_numbers
        .cmp(&b_numbers)
        .then_with(|| match (a_pre, b_pre) {
            (None, None) => std::cmp::Ordering::Equal,
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (Some(a), Some(b)) => a.split('.').map(part).cmp(b.split('.').map(part)),
        })
}

/// A language code: `zh`, `fr`, `pt-BR`.
fn check_lang(field: &str, lang: &str) -> Result<(), String> {
    let ok = (2..=8).contains(&lang.len())
        && lang.starts_with(|c: char| c.is_ascii_lowercase())
        && lang.bytes().all(|b| b.is_ascii_alphabetic() || b == b'-');
    if ok {
        Ok(())
    } else {
        Err(format!(
            "{field}: \"{lang}\" is not a language code (\"zh\", \"fr\", \"pt-BR\")"
        ))
    }
}

/// A crates.io crate and a version requirement for it.
fn check_crate(name: &str, version: &str) -> Result<(), String> {
    let named = (1..=64).contains(&name.len())
        && name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if !named {
        return Err(format!("[dependencies] \"{name}\" is not a crate name"));
    }
    if name == "clew-plugin-sdk" || name == "clew_plugin_sdk" {
        return Err(
            "[dependencies] lists clew-plugin-sdk: Clew adds it itself; leave it out".into(),
        );
    }
    let requirement = !version.trim().is_empty()
        && version.len() <= 40
        && version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" .,*^~<>=-+".contains(&b));
    if requirement {
        Ok(())
    } else {
        Err(format!(
            "[dependencies] {name} = \"{version}\": give a version requirement, as \"1\" or \"0.4.2\" (crates.io only: no path, git or features)"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r#"
[plugin]
id = "todo-authors"
name = "TODOs by author"
version = "0.1.0"
description = "Lists TODO comments by who last changed the line."
permissions = ["read", "git"]

[plugin.translations.zh]
name = "按作者列出 TODO"

[[command]]
id = "list"
title = "TODOs by author"
where = "code"
translations = { zh = "按作者列出 TODO" }

[[graph]]
id = "owners"
title = "Owners"

[dependencies]
regex = "1"
"#;

    #[test]
    fn versions_are_ordered_as_cargo_orders_them() {
        use std::cmp::Ordering::{Equal, Greater, Less};
        assert_eq!(version_order("0.2.0", "0.10.0"), Less);
        assert_eq!(version_order("1.0.0", "0.9.9"), Greater);
        assert_eq!(version_order("1.0.0-beta", "1.0.0"), Less);
        assert_eq!(version_order("1.0.0", "1.0.0-rc.1"), Greater);
        assert_eq!(version_order("1.0.0-alpha", "1.0.0-beta"), Less);
        assert_eq!(version_order("1.0.0-beta.9", "1.0.0-beta.10"), Less);
        assert_eq!(version_order("1.0.0-beta", "1.0.0-beta.1"), Less);
        assert_eq!(version_order("1.0.0-9", "1.0.0-beta"), Less);
        assert_eq!(version_order("1.0.0-beta.01", "1.0.0-beta.1"), Equal);
        assert_eq!(version_order("1.2.3+build.5", "1.2.3"), Equal);
    }

    #[test]
    fn a_whole_manifest_reads_and_round_trips() {
        let m = Manifest::parse(GOOD).unwrap();
        assert_eq!(m.plugin.id, "todo-authors");
        assert_eq!(m.commands[0].place, Place::Code);
        assert_eq!(m.command("list").unwrap().title, "TODOs by author");
        assert_eq!(m.graph("owners").unwrap().title, "Owners");
        assert_eq!(m.name_in("zh"), "按作者列出 TODO");
        assert_eq!(m.name_in("fr"), "TODOs by author");
        assert_eq!(
            m.declared(),
            clew_rules::plugin::READ | clew_rules::plugin::GIT
        );
        assert_eq!(Manifest::parse(&m.to_toml()).unwrap(), m);
    }

    #[test]
    fn a_command_is_offered_in_the_palette_unless_said() {
        let m = Manifest::parse(
            "[plugin]\nid = \"abc\"\nname = \"A\"\nversion = \"1.0.0\"\ndescription = \"d\"\n[[command]]\nid = \"x\"\ntitle = \"X\"\n",
        )
        .unwrap();
        assert_eq!(m.commands[0].place, Place::Palette);
        assert_eq!(m.declared(), 0);
    }

    fn refusal(edit: impl Fn(&mut Manifest)) -> String {
        let mut m = Manifest::parse(GOOD).unwrap();
        edit(&mut m);
        m.check().unwrap_err()
    }

    /// Two commands named alike, in English or in a language they are
    /// translated to, or listed alike once the plugin's name is before
    /// them, are refused: neither the voice nor the rows could tell them
    /// apart.
    #[test]
    fn commands_named_with_the_same_words_are_refused() {
        // Listed after a plugin name of their own ("Todo tools: …").
        let second = |title: &str| {
            refusal(|m| {
                m.plugin.name = "Todo tools".into();
                let mut c = m.commands[0].clone();
                c.id = "again".into();
                c.title = title.into();
                c.translations.clear();
                m.commands.push(c);
            })
        };
        assert!(second("TODOs by author").contains("have the title"));
        let why = second("TODOs by Author!");
        assert!(
            why.contains("\"Todo tools: TODOs by author\" (its title)")
                && why.contains("\"again\" as \"Todo tools: TODOs by Author!\" (its title)")
                && why.contains("same words"),
            "{why}"
        );
        // As listed, the plugin's name before a title not its own: one
        // titled as the plugin is named and one of its words otherwise
        // cased are listed apart ("TODOs", "TODOs: todos").
        let mut m = Manifest::parse(GOOD).unwrap();
        m.plugin.name = "TODOs".into();
        m.plugin.translations.clear();
        m.commands[0].title = "TODOs".into();
        m.commands[0].translations.clear();
        let mut c = m.commands[0].clone();
        c.id = "again".into();
        c.title = "todos".into();
        m.commands.push(c);
        assert_eq!(m.check(), Ok(()));
        // Apart in English, alike in Chinese ("…TODO", "…todo").
        let why = refusal(|m| {
            m.plugin.translations.clear();
            let mut c = m.commands[0].clone();
            c.id = "again".into();
            c.title = "Authors' TODOs".into();
            c.translations.insert("zh".into(), "按作者列出 todo".into());
            m.commands.push(c);
        });
        assert!(why.contains(" in zh "), "{why}");
        // Named there as listed in that language, with what to change.
        assert!(
            why.contains("\"again\" as \"")
                && why.contains("按作者列出 todo\" (its translations.zh)"),
            "{why}"
        );
        // Not translated, its title stands in: that is said too.
        let why = refusal(|m| {
            m.commands[0].translations.remove("zh");
            let mut c = m.commands[0].clone();
            c.id = "again".into();
            c.title = "TODOs by author, again".into();
            c.translations.insert("zh".into(), "todos BY author".into());
            m.commands.push(c);
        });
        assert!(
            why.contains("\"list\" as \"按作者列出 TODO: TODOs by author\" (its title, as it has no translations.zh)")
                && why.contains("\"again\" as \"按作者列出 TODO: todos BY author\" (its translations.zh)"),
            "{why}"
        );
        // Apart by a word, in every language: taken.
        let mut m = Manifest::parse(GOOD).unwrap();
        let mut c = m.commands[0].clone();
        c.id = "again".into();
        c.title = "TODOs by file".into();
        c.translations.insert("zh".into(), "按文件列出 TODO".into());
        m.commands.push(c);
        assert_eq!(m.check(), Ok(()));
    }

    #[test]
    fn each_rule_refuses_with_the_field_named() {
        assert!(refusal(|m| m.plugin.id = "Todo".into()).contains("[plugin] id"));
        assert!(refusal(|m| m.plugin.id = "ab".into()).contains("3 to 40"));
        assert!(refusal(|m| m.plugin.id = "a--b".into()).contains("[plugin] id"));
        assert!(refusal(|m| m.plugin.id = "abc-".into()).contains("[plugin] id"));
        assert!(refusal(|m| m.plugin.name = " ".into()).contains("name is empty"));
        assert!(refusal(|m| m.plugin.name = "a\nb".into()).contains("one line"));
        assert!(refusal(|m| m.plugin.name = "x".repeat(61)).contains("60 at most"));
        assert!(refusal(|m| m.plugin.version = "1.0".into()).contains("three numbers"));
        assert!(
            refusal(|m| m.plugin.permissions = vec!["net".into()]).contains("\"read\", \"git\"")
        );
        assert!(
            refusal(|m| m.plugin.permissions = vec!["read".into(), "read".into()])
                .contains("twice")
        );
        assert!(
            refusal(|m| {
                m.commands.clear();
                m.graphs.clear();
            })
            .contains("adds nothing")
        );
        assert!(
            refusal(|m| {
                let again = m.commands[0].clone();
                m.commands.push(again);
            })
            .contains("id \"list\"")
        );
        assert!(
            refusal(|m| {
                let mut other = m.commands[0].clone();
                other.id = "other".into();
                m.commands.push(other);
            })
            .contains("title")
        );
        assert!(
            refusal(|m| {
                m.dependencies
                    .insert("clew-plugin-sdk".into(), "0.1".into());
            })
            .contains("adds it itself")
        );
        assert!(
            refusal(|m| {
                m.dependencies
                    .insert("serde".into(), "{ path = \"..\" }".into());
            })
            .contains("crates.io only")
        );
        assert!(
            refusal(|m| {
                m.commands[0].translations.insert("Z!".into(), "x".into());
            })
            .contains("language code")
        );
    }

    /// A plugin's sidebar views, the keys that run a command and the icon
    /// that puts one on the tool strip read, round-trip, and are refused
    /// with the field named.
    /// A plugin with the `[[setting]]`s `settings`.
    fn with_settings(settings: &str) -> Result<Manifest, String> {
        Manifest::parse(&format!(
            "[plugin]\nid = \"todo\"\nname = \"TODOs\"\nversion = \"0.1.0\"\ndescription = \"d\"\n\n\
             [[command]]\nid = \"list\"\ntitle = \"List\"\n\n{settings}"
        ))
    }

    #[test]
    fn settings_read_and_say_what_they_are_set_to() {
        use SettingValue::{Number, Switch, Text};
        let m = with_settings(
            "[[setting]]\nid = \"all\"\ntitle = \"All Files\"\ntype = \"switch\"\n\
             translations = { zh = { title = \"所有文件\" } }\n\n\
             [[setting]]\nid = \"most\"\ntitle = \"Most Rows\"\ntype = \"number\"\nmin = 5\nmax = 50\n\n\
             [[setting]]\nid = \"tag\"\ntitle = \"Tag\"\ntype = \"text\"\ndefault = \"TODO\"\n\n\
             [[setting]]\nid = \"by\"\ntitle = \"Order\"\ntype = \"choice\"\n\
             [[setting.choice]]\nid = \"name\"\ntitle = \"By Name\"\n\
             [[setting.choice]]\nid = \"size\"\ntitle = \"By Size\"\ntranslations = { zh = \"按大小\" }\n",
        )
        .unwrap();
        // Written and read again, it is the same: the manifest a plugin's
        // file carries is this text.
        assert_eq!(Manifest::parse(&m.to_toml()).unwrap(), m);
        let initial: Vec<SettingValue> = m.settings.iter().map(Setting::initial).collect();
        assert_eq!(
            initial,
            [
                Switch(false),
                Number(5),
                Text("TODO".into()),
                Text("name".into())
            ],
            "off, the nearest number in its bounds, what it says, the first choice"
        );
        let all = m.setting("all").unwrap();
        assert_eq!(
            (all.title_in("zh"), all.title_in("fr")),
            ("所有文件", "All Files")
        );
        assert_eq!(m.setting("by").unwrap().choices[1].title_in("zh"), "按大小");

        // What the user set stands while the setting takes it.
        let of = |id: &str, set: SettingValue| m.setting(id).unwrap().value(Some(&set));
        assert_eq!(of("all", Switch(true)), Switch(true));
        assert_eq!(of("most", Number(50)), Number(50));
        assert_eq!(of("most", Number(51)), Number(5), "past its bounds now");
        assert_eq!(of("most", Text("50".into())), Number(5), "another kind now");
        assert_eq!(of("by", Text("size".into())), Text("size".into()));
        assert_eq!(
            of("by", Text("age".into())),
            Text("name".into()),
            "a choice gone"
        );
        assert_eq!(of("tag", Text("two\nlines".into())), Text("TODO".into()));
        assert_eq!(
            of("tag", Text("é".repeat(MAX_SETTING_TEXT))),
            Text("é".repeat(MAX_SETTING_TEXT))
        );
        assert!(m.installed_words().ends_with("in Settings → Plugins."));
    }

    #[test]
    fn a_setting_out_of_form_is_refused_and_says_why() {
        let head = "[[setting]]\nid = \"a\"\ntitle = \"A\"\n";
        let choice = |id: &str, title: &str| {
            format!("[[setting.choice]]\nid = \"{id}\"\ntitle = \"{title}\"\n")
        };
        let two = choice("x", "X") + &choice("y", "Y");
        for (settings, why) in [
            (format!("{head}type = \"colour\"\n"), "unknown variant"),
            (head.to_string(), "missing field `type`"),
            (
                format!("{head}type = \"switch\"\ndefault = 1\n"),
                "true or false",
            ),
            (
                format!("{head}type = \"number\"\ndefault = 1.5\n"),
                "a whole number, or text",
            ),
            (
                format!("{head}type = \"number\"\nmin = 3\ndefault = 1\n"),
                "within min and max",
            ),
            (
                format!("{head}type = \"number\"\nmin = 3\nmax = 1\n"),
                "is more than max",
            ),
            (
                format!("{head}type = \"text\"\nmax = 1\n"),
                "min and max are for",
            ),
            (
                format!("{head}type = \"text\"\n{two}"),
                "are for type = \"choice\"",
            ),
            (
                format!("{head}type = \"choice\"\n{}", choice("x", "X")),
                "offers 1 choices",
            ),
            (
                format!("{head}type = \"choice\"\ndefault = \"z\"\n{two}"),
                "\"x\", \"y\"",
            ),
            (
                format!("{head}type = \"choice\"\n{two}{}", choice("x", "Z")),
                "two choices have the id",
            ),
            (
                format!("{head}type = \"choice\"\n{two}{}", choice("z", "Y")),
                "two choices have the title",
            ),
            (
                format!("{head}type = \"switch\"\n{head}type = \"switch\"\n"),
                "two [[setting]]s have the id",
            ),
            (
                format!("{}type = \"switch\"\n", head.replace("\"a\"", "\"A b\"")),
                "[[setting]] id",
            ),
            (
                format!("{head}type = \"switch\"\nsecret = true\n"),
                "unknown field",
            ),
        ] {
            let said = with_settings(&settings).unwrap_err();
            assert!(said.contains(why), "{settings}\n→ {said}");
        }
        let many: String = (0..=MAX_SETTINGS)
            .map(|n| format!("[[setting]]\nid = \"s{n}\"\ntitle = \"S{n}\"\ntype = \"switch\"\n"))
            .collect();
        assert!(with_settings(&many).unwrap_err().contains("at most"));
    }

    #[test]
    fn views_keys_and_icons_read_and_are_checked() {
        let text = format!(
            "{GOOD}\n[[command]]\nid = \"open\"\ntitle = \"Open\"\nkey = \"shift+cmd+t\"\nicon = \"database\"\n\n\
             [[view]]\nid = \"tables\"\ntitle = \"Tables\"\nicon = \"cloud\"\ntranslations = {{ zh = \"表\" }}\n\n\
             [[view]]\nid = \"logs\"\ntitle = \"Logs\"\n"
        )
        // GOOD ends in [dependencies]: what follows it is a table of its own.
        .replace("[dependencies]\nregex = \"1\"\n", "")
            + "\n[dependencies]\nregex = \"1\"\n";
        let m = Manifest::parse(&text).unwrap();
        assert_eq!(
            m.command("open").unwrap().key.as_deref(),
            Some("shift+cmd+t")
        );
        assert_eq!(m.command("open").unwrap().icon.as_deref(), Some("database"));
        assert_eq!(m.command("list").unwrap().key, None);
        let tables = m.view("tables").unwrap();
        assert_eq!(
            (tables.icon(), tables.title_in("zh"), tables.title_in("fr")),
            ("cloud", "表", "Tables")
        );
        assert_eq!(m.view("logs").unwrap().icon(), DEFAULT_VIEW_ICON);
        assert!(m.view("none").is_none());
        assert_eq!(Manifest::parse(&m.to_toml()).unwrap(), m);
        assert!(
            m.installed_words()
                .ends_with("Its views are among the sidebar's views as \"Tables\", \"Logs\"."),
            "{}",
            m.installed_words()
        );

        let refusal = |edit: &dyn Fn(&mut Manifest)| {
            let mut m = Manifest::parse(&text).unwrap();
            edit(&mut m);
            m.check().unwrap_err()
        };
        // A plugin of a view and nothing else adds something.
        let mut only = Manifest::parse(&text).unwrap();
        only.commands.clear();
        only.graphs.clear();
        only.check().unwrap();
        assert!(refusal(&|m| m.views[0].id = "Tables".into()).contains("[[view]] id"));
        assert!(refusal(&|m| m.views[0].title = " ".into()).contains("[[view]] \"tables\" title"));
        assert!(
            refusal(&|m| m.views[1].id = "tables".into()).contains("two [[view]]s have the id")
        );
        assert!(refusal(&|m| m.views[1].title = "tables".into()).contains("same words"));
        // Named apart in English and alike in a language one of them is
        // translated to: two rows a reader of that language cannot tell
        // apart. The other translated to the same, or read there by its
        // English name.
        for alike in [
            (&|m: &mut Manifest| {
                m.views[1].translations.insert("zh".into(), "表".into());
            }) as &dyn Fn(&mut Manifest),
            &|m: &mut Manifest| m.views[1].title = "表".into(),
        ] {
            let why = refusal(alike);
            assert!(
                why.contains("\"tables\" and \"logs\" are named in zh by the same words"),
                "{why}"
            );
        }
        let why = refusal(&|m| m.views[0].icon = Some("rocket".into()));
        assert!(
            why.contains("[[view]] \"tables\" icon") && why.contains("\"database\""),
            "{why}"
        );
        assert!(
            refusal(&|m| m.commands[1].icon = Some("Cloud".into()))
                .contains("[[command]] \"open\" icon")
        );
        assert!(
            refusal(&|m| {
                let one = m.views[0].clone();
                for i in 0..MAX_VIEWS {
                    let mut v = one.clone();
                    v.id = format!("v{i}");
                    v.title = format!("View {i}");
                    m.views.push(v);
                }
            })
            .contains("8 at most")
        );
        // More tools than a plugin may put on the strip.
        assert!(
            refusal(&|m| {
                for i in 0..MAX_STRIP_COMMANDS {
                    let mut c = m.commands[1].clone();
                    c.id = format!("c{i}");
                    c.title = format!("Command {i}");
                    c.key = None;
                    m.commands.push(c);
                }
            })
            .contains("on the tool strip at most")
        );
        // Two commands of one plugin on the same keys, however spelled.
        assert!(
            refusal(&|m| m.commands[0].key = Some("cmd+shift+t".into()))
                .contains("have the same key")
        );
        assert!(
            refusal(&|m| m.commands[1].key = Some("t".into())).contains("[[command]] \"open\" key")
        );
    }

    #[test]
    fn a_key_is_modifiers_and_one_key() {
        let ok = |key: &str| check_key("key", key).unwrap();
        assert_eq!(ok("cmd+shift+t"), "cmd+shift+t");
        assert_eq!(ok("shift+cmd+t"), "cmd+shift+t");
        assert_eq!(ok("alt+up"), "alt+up");
        assert_eq!(ok("ctrl+alt+cmd+shift+9"), "cmd+ctrl+alt+shift+9");
        assert_eq!(ok("cmd+/"), "cmd+/");
        // `+` is the `=` key, with or without the Shift that types it.
        assert_eq!(ok("cmd++"), "cmd+=");
        assert_eq!(ok("cmd+shift++"), "cmd+=");
        assert_eq!(ok("cmd+="), "cmd+=");
        for (bad, why) in [
            ("t", "needs cmd, ctrl or alt"),
            ("shift+t", "needs cmd, ctrl or alt"),
            ("cmd+T", "does not end in one key"),
            ("Cmd+t", "is not a modifier"),
            ("cmd+tab", "does not end in one key"),
            ("cmd+", "does not end in one key"),
            ("", "does not end in one key"),
            ("cmd+cmd+t", "names cmd twice"),
            ("super+t", "is not a modifier"),
            ("cmd + t", "does not end in one key"),
            ("cmd +t", "is not a modifier"),
            ("cmd+é", "does not end in one key"),
            ("cmd+t+k", "is not a modifier"),
        ] {
            let said = check_key("key", bad).unwrap_err();
            assert!(said.contains(why), "{bad:?}: {said}");
            assert!(
                said.contains("cmd+shift+t"),
                "says how one is written: {said}"
            );
        }
    }

    #[test]
    fn unknown_fields_and_bad_toml_are_refused() {
        let extra = GOOD.replace(
            "[dependencies]",
            "[profile.release]\nlto = true\n[dependencies]",
        );
        assert!(Manifest::parse(&extra).unwrap_err().contains("plugin.toml"));
        let build = GOOD.replace("permissions =", "build = \"build.rs\"\npermissions =");
        assert!(Manifest::parse(&build).is_err());
        assert!(Manifest::parse("[plugin").is_err());
        assert!(Manifest::parse(&"#".repeat(MAX_MANIFEST_BYTES + 1)).is_err());
    }

    #[test]
    fn permissions_and_bits_agree() {
        assert_eq!(permission_bits(&["git"]), clew_rules::plugin::GIT);
        assert_eq!(
            permission_names(clew_rules::plugin::READ | clew_rules::plugin::GIT),
            ["read", "git"]
        );
        assert_eq!(permission_names(0), Vec::<String>::new());
        assert_eq!(permission_bits(&PERMISSIONS), 7);
        assert_eq!(permission_names(7), PERMISSIONS);
    }
}

/// A manifest for tests elsewhere in the crate.
#[cfg(test)]
mod connection_tests {
    use super::*;

    /// A plugin that connects to `lines`' service.
    fn with(lines: &str) -> Result<Manifest, String> {
        Manifest::parse(&format!(
            "[plugin]\nid = \"live\"\nname = \"Live\"\nversion = \"0.1.0\"\ndescription = \"d\"\npermissions = [\"network\"]\n\n[[command]]\nid = \"a\"\ntitle = \"A\"\n\n{lines}"
        ))
    }

    const PROJECTS: &str = "[[connection]]\nid = \"api\"\ntitle = \"Service\"\naddress = \"https://api.example.com\"\nget = [\"/v1/projects\", \"/v1/projects/*/health\"]\npost = [\"/v1/projects/*/query/read-only\"]\ntoken = \"https://example.com/account/tokens?new=1\"\n";

    #[test]
    fn a_connection_is_read_and_written() {
        let m = with(PROJECTS).unwrap();
        let c = m.connection("api").unwrap();
        assert_eq!(c.host(), "api.example.com");
        assert_eq!(c.probe(), Some(("/v1/projects", None)));
        assert!(m.connection("other").is_none());
        assert_eq!(Manifest::parse(&m.to_toml()).unwrap(), m);
    }

    /// The network goes with the services listed, and with no other.
    #[test]
    fn the_permission_and_the_services_go_together() {
        let why = with("").unwrap_err();
        assert!(why.contains("[[connection]]"), "{why}");
        let quiet = with(PROJECTS).unwrap().to_toml();
        let quiet = quiet.replace("permissions = [\"network\"]", "permissions = []");
        let why = Manifest::parse(&quiet).unwrap_err();
        assert!(why.contains("\"network\""), "{why}");
    }

    #[test]
    fn only_a_host_of_the_internet_is_connected_to() {
        for bad in [
            "http://api.example.com",
            "https://api.example.com/",
            "https://api.example.com/v1",
            "https://api.example.com:8443",
            "https://me@api.example.com",
            "https://API.example.com",
            "https://example",
            "https://localhost",
            "https://app.localhost",
            "https://printer.local",
            "https://metadata.google.internal",
            "https://127.0.0.1",
            "https://[::1]",
            "https://api..example.com",
            "https://-a.example.com",
            "https://",
        ] {
            let why = with(&PROJECTS.replace("https://api.example.com", bad)).unwrap_err();
            assert!(why.contains("[[connection]] \"api\""), "{bad}: {why}");
        }
        for bad in [
            "http://example.com/t",
            "example.com",
            "https://me@x.com/",
            "javascript:1",
        ] {
            let lines = PROJECTS.replace("https://example.com/account/tokens?new=1", bad);
            let why = with(&lines).unwrap_err();
            assert!(why.contains("where a token is made"), "{bad}: {why}");
        }
    }

    const OWN: &str = "[[connection]]\nid = \"own\"\ntitle = \"Own Service\"\nheader = \"apikey\"\nget = [\"/admin/tables\", \"/rows/*\"]\n";

    /// A service each user runs their own of has no address in
    /// `plugin.toml`, and no page where a token is made: they give both.
    #[test]
    fn a_server_of_the_users_own_has_no_address() {
        let m = with(OWN).unwrap();
        let c = m.connection("own").unwrap();
        assert!(c.is_own());
        assert_eq!(c.host(), OWN_SERVER);
        assert_eq!(c.probe(), Some(("/admin/tables", None)));
        assert_eq!(c.allows("/rows/users", false), Ok(()));
        assert!(c.allows("/rows/users", true).is_err());
        assert_eq!(Manifest::parse(&m.to_toml()).unwrap(), m);
        // One at an address still says where its token is made.
        let at = OWN.replace("header", "address = \"https://a.example.com\"\nheader");
        assert!(with(&at).is_err());
        assert!(!with(PROJECTS).unwrap().connections[0].is_own());
        // From one host to a server of their own is further.
        let fixed = with(PROJECTS).unwrap();
        let open = PROJECTS.replace("address = \"https://api.example.com\"\n", "");
        let open = with(&open).unwrap();
        assert!(!open.connects_within(&fixed));
        assert!(!fixed.connects_within(&open));
    }

    /// A token goes in a header made for one, never in one that tells the
    /// server something else.
    #[test]
    fn a_token_goes_in_a_header_made_for_one() {
        for good in ["apikey", "x-api-key"] {
            assert!(with(&OWN.replace("apikey", good)).is_ok(), "{good}");
        }
        for bad in [
            "Apikey",
            "api key",
            "api_key",
            "host",
            "cookie",
            "authorization",
            "content-length",
            "transfer-encoding",
            "proxy-authorization",
            "sec-fetch-site",
            "x-forwarded-for",
            "a\\r\\nb",
        ] {
            let why = with(&OWN.replace("apikey", bad)).unwrap_err();
            assert!(why.contains("header"), "{bad}: {why}");
        }
    }

    /// A service that reads its token in what it is sent is asked whether it
    /// takes one with a POST: a GET has no field to put it in.
    #[test]
    fn a_token_in_a_field_is_tried_with_a_post() {
        let field = |more: &str| with(&format!("{PROJECTS}{more}"));
        let post = PROJECTS.replace("/v1/projects/*/query/read-only", "/v1/query");
        let m = with(&format!("{post}field = \"token\"\nprobe = '{{}}'\n")).unwrap();
        let c = m.connection("api").unwrap();
        assert_eq!(c.probe(), Some(("/v1/query", Some("{}"))));
        assert_eq!(Manifest::parse(&m.to_toml()).unwrap(), m);
        for (bad, says) in [
            ("field = \"token\"\n", "tried with a POST"),
            ("field = \"token\"\nprobe = '{}'\n", "first path of `post`"),
            ("field = \"a b\"\nprobe = '{}'\n", "not the name of a field"),
            (
                "field = \"token\"\nheader = \"apikey\"\nprobe = '{}'\n",
                "in a field or in a header",
            ),
            ("probe = '[]'\n", "not a JSON object"),
        ] {
            let why = field(bad).unwrap_err();
            assert!(why.contains(says), "{bad}: {why}");
        }
    }

    #[test]
    fn a_path_listed_is_one_of_plain_names() {
        for bad in [
            "v1", "//", "/v1/", "/v1//x", "/v1/../x", "/v1/./x", "/v1/a*", "/v1?x=1", "/v1#a",
            "/a b", "/%2e%2e", "/a\\\\b", "/é",
        ] {
            let why = with(&PROJECTS.replace("/v1/projects/*/health", bad)).unwrap_err();
            assert!(why.contains("is not a path"), "{bad}: {why}");
        }
        let none = "[[connection]]\nid = \"api\"\ntitle = \"S\"\naddress = \"https://a.example.com\"\ntoken = \"https://example.com\"\n";
        let why = with(none).unwrap_err();
        assert!(why.contains("asks for nothing"), "{why}");
        let many: Vec<String> = (0..=MAX_PATHS).map(|n| format!("\"/p{n}\"")).collect();
        let why = with(&format!("{none}get = [{}]\n", many.join(", "))).unwrap_err();
        assert!(why.contains("33 paths"), "{why}");
        let why = with(&format!("{PROJECTS}\n{PROJECTS}")).unwrap_err();
        assert!(why.contains("the id \"api\""), "{why}");
    }

    /// A request goes where its connection says and nowhere else: not to a
    /// path like one listed, longer, shorter or written to be read as
    /// another, and not as the other kind of request.
    #[test]
    fn a_request_goes_only_to_a_path_listed() {
        let m = with(PROJECTS).unwrap();
        let c = m.connection("api").unwrap();
        for (path, post) in [
            ("/v1/projects", false),
            ("/v1/projects/abc/health", false),
            ("/v1/projects/a b?c/health", false),
            ("/v1/projects/abc/query/read-only", true),
        ] {
            assert_eq!(c.allows(path, post), Ok(()), "{path}");
        }
        for (path, post) in [
            ("/v1/projects", true),
            ("/v1/projects/abc/query/read-only", false),
            ("/v1/projects/abc/query", true),
            ("/v1/projects/abc", false),
            ("/v1/projects/", false),
            ("/v1/projects//health", false),
            ("/v1/projects/../health", false),
            ("/v1/projects/./health", false),
            ("/v1/projects/a/b/health", false),
            ("/v1/projects/a\n/health", false),
            ("v1/projects", false),
            ("", false),
            ("/", false),
        ] {
            assert!(c.allows(path, post).is_err(), "{path:?}");
        }
        // A service that takes every question at its address.
        let m = with(&PROJECTS.replace("/v1/projects/*/query/read-only", "/")).unwrap();
        let c = m.connection("api").unwrap();
        assert_eq!(c.allows("/", true), Ok(()));
        for (path, post) in [("/", false), ("", true), ("//", true), ("/v1", true)] {
            assert!(c.allows(path, post).is_err(), "{path:?}");
        }
    }

    /// A build that connects to what the one before did, or to less of it,
    /// asks for nothing new. Another host, another path or another service
    /// is new.
    #[test]
    fn what_reaches_further_is_new() {
        let before = with(PROJECTS).unwrap();
        let less = with(&PROJECTS.replace(", \"/v1/projects/*/health\"", "")).unwrap();
        assert!(before.connects_within(&before));
        assert!(less.connects_within(&before));
        assert!(!before.connects_within(&less));
        for changed in [
            PROJECTS.replace("//api.example.com", "//api.example.org"),
            PROJECTS.replace("*/health", "*/api-keys"),
            PROJECTS.replace("query/read-only", "query"),
            PROJECTS.replace("id = \"api\"", "id = \"two\""),
        ] {
            assert!(
                !with(&changed).unwrap().connects_within(&before),
                "{changed}"
            );
        }
    }
}

#[cfg(test)]
pub(crate) mod tests_support {
    use super::Manifest;

    /// A plugin `sample` with one command, `hello`, and no permissions.
    pub(crate) fn manifest() -> Manifest {
        Manifest::parse(
            "[plugin]\nid = \"sample\"\nname = \"Sample\"\nversion = \"0.1.0\"\ndescription = \"A sample.\"\n\n[[command]]\nid = \"hello\"\ntitle = \"Say hello\"\n",
        )
        .unwrap()
    }
    #[test]
    fn a_dependency_may_not_be_named_like_the_plugin() {
        for named in ["todo-authors", "todo_authors"] {
            let text = format!(
                "[plugin]\nid = \"todo-authors\"\nname = \"T\"\nversion = \"0.1.0\"\ndescription = \"d\"\n\n[[command]]\nid = \"a\"\ntitle = \"A\"\n\n[dependencies]\n{named} = \"1\"\n"
            );
            let why = Manifest::parse(&text).unwrap_err();
            assert!(why.contains("the plugin's own id"), "{why}");
        }
    }
    #[test]
    fn an_agent_is_told_where_what_was_installed_is() {
        let text = "[plugin]\nid = \"todo\"\nname = \"TODOs\"\nversion = \"0.1.0\"\ndescription = \"d\"\n\n\
                    [[command]]\nid = \"list\"\ntitle = \"List TODOs\"\n\n\
                    [[command]]\nid = \"all\"\ntitle = \"TODOs\"\n\n\
                    [[graph]]\nid = \"owners\"\ntitle = \"TODO owners\"\n";
        let m = Manifest::parse(text).unwrap();
        assert_eq!(
            m.installed_words(),
            "The user installed TODOs. Its commands are in Clew's command palette as \"TODOs: List TODOs\", \"TODOs\". Its graphs are in Project Graphs as \"TODO owners\"."
        );
    }
}
