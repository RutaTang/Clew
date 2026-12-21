//! The places a plugin adds itself to — a view of the sidebar, a tool of
//! the strip, a key — and the rows of what it shows, which run its
//! commands. Run against Clew's test plugin (`views`), as built.

use super::*;
use crate::app::plugins::{PluginMsg, RowPress, SideRef, SideStatus};
use crate::keymap::{Chord, KeyRef, Rebind};
use clew_plugin::runtime::Block;

/// The `views` test plugin installed in `data`, and read by `app`.
pub(super) fn with_views(app: &mut App, data: &Path) {
    let bytes = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("crates/clew-plugin/fixtures/views.wasm"),
    )
    .unwrap();
    let inspected = clew_plugin::inspect(&bytes).unwrap();
    clew_plugin::store::install(data, &bytes, &inspected, clew_plugin::store::Origin::Ask).unwrap();
    let reloaded = app.reload_plugins();
    settle(app, reloaded);
}

pub(super) fn side(view: &str) -> SideRef {
    SideRef {
        plugin: "views".into(),
        view: view.into(),
    }
}

pub(super) fn send(app: &mut App, msg: PluginMsg) {
    let task = app.update(Message::Plugin(msg));
    settle(app, task);
}

/// Whether the window shows `words` as one of its texts.
pub(super) fn says(app: &App, words: &str) -> bool {
    iced_test::simulator(crate::ui::view(app))
        .find(words)
        .is_ok()
}

/// Whether the plugin's view in the sidebar has its search drawn.
fn has_search(app: &App) -> bool {
    iced_test::simulator(crate::ui::view(app))
        .find(crate::ui::side_search_id())
        .is_ok()
}

/// What the view shown says "Opened" is: how many times a table was.
fn opened(app: &App) -> String {
    let Some(SideStatus::Built(page)) = app.side_status() else {
        panic!("the view is built");
    };
    match &page.view.blocks[0] {
        Block::Facts(facts) => facts[0].value.clone(),
        other => panic!("{other:?}"),
    }
}

/// ⌘⌥B, the key the test plugin asks for its first command.
fn asked_key() -> Chord {
    Chord {
        cmd: true,
        ctrl: false,
        alt: true,
        shift: false,
        key: KeyRef::Char('b'),
    }
}

/// A plugin's views are views of the sidebar: listed after Clew's own in
/// its menu and the palette, built when shown, searched by Clew, and gone
/// back to Files when their plugin is turned off.
#[test]
fn a_plugins_view_is_a_view_of_the_sidebar() {
    let data = clew_core::testutil::TempDir::new("plugin-side-view");
    let _env = data_dir_override(data.path());
    let mut app = scanned_app("plugin-side-view");
    with_views(&mut app, data.path());

    let titles: Vec<&str> = app
        .plugin_views()
        .iter()
        .map(|(_, v)| v.title.as_str())
        .collect();
    assert_eq!(titles, ["Tables", "Nothing", "Broken"]);
    // In the menu of the views not on the strip, after Clew's own.
    app.show_views_menu = true;
    for name in ["API Docs", "Tables", "Nothing", "Broken"] {
        assert!(says(&app, name), "{name}");
    }
    app.show_views_menu = false;
    // And in the palette, named as the sidebar's views are.
    let palette = app.palette_commands();
    let row = palette
        .iter()
        .find(|c| c.title == "Sidebar: Tables")
        .expect("a palette row");
    assert_eq!(row.shown(), "Sidebar: Tables");
    let at = |title: &str| palette.iter().position(|c| c.title == title).unwrap();
    assert!(
        at("Sidebar: Tables") > at("Sidebar: History"),
        "after Clew's own"
    );

    // Shown: built, its rows drawn under its search.
    send(&mut app, PluginMsg::ShowSide(side("tables")));
    assert_eq!(app.sidebar, SidebarTab::Plugin);
    assert!(app.show_left_sidebar && !app.show_views_menu);
    assert!(matches!(app.side_status(), Some(SideStatus::Built(_))));
    assert_eq!(app.side_hint, "Search Tables");
    for words in ["public", "users", "orders", "schema", "Reading nothing"] {
        assert!(says(&app, words), "{words}");
    }
    // The strip's last button wears its icon and says its name.
    assert_eq!(
        crate::ui::plugin_face(&app),
        Some((crate::glyph::Glyph::Database, "Tables".to_string()))
    );
    // Its search is drawn, as every view's is.
    assert!(has_search(&app));

    // Searched: the rows that have the word, and what they stand under.
    send(&mut app, PluginMsg::SideSearch("ORD".into()));
    assert!(says(&app, "orders") && says(&app, "public"));
    assert!(!says(&app, "users") && !says(&app, "schema"));
    assert!(!says(&app, "Opened"), "a fact without the word goes");
    send(&mut app, PluginMsg::SideSearch("zzz".into()));
    assert!(says(&app, "No Matches"));
    send(&mut app, PluginMsg::SideSearch(String::new()));
    assert!(says(&app, "users"));
    // A row is found by the place it shows, as by its other words.
    send(&mut app, PluginMsg::SideSearch("LIB.rs".into()));
    assert!(says(&app, "schema") && !says(&app, "users"));
    send(&mut app, PluginMsg::SideSearch(String::new()));

    // Another view of the same plugin: its own build, and a search of its
    // own — the last view's is not typed into it.
    send(&mut app, PluginMsg::SideSearch("ord".into()));
    send(&mut app, PluginMsg::ShowSide(side("nothing")));
    assert!(app.side_search.is_empty());
    // Nothing to show, in the plugin's own words: not a failure.
    assert!(matches!(
        app.side_status(),
        Some(SideStatus::Said("No Tables"))
    ));
    assert!(says(&app, "No Tables"));
    assert!(!app.plugins.damaged.contains("views"));
    // No search is drawn over nothing.
    assert!(!has_search(&app));

    // One that crashes: said, with a way to try again.
    send(&mut app, PluginMsg::ShowSide(side("broken")));
    assert!(matches!(app.side_status(), Some(SideStatus::Failed(_))));
    assert!(says(&app, "Broken Could Not Be Built") && says(&app, "Try Again"));
    assert!(!has_search(&app));

    // Try Again while it is being built already (the files changed under
    // the failure): the failure goes and the build is waited for — the
    // press did nothing to see. Built, it says what it then is.
    app.proj.side_views.get_mut(&side("broken")).unwrap().rev = u64::MAX;
    let building = app.sync_side_view().expect("a build");
    assert!(matches!(app.side_status(), Some(SideStatus::Failed(_))));
    let _ = app.update(Message::Plugin(PluginMsg::RebuildSide));
    assert!(matches!(app.side_status(), Some(SideStatus::Building)));
    assert!(!says(&app, "Try Again"));
    settle(&mut app, building);
    assert!(matches!(app.side_status(), Some(SideStatus::Failed(_))));
    // Its copy installed again, here or in another window: what failed
    // is asked for again, not said on until Try Again.
    app.forget_copy_of("views", false);
    let entry = &app.proj.side_views[&side("broken")];
    assert!(entry.failed.is_none() && entry.rev == u64::MAX);
    let again = app.sync_side_view().expect("built again");
    settle(&mut app, again);
    assert!(matches!(app.side_status(), Some(SideStatus::Failed(_))));

    // The project left while a view is built: the build is stopped, not
    // left reading the old project for nobody.
    app.proj.side_views.get_mut(&side("broken")).unwrap().rev = u64::MAX;
    let building = app.sync_side_view().expect("a build");
    let stop = app.proj.side_views[&side("broken")]
        .stop
        .clone()
        .expect("its stop");
    let _ = app.drop_project_work();
    assert!(stop.load(std::sync::atomic::Ordering::Relaxed));
    assert!(!app.proj.side_views[&side("broken")].building);
    settle(&mut app, building);
    let shown = app.sync_side_view().unwrap_or_else(Task::none);
    settle(&mut app, shown);

    // Turned off while one of its views shows: the sidebar is the Files
    // view's again, and the views are listed no more.
    send(&mut app, PluginMsg::SetEnabled("views".into(), false));
    assert_eq!(app.sidebar, SidebarTab::Files);
    assert!(app.side_plugin.is_none());
    assert!(app.plugin_views().is_empty());
    assert!(
        !app.palette_commands()
            .iter()
            .any(|c| c.title == "Sidebar: Tables")
    );
    // Shown by a row left over from before: not shown.
    send(&mut app, PluginMsg::ShowSide(side("tables")));
    assert_eq!(app.sidebar, SidebarTab::Files);
}

/// A view is told the file shown, and built again when another is — and
/// when the project's files change.
#[test]
fn a_plugins_view_follows_the_file_shown_and_the_projects_files() {
    let data = clew_core::testutil::TempDir::new("plugin-side-follows");
    let _env = data_dir_override(data.path());
    let mut app = scanned_app("plugin-side-follows");
    with_views(&mut app, data.path());
    let root = app.proj.project.as_ref().unwrap().root.clone();
    send(&mut app, PluginMsg::ShowSide(side("tables")));
    assert!(says(&app, "Reading nothing"));

    let opened = app.open_file(root.join("src/lib.rs"), Some(3), true);
    settle(&mut app, opened);
    // The next message through the window builds it for the file.
    let built = app.update(Message::Noop);
    settle(&mut app, built);
    assert!(says(&app, "Reading src/lib.rs"), "built for the file shown");

    // Not shown: not built, however the project moves; shown again, built.
    send_window(&mut app, WindowMsg::SidebarTabPicked(SidebarTab::Files));
    let before = app.proj.side_views[&side("tables")].serial;
    let opened = app.open_file(root.join("notes.txt"), None, true);
    settle(&mut app, opened);
    let idle = app.update(Message::Noop);
    settle(&mut app, idle);
    assert_eq!(app.proj.side_views[&side("tables")].serial, before);
    send(&mut app, PluginMsg::ShowSide(side("tables")));
    assert!(says(&app, "Reading notes.txt"));
    assert_ne!(app.proj.side_views[&side("tables")].serial, before);
}

fn send_window(app: &mut App, msg: WindowMsg) {
    let task = app.update(Message::Window(msg));
    settle(app, task);
}

/// A row's action runs a command of its plugin with what the row gives it
/// — one `plugin.toml` need not list — and what the command shows takes
/// the page's place; the sidebar's view is built again after it.
#[test]
fn a_rows_action_runs_a_command_and_its_page_is_replaced_in_place() {
    let data = clew_core::testutil::TempDir::new("plugin-row-actions");
    let _env = data_dir_override(data.path());
    let mut app = scanned_app("plugin-row-actions");
    with_views(&mut app, data.path());
    send(&mut app, PluginMsg::ShowSide(side("tables")));
    assert_eq!(opened(&app), "0");
    let Some(SideStatus::Built(page)) = app.side_status() else {
        panic!("built");
    };
    // What each row of its tree does: a command, a place, or nothing — an
    // action that names no command was left out as the view was read.
    let press = |row: usize| App::row_press(&page.view, 1, row);
    assert_eq!(press(0), None);
    assert!(matches!(press(1), Some(RowPress::Run(a)) if a.command == "table"));
    assert!(matches!(press(3), Some(RowPress::Open(at)) if at.path == "src/lib.rs"));
    assert_eq!(press(4), None);

    // "users": its table's page opens over the code, and the view, built
    // again, says one more was opened.
    send(&mut app, PluginMsg::SideOpen { block: 1, row: 1 });
    let title = |app: &App| app.proj.plugin_page.as_ref().map(|p| p.view.title.clone());
    assert_eq!(title(&app).as_deref(), Some("Table users"));
    assert_eq!(app.sidebar, SidebarTab::Plugin, "the view stays");
    assert_eq!(opened(&app), "1");
    assert!(says(&app, "Ada") && says(&app, "Grace"));

    // A row of the page: the row's own page takes its place.
    send(&mut app, PluginMsg::Open { block: 1, row: 1 });
    assert_eq!(title(&app).as_deref(), Some("Row users/2"));
    // Its ↻ runs what showed it again: the command no list names, on what
    // the row gave it.
    let again = app
        .proj
        .plugin_page
        .as_ref()
        .and_then(|p| p.again.clone())
        .expect("run again");
    assert_eq!(
        (again.command.as_str(), again.input.as_deref()),
        ("row", Some("users/2"))
    );
    send(&mut app, PluginMsg::RunAgain(again));
    assert_eq!(title(&app).as_deref(), Some("Row users/2"));

    // Back to its table, by a row: the table's page again, counted.
    send(&mut app, PluginMsg::Open { block: 1, row: 0 });
    assert_eq!(title(&app).as_deref(), Some("Table users"));
    assert_eq!(opened(&app), "2");

    // A row whose command answers in words: said, the page left as it is.
    send(&mut app, PluginMsg::Open { block: 1, row: 0 });
    assert_eq!(title(&app).as_deref(), Some("Row users/1"));
    send(&mut app, PluginMsg::Open { block: 1, row: 1 });
    assert_eq!(title(&app).as_deref(), Some("Row users/1"));
    assert!(app.status.contains("Said"), "{}", app.status);
    // One whose command fails: said as a failed run is, the page left.
    send(&mut app, PluginMsg::Open { block: 1, row: 3 });
    assert_eq!(title(&app).as_deref(), Some("Row users/1"));
    assert!(app.plugins.running.is_none());

    // A command no list names is not run bare, as a palette row of a
    // build since replaced would ask.
    send(
        &mut app,
        PluginMsg::Run {
            id: "views".into(),
            command: "table".into(),
        },
    );
    assert_eq!(app.status, "Views has no such command");
    // Nor by the Run Again of a page whose command a newer build of its
    // plugin has no more: it ran on something, and is still no row's.
    app.status.clear();
    let dropped = crate::app::plugins::Again {
        id: "views".into(),
        command: "gone".into(),
        input: Some("typed".into()),
        at: None,
        context: Some(app.invocation(None, None)),
        row: false,
        shows: false,
    };
    send(&mut app, PluginMsg::RunAgain(dropped));
    assert_eq!(app.status, "Views has no such command");
    assert!(app.plugins.running.is_none());
}

/// A command has the key its plugin asks for while nothing of Clew's has
/// it: shown where the command is listed, run by it, changed and put back
/// on the Shortcuts page.
#[test]
fn a_plugin_commands_key_runs_it_and_is_the_readers_to_change() {
    let data = clew_core::testutil::TempDir::new("plugin-keys");
    let _env = data_dir_override(data.path());
    let mut app = scanned_app("plugin-keys");
    with_views(&mut app, data.path());
    let key = asked_key();
    assert_eq!(app.plugin_chord("views", "all-blocks"), Some(key));
    assert_eq!(app.plugin_chord("views", "say"), None);
    assert_eq!(
        app.plugin_command_for(&key),
        Some(("views".into(), "all-blocks".into()))
    );
    // In the palette's row.
    let palette = app.palette_commands();
    let row = palette
        .iter()
        .find(|c| c.title == "Views: Every block")
        .unwrap();
    assert_eq!(row.keys.as_deref(), Some(key.caps().as_str()));

    // Pressed: the command runs.
    let b = keyboard::Key::Character("b".into());
    let mods = keyboard::Modifiers::COMMAND | keyboard::Modifiers::ALT;
    let pressed = app.update(key_press(b.clone(), mods));
    settle(&mut app, pressed);
    assert_eq!(
        app.proj.plugin_page.as_ref().map(|p| p.view.title.as_str()),
        Some("Every block")
    );
    send(&mut app, PluginMsg::ClosePage);

    // A key of Clew's own is not a plugin's to take: asked for, the
    // command has none.
    let project_search = app.keymap.chord(crate::keymap::Action::ProjectSearch);
    assert!(!app.keymap.free_for_plugin(&project_search));
    // Clew's command moved onto the plugin's key is refused, by name.
    app.rebinding = Some(Rebind::Action(crate::keymap::Action::GotoLine));
    let _ = app.update(key_press(b.clone(), mods));
    assert_eq!(
        app.keymap_notice.as_deref(),
        Some("Already used by “Views: Every block”")
    );
    let _ = app.update(Message::Window(WindowMsg::RebindCancel));

    // The reader gives the command other keys: ⌘⌥Y.
    let y = keyboard::Key::Character("y".into());
    send(
        &mut app,
        PluginMsg::RebindKey {
            id: "views".into(),
            command: "all-blocks".into(),
        },
    );
    assert_eq!(
        app.rebinding,
        Some(Rebind::Plugin("views/all-blocks".into()))
    );
    // One of Clew's own is refused, by name; the capture goes on.
    let _ = app.update(key_press(
        keyboard::Key::Character("f".into()),
        keyboard::Modifiers::COMMAND | keyboard::Modifiers::SHIFT,
    ));
    assert!(
        app.keymap_notice
            .as_deref()
            .is_some_and(|n| n.starts_with("Already used by")),
        "{:?}",
        app.keymap_notice
    );
    assert!(app.rebinding.is_some());
    let _ = app.update(key_press(y.clone(), mods));
    assert!(app.rebinding.is_none() && app.keymap_notice.is_none());
    let moved = Chord {
        key: KeyRef::Char('y'),
        ..key
    };
    assert_eq!(app.plugin_chord("views", "all-blocks"), Some(moved));
    assert_eq!(app.plugin_command_for(&key), None, "its old keys are free");
    assert!(app.any_key_changed());
    // Kept with Clew's own keys, and read back.
    let read = crate::keymap::Keymap::load();
    assert_eq!(read.plugin_key("views/all-blocks"), Some(moved));

    // Put back: the key its plugin asks for.
    send(
        &mut app,
        PluginMsg::ResetKey {
            id: "views".into(),
            command: "all-blocks".into(),
        },
    );
    assert_eq!(app.plugin_chord("views", "all-blocks"), Some(key));
    assert_eq!(
        crate::keymap::Keymap::load().plugin_key("views/all-blocks"),
        None
    );

    assert!(!app.any_key_changed(), "nothing to reset");

    // Pressed with a menu up: the menu goes and the command runs, as one
    // of Clew's own does there. The key its rows showed did nothing.
    app.show_views_menu = true;
    let pressed = app.update(key_press(b.clone(), mods));
    settle(&mut app, pressed);
    assert!(!app.show_views_menu);
    assert_eq!(
        app.proj.plugin_page.as_ref().map(|p| p.view.title.as_str()),
        Some("Every block")
    );
    send(&mut app, PluginMsg::ClosePage);

    // Given the key its plugin asks for: that is its key, not a change
    // of the reader's to put back.
    let rebind = |app: &mut App| {
        send(
            app,
            PluginMsg::RebindKey {
                id: "views".into(),
                command: "all-blocks".into(),
            },
        )
    };
    rebind(&mut app);
    let _ = app.update(key_press(b.clone(), mods));
    assert!(app.rebinding.is_none() && app.keymap_notice.is_none());
    assert_eq!(app.keymap.plugin_key("views/all-blocks"), None);
    assert!(!app.any_key_changed());

    // Its asked key another command's since it moved away: put back, it
    // says whose, and waits for other keys — it had none, and nothing
    // said why.
    rebind(&mut app);
    let _ = app.update(key_press(y.clone(), mods));
    assert_eq!(app.plugin_chord("views", "all-blocks"), Some(moved));
    app.rebinding = Some(Rebind::Action(crate::keymap::Action::GotoLine));
    let _ = app.update(key_press(b.clone(), mods));
    assert!(app.rebinding.is_none(), "{:?}", app.keymap_notice);
    assert_eq!(app.keymap.chord(crate::keymap::Action::GotoLine), key);
    send(
        &mut app,
        PluginMsg::ResetKey {
            id: "views".into(),
            command: "all-blocks".into(),
        },
    );
    assert_eq!(
        app.keymap_notice.as_deref(),
        Some("Its default is used by “Go to Line”")
    );
    assert_eq!(
        app.rebinding,
        Some(Rebind::Plugin("views/all-blocks".into()))
    );
    assert_eq!(app.plugin_chord("views", "all-blocks"), Some(moved));
    let _ = app.update(Message::Window(WindowMsg::RebindCancel));
    let _ = app.update(Message::Window(WindowMsg::RebindReset(
        crate::keymap::Action::GotoLine,
    )));
    assert!(app.keymap_notice.is_none());

    // No key runs a command of a plugin turned off — and the key the
    // reader gave it, on no row now, is nothing Reset All is live for.
    assert!(app.any_key_changed());
    send(&mut app, PluginMsg::SetEnabled("views".into(), false));
    assert_eq!(app.plugin_command_for(&key), None);
    assert_eq!(app.plugin_command_for(&moved), None);
    assert!(!app.any_key_changed());
    // Turned on again, it has the key it was given.
    send(&mut app, PluginMsg::SetEnabled("views".into(), true));
    assert_eq!(app.plugin_chord("views", "all-blocks"), Some(moved));
    assert!(app.any_key_changed());
    // Removed, the key goes with it.
    send(&mut app, PluginMsg::Remove("views".into()));
    assert!(app.plugins.get("views").is_none());
    assert_eq!(app.keymap.plugin_key("views/all-blocks"), None);
    assert_eq!(
        crate::keymap::Keymap::load().plugin_key("views/all-blocks"),
        None
    );
}

/// The `views` plugin as it is installed, under another id and name: one
/// more plugin that asks for the same key, lists the same views and puts
/// the same tool on the strip. `since`: when it was first installed.
fn twin(app: &App, id: &str, name: &str, since: u64) -> crate::app::plugins::Installed {
    let mut twin = app.plugins.get("views").expect("installed").clone();
    twin.id = id.into();
    twin.manifest.plugin.id = id.into();
    twin.manifest.plugin.name = name.into();
    twin.record.first_installed = since;
    twin
}

/// Plugins stand in the order they were first installed, whatever their
/// names: a key two of them ask for is the earlier one's, and the views
/// and tools of one installed later come after what was there. The card
/// that asks before an install promises the keys it will then have.
#[test]
fn plugins_stand_in_the_order_they_were_first_installed() {
    let data = clew_core::testutil::TempDir::new("plugin-order");
    let _env = data_dir_override(data.path());
    let mut app = scanned_app("plugin-order");
    with_views(&mut app, data.path());
    let key = asked_key();
    let since = app.plugins.get("views").unwrap().record.since();

    // One installed a minute later, named to come first in Settings.
    let later = twin(&app, "alpha", "Alpha", since + 60);
    app.plugins.installed.insert(0, later);
    assert_eq!(app.plugins.installed[0].name(), "Alpha");
    assert_eq!(app.plugin_chord("views", "all-blocks"), Some(key));
    assert_eq!(app.plugin_chord("alpha", "all-blocks"), None);
    assert_eq!(
        app.plugin_command_for(&key),
        Some(("views".into(), "all-blocks".into()))
    );
    let order = |ids: Vec<&str>| {
        let mut ids: Vec<String> = ids.into_iter().map(str::to_string).collect();
        ids.dedup();
        ids
    };
    assert_eq!(
        order(
            app.plugin_views()
                .iter()
                .map(|(p, _)| p.id.as_str())
                .collect()
        ),
        ["views", "alpha"]
    );
    assert_eq!(
        order(
            app.plugin_tools()
                .iter()
                .map(|(p, _)| p.id.as_str())
                .collect()
        ),
        ["views", "alpha"]
    );

    // The card of one more that asks for the key: none promised, and
    // none taken from who has it once it is installed.
    let bytes = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("crates/clew-plugin/fixtures/views.wasm"),
    )
    .unwrap();
    let pending = |id: &str| {
        let mut inspected = clew_plugin::inspect(&bytes).unwrap();
        inspected.manifest.plugin.id = id.into();
        crate::app::plugins::PendingInstall {
            inspected,
            bytes: Arc::new(bytes.clone()),
            ..pending_plugin_install(id, clew_rules::plugin::READ, None)
        }
    };
    assert_eq!(app.install_keys(&pending("beta"))[0], None);
    // A new build of the one that has it keeps it; of the other, has none.
    assert_eq!(app.install_keys(&pending("views"))[0], Some(key.caps()));
    assert_eq!(app.install_keys(&pending("alpha"))[0], None);

    // The same two the other way round: installed long before, Alpha has
    // the key, and its views and tools come first.
    app.plugins.installed[0].record.first_installed = 1;
    assert_eq!(app.plugin_chord("alpha", "all-blocks"), Some(key));
    assert_eq!(app.plugin_chord("views", "all-blocks"), None);
    assert_eq!(app.install_keys(&pending("views"))[0], None);
    assert_eq!(
        order(
            app.plugin_views()
                .iter()
                .map(|(p, _)| p.id.as_str())
                .collect()
        ),
        ["alpha", "views"]
    );
}

/// The sidebar's menu of views in a window shorter than it: its rows
/// scroll in what there is, as the ⋯ menu's do. Plugins add rows without
/// end, and the last ran past the window's foot.
#[test]
fn the_views_menu_scrolls_in_a_window_shorter_than_it() {
    let data = clew_core::testutil::TempDir::new("plugin-views-menu");
    let _env = data_dir_override(data.path());
    let mut app = scanned_app("plugin-views-menu");
    app.window_width = 1280.0;
    app.window_height = 860.0;
    with_views(&mut app, data.path());
    let bare = crate::ui::views_menu_h(&app);
    for (n, id) in ["alpha", "beta", "gamma"].into_iter().enumerate() {
        let one = twin(&app, id, id, n as u64 + 1);
        app.plugins.installed.push(one);
    }
    // Three rows a plugin, under the one rule.
    assert_eq!(crate::ui::views_menu_h(&app), bare + 9.0 * 32.0);
    // Taller than a short window: drawn in it all the same, every row
    // of it still a row.
    app.window_height = 520.0;
    assert!(crate::ui::views_menu_h(&app) > app.window_height);
    app.show_views_menu = true;
    // Views named alike are told apart by their plugin, as the palette's
    // rows are; one named as no other is its name alone.
    for name in [
        "API Docs",
        "Tables (views)",
        "Tables (alpha)",
        "Broken (gamma)",
    ] {
        assert!(says(&app, name), "{name}");
    }
    assert!(!says(&app, "Tables"));
    app.plugins.installed.retain(|p| p.id == "views");
    assert!(says(&app, "Tables") && !says(&app, "Tables (views)"));
}

/// A command with an icon is a tool of the strip: in a group of its own
/// after the ways to run, before Explain All's — and in the ⋯ menu, at
/// its head, where the strip has no room for it.
#[test]
fn a_plugins_tool_stands_on_the_strip_after_the_ways_to_run() {
    use crate::ui::{StripSlot, StripTool, ToolsRow};
    let data = clew_core::testutil::TempDir::new("plugin-strip-tool");
    let _env = data_dir_override(data.path());
    let mut app = scanned_app("plugin-strip-tool");
    app.window_height = 1100.0;
    let without = crate::ui::strip_slots(&app);
    with_views(&mut app, data.path());
    let tools: Vec<&str> = app
        .plugin_tools()
        .iter()
        .map(|(_, c)| c.id.as_str())
        .collect();
    assert_eq!(tools, ["all-blocks"]);

    // A tall window: everything on the strip, the plugin's tool between
    // Fake Debug and Explain All, a rule on each side of its group.
    let slots = crate::ui::strip_slots(&app);
    let at = slots
        .iter()
        .position(|s| *s == StripSlot::Plugin(0))
        .expect("on the strip");
    assert_eq!(
        slots[at - 2..=at + 2],
        [
            StripSlot::Tool(StripTool::FakeDebug),
            StripSlot::Rule,
            StripSlot::Plugin(0),
            StripSlot::Rule,
            StripSlot::Row(ToolsRow::ExplainAll),
        ]
    );
    assert_eq!(slots.len(), without.len() + 2, "its tool and its rule");
    assert!(!crate::ui::plugin_tools_in_menu(&app));
    // Its button: named as the palette names its command, with its keys.
    let (plugin, command) = app.plugin_tools()[0];
    let (glyph, label, keys, msg) = crate::ui::plugin_tool(&app, plugin, command);
    assert_eq!(glyph, crate::glyph::Glyph::PieChart);
    assert_eq!(label, "Views: Every block");
    assert_eq!(keys, Some(asked_key().caps()));
    assert!(matches!(
        msg,
        Some(Message::Plugin(PluginMsg::Run { ref id, ref command }))
            if id == "views" && command == "all-blocks"
    ));

    // Shorter: the ⋯ takes Explain All's rows, the tool stays.
    let fits = |app: &mut App, want: &dyn Fn(&[StripSlot]) -> bool| {
        (300..1100).rev().find(|h| {
            app.window_height = *h as f32;
            want(&crate::ui::strip_slots(app))
        })
    };
    let has = |slots: &[StripSlot], slot: StripSlot| slots.contains(&slot);
    assert!(
        fits(&mut app, &|s| has(s, StripSlot::Tool(StripTool::More))
            && has(s, StripSlot::Plugin(0)))
        .is_some(),
        "the tool beside the ⋯"
    );
    // Shorter still: the tool is in the ⋯ menu, at its head, before any
    // tool of Clew's own is folded away.
    fits(&mut app, &|s| {
        has(s, StripSlot::Tool(StripTool::More))
            && !has(s, StripSlot::Plugin(0))
            && has(s, StripSlot::Tool(StripTool::FakeDebug))
    })
    .expect("a height where only the plugin's tool is folded");
    assert!(crate::ui::plugin_tools_in_menu(&app));
    app.show_tools_menu = true;
    assert!(says(&app, "Plugins") && says(&app, "Views: Every block"));
    // The rows of Clew's own stand under it: the menu is as much taller.
    let rows = crate::ui::tools_menu_rows_rect(&app, 0, 1);
    app.show_tools_menu = false;
    send(&mut app, PluginMsg::SetEnabled("views".into(), false));
    assert!(!crate::ui::plugin_tools_in_menu(&app));
    let bare = crate::ui::tools_menu_rows_rect(&app, 0, 1);
    assert!(rows.y > bare.y, "{rows:?} {bare:?}");
}

/// The install card says what a plugin adds: its sidebar views, and which
/// of its commands stand on the strip, with the keys they would have.
#[test]
fn the_install_card_says_the_views_tools_and_keys_a_plugin_adds() {
    let data = clew_core::testutil::TempDir::new("plugin-card-places");
    let _env = data_dir_override(data.path());
    let app = scanned_app("plugin-card-places");
    let bytes = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("crates/clew-plugin/fixtures/views.wasm"),
    )
    .unwrap();
    let pending = crate::app::plugins::PendingInstall {
        inspected: clew_plugin::inspect(&bytes).unwrap(),
        bytes: Arc::new(bytes),
        ..pending_plugin_install("views", clew_rules::plugin::READ, None)
    };
    let keys = app.install_keys(&pending);
    assert_eq!(keys.len(), pending.inspected.manifest.commands.len());
    assert_eq!(keys[0], Some(asked_key().caps()));
    assert!(keys[1..].iter().all(Option::is_none));
    let card = || {
        iced_test::simulator(crate::ui::plugin_install_modal(
            &pending, 1, 0, true, &keys, 1100.0,
        ))
    };
    for words in [
        "Commands",
        "Tool Strip",
        "Right-Click Menu",
        "Read the file",
        "Sidebar Views",
        "Tables, Nothing, Broken",
        "Project Graphs",
        "A pair",
        "Shortcuts",
        "Permissions",
        "Reads Files",
    ] {
        assert!(card().find(words).is_ok(), "{words}");
    }
    // Its keys after it, each a cap of its own.
    for cap in crate::ui::split_caps(&asked_key().caps()) {
        assert!(card().find(cap.as_str()).is_ok(), "{cap}");
    }
}

/// However much a plugin adds, in the smallest window there is, the card's
/// answers are there to press, and so is what is approved to read: what it
/// adds scrolls. A card taller than the window ended under its edge, with
/// nothing to answer it by but Escape.
#[test]
fn the_install_card_fits_the_window_whatever_a_plugin_adds() {
    let data = clew_core::testutil::TempDir::new("plugin-card-tall");
    let _env = data_dir_override(data.path());
    let app = scanned_app("plugin-card-tall");
    let mut pending = pending_plugin_install("views", clew_rules::plugin::READ, None);
    let manifest = &mut pending.inspected.manifest;
    let long = |words: &str, most: usize| words.repeat(most).chars().take(most).collect::<String>();
    manifest.plugin.name = long("Wide name ", 60);
    manifest.plugin.description = long("What it does, at length. ", 300);
    let one = manifest.commands[0].clone();
    manifest.commands = (0..clew_plugin::manifest::MAX_COMMANDS)
        .map(|n| clew_plugin::manifest::Command {
            id: format!("c{n}"),
            title: long("Some command ", 60),
            ..one.clone()
        })
        .collect();
    let keys = app.install_keys(&pending);
    let least = crate::window_settings().min_size.unwrap();
    let mut card = iced_test::Simulator::with_size(
        iced::Settings {
            default_font: crate::fonts::UI,
            ..Default::default()
        },
        least,
        crate::ui::plugin_install_modal(&pending, 1, 0, true, &keys, least.height),
    );
    let window = iced::Rectangle::with_size(least);
    for words in ["Install", "Don't Install", "Permissions", "Reads Files"] {
        let at = card.find(words).expect(words);
        let shown = at.visible_bounds().expect(words);
        assert!(
            shown.is_within(&window) && shown.height > 8.0,
            "{words}: {shown:?}"
        );
    }
}

/// A plugin built for the contract before sidebar views (0.1) runs as it
/// did: its commands and graphs, no view, no tool, no key.
#[test]
fn a_plugin_built_for_the_older_contract_runs_as_it_did() {
    let data = clew_core::testutil::TempDir::new("plugin-api-0-1");
    let _env = data_dir_override(data.path());
    let mut app = scanned_app("plugin-api-0-1");
    let bytes = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("crates/clew-plugin/fixtures/api-0.1/views.wasm"),
    )
    .unwrap();
    let inspected = clew_plugin::inspect(&bytes).unwrap();
    assert_eq!(inspected.api, clew_plugin::inspect::Api::V0_1);
    clew_plugin::store::install(
        data.path(),
        &bytes,
        &inspected,
        clew_plugin::store::Origin::Ask,
    )
    .unwrap();
    let reloaded = app.reload_plugins();
    settle(&mut app, reloaded);
    assert!(app.plugin_views().is_empty() && app.plugin_tools().is_empty());
    assert!(app.plugin_keys().iter().all(|k| k.chord.is_none()));
    send(
        &mut app,
        PluginMsg::Run {
            id: "views".into(),
            command: "all-blocks".into(),
        },
    );
    let page = app.proj.plugin_page.as_ref().expect("its page");
    assert_eq!(page.view.title, "Every block");
    // Its rows open their places, as they did.
    assert!(matches!(
        App::row_press(&page.view, 3, 0),
        Some(RowPress::Open(at)) if at.path == "src/lib.rs"
    ));
}

/// Every state of a plugin's places, drawn to look at: ignored, and
/// passing with nothing set. `PROBE_SHOTS` names the folder the pictures
/// go to; `PROBE_LIGHT` draws them in the light theme.
#[test]
#[ignore = "draws pictures to look at"]
fn probe_plugin_places() {
    let Some(shots) = std::env::var_os("PROBE_SHOTS").map(PathBuf::from) else {
        return;
    };
    let shoot = |app: &App, name: &str| crate::ui::tests::shoot_window(app, &shots, name);
    let data = clew_core::testutil::TempDir::new("plugin-places-probe");
    let _env = data_dir_override(data.path());
    let mut app = scanned_app("plugin-places-probe");
    app.window_width = 1280.0;
    app.window_height = 860.0;
    with_views(&mut app, data.path());
    let root = app.proj.project.as_ref().unwrap().root.clone();
    // A file no language server is asked about: its question would stand
    // over everything drawn here.
    let opened = app.open_file(root.join("notes.txt"), None, true);
    settle(&mut app, opened);

    // The sidebar's menu of views, the plugin's after Clew's own.
    app.show_views_menu = true;
    shoot(&app, "01-views-menu");
    app.show_views_menu = false;
    // Its view, built.
    send(&mut app, PluginMsg::ShowSide(side("tables")));
    shoot(&app, "02-side-view");
    send(&mut app, PluginMsg::SideSearch("ord".into()));
    shoot(&app, "03-side-searched");
    send(&mut app, PluginMsg::SideSearch("zzz".into()));
    shoot(&app, "04-side-no-matches");
    send(&mut app, PluginMsg::SideSearch(String::new()));
    // A row pressed: its page over the code, the view beside it.
    send(&mut app, PluginMsg::SideOpen { block: 1, row: 1 });
    shoot(&app, "05-row-page");
    send(&mut app, PluginMsg::Open { block: 1, row: 0 });
    shoot(&app, "06-row-next-page");
    send(&mut app, PluginMsg::ClosePage);
    // Nothing to show, and a view that failed.
    send(&mut app, PluginMsg::ShowSide(side("nothing")));
    shoot(&app, "07-side-nothing");
    send(&mut app, PluginMsg::ShowSide(side("broken")));
    shoot(&app, "08-side-failed");
    send(&mut app, PluginMsg::ShowSide(side("tables")));
    // The tool on the strip, at each of the strip's heights.
    for (height, name) in [
        (1000.0, "09-strip-all"),
        (860.0, "10-strip-860"),
        (720.0, "11-strip-720"),
        (620.0, "12-strip-620"),
        (520.0, "13-strip-520"),
    ] {
        app.window_height = height;
        shoot(&app, name);
    }
    app.window_height = 620.0;
    if crate::ui::plugin_tools_in_menu(&app) {
        app.show_tools_menu = true;
        shoot(&app, "14-tools-menu");
        app.show_tools_menu = false;
    }
    app.window_height = 860.0;
    // The palette's rows, and the Shortcuts page.
    let palette = app.update(Message::Nav(NavMsg::PaletteOpened));
    settle(&mut app, palette);
    let typed = app.update(Message::Nav(NavMsg::FinderQueryChanged(">views".into())));
    settle(&mut app, typed);
    shoot(&app, "15-palette");
    let typed = app.update(Message::Nav(NavMsg::FinderQueryChanged(">sidebar".into())));
    settle(&mut app, typed);
    shoot(&app, "15b-palette-sidebar");
    let closed = app.update(Message::Nav(NavMsg::FinderClosed));
    settle(&mut app, closed);
    let settings = app.update(Message::Settings(SettingsMsg::OpenAt(
        crate::SettingsPage::Shortcuts,
    )));
    settle(&mut app, settings);
    let typed = app.update(Message::Settings(SettingsMsg::ShortcutsFilter(
        "views".into(),
    )));
    settle(&mut app, typed);
    shoot(&app, "16-shortcuts");
    send(
        &mut app,
        PluginMsg::RebindKey {
            id: "views".into(),
            command: "say".into(),
        },
    );
    shoot(&app, "17-shortcuts-taking-keys");
    let _ = app.update(Message::Window(WindowMsg::RebindCancel));
    // Its row in Settings: what it adds, each where it is.
    let settings = app.update(Message::Settings(SettingsMsg::OpenAt(
        crate::SettingsPage::Plugins,
    )));
    settle(&mut app, settings);
    shoot(&app, "18-settings-plugins");
    let closed = app.close_settings();
    settle(&mut app, closed);
    // The menu of views with more plugins' views than a short window
    // has room for: its rows scroll.
    for (n, id) in ["alpha", "beta", "gamma"].into_iter().enumerate() {
        let one = twin(&app, id, id, n as u64 + 1);
        app.plugins.installed.push(one);
    }
    app.show_views_menu = true;
    shoot(&app, "19-views-menu-many");
    app.window_height = 520.0;
    shoot(&app, "20-views-menu-short");
}

/// The icons a plugin may name, drawn large beside some of Clew's own, to
/// measure and look at: ignored, and passing with nothing set. One cell a
/// glyph, `CELL` px a side, ten px to a unit of the 24 grid in the picture.
#[test]
#[ignore = "draws pictures to look at"]
fn probe_plugin_icons() {
    use crate::glyph::{Glyph, icon};
    use iced::widget::{column, container, row};
    const CELL: f32 = 120.0;
    let Some(shots) = std::env::var_os("PROBE_SHOTS").map(PathBuf::from) else {
        return;
    };
    std::fs::create_dir_all(&shots).unwrap();
    crate::fonts::load();
    crate::theme::set_light(std::env::var_os("PROBE_LIGHT").is_some());
    let own = [
        Glyph::Folder,
        Glyph::Note,
        Glyph::Stats,
        Glyph::Play,
        Glyph::Debug,
        Glyph::Close,
        Glyph::Plug,
        Glyph::Database,
    ];
    let named = [
        Glyph::Cloud,
        Glyph::Server,
        Glyph::Bolt,
        Glyph::Key,
        Glyph::Shield,
        Glyph::Bell,
        Glyph::PieChart,
        Glyph::Users,
    ];
    let said = [
        Glyph::User,
        Glyph::Globe,
        Glyph::Lock,
        Glyph::Filter,
        Glyph::Eye,
        Glyph::Check,
        Glyph::Minus,
        Glyph::Question,
    ];
    let line = |glyphs: [Glyph; 8]| {
        row(glyphs
            .into_iter()
            .map(|g| icon::<Message>(g, crate::theme::fg(), CELL)))
    };
    let sheet: iced::Element<'_, Message> = container(column![line(own), line(named), line(said)])
        .width(CELL * 8.0)
        .height(CELL * 3.0)
        .into();
    let data = clew_core::testutil::TempDir::new("plugin-icons-probe");
    let _env = data_dir_override(data.path());
    let app = scanned_app("plugin-icons-probe");
    let theme = app.theme();
    let mut sim = iced_test::Simulator::with_size(
        iced::Settings {
            default_font: crate::fonts::UI,
            ..Default::default()
        },
        iced::Size::new(CELL * 8.0, CELL * 3.0),
        sheet,
    );
    let shot = sim.snapshot(&theme).expect("a snapshot");
    for old in std::fs::read_dir(&shots).unwrap().flatten() {
        if old.file_name().to_string_lossy().starts_with("icons-") {
            let _ = std::fs::remove_file(old.path());
        }
    }
    assert!(shot.matches_image(shots.join("icons")).expect("saved"));

    // The card that asks before the fixture is installed: what it adds,
    // each place named, a command's key after it.
    let bytes = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("crates/clew-plugin/fixtures/views.wasm"),
    )
    .unwrap();
    let pending = crate::app::plugins::PendingInstall {
        inspected: clew_plugin::inspect(&bytes).unwrap(),
        bytes: Arc::new(bytes),
        ..pending_plugin_install("views", clew_rules::plugin::READ, None)
    };
    let keys = app.install_keys(&pending);
    let mut sim = iced_test::Simulator::with_size(
        iced::Settings {
            default_font: crate::fonts::UI,
            ..Default::default()
        },
        iced::Size::new(900.0, 1100.0),
        crate::ui::plugin_install_modal(&pending, 1, 0, true, &keys, 1100.0),
    );
    let shot = sim.snapshot(&theme).expect("a snapshot");
    for old in std::fs::read_dir(&shots).unwrap().flatten() {
        if old.file_name().to_string_lossy().starts_with("card-") {
            let _ = std::fs::remove_file(old.path());
        }
    }
    assert!(shot.matches_image(shots.join("card")).expect("saved"));
}

/// A row of the sidebar keeps the most of its width for its own words: the
/// place beside them is cut where a file's name is long (a migration's), to
/// its end, which tells it from the others.
#[test]
fn a_long_file_name_leaves_a_sidebar_row_its_words() {
    let data = clew_core::testutil::TempDir::new("plugin-places-long");
    let _env = data_dir_override(data.path());
    let mut app = scanned_app("plugin-places-long");
    with_views(&mut app, data.path());
    send(&mut app, PluginMsg::ShowSide(side("tables")));
    let title = "audit_log is open";
    let row = |path: &str| clew_plugin::runtime::Item {
        title: title.into(),
        icon: None,
        detail: None,
        at: Some(clew_plugin::runtime::Location {
            path: path.into(),
            line: 12,
        }),
        tag: None,
        tag_icon: None,
        level: None,
        action: None,
        ..clew_plugin::runtime::Item::default()
    };
    let mut height = |path: &str, shown: &str| {
        let built = app.proj.side_views.values_mut().next().unwrap();
        let page = built.page.as_mut().unwrap();
        page.view.blocks = vec![Block::Items(vec![row(path)])];
        assert!(says(&app, shown), "{shown}");
        let mut window = iced_test::simulator(crate::ui::view(&app));
        let words = window.find(title).unwrap();
        words.visible_bounds().unwrap().height
    };
    let short = height("src/main.rs", "main.rs:12");
    let long = height(
        "supabase/migrations/20240405150000_audit.sql",
        "…0000_audit.sql:12",
    );
    assert_eq!(long, short, "the words stay on one line");
}

/// A long name in a table, with nowhere a word ends, stays in its own
/// column; and a page that goes by its plugin's name says it once.
#[test]
fn a_long_name_stays_in_its_column() {
    let mut app = scanned_app("plugin-table-long");
    let name = "customer_support_ticket_messages_by_organization_and_month";
    let table = clew_plugin::runtime::Table {
        columns: ["Name", "Read", "Insert", "Update", "Delete", "Used In"]
            .map(String::from)
            .to_vec(),
        rows: vec![clew_plugin::runtime::Row {
            cells: [name, "Some Rows", "No One", "No One", "No One", "1 file"]
                .map(Into::into)
                .to_vec(),
            at: None,
            action: None,
            ..clew_plugin::runtime::Row::default()
        }],
        ..clew_plugin::runtime::Table::default()
    };
    let view = clew_plugin::runtime::View {
        title: "Views".into(),
        blocks: vec![Block::Table(table)],
        ..clew_plugin::runtime::View::default()
    };
    app.show_plugin_page(crate::app::plugins::PluginPage::new(
        "views".into(),
        "Views".into(),
        view,
    ));
    let mut window = iced_test::simulator(crate::ui::view(&app));
    let mut at = |words: &str| window.find(words).expect(words).bounds();
    let (long, next) = (at(name), at("Some Rows"));
    assert!(long.x + long.width <= next.x, "{long:?} over {next:?}");
    assert!(long.height > next.height, "broken over lines: {long:?}");
}

/// A page whose one block is `block`, as the window draws it.
fn page_of(app: &mut App, block: Block) {
    app.show_plugin_page(crate::app::plugins::PluginPage::new(
        "views".into(),
        "Views".into(),
        clew_plugin::runtime::View {
            title: "Page".into(),
            blocks: vec![block],
            ..clew_plugin::runtime::View::default()
        },
    ));
}

/// A row of a table, of `cells`.
fn table_row(cells: Vec<clew_plugin::runtime::Cell>) -> clew_plugin::runtime::Row {
    clew_plugin::runtime::Row {
        cells,
        at: None,
        action: None,
        ..clew_plugin::runtime::Row::default()
    }
}

/// What a column says over and over may be an icon alone: its words are
/// not drawn, and are shown where the pointer rests on it. An icon beside
/// its words leaves them.
#[test]
fn an_icon_stands_for_its_words_until_pointed_at() {
    use clew_plugin::runtime::{Cell, Item, Look, Table};
    let mut app = scanned_app("plugin-icons-for-words");
    let cell = |text: &str, look, icon: Option<&str>| Cell {
        look,
        icon: icon.map(String::from),
        ..Cell::from(text)
    };
    page_of(
        &mut app,
        Block::Table(Table {
            columns: ["Name", "Read", "Insert"].map(String::from).to_vec(),
            rows: vec![table_row(vec![
                Cell::from("invoices"),
                cell("Anyone", Look::Icon, Some("globe")),
                cell("Own Rows", Look::Plain, Some("user")),
            ])],
            ..Table::default()
        }),
    );
    let mut window = iced_test::simulator(crate::ui::view(&app));
    assert!(window.find("Own Rows").is_ok(), "an icon beside its words");
    assert!(window.find("Anyone").is_err(), "an icon in place of them");
    let head = window.find("Read").unwrap().visible_bounds().unwrap();
    let row = window.find("invoices").unwrap().visible_bounds().unwrap();
    // Alone in its column, it is under the middle of the heading.
    let position = iced::Point::new(head.center_x(), row.center_y());
    crate::ui::tip::warm_now();
    window.point_at(position);
    let _ = window.simulate([iced::Event::Mouse(iced::mouse::Event::CursorMoved {
        position,
    })]);
    assert!(window.find("Anyone").is_ok(), "said under the pointer");

    // A label at a list's end, the same.
    let item = |icon: Option<&str>| Item {
        title: "invoices".into(),
        icon: None,
        detail: None,
        at: None,
        tag: Some("Anyone".into()),
        tag_icon: icon.map(String::from),
        level: None,
        action: None,
        ..Item::default()
    };
    drop(window);
    page_of(&mut app, Block::Items(vec![item(None)]));
    assert!(says(&app, "Anyone"));
    page_of(&mut app, Block::Items(vec![item(Some("globe"))]));
    assert!(!says(&app, "Anyone"));
}

/// A column of numbers is set at its right, under its heading; the first
/// names its row, whatever it is; and a column takes what its words need.
#[test]
fn a_tables_columns_fit_what_is_in_them() {
    use clew_plugin::runtime::{Cell, Table};
    let mut app = scanned_app("plugin-table-columns");
    let rows = [["404", "Not found", "9"], ["500", "It went wrong", "1 204"]];
    page_of(
        &mut app,
        Block::Table(Table {
            columns: ["Status", "Means", "Seen"].map(String::from).to_vec(),
            rows: rows.map(|r| table_row(r.map(Cell::from).to_vec())).to_vec(),
            ..Table::default()
        }),
    );
    let mut window = iced_test::simulator(crate::ui::view(&app));
    let mut at = |words: &str| window.find(words).unwrap().visible_bounds().unwrap();
    let right = |r: iced::Rectangle| r.x + r.width;
    let (head, few, many) = (at("Seen"), at("9"), at("1 204"));
    assert!((right(few) - right(many)).abs() < 1.0);
    assert!((right(head) - right(many)).abs() < 1.0);
    assert!((at("Status").x - at("404").x).abs() < 1.0);
    let (status, means) = (at("Status").x, at("Means").x);
    assert!(right(many) - means > means - status, "the longer has more");
}

/// A row of a page shows the end of a long place, from a folder on.
#[test]
fn a_page_shows_the_end_of_a_long_place() {
    let mut app = scanned_app("plugin-page-place");
    let row = |path: &str| clew_plugin::runtime::Item {
        title: "here".into(),
        icon: None,
        detail: None,
        at: Some(clew_plugin::runtime::Location {
            path: path.into(),
            line: 7,
        }),
        tag: None,
        tag_icon: None,
        level: None,
        action: None,
        ..clew_plugin::runtime::Item::default()
    };
    for (path, shown) in [
        ("src/main.rs", "src/main.rs:7"),
        (
            "packages/web/supabase/functions/send/index.ts",
            "functions/send/index.ts:7",
        ),
        (
            "supabase/migrations/20240405150000_the_audit_log_of_teams.sql",
            "20240405150000_the_audit_log_of_teams.sql:7",
        ),
    ] {
        page_of(&mut app, Block::Items(vec![row(path)]));
        let mut window = iced_test::simulator(crate::ui::view(&app));
        assert!(window.find(shown).is_ok(), "{shown}");
    }
}

/// A chart is drawn under its title and what it comes to, and a bar says
/// its label and value under the pointer.
#[test]
fn a_chart_is_drawn_and_its_bars_answer_the_pointer() {
    use clew_plugin::runtime::{Bar, Chart};
    let mut app = scanned_app("plugin-chart");
    let bars = (0..24).map(|hour| Bar {
        label: format!("{hour}:00"),
        value: f64::from((hour * 7) % 24) * 10.0,
    });
    page_of(
        &mut app,
        Block::Chart(Chart {
            title: "Requests".into(),
            total: "2 760 today".into(),
            bars: bars.collect(),
            level: None,
        }),
    );
    let mut window = iced_test::simulator(crate::ui::view(&app));
    assert!(window.find("2 760 today").is_ok());
    let _ = window.find("Requests").unwrap();
    if let Some(shots) = std::env::var_os("PROBE_SHOTS").map(PathBuf::from) {
        crate::ui::tests::shoot_window(&app, &shots, "chart");
    }
}

/// Jump mode reaches what a plugin's page offers with nothing asked of the
/// plugin: Clew draws the page, so what is pressed on it is the app's own.
/// Its numbers are buttons; the cards of its diagram, drawn on a canvas,
/// have a code each where they go somewhere — they had none.
#[test]
fn a_plugins_page_has_jump_modes_codes_on_its_diagram_too() {
    use clew_plugin::runtime::{
        Diagram, DiagramCard, DiagramGroup, DiagramLine, Location, Stat, View,
    };
    let card = |title: &str, group, opens: bool| DiagramCard {
        title: title.into(),
        group,
        at: opens.then(|| Location {
            path: "src/lib.rs".into(),
            line: 1,
        }),
        tag: None,
        tag_icon: None,
        level: None,
        action: None,
    };
    let group = |title: &str, column| DiagramGroup {
        title: title.into(),
        icon: None,
        column,
    };
    let diagram = Diagram {
        groups: vec![group("Code", 0), group("Tables", 1)],
        cards: vec![
            card("home", 0, true),
            card("invoices", 1, true),
            card("teams", 1, false),
        ],
        lines: vec![DiagramLine {
            from: 0,
            to: 1,
            label: "Read".into(),
        }],
        about: None,
    };
    let stat = Stat {
        value: "12".into(),
        label: "Tables".into(),
        icon: None,
        level: None,
        action: Some(clew_plugin::runtime::Action {
            command: "say".into(),
            input: None,
            ..clew_plugin::runtime::Action::default()
        }),
    };
    let mut app = scanned_app("plugin-jump");
    app.show_plugin_page(crate::app::plugins::PluginPage::new(
        "views".into(),
        "Views".into(),
        View {
            title: "Page".into(),
            blocks: vec![Block::Stats(vec![stat]), Block::Diagram(diagram)],
            ..View::default()
        },
    ));
    app.jump = Some(String::new());
    crate::ui::tests::draw_window(&app);
    let mut pressed: Vec<(usize, usize)> = crate::ui::jump::dealt(app.main_window)
        .iter()
        .filter_map(|(_, m)| match m {
            Message::Plugin(PluginMsg::Open { block, row }) => Some((*block, *row)),
            _ => None,
        })
        .collect();
    pressed.sort_unstable();
    assert_eq!(
        pressed,
        [(0, 0), (1, 0), (1, 1)],
        "the number, and each card that goes somewhere"
    );
    // The page's search has one too, as every field has.
    assert!(
        crate::ui::jump::dealt(app.main_window)
            .iter()
            .any(|(_, m)| matches!(m, Message::Window(WindowMsg::JumpField(_)))),
        "a field"
    );
}

/// A page's numbers stand side by side, each with its icon; the one that
/// runs a command is pressed, and the search finds them by either word.
#[test]
fn a_pages_numbers_stand_side_by_side_and_are_pressed() {
    let stat = |value: &str, label: &str, action: bool| clew_plugin::runtime::Stat {
        value: value.into(),
        label: label.into(),
        icon: Some("table".into()),
        level: None,
        action: action.then(|| clew_plugin::runtime::Action {
            command: "say".into(),
            input: None,
            ..clew_plugin::runtime::Action::default()
        }),
    };
    let stats = vec![stat("12", "Tables", true), stat("3", "Functions", false)];
    let mut app = scanned_app("plugin-stats");
    page_of(&mut app, Block::Stats(stats));
    let mut window = iced_test::simulator(crate::ui::view(&app));
    let [first, second] =
        ["Tables", "Functions"].map(|words| window.find(words).unwrap().visible_bounds().unwrap());
    drop(window);
    assert_eq!(first.y, second.y);
    assert!(second.x - first.x > 300.0, "{first:?} {second:?}");
    let view = &app.proj.plugin_page.as_ref().unwrap().view;
    assert!(matches!(
        App::row_press(view, 0, 0),
        Some(crate::app::plugins::RowPress::Run(a)) if a.command == "say"
    ));
    assert!(App::row_press(view, 0, 1).is_none());
    let found = |words: &str| {
        let words = [words.to_string()];
        crate::ui::narrowed_rows(&view.blocks[0], &words)
    };
    assert_eq!(found("func"), Some(vec![1]));
    assert_eq!(found("12"), Some(vec![0]));
}
