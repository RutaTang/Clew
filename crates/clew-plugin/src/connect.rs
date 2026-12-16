//! Requests to the services plugins connect to, sent with the token the
//! user gave for each ([`crate::tokens`]).
//!
//! A token is sent to its service's address — for a server of the user's
//! own, the one they gave with it — and nowhere else — a redirect
//! is not followed — and only for what the plugin's `plugin.toml`, as the
//! user approved it, lists ([`Connection::allows`], which the runtime asks
//! before it hands a request on). The plugin is told whether there is one,
//! never what it is.

use std::path::Path;
use std::time::Duration;

use clew_core::net;
use serde::de::IgnoredAny;

use crate::manifest::Connection;
use crate::runtime::{MAX_RESPONSE_BYTES, NetFailure, Request, Response};
use crate::tokens::{self, Given};

/// How long one request may take, however long the run has left.
pub const REQUEST_DEADLINE: Duration = Duration::from_secs(30);

/// What an answer says in place of the token, where a service sends back
/// what it was sent.
const HIDDEN: &str = "[token]";

/// Why a token was not kept, in words the app can say in the reader's
/// language.
pub const NOT_A_TOKEN: &str = "that is not a token";
/// Likewise of an address: it is none, or one a token is not sent to, for
/// anyone on the way there could read it.
pub const NOT_AN_ADDRESS: &str = "that is not an address";
pub const NOT_SAFE: &str = "only https:// is safe on the internet";
/// Something answers there, and not the service.
pub const NOT_THERE: &str = "the service is not at that address";

/// Why a service was not connected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotConnected {
    /// It does not take the token.
    Refused,
    /// It could not be asked, or what was given is no token, or it could
    /// not be kept: why.
    Failed(String),
    /// It answered this status, which says neither.
    Answered(u16),
}

/// Connect `plugin` to `connection` with `token`: kept once the service has
/// taken it, where there is something to ask that shows it
/// ([`Connection::probe`]). `address` is where a server of the user's own
/// is, as they typed it. Blocking.
pub fn connect(
    data: &Path,
    plugin: &str,
    connection: &Connection,
    address: &str,
    token: &str,
) -> Result<(), NotConnected> {
    let failed = |why: &str| Err(NotConnected::Failed(why.into()));
    let address = match connection.is_own() {
        false => connection.address.clone(),
        true => match net::own_address(address) {
            Ok(address) => address,
            Err(net::NotOwn::NotOne) => return failed(NOT_AN_ADDRESS),
            Err(net::NotOwn::Open) => return failed(NOT_SAFE),
        },
    };
    let token = token.trim();
    if !tokens::is_token(token) {
        return failed(NOT_A_TOKEN);
    }
    let given = Given {
        address,
        token: token.to_string(),
    };
    if let Some(path) = connection.probe() {
        let request = Request {
            connection: connection.id.clone(),
            path: path.to_string(),
            query: Vec::new(),
            body: None,
        };
        let answer = ask(connection, &request, &given, REQUEST_DEADLINE, &|| false)
            .map_err(NotConnected::Failed)?;
        let own = connection.is_own();
        match answer.status {
            // Where its user says it is there may be any page instead.
            200..=299 if own && serde_json::from_str::<IgnoredAny>(&answer.body).is_err() => {
                return failed(NOT_THERE);
            }
            200..=299 => {}
            404 if own => return failed(NOT_THERE),
            // Who it is, is not known. What it may not do (403) is for the
            // plugin to say of what it shows: a token for one project may
            // not list them all.
            401 => return Err(NotConnected::Refused),
            // To a server of the user's own there are no such tokens: it is
            // a key of it, but not the one that is asked for.
            403 if own => return Err(NotConnected::Refused),
            403 => {}
            status => return Err(NotConnected::Answered(status)),
        }
    }
    tokens::keep(data, plugin, connection, given).map_err(NotConnected::Failed)
}

/// Send `request`, which `connection` allows, with the token `plugin` was
/// given for it: in `within` at most, and given up as `cancelled` says so.
pub fn send(
    data: &Path,
    plugin: &str,
    connection: &Connection,
    request: &Request,
    within: Duration,
    cancelled: &dyn Fn() -> bool,
) -> Result<Response, NetFailure> {
    let given = tokens::token(data, plugin, connection).ok_or(NetFailure::NotConnected)?;
    let within = within.min(REQUEST_DEADLINE);
    ask(connection, request, &given, within, cancelled).map_err(NetFailure::Unreachable)
}

/// [`send`], with the token `given`. The answer is text with the token
/// nowhere in it.
fn ask(
    connection: &Connection,
    request: &Request,
    given: &Given,
    within: Duration,
    cancelled: &dyn Fn() -> bool,
) -> Result<Response, String> {
    let token = given.token.as_str();
    let url = net::address_of(&served_at(&given.address), &request.path, &request.query)?;
    let bearer = format!("Bearer {token}");
    let mut headers = vec![
        ("authorization", bearer.as_str()),
        ("accept", "application/json"),
    ];
    if !connection.header.is_empty() {
        headers.push((&connection.header, token));
    }
    let limits = net::Limits {
        max_bytes: MAX_RESPONSE_BYTES,
        deadline: within,
    };
    let reply = net::ask(&url, &headers, request.body.as_deref(), limits, cancelled)
        .map_err(|why| why.replace(token, HIDDEN))?;
    let body = String::from_utf8_lossy(&reply.body);
    Ok(Response {
        status: reply.status,
        body: match body.contains(token) {
            true => body.replace(token, HIDDEN),
            false => body.into_owned(),
        },
    })
}

/// Where the service of `address` is: there, or, in a test that serves it,
/// where that does.
fn served_at(address: &str) -> String {
    #[cfg(debug_assertions)]
    if let Some(at) = served::at(address) {
        return at;
    }
    address.to_string()
}

/// Services served on this computer for a test, by the addresses they are
/// in place of. Not in the Clew that is released: there a token goes to its
/// address and nowhere else.
#[cfg(debug_assertions)]
pub mod served {
    use std::collections::HashMap;
    use std::sync::{LazyLock, Mutex, PoisonError};

    static SERVED: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);

    /// Serve `address` at `here` (`http://127.0.0.1:…`) from now on. Each
    /// test has an address of its own.
    pub fn serve(address: &str, here: &str) {
        let mut served = SERVED.lock().unwrap_or_else(PoisonError::into_inner);
        served.insert(address.to_string(), here.to_string());
    }

    pub(super) fn at(address: &str) -> Option<String> {
        let served = SERVED.lock().unwrap_or_else(PoisonError::into_inner);
        served.get(address).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clew_core::testutil::{TempDir, read_http};
    use std::io::Write;

    /// The service of `host`, a name no other test has.
    fn service(host: &str) -> Connection {
        Connection {
            id: "api".into(),
            title: "Service".into(),
            address: format!("https://{host}"),
            get: vec!["/v1/projects".into(), "/v1/projects/*/health".into()],
            post: vec!["/v1/query".into()],
            token: "https://example.com/tokens".into(),
            header: String::new(),
            description: String::new(),
            translations: Default::default(),
        }
    }

    /// Serve `connection` here: an answer for each request, of the status
    /// and body `answer` gives for it (its head and its body).
    fn serve(
        connection: &Connection,
        times: usize,
        answer: impl Fn(&str, &str) -> (u16, String) + Send + 'static,
    ) -> std::sync::mpsc::Receiver<String> {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let here = format!("http://{}", listener.local_addr().unwrap());
        served::serve(&connection.address, &here);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for _ in 0..times {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let request = read_http(&mut stream);
                let (status, body) = answer(&request.head, &request.body);
                let _ = stream.write_all(
                    format!(
                        "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                );
                let _ = tx.send(request.head);
            }
        });
        rx
    }

    fn get(path: &str) -> Request {
        Request {
            connection: "api".into(),
            path: path.into(),
            query: vec![("q".into(), "a b&c".into())],
            body: None,
        }
    }

    const WITHIN: Duration = Duration::from_secs(20);

    /// A token the service takes is kept, and goes with each request to it;
    /// what it answers is given as it is, but for the token.
    #[test]
    fn a_token_taken_is_kept_and_sent() {
        let data = TempDir::new("connect-kept");
        let c = service("kept.example.com");
        let asked = serve(&c, 3, |head, body| match head.starts_with("POST") {
            true => (201, format!("{{\"got\":{body}}}")),
            false => (200, "you sent Bearer sbp_123".into()),
        });
        let unsent = send(
            data.path(),
            "live",
            &c,
            &get("/v1/projects"),
            WITHIN,
            &|| false,
        );
        assert!(matches!(unsent, Err(NetFailure::NotConnected)));

        connect(data.path(), "live", &c, "", "  sbp_123\n").unwrap();
        let probe = asked.recv().unwrap().to_lowercase();
        assert!(probe.starts_with("get /v1/projects "), "{probe}");
        assert!(probe.contains("authorization: bearer sbp_123"), "{probe}");
        assert!(tokens::connected(data.path(), "live", &c));

        let health = get("/v1/projects/abc/health");
        let answer = send(data.path(), "live", &c, &health, WITHIN, &|| false).unwrap();
        assert_eq!(
            (answer.status, answer.body.as_str()),
            (200, "you sent Bearer [token]")
        );
        let head = asked.recv().unwrap();
        assert!(
            head.starts_with("GET /v1/projects/abc/health?q=a+b%26c "),
            "{head}"
        );

        let query = Request {
            query: Vec::new(),
            body: Some("{\"query\":\"select 1\"}".into()),
            ..get("/v1/query")
        };
        let answer = send(data.path(), "live", &c, &query, WITHIN, &|| false).unwrap();
        assert_eq!(answer.status, 201);
        assert_eq!(answer.body, "{\"got\":{\"query\":\"select 1\"}}");
    }

    /// One the service does not take is not kept, nor takes the place of
    /// the one it did; what is no token is not sent at all.
    #[test]
    fn a_token_not_taken_is_not_kept() {
        let data = TempDir::new("connect-refused");
        let c = service("refused.example.com");
        let answers = std::sync::atomic::AtomicUsize::new(0);
        let _asked = serve(&c, 4, move |_, _| {
            let nth = answers.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            ([401, 503, 403, 401][nth], String::new())
        });
        let connect = |token: &str| connect(data.path(), "live", &c, "", token);
        assert_eq!(connect("wrong"), Err(NotConnected::Refused));
        assert_eq!(connect("right"), Err(NotConnected::Answered(503)));
        assert!(!tokens::connected(data.path(), "live", &c));
        // It knows whose the token is, and does not let it list them all.
        connect("narrow").unwrap();
        assert_eq!(connect("another"), Err(NotConnected::Refused));
        let kept = tokens::token(data.path(), "live", &c).unwrap();
        assert_eq!(kept.token, "narrow");
        for none in ["", "  ", "two words", "a\r\nX-More: 1", "é"] {
            let why = NotConnected::Failed(NOT_A_TOKEN.into());
            assert_eq!(connect(none), Err(why), "{none:?}");
        }
    }

    /// A server of the user's own is asked at the address they gave, with
    /// the token in the header it looks for too; another plugin, and
    /// another connection of this one, have neither.
    #[test]
    fn a_server_of_ones_own_is_connected_where_it_is() {
        let data = TempDir::new("connect-own");
        let mut c = service("own.example.com");
        let asked = serve(&c, 6, |head, _| {
            let key = |key: &str| head.contains(&format!("\r\napikey: {key}"));
            match () {
                () if key("secret") => (200, "[]".into()),
                () if key("public") => (403, "{}".into()),
                () if key("page") => (200, "<!doctype html>".into()),
                () if key("other") => (404, "{}".into()),
                () => (401, "{}".into()),
            }
        });
        // The server this stands for, as it is typed.
        let at = std::mem::take(&mut c.address);
        c.header = "apikey".into();
        assert!(c.is_own());
        let connect = |at: &str, token: &str| connect(data.path(), "live", &c, at, token);
        let failed = |why: &str| Err(NotConnected::Failed(why.into()));
        assert_eq!(connect("", "secret"), failed(NOT_AN_ADDRESS));
        assert_eq!(
            connect("http://own.example.com", "secret"),
            failed(NOT_SAFE)
        );
        assert_eq!(connect(&at, " "), failed(NOT_A_TOKEN));
        assert_eq!(connect(&at, "wrong"), Err(NotConnected::Refused));
        assert_eq!(connect(&at, "public"), Err(NotConnected::Refused));
        assert_eq!(connect(&at, "page"), failed(NOT_THERE));
        assert_eq!(connect(&at, "other"), failed(NOT_THERE));
        assert!(!tokens::connected(data.path(), "live", &c));
        connect(&format!("{at}/project/default"), "secret").unwrap();
        assert_eq!(tokens::address(data.path(), "live", &c), Some(at));
        let answer = send(
            data.path(),
            "live",
            &c,
            &get("/v1/projects"),
            WITHIN,
            &|| false,
        );
        assert_eq!(answer.unwrap().status, 200);
        assert_eq!(asked.try_iter().count(), 6);
        assert!(!tokens::connected(data.path(), "other", &c));
        c.id = "more".into();
        assert!(!tokens::connected(data.path(), "live", &c));
    }
}
