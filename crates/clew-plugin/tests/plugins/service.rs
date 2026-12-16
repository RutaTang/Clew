//! A plugin that connects to a service (`fixtures/service`): what of what
//! it asks is sent, and what it is told of the rest.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use clew_plugin::manifest::Connection;
use clew_plugin::runtime::{
    BlameLine, Block, Commit, Hit, Host, Invocation, Level, Limits, Loaded, MAX_RESPONSE_BYTES,
    NetFailure, Outcome, ProjectInfo, Query, Request, Response, Runtime, Symbol,
};
use clew_rules::plugin::{GIT, NET, READ};

/// A host that sends to a service which answers each request with what it
/// was sent.
#[derive(Default)]
struct Online {
    /// The user gave a token.
    token: bool,
    sent: Mutex<Vec<String>>,
    /// Asks that the user be shown where to connect.
    shown: Mutex<Vec<String>>,
    /// How long the service takes, and how many requests waited at once.
    takes: Duration,
    waiting: AtomicUsize,
    most: AtomicUsize,
    /// The answer's length; what was sent, with none.
    long: Option<usize>,
    /// The user asks the run to stop then.
    stop_at: Option<Instant>,
}

impl Host for Online {
    fn info(&self) -> ProjectInfo {
        ProjectInfo {
            name: "demo".into(),
            files: 0,
            partial: false,
            remote: false,
        }
    }
    fn files(&self) -> Vec<String> {
        Vec::new()
    }
    fn read(&self, path: &str) -> Result<String, String> {
        Err(format!("no file {path}"))
    }
    fn outline(&self, _path: &str) -> Result<Vec<Symbol>, String> {
        Ok(Vec::new())
    }
    fn search(&self, _query: &Query) -> Result<Vec<Hit>, String> {
        Ok(Vec::new())
    }
    fn git_log(&self, _path: Option<&str>, _limit: u32) -> Result<Vec<Commit>, String> {
        Ok(Vec::new())
    }
    fn git_blame(&self, _path: &str) -> Result<Vec<BlameLine>, String> {
        Ok(Vec::new())
    }
    fn send(&self, connection: &Connection, request: &Request) -> Result<Response, NetFailure> {
        if !self.token {
            return Err(NetFailure::NotConnected);
        }
        let now = self.waiting.fetch_add(1, Ordering::SeqCst) + 1;
        self.most.fetch_max(now, Ordering::SeqCst);
        std::thread::sleep(self.takes);
        self.waiting.fetch_sub(1, Ordering::SeqCst);
        let said = format!(
            "{}{} {:?} {}",
            connection.address,
            request.path,
            request.query,
            request.body.as_deref().unwrap_or("-")
        );
        self.sent.lock().unwrap().push(said.clone());
        Ok(Response {
            status: 200,
            body: self.long.map_or(said, |n| "x".repeat(n)),
        })
    }
    fn connected(&self, _connection: &Connection) -> bool {
        self.token
    }
    fn connect(&self, connection: &Connection) {
        self.shown.lock().unwrap().push(connection.id.clone());
    }
    fn log(&self, _level: Level, _message: &str) {}
    fn stop_asked(&self) -> bool {
        self.stop_at.is_some_and(|at| Instant::now() >= at)
    }
}

fn bytes() -> (Vec<u8>, clew_plugin::Inspected) {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/service.wasm");
    let bytes = std::fs::read(path).unwrap();
    let inspected = clew_plugin::inspect(&bytes).unwrap();
    (bytes, inspected)
}

fn installed() -> Loaded {
    let (bytes, inspected) = bytes();
    let runtime = Runtime::new(None).unwrap();
    runtime.load(&bytes, &inspected, NET).unwrap()
}

fn online() -> Online {
    Online {
        token: true,
        ..Online::default()
    }
}

fn run(
    plugin: &Loaded,
    host: &Arc<Online>,
    command: &str,
    input: &str,
) -> Result<Outcome, clew_plugin::runtime::Failure> {
    let context = Invocation {
        file: None,
        line: None,
        selection: None,
        input: Some(input.into()),
    };
    plugin.run(host.clone(), command, &context, Limits::COMMAND)
}

/// What the plugin was told of each of `lines`' requests: its label, and
/// what it says.
fn ask(plugin: &Loaded, host: &Arc<Online>, lines: &str) -> Vec<(String, String)> {
    let Outcome::Show(view) = run(plugin, host, "ask", lines).unwrap() else {
        panic!("a view was expected");
    };
    let Some(Block::Items(items)) = view.blocks.into_iter().next() else {
        return Vec::new();
    };
    items
        .into_iter()
        .map(|item| (item.tag.unwrap_or_default(), item.title))
        .collect()
}

#[test]
fn the_network_is_a_permission_of_its_own() {
    let (bytes, inspected) = bytes();
    assert_eq!(inspected.needs, NET);
    assert_eq!(inspected.permissions(), ["network"]);
    let runtime = Runtime::new(None).unwrap();
    let refused = runtime.load(&bytes, &inspected, READ | GIT);
    let refused = refused.err().unwrap();
    assert!(refused.contains("network"), "{refused}");
    assert!(runtime.load(&bytes, &inspected, NET).is_ok());
}

#[test]
fn what_a_connection_lists_is_sent_and_nothing_else_is() {
    let host = Arc::new(online());
    let said = ask(
        &installed(),
        &host,
        "api get /v1/projects limit=1 & 2\n\
         api get /v1/projects/abc/keys\n\
         api post /v1/projects/abc/query {\"query\": 1}\n\
         api post /v1/projects {}\n\
         api get /v1/projects/abc/query\n\
         api get /v1/projects/../health\n\
         api get https://evil.example.com/v1/projects\n\
         other get /v1/projects",
    );
    let labels: Vec<&str> = said.iter().map(|(tag, _)| tag.as_str()).collect();
    let no = "not allowed";
    assert_eq!(labels, ["200", no, "200", no, no, no, no, no]);
    assert_eq!(
        said[0].1,
        "https://api.example.com/v1/projects [(\"limit\", \"1 & 2\")] -"
    );
    assert_eq!(
        said[2].1,
        "https://api.example.com/v1/projects/abc/query [] {\"query\": 1}"
    );
    assert!(said[7].1.contains("\"other\""), "{}", said[7].1);
    assert_eq!(host.sent.lock().unwrap().len(), 2, "only those were sent");
}

/// Answers come side by side, six requests at a time, each in its
/// request's place.
#[test]
fn requests_are_sent_side_by_side() {
    let host = Arc::new(Online {
        takes: Duration::from_millis(60),
        ..online()
    });
    let lines: Vec<String> = (0..18)
        .map(|n| format!("api get /v1/projects/p{n}/health"))
        .collect();
    let said = ask(&installed(), &host, &lines.join("\n"));
    assert_eq!(said.len(), 18);
    for (n, (tag, what)) in said.iter().enumerate() {
        assert_eq!(tag, "200");
        assert!(what.contains(&format!("/p{n}/")), "{n}: {what}");
    }
    let most = host.most.load(Ordering::SeqCst);
    assert!((2..=6).contains(&most), "{most} at once");
}

#[test]
fn a_run_sends_and_is_sent_only_so_much() {
    let host = Arc::new(online());
    let plugin = installed();
    let said = ask(&plugin, &host, &"api get /v1/projects\n".repeat(103));
    let sent = said.iter().filter(|(tag, _)| tag == "200").count();
    assert_eq!((said.len(), sent), (103, 100));
    assert!(said[102].1.contains("100 requests"), "{}", said[102].1);
    // The next run starts anew.
    assert_eq!(ask(&plugin, &host, "api get /v1/projects")[0].0, "200");

    // Past 64 MB in answers, no more is asked for.
    let host = Arc::new(Online {
        long: Some(MAX_RESPONSE_BYTES as usize),
        ..online()
    });
    let lines = "api get /v1/projects\n".repeat(60);
    let _ = run(&plugin, &host, "ask", &lines);
    let sent = host.sent.lock().unwrap().len();
    assert!((17..=23).contains(&sent), "{sent} were sent");
}

/// Without the user's token nothing is sent, and a plugin only tried is
/// not given the installed one's.
#[test]
fn nothing_is_sent_that_the_user_did_not_connect() {
    let host = Arc::new(Online::default());
    let one = "api get /v1/projects";
    assert_eq!(ask(&installed(), &host, one)[0].1, "not connected");

    let host = Arc::new(online());
    let (bytes, inspected) = bytes();
    let runtime = Runtime::new(None).unwrap();
    let tried = runtime.load_trial(&bytes, &inspected, NET).unwrap();
    assert_eq!(ask(&tried, &host, one)[0].1, "not connected");
    let said = run(&tried, &host, "connect", "").unwrap();
    assert_eq!(said, Outcome::Say("not connected".into()));
    assert!(host.sent.lock().unwrap().is_empty());
    assert!(host.shown.lock().unwrap().is_empty());

    let said = run(&installed(), &host, "connect", "").unwrap();
    assert_eq!(said, Outcome::Say("connected".into()));
    assert_eq!(*host.shown.lock().unwrap(), ["api"]);
}

/// A run the user stops sends nothing more.
#[test]
fn a_stopped_run_sends_no_more() {
    let plugin = installed();
    let lines = "api get /v1/projects\n".repeat(100);
    let host = Arc::new(Online {
        takes: Duration::from_millis(100),
        stop_at: Some(Instant::now() + Duration::from_millis(250)),
        ..online()
    });
    let stopped = run(&plugin, &host, "ask", &lines).unwrap_err();
    assert!(stopped.to_string().contains("stopped"), "{stopped}");
    let sent = host.sent.lock().unwrap().len();
    assert!(sent < 60, "{sent} were sent");
}
