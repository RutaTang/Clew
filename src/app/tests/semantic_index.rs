//! The semantic index keeps itself up to date with the notes
//! (`App::keep_embed_index`): built where it is about to be used, with
//! nothing to press for it.

use super::*;

/// A project with a note to index and a service to embed it with, and no
/// index yet: what Semantic search starts from.
fn with_a_note(tag: &str) -> (App, PathBuf, DataDirOverride) {
    let hold = embeddings_at(&format!("{tag}-data"), "http://127.0.0.1:1/v1");
    let mut app = scanned_app(tag);
    app.refresh_embeddings();
    assert!(app.embed_available, "{}", app.embed_missing);
    let root = app.proj.project.as_ref().unwrap().root.clone();
    note(&mut app, &root, "Defines a point and its origin.");
    (app, root, hold)
}

fn note(app: &mut App, root: &Path, summary: &str) {
    app.proj.explain.cache.insert(
        explain::Node::File(root.join("src/lib.rs")),
        explain::Cached {
            calls: Vec::new(),
            summary: summary.into(),
            prompt_hash: 1,
            detail: None,
            basis: None,
            language: None,
        },
    );
}

/// What a build of the notes as they are lands: each of them, in the space
/// the settings name.
fn built(app: &App) -> embed::Index {
    let space = embed::stored_space();
    embed::Index {
        model: space.model,
        base_url: space.base_url,
        entries: app
            .gather_embed_nodes()
            .into_iter()
            .map(|(node, _, hash)| embed::Entry {
                node,
                hash,
                vec: vec![1.0, 0.0],
            })
            .collect(),
    }
}

fn land(app: &mut App, index: embed::Index) -> Task<Message> {
    app.update(Message::Semantic(SemanticMsg::IndexMerged {
        stamp: app.stamp(),
        index: Handoff::new(index),
        saved: Ok(()),
    }))
}

fn pick(app: &mut App, tab: SidebarTab) {
    let _ = app.update(Message::Window(WindowMsg::SidebarTabPicked(tab)));
}

/// Showing Semantic search builds its index where there is none, and again
/// where a note has changed since — and not where it is up to date: a build
/// is paid for. It had a button for it.
#[test]
fn showing_semantic_search_brings_its_index_up_to_date() {
    let (mut app, root, _hold) = with_a_note("semantic-index-shown");
    assert!(app.proj.embed_index.entries.is_empty());
    pick(&mut app, SidebarTab::Semantic);
    assert!(app.proj.building_embeddings, "{}", app.status);
    let index = built(&app);
    let _ = land(&mut app, index);
    assert!(!app.proj.building_embeddings);
    assert_eq!(app.proj.embed_index.entries.len(), 1);

    // Shown again with nothing changed: nothing to build.
    pick(&mut app, SidebarTab::Files);
    pick(&mut app, SidebarTab::Semantic);
    assert!(
        !app.proj.building_embeddings,
        "an index up to date was built"
    );

    // A note written anew: the index is behind it.
    note(&mut app, &root, "Defines a point, its origin and its norm.");
    pick(&mut app, SidebarTab::Files);
    assert!(!app.proj.building_embeddings, "built with its view away");
    pick(&mut app, SidebarTab::Semantic);
    assert!(app.proj.building_embeddings, "{}", app.status);
    // The build has the index: what it took is still what there is.
    assert_eq!(app.proj.embed_held, 1);
    let index = built(&app);
    let _ = land(&mut app, index);
    assert_eq!(app.proj.embed_held, 0);
}

/// Nothing is built without a model to build with, notes to build from, or
/// while a pass is writing them (it builds the index as it ends).
#[test]
fn the_index_is_not_built_from_nothing() {
    let (mut app, _root, _hold) = with_a_note("semantic-index-nothing");
    app.embed_available = false;
    pick(&mut app, SidebarTab::Semantic);
    assert!(!app.proj.building_embeddings, "with no model");
    app.embed_available = true;
    app.proj.explain.running = true;
    pick(&mut app, SidebarTab::Semantic);
    assert!(!app.proj.building_embeddings, "under a pass still writing");
    app.proj.explain.running = false;
    let notes = std::mem::take(&mut app.proj.explain.cache);
    pick(&mut app, SidebarTab::Semantic);
    assert!(!app.proj.building_embeddings, "with nothing explained");
    app.proj.explain.cache = notes;
    pick(&mut app, SidebarTab::Semantic);
    assert!(app.proj.building_embeddings, "{}", app.status);
}

/// A search asked for before its index is there builds it and waits: it
/// goes out as the build lands, of what it built. It found an empty index —
/// the build holds it while it runs — and said in the status bar to build
/// one first.
#[test]
fn a_search_waits_for_the_index_it_needs() {
    let (mut app, _root, _hold) = with_a_note("semantic-index-search");
    let _ = app.update(Message::Semantic(SemanticMsg::QueryChanged(
        "where is the origin".into(),
    )));
    let _ = app.update(Message::Semantic(SemanticMsg::Search));
    assert!(app.proj.building_embeddings, "{}", app.status);
    assert!(app.proj.semantic_waiting && app.proj.searching_semantic);
    assert!(
        app.proj.inflight.semantic_search.is_none(),
        "asked of an index not there yet"
    );
    let index = built(&app);
    let _ = land(&mut app, index);
    assert!(!app.proj.semantic_waiting);
    assert!(app.proj.searching_semantic, "{}", app.status);
    assert!(
        app.proj.inflight.semantic_search.is_some(),
        "the search never went out"
    );

    // Asked again while a later build runs: it waits for that one too.
    let _ = app.update(Message::Semantic(SemanticMsg::BuildIndex));
    assert!(app.proj.building_embeddings);
    assert!(app.proj.semantic_waiting && app.proj.searching_semantic);
    assert!(app.proj.inflight.semantic_search.is_none());
    // The field emptied meanwhile: nothing left to ask.
    let _ = app.update(Message::Semantic(SemanticMsg::QueryChanged(String::new())));
    assert!(!app.proj.semantic_waiting && !app.proj.searching_semantic);
    let index = built(&app);
    let _ = land(&mut app, index);
    assert!(!app.proj.searching_semantic);
}

/// A first build that failed leaves why for the view to say, and is tried
/// again the next time the index is wanted — not at once, of what just
/// failed.
#[test]
fn a_failed_first_build_is_said_and_tried_again_when_wanted() {
    let (mut app, _root, _hold) = with_a_note("semantic-index-failed");
    pick(&mut app, SidebarTab::Semantic);
    assert!(app.proj.building_embeddings);
    let failed = app.update(Message::Semantic(SemanticMsg::IndexBuilt {
        stamp: app.stamp(),
        result: Err(EmbedBuildFailed::new("offline", embed::Index::default())),
    }));
    assert!(!app.proj.building_embeddings, "tried again at once");
    assert!(run_task(failed).is_empty());
    assert_eq!(app.proj.embed_build_error.as_deref(), Some("offline"));
    pick(&mut app, SidebarTab::Semantic);
    assert!(app.proj.building_embeddings, "{}", app.status);
    assert_eq!(app.proj.embed_build_error, None, "said over the next build");
}

/// A build that finished in a space the settings left meanwhile — another
/// window's change — is not saved, and the index is built again in the
/// space they name now: the status bar said to build it again, with
/// nothing to press.
#[test]
fn a_build_the_settings_moved_under_is_built_again() {
    let (mut app, _root, _hold) = with_a_note("semantic-index-moved");
    pick(&mut app, SidebarTab::Semantic);
    assert!(app.proj.building_embeddings);
    let old = built(&app);
    let mut cfg = embed::Config::current_or_default();
    cfg.model = "another-model".into();
    cfg.save().unwrap();
    let _ = app.update(Message::Semantic(SemanticMsg::IndexBuilt {
        stamp: app.stamp(),
        result: Err(EmbedBuildFailed::new("the settings changed", old)),
    }));
    assert!(app.proj.building_embeddings, "{}", app.status);
    assert!(
        app.proj.embed_index.entries.is_empty(),
        "vectors of the space left were kept"
    );
    assert!(!app.proj.embed_build_pending);
    assert_eq!(app.proj.embed_build_error, None);
}

/// The first index is not built for a reader who never went to search: a
/// save of the settings with the view away builds nothing, and one that
/// changes the embedding space builds again only an index there was.
#[test]
fn the_first_index_waits_for_a_reader_who_searches() {
    let (mut app, _root, _hold) = with_a_note("semantic-index-unasked");
    pick(&mut app, SidebarTab::Files);
    let _ = app.update(Message::Settings(SettingsMsg::Open));
    let _ = app.update(Message::Settings(SettingsMsg::Saved));
    assert!(!app.proj.building_embeddings, "built at a save of nothing");
    let _ = app.keep_embed_index_in_use();
    assert!(!app.proj.building_embeddings, "built with no index in use");

    // An index there is, of the space the save leaves: built again in the
    // one it names.
    app.proj.embed_index = built(&app);
    let _ = app.update(Message::Settings(SettingsMsg::Open));
    let _ = app.update(Message::Settings(SettingsMsg::EmbedModelChanged(
        "another-model".into(),
    )));
    let _ = app.update(Message::Settings(SettingsMsg::Saved));
    assert!(app.proj.building_embeddings, "{}", app.status);
    assert!(app.status.contains("built again"), "{}", app.status);
    assert!(app.proj.embed_index.entries.is_empty());
}
