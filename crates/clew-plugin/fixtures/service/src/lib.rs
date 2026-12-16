//! Clew's test plugin that connects to a service and needs nothing else.

use clew_plugin_sdk::net::{self, Failure, Request};
use clew_plugin_sdk::{Invocation, Item, Outcome, Plugin, View};

struct Service;

/// The request `line` writes: `api get /v1/projects limit=1`, or
/// `api post /v1/query {"query":1}`.
fn request(line: &str) -> Option<Request> {
    let mut words = line.splitn(4, ' ');
    let (connection, kind, path) = (words.next()?, words.next()?, words.next()?);
    let rest = words.next();
    Some(match kind {
        "post" => Request::post(connection, path, rest.unwrap_or("{}")),
        _ => {
            let request = Request::get(connection, path);
            match rest.and_then(|pair| pair.split_once('=')) {
                Some((name, value)) => request.query(name, value),
                None => request,
            }
        }
    })
}

impl Plugin for Service {
    fn run(command: &str, context: Invocation) -> Result<Outcome, String> {
        match command {
            // Sends the requests its input writes, a line each, and lists
            // the answers.
            "ask" => {
                let input = context.input.unwrap_or_default();
                let answers = net::send_all(input.lines().filter_map(request).collect());
                let items = answers.into_iter().map(|answer| match answer {
                    Ok(answer) => Item::new(answer.body).tag(answer.status.to_string()),
                    Err(Failure::NotConnected) => Item::new("not connected"),
                    Err(Failure::NotAllowed(why)) => Item::new(why).tag("not allowed"),
                    Err(Failure::Unreachable(why)) => Item::new(why).tag("unreachable"),
                });
                Ok(Outcome::Show(View::new("Answers").items(items.collect())))
            }
            "connect" => {
                net::connect("api");
                // Nothing more than that, as a page's row for it does.
                if context.input.as_deref() == Some("quietly") {
                    return Ok(Outcome::Nothing);
                }
                Ok(Outcome::Say(match net::connected("api") {
                    true => "connected".into(),
                    false => "not connected".into(),
                }))
            }
            // Where a service it connects to is.
            "where" => {
                let at = net::address(&context.input.unwrap_or_default());
                Ok(Outcome::Say(at.unwrap_or_else(|| "nowhere".into())))
            }
            _ => Err(format!("no command {command}")),
        }
    }
}

clew_plugin_sdk::export!(Service);
