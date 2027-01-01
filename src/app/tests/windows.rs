//! More windows than one, as far as a window's own `App` goes: what asks
//! the shell for another window, and what a window shares with the others
//! (`App::shared`). What the shell does with them is in `crate::shell`.

use super::*;
use iced::keyboard::{Key, Modifiers};

fn press(app: &mut App, key: &str, modifiers: Modifiers) -> Vec<Message> {
    run_task(app.update(Message::Editor(EditorMsg::KeyPressed(
        Key::Character(key.into()),
        modifiers,
    ))))
}

/// ⌘N asks for another window and ⌘W for this one closed — the menu bar's
/// on macOS, Ctrl+N and Ctrl+W on Windows and Linux, where nothing but the
/// ☰ menu's row closed a window and nothing at all opened a second one.
/// Both are sent on, for the shell that holds the windows, not run here.
#[test]
fn the_windows_own_keys_ask_the_shell() {
    let mut app = blank_app();
    for key in ["n", "N"] {
        let sent = press(&mut app, key, Modifiers::COMMAND);
        assert!(
            matches!(sent.as_slice(), [Message::Window(WindowMsg::NewWindow)]),
            "{key}: {sent:?}"
        );
    }
    let sent = press(&mut app, "w", Modifiers::COMMAND);
    assert!(
        matches!(sent.as_slice(), [Message::Window(WindowMsg::Close)]),
        "{sent:?}"
    );
    // With another modifier it is another chord: ⇧⌘N is Code Statistics.
    for extra in [Modifiers::SHIFT, Modifiers::ALT] {
        let sent = press(&mut app, "n", Modifiers::COMMAND | extra);
        assert!(
            !sent
                .iter()
                .any(|m| matches!(m, Message::Window(WindowMsg::NewWindow))),
            "{extra:?}: {sent:?}"
        );
    }
    // And no key of the menu bar's is one an action can be given.
    let km = crate::keymap::Keymap::defaults();
    for chord in [
        crate::keymap::Chord::cmd('n'),
        crate::keymap::Chord::cmd('w'),
    ] {
        assert!(km.action_for(&chord).is_none());
        assert!(
            km.conflict(&chord, crate::keymap::Action::GotoLine)
                .is_some(),
            "{} can be bound to an action",
            chord.caps()
        );
    }
}

/// The palette offers another window, with its keys, and a pick is sent on
/// for the shell — as a folder picked from it is, which the shell places
/// (`Clew::place_folder`): run here, it opened in this window whatever was
/// open in it.
#[test]
fn the_palette_asks_the_shell_for_a_window_and_for_a_folder() {
    let mut app = blank_app();
    let command = app
        .palette_commands()
        .into_iter()
        .find(|c| c.title == "New Window")
        .expect("the palette offers another window");
    assert_eq!(command.keys, Some(crate::keymap::local_keys("⌘N")));
    let sent = run_task(app.run_palette("New Window"));
    assert!(
        matches!(sent.as_slice(), [Message::Window(WindowMsg::NewWindow)]),
        "{sent:?}"
    );

    let folder = fixture_project("palette-recent-folder");
    app.recent_folders = vec![folder.clone()];
    let title = app
        .palette_commands()
        .into_iter()
        .map(|c| c.title)
        .find(|t| t.starts_with("Open Recent: "))
        .expect("the palette offers the folder opened before");
    let sent = run_task(app.run_palette(&title));
    assert!(
        matches!(
            sent.as_slice(),
            [Message::Project(ProjectMsg::FolderPicked(Some(picked)))] if *picked == folder
        ),
        "{sent:?}"
    );
    assert!(
        app.pending_consent.is_none() && !app.scanning,
        "opened here, before the shell said where"
    );
}

/// The ☰ menu of Windows and Linux begins with New Window, as the menu
/// bar's File menu does, with its keys — and a pick from it puts the menu
/// away, as its other picks do.
#[test]
fn the_app_menu_begins_with_another_window() {
    let app = blank_app();
    let rows = crate::ui::app_menu_head(&app);
    let (glyph, label, keys, message) = &rows[0];
    assert_eq!(*label, "New Window");
    assert_eq!(*glyph, crate::glyph::Glyph::NewWindow);
    assert_eq!(
        keys.as_deref(),
        Some(crate::keymap::local_keys("⌘N").as_str())
    );
    assert!(matches!(message, Message::Window(WindowMsg::NewWindow)));
    assert!(crate::ui::closes_app_menu(message));

    let mut app = blank_app();
    app.show_app_menu = true;
    let _ = app.update(Message::Window(WindowMsg::NewWindow));
    assert!(!app.show_app_menu);
}

/// What brings a window to what another has chosen for every window is
/// what its own controls send, and nothing where they agree already.
#[test]
fn a_window_follows_what_is_chosen_for_every_window() {
    let mut one = blank_app();
    let mut other = blank_app();
    assert!(other.follow(&one.shared()).is_empty());
    let _ = one.update(Message::Window(WindowMsg::ToggleMinimap));
    let _ = one.update(Message::Window(WindowMsg::ToggleInlineBlame));
    let _ = one.update(Message::Window(WindowMsg::TogglePeekOnRest));
    let _ = one.update(Message::Editor(EditorMsg::FontSizeDelta(-2.0)));
    let _ = one.update(Message::Proof(ProofMsg::ToggleMath));
    let _ = one.update(Message::Usage(UsageMsg::KeepFresh(false)));
    let _ = one.update(Message::Editor(EditorMsg::Sync(SyncMsg::Keep(false))));
    let shared = one.shared();
    assert_ne!(shared, other.shared());
    for message in other.follow(&shared) {
        let _ = other.update(message);
    }
    assert_eq!(other.shared(), shared);
    assert!(other.follow(&shared).is_empty());
    // Taken as they are by a window not on screen yet.
    let mut new = blank_app();
    new.join(shared);
    assert_eq!(new.shared(), shared);
}

/// A window holds the folder open in it, and the one it is opening — by
/// whatever name leads to it — and none on another host.
#[test]
fn a_window_holds_its_folder_by_any_name() {
    let root = fixture_project("holds-folder");
    let other = fixture_project("holds-folder-other");
    let real = |p: &Path| p.canonicalize().ok();
    let mut app = blank_app();
    assert!(!app.holds_folder(&root, real(&root).as_deref()));
    app.pending_consent = Some(root.clone());
    assert!(app.holds_folder(&root, real(&root).as_deref()));
    app.pending_consent = None;
    app.pending_scan_root = Some(root.clone());
    assert!(app.holds_folder(&root, real(&root).as_deref()));
    scan_synchronously(&mut app, root.clone());
    assert!(app.holds_folder(&root, real(&root).as_deref()));
    assert!(app.holds_folder(&root, None), "by its own name alone");
    assert!(!app.holds_folder(&other, real(&other).as_deref()));
    // A trailing step back to it is the same folder. Named without the
    // verbatim prefix `canonicalize` gives on Windows: a verbatim
    // path's components work `src/..` out by themselves, so by that
    // name alone it would already be held.
    let named = PathBuf::from(
        root.to_string_lossy()
            .strip_prefix(r"\\?\")
            .map(str::to_string)
            .unwrap_or_else(|| root.to_string_lossy().into_owned()),
    );
    let round = named.join("src").join("..");
    assert!(app.holds_folder(&round, real(&round).as_deref()));
    assert!(!app.holds_folder(&round, None));
}
