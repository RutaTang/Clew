//! A tour of Clew's screens, drawn to PNGs for a reviewer to look over side
//! by side: not a test of anything, run by hand (`TOUR_PROBE`, `TOUR_SHOT`).
//!
//! Every screen is reached by the messages the app itself sends. A task an
//! update returns is dropped unless the tour says otherwise, so nothing it
//! would do happens: no model is asked, no program run (git and language
//! servers included), nothing written to the project. The few tasks run are
//! the app's own reads of the project on this machine — the index, the
//! import graph, the statistics, the weak spots, a search, the call graph,
//! the maps, a graph's layout — and the setup sheets' look at the project,
//! with no program findable on the PATH they search. What git or a server
//! would have answered is said where the tour stands in for it.

use super::*;
use crate::app::setup::SetupMode;
use crate::theme::ThemePref;

/// The window's size: every screen is drawn at it.
const SIZE: iced::Size = iced::Size {
    width: 1440.0,
    height: 900.0,
};

/// Draws the window as it is to a numbered PNG in its folder, and keeps
/// what each shows for the list printed at the end.
struct Camera {
    dir: PathBuf,
    taken: Vec<(String, String)>,
    /// The size it draws at: [`SIZE`], unless a screen needs another
    /// (the app told the same, by `WindowMsg::Resized`).
    size: iced::Size,
}

impl Camera {
    fn new(dir: PathBuf) -> Camera {
        std::fs::create_dir_all(&dir).unwrap();
        // The shots of an earlier tour: a screen it reached that this one
        // does not would stay, under a number another screen has now.
        for old in std::fs::read_dir(&dir).unwrap().flatten() {
            let name = old.file_name().to_string_lossy().into_owned();
            let numbered = name.len() > 3
                && name.as_bytes()[..2].iter().all(u8::is_ascii_digit)
                && name.as_bytes()[2] == b'-';
            if numbered && name.ends_with(".png") {
                let _ = std::fs::remove_file(old.path());
            }
        }
        Camera {
            dir,
            taken: Vec::new(),
            size: SIZE,
        }
    }

    /// `name` drawn now, `what` it shows (and how it was reached).
    ///
    /// Drawn as `iced_test::Simulator::snapshot` draws (the same headless
    /// renderer, at twice the size), with one thing more: the code scrolled
    /// to where the app scrolled it. The app moves the code view by a widget
    /// operation, which a view built afresh for the shot never had, and the
    /// simulator cannot run one.
    fn shoot(&mut self, app: &App, name: &str, what: &str) {
        use iced::advanced::renderer::Headless;
        use iced::advanced::widget::operation::scrollable::{AbsoluteOffset, scroll_to};
        use iced_test::core::theme::Base;
        use iced_test::runtime::user_interface::{Cache, UserInterface};

        let number = self.taken.len() + 1;
        assert!(number < 100, "two digits name the shots");
        let name = format!("{number:02}-{name}");
        crate::fonts::load();
        let theme = app.theme();
        let backend = std::env::var("ICED_TEST_BACKEND").ok();
        let mut renderer =
            iced_test::futures::futures::executor::block_on(<iced::Renderer as Headless>::new(
                // The app's own default face (`main.rs`: `default_font`), not
                // the test renderer's: text with no face of its own was drawn
                // in Fira Sans beside Inter.
                crate::fonts::UI,
                iced::Pixels(16.0),
                backend.as_deref(),
            ))
            .expect("a headless renderer");
        let mut ui = UserInterface::build(
            crate::ui::view(app),
            self.size,
            Cache::default(),
            &mut renderer,
        );
        for (pane, viewer) in app.proj.panes.iter().enumerate() {
            let Some(v) = viewer else { continue };
            let mut scroll = scroll_to::<()>(
                crate::ui::code_scroll_id(pane),
                AbsoluteOffset {
                    x: Some(v.scroll_x),
                    y: Some(v.scroll_y),
                },
            );
            ui.operate(&renderer, &mut scroll);
        }
        let cursor = iced::mouse::Cursor::Unavailable;
        let redraw = iced::Event::Window(iced::window::Event::RedrawRequested(
            iced_test::core::time::Instant::now(),
        ));
        let _ = ui.update(
            &[redraw],
            cursor,
            &mut renderer,
            &mut iced::advanced::clipboard::Null,
            &mut Vec::new(),
        );
        // Where every scrollable stands, beside the shot, for a look at
        // what its bar would be drawn over.
        let mut scrolls = Scrolls::default();
        ui.operate(&renderer, &mut scrolls);
        let lines: String = scrolls
            .found
            .iter()
            .map(|(at, shown, holds)| {
                format!(
                    "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                    at.x,
                    at.y,
                    at.width,
                    at.height,
                    shown.x,
                    shown.y,
                    shown.width,
                    shown.height,
                    holds.width,
                    holds.height
                )
            })
            .collect();
        std::fs::write(self.dir.join(format!("{name}.scrolls.tsv")), lines).expect("saved");
        // And where each of its words is seen, for a look at how words
        // stand by the marks before them.
        crate::ui::tests::save_words(
            &mut ui,
            &renderer,
            &self.dir.join(format!("{name}.texts.tsv")),
        );
        let base = theme.base();
        ui.draw(
            &mut renderer,
            &theme,
            &iced::advanced::renderer::Style {
                text_color: base.text_color,
            },
            cursor,
        );
        let scale = 2.0;
        let size = iced::Size::new(
            (self.size.width * scale).round() as u32,
            (self.size.height * scale).round() as u32,
        );
        let rgba = renderer.screenshot(size, scale, base.background_color);
        let image = iced_test::renderer::graphics::image::Buffer::from_raw(
            size.width,
            size.height,
            iced_test::core::Bytes::from(rgba),
        )
        .expect("a picture the window's size");
        image
            .save(self.dir.join(format!("{name}.png")))
            .expect("saved");
        eprintln!("shot {name}: {what}");
        self.taken.push((name, what.to_string()));
    }
}

/// Every scrollable of a window: where it stands on screen, the part of
/// that its parents show, and the size of what it holds.
#[derive(Default)]
struct Scrolls {
    found: Vec<(iced::Rectangle, iced::Rectangle, iced::Size)>,
    /// How far each scrollable the walk is inside of has moved what it
    /// holds, and the part of the window it shows that through.
    inside: Vec<(iced::Vector, iced::Rectangle)>,
    /// The scrollable just met, entered by the walk's next step.
    met: Option<(iced::Vector, iced::Rectangle)>,
}

impl iced::advanced::widget::Operation<()> for Scrolls {
    fn traverse(
        &mut self,
        operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation<()>),
    ) {
        let entered = self.met.take();
        if let Some(entered) = entered {
            self.inside.push(entered);
        }
        operate(self);
        if entered.is_some() {
            self.inside.pop();
        }
    }

    fn scrollable(
        &mut self,
        _id: Option<&iced::advanced::widget::Id>,
        bounds: iced::Rectangle,
        content_bounds: iced::Rectangle,
        translation: iced::Vector,
        _state: &mut dyn iced::advanced::widget::operation::Scrollable,
    ) {
        let moved = self
            .inside
            .iter()
            .fold(iced::Vector::ZERO, |sum, (by, _)| sum + *by);
        let at = iced::Rectangle {
            x: bounds.x - moved.x,
            y: bounds.y - moved.y,
            ..bounds
        };
        let shown = self
            .inside
            .iter()
            .try_fold(at, |shown, (_, through)| shown.intersection(through));
        if let Some(shown) = shown {
            self.found.push((at, shown, content_bounds.size()));
        }
        self.met = Some((
            translation,
            shown.unwrap_or(iced::Rectangle {
                width: 0.0,
                height: 0.0,
                ..at
            }),
        ));
    }
}

/// [`run_task`], given as long as a whole project's read takes in a debug
/// build: the call graph and the maps of a large project outrun its 30
/// seconds.
fn run_long(task: Task<Message>) -> Vec<Message> {
    use iced::futures::StreamExt;
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let runtime = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                    .unwrap();
                runtime.block_on(async {
                    let Some(stream) = iced_test::runtime::task::into_stream(task) else {
                        return Vec::new();
                    };
                    let outputs = stream.filter_map(|action| async move {
                        match action {
                            iced_test::runtime::Action::Output(msg) => Some(msg),
                            _ => None,
                        }
                    });
                    tokio::time::timeout(std::time::Duration::from_secs(900), outputs.collect())
                        .await
                        .expect("the task did not finish")
                })
            })
            .join()
            .expect("running the task panicked")
    })
}

/// [`drive`] on [`run_long`]: `task`, and what the messages `feed` takes
/// send in turn, until none is left.
fn drive_long(app: &mut App, task: Task<Message>, feed: impl Fn(&Message) -> bool) {
    let mut queue = vec![task];
    let mut rounds = 0;
    while let Some(task) = queue.pop() {
        rounds += 1;
        assert!(rounds < 100, "the task chain does not settle");
        for msg in run_long(task) {
            if feed(&msg) {
                queue.push(app.update(msg));
            }
        }
    }
}

/// Send `msg`, its task dropped: nothing it would do off the window happens.
fn send(app: &mut App, msg: Message) {
    let _ = app.update(msg);
}

/// Send `msg`, run its task, and hand the window what of its messages
/// `keep` takes — once: what those send in turn is dropped.
fn send_keeping(app: &mut App, msg: Message, keep: impl Fn(&Message) -> bool) {
    let task = app.update(msg);
    for reply in run_long(task) {
        if keep(&reply) {
            let _ = app.update(reply);
        }
    }
}

/// The project's API docs, read as clew-server reads them for `BuildDocs`
/// (`clew_server::index::build_docs`, which this crate cannot call): the
/// Docs view, its pages and the glossary are drawn from them.
pub(super) fn api_docs(root: &Path, files: &[fs_scan::FileEntry]) -> Vec<clew_protocol::DocFile> {
    let cap = fs_scan::MAX_INDEX_FILE_BYTES;
    let mut facts = HashMap::new();
    let mut docs = Vec::new();
    for f in files {
        let Some(lang) = crate::highlight::detect(&f.abs) else {
            continue;
        };
        let Some(source) = fs_scan::read_confined_capped(root, &f.abs, cap) else {
            continue;
        };
        if fs_scan::is_generated(&f.abs, &source) || fs_scan::is_minified(&f.abs, &source) {
            continue;
        }
        let items = clew_core::apidoc::build_file(&source, lang);
        let include = |path: &str| {
            let dir = f.abs.parent()?;
            fs_scan::read_confined_capped(root, &dir.join(path), cap)
        };
        let doc = clew_core::apidoc::module_doc_with(&source, lang, &include);
        if items.is_empty() && doc.is_empty() {
            continue;
        }
        if lang == "rust" {
            facts.insert(f.rel.clone(), clew_core::rustapi::facts(&source));
        }
        docs.push(clew_protocol::DocFile {
            rel: f.rel.clone(),
            items,
            doc,
            terms: Vec::new(),
        });
    }
    docs.sort_by(|a, b| a.rel.cmp(&b.rel));
    clew_core::rustapi::link_crates(&mut docs, &facts);
    clew_core::passages::terms::add(&mut docs, root, files);
    docs
}

/// The file the editor screens show: `src/main.rs` when the project has
/// one, else its first file with an outline.
fn file_to_read(app: &App) -> Option<String> {
    let files = &app.proj.project.as_ref()?.files;
    if let Ok(asked) = std::env::var("TOUR_FILE") {
        return Some(asked);
    }
    if files.iter().any(|f| f.rel == "src/main.rs") {
        return Some("src/main.rs".into());
    }
    files
        .iter()
        .find(|f| crate::highlight::detect(&f.abs).is_some())
        .map(|f| f.rel.clone())
}

/// Open `rel` at its first function, as a click in the Files view does,
/// and land its read and its highlighting as the runtime would — read and
/// parsed here, its blame (git) left unread. The function's name, its line.
fn open_at_a_function(app: &mut App, rel: &str) -> Option<(String, usize)> {
    let root = app.proj.project.as_ref()?.root.clone();
    let abs = root.join(rel);
    let source = Arc::new(read_text_file(&abs).ok()?);
    let lang = crate::highlight::detect(&abs);
    let (symbols, docs) = lang
        .map(|key| crate::docs::outline_and_peek(&source, key))
        .unwrap_or_default();
    let function = symbols
        .iter()
        .find(|s| matches!(s.kind.as_str(), "function" | "method"))
        .map(|s| (s.name.clone(), s.line));
    send(
        app,
        Message::Editor(EditorMsg::OpenRel {
            rel: rel.into(),
            line: function.as_ref().map(|f| f.1),
        }),
    );
    let pane = app.proj.active;
    let req = app.proj.link.pane_pending[pane].expect("the open asked for the file");
    send(
        app,
        Message::Editor(EditorMsg::FileLoaded {
            stamp: app.stamp(),
            req,
            pane,
            abs: abs.clone(),
            target: function.as_ref().map(|f| f.1),
            result: Ok((*source).clone().into()),
        }),
    );
    // The highlighting pass `content_tasks` runs off the UI thread.
    let target = app.proj.reading_target.clone();
    let facts = app.proj.build_facts.clone();
    let inactive = lang
        .map(|key| {
            crate::app::languages::inactive_of(&source, key, &abs, Some(&root), &target, &facts)
        })
        .unwrap_or_default();
    send(
        app,
        Message::Editor(EditorMsg::Highlighted {
            stamp: app.stamp(),
            abs,
            src_hash: incremental::content_hash(source.as_bytes()),
            lines: crate::highlight::highlight_lines(&source, lang),
            symbols,
            docs,
            inactive,
            target: Arc::new(target),
            facts,
        }),
    );
    function
}

/// The screens of Clew, at 1440×900, as PNGs in `TOUR_SHOT`, of the
/// project `TOUR_PROBE` names (read, never written to). Not a test: run by
/// hand, with `--nocapture` for the list of what each shot shows.
#[test]
#[ignore = "needs TOUR_PROBE and TOUR_SHOT"]
fn tour_the_app() {
    let (Some(root), Some(shots)) = (
        std::env::var_os("TOUR_PROBE").map(PathBuf::from),
        std::env::var_os("TOUR_SHOT").map(PathBuf::from),
    ) else {
        eprintln!("skipped: TOUR_PROBE or TOUR_SHOT is not set");
        return;
    };
    let root = root.canonicalize().expect("TOUR_PROBE is a folder");
    // No model key reachable from the shell either: the screens are drawn as
    // with none configured, and no task the tour runs could ask a model.
    let _no_keys = EnvVars::new()
        .remove("ANTHROPIC_API_KEY")
        .remove("OPENAI_API_KEY")
        .remove("DEEPSEEK_API_KEY");
    let mut cam = Camera::new(shots);
    // The PATH the setup sheets look for servers' programs on: an empty
    // folder, so their look finds none to run.
    let no_programs = test_dir("screen-tour-path");
    std::fs::create_dir_all(&no_programs).unwrap();
    crate::app::lsp::SEARCH_PATH.with(|path| *path.borrow_mut() = Some(no_programs.clone().into()));
    let resize = Message::Window(WindowMsg::Resized(SIZE));

    // ---------------------------------------------------- no project open
    let mut app = blank_app();
    assert!(app.llm_config().is_none(), "a model key is configured");
    send(&mut app, resize.clone());
    cam.shoot(
        &app,
        "welcome",
        "the welcome screen, nothing open (a new window)",
    );
    send(&mut app, Message::Connect(ConnectMsg::Open));
    cam.shoot(
        &app,
        "welcome-connect",
        "Connect to a remote host dialog (ConnectMsg::Open), over the welcome screen",
    );
    send(&mut app, Message::Connect(ConnectMsg::Close));
    send_keeping(
        &mut app,
        Message::Project(ProjectMsg::FolderPicked(Some(root.clone()))),
        |m| matches!(m, Message::Project(ProjectMsg::SetupCounted { .. })),
    );
    cam.shoot(
        &app,
        "open-folder-sheet",
        "a folder's first open: the setup sheet (ProjectMsg::FolderPicked), after its look at the project (no server program on the PATH it searches)",
    );
    send(
        &mut app,
        Message::Project(ProjectMsg::ConsentDenied(root.clone())),
    );

    // ---------------------------------------------------- the project open
    scan_synchronously(&mut app, root.clone());
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let files = app.proj.project.as_ref().unwrap().files.clone();
    let indexed = app.update(Message::Watch(WatchMsg::SymbolIndexDone {
        stamp: app.stamp(),
        indexed: index::build_indexed(&root, files.clone()),
    }));
    drive_long(&mut app, indexed, |m| {
        matches!(
            m,
            Message::Graph(GraphMsg::ImportGraphUpdated { .. })
                | Message::Watch(WatchMsg::StructureBuilt { .. })
        )
    });
    // Nothing written is kept: the tour reads, never writes.
    app.proj.derived_dir = None;
    // Opened without its language servers set up, as the first open's
    // sheet lets it be: none is asked about, none started.
    app.proj.servers_not_now = true;
    // The API docs, as the server would have answered `BuildDocs`.
    let _ = app.apply_docs(api_docs(&root, &files));
    app.proj.docs.rev = app.proj.registry.revision();
    // The change history git would have read for the graphs' heat: none.
    let stamp = app.stamp();
    send(
        &mut app,
        Message::Graph(GraphMsg::ChurnLoaded {
            stamp,
            result: Ok(Vec::new()),
        }),
    );
    cam.shoot(
        &app,
        "project-open",
        "the project just opened and indexed (scan + SymbolIndexDone), nothing picked",
    );
    if app.proj.overview.showing {
        send(&mut app, Message::Overview(OverviewMsg::Close));
        cam.shoot(
            &app,
            "project-open-no-page",
            "the project open, its opening page put away (OverviewMsg::Close): no file open",
        );
    }

    // ---------------------------------------------------- the editor
    let rel = file_to_read(&app).expect("a file to read");
    let function = open_at_a_function(&mut app, &rel);
    let (fn_name, fn_line) = function.clone().unwrap_or_default();
    // The code view's height, raised to the window's (as a resize does).
    send(&mut app, resize.clone());
    // The call graph the margin's note draws its calls from: the open began
    // building it in the task dropped with its git read; built again and
    // landed here.
    let build = app.build_project_calls();
    drive_long(&mut app, build, |m| {
        matches!(m, Message::Graph(GraphMsg::ProjectCallsBuilt { .. }))
    });
    cam.shoot(
        &app,
        "editor",
        &format!(
            "{rel} open (EditorMsg::OpenRel), the cursor on fn {fn_name} (line {fn_line}); \
             sidebar on Files, the margin on Notes: the function's note, not explained yet"
        ),
    );
    let margin_was = app.show_right_panel;
    send(&mut app, Message::Window(WindowMsg::ToggleRightPanel));
    cam.shoot(
        &app,
        if margin_was {
            "editor-margin-hidden"
        } else {
            "editor-margin-shown"
        },
        "the margin toggled (WindowMsg::ToggleRightPanel)",
    );
    send(&mut app, Message::Window(WindowMsg::ToggleRightPanel));
    send(
        &mut app,
        Message::Window(WindowMsg::MarginTabPicked(MarginTab::Calls)),
    );
    cam.shoot(
        &app,
        "editor-margin-calls",
        "the margin on Calls (WindowMsg::MarginTabPicked), from the name-based call graph",
    );
    send(
        &mut app,
        Message::Window(WindowMsg::MarginTabPicked(MarginTab::History)),
    );
    cam.shoot(
        &app,
        "editor-margin-history",
        "the margin on History (git not run: its answer never comes)",
    );
    send(
        &mut app,
        Message::Window(WindowMsg::MarginTabPicked(MarginTab::Notes)),
    );
    send(
        &mut app,
        Message::Explain(ExplainMsg::Show(explain::Node::File(root.join(&rel)))),
    );
    cam.shoot(
        &app,
        "explain-file-unexplained",
        "the file's explanation asked for (ExplainMsg::Show of the file): none written, \
         no key (its Settings task dropped; the status line says so)",
    );
    // Back on the function's note, as the cursor has it.
    if let Some((name, _)) = &function {
        send(
            &mut app,
            Message::Explain(ExplainMsg::Show(explain::Node::Function {
                file: root.join(&rel),
                name: name.clone(),
                ordinal: 0,
            })),
        );
    }
    // What the status line said of the key is not said again over every
    // screen after.
    app.status.clear();
    if app.show_right_panel != margin_was {
        send(&mut app, Message::Window(WindowMsg::ToggleRightPanel));
    }

    // ---------------------------------------------------- the sidebar's views
    send(
        &mut app,
        Message::Window(WindowMsg::SidebarTabPicked(SidebarTab::Search)),
    );
    cam.shoot(
        &app,
        "sidebar-search-empty",
        "sidebar: Search, nothing typed",
    );
    let query = if fn_name.is_empty() {
        "fn ".to_string()
    } else {
        fn_name.clone()
    };
    send(
        &mut app,
        Message::Nav(NavMsg::SearchQueryChanged(query.clone())),
    );
    send_keeping(&mut app, Message::Nav(NavMsg::SearchSubmitted), |m| {
        matches!(m, Message::Nav(NavMsg::SearchDone { .. }))
    });
    cam.shoot(
        &app,
        "sidebar-search-results",
        &format!("sidebar: Search for \"{query}\" (NavMsg::SearchSubmitted, searched in-process)"),
    );
    for (tab, name, what) in [
        (
            SidebarTab::Outline,
            "sidebar-outline",
            "sidebar: Outline of the open file",
        ),
        (
            SidebarTab::Semantic,
            "sidebar-semantic",
            "sidebar: Semantic search (no embedding index built)",
        ),
        (SidebarTab::Notes, "sidebar-notes", "sidebar: Notes, none"),
        (
            SidebarTab::Trail,
            "sidebar-trail",
            "sidebar: Reading trail, the one file opened",
        ),
        (
            SidebarTab::Calls,
            "sidebar-calls",
            "sidebar: Call hierarchy, none traced (it needs a language server)",
        ),
        (
            SidebarTab::Flow,
            "sidebar-flow",
            "sidebar: Value flow, none traced (it needs a language server)",
        ),
        (
            SidebarTab::Imports,
            "sidebar-imports",
            "sidebar: Imports of the open file",
        ),
        (
            SidebarTab::Walk,
            "sidebar-walkthroughs",
            "sidebar: Walkthroughs, none written",
        ),
        (
            SidebarTab::Progress,
            "sidebar-progress",
            "sidebar: Progress, the open file's outline and nothing ticked",
        ),
        (
            SidebarTab::Docs,
            "sidebar-docs",
            "sidebar: Docs, the API index built as the server builds it",
        ),
    ] {
        send(&mut app, Message::Window(WindowMsg::SidebarTabPicked(tab)));
        cam.shoot(&app, name, what);
    }
    // A doc page, beside the Docs view: the first documented item of the
    // open file, else of any file.
    let documented = |f: &&clew_protocol::DocFile| f.items.iter().position(|i| !i.doc.is_empty());
    let page = app
        .proj
        .docs
        .files
        .iter()
        .filter(|f| f.rel == rel)
        .chain(app.proj.docs.files.iter())
        .find_map(|f| Some((f.rel.clone(), documented(&f)?)));
    if let Some((page_rel, item)) = page {
        send(
            &mut app,
            Message::Docs(DocsMsg::Select {
                rel: page_rel.clone(),
                item,
            }),
        );
        cam.shoot(
            &app,
            "docs-page",
            &format!("a doc page (DocsMsg::Select): {page_rel}, its first documented item"),
        );
        send(&mut app, Message::Docs(DocsMsg::ClosePage));
    }
    send(
        &mut app,
        Message::Window(WindowMsg::SidebarTabPicked(SidebarTab::History)),
    );
    cam.shoot(
        &app,
        "sidebar-history",
        "sidebar: History (git not run: its commits never come)",
    );
    send(
        &mut app,
        Message::Window(WindowMsg::SidebarTabPicked(SidebarTab::Files)),
    );

    // ---------------------------------------------------- the strip's pages
    send(&mut app, Message::Overview(OverviewMsg::Show));
    cam.shoot(
        &app,
        "page-overview",
        "Overview (OverviewMsg::Show): none written by the model",
    );
    send(&mut app, Message::Arch(ArchMsg::Show));
    cam.shoot(
        &app,
        "page-architecture",
        "Architecture (ArchMsg::Show): the whole project",
    );
    let enterable = app.proj.arch.level.as_ref().and_then(|level| {
        level
            .in_band(crate::archlevel::Band::Inside)
            .into_iter()
            .find(|&n| level.nodes[n].enter.is_some())
    });
    if let Some(n) = enterable {
        send(&mut app, Message::Arch(ArchMsg::Point(Some(n))));
        cam.shoot(
            &app,
            "page-architecture-pointed",
            "Architecture, a part picked (ArchMsg::Point): the side panel on it",
        );
        send(&mut app, Message::Arch(ArchMsg::Enter(n)));
        cam.shoot(
            &app,
            "page-architecture-inside",
            "Architecture, inside that part (ArchMsg::Enter)",
        );
        send(&mut app, Message::Arch(ArchMsg::Up(0)));
    }
    send_keeping(&mut app, Message::Overview(OverviewMsg::ShowStats), |m| {
        matches!(m, Message::Overview(OverviewMsg::StatsDone { .. }))
    });
    cam.shoot(
        &app,
        "page-code-statistics",
        "Code Statistics (OverviewMsg::ShowStats), counted",
    );
    send_keeping(&mut app, Message::Weak(WeakMsg::Show), |m| {
        matches!(m, Message::Weak(WeakMsg::Built { .. }))
    });
    cam.shoot(
        &app,
        "page-weak-spots",
        "Weak Spots (WeakMsg::Show), measured",
    );
    send(&mut app, Message::Glossary(GlossaryMsg::Open));
    cam.shoot(
        &app,
        "page-glossary",
        "Glossary (GlossaryMsg::Open, the ⋯ menu's row), from the API docs",
    );
    send(&mut app, Message::Glossary(GlossaryMsg::Close));
    for (overlay, name, what) in [
        (
            Overlay::ProjectCalls,
            "graph-calls",
            "Call Graph (GraphMsg::OpenOverlay), built from the index and laid out",
        ),
        (
            Overlay::ProjectImports,
            "graph-imports",
            "Import Graph (GraphMsg::OpenOverlay), laid out",
        ),
        (
            Overlay::ProjectTypes,
            "graph-types",
            "Type Graph (GraphMsg::OpenOverlay), from the API docs, laid out",
        ),
        (
            Overlay::ProjectMaps,
            "graph-project-graphs",
            "Project Graphs (GraphMsg::OpenOverlay), the project's maps read and laid out",
        ),
    ] {
        let task = app.update(Message::Graph(GraphMsg::OpenOverlay(overlay)));
        drive_long(&mut app, task, |m| {
            matches!(
                m,
                Message::Graph(
                    GraphMsg::ProjectCallsBuilt { .. }
                        | GraphMsg::GraphLaidOut { .. }
                        | GraphMsg::MapsBuilt { .. }
                )
            )
        });
        cam.shoot(&app, name, what);
        send(&mut app, Message::Graph(GraphMsg::CloseOverlay));
    }
    send(&mut app, Message::Ask(AskMsg::Toggle));
    cam.shoot(
        &app,
        "ask-card",
        "Ask (AskMsg::Toggle): the card in the corner, nothing asked",
    );
    send(&mut app, Message::Ask(AskMsg::Expand));
    cam.shoot(&app, "ask-expanded", "Ask, large (AskMsg::Expand)");
    send(&mut app, Message::Ask(AskMsg::Hide));

    // ---------------------------------------------------- finding
    send(&mut app, Message::Nav(NavMsg::PaletteOpened));
    cam.shoot(
        &app,
        "palette",
        "the command bar (NavMsg::PaletteOpened), nothing typed",
    );
    send(
        &mut app,
        Message::Nav(NavMsg::FinderQueryChanged("arch".into())),
    );
    cam.shoot(&app, "palette-typed", "the command bar, \"arch\" typed");
    send(&mut app, Message::Nav(NavMsg::FinderClosed));
    send(
        &mut app,
        Message::Nav(NavMsg::FinderOpened(FinderMode::Files)),
    );
    send(
        &mut app,
        Message::Nav(NavMsg::FinderQueryChanged("main".into())),
    );
    cam.shoot(
        &app,
        "finder-files",
        "Go to File (NavMsg::FinderOpened(Files)), \"main\" typed",
    );
    send(&mut app, Message::Nav(NavMsg::FinderClosed));
    send(
        &mut app,
        Message::Nav(NavMsg::FinderOpened(FinderMode::Symbols)),
    );
    send(
        &mut app,
        Message::Nav(NavMsg::FinderQueryChanged("view".into())),
    );
    cam.shoot(
        &app,
        "finder-symbols",
        "Go to Symbol (NavMsg::FinderOpened(Symbols)), \"view\" typed",
    );
    send(&mut app, Message::Nav(NavMsg::FinderClosed));
    send(&mut app, Message::Nav(NavMsg::GotoLineRequested));
    cam.shoot(&app, "goto-line", "Go to Line (NavMsg::GotoLineRequested)");
    send(&mut app, Message::Nav(NavMsg::FinderClosed));
    send(&mut app, Message::Editor(EditorMsg::FindOpened));
    send(
        &mut app,
        Message::Editor(EditorMsg::FindQueryChanged("self".into())),
    );
    cam.shoot(
        &app,
        "find-in-file",
        "Find in the file (EditorMsg::FindOpened), \"self\" typed",
    );
    send(&mut app, Message::Editor(EditorMsg::FindClosed));

    // ---------------------------------------------------- Settings
    for page in SettingsPage::ALL {
        send(&mut app, Message::Settings(SettingsMsg::OpenAt(page)));
        let name = format!("settings-{}", page.title().to_lowercase().replace(' ', "-"));
        cam.shoot(
            &app,
            &name,
            &format!("Settings → {} (SettingsMsg::OpenAt)", page.title()),
        );
    }
    send(&mut app, Message::Settings(SettingsMsg::Close));

    // ---------------------------------------------------- panels, menus, sheets
    send(&mut app, Message::Window(WindowMsg::ShowDebugPanel));
    cam.shoot(
        &app,
        "bottom-panel",
        "the bottom panel (WindowMsg::ShowDebugPanel), nothing run",
    );
    send(&mut app, Message::Window(WindowMsg::CollapseBottom));
    if fn_line > 0 {
        let y = fn_line as f32 * app.line_height();
        let pane = app.proj.active;
        send(
            &mut app,
            Message::Hover(HoverMsg::ContextMenuOpened {
                pane,
                line: fn_line - 1,
                col: 4,
                x: 240.0,
                y,
            }),
        );
        cam.shoot(
            &app,
            "code-context-menu",
            "the code's right-click menu on the function (HoverMsg::ContextMenuOpened)",
        );
        send(&mut app, Message::Hover(HoverMsg::ContextMenuClosed));
    }
    send(
        &mut app,
        Message::Project(ProjectMsg::TreeMenuFor {
            rel: rel.clone(),
            dir: false,
        }),
    );
    send(
        &mut app,
        Message::Project(ProjectMsg::TreeMenuAt { x: 160.0, y: 240.0 }),
    );
    cam.shoot(
        &app,
        "files-context-menu",
        "the Files view's right-click menu on the open file (ProjectMsg::TreeMenuFor/At)",
    );
    send(&mut app, Message::Project(ProjectMsg::TreeMenuClosed));
    // At SIZE the ⋯ menu's rows and the four ways to run stand on the
    // strip: there is no ⋯ and no Run menu to open. Both menus are drawn in
    // a window short enough to fold them in.
    let short = iced::Size {
        width: SIZE.width,
        height: 520.0,
    };
    send(&mut app, Message::Window(WindowMsg::Resized(short)));
    cam.size = short;
    assert!(!crate::ui::tools_on_strip(&app), "a ⋯ to open");
    assert!(!crate::ui::runs_on_strip(&app), "a Run menu to open");
    for (toggle, name, what) in [
        (
            WindowMsg::ToggleToolsMenu,
            "menu-more-tools",
            "the strip's ⋯ More menu (WindowMsg::ToggleToolsMenu), in a 1440×520 window: at 1440×900 its rows stand on the strip and there is no ⋯",
        ),
        (
            WindowMsg::ToggleRunMenu,
            "menu-run",
            "the strip's Run and Debug menu (WindowMsg::ToggleRunMenu), in a 1440×520 window: at 1440×900 the ways to run stand on the strip",
        ),
    ] {
        send(&mut app, Message::Window(toggle));
        cam.shoot(&app, name, what);
        app.close_menus();
    }
    send(&mut app, resize.clone());
    cam.size = SIZE;
    for (toggle, name, what) in [
        (
            WindowMsg::ToggleTargetMenu,
            "menu-reading-target",
            "the reading target menu (WindowMsg::ToggleTargetMenu)",
        ),
        (
            WindowMsg::ToggleViewMenu,
            "menu-view",
            "the file tools' View menu (WindowMsg::ToggleViewMenu)",
        ),
        (
            WindowMsg::ToggleViewsMenu,
            "menu-more-views",
            "the sidebar's More views menu (WindowMsg::ToggleViewsMenu)",
        ),
    ] {
        send(&mut app, Message::Window(toggle.clone()));
        cam.shoot(&app, name, what);
        app.close_menus();
    }
    #[cfg(not(target_os = "macos"))]
    {
        send(&mut app, Message::Window(WindowMsg::ToggleAppMenu));
        cam.shoot(
            &app,
            "menu-app",
            "the app menu, ☰ (WindowMsg::ToggleAppMenu)",
        );
        app.close_menus();
    }
    send(
        &mut app,
        Message::Fake(crate::FakeMsg::AtCaret { debug: false }),
    );
    if app.proj.fake.sheet.is_some() {
        cam.shoot(
            &app,
            "fake-run-sheet",
            "Fake Run's inputs sheet (FakeMsg::AtCaret), nothing run",
        );
        send(&mut app, Message::Fake(crate::FakeMsg::CloseSheet));
    }
    send_keeping(
        &mut app,
        Message::Project(ProjectMsg::SetupShow(SetupMode::Manage)),
        |m| matches!(m, Message::Project(ProjectMsg::SetupCounted { .. })),
    );
    cam.shoot(
        &app,
        "setup-project-sheet",
        "Set Up Project (ProjectMsg::SetupShow(Manage)), after its look at the project (no server program on the PATH it searches)",
    );
    send(&mut app, Message::Project(ProjectMsg::SetupClose));
    // Explain All with no key: what it sends instead is Settings, at the
    // key (`SettingsMsg::NeedKey`), taken from its task.
    send_keeping(
        &mut app,
        Message::Project(ProjectMsg::SetupShow(SetupMode::Explain)),
        |m| matches!(m, Message::Settings(SettingsMsg::NeedKey)),
    );
    cam.shoot(
        &app,
        "explain-all-needs-key",
        "Explain All with no key (ProjectMsg::SetupShow(Explain)): Settings at the key it needs (SettingsMsg::NeedKey)",
    );
    send(&mut app, Message::Settings(SettingsMsg::Close));
    app.status.clear();
    send_keeping(&mut app, Message::Tutorial(TutorialMsg::Start), |m| {
        matches!(m, Message::Tutorial(TutorialMsg::SampleWritten(_)))
    });
    cam.shoot(
        &app,
        "tutorial-sheet",
        "the Tutorial's sheet (TutorialMsg::Start), its sample written to the test's data folder",
    );
    send(&mut app, Message::Tutorial(TutorialMsg::PrepClose));
    send(&mut app, Message::Connect(ConnectMsg::Open));
    cam.shoot(
        &app,
        "connect-with-project",
        "Connect to a remote host (ConnectMsg::Open) over the open project",
    );
    send(&mut app, Message::Connect(ConnectMsg::Close));

    // ---------------------------------------------------- the light theme
    send(
        &mut app,
        Message::Settings(SettingsMsg::SetThemePref(ThemePref::Light)),
    );
    // The status line said the mode; the screens are compared without it.
    app.status.clear();
    cam.shoot(
        &app,
        "light-editor",
        "LIGHT (SettingsMsg::SetThemePref): the editor, as in the dark one",
    );
    send(
        &mut app,
        Message::Window(WindowMsg::SidebarTabPicked(SidebarTab::Search)),
    );
    cam.shoot(
        &app,
        "light-sidebar-search",
        "LIGHT: the sidebar on Search, the results as before",
    );
    send(
        &mut app,
        Message::Window(WindowMsg::SidebarTabPicked(SidebarTab::Files)),
    );
    send(&mut app, Message::Overview(OverviewMsg::Show));
    cam.shoot(&app, "light-overview", "LIGHT: Overview");
    send(&mut app, Message::Arch(ArchMsg::Show));
    cam.shoot(&app, "light-architecture", "LIGHT: Architecture");
    send_keeping(&mut app, Message::Overview(OverviewMsg::ShowStats), |m| {
        matches!(m, Message::Overview(OverviewMsg::StatsDone { .. }))
    });
    cam.shoot(&app, "light-code-statistics", "LIGHT: Code Statistics");
    send(&mut app, Message::Overview(OverviewMsg::Close));
    send(&mut app, Message::Nav(NavMsg::PaletteOpened));
    cam.shoot(&app, "light-palette", "LIGHT: the command bar");
    send(&mut app, Message::Nav(NavMsg::FinderClosed));
    send(
        &mut app,
        Message::Settings(SettingsMsg::OpenAt(SettingsPage::Appearance)),
    );
    cam.shoot(&app, "light-settings", "LIGHT: Settings → Appearance");
    send(&mut app, Message::Settings(SettingsMsg::Close));

    crate::app::lsp::SEARCH_PATH.with(|path| *path.borrow_mut() = None);
    eprintln!("\n{} shots in {}:", cam.taken.len(), cam.dir.display());
    for (name, what) in &cam.taken {
        eprintln!("  {name}.png: {what}");
    }
}

/// The lists that name who made a commit — the margin's History, the
/// History view, Time Travel's banner — of the project `FACES_PROBE` names
/// (read, never written to), as PNGs in `FACES_SHOT`, in both themes: with
/// initials, then with pictures. The pictures are made up here; with
/// `FACES_LIVE=1` they are GitHub's own, asked for as the app asks.
/// `FACES_FILE` names the file read. Not a test: run by hand.
#[test]
#[ignore = "needs FACES_PROBE and FACES_SHOT"]
fn by_hand_the_commit_lists_drawn_to_pictures() {
    use crate::app::faces;
    let (Some(root), Some(shots)) = (
        std::env::var_os("FACES_PROBE").map(PathBuf::from),
        std::env::var_os("FACES_SHOT").map(PathBuf::from),
    ) else {
        eprintln!("skipped: FACES_PROBE or FACES_SHOT is not set");
        return;
    };
    let root = root.canonicalize().expect("FACES_PROBE is a folder");
    let _no_keys = EnvVars::new()
        .remove("ANTHROPIC_API_KEY")
        .remove("OPENAI_API_KEY")
        .remove("DEEPSEEK_API_KEY");
    let mut cam = Camera::new(shots);
    let resize = Message::Window(WindowMsg::Resized(SIZE));
    let mut app = blank_app();
    send(&mut app, resize.clone());
    scan_synchronously(&mut app, root.clone());
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let files = app.proj.project.as_ref().unwrap().files.clone();
    let indexed = app.update(Message::Watch(WatchMsg::SymbolIndexDone {
        stamp: app.stamp(),
        indexed: index::build_indexed(&root, files),
    }));
    drive_long(&mut app, indexed, |m| {
        matches!(m, Message::Watch(WatchMsg::StructureBuilt { .. }))
    });
    app.proj.derived_dir = None;
    app.proj.servers_not_now = true;
    if app.proj.overview.showing {
        send(&mut app, Message::Overview(OverviewMsg::Close));
    }
    let rel = std::env::var("FACES_FILE")
        .ok()
        .or_else(|| file_to_read(&app))
        .expect("a file to read");
    open_at_a_function(&mut app, &rel);
    send(&mut app, resize.clone());
    if !app.show_right_panel {
        send(&mut app, Message::Window(WindowMsg::ToggleRightPanel));
    }
    // Git run for both lists, and what its answers send in turn: the
    // repository's origin read. No host is asked (a test build asks none).
    let lists = |m: &Message| {
        matches!(
            m,
            Message::History(_) | Message::TimeTravel(TimeTravelMsg::MarginHistory { .. })
        )
    };
    let task = app.update(Message::Window(WindowMsg::MarginTabPicked(
        MarginTab::History,
    )));
    drive_long(&mut app, task, lists);
    let task = app.update(Message::Window(WindowMsg::SidebarTabPicked(
        SidebarTab::History,
    )));
    drive_long(&mut app, task, lists);
    let commits: Vec<(String, String)> = app
        .proj
        .git_log
        .commits
        .iter()
        .map(|c| (c.author.clone(), c.sha.clone()))
        .collect();
    assert!(!commits.is_empty(), "no commit was read");
    let both = |cam: &mut Camera, app: &App, name: &str, what: &str| {
        for light in [false, true] {
            crate::theme::set_light(light);
            let theme = if light { "light" } else { "dark" };
            cam.shoot(app, &format!("{name}-{theme}"), what);
        }
        crate::theme::set_light(false);
    };
    both(
        &mut cam,
        &app,
        "initials",
        "the margin's History and the History view, no picture come: initials",
    );

    // Each author once, with the newest of their commits listed.
    let mut authors: Vec<(String, String)> = Vec::new();
    for (author, sha) in commits.iter() {
        if !authors.iter().any(|(known, _)| known == author) {
            authors.push((author.clone(), sha.clone()));
        }
    }
    if std::env::var_os("FACES_LIVE").is_some() {
        let origin = clew_core::git::origin_url(&root)
            .expect("git answers")
            .expect("an origin");
        let home = faces::home_of(&origin).expect("an origin on GitHub");
        authors.truncate(40);
        let looked = faces::look_with(&home, &authors, true, &mut faces::ask_github);
        eprintln!(
            "asked GitHub about {} authors: {:?}",
            authors.len(),
            looked.verdict
        );
        for (author, answer) in looked.answers {
            let said = match &answer {
                faces::Answer::At(_) => "a picture",
                faces::Answer::Nobody => "no one known",
                faces::Answer::Unknown => "commit not there",
                faces::Answer::Unanswered => "not answered",
            };
            eprintln!("  {author}: {said}");
            if let faces::Answer::At(address) = answer {
                match faces::get_picture(&address) {
                    Ok(bytes) => {
                        eprintln!("    {} bytes", bytes.len());
                        match faces::picture_of(&bytes) {
                            Some(picture) => app.proj.faces.show(&author, picture),
                            None => eprintln!("    no picture"),
                        }
                    }
                    Err(e) => eprintln!("    not downloaded: {e}"),
                }
            }
        }
    } else {
        // A made-up picture for three authors in four: a head and
        // shoulders on a colour of its own.
        const GROUNDS: [[u8; 3]; 5] = [
            [214, 122, 82],
            [92, 142, 214],
            [108, 176, 128],
            [176, 120, 196],
            [245, 245, 245],
        ];
        for (n, (author, _)) in authors.iter().enumerate() {
            if n % 4 == 3 {
                continue;
            }
            let ground = GROUNDS[n % GROUNDS.len()];
            let drawn = image::RgbaImage::from_fn(64, 64, |x, y| {
                let (x, y) = (x as i32, y as i32);
                let head = (x - 32).pow(2) + (y - 24).pow(2) < 12 * 12;
                let shoulders = (x - 32).pow(2) + (y - 66).pow(2) < 26 * 26;
                let rgb = if head || shoulders {
                    [ground[0] / 3, ground[1] / 3, ground[2] / 3]
                } else {
                    ground
                };
                image::Rgba([rgb[0], rgb[1], rgb[2], 255])
            });
            let mut png = Vec::new();
            drawn
                .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
                .unwrap();
            app.proj
                .faces
                .show(author, faces::picture_of(&png).expect("a picture"));
        }
    }
    both(
        &mut cam,
        &app,
        "pictures",
        "the same, pictures come for most authors",
    );

    // Time Travel at the file's newest commit: its banner.
    let task = app.update(Message::TimeTravel(TimeTravelMsg::Start { symbol: false }));
    drive_long(&mut app, task, |m| {
        matches!(m, Message::TimeTravel(_) | Message::History(_))
    });
    if app.proj.time_travel.is_some() {
        both(
            &mut cam,
            &app,
            "time-travel",
            "Time Travel (TimeTravelMsg::Start): the commit's banner over its code",
        );
    } else {
        eprintln!("Time Travel did not start: {}", app.status);
    }

    eprintln!("\n{} shots in {}:", cam.taken.len(), cam.dir.display());
    for (name, what) in &cam.taken {
        eprintln!("  {name}.png: {what}");
    }
}

/// `name` drawn in the dark theme and in the light one.
fn in_both_themes(cam: &mut Camera, app: &App, name: &str, what: &str) {
    for light in [false, true] {
        crate::theme::set_light(light);
        let theme = if light { "light" } else { "dark" };
        cam.shoot(app, &format!("{name}-{theme}"), what);
    }
    crate::theme::set_light(false);
}

/// The welcome screen with folders opened before, Code Statistics (wide
/// and narrow), the Search view's results, the Docs list, the margin's
/// Calls tab and the Ask card's questions to try — of the project
/// `LOOK_PROBE` names (read, never written to), as PNGs in `LOOK_SHOT`, in
/// both themes. `LOOK_WORD` is what is searched for ("main" when not set);
/// `LOOK_FILE` the file opened at its first function (the tour's choice
/// when not set); `LOOK_RECENT` the folders offered again, `:` between
/// them (the project and the folders beside it when not set). No model is
/// asked and no program run. Not a test: run by hand.
#[test]
#[ignore = "needs LOOK_PROBE and LOOK_SHOT"]
fn by_hand_welcome_statistics_and_search_drawn_to_pictures() {
    let (Some(root), Some(shots)) = (
        std::env::var_os("LOOK_PROBE").map(PathBuf::from),
        std::env::var_os("LOOK_SHOT").map(PathBuf::from),
    ) else {
        eprintln!("skipped: LOOK_PROBE or LOOK_SHOT is not set");
        return;
    };
    let root = root.canonicalize().expect("LOOK_PROBE is a folder");
    let _no_keys = EnvVars::new()
        .remove("ANTHROPIC_API_KEY")
        .remove("OPENAI_API_KEY")
        .remove("DEEPSEEK_API_KEY");
    let mut cam = Camera::new(shots);
    let resize = Message::Window(WindowMsg::Resized(SIZE));

    // ------------------------------------------------- the welcome screen
    let mut app = blank_app();
    send(&mut app, resize.clone());
    app.recent_folders = match std::env::var("LOOK_RECENT") {
        Ok(named) => named.split(':').map(PathBuf::from).collect(),
        Err(_) => {
            let mut beside: Vec<PathBuf> = root
                .parent()
                .and_then(|parent| std::fs::read_dir(parent).ok())
                .into_iter()
                .flatten()
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path.is_dir() && *path != root)
                .collect();
            beside.sort();
            std::iter::once(root.clone())
                .chain(beside)
                .take(crate::app::recent::KEPT)
                .collect()
        }
    };
    in_both_themes(
        &mut cam,
        &app,
        "welcome-recent",
        "the welcome screen, folders opened before under its buttons",
    );
    app.recent_folders.truncate(1);
    cam.shoot(&app, "welcome-one-recent", "the same, one folder");
    app.recent_folders.clear();
    cam.shoot(&app, "welcome-no-recent", "the same, none");

    // ------------------------------------------------- the project open
    scan_synchronously(&mut app, root.clone());
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let files = app.proj.project.as_ref().unwrap().files.clone();
    let indexed = app.update(Message::Watch(WatchMsg::SymbolIndexDone {
        stamp: app.stamp(),
        indexed: index::build_indexed(&root, files),
    }));
    drive_long(&mut app, indexed, |m| {
        matches!(m, Message::Watch(WatchMsg::StructureBuilt { .. }))
    });
    app.proj.derived_dir = None;
    app.proj.servers_not_now = true;
    if app.proj.overview.showing {
        send(&mut app, Message::Overview(OverviewMsg::Close));
    }
    // The API docs, as the server would have answered `BuildDocs`.
    let files = app.proj.project.as_ref().unwrap().files.clone();
    let _ = app.apply_docs(api_docs(&root, &files));
    app.proj.docs.rev = app.proj.registry.revision();
    let rel = std::env::var("LOOK_FILE")
        .ok()
        .or_else(|| file_to_read(&app));
    if let Some(rel) = rel {
        open_at_a_function(&mut app, &rel);
    }
    send(&mut app, resize.clone());
    // The call graph the margin's Calls tab reads.
    let build = app.build_project_calls();
    drive_long(&mut app, build, |m| {
        matches!(m, Message::Graph(GraphMsg::ProjectCallsBuilt { .. }))
    });
    app.status.clear();

    // ------------------------------------------------- Code Statistics
    send_keeping(&mut app, Message::Overview(OverviewMsg::ShowStats), |m| {
        matches!(m, Message::Overview(OverviewMsg::StatsDone { .. }))
    });
    app.status.clear();
    in_both_themes(
        &mut cam,
        &app,
        "code-statistics",
        "Code Statistics (OverviewMsg::ShowStats), counted",
    );
    let narrow = iced::Size {
        width: 860.0,
        height: 900.0,
    };
    send(&mut app, Message::Window(WindowMsg::Resized(narrow)));
    cam.size = narrow;
    in_both_themes(
        &mut cam,
        &app,
        "code-statistics-narrow",
        "the same, in a window 860 wide",
    );
    cam.size = SIZE;
    send(&mut app, resize.clone());
    send(&mut app, Message::Overview(OverviewMsg::Close));

    // ------------------------------------------------- the Search view
    send(
        &mut app,
        Message::Window(WindowMsg::SidebarTabPicked(SidebarTab::Search)),
    );
    let word = std::env::var("LOOK_WORD").unwrap_or_else(|_| "main".to_string());
    send(
        &mut app,
        Message::Nav(NavMsg::SearchQueryChanged(word.clone())),
    );
    send_keeping(&mut app, Message::Nav(NavMsg::SearchSubmitted), |m| {
        matches!(m, Message::Nav(NavMsg::SearchDone { .. }))
    });
    app.status.clear();
    in_both_themes(
        &mut cam,
        &app,
        "search-results",
        &format!("sidebar: Search for \"{word}\" (NavMsg::SearchSubmitted)"),
    );

    // ------------------------------------------------- the Docs list
    send(
        &mut app,
        Message::Window(WindowMsg::SidebarTabPicked(SidebarTab::Docs)),
    );
    // Its Rust files opened, as a press on each opens it (those with
    // nothing public are not listed, opened or not).
    let rust: Vec<String> = app
        .proj
        .docs
        .files
        .iter()
        .filter(|file| file.rel.ends_with(".rs"))
        .map(|file| file.rel.clone())
        .collect();
    for rel in rust {
        send(&mut app, Message::Docs(DocsMsg::ToggleFile(rel)));
    }
    in_both_themes(
        &mut cam,
        &app,
        "docs-list",
        "sidebar: Docs, by file, its Rust files opened",
    );
    send(&mut app, Message::Docs(DocsMsg::ToggleGrouping));
    cam.shoot(&app, "docs-list-modules", "the same, by module");
    send(&mut app, Message::Docs(DocsMsg::ToggleGrouping));

    // ------------------------------------------------- the margin's Calls
    send(
        &mut app,
        Message::Window(WindowMsg::SidebarTabPicked(SidebarTab::Files)),
    );
    if !app.show_right_panel {
        send(&mut app, Message::Window(WindowMsg::ToggleRightPanel));
    }
    send(
        &mut app,
        Message::Window(WindowMsg::MarginTabPicked(MarginTab::Calls)),
    );
    in_both_themes(
        &mut cam,
        &app,
        "margin-calls",
        "the margin on Calls (WindowMsg::MarginTabPicked), from the name-based call graph",
    );

    // ------------------------------------------------- Ask's questions
    send(&mut app, Message::Ask(AskMsg::Toggle));
    in_both_themes(
        &mut cam,
        &app,
        "ask-card",
        "Ask (AskMsg::Toggle): the card in the corner, its questions to try",
    );
    send(&mut app, Message::Ask(AskMsg::Expand));
    cam.shoot(&app, "ask-large", "Ask, large (AskMsg::Expand)");
    send(&mut app, Message::Ask(AskMsg::Hide));

    eprintln!("\n{} shots in {}:", cam.taken.len(), cam.dir.display());
    for (name, what) in &cam.taken {
        eprintln!("  {name}.png: {what}");
    }
}

/// The Weak Spots page, the Glossary, Go to Symbol, and a file's parts by
/// kind in the sidebar (the Outline, Progress, the Docs list) beside an
/// item's Docs page — of the project `MARKS_PROBE` names (read, never
/// written to), as PNGs in `MARKS_SHOT`, in both themes. `MARKS_WORD` is
/// what Go to Symbol is asked for ("new" when not set), `MARKS_FILE` the
/// file opened. No model is asked and no program run. Not a test: run by
/// hand.
#[test]
#[ignore = "needs MARKS_PROBE and MARKS_SHOT"]
fn by_hand_weak_spots_glossary_and_symbols_drawn_to_pictures() {
    let (Some(root), Some(shots)) = (
        std::env::var_os("MARKS_PROBE").map(PathBuf::from),
        std::env::var_os("MARKS_SHOT").map(PathBuf::from),
    ) else {
        eprintln!("skipped: MARKS_PROBE or MARKS_SHOT is not set");
        return;
    };
    let root = root.canonicalize().expect("MARKS_PROBE is a folder");
    let _no_keys = EnvVars::new()
        .remove("ANTHROPIC_API_KEY")
        .remove("OPENAI_API_KEY")
        .remove("DEEPSEEK_API_KEY");
    let mut cam = Camera::new(shots);
    let mut app = blank_app();
    send(&mut app, Message::Window(WindowMsg::Resized(SIZE)));
    scan_synchronously(&mut app, root);
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let files = app.proj.project.as_ref().unwrap().files.clone();
    let indexed = app.update(Message::Watch(WatchMsg::SymbolIndexDone {
        stamp: app.stamp(),
        indexed: index::build_indexed(&root, files.clone()),
    }));
    drive_long(&mut app, indexed, |m| {
        matches!(m, Message::Watch(WatchMsg::StructureBuilt { .. }))
    });
    app.proj.derived_dir = None;
    app.proj.servers_not_now = true;
    if app.proj.overview.showing {
        send(&mut app, Message::Overview(OverviewMsg::Close));
    }
    // The API docs, as the server would have answered `BuildDocs`: what
    // the Glossary is made of.
    let _ = app.apply_docs(api_docs(&root, &files));
    app.proj.docs.rev = app.proj.registry.revision();
    let rel = std::env::var("MARKS_FILE")
        .ok()
        .or_else(|| file_to_read(&app));
    if let Some(rel) = &rel {
        open_at_a_function(&mut app, rel);
    }
    app.status.clear();

    send_keeping(&mut app, Message::Weak(WeakMsg::Show), |m| {
        matches!(m, Message::Weak(WeakMsg::Built { .. }))
    });
    app.status.clear();
    in_both_themes(&mut cam, &app, "weak-spots", "Weak Spots, measured");
    send(&mut app, Message::Weak(WeakMsg::Close));

    send(&mut app, Message::Glossary(GlossaryMsg::Open));
    in_both_themes(
        &mut cam,
        &app,
        "glossary",
        "the Glossary, from the API docs",
    );
    send(&mut app, Message::Glossary(GlossaryMsg::Close));

    let word = std::env::var("MARKS_WORD").unwrap_or_else(|_| "new".into());
    send(
        &mut app,
        Message::Nav(NavMsg::FinderOpened(FinderMode::Symbols)),
    );
    send(
        &mut app,
        Message::Nav(NavMsg::FinderQueryChanged(word.clone())),
    );
    in_both_themes(
        &mut cam,
        &app,
        "go-to-symbol",
        &format!("Go to Symbol, {word:?} typed"),
    );
    send(&mut app, Message::Nav(NavMsg::FinderClosed));

    // The open file's parts by kind, in the sidebar.
    for (tab, name, what) in [
        (
            SidebarTab::Outline,
            "outline",
            "sidebar: the Outline of the open file",
        ),
        (
            SidebarTab::Progress,
            "progress",
            "sidebar: Progress, the open file's parts",
        ),
    ] {
        send(&mut app, Message::Window(WindowMsg::SidebarTabPicked(tab)));
        in_both_themes(&mut cam, &app, name, what);
    }
    // The Docs list with the file's items shown, and the page of the
    // first of them that is documented.
    send(
        &mut app,
        Message::Window(WindowMsg::SidebarTabPicked(SidebarTab::Docs)),
    );
    if let Some(rel) = &rel {
        send(&mut app, Message::Docs(DocsMsg::ToggleFile(rel.clone())));
        let files = &app.proj.docs.files;
        let item = files
            .iter()
            .find(|f| &f.rel == rel)
            .and_then(|f| f.items.iter().position(|i| !i.doc.is_empty()));
        if let Some(item) = item {
            send(
                &mut app,
                Message::Docs(DocsMsg::Select {
                    rel: rel.clone(),
                    item,
                }),
            );
        }
    }
    // (Every symbol named as Go to Symbol was asked, so that the list
    // has items in view whichever file is open.)
    send(&mut app, Message::Docs(DocsMsg::ToggleShowAll));
    send(
        &mut app,
        Message::Docs(DocsMsg::FilterChanged(word.clone())),
    );
    in_both_themes(
        &mut cam,
        &app,
        "docs",
        "sidebar: Docs, the items found; an item's page beside it",
    );

    eprintln!("\n{} shots in {}:", cam.taken.len(), cam.dir.display());
    for (name, what) in &cam.taken {
        eprintln!("  {name}.png: {what}");
    }
}
