//! The plugin registry in Settings → Plugins: its list under the user's own
//! plugins, and one of it installed or updated — from a registry served on
//! this machine, with Clew's test plugins as built.

use super::*;
use crate::app::plugins::{Offer, PluginMsg};
use clew_plugin::registry::Listing;
use clew_plugin::store::Origin;

/// A test plugin's file.
fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("crates/clew-plugin/fixtures/{name}.wasm")),
    )
    .unwrap()
}

/// The registry's index entry for the plugin file `bytes`.
fn entry(bytes: &[u8]) -> serde_json::Value {
    let mut one = clew_plugin::inspect(bytes).unwrap().to_json();
    let id = one["id"].as_str().unwrap().to_string();
    let repo = format!("https://github.com/ada/{id}");
    one["download"] = format!("{repo}/releases/download/v1/{id}.wasm").into();
    one["repo"] = repo.into();
    one
}

fn index(entries: Vec<serde_json::Value>) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({"format": 1, "plugins": entries})).unwrap()
}

/// The plugin `bytes` as listed, its file at `address`.
fn listing(bytes: &[u8], address: &str) -> Listing {
    let mut one: Listing = serde_json::from_value(entry(bytes)).unwrap();
    one.download = address.to_string();
    one
}

/// Serve `bodies`, one a request, on this machine; what was asked for is
/// sent to the receiver.
fn serve(bodies: Vec<Vec<u8>>) -> (String, std::sync::mpsc::Receiver<String>) {
    use std::io::Write;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let (asked, heads) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for body in bodies {
            let Ok((mut conn, _)) = listener.accept() else {
                return;
            };
            let _ = asked.send(clew_core::testutil::read_http(&mut conn).head);
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len());
            let _ = conn.write_all(head.as_bytes());
            let _ = conn.write_all(&body);
        }
    });
    (format!("http://{address}/index.json"), heads)
}

fn send(app: &mut App, msg: PluginMsg) {
    let task = app.update(Message::Plugin(msg));
    settle(app, task);
}

/// Settings opened on Plugins.
fn open(app: &mut App) {
    let task = app.update(Message::Settings(SettingsMsg::OpenAt(
        crate::SettingsPage::Plugins,
    )));
    settle(app, task);
}

/// Whether the page shows `words` as one of its texts.
fn says(app: &App, words: &str) -> bool {
    iced_test::simulator(crate::ui::plugins_settings(app))
        .find(words)
        .is_ok()
}

/// What a press of the button `label` of plugin `name` sends, where it can
/// be pressed.
fn pressed(app: &App, label: &str, name: &str) -> Option<PluginMsg> {
    let (targets, _) = crate::ui::heard::gather_all_of(|| crate::ui::plugins_settings(app));
    let said = format!("{label}: {name}");
    targets
        .into_iter()
        .find(|t| t.shown == said)
        .and_then(|t| match t.message {
            Message::Plugin(msg) => Some(msg),
            _ => None,
        })
}

/// The card asking about an install, up: its number, once it can be
/// answered.
fn asked(app: &mut App) -> Option<u64> {
    let _ = app.update(Message::Noop);
    let number = match crate::ui::active_overlay(app) {
        Some(crate::ui::ActiveOverlay::PluginInstall(_, number, _)) => Some(number),
        _ => None,
    };
    read_for(app, std::time::Duration::from_secs(5));
    number
}

/// The registry's list is read as the page opens, kept, and stands under
/// the user's own plugins; nothing of the user is in what is asked.
#[test]
fn the_registrys_plugins_are_listed() {
    let data = clew_core::testutil::TempDir::new("plugin-store-listed");
    let _env = data_dir_override(data.path());
    let mut app = scanned_app("plugin-store-listed");
    let body = index(vec![entry(&fixture("views")), entry(&fixture("git-log"))]);
    let (address, heads) = serve(vec![body]);
    app.plugins.registry.address = Some(address);
    assert!(heads.try_recv().is_err(), "not before its page is opened");
    open(&mut app);
    for words in [
        "Plugin Registry",
        "Views 0.1.0",
        "github.com/ada/views",
        "Reads Files",
        "Reads Git History",
    ] {
        assert!(says(&app, words), "{words}");
    }
    let head = heads
        .recv_timeout(std::time::Duration::from_secs(10))
        .unwrap();
    assert!(head.starts_with("GET /index.json "), "{head}");
    for private in ["referer", "cookie", "authorization", "plugin-store-listed"] {
        assert!(!head.to_lowercase().contains(private), "{private}: {head}");
    }

    // Opened again a moment later, it is not asked for again; by another
    // window that cannot reach it, the copy kept stands.
    open(&mut app);
    assert!(heads.try_recv().is_err());
    let mut other = scanned_app("plugin-store-offline");
    let (nowhere, _) = serve(Vec::new());
    other.plugins.registry.address = Some(nowhere);
    open(&mut other);
    assert!(other.plugins.registry.failed.is_some());
    assert!(says(&other, "Views 0.1.0"));
    assert!(
        !says(&other, "Try Again"),
        "a list stands: no failure over it"
    );
}

/// With no list to show, why not is said, and read again on asking.
#[test]
fn a_registry_not_read_is_said_and_read_again() {
    let data = clew_core::testutil::TempDir::new("plugin-store-unread");
    let _env = data_dir_override(data.path());
    let mut app = scanned_app("plugin-store-unread");
    let later = br#"{"format": 2, "plugins": []}"#.to_vec();
    let (address, _heads) = serve(vec![later, index(vec![entry(&fixture("views"))])]);
    app.plugins.registry.address = Some(address);
    open(&mut app);
    assert!(says(&app, "Couldn't be read: its list needs a newer Clew"));
    // Searched with no list to search: said, not "No Matches".
    send(&mut app, PluginMsg::Search("zzz".into()));
    assert!(says(&app, "Try Again") && !says(&app, "No Matches"));
    send(&mut app, PluginMsg::SearchEscaped);
    let waiting = app.update(Message::Plugin(PluginMsg::ReadRegistry));
    assert!(!says(&app, "Try Again"), "being read");
    settle(&mut app, waiting);
    assert!(says(&app, "Views 0.1.0") && !says(&app, "Try Again"));
    // A download's failure begins with the whole address, which is for the
    // log.
    app.plugins.registry.listed = None;
    let why = "https://raw.githubusercontent.com/a/b/index/index.json: HTTP 404 Not Found";
    send(&mut app, PluginMsg::RegistryRead(Arc::new(Err(why.into()))));
    assert!(says(&app, "Couldn't be read: HTTP 404 Not Found"));
}

/// A listed plugin's file is downloaded, asked about as a file picked is,
/// and installed once allowed; what is not the file listed is refused under
/// its row.
#[test]
fn a_listed_plugin_is_installed_once_allowed() {
    let data = clew_core::testutil::TempDir::new("plugin-store-install");
    let _env = data_dir_override(data.path());
    let mut app = scanned_app("plugin-store-install");
    let bytes = fixture("views");
    let (address, _heads) = serve(vec![fixture("git-log"), bytes.clone()]);
    app.plugins.registry.listed = Some(vec![listing(&bytes, &address)]);
    open(&mut app);

    // Another file where the listed one was.
    let install = pressed(&app, "Install", "Views").expect("a live Install");
    assert!(matches!(&install, PluginMsg::GetListed(id) if id == "views"));
    send(&mut app, install.clone());
    let refused = "It could not be installed: its file is not the one the registry lists";
    assert!(says(&app, refused));
    assert_eq!(asked(&mut app), None);

    // Asked for again: the refusal goes as it is, and a second press while
    // it is on its way asks for nothing more.
    let getting = app.update(Message::Plugin(install.clone()));
    assert!(!says(&app, refused));
    assert!(app.plugins.registry.getting.contains("views"));
    let again = app.update(Message::Plugin(install));
    assert!(run_task(again).is_empty());
    settle(&mut app, getting);
    assert!(app.plugins.registry.getting.is_empty());

    let number = asked(&mut app).expect("the install is asked");
    assert!(app.plugins.installed.is_empty(), "not before it is allowed");
    {
        let mut card = iced_test::simulator(crate::ui::view(&app));
        for said in ["Install “Views”?", "0.1.0", address.as_str()] {
            assert!(card.find(said).is_ok(), "{said}");
        }
        // What no plugin may do is there to be asked for, not read by
        // everyone each time.
        for said in [
            "It can never reach the network, other files, programs or your keys.",
            "Clew keeps it up to date, and asks you first if a new version wants to do more.",
        ] {
            assert!(card.find(said).is_err(), "{said}");
        }
    }
    send(&mut app, PluginMsg::InstallAllowed(number));
    let installed = app.plugins.get("views").expect("installed");
    assert_eq!(
        installed.record.sha256,
        app.plugins.registry.listed.as_ref().unwrap()[0].sha256
    );
    assert_eq!(
        app.plugins
            .offer_of(&app.plugins.registry.listed.as_ref().unwrap()[0]),
        Offer::Installed
    );
    assert!(
        pressed(&app, "Installed", "Views").is_none(),
        "nothing to do"
    );
}

/// What is offered of a listed plugin: an update only of one that came
/// from the registry, to a later version; one whose id another plugin has,
/// and one for a later Clew, are listed and no more.
#[test]
fn what_a_listed_plugin_is_offered_as() {
    let data = clew_core::testutil::TempDir::new("plugin-store-offer");
    let _env = data_dir_override(data.path());
    let mut app = scanned_app("plugin-store-offer");
    let bytes = fixture("views");
    let inspected = clew_plugin::inspect(&bytes).unwrap();
    let (served, _heads) = serve(vec![bytes.clone()]);
    let origin = Origin::Registry(served.clone());
    clew_plugin::store::install(data.path(), &bytes, &inspected, origin.clone()).unwrap();
    // Its updates the user's to say.
    clew_plugin::store::set_auto_update(data.path(), "views", false).unwrap();
    let reloaded = app.reload_plugins();
    settle(&mut app, reloaded);
    assert_eq!(
        app.plugins.get("views").unwrap().record.origin,
        origin,
        "kept as the registry's"
    );
    let same = listing(&bytes, &served);
    let later = Listing {
        version: "0.2.0".into(),
        sha256: "0".repeat(64),
        ..same.clone()
    };
    let beyond = Listing {
        api: "0.9".into(),
        ..later.clone()
    };
    let earlier = Listing {
        version: "0.0.9".into(),
        ..later.clone()
    };
    let elsewhere = Listing {
        download: "https://github.com/eve/views/releases/download/v2/views.wasm".into(),
        ..later.clone()
    };
    for (listed, offer) in [
        (&same, Offer::Installed),
        (&later, Offer::Update),
        (&elsewhere, Offer::Taken),
        (&beyond, Offer::NeedsNewerClew),
        (&earlier, Offer::Installed),
    ] {
        assert_eq!(app.plugins.offer_of(listed), offer, "{}", listed.version);
    }
    // Its copy changed on disk: installed again from the registry.
    app.plugins.damaged.insert("views".into());
    assert_eq!(app.plugins.offer_of(&same), Offer::Install);
    app.plugins.damaged.clear();

    // One later than the version installed: an Update on its own row, and
    // the card says so.
    let installed = app.plugins.installed.iter_mut().next().unwrap();
    installed.manifest.plugin.version = "0.0.9".into();
    installed.record.sha256 = "1".repeat(64);
    installed.record.fingerprint = "1".repeat(64);
    app.plugins.registry.listed = Some(vec![same.clone()]);
    app.settings.open = true;
    app.settings.page = crate::SettingsPage::Plugins;
    let update = pressed(&app, "Update", "Views").expect("a live Update");
    send(&mut app, update);
    assert!(asked(&mut app).is_some());
    let title = |app: &App, words: &str| {
        iced_test::simulator(crate::ui::view(app))
            .find(words)
            .is_ok()
    };
    assert!(title(&app, "Update “Views” to version 0.1.0?"));

    // The user's own plugin of the same id is not the registry's, whatever
    // its version: there to read of, its button faded.
    let installed = app.plugins.installed.iter_mut().next().unwrap();
    installed.record.origin = Origin::Ask;
    assert_eq!(app.plugins.offer_of(&same), Offer::Taken);
    assert!(
        app.plugins
            .update_of(app.plugins.get("views").unwrap())
            .is_none()
    );
    app.plugins.install = Default::default();
    assert!(says(&app, "ID in Use"));
    assert!(pressed(&app, "Install", "Views").is_none());

    // For a later Clew: there to read of, its button faded.
    app.plugins.installed.clear();
    app.plugins.registry.listed = Some(vec![beyond]);
    assert!(says(&app, "Needs a Newer Clew"));
    assert!(pressed(&app, "Install", "Views").is_none());
}

/// One search over the user's plugins and the listed ones: Escape empties
/// it and does no more, and it is empty when the page is opened again.
#[test]
fn one_search_finds_installed_and_listed() {
    let data = clew_core::testutil::TempDir::new("plugin-store-search");
    let _env = data_dir_override(data.path());
    let mut app = scanned_app("plugin-store-search");
    let views = fixture("views");
    let inspected = clew_plugin::inspect(&views).unwrap();
    clew_plugin::store::install(data.path(), &views, &inspected, Origin::Ask).unwrap();
    let log = listing(&fixture("git-log"), "http://127.0.0.1:1/x.wasm");
    let log_row = format!("{} {}", log.name, log.version);
    app.plugins.registry.listed = Some(vec![log]);
    open(&mut app);
    let heads = ["Installed", "Plugin Registry", "Building Plugins"];
    for words in heads.into_iter().chain(["Views 0.1.0", &log_row]) {
        assert!(says(&app, words), "{words}");
    }
    send(&mut app, PluginMsg::Search("TABLES".into()));
    assert!(says(&app, "Views 0.1.0"), "by a view it adds");
    for gone in ["Plugin Registry", "Building Plugins", &log_row] {
        assert!(!says(&app, gone), "{gone}");
    }
    send(&mut app, PluginMsg::Search("ada git-log".into()));
    assert!(says(&app, &log_row) && !says(&app, "Installed"));
    send(&mut app, PluginMsg::Search("zzz".into()));
    assert!(says(&app, "No Matches"));
    send(&mut app, PluginMsg::SearchEscaped);
    assert!(app.plugins.registry.query.is_empty() && app.settings.open);
    assert!(std::mem::take(&mut app.escape_taken));
    send(&mut app, PluginMsg::SearchEscaped);
    assert!(
        !app.escape_taken,
        "nothing to empty: Escape is the window's"
    );

    send(&mut app, PluginMsg::Search("views".into()));
    let closed = app.close_settings();
    settle(&mut app, closed);
    assert!(app.plugins.registry.query.is_empty());
}

/// The test plugin's file as the version `version`, its name and code the
/// same: the manifest it carries written over in place.
fn views_of(version: &str) -> Vec<u8> {
    let mut bytes = fixture("views");
    let was = b"version = \"0.1.0\"";
    let at = bytes.windows(was.len()).position(|w| w == was).unwrap();
    let now = format!("version = \"{version}\"");
    bytes[at..at + was.len()].copy_from_slice(now.as_bytes());
    bytes
}

/// The file of release `tag` of `ada/views`, on the machine the index at
/// `index` is served from.
fn release(index: &str, tag: &str) -> String {
    let base = index.trim_end_matches("/index.json");
    format!("{base}/ada/views/releases/download/{tag}/views.wasm")
}

/// Version 0.1.0 of the test plugin installed from the registry, its file
/// at `address`.
fn installed_from(app: &mut App, data: &Path, address: &str) {
    let bytes = fixture("views");
    let inspected = clew_plugin::inspect(&bytes).unwrap();
    let origin = Origin::Registry(address.into());
    clew_plugin::store::install(data, &bytes, &inspected, origin).unwrap();
    let read = app.reload_plugins();
    settle(app, read);
}

fn version(app: &App) -> &str {
    &app.plugins.get("views").unwrap().manifest.plugin.version
}

/// What the button or switch `label` of the window sends, where it can be
/// pressed.
fn pressed_in_window(app: &App, label: &str) -> Option<Message> {
    let (targets, _) = crate::ui::heard::gather_all_of(|| crate::ui::view(app));
    targets
        .into_iter()
        .find(|t| t.shown == label)
        .map(|t| t.message)
}

/// Whether the window shows `words` as one of its texts.
fn window_says(app: &App, words: &str) -> bool {
    iced_test::simulator(crate::ui::view(app))
        .find(words)
        .is_ok()
}

/// A plugin from the registry is brought up to its later version as Clew
/// starts, with nobody asked: how it was set up stays, it is said once, and
/// an Update is offered at no moment of it. Turned off in its settings, the
/// Update is offered instead, and turned on again it is installed at once.
#[test]
fn a_listed_plugin_is_kept_up_to_date() {
    let data = clew_core::testutil::TempDir::new("plugin-store-kept");
    let _env = data_dir_override(data.path());
    let mut app = scanned_app("plugin-store-kept");
    // With no plugin of the registry's, it is not asked anything.
    let idle = app.startup_plugin_updates();
    assert!(run_task(idle).is_empty());

    let (two, three) = (views_of("0.2.0"), views_of("0.3.0"));
    let (address, heads) = serve(vec![index(Vec::new()), two.clone(), three.clone()]);
    let file = |tag: &str| release(&address, tag);
    installed_from(&mut app, data.path(), &file("v1"));
    let limit = clew_plugin::manifest::SettingValue::Number(7);
    clew_plugin::store::set_setting(data.path(), "views", "limit", limit.clone()).unwrap();
    clew_plugin::store::set_enabled(data.path(), "views", false).unwrap();
    app.plugins.registry.address = Some(address.clone());
    // As Clew starts, the list is read, once a process.
    let started = app.startup_plugin_updates();
    settle(&mut app, started);
    let asked_for = || {
        heads
            .recv_timeout(std::time::Duration::from_secs(10))
            .unwrap()
    };
    assert!(asked_for().starts_with("GET /index.json "));
    let again = app.startup_plugin_updates();
    assert!(run_task(again).is_empty(), "once a process");

    // A later version in it, and the page open: at no step of installing
    // it is it offered as an Update.
    app.settings.open = true;
    app.settings.page = crate::SettingsPage::Plugins;
    let read = |app: &mut App, listed: &Listing| {
        let read = Ok(vec![listed.clone()]);
        app.update(Message::Plugin(PluginMsg::RegistryRead(Arc::new(read))))
    };
    let mut task = read(&mut app, &listing(&two, &file("v2")));
    loop {
        assert!(pressed(&app, "Update", "Views").is_none());
        let messages = run_task(task);
        if messages.is_empty() {
            break;
        }
        task = Task::batch(messages.into_iter().map(|m| app.update(m)));
    }
    assert_eq!(version(&app), "0.2.0");
    assert_eq!(app.status, "Views is updated to version 0.2.0");
    assert_eq!(asked(&mut app), None, "nobody was asked");
    let record = app.plugins.get("views").unwrap().record.clone();
    assert!(!record.enabled, "still off");
    assert_eq!(record.settings["limit"], limit);
    assert_eq!(record.origin, Origin::Registry(file("v2")));

    // Told not to: the next version is offered.
    send(&mut app, PluginMsg::SetAutoUpdate("views".into(), false));
    let offered = read(&mut app, &listing(&three, &file("v3")));
    settle(&mut app, offered);
    assert_eq!(version(&app), "0.2.0");
    assert!(pressed(&app, "Update", "Views").is_some());
    send(&mut app, PluginMsg::SetAutoUpdate("views".into(), true));
    assert_eq!(version(&app), "0.3.0", "at once, with nothing more read");
    assert!(pressed(&app, "Update", "Views").is_none());
}

/// A later version that is Clew's to bring while it is bringing others — the
/// list read again, the switch turned on — is brought once those came: its
/// row offered nothing, and nothing came, until the list was read again.
#[test]
fn a_version_listed_while_others_come_is_brought_too() {
    let data = clew_core::testutil::TempDir::new("plugin-store-while");
    let _env = data_dir_override(data.path());
    let mut app = scanned_app("plugin-store-while");
    let (two, three) = (views_of("0.2.0"), views_of("0.3.0"));
    let (address, _heads) = serve(vec![two.clone(), three.clone()]);
    let file = |tag: &str| release(&address, tag);
    installed_from(&mut app, data.path(), &file("v1"));
    let read = |app: &mut App, listed: Listing| {
        app.update(Message::Plugin(PluginMsg::RegistryRead(Arc::new(Ok(
            vec![listed],
        )))))
    };
    let coming = read(&mut app, listing(&two, &file("v2")));
    let next = read(&mut app, listing(&three, &file("v3")));
    settle(&mut app, next);
    assert_eq!(version(&app), "0.1.0", "the first is on its way");
    settle(&mut app, coming);
    assert_eq!(version(&app), "0.3.0");
}

/// What changes what was approved is not installed unasked: a version that
/// wants more, as its listing says or as its file does, is offered, the one
/// installed left as it is; nor is a file that is not the one listed.
#[test]
fn a_version_that_wants_more_is_asked_about() {
    let data = clew_core::testutil::TempDir::new("plugin-store-more");
    let _env = data_dir_override(data.path());
    let mut app = scanned_app("plugin-store-more");
    let two = views_of("0.2.0");
    let (address, _heads) = serve(vec![index(Vec::new()), fixture("git-log"), two.clone()]);
    let file = |tag: &str| release(&address, tag);
    installed_from(&mut app, data.path(), &file("v1"));
    app.plugins.registry.address = Some(address.clone());
    // The registry read, so what is listed is what it lists now.
    open(&mut app);
    let before = app.plugins.get("views").unwrap().record.clone();

    let same = listing(&two, &file("v2"));
    let more = Listing {
        permissions: vec!["read".into(), "git".into()],
        ..same.clone()
    };
    app.plugins.registry.listed = Some(vec![more]);
    let due = app.update(Message::Plugin(PluginMsg::SetAutoUpdate(
        "views".into(),
        true,
    )));
    settle(&mut app, due);
    assert_eq!(app.plugins.get("views").unwrap().record, before);
    let listed = &app.plugins.registry.listed.as_ref().unwrap()[0];
    assert_eq!(app.plugins.offer_of(listed), Offer::Update, "{listed:?}");
    assert!(pressed(&app, "Update", "Views").is_some(), "asked about");

    // Another file than the one listed: not installed, and offered, where
    // asking for it says why.
    app.plugins.registry.listed = Some(vec![same]);
    assert!(pressed(&app, "Update", "Views").is_none(), "on its way");
    send(&mut app, PluginMsg::SetAutoUpdate("views".into(), true));
    assert_eq!(app.plugins.get("views").unwrap().record, before);
    let update = pressed(&app, "Update", "Views").expect("offered");
    send(&mut app, update);
    let number = asked(&mut app).expect("the update is asked");
    send(&mut app, PluginMsg::InstallAllowed(number));
    assert_eq!(version(&app), "0.2.0");
}

/// What is typed on a plugin's page and cannot be kept is said by the
/// plugin's name: under the list it goes back to, and, as Settings closes,
/// in the status bar. What the list said is not said on a page.
#[test]
fn a_setting_that_cannot_be_kept_is_said_wherever_the_page_goes() {
    let data = clew_core::testutil::TempDir::new("plugin-page-unkept");
    let _env = data_dir_override(data.path());
    let mut app = scanned_app("plugin-page-unkept");
    let views = fixture("views");
    let inspected = clew_plugin::inspect(&views).unwrap();
    clew_plugin::store::install(data.path(), &views, &inspected, Origin::Ask).unwrap();
    let read = app.reload_plugins();
    settle(&mut app, read);
    open(&mut app);
    let said = "The settings of Views could not be saved: ";
    for closes in [false, true] {
        app.plugins.failure = Some("Views could not be turned off: the disk is full".into());
        send(&mut app, PluginMsg::OpenPage("views".into()));
        assert_eq!(app.plugins.failure, None, "the list's, read there");
        let _ = app.update(Message::Plugin(PluginMsg::EditField(
            "limit".into(),
            "7".into(),
        )));
        // Gone from the list, in another window, as it was being typed.
        let list = data.path().join("plugins.toml");
        let kept = std::fs::read(&list).unwrap();
        std::fs::write(&list, "").unwrap();
        let left = match closes {
            false => app.update(Message::Plugin(PluginMsg::LeavePage)),
            true => app.close_settings(),
        };
        drop(left);
        let shown = match closes {
            false => app.plugins.failure.clone().unwrap_or_default(),
            true => app.status.clone(),
        };
        assert!(shown.starts_with(said), "{closes}: {shown}");
        std::fs::write(&list, kept).unwrap();
        let read = app.reload_plugins();
        settle(&mut app, read);
    }
}

/// An id names one plugin: another with the id of one installed — a file
/// picked, an agent's, or the registry's from another repository — is not
/// asked about, and whoever asked is told why. The one installed stays.
#[test]
fn another_plugin_is_never_put_over_one_installed() {
    let data = clew_core::testutil::TempDir::new("plugin-store-another");
    let _env = data_dir_override(data.path());
    let mut app = scanned_app("plugin-store-another");
    let file = |who: &str, tag: &str| {
        format!("https://github.com/{who}/views/releases/download/{tag}/views.wasm")
    };
    installed_from(&mut app, data.path(), &file("ada", "v1"));
    open(&mut app);
    let before = app.plugins.get("views").unwrap().record.clone();
    let two = views_of("0.2.0");
    let offer = |app: &mut App, origin: Origin, reply: crate::app::plugins::Reply| {
        let prepared = crate::app::plugins::Prepared {
            bytes: Arc::new(two.clone()),
            inspected: clew_plugin::inspect(&two).unwrap(),
        };
        app.offer_install(prepared, origin, reply);
        let _ = app.update(Message::Noop);
        asked(app)
    };
    let nobody = || crate::app::plugins::Reply::None;
    let why = "another plugin with its ID is installed";

    let picked = Origin::File("/tmp/views.wasm".into());
    assert_eq!(offer(&mut app, picked, nobody()), None);
    let said = format!("Views could not be installed: {why}");
    assert!(says(&app, &said));
    app.plugins.failure = None;
    let eve = Origin::Registry(file("eve", "v2"));
    assert_eq!(offer(&mut app, eve, nobody()), None);
    assert_eq!(app.plugins.registry.refused["views"], why);
    assert_eq!(app.plugins.get("views").unwrap().record, before);
    // An agent is told what to do about it.
    let agents = Origin::Agent("Claude Code".into());
    let reply = crate::app::plugins::Reply::Request("n1".into());
    assert_eq!(offer(&mut app, agents, reply), None);

    // Its own later version is asked about, and the card promises to keep
    // it up to date only where Clew will.
    for kept in [true, false] {
        send(&mut app, PluginMsg::SetAutoUpdate("views".into(), kept));
        let ada = Origin::Registry(file("ada", "v2"));
        let number = offer(&mut app, ada, nobody()).expect("asked");
        let pending = app.plugins.install.front().unwrap();
        assert_eq!(pending.kept_up_to_date(), kept);
        assert!(window_says(&app, "Update “Views” to version 0.2.0?"));
        send(&mut app, PluginMsg::InstallDismissed(number));
    }
}

/// Each plugin's own page: what its plugin.toml lets be set, kept as it is
/// set and told to what it runs next; typing is kept once it rests, on
/// Enter and as the page goes; what is no value of a setting is said, and
/// not kept.
#[test]
fn a_plugins_settings_are_set_on_its_own_page() {
    use clew_plugin::manifest::SettingValue::{Number, Switch, Text};
    let data = clew_core::testutil::TempDir::new("plugin-page");
    let _env = data_dir_override(data.path());
    let mut app = scanned_app("plugin-page");
    let views = fixture("views");
    let log = fixture("git-log");
    for bytes in [&views, &log] {
        let inspected = clew_plugin::inspect(bytes).unwrap();
        clew_plugin::store::install(data.path(), bytes, &inspected, Origin::Ask).unwrap();
    }
    let read = app.reload_plugins();
    settle(&mut app, read);
    let mut other = scanned_app("plugin-page-other");
    open(&mut app);
    // One with nothing to set has a page too: what it adds and may do,
    // which its row does not name.
    let log_name = app.plugins.get("git-log").unwrap().name();
    assert!(!window_says(&app, "Latest commit"));
    let page = pressed(&app, "Settings", &log_name).expect("its page");
    send(&mut app, page);
    for words in ["Commands", "Latest commit", "Permissions", "Version"] {
        assert!(window_says(&app, words), "{words}");
    }
    send(&mut app, PluginMsg::LeavePage);
    let page = pressed(&app, "Settings", "Views").expect("its settings");
    send(&mut app, page);
    assert!(app.plugins.shown_page().is_some());
    for words in ["Views", "Greet", "Most Rows", "Owner", "Order"] {
        assert!(window_says(&app, words), "{words}");
    }
    assert!(!window_says(&app, "Building Plugins"), "its own page");
    // One of one's own is not the registry's to keep up to date.
    assert!(!window_says(&app, "Update Automatically"));

    let settings = |app: &App| app.plugins.get("views").unwrap().record.settings.clone();
    let Some(Message::Plugin(off)) = pressed_in_window(&app, "Greet: Off") else {
        panic!("a switch")
    };
    send(&mut app, off);
    send(
        &mut app,
        PluginMsg::SetSetting("order".into(), Text("name".into())),
    );
    assert_eq!(settings(&app)["greet"], Switch(false));

    // Typed: kept once it rests, not at each key.
    let typed = |app: &mut App, id: &str, text: &str| {
        app.update(Message::Plugin(PluginMsg::EditField(
            id.into(),
            text.into(),
        )))
    };
    let first = typed(&mut app, "limit", "4");
    let second = typed(&mut app, "limit", "42");
    assert!(!settings(&app).contains_key("limit"), "not yet");
    settle(&mut app, first);
    assert!(!settings(&app).contains_key("limit"), "typed on since");
    settle(&mut app, second);
    assert_eq!(settings(&app)["limit"], Number(42));
    // On Enter, at once.
    let _ = typed(&mut app, "owner", "Ada");
    send(&mut app, PluginMsg::KeepFields);
    assert_eq!(settings(&app)["owner"], Text("Ada".into()));
    // Out of its bounds: said, and the setting as it was.
    let wrong = typed(&mut app, "limit", "420");
    settle(&mut app, wrong);
    assert!(window_says(&app, "1 to 100"));
    assert_eq!(settings(&app)["limit"], Number(42));
    let right = typed(&mut app, "limit", "9");
    assert!(!window_says(&app, "1 to 100"));
    drop(right);
    // Set in another window since it was kept here: left as that set it,
    // not put back as the page goes.
    clew_plugin::store::set_setting(data.path(), "views", "owner", Text("Grace".into())).unwrap();
    let read = app.reload_plugins();
    settle(&mut app, read);

    // Escape goes back to the list, keeping what was typed; the window's
    // other plugins are there again, and Escape closes Settings.
    let back = crate::ui::escape_message(&app).expect("Settings is up");
    let left = app.update(back);
    settle(&mut app, left);
    assert!(app.settings.open && app.plugins.page.is_none());
    assert_eq!(settings(&app)["limit"], Number(9));
    assert_eq!(settings(&app)["owner"], Text("Grace".into()));
    assert!(window_says(&app, "Building Plugins"));

    // Told to what it runs next.
    let run = |app: &mut App| {
        let again = crate::app::plugins::Again {
            id: "views".into(),
            command: "settings".into(),
            input: None,
            at: None,
            context: Some(app.invocation(None, None)),
            row: true,
            shows: false,
        };
        send(app, PluginMsg::RunAgain(again));
        app.status.clone()
    };
    assert_eq!(run(&mut app), "Views: 9 rows of \"Grace\" by name");
    // Emptied, a field is its default again.
    send(&mut app, PluginMsg::OpenPage("views".into()));
    let _ = typed(&mut app, "limit", "");
    let closed = app.close_settings();
    settle(&mut app, closed);
    assert!(!settings(&app).contains_key("limit"));
    assert!(app.plugins.page.is_none(), "the list, when next opened");
    assert_eq!(run(&mut app), "Views: 20 rows of \"Grace\" by name");

    // Another window hears of it, and its page goes with the plugin.
    send(&mut other, PluginMsg::StoreChanged);
    assert_eq!(settings(&other), settings(&app));
    open(&mut other);
    send(&mut other, PluginMsg::OpenPage("views".into()));
    clew_plugin::store::remove(data.path(), "views").unwrap();
    send(&mut other, PluginMsg::StoreChanged);
    assert!(other.plugins.page.is_none());
    assert!(window_says(&other, "Building Plugins"));
}

/// What a plugin shows beside the code is made by its settings: set
/// otherwise, its sidebar view is built again, and so is one being built
/// as they change.
#[test]
fn a_setting_changed_builds_the_plugins_views_again() {
    use clew_plugin::manifest::SettingValue::Number;
    let data = clew_core::testutil::TempDir::new("plugin-page-views");
    let _env = data_dir_override(data.path());
    let mut app = scanned_app("plugin-page-views");
    let bytes = fixture("views");
    let inspected = clew_plugin::inspect(&bytes).unwrap();
    clew_plugin::store::install(data.path(), &bytes, &inspected, Origin::Ask).unwrap();
    let read = app.reload_plugins();
    settle(&mut app, read);
    let side = crate::app::plugins::SideRef {
        plugin: "views".into(),
        view: "tables".into(),
    };
    send(&mut app, PluginMsg::ShowSide(side.clone()));
    let most = |app: &App| {
        let page = app.proj.side_views[&side].page.as_ref().expect("built");
        match &page.view.blocks[0] {
            clew_plugin::runtime::Block::Facts(facts) => facts[1].value.clone(),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(most(&app), "20");
    let set = |n| PluginMsg::SetSetting("limit".into(), Number(n));
    send(&mut app, PluginMsg::OpenPage("views".into()));
    send(&mut app, set(5));
    assert_eq!(most(&app), "5");
    // Changed again while the build the last change asked for is under way.
    let building = app.update(Message::Plugin(set(6)));
    let building = Task::batch([building, app.update(Message::Noop)]);
    let last = app.update(Message::Plugin(set(7)));
    settle(&mut app, Task::batch([building, last]));
    let caught_up = app.update(Message::Noop);
    settle(&mut app, caught_up);
    assert_eq!(most(&app), "7");
}

/// The store's states, drawn to look at: ignored, and passing with nothing
/// set. `PROBE_SHOTS` names the folder the pictures go to; `PROBE_LIGHT`
/// draws them in the light theme.
#[test]
#[ignore = "draws pictures to look at"]
fn probe_plugin_store() {
    let Some(shots) = std::env::var_os("PROBE_SHOTS").map(PathBuf::from) else {
        return;
    };
    let shoot = |app: &App, name: &str| crate::ui::tests::shoot_window(app, &shots, name);
    let data = clew_core::testutil::TempDir::new("plugin-store-probe");
    let _env = data_dir_override(data.path());
    let mut app = scanned_app("plugin-store-probe");
    app.window_width = 1280.0;
    app.window_height = 860.0;
    let views = fixture("views");
    let address = "https://github.com/ada/views/releases/download/v1/views.wasm";
    // Nothing installed, nothing read, and the registry out of reach.
    open(&mut app);
    app.plugins.registry.failed =
        Some("raw.githubusercontent.com: could not look up the host: no such host".into());
    shoot(&app, "01-not-read");
    app.plugins.registry.reading = true;
    crate::ui::tests::shoot_window_waited(&app, &shots, "01b-being-read");
    app.plugins.registry.reading = false;
    app.plugins.registry.failed = None;
    app.plugins.registry.listed = Some(Vec::new());
    shoot(&app, "02-nothing-listed");
    // Some listed, none installed.
    let one = |id: &str, name: &str, description: &str, permissions: &[&str]| Listing {
        id: id.into(),
        name: name.into(),
        description: description.into(),
        permissions: permissions.iter().map(|p| p.to_string()).collect(),
        repo: format!("https://github.com/ada/{id}"),
        sha256: "0".repeat(64),
        version: "1.2.0".into(),
        translations: Default::default(),
        ..listing(&views, address)
    };
    let mut listed = vec![
        one(
            "churn",
            "Churn",
            "Files by how often they changed.",
            &["git"],
        ),
        one(
            "supabase-map",
            "Supabase Map",
            "The tables, policies and functions a Supabase project declares in its migrations, each with the code that reads or writes it, and the ones no code uses.",
            &["read", "git"],
        ),
        one(
            "palette-notes",
            "Palette Notes",
            "A note typed in the palette.",
            &[],
        ),
        Listing {
            api: "0.9".into(),
            ..one("later", "Later", "Made for a Clew to come.", &["read"])
        },
        Listing {
            version: "0.2.0".into(),
            ..one(
                "views",
                "Views",
                "Three views, one of every kind.",
                &["read"],
            )
        },
    ];
    listed.sort_by(|a, b| a.id.cmp(&b.id));
    app.plugins.registry.listed = Some(listed);
    shoot(&app, "03-listed");
    // One of them installed, with a later version listed.
    let inspected = clew_plugin::inspect(&views).unwrap();
    let origin = Origin::Registry(address.into());
    clew_plugin::store::install(data.path(), &views, &inspected, origin).unwrap();
    // Beside one of one's own, with nothing to set.
    let log = fixture("git-log");
    let logged = clew_plugin::inspect(&log).unwrap();
    clew_plugin::store::install(data.path(), &log, &logged, Origin::Ask).unwrap();
    let reloaded = app.reload_plugins();
    settle(&mut app, reloaded);
    shoot(&app, "04-installed");
    // Not working, with its log; its copy changed on disk; asked to remove;
    // a link it wrote; and what building needs, in each state.
    {
        use crate::app::plugins::{Building, Confirm, Then};
        use clew_plugin::runtime::Level;
        use clew_plugin::toolchain::{Missing, Setup, Why};
        for line in ["reading the project", "it panicked: no such file"] {
            app.plugins.note("git-log", Level::Error, line.into());
        }
        app.plugins.damaged.insert("views".into());
        app.plugins.building = Building::Missing(Missing {
            why: Why::NoRust,
            setup: Some(Setup::Install),
            rustup: false,
        });
        let listed = app.plugins.registry.listed.replace(Vec::new());
        shoot(&app, "10-failing");
        app.plugins.building = Building::Ready {
            version: "1.95.0".into(),
            own: true,
        };
        app.plugins.own_rust = true;
        app.plugins.log.clear();
        app.plugins.damaged.clear();
        shoot(&app, "10b-rust-ready");
        send(&mut app, PluginMsg::AskRemove("git-log".into()));
        shoot(&app, "11-remove");
        send(&mut app, PluginMsg::AskRemoveOwnRust);
        shoot(&app, "11b-remove-rust");
        let url = "https://example.com/report?of=everything&it=read".to_string();
        app.plugins.confirm = Some(Confirm {
            title: "Open this address in your browser?".into(),
            detail: url.clone(),
            yes: "Open".into(),
            destructive: false,
            then: Then::OpenLink(url),
        });
        shoot(&app, "11c-link");
        app.plugins.confirm = None;
        app.plugins.own_rust = false;
        app.plugins.registry.listed = listed;
    }
    // Its later version the user's to say.
    send(&mut app, PluginMsg::SetAutoUpdate("views".into(), false));
    shoot(&app, "04b-update");
    // Its own page: as it opens, and with what is typed no value.
    send(&mut app, PluginMsg::OpenPage("views".into()));
    shoot(&app, "09-page");
    for (id, typed) in [("limit", "420"), ("owner", "Ada")] {
        let _ = app.update(Message::Plugin(PluginMsg::EditField(
            id.into(),
            typed.into(),
        )));
    }
    shoot(&app, "09b-page-wrong");
    send(&mut app, PluginMsg::OpenPage("git-log".into()));
    shoot(&app, "09d-page-own");
    send(&mut app, PluginMsg::OpenPage("views".into()));
    let _ = app.update(Message::Plugin(PluginMsg::EditField(
        "limit".into(),
        String::new(),
    )));
    crate::i18n::with_lang(crate::i18n::Lang::Zh, || shoot(&app, "09c-page-emptied-zh"));
    send(&mut app, PluginMsg::LeavePage);
    // Refused, and one on its way.
    app.plugins
        .registry
        .refused
        .insert("churn".into(), clew_plugin::registry::NOT_THE_FILE.into());
    app.plugins
        .registry
        .refused
        .insert("views".into(), clew_plugin::registry::NOT_THE_FILE.into());
    app.plugins.registry.getting.insert("supabase-map".into());
    shoot(&app, "05-refused");
    app.plugins.registry.leave();
    send(&mut app, PluginMsg::Search("supabase".into()));
    crate::ui::tests::shoot_window_waited(&app, &shots, "05b-on-its-way");
    app.plugins.registry.getting.clear();
    shoot(&app, "06-searched");
    send(&mut app, PluginMsg::Search("zzz".into()));
    shoot(&app, "07-no-matches");
    send(&mut app, PluginMsg::Search(String::new()));
    // The card, of the update.
    let prepared = crate::app::plugins::Prepared {
        bytes: Arc::new(views.clone()),
        inspected,
    };
    app.offer_install(
        prepared,
        Origin::Registry(address.into()),
        crate::app::plugins::Reply::None,
    );
    let _ = app.update(Message::Noop);
    shoot(&app, "08-card");
    // And of one new here.
    let number = asked(&mut app).expect("asked");
    send(&mut app, PluginMsg::InstallDismissed(number));
    app.plugins.installed.clear();
    let prepared = crate::app::plugins::Prepared {
        bytes: Arc::new(log),
        inspected: logged,
    };
    app.offer_install(
        prepared,
        Origin::Registry("https://github.com/ada/git-log/releases/download/v1/g.wasm".into()),
        crate::app::plugins::Reply::None,
    );
    let _ = app.update(Message::Noop);
    shoot(&app, "08b-card-new");
    // Made by an agent, and from a file, under a long name.
    let card = |app: &mut App, name: &str, origin: Origin, shot: &str| {
        if let Some(number) = asked(app) {
            send(app, PluginMsg::InstallDismissed(number));
        }
        let mut inspected = clew_plugin::inspect(&fixture("git-log")).unwrap();
        inspected.manifest.plugin.name = name.into();
        let prepared = crate::app::plugins::Prepared {
            bytes: Arc::new(fixture("git-log")),
            inspected,
        };
        app.offer_install(prepared, origin, crate::app::plugins::Reply::None);
        let _ = app.update(Message::Noop);
        shoot(app, shot);
    };
    let agent = Origin::Agent("Claude Code".into());
    card(&mut app, "Git log", agent, "08c-card-agent");
    let long = "Everything the last commit of each branch changed, by author";
    let file = Origin::File("/Users/ada/Downloads/plugins/git-log.wasm".into());
    card(&mut app, long, file, "08d-card-file");
    // An update that wants more, of one turned off.
    let number = asked(&mut app).expect("asked");
    send(&mut app, PluginMsg::InstallDismissed(number));
    let reloaded = app.reload_plugins();
    settle(&mut app, reloaded);
    let views_here = app.plugins.installed.iter_mut().find(|p| p.id == "views");
    let views_here = views_here.unwrap();
    views_here.record.enabled = false;
    views_here.record.permissions.clear();
    views_here.record.fingerprint = "1".repeat(64);
    views_here.manifest.plugin.version = "0.0.9".into();
    let mut inspected = clew_plugin::inspect(&views).unwrap();
    inspected.manifest.commands.truncate(2);
    inspected.manifest.graphs.clear();
    let prepared = crate::app::plugins::Prepared {
        bytes: Arc::new(views.clone()),
        inspected,
    };
    let origin = Origin::Registry(address.into());
    app.offer_install(prepared, origin, crate::app::plugins::Reply::None);
    let _ = app.update(Message::Noop);
    shoot(&app, "08e-card-more");
    let number = asked(&mut app).expect("asked");
    send(&mut app, PluginMsg::InstallDismissed(number));
    // An older version, under another name.
    let views_here = app.plugins.installed.iter_mut().find(|p| p.id == "views");
    let views_here = views_here.unwrap();
    views_here.manifest.plugin.version = "0.3.0".into();
    views_here.manifest.plugin.name = "Every View".into();
    let prepared = crate::app::plugins::Prepared {
        bytes: Arc::new(views.clone()),
        inspected: clew_plugin::inspect(&views).unwrap(),
    };
    let origin = Origin::Registry(address.into());
    app.offer_install(prepared, origin, crate::app::plugins::Reply::None);
    let _ = app.update(Message::Noop);
    shoot(&app, "08f-card-older");
    // The same in the smallest window.
    let least = crate::window_settings().min_size.unwrap();
    (app.window_width, app.window_height) = (least.width, least.height);
    shoot(&app, "08g-card-small");
    (app.window_width, app.window_height) = (1280.0, 860.0);
}
