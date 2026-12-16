//! Clew's test plugin (crates/clew-plugin/tests/runtime.rs): every kind of
//! answer a command can give, and every way a call can fail.

use clew_plugin_sdk::{
    host, project, settings, Action, Cell, Chart, Diagram, DiagramCard, Graph, Invocation, Item,
    Level, Location, Outcome, Plugin, Row, Stat, Table, TreeRow, View,
};

struct Views;

/// How many times a table was opened, kept in the plugin's store: what the
/// sidebar's view says of it changes when a row of it is pressed.
fn opened() -> u32 {
    host::load("opened")
        .and_then(|b| String::from_utf8(b).ok())
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}

/// Two functions and the table both use, with a line and a card that
/// cannot be drawn.
fn diagram() -> Diagram {
    let mut diagram = Diagram::new();
    let functions = diagram.group("Functions", "cloud", 0);
    let tables = diagram.group("Tables", "table", 3);
    let send = diagram.card(DiagramCard::new(functions, "send").at("send.ts", 2));
    diagram.card(DiagramCard::new(7, "of no group"));
    let pay = diagram.card(DiagramCard::new(functions, "pay").at("../pay.ts", 1));
    let open = Action::new("say").input("invoices");
    let invoices = DiagramCard::new(tables, "invoices").tag("Anyone", "globe").action(open);
    let invoices = diagram.card(invoices);
    diagram.line(send, invoices, "Read");
    diagram.line(pay, invoices, "Insert");
    diagram.line(pay, invoices, "said twice");
    diagram.line(pay, 9, "to nothing");
    diagram.about(invoices);
    diagram
}

impl Plugin for Views {
    fn run(command: &str, context: Invocation) -> Result<Outcome, String> {
        match command {
            "all-blocks" => Ok(Outcome::Show(
                View::new("Every block")
                    .heading("A heading")
                    .text("Some *Markdown*.")
                    .notice(Level::Warning, "A notice")
                    .items(vec![
                        Item::new("An item").icon("table").detail("its detail").at("src/lib.rs", 3).tag("tag").tag_icon("globe"),
                        Item::new("Outside").icon("no-such").level(Level::Warning).at("../secret", 1),
                    ])
                    .tree(vec![TreeRow::new(0, "root"), TreeRow::new(1, "child").at("a.rs", 2)])
                    .table(
                        Table::new(["Name", "Count"])
                            .row(Row::new(["a", "1"]).at("b.rs", 1))
                            .row(Row::new([
                                Cell::new("b").level(Level::Error),
                                Cell::new("None").icon_only("minus"),
                            ]))
                            .row(Row::new([
                                Cell::new("c").tag(),
                                // No icon of Clew's: its words are shown.
                                Cell::new("2").quiet().icon("no-such"),
                            ])),
                    )
                    .facts([("Files", "3")])
                    .code(Some("rust"), "fn main() {}")
                    .chart(Chart::new("Requests", "3 in all").bar("13:00", 1.0).bar("14:00", 2.0))
                    .diagram(diagram())
                    .stats([
                        Stat::new("12", "Tables").icon("table").action(Action::new("say").input("12")),
                        Stat::new("Down", "Storage").icon("no-such").level(Level::Error),
                    ]),
            )),
            "open" => Ok(Outcome::Open(Location::new("src/main.rs", 7))),
            "say" => Ok(Outcome::Say("Said\nin two lines".into())),
            // Not listed: what its settings are set to, and one it has not.
            "settings" => Ok(Outcome::Say(format!(
                "{}{} rows of {:?} by {}{}",
                if settings::on("greet") { "hello, " } else { "" },
                settings::number("limit"),
                settings::text("owner"),
                settings::text("order"),
                settings::text("no-such"),
            ))),
            "refuse" => Err("I will not".into()),
            "read" => {
                let path = context.file.ok_or("no file is open")?;
                let text = project::read(&path)?;
                host::info(&format!("read {path}"));
                Ok(Outcome::Say(format!(
                    "{} has {} lines, {} files in {}",
                    path,
                    text.lines().count(),
                    project::files().len(),
                    project::info().name
                )))
            }
            "escape" => project::read("../outside.txt").map(Outcome::Say),
            "store" => {
                let runs = host::load("runs")
                    .and_then(|b| String::from_utf8(b).ok())
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(0)
                    + 1;
                host::save("runs", runs.to_string().as_bytes())?;
                Ok(Outcome::Say(format!("run {runs}")))
            }
            "spin" => {
                let mut n: u64 = 0;
                loop {
                    n = n.wrapping_add(context.line.unwrap_or(1) as u64);
                    if n == u64::MAX {
                        return Ok(Outcome::Nothing);
                    }
                }
            }
            // Sleeps in the host, where the deadline does not reach.
            "sleep" => {
                std::thread::sleep(std::time::Duration::from_secs(3600));
                Ok(Outcome::Say("woke up".into()))
            }
            // A short sleep is slept whole.
            "nap" => {
                let started = std::time::Instant::now();
                std::thread::sleep(std::time::Duration::from_millis(50));
                Ok(Outcome::Say(format!("{}", started.elapsed().as_millis() >= 50)))
            }
            "hog" => {
                let mut kept: Vec<Vec<u8>> = Vec::new();
                loop {
                    kept.push(vec![1u8; 16 * 1024 * 1024]);
                    if kept.len() == usize::MAX {
                        return Ok(Outcome::Nothing);
                    }
                }
            }
            "panic" => {
                let words: Vec<&str> = Vec::new();
                Ok(Outcome::Say(words[context.line.unwrap_or(3) as usize].to_string()))
            }
            "chatter" => {
                for i in 0..20_000 {
                    println!("line {i} of a plugin that prints too much");
                }
                eprintln!("done printing");
                Ok(Outcome::Nothing)
            }
            // Run by a row of the sidebar's view, or of a table's page:
            // not listed in plugin.toml, and given the table's name.
            "table" => {
                let name = context.input.ok_or("no table was named")?;
                host::save("opened", (opened() + 1).to_string().as_bytes())?;
                let row = |id: &str, who: &str| {
                    Row::new([id, who]).action(Action::new("row").input(format!("{name}/{id}")))
                };
                Ok(Outcome::Show(
                    View::new(format!("Table {name}"))
                        .facts([("Rows", "2")])
                        .table(
                            Table::new(["id", "name"])
                                .row(row("1", "Ada"))
                                .row(row("2", "Grace")),
                        ),
                ))
            }
            "row" => {
                let which = context.input.ok_or("no row was named")?;
                let table = which.split('/').next().unwrap_or_default().to_string();
                Ok(Outcome::Show(
                    View::new(format!("Row {which}"))
                        .facts([("Row", which.as_str())])
                        .items(vec![
                            Item::new(format!("Back to {table}"))
                                .action(Action::new("table").input(table)),
                            Item::new("Say it").action(Action::new("say")),
                            Item::new("Open the code").action(Action::new("open")),
                            Item::new("Fail").action(Action::new("panic")),
                        ]),
                ))
            }
            other => Err(format!("no command {other}")),
        }
    }

    fn view(view: &str, context: Invocation) -> Result<View, String> {
        match view {
            "tables" => Ok(View::new("Tables")
                .facts([
                    ("Opened", opened().to_string()),
                    ("Most", settings::number("limit").to_string()),
                ])
                .tree(vec![
                    TreeRow::new(0, "public"),
                    TreeRow::new(1, "users")
                        .tag("2")
                        .action(Action::new("table").input("users")),
                    TreeRow::new(1, "orders")
                        .detail("placed by users")
                        .action(Action::new("table").input("orders")),
                    // A row that opens a place, as any page's does.
                    TreeRow::new(1, "schema").at("src/lib.rs", 3),
                    // Its action names no command: left out, the row stays.
                    TreeRow::new(1, "plain").action(Action::new("Not A Command")),
                ])
                .items(vec![Item::new(match &context.file {
                    Some(file) => format!("Reading {file}"),
                    None => "Reading nothing".into(),
                })])),
            "nothing" => Err("No Tables".into()),
            "broken" => {
                let words: Vec<&str> = Vec::new();
                Ok(View::new(words[context.line.unwrap_or(3) as usize]))
            }
            other => Err(format!("no view {other}")),
        }
    }

    fn graph(graph: &str) -> Result<Graph, String> {
        if graph != "pair" {
            return Err(format!("no graph {graph}"));
        }
        let mut g = Graph::new();
        let a = g.node_at("module", "a", "a.rs", 1);
        let b = g.node("module", "b");
        g.edge(a, b, "uses");
        g.edge(b, 9, "dangling");
        Ok(g)
    }
}

clew_plugin_sdk::export!(Views);
