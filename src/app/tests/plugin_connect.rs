//! Connecting a plugin to a service, on its page in Settings → Plugins:
//! against Clew's test plugin for one (`service`), and a service run on
//! this machine in place of the one its `plugin.toml` lists.

use super::*;
use crate::app::plugins::PluginMsg;
use crate::app::plugins::connecting::{self, Secret};
use clew_plugin::runtime::Block;
use clew_plugin::store::Origin;

const ADDRESS: &str = "https://api.example.com";
const TOKEN: &str = "sbp_good";

fn fixture(name: &str) -> Vec<u8> {
    let at = format!("crates/clew-plugin/fixtures/{name}.wasm");
    std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join(at)).unwrap()
}

/// A service that takes [`TOKEN`] and no other, for as long as the test
/// runs, in place of the one at [`ADDRESS`]. What each request asked for is
/// sent to the receiver.
fn serve() -> std::sync::mpsc::Receiver<String> {
    let (heads, here) = serve_here();
    clew_plugin::connect::served::serve(ADDRESS, &here);
    heads
}

/// [`serve`], where it is and in place of none.
fn serve_here() -> (std::sync::mpsc::Receiver<String>, String) {
    use std::io::Write;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let here = format!("http://{}", listener.local_addr().unwrap());
    let (asked, heads) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        while let Ok((mut conn, _)) = listener.accept() {
            let head = clew_core::testutil::read_http(&mut conn).head;
            let (status, body) = match head.contains(&format!("Bearer {TOKEN}\r\n")) {
                true => ("200 OK", "[\"shop\"]"),
                false => ("401 Unauthorized", "{}"),
            };
            let long = body.len();
            let answer = format!("HTTP/1.1 {status}\r\nContent-Length: {long}\r\n\r\n{body}");
            // Told before it is answered: whoever holds the answer can count
            // the requests on the spot.
            if asked.send(head).is_err() {
                return;
            }
            let _ = conn.write_all(answer.as_bytes());
        }
    });
    (heads, here)
}

fn send(app: &mut App, msg: PluginMsg) {
    let task = app.update(Message::Plugin(msg));
    settle(app, task);
}

/// Run `command` of the plugin, as a row or the palette does.
fn run(app: &mut App, command: &str, input: Option<&str>) {
    let again = crate::app::plugins::Again {
        id: "service".into(),
        command: command.into(),
        input: input.map(String::from),
        at: None,
        context: None,
        row: true,
        shows: false,
    };
    send(app, PluginMsg::RunAgain(again));
}

/// Whether the window, as drawn, says `words`.
fn says(app: &App, words: &str) -> bool {
    let size = iced::Size::new(1280.0, 860.0);
    let mut window =
        iced_test::Simulator::with_size(Default::default(), size, crate::ui::view(app));
    window.find(words).is_ok()
}

/// What the plugin's page lists: the answer to its request.
fn answer(app: &App) -> String {
    let page = app.proj.plugin_page.as_ref().expect("a page");
    let Some(Block::Items(items)) = page.view.blocks.first() else {
        panic!("{:?}", page.view);
    };
    items[0].title.clone()
}

/// A service is connected where its plugin asks for it: the plugin's page
/// in Settings, whose token is kept once the service has taken it, is in
/// nothing Clew prints, and goes as the user says.
#[test]
fn a_service_is_connected_on_its_plugins_page() {
    let dir = test_dir("plugin-connect");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let _env = data_dir_override(&dir);
    let asked = serve();
    let bytes = fixture("service");
    let inspected = clew_plugin::inspect(&bytes).unwrap();
    clew_plugin::store::install(&dir, &bytes, &inspected, Origin::Ask).unwrap();
    let mut app = scanned_app("plugin-connect-project");
    let reloaded = app.reload_plugins();
    settle(&mut app, reloaded);

    // Nothing is sent before there is a token.
    run(&mut app, "ask", Some("api get /v1/projects"));
    assert_eq!(answer(&app), "not connected");
    assert!(asked.try_recv().is_err());
    assert!(!app.settings.open);

    // Its command asks for the service: its page in Settings is shown.
    run(&mut app, "connect", None);
    assert!(app.settings.open);
    for words in ["Example", "Create a Token", "Connect"] {
        assert!(says(&app, words), "{words}");
    }
    assert!(says(
        &app,
        "Connects to api.example.com, Connects to Your Own Server"
    ));
    assert!(!says(&app, "Disconnect"));

    // With nothing typed there is nothing to ask with.
    let api = || "api".to_string();
    send(&mut app, PluginMsg::Connect(api()));
    assert!(asked.try_recv().is_err());

    // One the service does not take is said so, and not kept.
    let typed = |words: &str| PluginMsg::EditToken(api(), Secret(words.into()));
    assert!(!format!("{:?}", typed("sbp_bad")).contains("sbp_bad"));
    send(&mut app, typed("sbp_bad"));
    send(&mut app, PluginMsg::Connect(api()));
    assert!(asked.recv().unwrap().contains("Bearer sbp_bad"));
    let refused = "Example does not accept this token.";
    assert!(says(&app, refused));
    assert!(app.settings.open);
    // Typing another is a new try.
    send(&mut app, typed("two words"));
    assert!(!says(&app, refused));
    send(&mut app, PluginMsg::Connect(api()));
    assert!(says(&app, "This is not a token."));
    assert!(asked.try_recv().is_err(), "no request can carry it");

    // One it takes is kept, Settings goes, and the command runs again.
    send(&mut app, typed(&format!(" {TOKEN}\n")));
    send(&mut app, PluginMsg::Connect(api()));
    assert!(!app.settings.open);
    assert_eq!(app.status, "Service: Connect: connected");
    assert!(asked.recv().unwrap().starts_with("GET /v1/projects "));
    let debugged = format!("{:?}", app.plugins.page);
    assert!(!debugged.contains(TOKEN), "{debugged}");

    run(&mut app, "ask", Some("api get /v1/projects"));
    assert_eq!(answer(&app), "[\"shop\"]");
    assert!(asked.recv().unwrap().contains(TOKEN));

    // Opened by the user, the page has the way to disconnect it.
    send(&mut app, PluginMsg::OpenPage("service".into()));
    let opened = app.update(Message::Settings(SettingsMsg::OpenAt(
        crate::SettingsPage::Plugins,
    )));
    settle(&mut app, opened);
    send(&mut app, PluginMsg::OpenPage("service".into()));
    assert!(says(&app, "Disconnect") && !says(&app, "Create a Token"));
    send(&mut app, PluginMsg::Disconnect(api()));
    assert!(says(&app, "Create a Token") && !says(&app, "Disconnect"));
    run(&mut app, "ask", Some("api get /v1/projects"));
    assert_eq!(answer(&app), "not connected");
    assert!(asked.try_recv().is_err());
}

/// A row that only has the service connected leaves its page as it is, and
/// once it is connected that page is shown anew.
#[test]
fn a_page_is_made_again_by_the_token_its_row_asked_for() {
    let dir = test_dir("plugin-connect-page");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let _env = data_dir_override(&dir);
    let asked = serve();
    let bytes = fixture("service");
    let inspected = clew_plugin::inspect(&bytes).unwrap();
    clew_plugin::store::install(&dir, &bytes, &inspected, Origin::Ask).unwrap();
    let mut app = scanned_app("plugin-connect-page-project");
    let reloaded = app.reload_plugins();
    settle(&mut app, reloaded);
    run(&mut app, "ask", Some("api get /v1/projects"));
    assert_eq!(answer(&app), "not connected");
    run(&mut app, "connect", Some("quietly"));
    assert!(app.settings.open);
    assert_eq!(answer(&app), "not connected");
    let typed = PluginMsg::EditToken("api".into(), Secret(TOKEN.into()));
    send(&mut app, typed);
    send(&mut app, PluginMsg::Connect("api".into()));
    assert!(!app.settings.open, "and it does not open again");
    assert_eq!(answer(&app), "[\"shop\"]");
    // Whether the token is taken, then what the page asks for.
    assert_eq!(asked.try_iter().count(), 2);
}

/// A server of the user's own is connected where they say it is, and a
/// page that asked for the other service is shown by it.
#[test]
fn a_server_of_ones_own_is_connected_at_its_address() {
    let dir = test_dir("plugin-connect-own");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let _env = data_dir_override(&dir);
    let (asked, here) = serve_here();
    let bytes = fixture("service");
    let inspected = clew_plugin::inspect(&bytes).unwrap();
    clew_plugin::store::install(&dir, &bytes, &inspected, Origin::Ask).unwrap();
    let mut app = scanned_app("plugin-connect-own-project");
    let reloaded = app.reload_plugins();
    settle(&mut app, reloaded);
    run(&mut app, "ask", Some("own get /v1/projects"));
    assert_eq!(answer(&app), "not connected");
    run(&mut app, "connect", Some("quietly"));
    assert!(app.settings.open);
    assert!(says(&app, "Own Example"));
    assert!(says(
        &app,
        "Connects to api.example.com, Connects to Your Own Server"
    ));

    let own = || "own".to_string();
    let address = |typed: &str| PluginMsg::EditAddress(own(), typed.into());
    let key = |typed: &str| PluginMsg::EditToken(own(), Secret(typed.into()));
    send(&mut app, key(TOKEN));
    for (typed, why) in [
        ("two words", "This is not an address."),
        (
            "http://supabase.example.com",
            "A server on the internet needs https://.",
        ),
    ] {
        send(&mut app, address(typed));
        assert!(!says(&app, why));
        send(&mut app, PluginMsg::Connect(own()));
        assert!(says(&app, why), "{why}");
    }
    assert!(asked.try_recv().is_err());
    send(&mut app, address(&format!("{here}/project/default")));
    send(&mut app, key("wrong"));
    send(&mut app, PluginMsg::Connect(own()));
    assert!(says(&app, "Own Example does not accept this key."));
    send(&mut app, key(TOKEN));
    send(&mut app, PluginMsg::Connect(own()));
    assert!(!app.settings.open, "{:?}", app.plugins.page);
    let heads: Vec<String> = asked.try_iter().collect();
    let keyed = |head: &&String| head.contains(&format!("x-key: {TOKEN}"));
    // The one it took, then what the page asks for.
    assert_eq!(heads.iter().filter(keyed).count(), 2, "{heads:?}");
    // The row asked for the other service, which is still not connected:
    // it is asked for no more, and the page shows what it can.
    assert_eq!(answer(&app), "[\"shop\"]");
    run(&mut app, "where", Some("own"));
    assert_eq!(app.status, format!("Service: Where: {here}"));
    run(&mut app, "where", Some("api"));
    assert_eq!(app.status, "Service: Where: nowhere");

    let opened = app.update(Message::Settings(SettingsMsg::OpenAt(
        crate::SettingsPage::Plugins,
    )));
    settle(&mut app, opened);
    send(&mut app, PluginMsg::OpenPage("service".into()));
    assert!(says(&app, &here), "which server it is");
}

/// A connection's answer that comes after its page went changes nothing
/// there, and one asked for by no command closes nothing.
#[test]
fn a_plugin_that_lists_no_such_service_opens_nothing() {
    let dir = test_dir("plugin-connect-none");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let _env = data_dir_override(&dir);
    let mut app = scanned_app("plugin-connect-none-project");
    let again = crate::app::plugins::Again {
        id: "service".into(),
        command: "connect".into(),
        input: None,
        at: None,
        context: None,
        row: false,
        shows: false,
    };
    let task = app.ask_to_connect("service", "api".into(), again);
    settle(&mut app, task);
    assert!(!app.settings.open);
    let result = Err(clew_plugin::connect::NotConnected::Refused);
    let (id, connection) = ("service".into(), "api".into());
    let late = PluginMsg::Connected {
        id,
        connection,
        number: 1,
        result,
    };
    send(&mut app, late);
    assert!(app.plugins.failure.is_none());
}

/// The connection's row in each of its states, drawn to look at. Nothing
/// is asked of any service.
#[test]
#[ignore = "draws pictures to look at"]
fn probe_connection() {
    let Some(shots) = std::env::var_os("PROBE_SHOTS").map(PathBuf::from) else {
        return;
    };
    let dir = test_dir("plugin-connect-drawn");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let _env = data_dir_override(&dir);
    let bytes = match std::env::var_os("PROBE_WASM") {
        Some(at) => std::fs::read(at).unwrap(),
        None => fixture("service"),
    };
    let inspected = clew_plugin::inspect(&bytes).unwrap();
    let id = inspected.manifest.plugin.id.clone();
    let api = inspected.manifest.connections[0].id.clone();
    let title = inspected.manifest.connections[0].title.clone();
    crate::theme::set_light(std::env::var_os("PROBE_LIGHT").is_some());
    let mut app = scanned_app("plugin-connect-drawn-project");
    let shoot = |app: &App, name: &str| crate::ui::tests::shoot_window(app, &shots, name);
    // Asked about as it is installed.
    let prepared = crate::app::plugins::Prepared {
        bytes: bytes.into(),
        inspected,
    };
    app.offer_install(prepared, Origin::Ask, crate::app::plugins::Reply::None);
    let _ = app.update(Message::Noop);
    shoot(&app, "connect0-card");
    let Some(crate::ui::ActiveOverlay::PluginInstall(_, number, _)) =
        crate::ui::active_overlay(&app)
    else {
        panic!("asked about");
    };
    read_for(&mut app, std::time::Duration::from_secs(5));
    send(&mut app, PluginMsg::InstallAllowed(number));
    let opened = app.update(Message::Settings(SettingsMsg::OpenAt(
        crate::SettingsPage::Plugins,
    )));
    settle(&mut app, opened);
    shoot(&app, "connect1-list");
    send(&mut app, PluginMsg::OpenPage(id));
    shoot(&app, "connect2-empty");
    let typed = PluginMsg::EditToken(api.clone(), Secret("sbp_0123456789abcdef".into()));
    send(&mut app, typed);
    shoot(&app, "connect3-typed");
    let failed = |words: String| (api.clone(), words);
    let page = app.plugins.page.as_mut().unwrap();
    let (of, why) = failed(format!("{title} does not accept this token."));
    let address = false;
    page.services
        .failed
        .insert(of, connecting::Wrong { why, address });
    shoot(&app, "connect4-refused");
    let page = app.plugins.page.as_mut().unwrap();
    page.services.failed.clear();
    page.services.asking = Some((api.clone(), 1));
    crate::ui::tests::shoot_window_waited(&app, &shots, "connect5-asking");
    let page = app.plugins.page.as_mut().unwrap();
    page.services.asking = None;
    page.services.connected.insert(api.clone(), String::new());
    shoot(&app, "connect6-connected");
}
