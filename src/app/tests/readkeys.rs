//! The reading keys (`app::readkeys`): a number before a key, the motions
//! past the caret's first ones, the view moved about the caret, the search
//! stepped from the code, a selection made from the keys and copied, and
//! the jump labels.

use super::*;
use crate::app::readkeys::jump_codes;
use iced::keyboard::{Key, Modifiers, key::Named};

/// Two short functions, a blank line between them.
const TEXT: &str = "\
use std::fmt;

fn first(a: u32) -> u32 {
    let total = (a + 1) * 2;
    total
}

fn second() {
    let total = first(3);
    println!(\"{total}\");
}
";

/// A window reading `text` as `src/read.rs`, the code holding the keys,
/// its view `rows` lines tall.
fn reading(tag: &str, text: &str, rows: usize) -> App {
    let root = fixture_project(tag);
    std::fs::write(root.join("src/read.rs"), text).unwrap();
    let mut app = blank_app();
    scan_synchronously(&mut app, root);
    open_synchronously(&mut app, "src/read.rs", None);
    // The offer of a language server, put away: it holds the keys.
    let _ = app.update(key_press(Key::Named(Named::Escape), Modifiers::default()));
    assert!(crate::ui::active_overlay(&app).is_none());
    app.code_focused = true;
    let line_height = app.line_height();
    let v = app.active_viewer_mut().unwrap();
    v.viewport_h = rows as f32 * line_height;
    v.viewport_measured = true;
    v.caret = Some((0, 0));
    app
}

/// A file of `n` lines, `let v7 = 7;` and so on, none blank.
fn long_text(n: usize) -> String {
    (0..n).map(|i| format!("let v{i} = {i};\n")).collect()
}

/// Each character of `typed` pressed, as the shell names keys: a capital
/// or a sign is the character typed.
fn keys(app: &mut App, typed: &str) {
    for c in typed.chars() {
        let _ = app.update(key_press(
            Key::Character(c.to_string().into()),
            Modifiers::default(),
        ));
    }
}

fn esc(app: &mut App) {
    let _ = app.update(key_press(Key::Named(Named::Escape), Modifiers::default()));
}

fn put(app: &mut App, line: usize, col: usize) {
    app.active_viewer_mut().unwrap().caret = Some((line, col));
}

fn caret(app: &App) -> (usize, usize) {
    app.active_viewer().unwrap().caret.unwrap()
}

/// A number typed before a key is how many times it is done — `5j` — or
/// the line it goes to — `30G`, `3gg`. `0` with no number before it is
/// still the line's start, and Esc forgets a number typed.
#[test]
fn a_number_before_a_key_repeats_it() {
    let mut app = reading("readkeys-count", TEXT, 30);
    keys(&mut app, "3j");
    assert_eq!(caret(&app).0, 3);
    keys(&mut app, "2k");
    assert_eq!(caret(&app).0, 1);
    put(&mut app, 3, 0);
    keys(&mut app, "3w");
    assert_eq!(caret(&app), (3, 17), "three words on: let, total, a");
    keys(&mut app, "2b");
    assert_eq!(caret(&app), (3, 4));
    keys(&mut app, "9G");
    assert_eq!(caret(&app).0, 8, "9G is line 9");
    keys(&mut app, "3gg");
    assert_eq!(caret(&app).0, 2, "3gg is line 3");
    // A number past the file's end is its last line.
    keys(&mut app, "500G");
    assert_eq!(caret(&app).0, 10);
    // Ten: the 0 goes on with the number, and is not the line's start.
    put(&mut app, 0, 0);
    keys(&mut app, "10j");
    assert_eq!(caret(&app).0, 10);
    put(&mut app, 3, 8);
    keys(&mut app, "0");
    assert_eq!(caret(&app), (3, 0), "0 alone is the line's start");
    // Forgotten by Esc, and by a key it means nothing to.
    keys(&mut app, "4");
    esc(&mut app);
    keys(&mut app, "j");
    assert_eq!(caret(&app).0, 4);
    assert_eq!(app.pending_count, None);
    // And by a command's chord: it is no key of the number.
    keys(&mut app, "3");
    let _ = app.update(key_press(Key::Character("f".into()), Modifiers::COMMAND));
    assert!(app.proj.find.open, "⌘F opened Find");
    assert_eq!(app.pending_count, None);
    esc(&mut app);
    // Further than there is to go: as far as it goes.
    keys(&mut app, "99k");
    assert_eq!(caret(&app).0, 0);
    // Half way down the file, by `%` with a number.
    keys(&mut app, "50%");
    assert_eq!(caret(&app).0, 5, "50% of 11 lines is the sixth");
}

/// `e` the end of a word, `^` the line's first column that is not blank,
/// `}` and `{` the blank lines between paragraphs, `%` a bracket's pair.
#[test]
fn the_caret_moves_by_word_ends_paragraphs_and_brackets() {
    let mut app = reading("readkeys-motions", TEXT, 30);
    put(&mut app, 3, 4);
    keys(&mut app, "e");
    assert_eq!(caret(&app), (3, 6), "the t of let");
    keys(&mut app, "e");
    assert_eq!(caret(&app), (3, 12), "the l of total");
    // From a line's last word, the next line's.
    put(&mut app, 4, 8);
    keys(&mut app, "e");
    assert_eq!(
        caret(&app),
        (7, 1),
        "over the closing brace and the blank line: the n of fn"
    );
    // At the file's last word, it stays.
    put(&mut app, 9, 19);
    keys(&mut app, "e");
    assert_eq!(caret(&app), (9, 19));

    put(&mut app, 3, 20);
    keys(&mut app, "^");
    assert_eq!(caret(&app), (3, 4));

    put(&mut app, 3, 0);
    keys(&mut app, "}");
    assert_eq!(caret(&app), (6, 0), "the blank line after the function");
    keys(&mut app, "}");
    assert_eq!(caret(&app), (10, 1), "no blank line after: the file's end");
    put(&mut app, 8, 4);
    keys(&mut app, "{");
    assert_eq!(caret(&app), (6, 0));
    keys(&mut app, "{");
    assert_eq!(caret(&app), (1, 0));
    keys(&mut app, "{");
    assert_eq!(caret(&app), (0, 0), "none before: the file's start");
    keys(&mut app, "2}");
    assert_eq!(caret(&app), (6, 0));

    put(&mut app, 2, 8);
    keys(&mut app, "%");
    assert_eq!(caret(&app), (2, 15), "( to its )");
    keys(&mut app, "%");
    assert_eq!(caret(&app), (2, 8), "and back");
    // Not on a bracket: the first one after the caret on its line.
    put(&mut app, 2, 0);
    keys(&mut app, "%");
    assert_eq!(caret(&app), (2, 15));
    put(&mut app, 2, 16);
    keys(&mut app, "%");
    assert_eq!(
        caret(&app),
        (5, 0),
        "the brace to the one that ends the function"
    );
    // No bracket on the line: it stays.
    put(&mut app, 4, 4);
    keys(&mut app, "%");
    assert_eq!(caret(&app), (4, 4));
}

/// `zt`, `zz` and `zb` put the caret's line at the top of the view, in its
/// middle and at its foot: the caret stays on its line.
#[test]
fn the_carets_line_is_put_at_the_top_the_middle_or_the_foot() {
    let mut app = reading("readkeys-place", &long_text(200), 10);
    let lh = app.line_height();
    keys(&mut app, "51G");
    assert_eq!(caret(&app).0, 50);
    let at = caret(&app);
    keys(&mut app, "zt");
    assert_eq!(app.active_viewer().unwrap().scroll_y, 50.0 * lh);
    keys(&mut app, "zz");
    assert_eq!(app.active_viewer().unwrap().scroll_y, 46.0 * lh);
    keys(&mut app, "zb");
    assert_eq!(app.active_viewer().unwrap().scroll_y, 41.0 * lh);
    assert_eq!(caret(&app), at, "the caret stayed on its line");
    // Near the file's start there is no further up to scroll.
    keys(&mut app, "3G");
    keys(&mut app, "zz");
    assert_eq!(app.active_viewer().unwrap().scroll_y, 0.0);
    // Folds still fold under the same prefix.
    assert!(!app.pending_z);
}

/// Where Ctrl is not the command key — a Mac — Ctrl-d and Ctrl-u scroll
/// half a screen, the caret going as far; Ctrl-f and Ctrl-b a whole one;
/// Ctrl-o and Ctrl-i go back and forward through where the reader has
/// been.
#[cfg(target_os = "macos")]
#[test]
fn ctrl_scrolls_by_half_screens_and_steps_through_jumps() {
    let mut app = reading("readkeys-ctrl", &long_text(200), 10);
    let lh = app.line_height();
    let ctrl = |app: &mut App, c: &str| {
        let _ = app.update(key_press(Key::Character(c.into()), Modifiers::CTRL));
    };
    put(&mut app, 2, 0);
    ctrl(&mut app, "d");
    assert_eq!(app.active_viewer().unwrap().scroll_y, 5.0 * lh);
    assert_eq!(caret(&app).0, 7, "the caret went as far");
    ctrl(&mut app, "d");
    assert_eq!(app.active_viewer().unwrap().scroll_y, 10.0 * lh);
    ctrl(&mut app, "u");
    assert_eq!(app.active_viewer().unwrap().scroll_y, 5.0 * lh);
    assert_eq!(caret(&app).0, 7);
    ctrl(&mut app, "f");
    assert_eq!(app.active_viewer().unwrap().scroll_y, 14.0 * lh);
    ctrl(&mut app, "b");
    assert_eq!(app.active_viewer().unwrap().scroll_y, 5.0 * lh);
    // A jump, then back to where it was made from, and forward again.
    put(&mut app, 7, 0);
    keys(&mut app, "120G");
    assert_eq!(caret(&app).0, 119);
    ctrl(&mut app, "o");
    assert_eq!(
        app.active_viewer().unwrap().current_line(lh),
        8,
        "back to the line the jump was made from"
    );
    ctrl(&mut app, "i");
    assert_eq!(app.active_viewer().unwrap().current_line(lh), 120);
    // A Ctrl key that is none of these moves nothing.
    let before = caret(&app);
    ctrl(&mut app, "j");
    assert_eq!(caret(&app), before);
}

/// `/` opens the find bar to type in: what is typed is looked for from the
/// caret on, and Enter gives the keys back to the code with the bar left
/// showing, where `n` and `N` step its matches round the file. After Esc,
/// `n` shows the bar again and goes on from the caret.
#[test]
fn a_search_is_typed_after_slash_and_stepped_from_the_code() {
    let mut app = reading("readkeys-search", TEXT, 30);
    put(&mut app, 4, 0);
    keys(&mut app, "/");
    assert!(
        app.proj.find.open && !app.code_focused,
        "the field has the keys"
    );
    let _ = app.update(Message::Editor(EditorMsg::FindQueryChanged("total".into())));
    assert_eq!(caret(&app), (4, 4), "the first match from the caret on");
    let _ = app.update(Message::Editor(EditorMsg::FindSubmitted));
    assert!(app.code_focused, "Enter gave the keys back to the code");
    assert!(app.proj.find.open, "the bar still shows the matches");
    assert_eq!(caret(&app), (4, 4), "Enter stayed on the match found");
    keys(&mut app, "n");
    assert_eq!(caret(&app), (8, 8));
    keys(&mut app, "n");
    assert_eq!(caret(&app), (9, 15));
    keys(&mut app, "n");
    assert_eq!(caret(&app), (3, 8), "round to the file's first");
    keys(&mut app, "N");
    assert_eq!(caret(&app), (9, 15), "and back round to its last");
    keys(&mut app, "2n");
    assert_eq!(caret(&app), (4, 4), "two on");
    assert_eq!(app.proj.find.current, 1, "the bar counts the same match");
    // Put away, the search is kept: `n` shows it again, from the caret.
    esc(&mut app);
    assert!(!app.proj.find.open);
    put(&mut app, 0, 0);
    keys(&mut app, "n");
    assert!(app.proj.find.open && app.code_focused);
    assert_eq!(caret(&app), (3, 8));
    // Opened by its command, Enter steps and the field keeps the keys.
    esc(&mut app);
    let _ = app.update(Message::Editor(EditorMsg::FindOpened));
    assert!(!app.code_focused);
    let _ = app.update(Message::Editor(EditorMsg::FindSubmitted));
    assert!(!app.code_focused, "the field kept the keys");
    assert_eq!(caret(&app), (4, 4), "Enter stepped to the next match");
}

/// With nothing searched for, `n` opens the bar to type in. `*` looks for
/// the word at the caret, whole, and goes to its next place; `#` to the
/// one before.
#[test]
fn star_searches_for_the_word_at_the_caret() {
    let mut app = reading("readkeys-star", TEXT, 30);
    put(&mut app, 5, 0);
    keys(&mut app, "n");
    assert!(
        app.proj.find.open && !app.code_focused,
        "nothing to step: type"
    );
    // As `/` opened it: from the caret on, and Enter back to the code.
    let _ = app.update(Message::Editor(EditorMsg::FindQueryChanged("total".into())));
    assert_eq!(caret(&app), (8, 8));
    let _ = app.update(Message::Editor(EditorMsg::FindSubmitted));
    assert!(app.code_focused);
    esc(&mut app);
    assert!(!app.proj.find.open);

    put(&mut app, 2, 5);
    keys(&mut app, "*");
    assert_eq!(app.proj.find.query, "first");
    assert!(app.proj.find.whole_word);
    assert!(app.proj.find.open && app.code_focused);
    assert_eq!(caret(&app), (8, 16), "the next first, from inside the word");
    keys(&mut app, "*");
    assert_eq!(caret(&app), (2, 3), "round to the only other");
    put(&mut app, 8, 18);
    keys(&mut app, "#");
    assert_eq!(caret(&app), (2, 3), "the one before, not the word itself");
    // Whole words: `a` is not found inside `total`.
    put(&mut app, 2, 9);
    keys(&mut app, "*");
    assert_eq!(app.proj.find.query, "a");
    assert_eq!(caret(&app), (3, 17));
    // Not on a word: nothing is looked for.
    put(&mut app, 1, 0);
    keys(&mut app, "*");
    assert_eq!(app.proj.find.query, "a");
    assert_eq!(caret(&app), (1, 0));
    // Whole words was `*`'s, for its word: the next search typed finds
    // half a word again.
    keys(&mut app, "/");
    let _ = app.update(Message::Editor(EditorMsg::FindQueryChanged("tot".into())));
    assert!(!app.proj.find.whole_word);
    assert_eq!(app.proj.find.matches.len(), 4);
    // Turned on by hand, it stays on through `*` and the search after.
    let _ = app.update(Message::Editor(EditorMsg::FindToggle(
        crate::SearchOpt::WholeWord,
    )));
    assert!(app.proj.find.whole_word);
    let _ = app.update(Message::Editor(EditorMsg::FindSubmitted));
    put(&mut app, 2, 5);
    keys(&mut app, "*");
    let _ = app.update(Message::Editor(EditorMsg::FindQueryChanged("tot".into())));
    assert!(app.proj.find.whole_word, "the reader's own choice");
    assert!(app.proj.find.matches.is_empty());
}

/// `v` begins a selection at the caret that every motion takes along —
/// the character under each end with it — and `V` one of whole lines; `y`
/// copies it and ends it, the caret at its start. Esc ends it, and so does
/// a click.
#[test]
fn a_selection_is_made_from_the_keys_and_copied() {
    let mut app = reading("readkeys-visual", TEXT, 30);
    let selection = |app: &App| app.active_viewer().unwrap().selection_ordered();
    put(&mut app, 3, 4);
    keys(&mut app, "v");
    assert_eq!(
        selection(&app),
        Some(((3, 4), (3, 5))),
        "the character there"
    );
    keys(&mut app, "e");
    assert_eq!(selection(&app), Some(((3, 4), (3, 7))));
    assert_eq!(
        app.active_viewer().unwrap().visual_text().as_deref(),
        Some("let")
    );
    keys(&mut app, "y");
    assert_eq!(app.status, "Copied 1 line");
    let v = app.active_viewer().unwrap();
    assert!(
        v.visual.is_none() && v.selection.is_none(),
        "copied, it ends"
    );
    assert_eq!(caret(&app), (3, 4), "the caret at its start");

    // Back over where it began: the anchor's character stays in.
    keys(&mut app, "vk");
    assert_eq!(selection(&app), Some(((2, 4), (3, 5))));
    esc(&mut app);
    let v = app.active_viewer().unwrap();
    assert!(v.visual.is_none() && v.selection.is_none(), "Esc ends it");
    assert_eq!(caret(&app), (2, 4), "the caret stays where it was moved");

    // Whole lines, whatever the column.
    put(&mut app, 3, 9);
    keys(&mut app, "Vj");
    assert_eq!(selection(&app), Some(((3, 0), (4, 9))));
    assert_eq!(
        app.active_viewer().unwrap().visual_text().as_deref(),
        Some("    let total = (a + 1) * 2;\n    total\n")
    );
    // `v` makes it one of characters; `v` again ends it.
    keys(&mut app, "v");
    assert_eq!(selection(&app), Some(((3, 9), (4, 9))), "to the line's end");
    keys(&mut app, "v");
    assert!(selection(&app).is_none());
    // A line by its number is its other end; so is a match stepped to.
    put(&mut app, 2, 0);
    keys(&mut app, "V9G");
    assert_eq!(selection(&app), Some(((2, 0), (8, 25))));
    keys(&mut app, "y");
    assert_eq!(app.status, "Copied 7 lines");
    assert_eq!(caret(&app), (2, 0));

    // A click is the pointer's: the selection from the keys ends.
    keys(&mut app, "vj");
    assert!(app.active_viewer().unwrap().visual.is_some());
    let _ = app.update(Message::Editor(EditorMsg::SelectStart {
        pane: 0,
        line: 8,
        col: 2,
    }));
    let v = app.active_viewer().unwrap();
    assert!(v.visual.is_none());
    assert_eq!(v.caret, Some((8, 2)));
    keys(&mut app, "j");
    assert!(
        selection(&app).is_none(),
        "a motion after a click selects nothing"
    );
}

/// `yy` copies the caret's line, `3yy` three, `Y` as `yy`; `y` copies what
/// the pointer selected.
#[test]
fn lines_and_a_pointers_selection_are_copied() {
    let mut app = reading("readkeys-yank", TEXT, 30);
    put(&mut app, 3, 6);
    keys(&mut app, "yy");
    assert_eq!(app.status, "Copied 1 line");
    assert_eq!(caret(&app), (3, 6), "the caret stays");
    app.status.clear();
    keys(&mut app, "3yy");
    assert_eq!(app.status, "Copied 3 lines");
    app.status.clear();
    keys(&mut app, "2Y");
    assert_eq!(app.status, "Copied 2 lines");
    // Past the file's end: what lines there are.
    put(&mut app, 9, 0);
    keys(&mut app, "5yy");
    assert_eq!(app.status, "Copied 2 lines");
    // `y` and then a key that is not its second copies nothing.
    app.status.clear();
    keys(&mut app, "yj");
    assert_eq!(app.status, "");
    assert_eq!(caret(&app), (9, 0), "and the key is not a motion");
    // What the pointer selected.
    let _ = app.update(Message::Editor(EditorMsg::SelectStart {
        pane: 0,
        line: 2,
        col: 0,
    }));
    let _ = app.update(Message::Editor(EditorMsg::SelectDrag {
        pane: 0,
        line: 4,
        col: 3,
    }));
    keys(&mut app, "y");
    assert_eq!(app.status, "Copied 3 lines");
    assert!(
        app.active_viewer().unwrap().selection.is_some(),
        "the pointer's selection stays, as ⌘C leaves it"
    );
}

/// The labels: one letter while there are letters to spare, two for the
/// rest — three, past every pair — none the start of another, in the
/// order given, and one for every place.
#[test]
fn jump_labels_are_short_and_none_begins_another() {
    assert!(jump_codes(0).is_empty());
    assert_eq!(jump_codes(3), ["a", "s", "d"]);
    assert!(jump_codes(26).iter().all(|code| code.len() == 1));
    assert_eq!(jump_codes(27).iter().filter(|c| c.len() == 1).count(), 25);
    assert!(jump_codes(676).iter().all(|code| code.len() == 2));
    assert_eq!(jump_codes(677).iter().filter(|c| c.len() == 3).count(), 2);
    for n in [27, 51, 52, 200, 676, 677, 900, 3000] {
        let codes = jump_codes(n);
        assert_eq!(codes.len(), n, "{n} places");
        let unique: HashSet<&String> = codes.iter().collect();
        assert_eq!(unique.len(), codes.len(), "{n}: a label twice");
        for code in &codes {
            assert!(
                !codes
                    .iter()
                    .any(|other| other != code && other.starts_with(code.as_str())),
                "{n}: {code} begins another label"
            );
        }
        // The nearest keep a single letter while any is to spare, and no
        // label is longer than one further off.
        if n < 652 {
            assert_eq!(codes[0].len(), 1, "{n}");
        }
        assert!(codes.windows(2).all(|w| w[0].len() <= w[1].len()), "{n}");
    }
}

/// `s` puts a label on every word in view; a label typed moves the caret
/// to its word. Esc, or a key no label goes on with, puts them away and
/// does no more.
#[test]
fn s_labels_the_words_in_view_and_a_label_typed_jumps() {
    let mut app = reading("readkeys-jump", TEXT, 30);
    put(&mut app, 3, 8);
    keys(&mut app, "s");
    let labels = app.code_jump_labels(0, app.active_viewer().unwrap());
    // Every word of the file but the caret's own: 22 of them.
    assert_eq!(labels.len(), 21);
    assert!(labels.iter().all(|l| l.code.len() == 1));
    assert!(!labels.iter().any(|l| (l.line, l.col) == (3, 8)));
    // The nearest words have the home row's first letters.
    let of = |code: &str| {
        labels
            .iter()
            .find(|l| l.code == code)
            .map(|l| (l.line, l.col))
            .unwrap()
    };
    assert_eq!(of("a"), (3, 4), "let, beside the caret");
    let second = labels.iter().find(|l| (l.line, l.col) == (7, 3)).unwrap();
    keys(&mut app, &second.code.clone());
    assert_eq!(caret(&app), (7, 3), "the caret is on `second`");
    assert!(app.code_jump.is_none(), "the labels went");
    assert!(
        app.code_jump_labels(0, app.active_viewer().unwrap())
            .is_empty()
    );

    // Esc puts them away, and does no more: a selection stays.
    keys(&mut app, "vl");
    keys(&mut app, "s");
    assert!(app.code_jump.is_some());
    esc(&mut app);
    assert!(app.code_jump.is_none());
    assert!(
        app.active_viewer().unwrap().visual.is_some(),
        "Esc reached the selection under the labels"
    );
    // A label typed takes the selection there.
    keys(&mut app, "s");
    let labels = app.code_jump_labels(0, app.active_viewer().unwrap());
    let total = labels.iter().find(|l| (l.line, l.col) == (8, 8)).unwrap();
    keys(&mut app, &total.code.clone());
    assert_eq!(
        app.active_viewer().unwrap().selection_ordered(),
        Some(((7, 3), (8, 9)))
    );
    esc(&mut app);

    // A key that is no label: put away, and it is not a motion.
    let before = caret(&app);
    keys(&mut app, "s");
    keys(&mut app, "5");
    assert!(app.code_jump.is_none());
    assert_eq!(caret(&app), before);
    assert_eq!(app.pending_count, None, "nor the start of a number");
    // A click puts them away.
    keys(&mut app, "s");
    let _ = app.update(Message::Editor(EditorMsg::SelectStart {
        pane: 0,
        line: 0,
        col: 0,
    }));
    assert!(app.code_jump.is_none());
    // Another command's chord puts them away, and runs.
    keys(&mut app, "s");
    assert!(app.code_jump.is_some());
    let _ = app.update(key_press(Key::Character("f".into()), Modifiers::COMMAND));
    assert!(app.code_jump.is_none());
    assert!(app.proj.find.open, "⌘F opened Find");
}

/// More words in view than letters: the furthest have two, the first
/// typed leaving its second on each, Backspace taking it back. Only the
/// rows in view are labelled.
#[test]
fn a_label_of_two_letters_is_typed_one_at_a_time() {
    let mut app = reading("readkeys-jump-two", &long_text(200), 10);
    let lh = app.line_height();
    keys(&mut app, "41G");
    keys(&mut app, "zt");
    assert_eq!(app.active_viewer().unwrap().scroll_y, 40.0 * lh);
    keys(&mut app, "s");
    let labels = app.code_jump_labels(0, app.active_viewer().unwrap());
    // Ten rows of three words each, but the caret's.
    assert_eq!(labels.len(), 29);
    assert!(labels.iter().all(|l| (40..50).contains(&l.line)));
    let two: Vec<_> = labels.iter().filter(|l| l.code.len() == 2).collect();
    assert_eq!(two.len(), 4, "25 of one letter, the rest of two");
    let target = two[0].clone();
    let (first, second) = target.code.split_at(1);
    keys(&mut app, first);
    assert!(app.code_jump.is_some(), "one letter of two: still up");
    let left = app.code_jump_labels(0, app.active_viewer().unwrap());
    assert_eq!(left.len(), 4, "only the labels it begins");
    assert!(left.iter().all(|l| l.code.len() == 1));
    // Taken back, every label is up again.
    let _ = app.update(key_press(
        Key::Named(Named::Backspace),
        Modifiers::default(),
    ));
    assert_eq!(
        app.code_jump_labels(0, app.active_viewer().unwrap()).len(),
        29
    );
    keys(&mut app, first);
    keys(&mut app, second);
    assert_eq!(caret(&app), (target.line, target.col));
    assert!(app.code_jump.is_none());
}

/// Every row in view has its labels — the one the view's foot cuts too —
/// and none past it. A word of one letter with the next word hard against
/// it has none: two labels there read as one.
#[test]
fn every_row_in_view_is_labelled_and_crowded_letters_are_not() {
    let mut app = reading("readkeys-jump-rows", &long_text(200), 10);
    let lh = app.line_height();
    // Ten rows and half of the eleventh.
    app.active_viewer_mut().unwrap().viewport_h = 10.5 * lh;
    keys(&mut app, "s");
    let labels = app.code_jump_labels(0, app.active_viewer().unwrap());
    let rows: HashSet<usize> = labels.iter().map(|l| l.line).collect();
    assert_eq!(rows, (0..11).collect::<HashSet<usize>>());
    esc(&mut app);

    let crowded = "let p = a.b + i;\nfn f(a, b) { a.b.c.d }\n// a file, x y\n";
    let app = reading("readkeys-jump-crowded", crowded, 10);
    let v = app.active_viewer().unwrap();
    let starts = v.word_starts(0..3, 200);
    // `a.b`: `b`, a step from `a`. `a, b`: both, a cell between them.
    let on = |line: usize| -> Vec<usize> {
        starts
            .iter()
            .filter(|(l, _)| *l == line)
            .map(|&(_, c)| c)
            .collect()
    };
    assert_eq!(on(0), [0, 4, 10, 14], "let p b i");
    // `f(a` is as crowded: `a`. `a.b.c.d` keeps every other: `b` and `d`.
    assert_eq!(on(1), [0, 5, 8, 15, 19], "fn a b, then b and d");
    assert_eq!(on(2), [5, 13], "file and y: not `a`, nor `x` against `y`");
}
