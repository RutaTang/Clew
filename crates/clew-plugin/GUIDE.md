# Writing a Clew plugin

A Clew plugin adds something to Clew the user asked for: a command whose result Clew shows as a page, a view of its own in the sidebar, or a graph Clew shows in Project Graphs. It is written in Rust against `clew_plugin_sdk`, built by Clew into a WebAssembly component, and runs inside Clew in a sandbox. It can only do what its code imports: read the open project's files, read its git history, send requests to the services it lists, and nothing else. It has no other network, no other files, no processes and no environment.

## How to make one

1. `plugin_new` with an `id` (`todo-authors`: a-z, 0-9 and -), a `name` the user will see, and a one-line `description`. It writes `plugin.toml` and `src/lib.rs` from a template that builds as it is.
2. Write the code with `plugin_write` (`src/lib.rs`, more files under `src/`, and `plugin.toml`). `plugin_read` reads a file back; `plugin_files` lists them. Source files are `.rs` files under `src/`, named with ASCII letters, digits, `_`, `-` and `.`, in folders if you like (`src/views/list.rs`); a name or folder may not start with `.`. Nothing else is written or built.
3. `plugin_build`. It answers with the compiler's messages, or with what the plugin is: its permissions, and its commands, views and graphs. Fix and build again until it builds clean, warnings included.
4. `plugin_try` runs a command of the build on the open project (`command`), or builds one of its graphs (`graph`) or sidebar views (`view`), and gives you what came of it, so you can check it does what was asked. Its settings are at their defaults unless you give `settings` (`["tag=FIXME"]`). Nothing is shown to the user. Clew must be open with the project.
5. `plugin_install` asks the user, in Clew, to install it. They see its name, description, what it adds (its commands, views and graphs) and its permissions. It answers whether they did, and where what it added now is.

`plugin_try` and `plugin_install` take the last build only while the source is as it was built: after you write a file, or after a build that failed, build again first.

To change an installed plugin, change its source, build and install again. The user is asked again.

## plugin.toml

```toml
[plugin]
id = "todo-authors"                # never changes once made
name = "TODOs by author"           # what the user sees; up to 60 characters
version = "0.1.0"                  # raise it when you change the plugin
description = "Lists the TODO comments in the project, by who last changed the line."
permissions = ["read", "git"]      # exactly what the code uses (below)

[[command]]
id = "list"                        # what `run` is called with
title = "TODOs by author"          # in the command palette; up to 60 characters
where = "palette"                  # or "code": also in the code's right-click menu
# input = "Which tag?"             # Clew asks the user for a line of text first
# key = "cmd+shift+t"              # the keys that run it, unless they are taken
# icon = "chart"                   # also a tool on the tool strip, wearing this icon

[[view]]                           # optional: a view of its own in the sidebar
id = "todos"                       # what `view` is called with
title = "TODOs"                    # among the sidebar's views; up to 40 characters
icon = "bell"                      # the icon it wears there

[[graph]]                          # optional: a graph in Project Graphs
id = "owners"                      # what `graph` is called with
title = "TODO owners"              # in Project Graphs' list; up to 60 characters
description = "Who owns the files with TODOs."   # one line on how to read it

[[setting]]                        # optional: something the user may set
id = "tag"                         # what `settings::text` is called with
title = "Tag"                      # on the plugin's page in Settings; up to 60 characters
type = "text"                      # or "switch", "number" or "choice"
default = "TODO"                   # what it is until the user changes it
description = "What to look for in comments."   # optional: one line, behind an ⓘ

[[connection]]                     # optional: a service it asks (see Connections below)
id = "tracker"                     # what `net::Request::get` is given
title = "Tracker"                  # on the plugin's page in Settings; up to 40 characters
address = "https://api.example.com"
get = ["/v1/projects", "/v1/projects/*/issues"]
token = "https://example.com/account/tokens"   # the page where the user makes a token

[dependencies]                     # crates.io only, by version
regex = "1"
```

In the palette a command is listed as "plugin name: command title" ("TODOs by author" alone when both are the same). A command with `where = "code"` is also in the code's right-click menu, and is told the file, the line clicked and the selection.

- `key`: modifiers and one key joined by `+`, in lowercase: `cmd`, `ctrl`, `alt`, `shift`, then a letter, a digit, a punctuation mark, or `left`, `right`, `up`, `down` (`"cmd+shift+t"`, `"alt+up"`). `cmd` is ⌘ on a Mac and Ctrl elsewhere. It needs `cmd`, `ctrl` or `alt`. It is the command's while nothing of Clew's and no plugin installed earlier has those keys, and the user can change it in Settings → Keyboard Shortcuts; give one only to a command the user will run often. `ctrl` is the Mac's Control key, and a key with it runs nothing on Windows or Linux, so prefer `cmd`. `+` and `=` are one key: `"cmd++"` is `"cmd+="`.
- `icon`: one of `plug`, `database`, `cloud`, `server`, `bolt`, `key`, `shield`, `bell`, `chart`, `users`, `user`, `globe`, `lock`, `filter`, `eye`, `pencil`, `check`, `minus`, `question`, `code`, `table`, `bucket`, `function`, `warning`, `cross`, `star`, `candles`, `calendar`, `news`, `coins`, `certificate`, `hourglass`, `bank`, `previous`, `next`. A view with no icon wears `plug`. A command with an icon is a tool on the tool strip, at the window's right edge, among the plugins' tools: at most two commands of a plugin, for what the user opens as often as Clew's own pages.
- `permissions`: `"read"` if the code calls anything in `project`, `"git"` if it calls anything in `git`, `"network"` if it calls anything in `net`. The build checks the code against this list. A permission the code uses but the list leaves out fails the build. One the list has but the code never uses is a warning: take it out, or the user is asked for it for nothing.
- `translations`: the plugin's name and description, a command's, a view's, a graph's or a choice's title, and a setting's or a connection's title and description, in other languages. Write them in the language the user writes to you in, and add English if that is not English:
  ```toml
  [plugin.translations.zh]
  name = "按作者列出 TODO"
  description = "…"

  [[command]]
  id = "list"
  title = "TODOs by author"
  translations = { zh = "按作者列出 TODO" }

  [[graph]]
  id = "owners"
  title = "TODO owners"
  translations = { zh = "TODO 的负责人" }

  [[setting]]
  id = "tag"
  title = "Tag"
  type = "text"
  translations = { zh = { title = "标记", description = "在注释中查找什么。" } }
  ```
- Do not add `clew-plugin-sdk` to `[dependencies]`; Clew adds it. There is no `Cargo.toml` to write. Clew writes it from this file.

## The code

```rust
use clew_plugin_sdk::{project, Invocation, Item, Outcome, Plugin, View};

struct Todos;

impl Plugin for Todos {
    fn run(command: &str, context: Invocation) -> Result<Outcome, String> {
        match command {
            "list" => {
                let mut items = Vec::new();
                for path in project::files() {
                    let Ok(text) = project::read(&path) else { continue };
                    for (n, line) in text.lines().enumerate() {
                        if let Some(at) = line.find("TODO") {
                            items.push(Item::new(line[at..].trim()).at(&path, n as u32 + 1));
                        }
                    }
                }
                Ok(Outcome::Show(View::new("TODOs").items(items)))
            }
            other => Err(format!("no command {other}")),
        }
    }
}

clew_plugin_sdk::export!(Todos);
```

`export!` exports your type. Call it once, in `src/lib.rs`. `Plugin` has three methods, all with defaults: `run(command, context)` for commands, `view(id, context)` for sidebar views, and `graph(id)` for graphs.

`context: Invocation` says where the command was run:

| field | |
|---|---|
| `file: Option<String>` | the file shown, from the project root |
| `line: Option<u32>` | the caret's line, from 1 |
| `selection: Option<String>` | the selected text |
| `input: Option<String>` | what the user typed, for a command with `input`; or what the row that ran it gives it |

### What a command gives back: `Outcome`

| | |
|---|---|
| `Outcome::Show(View)` | a page over the code |
| `Outcome::Open(Location)` | open the code at a place |
| `Outcome::Say(String)` | one line in the status bar |
| `Outcome::Nothing` | nothing to show |
| `Err(String)` | it could not; the user sees your sentence in the status bar, after the command's title, as an answer rather than a failure |

### Pages: `View`

Clew draws the page in its own style. Rows open the code they point at: by click, by keyboard, or by voice ("open the third one").

```rust
View::new("Title")
    .heading("A heading")
    .text("A paragraph of **Markdown**.")
    .notice(Level::Warning, "Something to notice")
    .stats([Stat::new("48", "Commits").icon("code"), Stat::new("3", "Errors").icon("warning").level(Level::Error)])
    .items(vec![Item::new("Title").icon("table").detail("second line").at("src/a.rs", 12).tag("3").level(Level::Error)])
    .tree(vec![TreeRow::new(0, "parent"), TreeRow::new(1, "child").at("src/b.rs", 4)])
    .table(Table::new(["File", "Lines"]).row(Row::new(["src/a.rs", "120"]).at("src/a.rs", 0)))
    .facts([("Files", "120"), ("Lines", "9 000")])
    .code(Some("rust"), "fn main() {}")
    .chart(Chart::new("Commits", "48 in all").bar("Monday", 12.0).bar("Tuesday", 36.0))
```

Keep a page easy to look over. Begin with the few numbers that matter (`stats`, 8 at most, four to a line), and show a notice only for what the user should act on. Where a column, or the labels down a list, say the same few things again and again, draw each as an icon: the words are then shown when the user points at it. The icons are those `plugin.toml` may name.

```rust
Item::new("invoices").tag("Public").tag_icon("globe")
Row::new([
    Cell::new("invoices").level(Level::Error), // in red: for the few that matter
    Cell::new("Public").icon_only("globe"),    // the icon alone
    Cell::new("Own rows").icon("user"),        // the icon, then the words
    Cell::new("Draft").tag(),                  // a grey chip
    Cell::new("None").quiet(),                 // there to be skipped
])
```

A cell that is only words can be given as it is, as `Row::new(["src/a.rs", "120"])` does. A column is as wide as its words need; one of numbers is set at its right, and one of icons alone in its middle. A chart has 400 bars at most; pointing at one shows its label and value, and charts one after another stand two to a line.

What uses what is easier to see than to read: a `Diagram` is cards in columns, from left to right, with lines between them. A click picks a card and lights what it is joined to; a second click opens it.

```rust
let mut map = Diagram::new();
let code = map.group("Code", "code", 0);          // title, icon, column
let tables = map.group("Tables", "table", 1);
let page = map.card(DiagramCard::new(code, "page.tsx").at("app/page.tsx", 1));
let users = map.card(DiagramCard::new(tables, "users").tag("Public", "globe").level(Level::Error));
map.line(page, users, "Read");                   // from, to, what it does
view.diagram(map)
```

A diagram has 300 cards, 1500 lines and 16 groups at most. A card of a group past the sixteenth is left out with its lines, and the page says that something was. The cards share the page's width, so with more than three or four columns little of a card's title shows. Past a few dozen cards it is no longer read: show the part the page is about.

A row can run a command of the plugin instead of opening a place: give it an `Action`.

```rust
TreeRow::new(1, "users").action(Action::new("table").input("users"))
Row::new(["1", "Ada"]).action(Action::new("row").input("users/1"))
Item::new("Refresh").action(Action::new("list"))
```

Pressed, the row runs `run("table", context)` with `context.input` as the action gave it (the user is not asked for it) and the file, line and selection of the code as it is then, and what the command gives back is shown as from any command: a page takes the place of the page the row was on, so rows that run commands make pages the user moves through. The command need not be in `plugin.toml`: list there only the ones the user starts from the palette. Its id is written as one there is (a-z, 0-9 and `-`, starting with a letter, 40 at most), and its input is 4096 bytes at most: an id or a path that says which row, not the row's data. A row whose action is neither is shown without it, and the log says so (`plugin_try` shows the log). A row with both an action and a place runs the action.

Where a command only shows something and changes nothing, say so: `Action::new("table").input("users").only_shows()`. Such pages are gone through without waiting: pressed before its page has come, the next press that shows something takes its place and stops it. A command that changes something (saves, sends, deletes) does not say so: it is run to its end, and what is pressed meanwhile waits for it. A `Choice` always only shows something.

An action may ask for a line of text first: `Action::new("find").ask("Stock, fund or index")` gives the command what the user typed, after its `input` and a space where it has one. An `Item` or a `Row` with neither a place nor an action may open a page of the web: `.link("https://…")`. Clew shows the address and asks before it opens it.

A `line` of 0 opens a file at its top. Paths are from the project root, with `/`, as `project::files()` gives them. A row that points at the code shows its place itself (`src/a.rs:12`, at its right), so its title and detail need not repeat it: say what is there. Clew shows 10 000 rows at most across a page, so for big results show the top ones and say how many there are.

### Panels: numbers side by side

A page that is several kinds of one thing's numbers is a `Board`: cards in rows and columns, each with a head over what it shows. Give it to the view with `.board(…)`, and say under the title what the page is of with `.note(…)`.

```rust
let day = |title: &str, on| Choice::new(title, Action::new("stock").input(title)).chosen(on);
View::new("Kweichow Moutai").note("600519.SH, Liquor").board(
    Board::new()
        .choice(day("Overview", true))              // the parts of the page, at its head
        .choice(day("Financials", false))
        .tool(Tool::new("Watch", "star", Action::new("watch")).on(true))
        .row(
            PanelRow::new()
                .tall(420)                          // in points; left out, as tall as it needs
                .column(PanelColumn::new().share(3).panel(
                    Panel::new("Price").note("yuan").block(plot),
                ))
                .column(Panel::new("Movers").block(table)),   // a panel is a column of its own
        )
        .row(Panel::new("Announcements").block(Empty::new("No Announcements").icon("news"))),
)
```

- Columns share a row's width by `share`, the panels of a column its height. A panel with no `share` is as tall as what is in it; where none of a column has one, its last takes what is left. A row too low for its panels to be read is drawn taller.
- With less than `PanelColumn::least` points for each (240 unless it says another), a row's columns go on under one another, so a board is read in a narrow window too. There a panel with nothing drawn in it (no plot, tiles, profile or figure with a trend) is no taller than what is in it, a panel's choices and search stand on a line of their own under its title, and so do the page's. Give a column the `least` its widest table needs.
- A panel's `note` says what its numbers are in, or of when. Its `choice`s are the few it is chosen from (Day, Week, Month) and its `tool`s buttons of an icon alone: both run a command of the plugin, as a row does, and what it shows takes the place of the page. A page pressed this way stays where it was scrolled to when its title is the same; another of the choices at its head, with other panels under it, begins at its top.
- In a row with a height, the last plot, tiles, profile or figure of a panel takes the height that is left, and a table or a list is scrolled in its panel. In a window taller than the page those rows are drawn taller, a table no further than its last row: say the height a row reads well at, not the window's.
- A part of the page that has nothing to show keeps its head: give the board its choices and tools and no rows, and the view one `Empty` block. A single panel with nothing in it is better left out.
- A press on a heading of a panel's table puts its rows in that column's order. Give a cell that says a number the number itself (`Cell::number`), or it is put in order by its words.
- Where a panel's rows are more than are read down, give it a search with `.search("Search Boards")`: it leaves the rows that have what is typed.
- A board has 24 rows at most, 8 columns in a row and 8 panels in a column.

A page that shows one of many things (a stock, a table of a database) has a search at its head, so the next one is a few letters away. Give the view what may be gone to:

```rust
View::new("Kweichow Moutai").index("Search Stocks", stocks.iter().map(|s| {
    Item::new(&s.name).detail(&s.code).tag("Stock").icon("candles").words(&s.pinyin)
        .action(Action::new("stock").input(&s.code))
}).collect())
```

The rows are nowhere on the page. As the user types, those that match are listed under the field, the ones that begin with it first, and picking one does what the row does. `words` are others a row is found by, which it does not show. An index may hold 20 000 rows, searched without running the plugin. Pages that follow one another need no row to go back by: Back and Forward, at the top of the window, go along them.

What a panel shows is a block as on any page (`Panel::block` takes a `Table`, `Vec<Item>`, `Vec<Fact>`, …), and these, made for numbers. They may stand on a page without a board as well:

```rust
// One number that moves, with its line; or with facts, the number that leads a page.
Figure::new("3,241.88").change("+14.52  +0.45%", Ink::Red).note("At Close").trend(line).base(3227.4, Ink::Red, Ink::Green)
Figure::new("1,412.30").change("−0.52%", Ink::Green).facts([("Open", "1,420.00"), ("High", "1,425.50")])
Figure::new("").facts([("Listed", "2001-08-27"), ("Employees", "34,750")])   // the facts alone, each name over its value

// Numbers along one line of time or terms, in panes one under another, each with a scale of its own.
Plot::new(days)                                     // "2026-12-18", "2026Q3", "10Y"
    .pane(Pane::new().share(3)
        .series(Series::candles(opens, highs, lows, closes, Ink::Red, Ink::Green)
            .bases(settled_before))                 // what a change is from; left out, the close before
        .series(Series::new("MA20", Shape::Line, Ink::Blue, averages))   // NaN where there is none, which breaks the line; .joined() goes on over it
        .rule(1553.5, "Limit Up", Ink::Quiet))
    .pane(Pane::new().decimals(1).unit("m").series(
        Series::new("Volume", Shape::Columns, Ink::Red, volumes).inks(by_day)))
    .mark(12, "D", "Dividend of 27.67 per share", Ink::Amber)
    .spans([("3M", 60), ("1Y", 244), ("All", 0)], 0)

// How much stands at each level; things by size, coloured by a number of each; where a number stands between two.
Profile::new(now, Ink::Red, Ink::Green).step(1400.0, 2.1).step(1410.0, 3.4).facts([("In Profit", "61%")])
Tiles::new(3.0, Ink::Red, Ink::Green).unit("%").tile(Tile::new("Banks", 14.2, 1.2).text("+1.20%"))
vec![Range::new("P/E", 20.1, (12.0, 48.5), |v| format!("{v:.1}"))]
```

- A `Shape` is `Candles`, `Line`, `Area`, `Columns` (from 0; those of two series stand side by side), `Stacked`, `Dots` or `Dashed` (what is expected). Two things of different units are two panes, never two scales in one. Under the pointer a plot says what each was there, and a drag or a pinch shows less of it or more.
- A table's cell may carry how it compares and how it went: `Cell::new("+2.1%").number(2.1).bar(0.7).ink(Ink::Red)` draws a bar beside its words, `.trend(values)` a small line after them, `.strong()` the name the row goes by. Put that name in the first column: where there is little room it is cut last. A table whose headings are all empty has no line of headings.
- An `Ink` is a colour by its name (`Plain`, `Quiet`, `Accent`, `Red`, `Green`, `Amber`, `Blue`, `Indigo`, `Teal`, `Pink`), in the shade that reads in the user's theme. Keep one meaning for each across the plugin's pages, give the same series the same ink everywhere, and leave what needs none plain.
- Say one thing once: a number in a figure is not repeated in a table under it, and a unit stands in a panel's `note`, not after each number.
- A plot has 10 000 points at most, 6 panes and 12 series in each, and all the plots of a page 500 000 numbers between them; tiles are 600, a line in a cell or a figure 400 points. Past that the oldest points, or the rest, are left out. A number past 1e30 either way is none.

### What a plugin may ask of Clew

`host` needs no permission:

- `host::info(msg)`, `host::warn(msg)`, `host::error(msg)`: the plugin's log, which the user can read in Settings → Plugins. `println!` and `eprintln!` go there too.
- `host::progress(done, total)`: how far a command has come, shown as a percentage in the status bar while it runs.
- `host::language() -> String`: the language Clew speaks to the user in (`en`, `zh`, `fr`, `ja`, `ko`). A page is drawn as the plugin writes it, so write it in this one where you can, else in English.
- `settings::on(id) -> bool`, `settings::number(id) -> i64`, `settings::text(id) -> String`: what the user set the plugin's settings to (see Settings below).
- `host::load(key) -> Option<Vec<u8>>`, `host::save(key, &bytes) -> Result<(), String>`: a store of the plugin's own, 8 MB in all, kept between runs. For what the user would miss, use `Kept` (see Keeping data below).

`project` needs `"read"`:

- `project::info() -> ProjectInfo { name, files, partial, remote }`
- `project::files() -> Vec<String>`: every file of the project (what `.gitignore` leaves out is not listed).
- `project::read(path) -> Result<String, String>`: a file's text, up to 4 MB. Binary files are refused.
- `project::outline(path) -> Result<Vec<Symbol>, String>`: the file's definitions, as `Symbol { name, kind, line, end_line }`.
- `project::search(&Query) -> Result<Vec<Hit>, String>`: matching lines across the project (2000 at most). Use `Query::text("TODO")` or `Query::regex(r"fn \w+")`, with `.case_sensitive()`, `.whole_word()`, `.include("src/**/*.rs")` and `.exclude("tests/**")`. A hit is `Hit { path, line, text }`. Searching is much faster than reading every file yourself, so search first and read only what you need.

`git` needs `"git"`:

- `git::log(Some(path) or None, limit) -> Result<Vec<Commit>, String>`, newest first. A commit is `Commit { id, author, time, subject }`, with `time` in seconds since 1970.
- `git::blame(path) -> Result<Vec<BlameLine>, String>`: who last changed each line, as `BlameLine { line, author, time, commit }`.

### Sidebar views

A `[[view]]` in `plugin.toml` and `fn view(id: &str, context: Invocation) -> Result<View, String>` add a view to the sidebar, listed among its views under the name and icon `plugin.toml` gives it. Clew draws it as it draws a page, with a search over it that narrows its rows. Try it with `plugin_try` and `view`.

```rust
fn view(id: &str, _context: Invocation) -> Result<View, String> {
    match id {
        "todos" => {
            let hits = project::search(&Query::text("TODO"))?;
            if hits.is_empty() {
                return Err("No TODOs".into());
            }
            Ok(View::new("TODOs").items(
                hits.iter().map(|h| Item::new(h.text.trim()).at(&h.path, h.line)).collect(),
            ))
        }
        other => Err(format!("no view {other}")),
    }
}
```

- Clew builds the view when the user opens it, again once the project's files have changed or another file is shown, and again after a command of the plugin ran. It has the limits of a command. `context.file` is the file being read; its `line`, `selection` and `input` are empty, as the view is not built again when the caret moves.
- The sidebar is narrow: use `items` and `tree`, short titles, and a `tag` for a count. A table of more than a few short columns belongs on a page; open one from a row with an `Action`. The row of the page that is open is lit.
- `Err("No TODOs")` is how a view says it has nothing to show: Clew shows those words in the middle of the view, so keep them to a few, with no full stop.
- The view's title is not shown; its name is the `title` in `plugin.toml`. Nor is a board: a sidebar has no room for one.
- `View::index("Search Stocks", items)` adds rows that are shown only as the search finds them, as at a page's head: more than would be read down, as every stock of a market. Its first words are what the search says while nothing is typed.

### Graphs

A `[[graph]]` in `plugin.toml` and `fn graph(id: &str) -> Result<Graph, String>` add a graph to Project Graphs, beside Clew's own. Clew builds it when the user opens it there, and again once the project's files have changed. Try it with `plugin_try` and `graph`.

```rust
fn graph(id: &str) -> Result<Graph, String> {
    match id {
        "owners" => {
            let mut g = Graph::new();
            let a = g.node_at("service", "billing", "src/billing.rs", 1);
            let b = g.node("topic", "invoice.created");
            g.edge(a, b, "publishes");
            Ok(g)
        }
        other => Err(format!("no graph {other}")),
    }
}
```

- `node(kind, label)` and `node_at(kind, label, path, line)` add a node and return its number; a node with a place opens the code when the user picks it. `kind` groups nodes: Project Graphs lists them by kind, under its name.
- `edge(from, to, label)` adds an arrow between two nodes by their numbers.
- A graph shows 4 000 nodes and 20 000 arrows at most; an arrow to a node that is not there is left out.

### Connections

A plugin may ask services on the internet. List each as a `[[connection]]` in `plugin.toml`, add `"network"` to `permissions`, and send requests with `net`:

```rust
use clew_plugin_sdk::net::{self, Failure, Request};

if !net::connected("tracker") {
    net::connect("tracker");       // shows the user where to connect it
    return Ok(Outcome::Nothing);   // and runs this command again once they did
}
let answers = net::send_all(vec![
    Request::get("tracker", "/v1/projects").query("limit", "50"),
    Request::get("tracker", format!("/v1/projects/{id}/issues")),
]);
match &answers[0] {
    Ok(answer) if answer.ok() => { /* answer.body is its text */ }
    Ok(answer) if answer.status == 401 => { /* the token is no longer taken */ }
    Ok(_) | Err(Failure::Unreachable(_)) => { /* say why */ }
    Err(_) => {}
}
```

- Clew asks the user for the token, on the plugin's page in Settings, keeps it, and sends it as `Authorization: Bearer`. The plugin never has it. Say in `description`, in a sentence, which rights the token needs, the fewest that will do: the user reads it behind the ⓘ. `header = "x-api-key"` sends the token in that header as well.
- `address` is `https://` and a host, with nothing after it. `get` and `post` list the paths that may be asked, 32 of each at most; `*` stands for one part of a path. Anything else is refused before it is sent. List only what you use: the install card says which hosts the plugin connects to.
- Clew tries a new token on the first path in `get` that has no `*`, so put one there that any token that will do is let read.
- A service that each user runs their own of has no `address`: leave it out, and `token` with it, and Clew asks for the address too. `net::address("tracker")` says where it is. On the user's own network it may be plain `http://`. A key that the first path answers with 403 is refused, so list first one that only the right key is let read.
- A service that looks for its token in the JSON it is sent has `field = "token"`, the name of the field: Clew puts the token there, and in no header. It needs `probe`, the JSON a new token is tried with, sent to the first path in `post`; so does one with nothing a GET may ask for. `post = ["/"]` is for one that takes every question at its bare address. One that refuses a token with status 200 has `refused`, what it then says: `refused = ["invalid token"]`.
- `net::connect` shows Settings once the command is done. When the user connects any of the plugin's services, the command runs again: return `Outcome::Nothing` after it and show the page from that run.
- `Request::post(connection, path, json)` sends JSON to a path in `post`. Prefer services' read-only requests, and never change anything on a service unless the user pressed something that says so.
- Send what does not wait for another answer together with `net::send_all`: six go at a time. A run may send 100 requests of 30 seconds each, within its own time, and an answer may be 4 MB. A redirect is an answer, not followed.
- In `plugin_try` nothing is connected: `net::connected` is false and every request fails with `NotConnected`. Check that the plugin asks to be connected, and test what reads the answers on text in the code.

### Settings

A `[[setting]]` in `plugin.toml` is something the user may change about the plugin. Clew draws it on the plugin's own page, behind its settings button in Settings → Plugins, and keeps what they choose through its new versions. The plugin reads it; it cannot set it.

```toml
[[setting]]
id = "tests"
title = "Include Tests"
type = "switch"            # settings::on("tests")

[[setting]]
id = "most"
title = "Most Rows"
type = "number"            # settings::number("most"): a whole number
default = 100
min = 1                    # either bound may be left out
max = 1000

[[setting]]
id = "order"
title = "Order"
type = "choice"            # settings::text("order"): the id of the one chosen
default = "author"

[[setting.choice]]
id = "author"
title = "By Author"

[[setting.choice]]
id = "file"
title = "By File"
```

```rust
let tag = settings::text("tag");
let hits = project::search(&Query::text(&tag))?;
```

- With no `default`, a switch is off, a number is 0 (or the nearest in its bounds), a text is empty and a choice is its first. Give defaults the plugin works well with: most users never open the page. A text or number the user empties is at its default again.
- Read a setting each time it is wanted. The plugin is told of no change; after one, Clew builds its sidebar views and graphs again.
- A plugin may have 24 settings, a choice 2 to 24 choices, and a text 500 characters on one line. Do not add a setting nobody asked for.
- Never ask for a password, a token or a key: settings are kept as plain text. A service's token is asked for by its `[[connection]]`.
- Keep an `id` as it is from version to version: what the user set is kept by it. For what the plugin itself remembers, see Keeping data.
- An `id` names one plugin. Clew never installs a plugin over another one with its id, such as one you build over one from the plugin registry: give yours another id, or the user removes the other first.

## Keeping data

What a plugin saves outlives the version that saved it: the next version finds it, and so does an older one the user puts back. So give it a format with `Kept`, which saves the format's number with it:

```rust
use clew_plugin_sdk::Kept;

/// The watchlist: a code on each line, and since the second format a tab and the name after it.
const LIST: Kept = Kept { key: "list", steps: &[with_names] };

fn with_names(old: Vec<u8>) -> Result<Vec<u8>, String> {
    let old = String::from_utf8(old).map_err(|_| "it is not text")?;
    Ok(old.lines().map(|code| format!("{code}\t\n")).collect::<String>().into_bytes())
}

let list = LIST.load()?.unwrap_or_default();   // Ok(None) where nothing was saved
LIST.save(&list)?;
```

- `steps` is empty in the first version: `Kept { key: "list", steps: &[] }`. When a version needs to save something the one before it could not read, add the step that turns the old bytes into the new, at the end. Never change a step or take one out: somebody still has data from before it.
- What was saved with `host::save` counts as the first format, so a plugin can take up `Kept` later, under the same key.
- `load` and `save` both fail where a later version of the plugin saved the data. Say so, show what you can without it, and leave it.
- `load` also fails where a step does. `save` would then replace what could not be read, so do it only when the user asks to start again.
- What can be fetched again needs no steps. Use another key for the new kind (`"prices-2"`), and empty the old one: `host::save("prices", &[])`.
- The data is the user's, not a project's: it is the same in every project, in `plugins/data/<id>/` of Clew's own folder. Updating the plugin keeps it and removing the plugin deletes it. Do not ask the user to edit it there.

## Limits

- A command has 30 seconds and 256 MB of memory, and so has a sidebar view. A graph has 60 seconds and 512 MB. Time spent sleeping counts: a sleep ends when the time is up, and the run is stopped.
- A page shows 10 000 rows and 4 MB of text at most; past that it is cut, and says so. A run's log keeps 1000 lines.
- A crash or a panic stops only that run. The user, and you in `plugin_try`, see the panic message and where it happened.
- No network but the services in `plugin.toml`, no files outside the project, no processes, no environment variables. `std::fs`, `std::net` and `std::process` fail; use `project`, `git` and `net`.
- Nothing is read from the computer while building either: `include_str!`, `include_bytes!`, `include!`, `env!`, `option_env!` and `#[path]` are refused in the plugin's code. Put text the plugin needs in the code itself, and read the project with `project`.
- Dependencies come from crates.io, by version. A crate that runs its own code while building (a build script or a proc macro) is refused, apart from serde, serde_json, thiserror, anyhow, memchr, libm, num-traits, libc, and the few others serde, serde_json and url need, which the build names. Pure-Rust crates such as `regex`, `url`, `chrono` and `toml` are fine. `paste` is not.

## Writing a good plugin

- Do what was asked and no more. The user reads every permission on the install card.
- A plugin listed in Clew's plugin registry is updated on its users' computers by itself when the registry lists a later version, as long as it keeps its name (in each language), comes from the same repository, asks for no new permission and connects to nothing new; a user may turn that off. Any other waits for each user to allow it.
- Give the user something to act on. Rows should point at the code (`.at(path, line)`), titles should say what each row is, and the page should open with a line saying what it found ("12 TODOs in 7 files").
- An empty result is a result: say "No TODOs in this project", not nothing.
- Errors are sentences for the user ("The project has no git history"), not debug dumps.
- Large projects: report `host::progress` while you go, skip files that are not text, and do not read a file twice.
