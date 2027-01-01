//! The architecture page (`app::archpage`): the project inside its
//! boundary, a click into each of its parts, and what the model writes of
//! how each level works, kept.

use super::*;
use crate::ArchMsg;
use crate::archlevel::{Band, Subject};

/// A Python project of two packages, `web` using `data`, each of more than
/// one file: scanned, indexed, its imports resolved.
fn two_packages(tag: &str) -> App {
    let mut app = scanned_app(tag);
    let root = app.proj.project.as_ref().unwrap().root.clone();
    for dir in ["src/web", "src/data"] {
        std::fs::create_dir_all(root.join(dir)).unwrap();
    }
    for (rel, text) in [
        ("src/web/__init__.py", ""),
        (
            "src/web/views.py",
            "from ..data import orders\nfrom . import forms\n",
        ),
        ("src/web/forms.py", "from ..data import users\n"),
        ("src/data/__init__.py", ""),
        ("src/data/orders.py", "from . import users\nX = 1\n"),
        ("src/data/users.py", "Y = 2\n"),
    ] {
        std::fs::write(root.join(rel), text).unwrap();
    }
    scan_synchronously(&mut app, root.clone());
    let files = app.proj.project.as_ref().unwrap().files.clone();
    let indexed = app.update(Message::Watch(WatchMsg::SymbolIndexDone {
        stamp: app.stamp(),
        indexed: index::build_indexed(&root, files),
    }));
    settle_imports(&mut app, indexed);
    app
}

/// The box named `name` inside the level shown.
fn inside(app: &App, name: &str) -> usize {
    let level = app.proj.arch.level.as_ref().expect("a level");
    level
        .in_band(Band::Inside)
        .into_iter()
        .find(|&n| level.nodes[n].name == name)
        .unwrap_or_else(|| panic!("no {name} in {level:?}"))
}

/// Shown, the page covers the overview with the whole project; a click
/// on a part goes inside it, the trail growing, and back up its trail
/// the whole project again. Another page put up puts it away.
#[test]
fn the_page_shows_the_system_and_goes_inside_a_part() {
    let mut app = two_packages("arch-page-levels");
    let _ = app.update(Message::Arch(ArchMsg::Show));
    assert!(app.proj.arch.showing);
    assert!(!app.proj.overview.showing, "it covers the overview");
    let level = app.proj.arch.level.clone().expect("the system's level");
    assert_eq!(level.subject, Subject::System);
    assert_eq!(app.proj.arch.trail.len(), 1);
    let (web, data) = (inside(&app, "web"), inside(&app, "data"));
    assert!(
        level.edges.iter().any(|e| e.from == web && e.to == data),
        "{level:?}"
    );
    let rev = app.proj.arch.level_rev;

    // Pointed at: the panel says it.
    let _ = app.update(Message::Arch(ArchMsg::Point(Some(web))));
    assert_eq!(app.proj.arch.pointed, Some(web));

    // Into web: its files, inside its own boundary; what it uses below.
    assert!(level.nodes[web].enter.is_some(), "web has parts");
    let _ = app.update(Message::Arch(ArchMsg::Enter(web)));
    assert_eq!(app.proj.arch.path.len(), 1);
    assert_eq!(app.proj.arch.trail.len(), 2);
    assert_eq!(app.proj.arch.pointed, None, "a new level points at nothing");
    assert_ne!(app.proj.arch.level_rev, rev);
    let level = app.proj.arch.level.clone().unwrap();
    assert_eq!(level.subject, Subject::Part);
    assert_eq!(level.title, "web");
    assert!(
        level.in_band(Band::Inside).len() >= 2,
        "web's files: {level:?}"
    );
    assert!(
        level
            .in_band(Band::Below)
            .iter()
            .any(|&n| level.nodes[n].name == "data"),
        "what web uses, below it: {level:?}"
    );

    // Zoomed, then back up: the whole project, drawn whole.
    let _ = app.update(Message::Arch(ArchMsg::Zoom {
        zoom: 2.0,
        about: None,
    }));
    assert_eq!(app.proj.arch.zoom.zoom, 2.0);
    assert!(!app.proj.arch.zoom.fit, "zoomed, no longer fitted");
    assert!(app.zooms_arch_page());
    let _ = app.update(Message::Arch(ArchMsg::Up(0)));
    assert!(app.proj.arch.path.is_empty());
    assert_eq!(
        app.proj.arch.level.as_ref().unwrap().subject,
        Subject::System
    );
    assert!(app.proj.arch.zoom.fit, "a level opens fitted to its frame");

    // Another page puts it away; Close does too.
    let _ = app.update(Message::Overview(OverviewMsg::Show));
    assert!(!app.proj.arch.showing);
    assert!(app.proj.overview.showing);
    let _ = app.update(Message::Arch(ArchMsg::Show));
    assert!(app.proj.arch.showing && !app.proj.overview.showing);
    let _ = app.update(Message::Arch(ArchMsg::Close));
    assert!(!app.proj.arch.showing);
    assert!(!app.zooms_arch_page());
}

/// What the model writes of a level is shown where that level is and kept
/// for the next run; an answer to an older ask is dropped, and one that
/// says nothing is a failure the page says.
#[test]
fn what_the_model_writes_of_a_level_is_kept() {
    let mut app = two_packages("arch-page-written");
    let _ = app.update(Message::Arch(ArchMsg::Show));
    let level = app.proj.arch.level.clone().expect("a level");
    let key = app.proj.arch.key();
    let written = |app: &mut App, seq: u64, result: Result<String, String>| {
        let stamp = app.stamp();
        let _ = app.update(Message::Arch(ArchMsg::Written {
            stamp,
            seq,
            key: "system".into(),
            hash: incremental::content_hash(b"prompt"),
            result,
        }));
    };
    let answer = r#"{"how": "Requests come in through web.\n\nIt reads and keeps orders through data.",
        "path": [{"part": "web", "does": "takes the request"}, {"part": "data", "does": "keeps the orders"}, {"part": "nowhere", "does": "?"}],
        "abouts": [{"name": "data", "about": "Keeps orders and users."}]}"#;

    assert!(!app.proj.arch.how_folded);

    // An answer to an older ask: dropped.
    app.proj.arch.seq = 2;
    app.proj.arch.writing = Some((key.clone(), level.clone()));
    written(&mut app, 1, Ok(answer.into()));
    assert!(app.proj.arch.written_here().is_none());
    assert!(app.proj.arch.writing_here(), "still writing");

    // The answer: shown, its path only what is inside.
    written(&mut app, 2, Ok(answer.into()));
    assert!(!app.proj.arch.writing_here());
    let here = app.proj.arch.written_here().expect("written").clone();
    assert_eq!(here.how.len(), 2);
    let path: Vec<&str> = here.path.iter().map(|(p, _)| p.as_str()).collect();
    assert_eq!(path, ["web", "data"]);
    assert_eq!(
        here.abouts,
        vec![("data".to_string(), "Keeps orders and users.".to_string())]
    );
    let derived = app.proj.derived_dir.clone().expect("a derived dir");
    assert!(
        levels::load::<archhow::Written>(&derived)
            .unwrap()
            .contains_key(&key),
        "kept for the next run"
    );
    // What is written folds away and back; asked again, it unfolds to
    // show what comes.
    let _ = app.update(Message::Arch(ArchMsg::FoldHow));
    assert!(app.proj.arch.how_folded, "folded");
    let _ = app.update(Message::Arch(ArchMsg::FoldHow));
    assert!(!app.proj.arch.how_folded, "unfolded");
    let _ = app.update(Message::Arch(ArchMsg::FoldHow));
    let _ = app.update(Message::Arch(ArchMsg::Write));
    assert!(
        !app.proj.arch.how_folded,
        "unfolded to show what is written"
    );

    // An answer that says nothing: a failure, said where the level is.
    app.proj.arch.seq = 3;
    app.proj.arch.writing = Some((key.clone(), level));
    written(
        &mut app,
        3,
        Ok(r#"{"how": "", "path": [], "abouts": []}"#.into()),
    );
    assert!(matches!(&app.proj.arch.failed, Some((k, _)) if *k == key));
    assert!(
        app.proj.arch.written_here().is_some(),
        "what was written before stays"
    );
}

/// Once the project is explained — and a key is set — a level opened is
/// written unasked, once: a level at a time, the one opened while another
/// was written in its turn. Not explained, written already, or failed, it
/// waits for its ✦.
#[test]
fn a_level_is_written_unasked_once_the_project_is_explained() {
    let mut app = two_packages("arch-page-auto");
    app.llm_available = true;
    app.llm_config_cache = Some(Some(unreachable_llm()));
    let _ = app.update(Message::Arch(ArchMsg::Show));
    assert!(
        app.proj.arch.writing.is_none(),
        "not explained: not written"
    );

    let root = app.proj.project.as_ref().unwrap().root.clone();
    app.explain_cache_mut().insert(
        explain::Node::Folder(root.join("src/web")),
        explain::Cached {
            calls: Vec::new(),
            summary: "Takes the requests.".into(),
            prompt_hash: 1,
            detail: None,
            basis: None,
            language: None,
        },
    );
    // The first of an Explain All's explanations, the rest still to come:
    // written from them all, at its end — begun on by the tour, it was
    // written from one, and kept so.
    app.proj.explain.running = true;
    let _ = app.update(Message::Arch(ArchMsg::Close));
    let _ = app.update(Message::Arch(ArchMsg::Show));
    assert!(app.proj.arch.writing.is_none(), "one explanation in");
    app.proj.explain.running = false;
    let _ = app.update(Message::Arch(ArchMsg::Close));
    let _ = app.update(Message::Arch(ArchMsg::Show));
    assert!(app.proj.arch.writing_here(), "explained: written unasked");
    let system = app.proj.arch.key();

    // Gone in while the whole is written: this level waits its turn.
    let web = inside(&app, "web");
    let _ = app.update(Message::Arch(ArchMsg::Enter(web)));
    assert_ne!(app.proj.arch.key(), system, "inside web");
    assert!(!app.proj.arch.writing_here(), "one level at a time");
    let land = |app: &mut App, key: String, result: Result<String, String>| {
        let stamp = app.stamp();
        let seq = app.proj.arch.seq;
        let _ = app.update(Message::Arch(ArchMsg::Written {
            stamp,
            seq,
            key,
            hash: incremental::content_hash(b"prompt"),
            result,
        }));
    };
    land(
        &mut app,
        system.clone(),
        Ok(r#"{"how": "Requests come in through web.", "path": [], "abouts": []}"#.into()),
    );
    assert!(app.proj.arch.writing_here(), "then the level shown");

    // It failed: not tried again unasked.
    let here = app.proj.arch.key();
    land(&mut app, here, Err("rate limited".into()));
    assert!(app.proj.arch.writing.is_none());
    let _ = app.update(Message::Arch(ArchMsg::Up(1)));
    assert!(app.proj.arch.writing.is_none(), "failed: its ✦ tries again");

    // Written already: not again.
    let _ = app.update(Message::Arch(ArchMsg::Up(0)));
    assert_eq!(app.proj.arch.key(), system);
    assert!(app.proj.arch.writing.is_none(), "written once");
}

/// Where what is kept of the levels is a later clew's, nothing is written of
/// one unasked: it could not be kept, and would be paid for at every run. The
/// status line says why. Asked for, it is written, for this run, and the file
/// is left as it was.
#[test]
fn a_level_is_not_written_unasked_where_it_cannot_be_kept() {
    let mut app = two_packages("arch-page-unkept");
    app.llm_available = true;
    app.llm_config_cache = Some(Some(unreachable_llm()));
    let root = app.proj.project.as_ref().unwrap().root.clone();
    app.explain_cache_mut().insert(
        explain::Node::Folder(root.join("src/web")),
        explain::Cached {
            calls: Vec::new(),
            summary: "Takes the requests.".into(),
            prompt_hash: 1,
            detail: None,
            basis: None,
            language: None,
        },
    );
    let derived = app.proj.derived_dir.clone().expect("a derived dir");
    let store = derived.join("architecture.json");
    let later = r#"{"format":2,"pages":[]}"#;
    std::fs::write(&store, later).unwrap();
    let _ = app.update(Message::Arch(ArchMsg::Show));
    assert!(app.proj.arch.writing.is_none(), "it could not be kept");
    assert!(
        app.status
            .contains("from a newer Clew and was left as is (architecture.json)"),
        "{}",
        app.status
    );

    let _ = app.update(Message::Arch(ArchMsg::Write));
    assert!(app.proj.arch.writing_here(), "asked for");
    let stamp = app.stamp();
    let _ = app.update(Message::Arch(ArchMsg::Written {
        stamp,
        seq: app.proj.arch.seq,
        key: app.proj.arch.key(),
        hash: incremental::content_hash(b"prompt"),
        result: Ok(r#"{"how": "Requests come in through web.", "path": [], "abouts": []}"#.into()),
    }));
    assert!(app.proj.arch.written_here().is_some(), "for this run");
    assert!(app.status.contains("couldn't be saved"), "{}", app.status);
    assert_eq!(std::fs::read_to_string(&store).unwrap(), later);
}

/// The size a probe draws the window at: `PROBE_SIZE`, as "1440x900",
/// which it is without it.
pub(super) fn probe_size() -> iced::Size {
    std::env::var("PROBE_SIZE")
        .ok()
        .and_then(|s| {
            let (w, h) = s.split_once('x')?;
            Some(iced::Size::new(w.parse().ok()?, h.parse().ok()?))
        })
        .unwrap_or(iced::Size::new(1440.0, 900.0))
}

/// A probe's theme: the light one with `PROBE_LIGHT` set, the dark one
/// without.
pub(super) fn probe_light() {
    crate::theme::set_light(std::env::var_os("PROBE_LIGHT").is_some());
}

/// The window as the app draws it, at its top and scrolled to its end:
/// to `1-top` and `2-end` in `shots`.
pub(super) fn shoot_top_and_end(app: &App, shots: &std::path::Path) {
    let size = probe_size();
    crate::fonts::load();
    let theme = app.theme();
    let settings = || iced::Settings {
        default_font: crate::fonts::UI,
        ..Default::default()
    };
    let save = |shot: iced_test::simulator::Snapshot, name: &str| {
        for old in std::fs::read_dir(shots).unwrap().flatten() {
            if old.file_name().to_string_lossy().starts_with(name) {
                let _ = std::fs::remove_file(old.path());
            }
        }
        assert!(shot.matches_image(shots.join(name)).expect("saved"));
    };
    let mut sim = iced_test::Simulator::with_size(settings(), size, crate::ui::view(app));
    save(sim.snapshot(&theme).expect("a snapshot"), "1-top");
    drop(sim);
    let mut sim = iced_test::Simulator::with_size(settings(), size, crate::ui::view(app));
    sim.point_at(iced::Point::new(size.width / 2.0, size.height / 2.0));
    let _ = sim.simulate([iced::Event::Mouse(iced::mouse::Event::WheelScrolled {
        delta: iced::mouse::ScrollDelta::Pixels {
            x: 0.0,
            y: -20_000.0,
        },
    })]);
    save(sim.snapshot(&theme).expect("a snapshot"), "2-end");
}

/// The architecture page of the project `ARCH_PROBE` names, drawn as the
/// app draws it — its whole, a box pointed at with how it works written,
/// and the inside of its first part — to PNGs in `ARCH_SHOT`. Not a test
/// of anything: a way to look at the page. Without them, it passes.
#[test]
#[ignore = "needs ARCH_PROBE and ARCH_SHOT"]
fn probe_the_architecture_page() {
    let (Some(root), Some(shots)) = (
        std::env::var_os("ARCH_PROBE").map(std::path::PathBuf::from),
        std::env::var_os("ARCH_SHOT").map(std::path::PathBuf::from),
    ) else {
        eprintln!("skipped: ARCH_PROBE or ARCH_SHOT is not set");
        return;
    };
    std::fs::create_dir_all(&shots).unwrap();
    let mut app = blank_app();
    scan_synchronously(&mut app, root.canonicalize().unwrap());
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let files = app.proj.project.as_ref().unwrap().files.clone();
    let indexed = app.update(Message::Watch(WatchMsg::SymbolIndexDone {
        stamp: app.stamp(),
        indexed: index::build_indexed(&root, files),
    }));
    settle_imports(&mut app, indexed);
    // Nothing written is kept: the probe reads, never writes.
    app.proj.derived_dir = None;
    // What calls what, as the margin has it built in the window.
    if std::env::var_os("ARCH_CALLS").is_some() {
        let opened = app.update(Message::Graph(GraphMsg::OpenOverlay(Overlay::ProjectCalls)));
        settle_graphs(&mut app, opened);
        let _ = app.update(Message::Graph(GraphMsg::CloseOverlay));
    }
    let _ = app.update(Message::Arch(ArchMsg::Show));
    probe_light();
    let size = probe_size();
    let shoot = |app: &App, name: &str| {
        crate::fonts::load();
        let theme = app.theme();
        let mut sim =
            // In the app's own default face, as `main.rs` sets it.
            iced_test::Simulator::with_size(
                iced::Settings {
                    default_font: crate::fonts::UI,
                    ..Default::default()
                },
                size,
                crate::ui::view(app),
            );
        let shot = sim.snapshot(&theme).expect("a snapshot");
        let path = shots.join(name);
        for old in std::fs::read_dir(&shots).unwrap().flatten() {
            if old.file_name().to_string_lossy().starts_with(name) {
                let _ = std::fs::remove_file(old.path());
            }
        }
        assert!(shot.matches_image(&path).expect("saved"));
    };
    shoot(&app, "1-system");
    let say = |app: &App| {
        let level = app.proj.arch.level.clone().unwrap();
        eprintln!("== {} ({:?})", level.title, level.subject);
        for (k, n) in level.nodes.iter().enumerate() {
            eprintln!("  [{k}] {:?} {} {:?}", n.band, n.name, n.roles);
        }
        for e in &level.edges {
            eprintln!(
                "  {} -> {}: {} imports, {} calls{}",
                level.nodes[e.from].name,
                level.nodes[e.to].name,
                e.imports,
                e.called.max(e.calls.len()),
                if e.dev_only { " (dev)" } else { "" }
            );
        }
    };
    say(&app);

    // While the model writes.
    let level = app.proj.arch.level.clone().expect("a level");
    app.proj.arch.writing = Some((app.proj.arch.key(), level.clone()));
    shoot(&app, "1b-writing");
    app.proj.arch.writing = None;
    // How it works, as the model might write it, and a box pointed at.
    let names: Vec<String> = level
        .in_band(Band::Inside)
        .into_iter()
        .map(|n| level.nodes[n].name.clone())
        .collect();
    let path: Vec<String> = names
        .iter()
        .take(4)
        .map(|n| format!(r#"{{"part": "{n}", "does": "hands the work on"}}"#))
        .collect();
    let answer = format!(
        r#"{{"how": "The window starts the app, which reads the project and keeps what it learns in one state.\n\nEach page draws from that state, and every click comes back as a message the app handles.", "path": [{}], "abouts": []}}"#,
        path.join(", ")
    );
    app.proj.arch.seq += 1;
    app.proj.arch.writing = Some((app.proj.arch.key(), level.clone()));
    let stamp = app.stamp();
    let seq = app.proj.arch.seq;
    let _ = app.update(Message::Arch(ArchMsg::Written {
        stamp,
        seq,
        key: app.proj.arch.key(),
        hash: incremental::content_hash(b"probe"),
        result: Ok(answer),
    }));
    shoot(&app, "2-written");
    let _ = app.update(Message::Arch(ArchMsg::FoldHow));
    shoot(&app, "2a-folded");
    let _ = app.update(Message::Arch(ArchMsg::FoldHow));
    if let Some(&n) = level.in_band(Band::Inside).first() {
        let _ = app.update(Message::Arch(ArchMsg::Point(Some(n))));
        shoot(&app, "3-pointed");
    }
    let enterable = level
        .in_band(Band::Inside)
        .into_iter()
        .find(|&n| level.nodes[n].enter.is_some());
    if let Some(n) = enterable {
        let _ = app.update(Message::Arch(ArchMsg::Enter(n)));
        say(&app);
        shoot(&app, "4-inside");
        let level = app.proj.arch.level.clone().expect("a level");
        let picked = level.in_band(Band::Inside).into_iter().nth(1);
        let _ = app.update(Message::Arch(ArchMsg::Point(picked)));
        shoot(&app, "5-inside-pointed");
    }
}

/// The Overview page of the project `OVERVIEW_PROBE` names, with the
/// overview kept in the file `OVERVIEW_JSON` (as Clew saves one), drawn
/// as the app draws it — its top, and scrolled to its end — to PNGs in
/// `OVERVIEW_SHOT`. Not a test of anything: a way to look at the page.
/// Without them, it passes.
#[test]
#[ignore = "needs OVERVIEW_PROBE, OVERVIEW_JSON and OVERVIEW_SHOT"]
fn probe_the_overview_page() {
    let (Some(root), Some(json), Some(shots)) = (
        std::env::var_os("OVERVIEW_PROBE").map(std::path::PathBuf::from),
        std::env::var_os("OVERVIEW_JSON").map(std::path::PathBuf::from),
        std::env::var_os("OVERVIEW_SHOT").map(std::path::PathBuf::from),
    ) else {
        eprintln!("skipped: OVERVIEW_PROBE, OVERVIEW_JSON or OVERVIEW_SHOT is not set");
        return;
    };
    std::fs::create_dir_all(&shots).unwrap();
    let mut app = blank_app();
    scan_synchronously(&mut app, root.canonicalize().unwrap());
    // Its symbols indexed, as the app has them: the flow's names are
    // found in them.
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let files = app.proj.project.as_ref().unwrap().files.clone();
    let _ = app.update(Message::Watch(WatchMsg::SymbolIndexDone {
        stamp: app.stamp(),
        indexed: index::build_indexed(&root, files),
    }));
    // Nothing written is kept: the probe reads, never writes.
    app.proj.derived_dir = None;
    let store = json.parent().unwrap();
    let Ok(Some(cached)) = crate::overview::load(store) else {
        panic!("no overview of the current shape at {}", json.display());
    };
    let _ = app.install_overview(cached.overview);
    let _ = app.update(Message::Overview(OverviewMsg::Show));
    probe_light();
    app.window_width = probe_size().width;
    app.window_height = probe_size().height;
    shoot_top_and_end(&app, &shots);
}

/// The Statistics page of the project `STATS_PROJECT` names, its lines
/// counted as the app counts them, drawn as the app draws it — its top,
/// and scrolled to its end — to PNGs in `STATS_SHOT` (at `PROBE_SIZE`, in
/// the light theme with `PROBE_LIGHT`), the languages folded into "N more"
/// listed with `STATS_OPEN` set. Not a test of anything: a way to look at
/// the page. Without them, it passes.
#[test]
#[ignore = "needs STATS_PROJECT and STATS_SHOT"]
fn probe_the_statistics_of_a_project() {
    let (Some(root), Some(shots)) = (
        std::env::var_os("STATS_PROJECT").map(std::path::PathBuf::from),
        std::env::var_os("STATS_SHOT").map(std::path::PathBuf::from),
    ) else {
        eprintln!("skipped: STATS_PROJECT or STATS_SHOT is not set");
        return;
    };
    std::fs::create_dir_all(&shots).unwrap();
    let mut app = blank_app();
    scan_synchronously(&mut app, root.canonicalize().unwrap());
    let root = app.proj.project.as_ref().unwrap().root.clone();
    app.proj.derived_dir = None;
    let report = crate::stats::compute(&root);
    eprintln!(
        "{} files, {} code, {} comments, {} blanks, {} languages, {} skipped",
        report.totals.files,
        report.totals.code,
        report.totals.comments,
        report.totals.blanks,
        report.langs.len(),
        report.skipped
    );
    for l in &report.langs {
        eprintln!("  {} {} files {} code", l.name, l.files, l.code);
    }
    for l in &report.data {
        eprintln!("  data {} {} files {} code", l.name, l.files, l.code);
    }
    app.proj.stats.report = Some(report);
    let _ = app.update(Message::Overview(OverviewMsg::ShowStats));
    app.proj.stats.building = false;
    // `STATS_OPEN`: the languages folded into "N more" listed.
    app.proj.stats.all_langs = std::env::var_os("STATS_OPEN").is_some();
    probe_light();
    app.window_width = probe_size().width;
    app.window_height = probe_size().height;
    shoot_top_and_end(&app, &shots);
}

/// The Glossary page of the project `GLOSS_PROBE` names, its terms read
/// from the project's own doc comments as the server reads them, drawn as
/// the app draws it to PNGs in `GLOSS_SHOT`: at its top and its end, a row
/// under the pointer, filtered (`GLOSS_FILTER`, else `e`), filtered to
/// nothing, in the smallest window, and each state with no terms. Not a
/// test of anything: a way to look at the page. Without them, it passes.
#[test]
#[ignore = "needs GLOSS_PROBE and GLOSS_SHOT"]
fn probe_the_glossary() {
    use crate::app::glossary::TermKind;
    let (Some(root), Some(shots)) = (
        std::env::var_os("GLOSS_PROBE").map(std::path::PathBuf::from),
        std::env::var_os("GLOSS_SHOT").map(std::path::PathBuf::from),
    ) else {
        eprintln!("skipped: GLOSS_PROBE or GLOSS_SHOT is not set");
        return;
    };
    std::fs::create_dir_all(&shots).unwrap();
    let mut app = blank_app();
    scan_synchronously(&mut app, root.canonicalize().unwrap());
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let files = app.proj.project.as_ref().unwrap().files.clone();
    app.proj.derived_dir = None;
    probe_light();
    let size = probe_size();
    app.window_width = size.width;
    app.window_height = size.height;
    let _ = app.apply_docs(super::screen_tour::api_docs(&root, &files));
    app.proj.docs.rev = app.proj.registry.revision();
    let _ = app.update(Message::Glossary(GlossaryMsg::Open));
    let glossary = app.glossary();
    let of = |kind: TermKind| glossary.terms().iter().filter(|t| t.kind == kind).count();
    eprintln!(
        "{} terms: {} types, {} modules, {} acronyms",
        glossary.len(),
        of(TermKind::Type),
        of(TermKind::Module),
        of(TermKind::Acronym)
    );
    let capped = glossary
        .terms()
        .iter()
        .filter(|t| t.definition.ends_with('…'))
        .count();
    let shared = glossary
        .terms()
        .iter()
        .filter(|t| glossary.lookup(&t.name).is_none())
        .count();
    eprintln!("{capped} definitions cut short, {shared} terms share a name");
    let vendored = glossary
        .terms()
        .iter()
        .filter(|t| clew_core::weakspots::is_vendored_path(&t.rel))
        .count();
    let tests = glossary
        .terms()
        .iter()
        .filter(|t| clew_core::weakspots::is_test_path(&t.rel))
        .count();
    eprintln!("{vendored} terms from vendored code, {tests} from tests");
    for t in glossary
        .terms()
        .iter()
        .filter(|t| clew_core::weakspots::is_test_path(&t.rel))
        .take(25)
    {
        eprintln!("  test {} [{}] {}", t.name, t.badge, t.location());
    }
    for t in glossary.terms().iter().take(40) {
        eprintln!(
            "  {} [{}] {} = {}",
            t.name,
            t.badge,
            t.location(),
            t.definition
        );
    }
    for t in glossary
        .terms()
        .iter()
        .filter(|t| t.kind == TermKind::Acronym)
    {
        eprintln!("  acronym {} = {} ({})", t.name, t.definition, t.location());
    }
    // The page as the app draws it where its list is scrolled to: the
    // list told of the scroll, as the app's is, then scrolled there.
    let shoot = |app: &App, name: &str, size: iced::Size, at: Option<iced::Point>| {
        crate::fonts::load();
        let theme = app.theme();
        let mut sim = iced_test::Simulator::with_size(
            iced::Settings {
                default_font: crate::fonts::UI,
                ..Default::default()
            },
            size,
            crate::ui::view(app),
        );
        if app.proj.glossary.scroll > 0.0 {
            sim.point_at(iced::Point::new(size.width / 2.0, size.height / 2.0));
            let _ = sim.simulate([iced::Event::Mouse(iced::mouse::Event::WheelScrolled {
                delta: iced::mouse::ScrollDelta::Pixels {
                    x: 0.0,
                    y: -app.proj.glossary.scroll,
                },
            })]);
        }
        if let Some(at) = at {
            sim.point_at(at);
            let _ = sim.simulate([iced::Event::Mouse(iced::mouse::Event::CursorMoved {
                position: at,
            })]);
        }
        let shot = sim.snapshot(&theme).expect("a snapshot");
        for old in std::fs::read_dir(&shots).unwrap().flatten() {
            if old.file_name().to_string_lossy().starts_with(name) {
                let _ = std::fs::remove_file(old.path());
            }
        }
        assert!(shot.matches_image(shots.join(name)).expect("saved"));
    };
    // Its list set whole: the first time, each word measured; then at
    // other widths, as a window dragged wider asks at each step.
    crate::fonts::load();
    for width in [1100.0, 1000.0, 700.0, 420.0] {
        eprintln!(
            "the list set at {width} took {:?}",
            crate::ui::glossary_time_to_set(&app, width)
        );
    }
    let started = std::time::Instant::now();
    shoot(&app, "1-top", size, None);
    eprintln!("the first view took {:?}", started.elapsed());
    // Part of the way down, and at its end.
    app.proj.glossary.scroll = 40_000.0;
    let started = std::time::Instant::now();
    shoot(&app, "2-middle", size, None);
    eprintln!("a view scrolled took {:?}", started.elapsed());
    app.proj.glossary.scroll = 1.0e9;
    shoot(&app, "2-end", size, None);
    app.proj.glossary.scroll = 0.0;
    // The pointer on a term's row, past its name, some way down the page.
    let on_a_row = iced::Point::new(size.width * 0.6, size.height * 0.4);
    shoot(&app, "3-pointed", size, Some(on_a_row));
    app.proj.glossary.query = std::env::var("GLOSS_FILTER").unwrap_or_else(|_| "e".into());
    shoot(&app, "4-filtered", size, None);
    app.proj.glossary.query = "zzqqx".into();
    shoot(&app, "5-no-match", size, None);
    app.proj.glossary.query.clear();
    // The smallest window the app allows.
    let least = crate::window_settings().min_size.expect("a least size");
    app.window_width = least.width;
    app.window_height = least.height;
    shoot(&app, "6-least", least, None);
    app.proj.glossary.scroll = 1.0e9;
    shoot(&app, "6-least-end", least, None);
    app.proj.glossary.scroll = 0.0;
    app.show_left_sidebar = true;
    shoot(&app, "7-least-sidebar", least, None);
    app.show_left_sidebar = false;
    app.window_width = size.width;
    app.window_height = size.height;
    // With no terms: none found, being built, and with no server to build.
    let _ = app.apply_docs(Vec::new());
    shoot(&app, "8-none-found", size, None);
    app.proj.link.pending_docs = Some(1);
    shoot(&app, "9-building", size, None);
    app.proj.link.pending_docs = None;
    app.handshake_failure = Some(
        "clew-server uses protocol v37, but this Clew uses v38. Update the server (rebuild it \
         if it is local, or reconnect to redeploy it if it is remote)."
            .into(),
    );
    shoot(&app, "10-no-server", size, None);
}

/// The architecture page of the project `ARCH_WRITTEN` names, with what
/// the model wrote of it as Clew keeps it — the `overview.json` and
/// `architecture.json` in the folder `ARCH_STORE` (a copy: the page may
/// write there) — drawn as the app draws it: the whole project, a box
/// pointed at, and inside its first part, to PNGs in `ARCH_SHOT`. Not a
/// test of anything: a way to look at the page. Without them, it passes.
#[test]
#[ignore = "needs ARCH_WRITTEN, ARCH_STORE and ARCH_SHOT"]
fn probe_the_written_architecture_page() {
    let (Some(root), Some(store), Some(shots)) = (
        std::env::var_os("ARCH_WRITTEN").map(std::path::PathBuf::from),
        std::env::var_os("ARCH_STORE").map(std::path::PathBuf::from),
        std::env::var_os("ARCH_SHOT").map(std::path::PathBuf::from),
    ) else {
        eprintln!("skipped: ARCH_WRITTEN, ARCH_STORE or ARCH_SHOT is not set");
        return;
    };
    std::fs::create_dir_all(&shots).unwrap();
    let mut app = blank_app();
    scan_synchronously(&mut app, root.canonicalize().unwrap());
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let files = app.proj.project.as_ref().unwrap().files.clone();
    let indexed = app.update(Message::Watch(WatchMsg::SymbolIndexDone {
        stamp: app.stamp(),
        indexed: index::build_indexed(&root, files),
    }));
    settle_imports(&mut app, indexed);
    app.proj.derived_dir = Some(store.clone());
    if let Ok(Some(cached)) = crate::overview::load(&store) {
        let _ = app.install_overview(cached.overview);
    }
    let _ = app.update(Message::Arch(ArchMsg::Show));
    probe_light();
    let size = probe_size();
    let shoot = |app: &App, name: &str| {
        crate::fonts::load();
        let theme = app.theme();
        let mut sim = iced_test::Simulator::with_size(
            iced::Settings {
                default_font: crate::fonts::UI,
                ..Default::default()
            },
            size,
            crate::ui::view(app),
        );
        let shot = sim.snapshot(&theme).expect("a snapshot");
        for old in std::fs::read_dir(&shots).unwrap().flatten() {
            if old.file_name().to_string_lossy().starts_with(name) {
                let _ = std::fs::remove_file(old.path());
            }
        }
        assert!(shot.matches_image(shots.join(name)).expect("saved"));
    };
    let level = app.proj.arch.level.clone().expect("a level");
    eprintln!(
        "== {} written: {:?}",
        level.title,
        app.proj
            .arch
            .written
            .as_ref()
            .map(|w| w.keys().cloned().collect::<Vec<_>>())
    );
    for (k, n) in level.nodes.iter().enumerate() {
        eprintln!("  [{k}] {:?} {} {:?}", n.band, n.name, n.roles);
    }
    shoot(&app, "1-system");
    if let Some(&n) = level.in_band(Band::Inside).first() {
        let _ = app.update(Message::Arch(ArchMsg::Point(Some(n))));
        shoot(&app, "2-pointed");
        let _ = app.update(Message::Arch(ArchMsg::Point(None)));
    }
    let enterable = level
        .in_band(Band::Inside)
        .into_iter()
        .find(|&n| level.nodes[n].enter.is_some());
    if let Some(n) = enterable {
        let _ = app.update(Message::Arch(ArchMsg::Enter(n)));
        shoot(&app, "3-inside");
    }
}

/// The Project Graphs of the project `MAPS_PROBE` names, read and laid out
/// as the app does, each drawn as the app draws it — its map, its map with
/// its busiest node picked, and its list — to PNGs in `MAPS_SHOT` (at
/// `PROBE_SIZE`, in the light theme with `PROBE_LIGHT`, only the graphs
/// whose ids `MAPS_ONLY` names, comma-separated; the node `MAPS_PICK`
/// names picked, with sample summaries of what it is linked with under
/// `MAPS_ABOUT` and sample reasons for its arrows under `MAPS_WHY`). Not a test of anything:
/// a way to look at the page. Without them, it passes.
#[test]
#[ignore = "needs MAPS_PROBE and MAPS_SHOT"]
fn probe_the_project_graphs() {
    let (Some(root), Some(shots)) = (
        std::env::var_os("MAPS_PROBE").map(std::path::PathBuf::from),
        std::env::var_os("MAPS_SHOT").map(std::path::PathBuf::from),
    ) else {
        eprintln!("skipped: MAPS_PROBE or MAPS_SHOT is not set");
        return;
    };
    std::fs::create_dir_all(&shots).unwrap();
    let mut app = blank_app();
    scan_synchronously(&mut app, root.canonicalize().unwrap());
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let files = app.proj.project.as_ref().unwrap().files.clone();
    let indexed = app.update(Message::Watch(WatchMsg::SymbolIndexDone {
        stamp: app.stamp(),
        indexed: index::build_indexed(&root, files.clone()),
    }));
    settle_imports(&mut app, indexed);
    // The project's types, as the app has them once its docs are read:
    // what a graph's node is found among for what Explain All wrote of it.
    if std::env::var_os("MAPS_ABOUT").is_some() {
        let _ = app.apply_docs(super::screen_tour::api_docs(&root, &files));
    }
    // Nothing written is kept: the probe reads, never writes.
    app.proj.derived_dir = None;
    probe_light();
    let size = probe_size();
    app.window_width = size.width;
    app.window_height = size.height;
    app.graph_3d = std::env::var_os("CALLS_2D").is_none();
    app.graph_mode = true;
    let opened = app.update(Message::Graph(GraphMsg::OpenOverlay(Overlay::ProjectMaps)));
    settle(&mut app, opened);
    let only: Option<Vec<String>> = std::env::var("MAPS_ONLY")
        .ok()
        .map(|ids| ids.split(',').map(str::to_string).collect());
    let shoot = |app: &App, name: &str| {
        crate::fonts::load();
        let theme = app.theme();
        let mut sim = iced_test::Simulator::with_size(
            iced::Settings {
                default_font: crate::fonts::UI,
                ..Default::default()
            },
            size,
            crate::ui::view(app),
        );
        // A frame, for the map to seed itself as it does when first drawn.
        let _ = sim.simulate([iced::Event::Window(iced::window::Event::RedrawRequested(
            std::time::Instant::now(),
        ))]);
        let shot = sim.snapshot(&theme).expect("a snapshot");
        for old in std::fs::read_dir(&shots).unwrap().flatten() {
            if old.file_name().to_string_lossy().starts_with(name) {
                let _ = std::fs::remove_file(old.path());
            }
        }
        assert!(shot.matches_image(shots.join(name)).expect("saved"));
    };
    let maps = app.proj.maps.clone();
    for map in maps.iter() {
        let kinds: std::collections::BTreeSet<&str> =
            map.nodes.iter().map(|n| n.kind.as_str()).collect();
        let labelled = map.edges.iter().filter(|e| !e.label.is_empty()).count();
        let detailed = map.nodes.iter().filter(|n| !n.detail.is_empty()).count();
        let placeless = map.nodes.iter().filter(|n| n.file.is_empty()).count();
        eprintln!(
            "{} | {} | {} nodes ({} with detail, {} with no file), {} arrows ({} labelled) | kinds {:?}",
            map.id,
            map.title,
            map.nodes.len(),
            detailed,
            placeless,
            map.edges.len(),
            labelled,
            kinds
        );
    }
    for map in maps.iter() {
        if only.as_ref().is_some_and(|only| !only.contains(&map.id)) {
            continue;
        }
        let name = map.id.replace('.', "-");
        app.graph_mode = true;
        let picked = app.update(Message::Graph(GraphMsg::SelectMap(map.id.clone())));
        settle(&mut app, picked);
        shoot(&app, &format!("{name}-1-map"));
        // With `MAPS_OPEN`, the picker of the graphs pressed: its list.
        if std::env::var_os("MAPS_OPEN").is_some() {
            let shown = crate::ui::map_title(&map.title);
            let pressed: Vec<Message> = {
                let mut sim = iced_test::Simulator::with_size(
                    iced::Settings {
                        default_font: crate::fonts::UI,
                        ..Default::default()
                    },
                    size,
                    crate::ui::view(&app),
                );
                let _ = sim.click(shown.as_str());
                sim.into_messages().collect()
            };
            for message in pressed {
                let _ = app.update(message);
            }
            shoot(&app, &format!("{name}-8-picker-open"));
            let _ = app.update(Message::Picker(crate::app::pickers::PickerMsg::Close));
        }
        // Its busiest node that can be picked, with its panel.
        if let Some(layout) = app.proj.graph_layout.clone() {
            let mut order: Vec<usize> = (0..layout.nodes.len()).collect();
            order.sort_by(|&a, &b| layout.nodes[b].weight.total_cmp(&layout.nodes[a].weight));
            let pick = order
                .into_iter()
                .find_map(|i| crate::ui::node_pick(&layout, Overlay::ProjectMaps, i));
            if let Some(pick) = pick {
                let _ = app.update(Message::Graph(GraphMsg::GoTo(pick)));
                shoot(&app, &format!("{name}-2-picked"));
            }
            // Its busiest node defined in no file, and the one named.
            let placeless = (0..layout.nodes.len())
                .filter(|&i| layout.nodes[i].file.as_os_str().is_empty())
                .max_by(|&a, &b| layout.nodes[a].weight.total_cmp(&layout.nodes[b].weight))
                .and_then(|i| crate::ui::node_pick(&layout, Overlay::ProjectMaps, i));
            if let Some(pick) = placeless {
                let _ = app.update(Message::Graph(GraphMsg::GoTo(pick)));
                shoot(&app, &format!("{name}-4-picked-no-file"));
            }
            let named = std::env::var("MAPS_PICK")
                .ok()
                .and_then(|label| layout.nodes.iter().position(|n| n.label == label));
            // With `MAPS_ABOUT`, what Explain All might have written of
            // two in three of the nodes the named one is linked with: how
            // an explained row reads beside one that is not.
            if let Some(at) = named.filter(|_| std::env::var_os("MAPS_ABOUT").is_some()) {
                const WRITTEN: [&str; 4] = [
                    "Checks a request's credentials before the next handler runs, and answers \
                     401 when they are wrong. It reads them from the Authorization header.",
                    "Serves a stored response for a request it has seen.",
                    "Catches a panic in the handlers after it and answers 500 in its place, so \
                     one failing request does not take the server down with it.",
                    "A handler that does nothing: what a router falls back to where no route \
                     has one of its own.",
                ];
                let links = crate::ui::node_links(&app, Overlay::ProjectMaps, &layout, at);
                let linked = links.from.iter().chain(&links.to);
                eprintln!(
                    "  {} types known; {} of {} linked nodes are something Explain All explains",
                    app.proj.type_graph.node_count(),
                    linked.clone().filter(|l| l.explained.is_some()).count(),
                    linked.clone().count()
                );
                for (k, node) in linked.filter_map(|l| l.explained.clone()).enumerate() {
                    if k % 3 == 2 {
                        continue;
                    }
                    app.proj.explain.cache.insert(
                        node,
                        explain::Cached {
                            calls: Vec::new(),
                            summary: WRITTEN[k % WRITTEN.len()].into(),
                            prompt_hash: 1,
                            detail: None,
                            basis: None,
                            language: None,
                        },
                    );
                }
            }
            // With `MAPS_WHY` too, what Explain All might have written
            // of two in three of the named node's arrows: how a row that
            // says why its arrow is there reads beside one that says what
            // its node is, and one that says nothing.
            if let Some(at) = named.filter(|_| std::env::var_os("MAPS_WHY").is_some()) {
                const WHY: [&str; 4] = [
                    "printed in the server's log when a request fails",
                    "so the router can call it as the endpoint of a route",
                    "read from a config file, and written back when the settings change",
                    "copied into every worker that serves a connection",
                ];
                let links = crate::ui::node_links(&app, Overlay::ProjectMaps, &layout, at);
                let here = layout.nodes[at].label.clone();
                let reason = |from: &str, word: &str, to: &str, k: usize| {
                    let (file, name, ordinal) = explain::link_key(&map.id, from, word, to);
                    explain::CallWhy {
                        to: explain::call_key(&file, &name, ordinal),
                        why: WHY[k % WHY.len()].into(),
                    }
                };
                // What the map's word for an arrow was before the catalogs.
                let words = |other: &str, leads_here: bool| -> Vec<String> {
                    map.edges
                        .iter()
                        .filter(|e| {
                            let (from, to) = (&map.nodes[e.from].label, &map.nodes[e.to].label);
                            match leads_here {
                                true => from == other && *to == here,
                                false => *from == here && to == other,
                            }
                        })
                        .map(|e| e.label.clone())
                        .collect()
                };
                let mut written = |node: explain::Node, why: explain::CallWhy| {
                    let mut cached =
                        app.proj
                            .explain
                            .cache
                            .get(&node)
                            .cloned()
                            .unwrap_or(explain::Cached {
                                calls: Vec::new(),
                                summary: "A type of the project.".into(),
                                prompt_hash: 1,
                                detail: None,
                                basis: None,
                                language: None,
                            });
                    cached.calls.push(why);
                    app.proj.explain.cache.insert(node, cached);
                };
                for (k, linked) in links.from.iter().enumerate() {
                    let Some(owner) = linked.explained.clone().filter(|_| k % 3 != 1) else {
                        continue;
                    };
                    for word in words(&linked.name, true) {
                        written(owner.clone(), reason(&linked.name, &word, &here, k));
                    }
                }
                if let Some(owner) = links.explained.clone() {
                    for (k, linked) in links.to.iter().enumerate() {
                        if k % 3 == 2 {
                            continue;
                        }
                        for word in words(&linked.name, false) {
                            written(owner.clone(), reason(&here, &word, &linked.name, k));
                        }
                    }
                }
            }
            let named =
                named.and_then(|at| crate::ui::node_pick(&layout, Overlay::ProjectMaps, at));
            if let Some(pick) = named {
                let _ = app.update(Message::Graph(GraphMsg::GoTo(pick)));
                shoot(&app, &format!("{name}-5-picked-named"));
            }
        }
        for node in map
            .nodes
            .iter()
            .filter(|n| n.label.chars().count() > 36)
            .take(8)
        {
            eprintln!(
                "  long: {} | {} | {}:{}",
                node.label, node.kind, node.file, node.line
            );
        }
        app.graph_mode = false;
        let _ = app.update(Message::Graph(GraphMsg::Picked(None)));
        shoot(&app, &format!("{name}-3-list"));
        if let Ok(query) = std::env::var("MAPS_FIND") {
            let _ = app.update(Message::Graph(GraphMsg::Search(query)));
            shoot(&app, &format!("{name}-6-list-found"));
            let _ = app.update(Message::Graph(GraphMsg::Search("zzzzqq".into())));
            shoot(&app, &format!("{name}-7-list-none"));
            let _ = app.update(Message::Graph(GraphMsg::Search(String::new())));
        }
    }
}

/// The Call Graph of the project `CALLS_PROBE` names, built and laid out
/// as the app does, drawn as the app draws it — its map, and its list —
/// to PNGs in `CALLS_SHOT` (at `PROBE_SIZE`, in the light theme with
/// `PROBE_LIGHT`, flat with `CALLS_2D`, searched with `CALLS_FIND`, stepped
/// along with `CALLS_STEPS`, the other graphs' lists with `CALLS_LISTS`, the
/// Import Graph's map with `CALLS_IMPORTS`, turned by hand with `CALLS_TURN`).
/// Not a test of anything: a way to
/// look at the page. Without them, it passes.
#[test]
#[ignore = "needs CALLS_PROBE and CALLS_SHOT"]
fn probe_the_call_graph() {
    let (Some(root), Some(shots)) = (
        std::env::var_os("CALLS_PROBE").map(std::path::PathBuf::from),
        std::env::var_os("CALLS_SHOT").map(std::path::PathBuf::from),
    ) else {
        eprintln!("skipped: CALLS_PROBE or CALLS_SHOT is not set");
        return;
    };
    std::fs::create_dir_all(&shots).unwrap();
    let mut app = blank_app();
    scan_synchronously(&mut app, root.canonicalize().unwrap());
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let files = app.proj.project.as_ref().unwrap().files.clone();
    let indexed = app.update(Message::Watch(WatchMsg::SymbolIndexDone {
        stamp: app.stamp(),
        indexed: index::build_indexed(&root, files),
    }));
    settle_imports(&mut app, indexed);
    // Nothing written is kept: the probe reads, never writes.
    app.proj.derived_dir = None;
    probe_light();
    let size = probe_size();
    app.window_width = size.width;
    app.window_height = size.height;
    app.graph_3d = std::env::var_os("CALLS_2D").is_none();
    let opened = app.update(Message::Graph(GraphMsg::OpenOverlay(Overlay::ProjectCalls)));
    settle(&mut app, opened);
    let graph = app.proj.project_calls.graph.clone();
    let layout = app.proj.graph_layout.as_ref().expect("a layout");
    eprintln!(
        "{} functions, {} calls; drawn {} of {}, {} edges",
        graph.function_count(),
        graph.edge_count(),
        layout.nodes.len(),
        layout.total,
        layout.edges.len()
    );
    for node in layout.nodes.iter().take(40) {
        eprintln!("  {} ({})", node.label, node.weight);
    }
    let shoot = |app: &App, name: &str| {
        crate::fonts::load();
        let theme = app.theme();
        let mut sim = iced_test::Simulator::with_size(
            iced::Settings {
                default_font: crate::fonts::UI,
                ..Default::default()
            },
            size,
            crate::ui::view(app),
        );
        // A frame, for the map to seed itself as it does when first drawn.
        let _ = sim.simulate([iced::Event::Window(iced::window::Event::RedrawRequested(
            std::time::Instant::now(),
        ))]);
        // With `CALLS_HOVER` ("x,y"), the pointer there: a scrollbar
        // shows under it.
        if let Some((x, y)) = std::env::var("CALLS_HOVER").ok().and_then(|at| {
            let (x, y) = at.split_once(',')?;
            Some((x.parse::<f32>().ok()?, y.parse::<f32>().ok()?))
        }) {
            sim.point_at(iced::Point::new(x, y));
            let _ = sim.simulate([iced::Event::Window(iced::window::Event::RedrawRequested(
                std::time::Instant::now(),
            ))]);
        }
        let shot = sim.snapshot(&theme).expect("a snapshot");
        for old in std::fs::read_dir(&shots).unwrap().flatten() {
            if old.file_name().to_string_lossy().starts_with(name) {
                let _ = std::fs::remove_file(old.path());
            }
        }
        assert!(shot.matches_image(shots.join(name)).expect("saved"));
    };
    shoot(&app, "1-map");
    let _ = app.update(Message::Graph(GraphMsg::OverlayViewToggle));
    shoot(&app, "2-list");
    // With `CALLS_FIND`, what its search finds: on the list, then the map.
    if let Some(query) = std::env::var_os("CALLS_FIND") {
        let query = query.to_string_lossy().to_string();
        let _ = app.update(Message::Graph(GraphMsg::Search(query)));
        shoot(&app, "3-list-found");
        let _ = app.update(Message::Graph(GraphMsg::OverlayViewToggle));
        shoot(&app, "4-map-found");
        // With `CALLS_STEPS`, the panel's Back and Forward in each state:
        // on to another node (Back alone), then back (Forward alone), and
        // between two (both).
        if std::env::var_os("CALLS_STEPS").is_some() {
            let layout = app.proj.graph_layout.clone().expect("a layout");
            let at = app.proj.graph_pick.as_ref().map_or(0, |pick| pick.node);
            let other = |by: usize| {
                crate::ui::node_pick(
                    &layout,
                    Overlay::ProjectCalls,
                    (at + by) % layout.nodes.len(),
                )
                .expect("a node")
            };
            let found = app.proj.graph_pick.clone();
            let _ = app.update(Message::Graph(GraphMsg::GoTo(other(1))));
            let _ = app.update(Message::Graph(GraphMsg::GoTo(other(2))));
            shoot(&app, "6-steps-back");
            let _ = app.update(Message::Reading(crate::ReadingMsg::GoBack));
            shoot(&app, "7-steps-both");
            let _ = app.update(Message::Reading(crate::ReadingMsg::GoBack));
            shoot(&app, "8-steps-forward");
            assert!(found.is_some());
        }
        // With `CALLS_ABOUT`, the found function as Explain All left it,
        // those words what it wrote.
        let about = std::env::var_os("CALLS_ABOUT").map(|s| s.to_string_lossy().to_string());
        let key = app.proj.graph_pick.as_ref().and_then(|pick| {
            let layout = app.proj.graph_layout.as_ref()?;
            crate::ui::node_links(&app, Overlay::ProjectCalls, layout, pick.node).explained
        });
        if let (Some(about), Some(key)) = (about, key) {
            // With `CALLS_WHY`, a reason for each call it makes too:
            // those words, numbered.
            let why = std::env::var_os("CALLS_WHY").map(|s| s.to_string_lossy().to_string());
            let calls = app
                .proj
                .graph_pick
                .as_ref()
                .zip(app.proj.graph_layout.as_ref())
                .map(|(pick, layout)| {
                    crate::ui::node_links(&app, Overlay::ProjectCalls, layout, pick.node).to
                })
                .unwrap_or_default()
                .iter()
                .zip(why.iter().flat_map(|why| why.split('|')))
                .filter_map(|(linked, why)| match linked.explained.as_ref()? {
                    explain::Node::Function {
                        file,
                        name,
                        ordinal,
                    } => Some(explain::CallWhy {
                        to: explain::call_key(file, name, *ordinal),
                        why: why.to_string(),
                    }),
                    _ => None,
                })
                .collect();
            app.explain_cache_mut().insert(
                key,
                explain::Cached {
                    calls,
                    summary: about,
                    prompt_hash: 1,
                    detail: None,
                    basis: None,
                    language: None,
                },
            );
            shoot(&app, "5-map-about");
        }
    }
    // With `CALLS_LISTS`, the Import Graph's and the Type Graph's lists too.
    if std::env::var_os("CALLS_LISTS").is_some() {
        for (overlay, name) in [
            (Overlay::ProjectImports, "9-imports-list"),
            (Overlay::ProjectTypes, "9-types-list"),
        ] {
            let opened = app.update(Message::Graph(GraphMsg::OpenOverlay(overlay)));
            settle(&mut app, opened);
            app.graph_mode = false;
            shoot(&app, name);
        }
    }
    // With `CALLS_IMPORTS`, the Import Graph's map, and its busiest file
    // picked.
    if std::env::var_os("CALLS_IMPORTS").is_some() {
        app.graph_mode = true;
        let opened = app.update(Message::Graph(GraphMsg::OpenOverlay(
            Overlay::ProjectImports,
        )));
        settle(&mut app, opened);
        shoot(&app, "10-imports-map");
        let layout = app.proj.graph_layout.clone().expect("a layout");
        let mut degree = vec![0usize; layout.nodes.len()];
        for &(a, b) in &layout.edges {
            degree[a] += 1;
            degree[b] += 1;
        }
        eprintln!(
            "imports: {} files drawn of {}, {} edges",
            layout.nodes.len(),
            layout.total,
            layout.edges.len()
        );
        if let Some(busiest) = (0..degree.len()).max_by_key(|&i| degree[i]) {
            let pick =
                crate::ui::node_pick(&layout, Overlay::ProjectImports, busiest).expect("a file");
            let _ = app.update(Message::Graph(GraphMsg::Picked(Some(pick))));
            shoot(&app, "11-imports-picked");
            // With `CALLS_IMPORT_WHY`, the files that import it as Explain
            // All left them: those words, apart by `|`, each one's reason
            // for importing it (none for an empty one) — and the file
            // itself explained by `CALLS_IMPORT_ABOUT`'s.
            if let Ok(whys) = std::env::var("CALLS_IMPORT_WHY") {
                let file = layout.nodes[busiest].file.clone();
                let entry = |summary: &str, calls: Vec<explain::CallWhy>| explain::Cached {
                    calls,
                    summary: summary.to_string(),
                    prompt_hash: 1,
                    detail: None,
                    basis: None,
                    language: None,
                };
                let from: Vec<PathBuf> =
                    crate::ui::node_links(&app, Overlay::ProjectImports, &layout, busiest)
                        .from
                        .iter()
                        .map(|linked| linked.file.clone())
                        .collect();
                for (importer, why) in from.into_iter().zip(whys.split('|')) {
                    if why.is_empty() {
                        continue;
                    }
                    let calls = vec![explain::CallWhy {
                        to: explain::call_key(&file, "", 0),
                        why: why.to_string(),
                    }];
                    app.explain_cache_mut()
                        .insert(explain::Node::File(importer), entry("Explained.", calls));
                }
                if let Ok(about) = std::env::var("CALLS_IMPORT_ABOUT") {
                    app.explain_cache_mut()
                        .insert(explain::Node::File(file), entry(&about, Vec::new()));
                }
                shoot(&app, "11-imports-why");
            }
        }
        // The file named in `CALLS_IMPORTS`, where it names one the map
        // draws (`CALLS_IMPORTS=src/ui/graph.rs`).
        let named = std::env::var("CALLS_IMPORTS").unwrap_or_default();
        if let Some(at) = layout
            .nodes
            .iter()
            .position(|n| !named.is_empty() && n.file.ends_with(&named))
        {
            let pick = crate::ui::node_pick(&layout, Overlay::ProjectImports, at).expect("a file");
            let _ = app.update(Message::Graph(GraphMsg::Picked(Some(pick))));
            shoot(&app, "12-imports-named");
        }
        // A file of a cycle, where the map draws one.
        if let Some(at) = layout.nodes.iter().position(|n| n.cyclic) {
            let pick = crate::ui::node_pick(&layout, Overlay::ProjectImports, at).expect("a file");
            let _ = app.update(Message::Graph(GraphMsg::Picked(Some(pick))));
            shoot(&app, "13-imports-cycle");
        }
        // With `CALLS_TURN` ("x,y", an empty place of the map), the map
        // turned by hand from there, the camera sent to a file by a row of
        // the busiest one's panel: before the turn, and after it.
        let from = std::env::var("CALLS_TURN").ok().and_then(|at| {
            let (x, y) = at.split_once(',')?;
            Some(iced::Point::new(x.parse().ok()?, y.parse().ok()?))
        });
        let busiest = (0..degree.len()).max_by_key(|&i| degree[i]);
        if let (Some(from), Some(busiest)) = (from, busiest) {
            let pick =
                crate::ui::node_pick(&layout, Overlay::ProjectImports, busiest).expect("a file");
            let _ = app.update(Message::Graph(GraphMsg::Picked(Some(pick))));
            let row = layout
                .edges
                .iter()
                .find_map(|&(a, b)| match (a == busiest, b == busiest) {
                    (true, false) => Some(b),
                    (false, true) => Some(a),
                    _ => None,
                })
                .expect("a file it is linked with");
            eprintln!("turned: the camera on {}", layout.nodes[row].label);
            let pick = crate::ui::node_pick(&layout, Overlay::ProjectImports, row).expect("a file");
            let _ = app.update(Message::Graph(GraphMsg::GoTo(pick)));
            crate::fonts::load();
            let theme = app.theme();
            let mut sim = iced_test::Simulator::with_size(
                iced::Settings {
                    default_font: crate::fonts::UI,
                    ..Default::default()
                },
                size,
                crate::ui::view(&app),
            );
            let began = std::time::Instant::now();
            let mut frame = 0u64;
            let mut frames = |sim: &mut iced_test::Simulator<'_, Message>, n: usize| {
                for _ in 0..n {
                    frame += 1;
                    let now = began + std::time::Duration::from_micros(16_667 * frame);
                    let _ = sim.simulate([iced::Event::Window(
                        iced::window::Event::RedrawRequested(now),
                    )]);
                }
            };
            let keep = |sim: &mut iced_test::Simulator<'_, Message>, name: &str| {
                let shot = sim.snapshot(&theme).expect("a snapshot");
                for old in std::fs::read_dir(&shots).unwrap().flatten() {
                    if old.file_name().to_string_lossy().starts_with(name) {
                        let _ = std::fs::remove_file(old.path());
                    }
                }
                assert!(shot.matches_image(shots.join(name)).expect("saved"));
            };
            frames(&mut sim, 300);
            keep(&mut sim, "16-turn-before");
            sim.point_at(from);
            let _ = sim.simulate([iced::Event::Mouse(iced::mouse::Event::ButtonPressed(
                iced::mouse::Button::Left,
            ))]);
            for k in 1..=40 {
                let at = iced::Point::new(from.x + 6.0 * k as f32, from.y + 1.5 * k as f32);
                sim.point_at(at);
                let _ = sim.simulate([iced::Event::Mouse(iced::mouse::Event::CursorMoved {
                    position: at,
                })]);
                frames(&mut sim, 1);
                if k == 20 {
                    keep(&mut sim, "17-turn-midway");
                }
            }
            let _ = sim.simulate([iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                iced::mouse::Button::Left,
            ))]);
            frames(&mut sim, 300);
            keep(&mut sim, "18-turn-after");
        }
        // Its list, and what its search finds: `CALLS_FIND`'s query.
        let _ = app.update(Message::Graph(GraphMsg::Picked(None)));
        app.graph_mode = false;
        shoot(&app, "14-imports-list");
        if let Ok(query) = std::env::var("CALLS_FIND") {
            let _ = app.update(Message::Graph(GraphMsg::Search(query)));
            shoot(&app, "15-imports-list-found");
        }
    }
    // With `CALLS_TYPES`, the Type Graph: its map, its busiest type picked
    // (and the type `CALLS_TYPES` names, where the map draws one of that
    // name), its list, and what `CALLS_FIND` finds on each.
    if let Ok(named) = std::env::var("CALLS_TYPES") {
        let _ = app.update(Message::Graph(GraphMsg::Search(String::new())));
        let files = app.proj.project.as_ref().unwrap().files.clone();
        let _ = app.apply_docs(super::screen_tour::api_docs(&root, &files));
        app.proj.docs.rev = app.proj.registry.revision();
        app.graph_mode = true;
        let opened = app.update(Message::Graph(GraphMsg::OpenOverlay(Overlay::ProjectTypes)));
        settle(&mut app, opened);
        shoot(&app, "20-types-map");
        let layout = app.proj.graph_layout.clone().expect("a layout");
        let g = app.proj.type_graph.clone();
        eprintln!(
            "types: {} drawn of {}, {} edges; {} types, {} relations, {} inherit",
            layout.nodes.len(),
            layout.total,
            layout.edges.len(),
            g.node_count(),
            g.edge_count(),
            g.inherits_count()
        );
        let mut degree = vec![0usize; layout.nodes.len()];
        for &(a, b) in &layout.edges {
            degree[a] += 1;
            degree[b] += 1;
        }
        if let Some(busiest) = (0..degree.len()).max_by_key(|&i| degree[i]) {
            let pick =
                crate::ui::node_pick(&layout, Overlay::ProjectTypes, busiest).expect("a type");
            let _ = app.update(Message::Graph(GraphMsg::Picked(Some(pick))));
            shoot(&app, "21-types-picked");
        }
        if let Some(at) = layout.nodes.iter().position(|n| n.label == named) {
            let pick = crate::ui::node_pick(&layout, Overlay::ProjectTypes, at).expect("a type");
            let _ = app.update(Message::Graph(GraphMsg::Picked(Some(pick))));
            shoot(&app, "22-types-named");
            // With `CALLS_TYPE_WHY`, the type as Explain All left it: those
            // words, apart by `|`, its reason for each type it uses, in
            // its panel's order (none for an empty one) — and the type
            // itself explained by `CALLS_TYPE_ABOUT`'s.
            if let Ok(whys) = std::env::var("CALLS_TYPE_WHY") {
                let links = crate::ui::node_links(&app, Overlay::ProjectTypes, &layout, at);
                let calls: Vec<explain::CallWhy> = links
                    .to
                    .iter()
                    .zip(whys.split('|'))
                    .filter(|(_, why)| !why.is_empty())
                    .filter_map(|(linked, why)| match linked.explained.as_ref()? {
                        explain::Node::Type {
                            file,
                            name,
                            ordinal,
                        } => Some(explain::CallWhy {
                            to: explain::call_key(file, name, *ordinal),
                            why: why.to_string(),
                        }),
                        _ => None,
                    })
                    .collect();
                let about = std::env::var("CALLS_TYPE_ABOUT").unwrap_or("Explained.".into());
                if let Some(node) = links.explained.clone() {
                    app.explain_cache_mut().insert(
                        node,
                        explain::Cached {
                            calls,
                            summary: about,
                            prompt_hash: 1,
                            detail: None,
                            basis: None,
                            language: None,
                        },
                    );
                }
                shoot(&app, "26-types-why");
            }
        }
        // With `CALLS_GATHER`, what Explain All would ask of the project's
        // types, and what gathering them costs beside the rest.
        if std::env::var("CALLS_GATHER").is_ok() {
            let listed: Vec<PathBuf> = files.iter().map(|f| f.abs.clone()).collect();
            let started = std::time::Instant::now();
            let inputs = crate::app::tasks::gather_explain_inputs(
                listed,
                root.clone(),
                &explain::Cache::new(),
            )
            .expect("the project is there");
            let whole = started.elapsed();
            // The types' share: the same files, read and outlined apart
            // (not timed), then gathered as the pass gathers them.
            let analyzed: Vec<(PathBuf, String, outline::Analysis)> = inputs
                .files
                .iter()
                .filter_map(|f| {
                    let lang = crate::highlight::detect(&f.path)?;
                    let source = std::fs::read_to_string(&f.path).ok()?;
                    let analysis = outline::analyze(&source, lang)?;
                    Some((f.path.clone(), source, analysis))
                })
                .collect();
            let started = std::time::Instant::now();
            let again = crate::app::tasks::explain_types(&analyzed, &root, &[]);
            let types_cost = started.elapsed();
            let started = std::time::Instant::now();
            let maps = clew_core::maps::build(&root, &files);
            let maps_cost = started.elapsed();
            let linked: usize = inputs.types.iter().map(|t| t.links.len().min(40)).sum();
            eprintln!(
                "graphs: about {maps_cost:?} to build {} of them; {} types have arrows, {} \
                 reasons asked for of arrows",
                maps.len(),
                inputs.types.iter().filter(|t| !t.links.is_empty()).count(),
                linked,
            );
            let asked: usize = inputs.types.iter().map(|t| t.uses.len().min(40)).sum();
            let longest = inputs.types.iter().map(|t| t.text.len()).max().unwrap_or(0);
            eprintln!(
                "gather: {whole:?} whole, about {types_cost:?} of it the types' ({} types, {} \
                 built apart); {} functions, {} files, {} folders; {} reasons asked for, the \
                 longest type text {longest} chars",
                inputs.types.len(),
                again.len(),
                inputs.functions.len(),
                inputs.files.len(),
                inputs.folders.len(),
                asked,
            );
            let started = std::time::Instant::now();
            let calls = explain::calls_left(inputs, explain::Cache::new());
            eprintln!(
                "calls an Explain All makes from nothing: {calls} ({:?})",
                started.elapsed()
            );
        }
        let _ = app.update(Message::Graph(GraphMsg::Picked(None)));
        app.graph_mode = false;
        shoot(&app, "23-types-list");
        if let Ok(query) = std::env::var("CALLS_FIND") {
            let _ = app.update(Message::Graph(GraphMsg::Search(query)));
            shoot(&app, "24-types-list-found");
            app.graph_mode = true;
            shoot(&app, "25-types-map-found");
        }
    }
}

/// Every graph page with nothing in it, as the app draws it — its map and
/// its list, then each thing the Type Graph waits for, then the window's
/// sidebar tabs with nothing in them — of the project `EMPTY_PROBE` names
/// (one of prose alone has none of what they draw), to
/// PNGs in `EMPTY_SHOT` (at `PROBE_SIZE`, in the light theme with
/// `PROBE_LIGHT`). Not a test of anything: a way to look at the pages.
/// Without them, it passes.
#[test]
#[ignore = "needs EMPTY_PROBE and EMPTY_SHOT"]
fn probe_the_graph_pages_with_nothing() {
    let (Some(root), Some(shots)) = (
        std::env::var_os("EMPTY_PROBE").map(std::path::PathBuf::from),
        std::env::var_os("EMPTY_SHOT").map(std::path::PathBuf::from),
    ) else {
        eprintln!("skipped: EMPTY_PROBE or EMPTY_SHOT is not set");
        return;
    };
    std::fs::create_dir_all(&shots).unwrap();
    let mut app = blank_app();
    scan_synchronously(&mut app, root.canonicalize().unwrap());
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let files = app.proj.project.as_ref().unwrap().files.clone();
    let indexed = app.update(Message::Watch(WatchMsg::SymbolIndexDone {
        stamp: app.stamp(),
        indexed: index::build_indexed(&root, files),
    }));
    settle_imports(&mut app, indexed);
    // Nothing written is kept: the probe reads, never writes.
    app.proj.derived_dir = None;
    probe_light();
    let size = probe_size();
    app.window_width = size.width;
    app.window_height = size.height;
    let shoot = |app: &App, name: &str| {
        crate::fonts::load();
        let theme = app.theme();
        let mut sim = iced_test::Simulator::with_size(
            iced::Settings {
                default_font: crate::fonts::UI,
                ..Default::default()
            },
            size,
            crate::ui::view(app),
        );
        let shot = sim.snapshot(&theme).expect("a snapshot");
        for old in std::fs::read_dir(&shots).unwrap().flatten() {
            if old.file_name().to_string_lossy().starts_with(name) {
                let _ = std::fs::remove_file(old.path());
            }
        }
        assert!(shot.matches_image(shots.join(name)).expect("saved"));
    };
    for (overlay, name) in [
        (Overlay::ProjectCalls, "1-calls"),
        (Overlay::ProjectImports, "2-imports"),
        (Overlay::ProjectTypes, "3-types"),
        (Overlay::ProjectMaps, "4-graphs"),
    ] {
        app.graph_mode = true;
        let opened = app.update(Message::Graph(GraphMsg::OpenOverlay(overlay)));
        settle(&mut app, opened);
        shoot(&app, &format!("{name}-map"));
        app.graph_mode = false;
        shoot(&app, &format!("{name}-list"));
    }
    // The Type Graph, and each thing it waits for: with no server it said
    // so above — here, with why the server is not there.
    app.graph_mode = true;
    let opened = app.update(Message::Graph(GraphMsg::OpenOverlay(Overlay::ProjectTypes)));
    settle(&mut app, opened);
    app.handshake_failure = Some(
        "clew-server uses protocol v37, but this Clew uses v38. Update the server (rebuild it \
         if it is local, or reconnect to redeploy it if it is remote)."
            .into(),
    );
    shoot(&app, "5-types-no-server-why");
    app.handshake_failure = None;
    app.proj.link.pending_docs = Some(1);
    shoot(&app, "6-types-building");
    app.proj.link.pending_docs = None;
    // A server there to build its index, which refused.
    let (tx, _far) = tokio::sync::mpsc::channel(8);
    app.server = crate::app::server::ServerLink::connected(tx);
    app.server.ready = true;
    app.proj.docs.failed = Some("failed: building the API docs failed unexpectedly".into());
    shoot(&app, "7-types-refused");
    app.proj.docs.generation = 1;
    shoot(&app, "8-types-none");
    app.proj.indexing = true;
    shoot(&app, "9-types-indexing");
    app.proj.indexing = false;
    // The window behind them: each sidebar tab with nothing in it, beside a
    // pane with no file open and a margin with no function under the caret.
    let _ = app.update(Message::Graph(GraphMsg::CloseOverlay));
    app.show_left_sidebar = true;
    app.show_right_panel = true;
    for (tab, name) in [
        (SidebarTab::Outline, "10-tab-outline"),
        (SidebarTab::Progress, "10-tab-progress"),
        (SidebarTab::Trail, "11-tab-trail"),
        (SidebarTab::Calls, "12-tab-calls"),
        (SidebarTab::Flow, "13-tab-flow"),
        (SidebarTab::Imports, "14-tab-imports"),
        (SidebarTab::Walk, "15-tab-walk"),
        (SidebarTab::Notes, "16-tab-notes"),
        (SidebarTab::Docs, "17-tab-docs"),
        (SidebarTab::History, "18-tab-history"),
    ] {
        app.sidebar = tab;
        shoot(&app, name);
    }
    // Semantic Search with no model to make its index of.
    app.embed_available = false;
    app.embed_missing = String::new();
    app.sidebar = SidebarTab::Semantic;
    shoot(&app, "19-tab-meaning");
    app.sidebar = SidebarTab::Files;
    // Each page over the panes, with nothing for it to show.
    app.proj.overview.showing = true;
    shoot(&app, "20-page-overview");
    app.proj.overview.showing = false;
    app.proj.arch.showing = true;
    shoot(&app, "21-page-architecture");
    app.proj.arch.showing = false;
    app.proj.stats.showing = true;
    shoot(&app, "22-page-statistics");
    app.proj.stats.showing = false;
    app.proj.weak.showing = true;
    app.proj.weak.spots = Some(Default::default());
    shoot(&app, "23-page-weak-spots");
    app.proj.weak.showing = false;
    app.proj.glossary.showing = true;
    shoot(&app, "24-page-glossary");
}
