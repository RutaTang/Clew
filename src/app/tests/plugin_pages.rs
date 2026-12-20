//! A plugin's page of panels: its search, what is pressed on it, and the way
//! back from the page a press led to. Run against Clew's test plugin
//! (`views`), as built; and the blocks it may be made of, drawn at every
//! size with numbers that are none.

use super::plugin_places::{says, send, side, with_views};
use super::*;
use crate::app::plugins::{Again, PluginMsg, PluginPage, Pressed, SideStatus, Then};
use clew_plugin::runtime::*;

/// Run the test plugin's `command` as a row of its page does.
fn run(app: &mut App, command: &str, input: &str) {
    let again = Again {
        id: "views".into(),
        command: command.into(),
        input: Some(input.into()),
        at: None,
        context: None,
        row: true,
        shows: false,
    };
    send(app, PluginMsg::RunAgain(again));
}

fn page(app: &App) -> &PluginPage {
    app.proj.plugin_page.as_ref().expect("a page is shown")
}

fn title(app: &App) -> &str {
    &page(app).view.title
}

/// What the page shown was run with.
fn input(app: &App) -> &str {
    let again = page(app).again.as_ref().expect("run again");
    again.input.as_deref().unwrap_or_default()
}

/// The place of the page's first table among its blocks.
fn table_at(app: &App) -> usize {
    all_blocks(&page(app).view)
        .position(|block| matches!(block, Block::Table(_)))
        .expect("a table")
}

/// A page is searched at its head: what is typed finds the plugin's rows,
/// the arrows walk them, and Return does what the row does.
#[test]
fn a_page_is_searched_at_its_head() {
    let data = clew_core::testutil::TempDir::new("plugin-page-search");
    let _env = data_dir_override(data.path());
    let mut app = scanned_app("plugin-page-search");
    with_views(&mut app, data.path());
    assert!(!app.page_search_on_screen(), "no page is shown");
    run(&mut app, "board", "");
    assert_eq!(title(&app), "Moutai");
    assert!(app.page_search_on_screen());
    assert!(says(&app, "Search Stocks"));
    // What it would find is nowhere on the page.
    assert!(!says(&app, "Wuliangye"));

    let found = |app: &App| page(app).search.found.clone();
    send(&mut app, PluginMsg::PageSearch("stock".into()));
    assert_eq!(found(&app), [0, 1], "by what kind they are");
    assert!(says(&app, "Wuliangye"));
    for (down, at) in [(true, 1), (true, 1), (false, 0), (false, 0), (true, 1)] {
        send(&mut app, PluginMsg::PageSearchStep(down));
        assert_eq!(page(&app).search.at, at);
    }
    // Return: the row's own command, given what the row gives it; the field
    // is emptied, and its list goes.
    send(&mut app, PluginMsg::PageSearchGo(None));
    assert!(app.status.contains("Said"), "{}", app.status);
    assert!(page(&app).search.typed.is_empty() && found(&app).is_empty());
    assert_eq!(title(&app), "Moutai", "it only answered in words");

    send(
        &mut app,
        PluginMsg::PageSearch("nothing of the kind".into()),
    );
    assert!(found(&app).is_empty());
    assert!(says(&app, "No Matches"));
    // Return with nothing found does nothing.
    app.status.clear();
    send(&mut app, PluginMsg::PageSearchGo(None));
    assert!(app.status.is_empty());
    // Spaces alone are no search.
    send(&mut app, PluginMsg::PageSearch("  ".into()));
    assert!(!says(&app, "No Matches"));

    // The field and its list, with keys: typed into, walked and gone from.
    let mut window = iced_test::simulator(crate::ui::view(&app));
    window.click("Search Stocks").ok();
    drop(window);
    send(&mut app, PluginMsg::PageSearch("wu".into()));
    assert_eq!(found(&app), [1]);
    let mut window = iced_test::simulator(crate::ui::view(&app));
    window.click("Wuliangye").expect("the row found is pressed");
    let pressed: Vec<Message> = window.into_messages().collect();
    assert!(
        pressed
            .iter()
            .any(|m| matches!(m, Message::Plugin(PluginMsg::PageSearchGo(Some(0))))),
        "{pressed:?}"
    );
}

/// A panel's search leaves the rows that have what is typed, its columns
/// where they were; with none left, it says so.
#[test]
fn a_panels_search_leaves_the_rows_that_match() {
    let data = clew_core::testutil::TempDir::new("plugin-panel-search");
    let _env = data_dir_override(data.path());
    let mut app = scanned_app("plugin-panel-search");
    with_views(&mut app, data.path());
    run(&mut app, "board", "");
    let panels = page(&app).view.board.as_ref().unwrap().rows.iter();
    let panels = panels.flat_map(|row| row.columns.iter().flat_map(|c| &c.panels));
    let movers = panels
        .clone()
        .position(|panel| panel.title == "Movers")
        .unwrap();
    assert!(panels.clone().nth(movers).unwrap().search == "Search Movers");
    let table = table_at(&app);
    let kept = |app: &App| {
        let words = page(app).narrowed.get(&movers).cloned().unwrap_or_default();
        let words = crate::ui::search_words(&words);
        let block = all_blocks(&page(app).view).nth(table).unwrap();
        crate::ui::narrowed_rows(block, &words)
    };
    assert_eq!(kept(&app), Some(vec![0, 1]));
    send(&mut app, PluginMsg::PanelSearch(movers, "site".into()));
    assert_eq!(kept(&app), Some(vec![1]));
    send(&mut app, PluginMsg::PanelSearch(movers, "no such".into()));
    assert_eq!(kept(&app), None);
    // The same page run again keeps what is typed, another has none of it.
    run(&mut app, "board", "Week");
    assert_eq!(page(&app).narrowed[&movers], "no such");
    run(&mut app, "table", "users");
    assert!(page(&app).narrowed.is_empty());
}

/// A press on a heading puts a table's rows in that column's order, and one
/// more the other way round; run again, the page keeps it.
#[test]
fn a_press_on_a_heading_puts_a_table_in_order() {
    let data = clew_core::testutil::TempDir::new("plugin-page-sort");
    let _env = data_dir_override(data.path());
    let mut app = scanned_app("plugin-page-sort");
    with_views(&mut app, data.path());
    run(&mut app, "board", "");
    let block = table_at(&app);
    let order = |app: &App| page(app).sorts.get(&block).map(|(_, rows)| rows.clone());
    assert_eq!(order(&app), None);
    send(&mut app, PluginMsg::Sort { block, column: 0 });
    assert_eq!(order(&app), Some(vec![1, 0]), "by name");
    send(&mut app, PluginMsg::Sort { block, column: 0 });
    assert_eq!(order(&app), Some(vec![0, 1]));
    // Of numbers the largest is looked for: it is first.
    send(&mut app, PluginMsg::Sort { block, column: 1 });
    assert!(page(&app).sorts[&block].0.down);
    // A place that is no table, or has no such column, is not a panic.
    for (block, column) in [(0, 0), (999, 0), (block, 99)] {
        send(&mut app, PluginMsg::Sort { block, column });
    }

    // How much of a plot is seen is kept the same.
    let plot = all_blocks(&page(&app).view)
        .position(|block| matches!(block, Block::Plot(_)))
        .unwrap();
    let span = |app: &App| {
        let Some(Block::Plot(shown)) = all_blocks(&page(app).view).nth(plot) else {
            panic!("a plot");
        };
        page(app).span_of(plot, shown)
    };
    assert_eq!(span(&app), 1, "the one the plugin says");
    send(
        &mut app,
        PluginMsg::Span {
            block: plot,
            span: 0,
        },
    );
    assert_eq!(span(&app), 0);
    run(&mut app, "board", "Week");
    assert_eq!(span(&app), 0);
}

/// A choice, a tool or a panel runs the command its action names; one that
/// is not ready, or not there, does nothing.
#[test]
fn what_is_pressed_on_a_page_runs_its_command() {
    let data = clew_core::testutil::TempDir::new("plugin-page-press");
    let _env = data_dir_override(data.path());
    let mut app = scanned_app("plugin-page-press");
    with_views(&mut app, data.path());
    run(&mut app, "board", "");
    send(&mut app, PluginMsg::Press(Pressed::Choice(None, 1)));
    assert_eq!((title(&app), input(&app)), ("Moutai", "Week"));
    send(&mut app, PluginMsg::Press(Pressed::Tool(None, 0)));
    assert!(app.status.contains("Said"), "{}", app.status);
    for nothing in [
        Pressed::Choice(None, 9),
        Pressed::Choice(Some(99), 0),
        Pressed::Tool(Some(0), 4),
        Pressed::Panel(0),
        Pressed::Panel(99),
    ] {
        app.status.clear();
        send(&mut app, PluginMsg::Press(nothing));
        assert!(app.status.is_empty(), "{nothing:?}: {}", app.status);
    }
    // Drawn, the one that is chosen and the one that cannot be pressed.
    for words in [
        "Day",
        "Week",
        "Moutai",
        "600519.SH, Liquor",
        "No Announcements",
    ] {
        assert!(says(&app, words), "{words}");
    }

    // Two choices, one right after the other: the second is what is wanted,
    // and what is shown.
    let first = app.update(Message::Plugin(PluginMsg::Press(Pressed::Choice(None, 0))));
    let second = app.update(Message::Plugin(PluginMsg::Press(Pressed::Choice(None, 1))));
    assert_eq!(in_line(&app), ["board Week"]);
    assert!(app.plugins.awaited().unwrap().is_given(Some("Week")), "lit");
    settle(&mut app, second);
    settle(&mut app, first);
    assert!(app.plugins.running.is_none() && in_line(&app).is_empty());
    assert_eq!(input(&app), "Week");

    // And a third lets the second go, once that one is on its way.
    let press = |n| Message::Plugin(PluginMsg::Press(Pressed::Choice(None, n)));
    let first = app.update(press(1));
    settle_none(app.update(press(0)));
    let ended = run_task(first);
    let on_its_way = Task::batch(ended.into_iter().map(|message| app.update(message)));
    assert!(app.plugins.running.is_some() && in_line(&app).is_empty());
    let stop = app.plugins.stop.clone().expect("it can be stopped");
    settle_none(app.update(press(1)));
    assert!(stop.load(std::sync::atomic::Ordering::Relaxed), "let go");
    settle(&mut app, on_its_way);
    assert_eq!(input(&app), "Week");
}

/// What waits for the run under way, in order: each command, and what it is
/// given.
fn in_line(app: &App) -> Vec<String> {
    let waiting = app.plugins.presses.waiting.iter();
    let said = |run: &Again| format!("{} {}", run.command, run.input.as_deref().unwrap_or(""));
    waiting.map(|press| said(&press.run)).collect()
}

/// `task` asks for nothing: what was pressed waits.
fn settle_none(task: Task<Message>) {
    assert!(run_task(task).is_empty());
}

/// Press row `row` of the list on the page shown, and no more: what it runs
/// is under way.
fn press_row(app: &mut App, row: usize) -> Task<Message> {
    let is_list = |block: &Block| matches!(block, Block::Items(_));
    let block = all_blocks(&page(app).view).position(is_list);
    let block = block.unwrap_or_else(|| table_at(app));
    app.update(Message::Plugin(PluginMsg::Open { block, row }))
}

/// Back, as the header's button and its key go.
fn go_back(app: &mut App) {
    let back = app.update(Message::Reading(ReadingMsg::GoBack));
    settle(app, back);
}

/// What changes something is run to its end, and what is pressed meanwhile
/// is done after it, in its turn: neither is lost, nor is what either said.
#[test]
fn what_is_pressed_meanwhile_waits_its_turn() {
    let data = clew_core::testutil::TempDir::new("plugin-press-waits");
    let _env = data_dir_override(data.path());
    let mut app = scanned_app("plugin-press-waits");
    with_views(&mut app, data.path());
    let press = |pressed| Message::Plugin(PluginMsg::Press(pressed));

    // A tool that says something, and two choices: it says it, and of the
    // choices the second is shown.
    run(&mut app, "board", "");
    let said = app.update(press(Pressed::Tool(None, 0)));
    let stop = app.plugins.stop.clone().expect("it can be stopped");
    settle_none(app.update(press(Pressed::Choice(None, 0))));
    settle_none(app.update(press(Pressed::Choice(None, 1))));
    settle_none(app.update(press(Pressed::Choice(None, 1))));
    assert_eq!(in_line(&app), ["board Week"]);
    assert!(!stop.load(std::sync::atomic::Ordering::Relaxed));
    settle(&mut app, said);
    assert!(app.status.contains("Said"), "{}", app.status);
    assert_eq!(input(&app), "Week");

    // A choice, and the tool while it is on its way: both.
    app.status.clear();
    let week = app.update(press(Pressed::Choice(None, 0)));
    settle_none(app.update(press(Pressed::Tool(None, 0))));
    assert_eq!(in_line(&app), ["say "]);
    settle(&mut app, week);
    assert!(app.status.contains("Said"), "{}", app.status);
    assert_eq!(input(&app), "Day");

    // One that fails: that stands, whatever the next does.
    run(&mut app, "row", "users/2");
    let failing = press_row(&mut app, 3);
    settle_none(press_row(&mut app, 0));
    settle(&mut app, failing);
    assert_eq!(title(&app), "Table users");
    let notice = app.failure_notice.as_ref().expect("it is said");
    assert!(notice.said.contains("did not finish"), "{}", notice.said);
    assert!(app.plugins.failed.contains("views"));
    // Until one of its own accord works.
    run(&mut app, "row", "users/2");
    assert!(app.failure_notice.is_none() && app.plugins.failed.is_empty());

    // Stopped, what waits is not run either.
    let said = press_row(&mut app, 1);
    settle_none(press_row(&mut app, 0));
    send(&mut app, PluginMsg::StopRun);
    settle(&mut app, said);
    assert!(in_line(&app).is_empty() && app.plugins.running.is_none());
    assert_eq!(title(&app), "Row users/2");

    // Nor is it in another project.
    let said = press_row(&mut app, 1);
    settle_none(press_row(&mut app, 0));
    let other = fixture_project("plugin-press-waits-other");
    scan_synchronously(&mut app, other);
    assert!(in_line(&app).is_empty() && app.plugins.awaited().is_none());
    settle(&mut app, said);
    assert!(app.proj.plugin_page.is_none() && app.plugins.running.is_none());
}

/// Back, the page's × or a file opened lets go of a page on its way; what
/// changes something is done, and takes the place of nothing read since.
#[test]
fn a_page_left_is_left_for_good() {
    let data = clew_core::testutil::TempDir::new("plugin-press-left");
    let _env = data_dir_override(data.path());
    let mut app = scanned_app("plugin-press-left");
    with_views(&mut app, data.path());
    let let_go = |app: &App| {
        let stop = app.plugins.stop.as_ref().expect("it can be stopped");
        stop.load(std::sync::atomic::Ordering::Relaxed)
    };

    run(&mut app, "board", "");
    run(&mut app, "table", "users");
    app.status.clear();
    let row = press_row(&mut app, 0);
    assert!(!let_go(&app));
    go_back(&mut app);
    assert!(let_go(&app) && app.plugins.awaited().is_none());
    settle(&mut app, row);
    assert_eq!(title(&app), "Moutai", "the page gone back to stays");
    assert!(app.status.is_empty(), "{}", app.status);
    assert!(app.can_step_pages(true), "and the way forward");

    // Pressed there while what was let go is ending: it is run.
    let task = app.update(Message::Reading(ReadingMsg::GoForward));
    settle(&mut app, task);
    let row = press_row(&mut app, 0);
    go_back(&mut app);
    let week = Message::Plugin(PluginMsg::Press(Pressed::Choice(None, 1)));
    settle_none(app.update(week));
    settle(&mut app, row);
    assert_eq!((title(&app), input(&app)), ("Moutai", "Week"));

    // Closed: nothing comes back.
    run(&mut app, "table", "users");
    let row = press_row(&mut app, 0);
    send(&mut app, PluginMsg::ClosePage);
    settle(&mut app, row);
    assert!(app.proj.plugin_page.is_none());

    // What changes something is not stopped: the page it shows is in the
    // place of the same one, and no file is opened over what is read now.
    run(&mut app, "table", "users");
    run(&mut app, "row", "users/2");
    let table = press_row(&mut app, 0);
    let serial = page(&app).serial;
    go_back(&mut app);
    assert!(!let_go(&app));
    let shown = page(&app).serial;
    settle(&mut app, table);
    assert_eq!(title(&app), "Table users");
    assert_eq!(page(&app).serial, shown, "the same page, made anew");
    assert!(app.can_step_pages(true) && !app.can_step_pages(false));
    let task = app.update(Message::Reading(ReadingMsg::GoForward));
    settle(&mut app, task);
    assert_eq!((title(&app), page(&app).serial), ("Row users/2", serial));
    let code = press_row(&mut app, 2);
    go_back(&mut app);
    settle(&mut app, code);
    assert_eq!(title(&app), "Table users", "no file over it");
    assert!(app.status.contains("is done"), "{}", app.status);
}

/// Searched, what a sidebar finds elsewhere stands under no section's
/// heading: a section is there for its own rows.
#[test]
fn a_sections_heading_is_over_its_own_rows_only() {
    let data = clew_core::testutil::TempDir::new("plugin-side-heading");
    let _env = data_dir_override(data.path());
    let mut app = scanned_app("plugin-side-heading");
    with_views(&mut app, data.path());
    send(&mut app, PluginMsg::ShowSide(side("tables")));
    let shown = app.proj.side_views.get_mut(&side("tables")).unwrap();
    let blocks = &mut shown.page.as_mut().unwrap().view.blocks;
    let items = blocks.iter();
    let items = items.clone().position(|b| matches!(b, Block::Items(_)));
    blocks.insert(items.unwrap(), Block::Heading("File Shown".into()));
    assert!(says(&app, "File Shown"));
    send(&mut app, PluginMsg::SideSearch("bills".into()));
    assert!(says(&app, "invoices") && !says(&app, "File Shown"));
    send(&mut app, PluginMsg::SideSearch("reading".into()));
    assert!(says(&app, "File Shown") && !says(&app, "invoices"));
}

/// An action may ask for a few words first: what is typed goes to its
/// command after what the action itself gives it.
#[test]
fn an_action_asks_for_its_words_first() {
    let data = clew_core::testutil::TempDir::new("plugin-page-ask");
    let _env = data_dir_override(data.path());
    let mut app = scanned_app("plugin-page-ask");
    with_views(&mut app, data.path());
    send(&mut app, PluginMsg::ShowSide(side("tables")));
    let Some(SideStatus::Built(view)) = app.side_status() else {
        panic!("built");
    };
    let index = view.view.blocks.iter();
    let index = index
        .clone()
        .position(|block| matches!(block, Block::Index(_)))
        .unwrap();
    // Not listed, and found by a word it does not show.
    assert!(!says(&app, "invoices"));
    assert!(says(&app, "Search Tables"));
    send(&mut app, PluginMsg::SideSearch("bills".into()));
    assert!(says(&app, "invoices") && !says(&app, "users"));
    send(&mut app, PluginMsg::SideSearch(String::new()));

    send(
        &mut app,
        PluginMsg::SideOpen {
            block: index,
            row: 2,
        },
    );
    let prompt = app.plugins.prompt.as_ref().expect("it asks");
    assert_eq!(prompt.asks, "Table");
    assert!(app.proj.plugin_page.is_none(), "nothing ran");
    send(&mut app, PluginMsg::PromptEdit("orders".into()));
    // Another plugin's command is running: what was typed is kept for when
    // it is over, and nothing is asked that could not be run.
    app.plugins.running = Some("Word count: Count words".into());
    send(&mut app, PluginMsg::PromptRun);
    assert!(app.status.contains("still running"), "{}", app.status);
    let kept = app.plugins.prompt.take().expect("still asked");
    assert_eq!(kept.text, "orders");
    app.status.clear();
    let find = PluginMsg::SideOpen {
        block: index,
        row: 2,
    };
    send(&mut app, find);
    assert!(app.plugins.prompt.is_none(), "nothing to type for");
    assert!(app.status.contains("still running"), "{}", app.status);
    app.plugins.running = None;
    app.plugins.prompt = Some(kept);
    send(&mut app, PluginMsg::PromptRun);
    assert_eq!(title(&app), "Table orders");

    // A row may lead to the web: its address is shown before it is opened.
    send(
        &mut app,
        PluginMsg::SideOpen {
            block: index,
            row: 1,
        },
    );
    let asked = app.plugins.confirm.take().expect("shown first");
    assert_eq!(
        asked.then,
        Then::OpenLink("https://example.com/invoices".into())
    );
    run(&mut app, "board", "");
    let table = table_at(&app);
    send(
        &mut app,
        PluginMsg::Open {
            block: table,
            row: 1,
        },
    );
    let asked = app.plugins.confirm.take().expect("shown first");
    assert_eq!(asked.detail, "https://example.com/moutai");
    assert_eq!(title(&app), "Moutai", "the page stays");
}

/// Back is to the page a press led from, as it was left, and Forward to the
/// one gone back from; closed, there is nothing to go back to.
#[test]
fn back_is_to_the_page_a_press_led_from() {
    let data = clew_core::testutil::TempDir::new("plugin-page-back");
    let _env = data_dir_override(data.path());
    let mut app = scanned_app("plugin-page-back");
    with_views(&mut app, data.path());
    run(&mut app, "board", "");
    // The same page with another part of it is no step.
    run(&mut app, "board", "Week");
    assert!(!app.can_step_pages(false) && !app.can_step_pages(true));
    let table = table_at(&app);
    send(
        &mut app,
        PluginMsg::Sort {
            block: table,
            column: 0,
        },
    );
    send(&mut app, PluginMsg::PageDown(140.0));

    run(&mut app, "table", "users");
    run(&mut app, "row", "users/2");
    assert!(app.can_go_back() && !app.can_step_pages(true));
    let back = |app: &mut App| {
        let task = app.update(Message::Reading(ReadingMsg::GoBack));
        settle(app, task);
    };
    back(&mut app);
    assert_eq!(title(&app), "Table users");
    back(&mut app);
    assert_eq!((title(&app), input(&app)), ("Moutai", "Week"));
    assert!(page(&app).sorts.contains_key(&table), "as it was left");
    assert_eq!(page(&app).down, 140.0);
    assert!(!app.can_step_pages(false) && app.can_go_forward());
    let task = app.update(Message::Reading(ReadingMsg::GoForward));
    settle(&mut app, task);
    assert_eq!(title(&app), "Table users");
    // Another page from here: what was gone back from is let go.
    assert!(app.can_step_pages(true));
    run(&mut app, "row", "users/1");
    assert!(!app.can_step_pages(true) && app.can_step_pages(false));

    // Not while another page covers it, nor once it is closed.
    send(&mut app, PluginMsg::ClosePage);
    assert!(!app.can_step_pages(false) && !app.can_step_pages(true));
    run(&mut app, "table", "users");
    run(&mut app, "board", "");
    app.proj.overview.showing = true;
    assert!(!app.can_step_pages(false));
    app.proj.overview.showing = false;
    assert!(app.can_step_pages(false));
    // Its plugin removed: there is nothing left of it to go back to.
    app.forget_copy_of("views", true);
    assert!(app.proj.plugin_page.is_none() && !app.can_step_pages(false));
}

/// Every kind of block for numbers, of nothing, of one number, of numbers
/// that are none and of more than fit.
fn odd_blocks() -> Vec<Block> {
    let nan = f64::NAN;
    let series = |shape, values: Vec<f64>| Series {
        name: "Net Profit".into(),
        shape,
        ink: Ink::Blue,
        falling: Ink::Green,
        values,
        ..Series::default()
    };
    let shapes = [
        Shape::Line,
        Shape::Area,
        Shape::Columns,
        Shape::Stacked,
        Shape::Dots,
        Shape::Dashed,
    ];
    let mut blocks = Vec::new();
    for values in [
        vec![],
        vec![1.0],
        vec![nan, nan, nan],
        vec![0.0, 0.0, 0.0],
        vec![3.0, nan, -4.0, 2.0],
        vec![1e15, -1e15, 1e-9],
        vec![f64::MIN, f64::MAX, 0.0, 1e30],
    ] {
        let labels = (0..values.len()).map(|n| format!("2026-01-{:02}", n + 1));
        let panes = shapes.iter().map(|shape| Pane {
            series: vec![
                series(*shape, values.clone()),
                series(*shape, values.iter().rev().copied().collect()),
            ],
            ..Pane::default()
        });
        blocks.push(Block::Plot(Plot {
            labels: labels.collect(),
            panes: panes.collect(),
            ..Plot::default()
        }));
        blocks.push(Block::Profile(Profile {
            now: values.first().copied().unwrap_or(nan),
            steps: values
                .iter()
                .enumerate()
                .map(|(n, v)| ProfileStep {
                    level: n as f64,
                    amount: *v,
                })
                .collect(),
            ..Profile::default()
        }));
        // Of many amounts, where it is now not known.
        blocks.push(Block::Profile(Profile {
            now: nan,
            steps: (0..9)
                .map(|n| ProfileStep {
                    level: values.first().copied().unwrap_or(1.0) + f64::from(n),
                    amount: f64::from(n * n),
                })
                .collect(),
            ..Profile::default()
        }));
        blocks.push(Block::Tiles(Tiles {
            tiles: values
                .iter()
                .map(|v| Tile {
                    title: "电力设备 Equipment".into(),
                    text: format!("{v}"),
                    size: v.abs(),
                    value: *v,
                    group: 0,
                    action: None,
                })
                .collect(),
            full: 3.0,
            ..Tiles::default()
        }));
        blocks.push(Block::Figure(Figure {
            value: "1,412.30".into(),
            change: "−0.52%".into(),
            trend: values.iter().map(|v| *v as f32).collect(),
            bars: values.iter().map(|v| *v as f32).collect(),
            base: values.first().map(|v| *v as f32),
            ..Figure::default()
        }));
        blocks.push(Block::Table(Table {
            columns: vec!["A name".into(), "Change".into(), String::new()],
            rows: values
                .iter()
                .map(|v| Row {
                    cells: vec![
                        Cell::from("a name that is far too long to be shown whole in a narrow one"),
                        Cell {
                            number: Some(*v),
                            bar: Some(*v as f32),
                            trend: values.iter().map(|v| *v as f32).collect(),
                            ..Cell::from(format!("{v}").as_str())
                        },
                    ],
                    ..Row::default()
                })
                .collect(),
            sorted: Some(7),
        }));
        blocks.push(Block::Ranges(
            values
                .iter()
                .map(|v| Range {
                    title: "P/E".into(),
                    value: format!("{v}"),
                    low: "−1".into(),
                    high: "a number far too long for its end of the line".into(),
                    at: *v as f32,
                    ink: Ink::Accent,
                })
                .collect(),
        ));
    }
    blocks.push(Block::Empty(Empty {
        title: "No Dividends".into(),
        icon: Some("coins".into()),
    }));
    blocks
}

/// Whatever numbers a plugin gives, its page is drawn: in a panel and on
/// the page itself, in a wide window and a narrow one, in both themes, with
/// the pointer over any of it.
#[test]
fn a_page_of_any_numbers_is_drawn() {
    let mut app = scanned_app("plugin-odd-numbers");
    crate::fonts::load();
    app.proj.overview.showing = false;
    let rows = odd_blocks()
        .into_iter()
        .enumerate()
        .map(|(n, block)| PanelRow {
            // As tall as it is, as a chart is, and lower than anything is
            // read in.
            tall: [0, 180, 52, 96, 180][n % 5],
            columns: vec![PanelColumn {
                share: 1,
                least: 240,
                panels: vec![Panel {
                    title: if n % 4 == 3 { "" } else { "A Panel" }.into(),
                    note: "bn yuan".into(),
                    blocks: vec![block],
                    ..Panel::default()
                }],
            }],
        });
    let rows: Vec<PanelRow> = rows.collect();
    let mut views: Vec<View> = rows
        .chunks(9)
        .map(|rows| View {
            title: "Board".into(),
            board: Some(Board {
                rows: rows.to_vec(),
                ..Board::default()
            }),
            ..View::default()
        })
        .collect();
    views.extend(odd_blocks().chunks(9).map(|blocks| View {
        title: "Blocks".into(),
        blocks: blocks.to_vec(),
        ..View::default()
    }));
    for (n, view) in views.into_iter().enumerate() {
        // As it was given, not only as it is after Clew's checks.
        for checked in [false, true] {
            let view = match checked {
                true => checked_view(view.clone()),
                false => view.clone(),
            };
            app.proj.plugin_page = Some(PluginPage::new("views".into(), "Views".into(), view));
            let size = match (n + usize::from(checked)) % 3 {
                0 => iced::Size::new(1440.0, 4000.0),
                1 => iced::Size::new(900.0, 4000.0),
                _ => iced::Size::new(640.0, 4000.0),
            };
            crate::theme::set_light(checked);
            let over = (1..24).map(|step| {
                iced::Point::new(
                    size.width * (0.35 + 0.1 * (step % 5) as f32),
                    size.height * step as f32 / 24.0,
                )
            });
            crate::ui::tests::draw_small(&app, size, over);
        }
    }
    crate::theme::set_light(false);
}

/// A page of one panel after another, in one row `tall`: each its title and
/// its blocks.
fn page_of(title: &str, tall: u32, panels: Vec<(&str, Vec<Block>)>) -> PluginPage {
    let panels = panels.into_iter().map(|(title, blocks)| PanelColumn {
        share: 1,
        least: 200,
        panels: vec![Panel {
            title: title.into(),
            blocks,
            ..Panel::default()
        }],
    });
    let view = View {
        title: title.into(),
        board: Some(Board {
            rows: vec![PanelRow {
                tall,
                columns: panels.collect(),
            }],
            ..Board::default()
        }),
        ..View::default()
    };
    PluginPage::new("views".into(), "Views".into(), checked_view(view))
}

/// Rows named after `of`, each of which runs something.
fn rows_of(of: &str, many: usize) -> Block {
    let item = |n: usize| Item {
        title: format!("{of} {n}"),
        action: Some(Action {
            command: "row".into(),
            input: Some(format!("{n}")),
            only_shows: true,
            ..Action::default()
        }),
        ..Item::default()
    };
    Block::Items((1..=many).map(item).collect())
}

fn wheel(down: f32) -> [iced::mouse::Event; 1] {
    [iced::mouse::Event::WheelScrolled {
        delta: iced::mouse::ScrollDelta::Pixels { x: 0.0, y: -down },
    }]
}

/// A chart in a panel with no room for it beside what else is there keeps
/// the height it is read at, and the rest is scrolled to.
#[test]
fn a_panel_is_scrolled_to_what_it_has_no_room_for() {
    let mut app = scanned_app("plugin-full-panel");
    app.proj.overview.showing = false;
    let chart = Plot {
        labels: (1..9).map(|n| format!("2026-01-{n:02}")).collect(),
        panes: vec![Pane {
            series: vec![Series {
                values: (1..9).map(f64::from).collect(),
                ..Series::default()
            }],
            ..Pane::default()
        }],
        ..Plot::default()
    };
    let size = iced::Size::new(1200.0, 700.0);
    for (tall, fits) in [(240, false), (560, true)] {
        let blocks = vec![
            Block::Heading("Before".into()),
            Block::Plot(chart.clone()),
            rows_of("Row", 9),
        ];
        app.proj.plugin_page = Some(page_of("Full", tall, vec![("One", blocks)]));
        let mut window = crate::ui::tests::Window::new(size);
        let over = window.place(&app, "Before").expect("its first words");
        let over = over.center();
        let last = window.place(&app, "Row 9");
        assert_eq!(last.is_some(), fits, "{tall}: {last:?}");
        window.turn(&app, over, &wheel(900.0));
        let after = window.place(&app, "Row 9");
        match fits {
            // Nowhere to go.
            true => assert_eq!(after, last),
            false => assert!(after.is_some_and(|at| at.height > 8.0), "{after:?}"),
        }
    }
}

/// How far down a panel is read stays with what it shows: the same page
/// shown anew is where it was, and another page, or another panel where that
/// one was, begins at its top.
#[test]
fn a_panels_place_is_its_own() {
    let mut app = scanned_app("plugin-panel-place");
    app.proj.overview.showing = false;
    let size = iced::Size::new(1200.0, 700.0);
    let mut window = crate::ui::tests::Window::new(size);
    let first = |of: &str| format!("{of} 1");
    app.proj.plugin_page = Some(page_of(
        "One",
        420,
        vec![
            ("Left", vec![rows_of("A", 60)]),
            ("Right", vec![rows_of("B", 60)]),
        ],
    ));
    let serial = page(&app).serial;
    for of in ["A", "B"] {
        let at = window.place(&app, &first(of)).expect("its first row");
        window.turn(&app, at.center(), &wheel(600.0));
        assert_eq!(window.place(&app, &first(of)), None, "scrolled");
    }
    // The same page, a minute later.
    app.proj.plugin_page = Some(page_of(
        "One",
        420,
        vec![
            ("Left", vec![rows_of("A", 61)]),
            ("Right", vec![rows_of("B", 61)]),
        ],
    ));
    app.proj.plugin_page.as_mut().unwrap().serial = serial;
    assert_eq!(window.place(&app, &first("A")), None);
    assert_eq!(window.place(&app, &first("B")), None);
    // Its first panel gone, what was the second is in its place.
    app.proj.plugin_page = Some(page_of("One", 420, vec![("Right", vec![rows_of("B", 61)])]));
    app.proj.plugin_page.as_mut().unwrap().serial = serial;
    let top = window.place(&app, &first("B")).expect("at its top");
    window.turn(&app, top.center(), &wheel(600.0));
    assert_eq!(window.place(&app, &first("B")), None);
    // Another page of a panel that goes by the same name.
    app.proj.plugin_page = Some(page_of("Two", 420, vec![("Right", vec![rows_of("C", 60)])]));
    assert!(window.place(&app, &first("C")).is_some());
}

/// A row of which no more than a crumb would be seen at the page's foot is
/// not drawn, and what is not there is not pressed, in a panel that runs on
/// under the foot too.
#[test]
fn a_crumb_at_the_pages_foot_is_not_pressed() {
    let mut app = scanned_app("plugin-panel-crumb");
    app.proj.overview.showing = false;
    let panels = vec![("List", vec![rows_of("B", 60)])];
    app.proj.plugin_page = Some(page_of("One", 1100, panels));
    let press = [
        iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left),
        iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left),
    ];
    let (mut pressed, mut left) = (0, 0);
    for tall in 0..40 {
        let size = iced::Size::new(1200.0, 640.0 + tall as f32);
        let mut window = crate::ui::tests::Window::new(size);
        let rows = window.words(&app).into_iter();
        let rows = rows.filter(|(said, _)| said.starts_with("B "));
        let lowest = rows.max_by(|a, b| a.1.y.total_cmp(&b.1.y));
        let (_, at) = lowest.expect("some are seen");
        let foot = at.y + at.height - 1.0;
        let sent = window.turn(&app, iced::Point::new(at.x + 30.0, foot), &press);
        let of_a_row = |m: &Message| matches!(m, Message::Plugin(PluginMsg::Open { .. }));
        let ran = sent.iter().any(of_a_row);
        // A row begins some points over its words, so what is seen of these
        // is less than what is seen of it.
        match at.height {
            seen if seen < 2.0 => {
                left += 1;
                assert!(!ran, "{seen} of a row pressed at {tall}");
            }
            seen if seen > 14.0 => {
                pressed += 1;
                assert!(ran, "a row seen whole not pressed at {tall}");
            }
            _ => {}
        }
    }
    assert!(pressed > 0 && left > 0, "{pressed} {left}");
}
