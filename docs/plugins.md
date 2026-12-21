# Plugins

**English** · [简体中文](plugins.zh-CN.md)

A plugin adds to Clew what you need and Clew does not have: a command that lists your project's TODOs by who wrote them, a graph of which services publish to which topics, a check your team cares about. You don't need to write one yourself. Ask your agent in Ask, an ACP agent in the Ask panel, or an agent such as Claude Code connected to Clew over MCP (see [MCP and ACP](mcp-acp.md)). It writes the plugin, Clew builds it, and you approve it once. Or install one somebody else made and shared, from the [plugin registry](#the-plugin-registry).

A plugin is one file: a WebAssembly component written in Rust. It runs inside Clew at close to native speed, in a sandbox that holds only what you allowed. It cannot open a file outside your project, start a program, reach anything on the network but the services you connect it to, or see your keys, because Clew gives it no way to.

## Making one

Ask, in your own words:

> Make me a plugin that lists the TODO and FIXME comments in this project, grouped by who last changed the line.

The agent reads Clew's plugin guide, writes the plugin and builds it. While it works it can try the plugin on your project, and it fixes what the compiler says until the build is clean. Then Clew asks you once, in a card over the window:

> **Install “TODOs by author”?**
> Lists the TODO and FIXME comments, grouped by who last changed each line.
>
> | | |
> |---|---|
> | Permissions ⓘ | Reads Files, Reads Git History |
> | Made By | Ask |
> | Version | 0.1.0 |
> | Commands | TODOs by author |
>
> **Don't Install** · **Install**

Building a plugin needs Rust 1.82 or later; running one needs nothing. If Rust is missing, the agent says so. When the agent is Clew's own Ask, the status bar says so too, with **Settings**; another agent (an ACP agent or an MCP client) passes on what Clew told it. In **Settings → Plugins**, click **Install Rust for Clew** (about 700 MB, in Clew's own folder; nothing else on your computer changes), or **Add the WebAssembly target** if you have Rust from rustup without it. If your Rust is older and came from rustup, run `rustup update` instead; if rustup has no default Rust, run `rustup default stable`. While Rust is set up, the status bar shows **Setting up Rust for plugins…**, a click from its row in Settings, so you can close Settings meanwhile. One Clew window sets Rust up or removes it at a time: another window's Settings says so, and updates by itself when it is done. After setting it up outside Clew, click **Check again**. Then ask the agent to build again.

Once installed, the command is in the command palette. Like any other command, you can run it by voice or the agent can run it for you. Its result opens as a page over the code, drawn by Clew in your theme. Every row opens the line it is about, by mouse, keyboard or "open the third one". A row can run another command of its plugin instead, and the page that answers takes this page's place, so a plugin's pages are moved through like a small app's: a list of tables, a table, a row of it. **Back** and **Forward**, at the top of the window, go along them. Press another row before the first one's page has come, and only the second opens. A page about one thing of many, such as one stock, can have a search at its top to go straight to another. **Run again** (↻) at the top of the page runs the same command again, on the file, line and selection it first ran on, even after a row opened another file. If this time it answers in words instead ("No TODOs in this project"), the page says them in place of what it listed. A command that asks for something first ends in "…" in the palette and the right-click menu. A graph a plugin adds is in Project Graphs, beside Clew's own.

A plugin can also stand in three places of the window:

- **A sidebar view** is a view of the left sidebar like Clew's own. Pick it from the sidebar's **⋯** menu, after Clew's views, or from the palette as **Sidebar: …**. It has a search that narrows its rows, and it keeps itself current: it is built again when the project's files change, when you show another file, and after a command of its plugin ran. If it has nothing to show, it says so in its own words ("No Tables"); if it could not be built, it says why, with **Try Again**.
- **A tool on the tool strip**, at the window's right edge: a command its plugin gave an icon. The plugins' tools are a group of their own, after the ways to run code and before Explain All. When the window is too short for every tool, they are first in the strip's **⋯** menu, under **Plugins**.
- **Keys**: a command can ask for a shortcut. The keys are its own when nothing of Clew's, and no plugin installed before it, has them. The palette, the menus and the install card show the keys a command has. **Settings → Keyboard Shortcuts** lists every plugin command under **Plugins**: give one keys of your choice, change them, or put them back.

Plugins stand in the order you first installed them: a plugin installed later puts its views and tools after the ones you have, and takes no key from them. Updating a plugin keeps its place.

To change a plugin, ask for the change. The agent edits it, and Clew asks again before the new version runs. If the new version asks for a permission the last one did not have, the card marks it **Newly requested**. Updating a plugin you turned off turns it on again, and the card shows it (**Status**: Off → On). An older version than the one you have is asked about as an install, not an update, with both versions on the card; so is a plugin whose name changed, with both names. Clew never installs a plugin over a different one with the same id, such as one of your own over one from the registry: remove the other first, or give yours another id. If the plugin a waiting card would replace is updated, turned off or removed meanwhile (in another window), the card asks again about what is there now. A command run while its plugin was updated in another window does not run, and the status bar offers **Try again**, which runs the new version. One already running when its update was installed finishes as the old version: if it fails, the status bar says the plugin was updated while it ran and offers **Try again** on the new version, and the new version is not marked as failing. A command whose plugin was turned off in another window does not run either, and the status bar offers **Settings**, where you can turn it on.

While a command runs, the status bar shows it first among its chips, with how far it has come when the plugin says so, and **×**, which stops it at once. **Stop …** in the command palette, or said aloud, stops it too. A command that can't do what it was asked says why in the status bar, as it wrote it ("TODOs: By author: The project has no git history"). If a command fails, because it crashed, ran out of time or used too much memory, the status bar says why, with **Try again** and **Settings**, which opens Settings → Plugins at the plugin, with its log. There, **Copy log** copies it for the agent that made the plugin, and **Ask to fix it** puts a request to fix it, with the log, in Ask's field for you to send. A plugin's row shows the last five lines of its log; **Show all** shows the rest of what Clew keeps, the last 200 lines, and says how many earlier lines were let go. The log is kept for the session, not saved, and a new version of the plugin starts with an empty one.

## What a plugin can add

| | Where it shows | Available |
|---|---|---|
| **Commands** | The command palette, voice and the agent's `window_run_command`. A command marked `where = "code"` also appears in the code's right-click menu and is told the file, the line and the selection. A command with an `icon` is also a tool on the tool strip, and one with a `key` has a shortcut, yours to change in Settings → Keyboard Shortcuts. | now |
| **Views** | What a command shows: headings, Markdown, lists that open code, trees, tables, numbers, charts, panels side by side, diagrams, facts, code, notices. Clew draws them, so they follow the theme, the language, the keyboard ring, jump badges and voice. A row opens the code it is about, or runs another command of the plugin, whose page takes this one's place. | now |
| **Sidebar views** | Among the sidebar's views: in its ⋯ menu and in the palette. Built when shown, with a search over its rows, and built again when the project's files change, another file is shown, or a command of its plugin ran. | now |
| **Graphs** | In Project Graphs, beside Clew's own: built when shown, and again after the project changes. Turn its plugin off while its graph is picked and Project Graphs says so where it was, with **Turn on** to bring it back. A graph that answers in its own words instead ("This project has no Kafka topics") shows its words, not an error. | now |
| **Checks** | Findings in the code (a mark in the gutter, a note in the margin) and in Weak Spots. | later |
| **Ask tools** | A tool your Ask agent may call. | later |
| **Connections** | The services a plugin asks, such as your Supabase project: you connect each one on the plugin's own page in Settings, with a token you make for it. | now |
| **Settings** | The plugin's own options: switches, choices, numbers and text, on the plugin's own page, behind its settings button in Settings → Plugins. | now |

## What a plugin can do

| Permission | What it means |
|---|---|
| *(none)* | Work on what it is given: the file, line and selection a command was run on. It may keep up to 8 MiB of its own data between runs and write to its log. |
| **Read the open project's files** | List the project's files, read them (text, up to 4 MiB each), and use Clew's outline and search. Only the open project's files, never anything outside it. |
| **Read the open project's history** | Read git's log and blame. Nothing that changes the repository. |
| **Connects to *a host*** | Send requests to that service, and only to the addresses its `plugin.toml` lists, once you connected it with a token. **Connects to Your Own Server** is the same for a server whose address you give. |

A plugin never gets the rest of the network, other files, programs, your environment, your keys or your AI provider. A later version of Clew may offer some of these as permissions of their own, each asked for by name.

### Connecting a service

A plugin that shows something of a service, such as how your Supabase project runs, opens its page in Settings the first time it needs it. **Create a Token** opens the service's page for that; the ⓘ says which rights the token needs. Paste the token and press **Connect**. Clew tries it, then goes back to what you were looking at. For a server you run yourself, give its address too: on this computer or your own network `http://` will do, and on the internet it has to be `https://`.

Clew keeps the token on this computer, in a file only you can read, and sends it only to that service. The plugin never sees it: it asks Clew for a page of the service, and Clew sends the request if `plugin.toml` lists that address. **Disconnect** forgets the token, and so does removing the plugin. What a service answers goes to the plugin's page and nowhere else; it is not sent to your AI provider.

Building one doesn't reach them either. The code being compiled cannot read your files or your environment variables, and only crates nearly every Rust program uses may run code while it builds ([Building](#building)).

Clew does not take a plugin's word for its permissions. It reads them from the plugin's code: the functions the code imports. A permission you have not granted is never linked in, so the code has no way to call it.

## Installing, updating, removing

- **Settings → Plugins** lists your plugins. From there you can turn one off, remove it (Clew asks first) and read its log. Each row shows what the plugin may do; its settings button opens its own page, with its options, what it adds, its shortcuts and where it came from. **Install from a file…** installs a plugin someone sent you, and it asks the same question an agent's plugin does. The same page says whether plugins can be built here, and sets Rust up in one click.
- **Plugin Registry**, on the same page, lists the plugins other people shared, each with what it may do and where its source is. **Install** downloads the plugin and asks as it does for any other. One search covers your plugins and these.
- A plugin you installed from the registry keeps itself up to date. When the registry lists a later version, Clew installs it by itself and the status bar says so; your settings for the plugin stay, and one you turned off stays off. Clew does this only if nothing you approved changes: the plugin has the same name, asks for no permission it didn't have and connects to no new address. If any of these changes, the plugin's row shows **Update** instead, and pressing it asks you, with the new name or each new permission marked. A plugin listed from another repository is another plugin, even with the same id: it isn't offered as an update, and its row in the registry is marked **ID in Use** until you remove yours.
- To decide about each update yourself, open the plugin's settings and turn off **Update Automatically**. It is there for plugins from the registry only: Clew never updates one your agent made or you installed from a file. It is separate from Clew's own updates in Settings → Updates.
- The settings button on a plugin's row opens that plugin's own page. What you set there is kept at once, and the plugin's sidebar views and graphs are built again with it. Empty a field to go back to its default.
- A plugin made for a newer Clew is listed, but can't be installed until you update Clew.
- Apart from those updates, Clew asks again whenever a plugin's file changes. Nothing else changes a plugin's file after you approve it: Clew runs its own copy of the file, and checks that copy each time it loads it. If that copy is missing or was changed, the plugin doesn't run, and Clew says so: install it again from the registry or its file, or ask the agent that made it to install it again.
- If Clew can't read its list of plugins (`plugins.toml`), Settings → Plugins says why, and a command refused for it offers **Settings**. The window keeps the list it read last but runs none of the plugins and builds none of their graphs, and deletes nothing they saved, until it can read the list again; it reads it again each time Settings → Plugins opens. Meanwhile installing, turning on or off and removing wait too, since each changes that list.
- What an agent offers you is a build of what it just wrote: if its last build failed, or it changed the plugin since, it has to build again before it can ask. It doesn't ask about the very build you already installed; installing that again from a file asks **Install again?**.
- Plugins belong to you, not to a project. They work in every project you open. What one saves is kept in `plugins/data/<its id>/` in [Clew's own folder](data.md), never in a project. Updating the plugin keeps it, and removing the plugin deletes it.

### The plugin registry

The [plugin registry](https://github.com/RutaTang/Clew-Plugin-Registry) is a public list of plugins. It holds no plugin code: each plugin stays in its author's own repository, and the registry says where its file is and what that file's SHA-256 is. To share yours, open a pull request there that adds an entry for it; its README says how.

Clew reads the list from GitHub when you open Settings → Plugins, and when it starts if you have a plugin from the registry that updates automatically. It keeps a copy for when you are offline. It downloads a plugin when you press **Install** or **Update**, and to update one automatically. None of these requests says anything about you or your project. Clew takes a file only if it is the very one the registry lists, then reads what it is and what it may do from the file itself, not from the list.

---

## Design

This section is for whoever works on Clew. The user-facing behaviour above follows from the decisions below.

### Shape

```
 crates/clew-plugin           the plugin system, UI-free
   wit/plugin.wit             the contract (the only source of truth)
   wit-0.1/ to wit-0.4/       the contracts before it, kept as they shipped
   manifest, inspect          plugin.toml; a file's manifest and imports
   connect, tokens            requests to a plugin's services; their tokens
   runtime  (feature)         wasmtime: engine, compile cache, limits, calls
   store                      approvals (plugins.toml), the approved copies
   build                      plugin source → component, with cargo
   requests                   install / try requests from `clew-server mcp`
 crates/clew-plugin-sdk       what a plugin is written against (guest side)
 crates/clew-rules/plugin.rs  which imports need which permission (proved)
 src/app/plugins.rs           the GUI: registry, palette, pages, consent
 src/app/plugins/             sidebar views (side.rs), shortcuts (keys.rs)
```

Plugins run in the `clew` GUI process, where every contribution is shown. The GUI already serves local and remote projects through the same paths. A plugin's `project.read` uses the same paths as the rest of the GUI: a local project is read directly, a remote one through `ReadSources`. The runtime lives behind a cargo feature, so `clew-server` can use the authoring half (build, inspect, requests) without linking wasmtime. A remote host never runs plugins in this version. Running them next to a remote project's files is a later phase, behind a protocol request of its own.

### The plugin file

A plugin is a single WebAssembly component (`.wasm`) that carries its manifest in a custom section named `clew:plugin`. The section is the validated `plugin.toml` that the build embeds. One file means one thing to approve, share and hash. Clew reads the manifest and the imports with `wasmparser`, without instantiating anything, so it can describe a plugin before anything runs. `clew-server plugin inspect <file.wasm>` prints the same as JSON (the id, name, version, permissions, the hosts it connects to, API version, SHA-256, and what the plugin adds), or the reason the file is refused. It shows a plugin's author what Clew reads in their file.

```toml
[plugin]
id = "todo-authors"            # a-z, 0-9 and -, 3 to 40 characters
name = "TODOs by author"
version = "0.1.0"
description = "Lists TODO and FIXME comments, grouped by who last changed each line."
permissions = ["read", "git"]  # checked against the code's imports at build

[[command]]
id = "list"
title = "TODOs by author"
where = "palette"              # or "code": the right-click menu too
# input = "Which tag?"         # ask for text before running
# key = "cmd+shift+t"          # the keys that run it, while they are free
# icon = "chart"               # also a tool on the tool strip

[[view]]                       # a view in the sidebar
id = "todos"
title = "TODOs"
icon = "bell"                  # one of 35 names; "plug" when left out

[[graph]]                      # a graph in Project Graphs
id = "topics"
title = "Event bus"
translations = { zh = "事件总线" }

[[setting]]                    # something the user may set
id = "tag"
title = "Tag"
type = "text"                  # or "switch", "number" or "choice"
default = "TODO"

[[connection]]                 # a service it may ask
id = "tracker"
title = "Tracker"
address = "https://api.example.com"   # left out: the user gives it
get = ["/v1/projects/*/issues"]       # and post = […]
token = "https://example.com/tokens"  # where the user makes one

[dependencies]                 # crates.io, versions only
regex = "1"
```

A plugin lists at most 24 settings. Clew draws them, so a plugin's page looks and works as Clew's own do, and reads them from the manifest without running the plugin. A number is a whole one, with `min` and `max` if it has bounds; a choice lists 2 to 24 `[[setting.choice]]`s.

A plugin lists at most eight views, and gives an icon to at most two commands: the tool strip is for what is opened as often as Clew's own pages. An icon is a name from a fixed set Clew draws itself (`plug`, `database`, `cloud`, `server`, `bolt`, `key`, `shield`, `bell`, `chart`, `users`, `user`, `globe`, `lock`, `filter`, `eye`, `pencil`, `check`, `minus`, `question`, `code`, `table`, `bucket`, `function`, `warning`, `cross`, and from 0.5 on `star`, `candles`, `calendar`, `news`, `coins`, `certificate`, `hourglass`, `bank`, `previous`, `next`), so a plugin's mark is in the window's own hand, at its one size. A `key` is written as Clew's own `[keymap]` writes one, and is checked and put in one spelling when the manifest is read.

### The API

`wit/plugin.wit` is the contract. It has three groups of interfaces:

- **Free:** `host`, with log, progress, the language Clew speaks to the user in, what the plugin's settings are set to, and a store of 8 MiB per plugin (saves at once, from calls side by side or other windows, take turns, so together they keep to it). A key is a file in `<data>/plugins/data/<id>/`, and what is in it is bytes to Clew: its format is the plugin's. The SDK's `Kept` saves that format's number with it and holds plugins to the rule Clew's own files follow (`clew_core::kept`): an earlier version's data is brought along a step at a time, and a later version's is never written over.
- **Gated by a permission:** `project` (read), `git` (git) and `net` (network).
- **Exported by the plugin:** `commands` (run a command, get an `outcome`: `show(view)`, `open(location)`, `say(text)` or nothing), `graphs` (build a graph: nodes, edges, and where each node is in the code) and `views` (build a sidebar view: a `view`, or the plugin's own words for having nothing to show).

A view is a list of blocks rather than a tree, because WIT has no recursive types and a page reads top to bottom anyway. Tree rows carry a depth. A row of a list, a tree or a table may carry an `action`: a command of the same plugin and the input to give it. Pressed, the row runs that command, which need not be listed in `plugin.toml`, and never asks the user for the input. That is all a page needs to be moved through: no callbacks and no state held by Clew between calls.

An action says whether it only shows something (`only-shows`; a choice always does). What is pressed while a command of the same plugin runs waits for it (`app/plugins/presses.rs`). A page still on its way is let go for the next one pressed, as on the web, and its run is stopped; a command that changes something is run to its end, and what was pressed meanwhile follows in turn. What was pressed on a page and only shows something is let go once that page is left.

How a page looks is Clew's. A table's columns share the width by the longest of their words, so a name is not broken beside a column that is all but empty, one of numbers is set at its right, and one of icons alone in its middle. A plugin says what a cell is (plain, quiet, a chip, an icon and its words, an icon alone), not its size or colour; an icon by a name Clew does not have is left out, and its words are shown. A diagram's cards share the page's width, so the more columns it has, the less of a card's title there is room for (the whole of it is said under the pointer): three or four columns read best, and a diagram has sixteen groups at the most.

A page's search is of rows the plugin gave with it (`index`), 20 000 at most: Clew finds in them as the user types, without a run, and picking one is a press of that row. The same block in a sidebar view is found by that view's own search. Pages that follow one another are kept (`app::plugins::PageTrail`), and Back and Forward go along them while one is shown.

A page of numbers is a board: rows of columns of panels, each a card with a head, its few choices and buttons, and blocks. A panel holds blocks and a board holds panels, so there is no recursion here either, and a press of a choice or a button is a command run again, as a row's is. The blocks for numbers (`figure`, `plot`, `profile`, `tiles`, `ranges`) carry the numbers, not a drawing: Clew draws the scales, the words under the pointer, the spans and the zoom, in the theme's colours, so a chart of a plugin's reads as one of Clew's own and needs no run to be moved through. Two units are two panes: there is no second scale to give. A colour is a name (`ink`), so it is the right shade in either theme; what it means is the plugin's to keep. What a board is held to (rows, points, tiles, and 500 000 numbers in all the plots of a page) is in `runtime/checked.rs`; a number that is none, or past 1e30 either way, is left out there, before anything is drawn. A row says how tall it reads well. `ui::board` shares that among its panels, draws a row taller where one of them would be too low to read, and in a narrow window lets its columns go on under one another.

Plugins are written against `clew-plugin-sdk`. It holds bindings generated from the WIT by `wit-bindgen`, committed with the WIT's digest so a test catches them going stale. It also provides a `Plugin` trait whose methods all have defaults, an `export!` macro (`macro_rules!`, not a proc macro), and builders for views. A plugin that adds only commands implements only `run`. The SDK has no build script, no proc macro and no prebuilt object. It carries the small part of `wit-bindgen`'s runtime it needs, `cabi_realloc` included, as plain Rust. So building a plugin with no dependencies runs no code but the compiler's.

The package is versioned (`clew:plugin@0.5.0`). 0.2 added the `views` export and a row's `action`; 0.3 added `host.setting`; 0.4 added how a table's cell is drawn, icons for rows and labels, charts, numbers at a page's top, diagrams, and the `net` interface; 0.5 added boards and the blocks for numbers, colours by name, bars and lines in a table's cell, rows that open a web page, rows found only by a search, an action that asks for text first, one that says it only shows something, and `host.language`. The contracts before it are kept as they shipped (`wit-0.1/` to `wit-0.4/`), and Clew runs all five: inspection reads which version a file's exports name, and a plugin built for an earlier one is linked and called through bindings of its own (`runtime/v0_1.rs` to `runtime/v0_4.rs`, with what they share in `runtime/older.rs`), by the same permissions, its answers read as today's. So a plugin built against an older SDK keeps working, with nothing asked again. Every plugin exports all the interfaces of its version (the SDK's `export!` writes them, whatever the plugin adds), as Clew loads it by that world: a file exporting less is refused when it is inspected, before it can be approved, and so is one built for 0.1 that lists a view, or for 0.2 that lists a setting. `plugin.toml` is read strictly: a field, an icon name or a key this Clew does not know is refused, not skipped, so a plugin never installs to do less than it says. New words for it therefore come with a new version of the API, and an installed plugin whose manifest a Clew cannot read is listed by name and not run.

### Permissions are read from the code

The permission rule is a pure function in `clew-rules` (`plugin::permission_of`, `plugin::may_link`), which proves its properties in Lean like Clew's other rules:

- Each import needs a permission or none: `clew:plugin/project` → read, `clew:plugin/git` → git; `clew:plugin/net` → network; `clew:plugin/host` and `clew:plugin/types` → none. `wasi:*` needs none either: Clew links WASI with nothing behind it (no preopened folder, no environment, sockets refused, stdout and stderr into the plugin's log).
- Any other import refuses the plugin outright, so a plugin cannot ask for a capability Clew doesn't know.
- A plugin is linked only if every import it needs is either free or granted. The linker is built from the granted set, so an ungranted interface is missing, not stubbed.

The permissions the user approves are the ones derived from the imports. The manifest's `permissions` must match them. If they don't, the build says which one is missing, so the source the agent wrote always states what the plugin does.

`wit-component` leaves out an interface the code never calls. A plugin that never calls `git` does not import it, and so is never asked for it.

### Connections

- **Clew sends the requests**, not the plugin: `net.send` names a `[[connection]]`, a path and a query, and `Connection::allows` holds each to the paths `plugin.toml` lists (`*` is one part of a path) before anything is sent. So what a plugin may ask, and whether it can change anything, is read from its manifest. The card and the plugin's row say each host; **Connects to Your Own Server** stands for a connection with no `address`.
- **A token is sent to one address:** the one in `plugin.toml`, or the one the user gave with it. Over HTTPS, or plain http to this computer and private addresses (`net::own_address`; not the link-local ones, where cloud machines find their keys). It goes in `Authorization: Bearer`, and in the connection's `header` if it names one; or, for a service that looks for it in the JSON it is sent, in the field `field` names and in no header. Whether a token is taken is seen by asking for the first path of `get` with nothing to fill in, or by sending `probe` to the first such path of `post`; `refused` lists what a service says that refuses one with status 200. Plain http goes straight there, past any proxy. No redirect is followed, and the token is taken out of an answer that repeats it.
- **Tokens are kept** in `<data>/plugins/tokens.json`, mode 0600, by plugin and address (for a server of the user's own, by plugin and connection, with its address). A token goes with its plugin, and with its connection when a new version no longer lists it. They are never put in a log, a message or a page.
- **Connecting** asks the first `get` path without `*`. 401 refuses the token, and for the user's own server so does 403: there the first path is one only the right key is let read. An answer that is not JSON says the service is not at that address.
- **An update by itself** may not widen a connection: `Manifest::connects_within` asks for the same hosts and no path the last version did not have.
- **Limits:** 100 requests a run, six at a time, 30 s each within the run's own time, 4 MiB an answer. In `plugin_try` nothing is connected, so an agent's untried code reaches nothing.

### Runtime

- **Engine:** one per window, made the first time the window runs a plugin, with its own 10 ms epoch thread. Cranelift, component model, epoch interruption, and a 1 MiB wasm stack.
- **Compile cache:** compiled code is cached by `(sha256 of the file, Engine::precompile_compatibility_hash)` under `<data>/plugins/compiled/`, written atomically into Clew's private data folder. That folder is the trust boundary, since loading compiled code is code execution. A plugin is compiled the first time it runs, and the cache is shared by every window. A later load is a deserialize: about 0.4 ms for a small plugin.
- **Each run is checked against the record first:** a plugin turned off, removed or replaced since the window read its list (in another window, or another copy of Clew) is not run, from the copy the window keeps loaded either. Every window reads the list again when one changes it.
- **Calls are stateless:** each call gets a new `Store` and instance from a cached `InstancePre` (about 12 µs). Nothing leaks between calls, a crashed call takes nothing down with it, and calls run in parallel on blocking threads. State a plugin wants to keep goes through `host.save`.
- **Limits per call:** memory, counting every memory and table the plugin grows (and at most 64 modules instantiated, 16 memories and 64 tables, where a plugin Clew builds has 3, 1 and 2), and a deadline enforced by a 10 ms epoch ticker; a window whose ticker cannot start runs no plugin. A wait in WASI's clock (`thread::sleep`, a poll) ends at the deadline too, and a call that waited until then has used its time up. A command gets 256 MiB and 30 s, and so does a sidebar view; a graph gets 512 MiB and 60 s. The user can stop a command sooner: the same tick interrupts it, and a wait ends within 50 ms. A trap, a deadline or an exhausted limit becomes a sentence the user can read: "TODOs: By author did not finish: it took longer than 30 s and was stopped". It stands on the status bar with Try again and a way to the plugin's log.
- **What a call answers is capped as it is read:** at most 64 MiB is copied out of the plugin's memory per call (wasmtime's hostcall fuel), so a plugin cannot make Clew allocate more than that by naming the same bytes many times. Past it the call stops, and says so: "its answer was larger than Clew takes from a plugin".
- **Output is capped and checked before it is drawn:** 500 blocks and 10 000 rows per view, 4 MiB of text per page (what is past it is left out, and the page says so), a diagram's 16 groups, 8 columns, 300 cards and 1500 lines (a card of a group past the sixteenth is left out with its lines, and the page says so), 4000 graph nodes and 20 000 edges, lines cut at 1 KiB and text blocks at 64 KiB, a run's log kept to 1000 lines, and locations confined to the project (`confine::check_lexical`).

Measured on the prototype (wasmtime 48, a 47 KB plugin): 28 ms to compile, 0.4 ms to load from the cache, 12 µs to instantiate, 0.12 µs per empty call, and 14 ms to pass 10 MB of text in and count its lines.

### The registry

`clew_plugin::registry` reads one file, `index.json`, from the registry's `index` branch. The registry's own workflow makes it from the entries, reading each plugin's `plugin.toml` from its file. It needs no Clew for that, so a plugin made for a later Clew is listed all the same. It does not check that the file loads, or that its code keeps to the permissions listed: Clew does, before it installs one.

- **The index** has a format number; an index of a later format is refused with words that say to update Clew. An entry out of form is left out and the others stand: an id `plugin.toml` would not take, a line too long or with control characters, a repository not on GitHub, a file not under that repository, or a digest that is not one. Reading it takes at most 8 MiB and 30 seconds. The last one read is kept in `<data>/plugins/registry.json`.
- **A listed file** is taken only if its SHA-256 is the one listed, and its manifest's id and version are too. It then goes the way of a file the user picked: `inspect`, the card, the store. So the index decides what is listed and what its row says, never what is approved.
- **An update** is only for a plugin that came from the registry, to a later version this Clew's plugin API runs. A plugin of your own with a listed id is never offered one; installing the listed one asks to *replace* yours.
- **Updating with nobody asked** (`App::update_unasked`) follows each reading of the list: when Clew starts, once a process and only if a plugin is to be kept up to date, and when Settings → Plugins opens. `Record::may_update` is the rule: `auto_update` is on, the origin is the registry's and from the same repository, the name is the same (as written, and in the reader's language), the version is later, and the permissions needed are among those granted. It is judged first from the listing, to know what to download, and again from the file itself under the store's lock (`store::update`), so neither a listing that says less than its file nor a change made meanwhile gets past it. The new version is compiled before it takes the old one's place, so one that does not load replaces nothing. A version that could not be installed this way is left to the user: **Update** on its row, and the reason on stderr.
- **Where a plugin came from** is kept in `plugins.toml` as a file's address (`file = "https://…"`), not as a word of its own: an older Clew can't read a list with an origin it doesn't know, and would run none of its plugins.
- `CLEW_PLUGIN_REGISTRY` names another index, for a registry of one's own and for tests.

### Trust

The design follows the language-server approval Clew already has.

- **Fingerprint:** `sha256(length_prefixed(["clew-plugin/1", sha256(file)]))`, using the proved encoding in `clew_rules::fingerprint`. The file carries the manifest, so the fingerprint covers the code, the name and the declared contributions together.
- **Record:** `<data>/plugins.toml` holds, per plugin id, its fingerprint, the permissions approved, whether it is on, whether it updates automatically, what the user set its settings to, and a copy of its manifest, so the palette is ready at startup without reading any plugin. Of the settings it keeps only those not at their defaults; a value the installed version no longer takes (a choice since removed, a number out of bounds) counts as not set. It is a file of its own rather than a table in `trust.toml`, because Clew 0.14 and older drop a table they don't know when they rewrite that one. It is read and written by the rule of all Clew's files (`clew_core::kept`), under a lock of its own.
- **The approved copy:** on approval, the bytes the user saw are copied to `<data>/plugins/installed/<fingerprint>.wasm` (mode 0400). Clew runs that copy only, and checks its digest each time it loads it. So a rebuild after approval cannot change what runs: a new build is a new fingerprint and a new question, and only `store::update`, by the rule above, puts a new one in place without it.
- **The question:** asked only by the GUI, through `Questions<T>`, with the 500 ms answer delay and the `may_allow` check the other consent cards use. The card, centred over the window, names the plugin, its description, and in one table its permissions, where it came from (the agent in Ask or an MCP client by the name it gave, the repository of one from the registry, or the file you picked), its version, then what it adds (a row for each place it adds to, with the keys a command would have). The table scrolls where the window is too small for it, so what is approved comes first and the answers are always there. What no plugin may do is behind the ⓘ beside **Permissions**, and for a plugin from the registry, so is that Clew keeps it up to date and asks first if a new version wants to do more. On an update, a permission the last version did not have is marked "Newly requested". A headless path such as `clew-server mcp` never approves anything. It files a request (below), and the GUI asks.

### Building

A plugin's source is `plugin.toml` plus `src/*.rs`, under `<data>/plugins/source/<id>/`. Plugins are yours, not a project's, so their source lives outside the project.

- **Clew writes `Cargo.toml` itself**, from `plugin.toml`: crates.io dependencies by version only, `crate-type = ["cdylib"]`, a release profile, `build = false`, and none of cargo's automatic targets. So there is no `build.rs`, no `[patch]`, no path or git dependency, and no profile setting a plugin could use to run code. A dependency may not be named like the plugin itself. The source is copied into a clean build folder. Only `.rs` files under `src/` are copied, along with `plugin.toml` and `Cargo.lock`, with no symlinks and size caps. A `.cargo/config.toml` or `rust-toolchain.toml` in the source has no effect.
- **The toolchain is called by absolute path:** `cargo` and `rustc` (`RUSTC`), with a neutral working folder and a `CARGO_TARGET_DIR` of each plugin's own (`<data>/plugins/build/targets/<id>`), so what a build compiled and read is checked as that build's, and a build refused removes only its own. It needs Rust 1.82 or later with the `wasm32-wasip2` target: the user's own, or Rust Clew installs for itself under `<data>/plugins/rust` (Settings → Plugins sets either up in one click; the installer is checked against its published SHA-256 before it runs). One window sets Rust up or removes Clew's own at a time, under an exclusive lock on `<data>/plugins/rust.lock`; another window waits for it to be let go, then looks again, and an agent's build meanwhile is told to build again when it is done. Holding the lock, setup first checks whether Rust is ready already, so an install offered before another window finished does nothing; and when a window ends a setup or a removal, the other windows look again.
- **What the build is told of the environment:** only what finding the toolchain, its homes and the linker needs (`PATH`, `HOME`, `CARGO_HOME`, `RUSTUP_HOME`, the temporary folder, and on Windows the system's and Visual Studio's folders). Nothing that steers a build (`RUSTFLAGS`, wrappers, another target folder or toolchain), and nothing of the user's: a key in a variable is not there for `env!` to read. On Nix, of its variables only those its compiler wrapper reads (`NIX_CC`, `NIX_CFLAGS_COMPILE` and the like) are passed, not `NIX_CONFIG`, which can hold tokens. A cargo configuration of the user's (`~/.cargo/config.toml`, or one in a folder above the build) gives a plugin's build no flags, no wrapper, no variables and no other build folder: `CARGO_ENCODED_RUSTFLAGS`, `RUSTC_WRAPPER` and `RUSTC_WORKSPACE_WRAPPER` are set empty, which comes before any flags or wrapper it sets; the build folders are set (`CARGO_TARGET_DIR`, `CARGO_BUILD_BUILD_DIR`, and `CARGO_BUILD_DEP_INFO_BASEDIR` for cargo's copies of the dep-info files), so what rustc writes and reads stays in the plugin's own, checked; each variable its `[env]` would set, and the build is not given already, is set empty, which comes before `[env]`; and one it forces (`force = true`) refuses the build, naming the file. The rest of it is the user's own and still applies (a linker, a mirror in place of crates.io). The network's settings (proxies, certificates) go only to `cargo fetch`, which downloads and runs nothing. `cargo metadata` and `cargo build` then run `--offline`.
- **Dependency policy:** before building, `cargo metadata` lists every package that has a build script or is a proc macro. Each must be on a short list of widely used crates (`serde`, `serde_core`, `serde_derive`, `serde_json`, `proc-macro2`, `quote`, `syn`, the ICU4X derives and data crates `url` needs, …), or the build is refused with the crate's name and why. Rust's compiler runs no code it compiles; build scripts and proc macros do, so they are what the list guards. The plugin's own crate and the SDK are recognised by being the local packages Clew wrote, not by name, so a crates.io crate named like either is checked like any other. No proc macro on the list can put a macro's name together from parts (`paste` can, so it is not on it).
- **What the compiler may read:** `include_str!`, `include_bytes!`, `include!`, `env!`, a module's `#[path]` and the like make the compiler read files and variables, and what it reads could come back in a message or in what `plugin_try` shows. Two checks keep it to the plugin and the packages it uses.
  - *Before cargo runs*, Clew reads the code's tokens. The plugin's own code may use none of them (it reads the project through `project`, and has no environment), nor hand one to a derive in an attribute's string (`#[serde(bound = "…")]` is code to serde). A dependency may not name a file outside its own package (or outside what an allowed build script wrote in `OUT_DIR`), read from a folder a variable names (`HOME`, `CARGO_HOME`, …), hide a read in an attribute's string, or have a file that links out of its package; it is refused naming the file and the line. A dependency's verdict is kept per crates.io version, so it is read once.
  - *After the compiler runs*, before anything it said is used, Clew reads what it says it read: the dep-info file rustc writes for every crate it compiles (each file it read for the crate's source, through whatever macro), and every file its messages point into. A file outside the plugin, the packages cargo's metadata lists, the build's own folder and the toolchain's library (`lib/rustlib`, and its sources in `lib/rustlib/src/rust` where a link there leads) refuses the build, naming the file and the crate whose compiling read it; a file is compared with those folders as the system resolves both, links followed, so a folder reached through a link is still its own and a link out of one is not. Nothing the compiler said is passed on, and what it compiled is removed. This is what settles what the tokens cannot: a path a macro puts together (as zerocopy's `include_value!` does), an include renamed or handed to a macro, an attribute a macro builds from its input. A crate whose compiling failed without writing its own dep-info file this build, one named after it that names first the file it is compiled from, stopped before it said what it read (a bracket left open, a statement where an item goes, a macro's recursion's end), and a message of its from before the stop could hold what it read (a `compile_error!` handed an include, then an endless macro). Then nothing the compiler said is passed on either. For the plugin itself the agent is told, in Clew's own words made of its own code only, of a bracket of its files that does not pair up, or what Clew finds does not parse where the compiler stopped (in a file of up to 8,000 tokens, several hundred lines), or else only where it stopped; for a crate it uses, which one failed. A dep-info file of an earlier build, of another crate of the same name, or of another crate that read its file too, does not count for it. A library a `#[link]` names is not in a dep-info file, so its name and modifiers must be plain strings: a name with a path in it, or `+verbatim` (which reads the name as written), is refused before cargo runs. A build stopped before this check (cancelled, out of time, Clew closed) leaves a mark in its folder, and the next build starts from nothing; so does a build refused whose folder could not all be removed.
- **What the agent sees:** a build runs with `--message-format=json`. Errors come back as the compiler's own rendered messages, without colour, at most 20 of them, file paths relative to the source — once the compiler said what it read and nothing of it was outside (above); else Clew's own words. Success comes back as the derived permissions and contributions. The build then embeds the manifest section and inspects the component exactly as an install would. If the imports and the manifest disagree, the build fails.
- The build has a deadline (10 minutes for a first build, which downloads crates) and can be cancelled. Its process group is killed on either. One build of a plugin runs at a time: another (another window's, another agent's) waits for it, and stops waiting when cancelled. If the Rust it builds with is removed meanwhile (Clew's own, from another window), the build says so rather than passing on what cargo said of a missing file.

### Authoring tools

The same tools serve Clew's Ask agent and every ACP agent:

| Tool | |
|---|---|
| `plugin_guide` | The guide: the API, the manifest, the SDK, examples, and what is refused and why. |
| `plugin_new` | Make a plugin's source from a template: `plugin.toml` and `src/lib.rs`. |
| `plugin_files` | List a plugin's source files. |
| `plugin_read` | Read a file of a plugin's source. |
| `plugin_write` | Write a file of a plugin's source, confined to its folder (the Ask agent has no other way to write). |
| `plugin_build` | Build it. Returns compiler messages or what the plugin is. |
| `plugin_try` | Run one of its commands, or build one of its graphs or sidebar views, of the build of its source as it is now, on the open project, with its declared permissions (read and git only: nothing is connected) and nothing approved. The result goes back to the agent, not to the screen. That is safe without asking: the agent can already read the project with its own tools, and a plugin being tried reaches no service to send anything to. |
| `plugin_install` | Ask the user, in Clew, to install the build. Waits for the answer. The very build already installed is not asked about again: the agent is told so (and whether the user turned it off). |
| `plugin_status` | Whether a plugin is installed, at which version, and whether it is on. |

A build records which source it was built from (a digest of `plugin.toml` and the Rust files under `src/`), with a digest of the file it made, so a file and a record of two different builds, read while one is written, never pass as one. `plugin_try` and `plugin_install` use a build only while its source is still that: after a write to the source, or a build that failed, they ask the agent to build again, so the user is never offered the previous build as an "update" in place of what the agent just wrote.

For the Ask agent these are client-side tools (like the window tools), run by the GUI. Its `plugin_install` shows the consent card over the window, as an MCP client's does. For ACP agents and any other MCP client, `clew-server mcp` serves them from the same code. It builds itself, and files `plugin_try` and `plugin_install` as requests in `<data>/plugins/requests/`, naming the client as `initialize` named it. The GUI watches that folder; one window claims a request by renaming it, runs the try or asks the question, and writes the answer the tool is waiting for. A try is claimed only by a window with that project open on this machine, matched by its canonical path; a request no window takes within 8 seconds (Clew is not open, or no window has the project) is given up at once; a try taken waits 90 seconds for its result, an install 15 minutes for the user; and a request no window answered is withdrawn with a sentence saying why and what to ask the user. The tools that write, build or ask for an install say they are not read-only (`readOnlyHint: false`), so a client asks before them; the code tools and the plugin tools that only read say they are.

### Views

A plugin's `view` becomes a native page over the code, like Weak Spots. Each block maps to Clew's own widgets:

- Rows are `ui::button` with `heard::said`, so the keyboard ring, jump badges and voice reach them with no extra work.
- What is drawn on a canvas instead (a table's rows, tiles, a diagram's cards) offers each place a press goes somewhere to jump mode and to the voice itself (`jump::spots`, `heard::row`).
- Markdown goes through Clew's renderer, and code through its highlighter.
- Plugin text is shown as written: plugins carry their own languages (`title` plus `translations = { zh = "…" }` in `plugin.toml`). Clew's catalogs cover only Clew's own words around the page.
- A sidebar view is the same blocks in the sidebar's width (`ui::plugin_side`): rows inset as the sidebar's own are, a place shown as the file's name and line, and a search over it that keeps a tree row's parents and finds a row by its place too. A build still running when its project is left is stopped. What it built is kept while it is built again, so it does not blink. Its state is the project's (`ProjState::side_views`): which build is awaited, of which copy of the plugin, for which files and which file shown. A view not shown is not built; one whose plugin is turned off, removed or updated to a build without it gives the sidebar back to Files.
- A page a row's action opened takes the place of the page shown, keeping where it was scrolled when it is the same page again (a refresh), and starting at the top otherwise. After any command of a plugin ran, its sidebar views are built again: what the command changed is theirs to show.

### Shortcuts and tools

- A plugin's keys live beside Clew's in the keymap (`keymap::Keymap::plugin_chords`). The reader's own choice for a command comes first; then each key a plugin asks for, in the order the plugins were first installed (`Plugins::in_order`; `plugins.toml` keeps when, through updates, as `first_installed`), where it is a command's chord (⌘, ⌥ or ⌃ in it), nothing of Clew's has it (no action, no alias other editors use, no menu command, no key a text field edits with), and no command before it took it. A key that is not free is simply not given: nothing is asked, and the command is still in the palette. A press is offered to Clew's own keymap first, and to the plugins' only where no sheet holds the keys; a menu that is open is put away and the command runs. A key a command has is held like any other: Settings does not move one of Clew's commands onto it, and says whose it is. Putting a command back on the key its plugin asks for says who has that key, if another command took it meanwhile.
- The reader's choices are saved in `[keymap]` as `plugin:<id>/<command>`, so they outlast an update of the plugin, and its being turned off. Removing the plugin forgets them.
- The tool strip gives the plugins one group, after the Run tools. When the strip is too short, Explain All and its neighbours fold into the ⋯ menu first, then the plugins' group, which stands at the menu's head, then the Run tools.

### Testing

- **Component fixtures:** `views`, `git-log` and `service`, in `crates/clew-plugin/fixtures/`, built by Clew's own builder and checked in with their sources' digest, so CI needs no wasm target and a test catches a fixture out of date. `views` has a command for each case the runtime must handle: every block of a page, a read of the project, a path that tries to leave it, its own store, a loop that never ends, a sleep, one that allocates without limit, a panic, output without end, and calls in parallel. `git-log` needs the git permission. `service` asks services it is connected to. `fixtures/api-0.1/` to `fixtures/api-0.4/` hold the fixtures of those versions as they were built then, never built again, so tests prove that plugins of each still load and run. `views` also has three sidebar views (one built, one with nothing to show, one that crashes) and rows that run commands. To build them again (Rust with the `wasm32-wasip2` target): `cargo test -p clew-plugin --test plugins -- --ignored`.
- **Tests:** the manifest and its section; permission derivation; a plugin not linked without a permission it needs, and a manifest that hides one refused; deadlines, stopping and memory limits; output caps and confinement; the store (approve, update, turn off, remove, a tampered copy refused); the registry (an index read, one out of form, a file that is not the one listed, the copy kept for offline, and an update with nobody asked, installed only where nothing approved changes); settings (the manifest's rules, what the user set kept through updates, what a run is told, and the views built again); the build (a fake `cargo` proves the arguments, the environment and the configuration it is not given, and that what the compiler read outside the build is refused with nothing of it kept, a build stopped before the check included; with Rust and the target installed, the ignored tests build the fixtures and a plugin using popular crates, zerocopy among them, and see reads a macro puts together refused by a real compiler); the GUI (the palette lists a plugin's commands, a page draws every block, and the consent card asks, waits and records).
- **Proofs:** the `may_link` rule in Lean, with the Rust source extracted by Aeneas like the rules in `docs/verification.md`.

### Status

1. **Shipped:** the runtime, commands and views, sidebar views, rows that run commands (pages a plugin updates in place), boards of panels and charts of numbers, shortcuts and tools on the tool strip, graphs in Project Graphs, the store and consent, Settings → Plugins (log, Copy log, Ask to fix it), install from a file, the plugin registry and updates from it, plugin settings, the build and its dependency policy, Rust set up in one click, the authoring tools for Ask, ACP and MCP clients, and the guide.
2. **Next:** checks and Ask tools.
3. **Later:** plugins next to a remote project's files (wasmtime in `clew-server`, behind a request of its own), plugins a project shares in `.clew/plugins/` (still approved by each user), and the AI provider as a permission, asked for by name and metered like Clew's own use.

### Costs

- **Size:** wasmtime with Cranelift adds about 15–20 MB to `clew`, and a few minutes to a release build.
- **Toolchain:** making plugins needs Rust with the WebAssembly target: about 700 MB when Clew installs Rust for itself, about 100 MB to add the target to a Rust you have. Running plugins needs nothing.
- **First build:** the first build of a plugin downloads the crates it uses. Later builds of any plugin reuse them.
