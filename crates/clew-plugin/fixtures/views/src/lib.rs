//! Clew's test plugin (crates/clew-plugin/tests/runtime.rs): every kind of
//! answer a command can give, and every way a call can fail.

use clew_plugin_sdk::{
    host, project, settings, Action, Board, Cell, Chart, Choice, Diagram, DiagramCard, Empty, Fact,
    Figure, Graph, Ink, Invocation, Item, Kept, Level, Location, Outcome, Pane, Panel, PanelColumn,
    PanelRow, Plot, Plugin, Profile, Range, Row, Series, Shape, Stat, Table, Tile, Tiles, Tool,
    TreeRow, View,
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

/// The runs counted, as the plugin's third version keeps them: the number
/// alone in its first, as "store" saves it; "2 runs" in its second; and
/// "runs: 2" in this one.
const RUNS: Kept = Kept {
    key: "runs",
    steps: &[
        |number| Ok([&number[..], b" runs"].concat()),
        |words| {
            let words = String::from_utf8(words).map_err(|e| e.to_string())?;
            let number = words.strip_suffix(" runs").ok_or("no runs in it")?;
            Ok(format!("runs: {number}").into_bytes())
        },
    ],
};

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

/// A page of panels: each of the blocks for numbers, and every way to build
/// one.
fn board() -> View {
    let day = |title: &str, chosen| {
        Choice::new(title, Action::new("board").input(title)).chosen(chosen)
    };
    let nan = f64::NAN;
    let price = Plot::new(["2026-12-16", "2026-12-17", "2026-12-18"])
        .pane(
            Pane::new()
                .share(3)
                .series(Series::candles(
                    vec![10.0, 11.0, 12.5],
                    vec![11.5, 12.6, 13.0],
                    vec![9.5, 10.9, 11.8],
                    vec![11.0, 12.5, 12.0],
                    Ink::Red,
                    Ink::Green,
                ))
                .series(
                    Series::new("MA2", Shape::Line, Ink::Blue, vec![nan, 11.75, 12.25]).joined(),
                )
                .rule(13.2, "Limit Up", Ink::Quiet),
        )
        .pane(
            Pane::new().decimals(0).unit("m").series(
                Series::new("Volume", Shape::Columns, Ink::Red, vec![3.0, 4.0, 2.0])
                    .inks(vec![Ink::Red, Ink::Red, Ink::Green]),
            ),
        )
        .mark(1, "D", "Dividend of 0.50 per share", Ink::Amber)
        .spans([("2D", 2), ("All", 0)], 1);
    let held = Profile::new(12.0, Ink::Green, Ink::Red)
        .step(11.0, 0.6)
        .step(12.5, 0.4)
        .facts([("In Profit", "60%")]);
    let mut map = Tiles::new(3.0, Ink::Red, Ink::Green).unit("%").tall(200);
    let finance = map.group("Finance");
    let map = map
        .tile(Tile::new("Banks", 8.0, 1.2).text("+1.20%").group(finance))
        .tile(Tile::new("Insurers", 2.0, -0.4).action(Action::new("say")));
    let movers = Table::new(["Name", "Price", "Change"])
        .row(
            Row::new([
                Cell::new("Moutai").strong(),
                Cell::new("12.00").number(12.0).trend(vec![11.0, 12.5, 12.0]),
                Cell::new("−4.00%").number(-4.0).bar(-0.4).ink(Ink::Green),
            ])
            .action(Action::new("say")),
        )
        .row(Row::new(["Its site", "", ""]).link("https://example.com/moutai"))
        .sorted(2);
    let tabs = Board::new()
        .choice(day("Day", true))
        .choice(day("Week", false))
        .tool(Tool::new("Watch", "star", Action::new("say")).on(true))
        .tool(Tool::new("Next", "next", Action::new("say")).ready(false));
    let all = ["Moutai", "Wuliangye"]
        .map(|name| Item::new(name).tag("Stock").action(Action::new("say").input(name)));
    View::new("Moutai").note("600519.SH, Liquor").index("Search Stocks", all.into()).board(
        tabs.row(Panel::new("").block(
            Figure::new("12.00")
                .change("−0.50  −4.00%", Ink::Green)
                .note("At Close, Dec 18")
                .facts([Fact::new("Open", "12.50"), Fact::new("High", "13.00").ink(Ink::Red)]),
        ))
        .row(
            PanelRow::new()
                .tall(420)
                .column(
                    PanelColumn::new().share(3).panel(
                        Panel::new("Price").note("yuan").choice(day("Day", true)).block(price),
                    ),
                )
                .column(
                    PanelColumn::new()
                        .least(200)
                        .panel(Panel::new("Holding Cost").share(2).block(held))
                        .panel(Panel::new("Valuation").share(1).block(vec![Range::new(
                            "P/E",
                            20.0,
                            (10.0, 50.0),
                            |v| format!("{v:.1}"),
                        )])),
                ),
        )
        .row(Panel::new("Heat Map").block(map))
        .row(Panel::new("Movers").search("Search Movers").block(movers))
        .row(
            Panel::new("Announcements")
                .tool(Tool::new("All", "list", Action::new("say")))
                .block(Empty::new("No Announcements").icon("news")),
        ),
    )
}

impl Plugin for Views {
    fn run(command: &str, context: Invocation) -> Result<Outcome, String> {
        match command {
            "board" => Ok(Outcome::Show(board())),
            "language" => Ok(Outcome::Say(host::language())),
            // The time of day, which any plugin may ask.
            "clock" => {
                let now = std::time::SystemTime::now();
                let since = now.duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?;
                Ok(Outcome::Say(since.as_secs().to_string()))
            }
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
            // The runs as this version keeps them, saved again as it does.
            "kept-runs" => {
                let runs = RUNS.load()?.ok_or("no runs")?;
                RUNS.save(&runs)?;
                Ok(Outcome::Say(String::from_utf8_lossy(&runs).into_owned()))
            }
            // Saved without looking: refused over a later version's.
            "runs-again" => RUNS.save(b"runs: 0").map(|()| Outcome::Nothing),
            // What it is given, kept in a first format and read back.
            "note" => {
                const NOTE: Kept = Kept { key: "note", steps: &[] };
                NOTE.save(context.input.unwrap_or_default().as_bytes())?;
                let note = NOTE.load()?.unwrap_or_default();
                Ok(Outcome::Say(String::from_utf8_lossy(&note).into_owned()))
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
                    let row = Action::new("row").input(format!("{name}/{id}"));
                    Row::new([id, who]).action(row.only_shows())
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
                })])
                // Found only by a search, by its name or by another.
                .index("Search Tables", vec![
                    Item::new("invoices")
                        .words("bills")
                        .tag("+2")
                        .ink(Ink::Red)
                        .action(Action::new("table").input("invoices")),
                    Item::new("Its docs").link("https://example.com/invoices"),
                    Item::new("Find").action(Action::new("table").ask("Table")),
                ])),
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
