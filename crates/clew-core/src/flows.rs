//! What runs after what: the jobs of a CI workflow and what each waits
//! for, and the services of a Compose file and what each depends on — as
//! cards joined by arrows ([`ProjectMap`]), read from the YAML they are
//! written in.

use std::collections::HashMap;
use std::path::Path;

use clew_protocol::{MapEdge, MapField, MapNode, ProjectMap};

use crate::jsontree::{Id, Json, Kind, ROOT};

/// The most lines of a card: the rest are counted.
const MAX_FIELDS: usize = 16;

/// What a file of YAML is, where it says what runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    /// GitHub's, and Gitea's and Forgejo's after it.
    Actions,
    GitLab,
    Circle,
    Azure,
    Compose,
}

impl Flow {
    pub fn is_compose(self) -> bool {
        self == Flow::Compose
    }
}

/// What the file at `path` is, by its name.
pub fn flow_of(path: &Path) -> Option<Flow> {
    let name = path.file_name()?.to_str()?.to_lowercase();
    let stem = name
        .strip_suffix(".yml")
        .or_else(|| name.strip_suffix(".yaml"))?;
    let mut over = path
        .parent()
        .into_iter()
        .flat_map(|folder| folder.iter().rev())
        .map(|part| part.to_string_lossy());
    let (near, far) = (over.next(), over.next());
    if near.as_deref() == Some("workflows")
        && matches!(far.as_deref(), Some(".github" | ".gitea" | ".forgejo"))
    {
        return Some(Flow::Actions);
    }
    if stem == ".gitlab-ci" || stem.ends_with(".gitlab-ci") {
        return Some(Flow::GitLab);
    }
    if stem == "config" && near.as_deref() == Some(".circleci") {
        return Some(Flow::Circle);
    }
    if stem == "azure-pipelines" || stem.starts_with("azure-pipelines.") {
        return Some(Flow::Azure);
    }
    let compose = ["compose", "docker-compose", "podman-compose"]
        .iter()
        .any(|word| {
            stem.strip_prefix(word)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(['.', '-', '_']))
        });
    compose.then_some(Flow::Compose)
}

/// What `json`, the file of the kind `flow`, says runs: `None` where it
/// says nothing of it.
pub fn map(flow: Flow, json: &Json) -> Option<ProjectMap> {
    let mut drawing = Drawing {
        json,
        map: ProjectMap::default(),
        by: HashMap::new(),
    };
    drawing.map.id = match flow {
        Flow::Compose => "flow.compose".into(),
        _ => "flow.ci".into(),
    };
    match flow {
        Flow::Actions => drawing.actions()?,
        Flow::GitLab => drawing.gitlab(),
        Flow::Circle => drawing.circle()?,
        Flow::Azure => drawing.azure(),
        Flow::Compose => drawing.compose()?,
    }
    (!drawing.map.nodes.is_empty()).then_some(drawing.map)
}

struct Drawing<'j> {
    json: &'j Json,
    map: ProjectMap,
    /// The cards, by what the file calls them.
    by: HashMap<String, usize>,
}

impl Drawing<'_> {
    fn add(&mut self, key: &str, kind: &str, label: String, at: Id) -> usize {
        self.by.insert(key.to_string(), self.map.nodes.len());
        self.map.nodes.push(MapNode {
            label,
            kind: kind.to_string(),
            line: self.json.line(at) + 1,
            ..MapNode::default()
        });
        self.map.nodes.len() - 1
    }

    /// A line of the card `card`: a name, and what it is.
    fn line(&mut self, card: usize, name: &str, said: &str, at: Id) {
        let line = |text: &str| -> String {
            let first = text.lines().find(|line| !line.trim().is_empty());
            first.unwrap_or_default().trim().chars().take(160).collect()
        };
        let field = MapField {
            name: line(name),
            ty: line(said),
            line: self.json.line(at) + 1,
            ..MapField::default()
        };
        self.map.nodes[card].fields.push(field);
    }

    /// An arrow from one card to another, once.
    fn join(&mut self, from: usize, to: usize, label: &str) {
        let is = |edge: &MapEdge| edge.from == from && edge.to == to;
        if from != to && !self.map.edges.iter().any(is) {
            self.map.edges.push(MapEdge {
                from,
                to,
                label: label.to_string(),
                fields: Vec::new(),
            });
        }
    }

    /// Cards of no more lines than are read, the rest counted.
    fn trim(&mut self) {
        for node in &mut self.map.nodes {
            let more = node.fields.len().saturating_sub(MAX_FIELDS);
            if more > 1 {
                node.fields.truncate(MAX_FIELDS - 1);
                node.fields.push(MapField {
                    name: format!("+{}", more + 1),
                    ..MapField::default()
                });
            }
        }
    }

    /// The values `id` is or holds: one, or a list of them.
    fn each(&self, id: Option<Id>) -> Vec<Id> {
        let Some(id) = id else { return Vec::new() };
        match self.json.kind(id) {
            Kind::List => self.held(id),
            Kind::Null => Vec::new(),
            _ => vec![id],
        }
    }

    /// What `id` holds, but for its comments.
    fn held(&self, id: Id) -> Vec<Id> {
        let json = self.json;
        json.children(id)
            .filter(|&child| json.kind(child) != Kind::Comment)
            .collect()
    }

    fn key(&self, id: Id) -> String {
        self.json.key(id).unwrap_or_default().into_owned()
    }

    fn said(&self, id: Id, name: &str) -> Option<String> {
        let said = self.json.said_at(id, name)?;
        Some(said.into_owned())
    }

    /// What `id` says, on one line: a value, or the values it holds.
    fn short(&self, id: Id) -> String {
        let json = self.json;
        if !json.kind(id).holds() {
            return json.said(id).into_owned();
        }
        let held = self.held(id);
        let said = held.iter().map(|&child| match json.key(child) {
            Some(key) if json.kind(child).holds() => key.into_owned(),
            Some(key) => format!("{key}: {}", json.said(child)),
            None => self.short(child),
        });
        said.collect::<Vec<_>>().join(", ")
    }

    // -- GitHub ----------------------------------------------------------------

    fn actions(&mut self) -> Option<()> {
        let json = self.json;
        let jobs = json.get(ROOT, "jobs")?;
        self.map.title = self.said(ROOT, "name").unwrap_or_default();
        // `on`, which YAML's older readers take for a yes.
        let on = json.get(ROOT, "on").or(json.get(ROOT, "true"));
        let trigger = on.map(|on| {
            let card = self.add("\0on", "trigger", "on".into(), on);
            match json.kind(on) {
                Kind::Record => {
                    for event in self.held(on) {
                        let what = match json.kind(event) {
                            // Its schedule's times, its branches, its inputs.
                            Kind::List => {
                                let times = self.held(event).into_iter();
                                let times = times.filter_map(|t| self.said(t, "cron"));
                                times.collect::<Vec<_>>().join(", ")
                            }
                            Kind::Record => {
                                let what = self.held(event).into_iter().next();
                                what.map_or(String::new(), |what| self.short(what))
                            }
                            _ => String::new(),
                        };
                        self.line(card, &self.key(event), &what, event);
                    }
                }
                _ => {
                    for event in self.each(Some(on)) {
                        self.line(card, &json.said(event), "", event);
                    }
                }
            }
            card
        });
        let jobs: Vec<Id> = self.held(jobs);
        for &job in &jobs {
            let key = self.key(job);
            let name = self.said(job, "name").unwrap_or(key.clone());
            let card = self.add(&key, "job", name, job);
            self.map.nodes[card].detail = key;
            if let Some(on) = json.get(job, "runs-on") {
                self.line(card, "runs-on", &self.short(on), on);
            }
            if let Some(uses) = json.get(job, "uses") {
                self.line(card, "uses", &json.said(uses), uses);
            }
            let matrix = json
                .get(job, "strategy")
                .and_then(|strategy| json.get(strategy, "matrix"));
            for side in matrix.map_or(Vec::new(), |matrix| self.held(matrix)) {
                let said = match json.kind(side) {
                    Kind::List => self.short(side),
                    _ => json.said(side).into_owned(),
                };
                self.line(card, &self.key(side), &said, side);
            }
            for step in self.each(json.get(job, "steps")) {
                // An action by its name, and beside it which one.
                let action = match self.said(step, "name") {
                    None => self.said(step, "uses"),
                    Some(_) => None,
                };
                if let Some(action) = action {
                    let (name, at) = action.split_once('@').unwrap_or((&action, ""));
                    self.line(card, name, short_ref(at), step);
                    continue;
                }
                let of = ["name", "run", "id"];
                let said = of.iter().find_map(|name| self.said(step, name));
                self.line(card, &said.unwrap_or_default(), "", step);
            }
        }
        for &job in &jobs {
            let to = self.by[&self.key(job)];
            let needs = self.each(json.get(job, "needs"));
            for need in &needs {
                if let Some(&from) = self.by.get(&*json.said(*need)) {
                    self.join(from, to, "needs");
                }
            }
            if let Some(trigger) = trigger.filter(|_| needs.is_empty()) {
                self.join(trigger, to, "");
            }
        }
        self.trim();
        Some(())
    }

    // -- GitLab ----------------------------------------------------------------

    fn gitlab(&mut self) {
        const NOT_JOBS: [&str; 16] = [
            "stages",
            "variables",
            "default",
            "include",
            "workflow",
            "image",
            "services",
            "before_script",
            "after_script",
            "cache",
            "spec",
            "types",
            "stage",
            "artifacts",
            "retry",
            "interruptible",
        ];
        let json = self.json;
        let mut stages: Vec<String> = self
            .each(json.get(ROOT, "stages"))
            .iter()
            .map(|&stage| json.said(stage).into_owned())
            .collect();
        if stages.is_empty() {
            stages = ["build", "test", "deploy"].map(String::from).to_vec();
        }
        let of = [
            "script", "trigger", "extends", "stage", "needs", "rules", "run",
        ];
        let jobs: Vec<Id> = self
            .held(ROOT)
            .into_iter()
            .filter(|&job| {
                let key = self.key(job);
                json.kind(job) == Kind::Record
                    && !key.starts_with('.')
                    && !NOT_JOBS.contains(&key.as_str())
                    && of.iter().any(|name| json.get(job, name).is_some())
            })
            .collect();
        // What a job is told by those it extends, the nearest first.
        let told = |drawing: &Self, job: Id, name: &str| -> Option<Id> {
            let mut job = job;
            for _ in 0..10 {
                if let Some(said) = json.get(job, name) {
                    return Some(said);
                }
                let extends = drawing.each(json.get(job, "extends"));
                job = json.get(ROOT, &json.said(*extends.last()?))?;
            }
            None
        };
        let mut staged: Vec<(usize, usize, Vec<Id>, bool)> = Vec::new();
        for &job in &jobs {
            let key = self.key(job);
            let card = self.add(&key, "job", key.clone(), job);
            let stage = told(self, job, "stage");
            let name = stage.map_or("test".into(), |stage| json.said(stage).into_owned());
            self.line(card, "stage", &name, stage.unwrap_or(job));
            if let Some(image) = told(self, job, "image") {
                let name = match json.kind(image).holds() {
                    true => self.said(image, "name").unwrap_or_default(),
                    false => json.said(image).into_owned(),
                };
                self.line(card, "image", &name, image);
            }
            if let Some(when) = json.get(job, "when") {
                self.line(card, "when", &json.said(when), when);
            }
            for step in self.each(told(self, job, "script")) {
                self.line(card, &json.said(step), "", step);
            }
            let stage = match name.as_str() {
                ".pre" => 0,
                ".post" => stages.len() + 1,
                name => 1 + stages.iter().position(|stage| stage == name).unwrap_or(0),
            };
            let needs = told(self, job, "needs");
            let each = self.each(needs);
            staged.push((card, stage, each, needs.is_some()));
        }
        for (card, stage, needs, says) in &staged {
            for &need in needs {
                let name = match json.kind(need).holds() {
                    true => self.said(need, "job").unwrap_or_default(),
                    false => json.said(need).into_owned(),
                };
                if let Some(&from) = self.by.get(&name) {
                    self.join(from, *card, "needs");
                }
            }
            if *says {
                continue;
            }
            // One that names none waits for the whole of the stage before.
            let before = staged.iter().map(|other| other.1);
            let before = before.filter(|other| other < stage).max();
            let before: Vec<usize> = staged
                .iter()
                .filter(|other| Some(other.1) == before)
                .map(|other| other.0)
                .collect();
            for from in before {
                self.join(from, *card, "");
            }
        }
        self.trim();
    }

    // -- CircleCI --------------------------------------------------------------

    fn circle(&mut self) -> Option<()> {
        let json = self.json;
        let defined = json.get(ROOT, "jobs");
        let flows = json.get(ROOT, "workflows");
        for flow in flows.map_or(Vec::new(), |flows| self.held(flows)) {
            let Some(jobs) = json.get(flow, "jobs") else {
                continue;
            };
            let flow = self.key(flow);
            let mut waits = Vec::new();
            for job in self.each(Some(jobs)) {
                // `- build`, `- build: {requires: [test]}`
                let (key, with) = match json.kind(job) {
                    Kind::Record => match self.held(job).first() {
                        Some(&with) => (self.key(with), Some(with)),
                        None => continue,
                    },
                    _ => (json.said(job).into_owned(), None),
                };
                let name = with.and_then(|with| self.said(with, "name"));
                let name = name.unwrap_or(key.clone());
                let made = defined.and_then(|defined| json.get(defined, &key));
                let at = made.unwrap_or(job);
                let card = self.add(&format!("{flow}/{name}"), "job", name, at);
                self.map.nodes[card].detail = flow.clone();
                if let Some(of) = with.and_then(|with| self.said(with, "type")) {
                    self.line(card, &of, "", job);
                }
                if let Some(made) = made {
                    self.circle_job(card, made);
                }
                let needs = with.and_then(|with| json.get(with, "requires"));
                waits.push((card, self.each(needs)));
            }
            for (card, needs) in waits {
                for need in needs {
                    // `- test: failed`
                    let name = match json.kind(need).holds() {
                        true => self.held(need).first().map(|&n| self.key(n)),
                        false => Some(json.said(need).into_owned()),
                    };
                    let name = name.unwrap_or_default();
                    if let Some(&from) = self.by.get(&format!("{flow}/{name}")) {
                        self.join(from, card, "requires");
                    }
                }
            }
        }
        if self.map.nodes.is_empty() {
            // None of them in a workflow: the one that runs.
            for job in self.held(defined?) {
                let key = self.key(job);
                let card = self.add(&key, "job", key.clone(), job);
                self.circle_job(card, job);
            }
        }
        self.trim();
        Some(())
    }

    fn circle_job(&mut self, card: usize, job: Id) {
        let json = self.json;
        for name in ["executor", "docker", "machine", "macos"] {
            if let Some(on) = json.get(job, name) {
                let image = self.each(Some(on)).first().map(|&first| {
                    self.said(first, "image")
                        .or_else(|| self.said(first, "xcode"))
                        .unwrap_or_else(|| self.short(first))
                });
                self.line(card, name, &image.unwrap_or_default(), on);
            }
        }
        for step in self.each(json.get(job, "steps")) {
            let said = match json.kind(step) {
                Kind::Record => self.held(step).first().map(|&what| {
                    let named = self.said(what, "name").or(self.said(what, "command"));
                    let plain = (!json.kind(what).holds()).then(|| json.said(what).into_owned());
                    named.or(plain).unwrap_or_else(|| self.key(what))
                }),
                _ => Some(json.said(step).into_owned()),
            };
            self.line(card, &said.unwrap_or_default(), "", step);
        }
    }

    // -- Azure -----------------------------------------------------------------

    fn azure(&mut self) {
        let json = self.json;
        match json.get(ROOT, "stages") {
            Some(stages) => {
                let mut before: Vec<usize> = Vec::new();
                let mut by_stage: HashMap<String, Vec<usize>> = HashMap::new();
                for stage in self.each(Some(stages)) {
                    let name = self.said(stage, "stage").unwrap_or_default();
                    let cards = self.azure_jobs(stage, &name);
                    let needs = json.get(stage, "dependsOn");
                    let from: Vec<usize> = match needs {
                        Some(needs) => self
                            .each(Some(needs))
                            .iter()
                            .flat_map(|&need| by_stage.get(&*json.said(need)).cloned())
                            .flatten()
                            .collect(),
                        None => std::mem::take(&mut before),
                    };
                    // Its first jobs wait for the last of what it waits for.
                    let edges = self.map.edges.clone();
                    let waits = |card: usize| edges.iter().any(|edge| edge.to == card);
                    let waited = |card: usize| edges.iter().any(|edge| edge.from == card);
                    for &from in from.iter().filter(|&&card| !waited(card)) {
                        for &to in cards.iter().filter(|&&card| !waits(card)) {
                            self.join(from, to, "dependsOn");
                        }
                    }
                    by_stage.insert(name, cards.clone());
                    before = cards;
                }
            }
            None => {
                let cards = self.azure_jobs(ROOT, "");
                if cards.is_empty() && json.get(ROOT, "steps").is_some() {
                    // Steps and no more: one job.
                    self.azure_job(ROOT, "", "job".into());
                }
            }
        }
        self.trim();
    }

    fn azure_jobs(&mut self, holder: Id, stage: &str) -> Vec<usize> {
        let json = self.json;
        let mut cards = Vec::new();
        let mut waits = Vec::new();
        for job in self.each(json.get(holder, "jobs")) {
            let named = ["job", "deployment", "template"];
            let key = named.iter().find_map(|name| self.said(job, name));
            let card = self.azure_job(job, stage, key.unwrap_or_default());
            cards.push(card);
            waits.push((card, self.each(json.get(job, "dependsOn"))));
        }
        for (card, needs) in waits {
            for need in needs {
                let key = format!("{stage}/{}", json.said(need));
                if let Some(&from) = self.by.get(&key) {
                    self.join(from, card, "dependsOn");
                }
            }
        }
        cards
    }

    fn azure_job(&mut self, job: Id, stage: &str, key: String) -> usize {
        let json = self.json;
        let name = self.said(job, "displayName").filter(|_| job != ROOT);
        let card = self.add(
            &format!("{stage}/{key}"),
            "job",
            name.unwrap_or(key),
            if job == ROOT { ROOT + 1 } else { job },
        );
        self.map.nodes[card].detail = stage.to_string();
        if let Some(pool) = json.get(job, "pool") {
            let image = self.said(pool, "vmImage").or(self.said(pool, "name"));
            let image = image.unwrap_or_else(|| self.short(pool));
            self.line(card, "pool", &image, pool);
        }
        for step in self.each(json.get(job, "steps")) {
            let of = ["displayName", "task", "script", "bash", "pwsh", "template"];
            let said = of.iter().find_map(|name| self.said(step, name));
            let said = said.unwrap_or_else(|| self.short(step));
            self.line(card, &said, "", step);
        }
        card
    }

    // -- Compose ---------------------------------------------------------------

    fn compose(&mut self) -> Option<()> {
        let json = self.json;
        let services = self.held(json.get(ROOT, "services")?);
        self.map.title = self.said(ROOT, "name").unwrap_or_default();
        for &service in &services {
            let key = self.key(service);
            let card = self.add(&key, "service", key.clone(), service);
            let detail = ["container_name", "command"];
            let detail = detail.iter().filter_map(|name| {
                Some(format!("{name}: {}", self.short(json.get(service, name)?)))
            });
            self.map.nodes[card].detail = detail.collect::<Vec<_>>().join("\n");
            if let Some(image) = json.get(service, "image") {
                self.line(card, "image", &json.said(image), image);
            }
            if let Some(build) = json.get(service, "build") {
                let from = self.said(build, "context");
                self.line(
                    card,
                    "build",
                    &from.unwrap_or_else(|| self.short(build)),
                    build,
                );
            }
            for port in self.each(json.get(service, "ports")) {
                let said = match json.kind(port).holds() {
                    true => [self.said(port, "published"), self.said(port, "target")]
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>()
                        .join(":"),
                    false => json.said(port).into_owned(),
                };
                self.line(card, "port", &said, port);
            }
            for (name, word) in [("env_file", "env_file"), ("profiles", "profile")] {
                for of in self.each(json.get(service, name)) {
                    self.line(card, word, &self.short(of), of);
                }
            }
        }
        // The volumes the file names, each a card that those it is given to
        // are joined to.
        for volume in json
            .get(ROOT, "volumes")
            .map_or(Vec::new(), |v| self.held(v))
        {
            let key = self.key(volume);
            self.add(&format!("\0volume/{key}"), "volume", key, volume);
        }
        for &service in &services {
            let from = self.by[&self.key(service)];
            for volume in self.each(json.get(service, "volumes")) {
                let (source, target) = match json.kind(volume).holds() {
                    true => (
                        self.said(volume, "source").unwrap_or_default(),
                        self.said(volume, "target").unwrap_or_default(),
                    ),
                    false => {
                        let said = json.said(volume).into_owned();
                        match said.split_once(':') {
                            Some((source, target)) => (source.into(), target.into()),
                            None => (String::new(), said),
                        }
                    }
                };
                match self.by.get(&format!("\0volume/{source}")) {
                    Some(&to) => {
                        self.join(from, to, "volume");
                        self.line(from, "volume", &format!("{source}:{target}"), volume);
                    }
                    None if source.is_empty() => self.line(from, "volume", &target, volume),
                    None => {
                        let said = format!("{source}:{target}");
                        self.line(from, "mount", &said, volume);
                    }
                }
            }
            let mut uses = Vec::new();
            for name in ["depends_on", "links"] {
                let Some(on) = json.get(service, name) else {
                    continue;
                };
                // A list of names, or what each is waited for to be.
                uses.extend(match json.kind(on) {
                    Kind::Record => self.held(on).iter().map(|&n| self.key(n)).collect(),
                    _ => self
                        .each(Some(on))
                        .iter()
                        .map(|&n| json.said(n).split(':').next().unwrap_or("").to_string())
                        .collect::<Vec<_>>(),
                });
            }
            let network = self.said(service, "network_mode");
            let of = network
                .as_deref()
                .and_then(|of| of.strip_prefix("service:"));
            uses.extend(of.map(str::to_string));
            for name in uses {
                if let Some(&to) = self.by.get(&name) {
                    self.join(from, to, "depends on");
                }
            }
        }
        self.trim();
        Some(())
    }
}

/// A version as it is read: a commit by its first letters, as git says it.
fn short_ref(at: &str) -> &str {
    let is_commit = at.len() == 40 && at.bytes().all(|b| b.is_ascii_hexdigit());
    match is_commit {
        true => &at[..7],
        false => at,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    fn drawn(path: &str, text: &str) -> ProjectMap {
        let path = Path::new(path);
        let json = Json::read(path, Arc::new(text.to_string())).expect("yaml");
        map(flow_of(path).expect("a flow"), &json).expect("a map")
    }

    /// Each card with its lines, then each arrow.
    fn said(map: &ProjectMap) -> String {
        let mut out = String::new();
        for node in &map.nodes {
            out.push_str(&format!("{} {}:{}\n", node.kind, node.label, node.line));
            for field in &node.fields {
                let line = format!("  {} = {}", field.name, field.ty);
                out.push_str(line.trim_end_matches(" = "));
                out.push('\n');
            }
        }
        for edge in &map.edges {
            let name = |n: usize| &map.nodes[n].label;
            out.push_str(&format!("{} -> {}\n", name(edge.from), name(edge.to)));
        }
        out
    }

    #[test]
    fn a_flow_is_told_by_its_place() {
        for (path, flow) in [
            (".github/workflows/ci.yml", Some(Flow::Actions)),
            ("a/.forgejo/workflows/ci.yaml", Some(Flow::Actions)),
            ("workflows/ci.yml", None),
            (".gitlab-ci.yml", Some(Flow::GitLab)),
            (".circleci/config.yml", Some(Flow::Circle)),
            ("config.yml", None),
            ("azure-pipelines.yml", Some(Flow::Azure)),
            ("docker-compose.yml", Some(Flow::Compose)),
            ("compose.prod.yaml", Some(Flow::Compose)),
            ("composer.yaml", None),
            ("compose.rs", None),
        ] {
            assert_eq!(flow_of(Path::new(path)), flow, "{path}");
        }
    }

    #[test]
    fn a_workflows_jobs_wait_for_each_other() {
        let map = drawn(
            ".github/workflows/ci.yml",
            "\
name: CI
on:
  push:
    branches: [main, dev]
  schedule:
    - cron: '0 3 * * *'
  workflow_dispatch:
jobs:
  test:
    name: Test
    runs-on: ${{ matrix.os }}
    strategy:
      matrix:
        os: [ubuntu-latest, macos-latest]
    steps:
      - uses: actions/checkout@v4
      - name: Run
        run: cargo test
      - run: |
          echo a
          echo b
  ship:
    needs: [test]
    uses: ./.github/workflows/ship.yml
",
        );
        assert_eq!(map.title, "CI");
        assert_eq!(
            said(&map),
            "\
trigger on:2
  push = main, dev
  schedule = 0 3 * * *
  workflow_dispatch
job Test:9
  runs-on = ${{ matrix.os }}
  os = ubuntu-latest, macos-latest
  actions/checkout = v4
  Run
  echo a
job ship:22
  uses = ./.github/workflows/ship.yml
on -> Test
Test -> ship
"
        );
        assert_eq!(map.nodes[1].fields[3].line, 17);
    }

    #[test]
    fn gitlabs_stages_run_one_after_another() {
        let map = drawn(
            ".gitlab-ci.yml",
            "\
stages: [build, test, deploy]
.base:
  image: rust:1
variables: {A: b}
compile:
  extends: .base
  stage: build
  script: [cargo build]
unit:
  script: cargo test
lint:
  stage: test
  needs: []
  script: cargo clippy
ship:
  stage: deploy
  needs: [{job: unit}]
  script: ./ship
tell:
  stage: deploy
  script: ./tell
",
        );
        assert_eq!(
            said(&map),
            "\
job compile:5
  stage = build
  image = rust:1
  cargo build
job unit:9
  stage = test
  cargo test
job lint:11
  stage = test
  cargo clippy
job ship:15
  stage = deploy
  ./ship
job tell:19
  stage = deploy
  ./tell
compile -> unit
unit -> ship
unit -> tell
lint -> tell
"
        );
    }

    #[test]
    fn circle_and_azure_are_read() {
        let circle = drawn(
            ".circleci/config.yml",
            "\
jobs:
  build:
    docker: [{image: cimg/rust:1}]
    steps: [checkout, {run: cargo build}, {run: {name: Test, command: cargo test}}]
workflows:
  main:
    jobs:
      - build
      - hold: {type: approval, requires: [build]}
",
        );
        assert_eq!(
            said(&circle),
            "\
job build:2
  docker = cimg/rust:1
  checkout
  cargo build
  Test
job hold:9
  approval
build -> hold
"
        );
        let azure = drawn(
            "azure-pipelines.yml",
            "\
stages:
  - stage: Build
    jobs:
      - job: A
        pool: {vmImage: ubuntu-latest}
        steps: [{script: make}]
      - job: B
        dependsOn: A
  - stage: Ship
    jobs: [{deployment: C}]
",
        );
        assert_eq!(
            said(&azure),
            "\
job A:4
  pool = ubuntu-latest
  make
job B:7
job C:10
A -> B
B -> C
"
        );
    }

    #[test]
    fn services_are_joined_to_what_they_depend_on() {
        let map = drawn(
            "docker-compose.yml",
            "\
services:
  web:
    build: {context: ./web}
    ports: ['8080:80', {published: 9000, target: 90}]
    depends_on:
      db: {condition: service_healthy}
    volumes: ['./src:/src', /tmp]
    env_file: .env
  db:
    image: postgres:16
    volumes: ['data:/var/lib/postgresql']
  job:
    image: web
    depends_on: [db, web, gone]
volumes:
  data:
",
        );
        assert_eq!(
            said(&map),
            "\
service web:2
  build = ./web
  port = 8080:80
  port = 9000:90
  env_file = .env
  mount = ./src:/src
  volume = /tmp
service db:9
  image = postgres:16
  volume = data:/var/lib/postgresql
service job:12
  image = web
volume data:16
web -> db
db -> data
job -> db
job -> web
"
        );
    }

    #[test]
    fn what_says_nothing_of_it_is_no_flow() {
        let path = Path::new(".github/workflows/ci.yml");
        let json = Json::read(path, Arc::new("name: x\non: push\n".into())).unwrap();
        assert!(map(Flow::Actions, &json).is_none());
        assert!(map(Flow::Compose, &json).is_none());
        assert!(map(Flow::GitLab, &json).is_none());
    }
}
