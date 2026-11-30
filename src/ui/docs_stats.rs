//! Docs tab/page, overview home, stats page, and pane_area.

use super::*;
// Explicit macro imports shadow the glob from `super`, disambiguating
// iced's column!/row! from the prelude macros of the same name.
use iced::widget::{column, row};

pub(crate) fn group_header(rel: &str) -> Element<'_, Message> {
    // The file tree's own mark for the file.
    let name = rel.rsplit_once('/').map_or(rel, |(_, name)| name);
    container(
        row![
            super::file_icon::file_icon(name, 12.0, theme::dim()),
            // In the order it is spelled (`highlight::in_order`).
            text(crate::highlight::in_order(rel))
                .size(ts::SMALL)
                .color(theme::fg_muted())
                .wrapping(Wrapping::None),
        ]
        .spacing(5)
        .align_y(iced::Center),
    )
    .padding(Padding {
        top: 8.0,
        right: 6.0,
        bottom: 2.0,
        left: 8.0,
    })
    .into()
}

// ---------------------------------------------------------------- code panes

/// What the pane area shows in place of the code panes. [`pane_cover`] picks
/// it, and both [`pane_area`] (to draw it) and [`time_travel_on_screen`] (a
/// session under it is not on screen) go through that choice.
pub(crate) enum PaneCover<'a> {
    /// The project is being scanned.
    Scanning,
    /// No project is open.
    Welcome,
    /// A documentation page.
    Docs(&'a crate::DocPage),
    /// The project overview.
    Overview,
    /// The code statistics.
    Stats,
    /// The weak spots.
    WeakSpots,
    /// The project glossary.
    Glossary,
    /// The page a plugin's command showed.
    Plugin(&'a crate::app::plugins::PluginPage),
}

impl PaneCover<'_> {
    /// A page the reader opened over the code — one × (or Esc) puts away —
    /// rather than the window having nothing else to show.
    pub(crate) fn is_page(&self) -> bool {
        !matches!(self, PaneCover::Scanning | PaneCover::Welcome)
    }
}

/// A page with nothing to head it yet (a step to take, work under way),
/// its words in the middle and the × that puts it away where a headed page
/// has it.
fn closable_center<'a>(
    content: impl Into<Element<'a, Message>>,
    close: Message,
) -> Element<'a, Message> {
    container(column![
        row![space().width(Fill), super::chrome::close_button(close)],
        center(content),
    ])
    .width(Fill)
    .height(Fill)
    .padding([20, 28])
    .into()
}

/// What covers the code panes right now, if anything (see [`PaneCover`]).
pub(crate) fn pane_cover(app: &App) -> Option<PaneCover<'_>> {
    Some(if app.scanning {
        PaneCover::Scanning
    } else if app.proj.project.is_none() {
        PaneCover::Welcome
    } else if let Some(page) = &app.proj.docs.page {
        PaneCover::Docs(page)
    } else if app.proj.overview.showing {
        PaneCover::Overview
    } else if app.proj.stats.showing {
        PaneCover::Stats
    } else if app.proj.weak.showing {
        PaneCover::WeakSpots
    } else if app.proj.glossary.showing {
        PaneCover::Glossary
    } else if let Some(page) = &app.proj.plugin_page {
        PaneCover::Plugin(page)
    } else {
        return None;
    })
}

pub(crate) fn pane_area(app: &App) -> Element<'_, Message> {
    if let Some(cover) = pane_cover(app) {
        let page = match cover {
            PaneCover::Scanning => empty_state(Glyph::Search, tr!("Scanning project…"), "", None),
            PaneCover::Welcome => welcome(app),
            PaneCover::Docs(page) => docs_page(page),
            PaneCover::Overview => overview_home(app),
            PaneCover::Stats => stats_home(app),
            PaneCover::WeakSpots => super::weakspots::weak_home(app),
            PaneCover::Glossary => glossary_home(app),
            PaneCover::Plugin(page) => {
                let running = app.plugin_run().is_some();
                let its_own = running
                    && page.again.is_some()
                    && app.plugins.running_again.as_ref() == page.again.as_ref();
                super::plugins::plugin_page(page, running, its_own)
            }
        };
        // Voice's pill floats over a page's foot at its right while it
        // shows: the page ends above it, so no row is under it, scrolled
        // to its end or not — room only after the last row, the rows on
        // their way there were (a file's language in the statistics, a
        // term's meaning in the glossary). The same column either way, its
        // foot empty while the pill is not there: as one thing or the
        // other, the page's scroll was a new widget's as it came and went.
        let foot: Element<'_, Message> = if cover.is_page() && super::askfloat::pill_over_page(app)
        {
            super::askfloat::pill_foot()
        } else {
            space().height(0).into()
        };
        return editor_shell(column![page, foot].into());
    }
    // Always two slots, so toggling the split never moves pane 0's subtree
    // (and with it the state of its code view) to another place in the tree.
    let second = if app.proj.split {
        pane_view(app, 1)
    } else {
        slot()
    };
    row![pane_view(app, 0), second]
        .spacing(if app.proj.split { 1 } else { 0 })
        .into()
}

/// Map a file rel to a module/package label for the "Modules" grouping — a
/// display heuristic per language (Rust `src/lsp/client.rs` -> `lsp::client`,
/// Python `foo/bar.py` -> `foo.bar`, Go by directory/package, etc.). Files that
/// map to the same label are merged into one module group.
pub(crate) fn module_label(rel: &str) -> String {
    let lang = match rel.rsplit('.').next() {
        Some("rs") => "rust",
        Some("py") => "python",
        Some("go") => "go",
        Some("ts") | Some("tsx") => "ts",
        Some("js") | Some("jsx") => "js",
        Some("dart") => "dart",
        Some("lean") => "lean",
        Some("java") => "java",
        Some("cs") => "csharp",
        Some("hs") => "haskell",
        Some("erl") | Some("hrl") => "erlang",
        Some("kt") | Some("kts") => "kotlin",
        Some("scala") | Some("sc") => "scala",
        Some("ex") | Some("exs") => "elixir",
        _ => "",
    };
    let no_ext = rel.rsplit_once('.').map(|(a, _)| a).unwrap_or(rel);
    let mut segs: Vec<&str> = no_ext.split('/').filter(|s| !s.is_empty()).collect();
    // Drop a conventional source root — Maven's and Gradle's
    // `src/main/java` whole, and Kotlin's and Scala's beside it.
    if matches!(lang, "java" | "kotlin" | "scala")
        && segs.len() > 3
        && segs[..2] == ["src", "main"]
        && matches!(segs[2], "java" | "kotlin" | "scala")
    {
        segs.drain(..3);
    } else if segs.len() > 1 && matches!(segs.first().copied(), Some("src") | Some("lib")) {
        segs.remove(0);
    }
    // An Erlang module is its file, whatever the folder.
    if lang == "erlang" {
        return segs
            .last()
            .map(|s| s.to_string())
            .unwrap_or_else(|| tr_noop!("(root)").into());
    }
    // A file that names its parent module collapses to the directory.
    let is_dir_file = (lang == "rust"
        && matches!(
            segs.last().copied(),
            Some("mod") | Some("lib") | Some("main")
        ))
        || (lang == "python" && segs.last().copied() == Some("__init__"))
        || (matches!(lang, "ts" | "js") && segs.last().copied() == Some("index"));
    if is_dir_file {
        segs.pop();
    }
    // Go's unit is the package = the directory.
    if lang == "go" && !segs.is_empty() {
        segs.pop();
    }
    if segs.is_empty() {
        return tr_noop!("(root)").to_string();
    }
    let sep = match lang {
        "rust" => "::",
        "python" | "lean" | "java" | "csharp" | "haskell" => ".",
        _ => "/",
    };
    segs.join(sep)
}

/// Short badge for a symbol kind, shown before the name in the Docs tree/page.
pub(crate) fn kind_badge(kind: &str) -> &str {
    match kind {
        "function" | "fn" | "func" => "fn",
        "method" => "fn",
        "struct" => "struct",
        "enum" => "enum",
        "trait" | "interface" => "trait",
        "class" => "class",
        "constant" | "const" => "const",
        "variable" | "var" => "var",
        "theorem" => "thm",
        "example" => "ex",
        "instance" => "inst",
        "inductive" => "ind",
        "module" | "mod" | "namespace" => "mod",
        "type" | "typealias" | "type_alias" | clew_core::apidoc::ASSOCIATED_TYPE => "type",
        "impl" => "impl",
        "property" | "prop" => "prop",
        "field" => "field",
        "static" => "static",
        "variant" => "variant",
        clew_core::rustapi::REEXPORT => "use",
        _ => kind,
    }
}

/// Why this window cannot build the project's docs, when it cannot: it is
/// working without its clew-server (the binary is missing, or the link gave
/// up), which is what reads the project for doc comments.
fn docs_unbuildable(app: &App) -> Option<&str> {
    app.handshake_failure.as_deref()
}

/// The DOCS sidebar tab: a filterable tree of files → public API items. Clicking
/// an item opens its doc page in the main pane.
pub(crate) fn docs_tab(app: &App) -> Element<'_, Message> {
    super::heard::list();
    if app.proj.docs.files.is_empty() {
        return if app.docs_loading() {
            empty_state(Glyph::Sparkle, tr!("Building docs…"), "", None)
        } else if let Some(why) = docs_unbuildable(app) {
            // Without its clew-server the window cannot read the project for
            // doc comments: "No documentation" and a Look again that did
            // nothing read as a documented project with no docs.
            empty_state(Glyph::Note, tr!("API docs need clew-server"), why, None)
        } else if app.proj.docs.generation > 0 {
            empty_state(
                Glyph::Note,
                tr!("Nothing documented"),
                tr!("No doc comments were found in this project's code."),
                Some((tr!("Scan again"), Message::Docs(DocsMsg::Refresh))),
            )
        } else {
            // Nothing was built to build again: the project is read for its
            // doc comments once more.
            empty_state(
                Glyph::Note,
                tr!("No documentation"),
                "",
                Some((tr!("Scan again"), Message::Docs(DocsMsg::Refresh))),
            )
        };
    }

    // Toolbar: a filter on top — the Files view's, as it looks there —
    // then the grouping / visibility / rebuild controls.
    let filter = super::sidebar::filter_field(
        tr!("Filter docs…"),
        &app.proj.docs.filter,
        None,
        |v| Message::Docs(DocsMsg::FilterChanged(v)),
        None,
        Message::Docs(DocsMsg::FilterChanged(String::new())),
        None,
    );
    // Each a pair whose chosen half is raised (a chip that said what was
    // on, "Files" or "Public", and flipped when pressed read as two tabs
    // with neither picked); the two share the row, each across its half.
    let pair = |a: (&'static str, bool), b: (&'static str, bool), flip: Message| {
        super::form::segmented_across([
            (a.0.to_string(), a.1, flip.clone()),
            (b.0.to_string(), b.1, flip),
        ])
    };
    let by_module = app.docs_view.by_module;
    let show_all = app.docs_view.show_all;
    let group = pair(
        (tr!("Files"), !by_module),
        (tr!("Modules"), by_module),
        Message::Docs(DocsMsg::ToggleGrouping),
    );
    let visible = pair(
        (tr!("Public"), !show_all),
        (tr!("All"), show_all),
        Message::Docs(DocsMsg::ToggleShowAll),
    );
    let refresh = super::toolbar::icon_action(
        Glyph::Refresh,
        tr!("Rebuild"),
        Some(Message::Docs(DocsMsg::Refresh)),
    );
    let controls = row![group, visible, refresh]
        .spacing(6)
        .align_y(iced::Center)
        .padding(Padding {
            top: 0.0,
            right: 6.0,
            bottom: 0.0,
            left: 10.0,
        });
    let toolbar = column![filter, controls];

    let query = app.proj.docs.filter.trim().to_lowercase();
    let selected_line = app.proj.docs.page.as_ref().and_then(|p| {
        p.entries.first().map(|e| {
            (
                p.rel.as_str(),
                e.line,
                e.name.as_str(),
                e.signature.as_str(),
            )
        })
    });

    // Grouping walks every documented item, so it is memoized per installed
    // index and view options (`ui::ViewMemo`) rather than redone per repaint.
    let key = DocsKey {
        generation: app.proj.docs.generation,
        by_module: app.docs_view.by_module,
        show_all: app.docs_view.show_all,
        query: query.clone(),
    };
    let groups = app.proj.view_memo.docs_groups.get_or(key, || {
        docs_groups(
            &app.proj.docs.files,
            app.docs_view.by_module,
            app.docs_view.show_all,
            &query,
        )
    });

    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    for group in groups.iter() {
        let items = group.items.iter().filter_map(|&(fi, ii)| {
            let file = app.proj.docs.files.get(fi)?;
            Some((file.rel.as_str(), ii, file.items.get(ii)?))
        });
        let label = group.label.clone();
        let expanded = !query.is_empty() || app.proj.docs.expanded.contains(&label);
        let arrow = if expanded {
            Glyph::ChevronDown
        } else {
            Glyph::ChevronRight
        };
        rows.push(
            button(
                row![
                    container(glyph::icon(arrow, theme::dim(), 10.0)).width(10),
                    // The module of files at the root is named in the
                    // reader's language; every other label is code's.
                    text(if label == tr_noop!("(root)") {
                        tr!("(root)").to_string()
                    } else {
                        label.clone()
                    })
                    .size(ts::BODY)
                    .color(theme::fg_muted())
                    .wrapping(Wrapping::None),
                ]
                .spacing(4)
                .align_y(iced::Center),
            )
            .style(theme::list_row(false))
            .width(Fill)
            .padding([3, 8])
            .on_press(super::heard::row(
                || label.clone(),
                Message::Docs(DocsMsg::ToggleFile(label.clone())),
            ))
            .into(),
        );
        if expanded {
            for (rel, ii, item) in items {
                let is_sel = selected_line
                    == Some((rel, item.line, item.name.as_str(), item.signature.as_str()));
                rows.push(
                    button(
                        row![
                            space().width(14),
                            text(kind_badge(&item.kind))
                                .size(ts::CAPTION)
                                .color(theme::accent())
                                .font(crate::fonts::CODE)
                                .width(42),
                            text(item.name.clone())
                                .size(ts::BASE)
                                .wrapping(Wrapping::None),
                        ]
                        .spacing(4)
                        .align_y(iced::Center),
                    )
                    .style(theme::list_row(is_sel))
                    .width(Fill)
                    .padding([3, 8])
                    .on_press(super::heard::row(
                        || item.name.clone(),
                        Message::Docs(DocsMsg::Select {
                            rel: rel.to_string(),
                            item: ii,
                        }),
                    ))
                    .into(),
                );
            }
        }
    }

    column![
        container(toolbar).padding(Padding {
            top: 6.0,
            right: 0.0,
            bottom: 6.0,
            left: 0.0,
        }),
        scrollable(Column::with_children(rows).width(Fill))
            .direction(thin_scroll())
            .style(theme::overlay_scrollbar)
            .height(Fill),
    ]
    .into()
}

/// Group the documented items that pass the filters, by file or by module, in
/// label order. Each group lists its items as `(file index, item index)` into
/// `files`, so selection keeps working across merged files. `query` is the
/// trimmed, lowercased filter; it matches a symbol's name OR its file path /
/// module label, so a path fragment like "http.dart" finds that file's
/// symbols. Merged module groups are sorted by item name.
pub(crate) fn docs_groups(
    files: &[clew_protocol::DocFile],
    by_module: bool,
    show_all: bool,
    query: &str,
) -> Vec<DocsGroup> {
    let mut groups: std::collections::BTreeMap<String, Vec<(usize, usize)>> =
        std::collections::BTreeMap::new();
    for (fi, file) in files.iter().enumerate() {
        let label = if by_module {
            module_label(&file.rel)
        } else {
            file.rel.clone()
        };
        let path_matches = query.is_empty()
            || file.rel.to_lowercase().contains(query)
            || label.to_lowercase().contains(query);
        let mut visible: Vec<(usize, usize)> = file
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| show_all || item.public)
            .filter(|(_, item)| path_matches || item.name.to_lowercase().contains(query))
            .map(|(ii, _)| (fi, ii))
            .collect();
        if !visible.is_empty() {
            groups.entry(label).or_default().append(&mut visible);
        }
    }
    groups
        .into_iter()
        .map(|(label, mut items)| {
            // Merged module groups read better alphabetically.
            if by_module {
                items.sort_by(|a, b| files[a.0].items[a.1].name.cmp(&files[b.0].items[b.1].name));
            }
            DocsGroup { label, items }
        })
        .collect()
}

/// The main-pane doc page: the selected item followed by its members, each with
/// signature and rendered doc comment (like a rustdoc type page).
pub(crate) fn docs_page<'a>(page: &'a crate::DocPage) -> Element<'a, Message> {
    let top_line = page.entries.first().map(|e| e.line);
    let header = row![
        text(page.rel.clone())
            .size(ts::BODY)
            .color(theme::dim())
            .wrapping(Wrapping::None),
        space().width(Fill),
        button(text(tr!("View source")).size(ts::BODY))
            .style(theme::toolbar_button)
            .padding([3, 12])
            .on_press(super::heard::said(
                tr!("View source"),
                Message::Editor(EditorMsg::OpenRel {
                    rel: page.rel.clone(),
                    line: top_line,
                })
            )),
        super::chrome::close_button(Message::Docs(DocsMsg::ClosePage)),
    ]
    .spacing(8)
    .align_y(iced::Center);

    let mut blocks: Vec<Element<'a, Message>> = Vec::new();
    for (idx, e) in page.entries.iter().enumerate() {
        let title_size = if idx == 0 { ts::DISPLAY } else { ts::SUBTITLE };
        let title = row![
            text(kind_badge(&e.kind))
                .size(ts::SMALL)
                .color(theme::accent())
                .font(crate::fonts::CODE),
            text(e.name.clone()).size(title_size).color(theme::fg()),
        ]
        .spacing(8)
        .align_y(iced::Center);

        let signature = container(
            text(e.signature.clone())
                .size(ts::BODY)
                .font(crate::fonts::CODE)
                .color(theme::fg_muted()),
        )
        .padding([6, 10])
        .width(Fill)
        .style(theme::editor);

        // A member field or constant says what it is in its signature: a
        // "No documentation." under each of a model's fields was most of
        // its page.
        let quiet = idx > 0 && !crate::notes::is_read_through(&e.kind);
        let doc: Option<Element<'a, Message>> = if !e.doc_items.is_empty() {
            Some(
                iced::widget::markdown::view(&e.doc_items, theme::markdown_settings())
                    .map(|url| Message::Content(ContentMsg::OpenLink(url.to_string()))),
            )
        } else if quiet {
            None
        } else {
            Some(
                text(tr!("No documentation."))
                    .size(ts::BODY)
                    .color(theme::dim())
                    .into(),
            )
        };

        let mut block = column![title, signature].spacing(8);
        if let Some(doc) = doc {
            block = block.push(doc);
        }
        // Indent members under their type.
        let indent = e.depth as f32 * 18.0;
        blocks.push(
            container(block)
                .padding(Padding {
                    top: if idx == 0 { 0.0 } else { 14.0 },
                    right: 0.0,
                    bottom: 0.0,
                    left: indent,
                })
                .width(Fill)
                .into(),
        );
    }

    // From its top for each item picked (`fresh`), not where the last was
    // scrolled to.
    let body = crate::ui::fresh::fresh_for(
        &(&page.rel, top_line),
        scrollable(
            Column::with_children(blocks)
                .spacing(4)
                .width(Fill)
                // Under the header's path, 16 in as it is: 8 put the page
                // closer to the sheet's edge than its own header.
                .padding(Padding {
                    top: 6.0,
                    right: 20.0,
                    bottom: 24.0,
                    left: 16.0,
                }),
        )
        .direction(thin_scroll())
        .style(theme::overlay_scrollbar)
        .height(Fill),
    );

    container(column![container(header).padding([10, 16]), body])
        .width(Fill)
        .height(Fill)
        .into()
}

/// The Overview "home": the architecture diagram and, under it, the written
/// overview — what the project does, why it exists, how it works, and
/// walkthroughs of its code. Regenerating it is one icon beside the close
/// button, as the chrome's actions are, there whether or not it has been
/// written and turning while it writes: it opens the menu of what to
/// regenerate and the language to write in ([`regen_menu`]). No card where
/// the words will be: a boxed note with a sparkle under the diagram read
/// as an ad.
pub(crate) fn overview_home(app: &App) -> Element<'_, Message> {
    let close = || Message::Overview(OverviewMsg::Close);
    let generated = app.proj.overview.content.is_some();
    let generating = app.proj.overview.generating;

    // Named by its tooltip; the height of the header's title line, so the
    // page below sits where it did.
    let write = (!app.no_code()).then(|| regen_control(app, generated, generating));
    let header = row![
        text(tr!("Overview")).size(ts::HEADING).color(theme::fg()),
        space().width(Fill),
    ]
    .push(write)
    .push(super::chrome::close_button(close()))
    .spacing(8)
    .align_y(iced::Center);

    // The page's width, for the diagram laid out to it.
    let body = iced::widget::responsive(move |size| {
        // The architecture, drawn from the project, before any prose about it.
        let width = (size.width - super::chrome::SCROLLBAR_W - 4.0).max(0.0);
        let mut items: Vec<Element<'_, Message>> = Vec::new();
        items.extend(super::archview::architecture_section(
            app,
            width,
            size.height,
        ));
        items.extend(overview_written(app, generated));
        // The scrollbar's room kept at the right, as `width` keeps it: the
        // prose ran to the edge, under the bar.
        scrollable(
            Column::with_children(items)
                .spacing(10)
                .width(Fill)
                .padding(Padding {
                    right: super::chrome::SCROLLBAR_W + 4.0,
                    ..Padding::ZERO
                }),
        )
        .direction(thin_scroll())
        .style(theme::overlay_scrollbar)
        .height(Fill)
        .into()
    });

    container(column![header, body].spacing(14))
        .width(Fill)
        .height(Fill)
        .padding([20, 28])
        .into()
}

/// How wide the regenerate menu is.
const REGEN_MENU_W: f32 = 248.0;

/// The overview's regenerate icon, beside the close button, and the menu
/// it opens: what to regenerate, and the language the words are written
/// in. Turning, and closed, while it writes.
fn regen_control(app: &App, generated: bool, generating: bool) -> Element<'_, Message> {
    let open = app.proj.overview.regen.open && !generating;
    let name = if generated {
        tr!("Regenerate overview")
    } else {
        tr!("Generate overview")
    };
    let icon = super::toolbar::busy_action_tip(
        Glyph::Refresh,
        name,
        name,
        Some(Message::Overview(OverviewMsg::RegenMenu(!open))),
        generating,
    );
    // Its right edge under the icon's: the page's edge is a step away.
    super::dropdown::dropdown(
        icon,
        open.then(|| regen_menu(app)),
        iced::Vector::new(24.0 - REGEN_MENU_W, 6.0),
    )
    .dismiss(Message::Overview(OverviewMsg::RegenMenu(false)))
    .into()
}

/// The regenerate menu: the parts, each ticked or not, the language the
/// written ones are in, and the button that does it — marked as spending
/// an AI call where it does.
fn regen_menu(app: &App) -> Element<'_, Message> {
    use crate::app::state::RegenPart;
    let regen = &app.proj.overview.regen;
    let tick = |part: RegenPart, label: &'static str| -> Element<'_, Message> {
        let on = regen.has(part);
        let toggle = move |on: bool| Message::Overview(OverviewMsg::RegenPart(part, on));
        super::heard::switch(label, on, toggle);
        container(super::jump::mark(
            iced::widget::checkbox(on)
                .style(theme::check)
                .label(label)
                .on_toggle(toggle)
                .text_size(ts::BASE)
                .size(15)
                .spacing(9)
                .width(Fill),
            toggle(!on),
        ))
        .padding([6, 10])
        .width(Fill)
        .into()
    };
    let chosen = app.regen_language();
    let languages: Vec<WriteLanguage> = crate::overview::LANGUAGES
        .iter()
        .map(|&(own, english)| WriteLanguage { own, english })
        .collect();
    let selected = languages.iter().find(|l| l.english == chosen).copied();
    let words = regen.summary || regen.walkthroughs;
    let language = row![
        text(tr!("Language"))
            .size(ts::BASE)
            .color(if words { theme::fg() } else { theme::dim() })
            .width(Fill),
        super::picker::picker(languages, selected, |l: WriteLanguage| {
            Message::Overview(OverviewMsg::RegenLanguage(l.english.to_string()))
        })
        .label(tr!("Language"))
        .text_size(ts::BASE)
        .padding([4, 8]),
    ]
    .spacing(10)
    .align_y(iced::Center);
    let label = tr!("Regenerate");
    let face: Element<'_, Message> = if words {
        super::toolbar::ai_words_one_line(label, ts::BASE, theme::on_accent())
    } else {
        text(label)
            .size(ts::BASE)
            .wrapping(iced::widget::text::Wrapping::None)
            .into()
    };
    let go = button(face)
        .style(theme::primary_button)
        .padding([6, 14])
        .on_press_maybe(
            (words || regen.architecture)
                .then(|| super::heard::said(label, Message::Overview(OverviewMsg::Regenerate))),
        );
    let menu = column![
        tick(RegenPart::Architecture, tr!("Architecture")),
        tick(RegenPart::Summary, tr!("Summary")),
        tick(RegenPart::Walkthroughs, tr!("Walkthroughs")),
        container(super::panes::hairline()).padding([4, 4]),
        container(language).padding([4, 10]),
        container(row![space().width(Fill), go]).padding(Padding {
            top: 8.0,
            right: 6.0,
            bottom: 4.0,
            left: 6.0,
        }),
    ]
    .spacing(0)
    .width(Fill);
    container(iced::widget::opaque(menu))
        .width(REGEN_MENU_W)
        .padding(5)
        .style(theme::modal_panel_rounded(11.0))
        .into()
}

/// A language the overview can be written in, as its picker lists it: by
/// its own name.
#[derive(Debug, Clone, Copy, PartialEq)]
struct WriteLanguage {
    own: &'static str,
    english: &'static str,
}

impl std::fmt::Display for WriteLanguage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.own)
    }
}

/// The overview's sections under its diagram, each under its heading as
/// the diagram is: as written, or, while it is not, a plain line of where
/// its writing is (being written, or why it could not be).
fn overview_written(app: &App, generated: bool) -> Vec<Element<'_, Message>> {
    let mut items: Vec<Element<'_, Message>> = Vec::new();
    let heading = |words: &'static str| -> Element<'_, Message> {
        container(super::archview::section_heading(words))
            .padding(Padding {
                top: 18.0,
                right: 0.0,
                bottom: 2.0,
                left: 0.0,
            })
            .into()
    };
    if let (true, Some(overview)) = (generated, app.proj.overview.content.as_deref()) {
        // A part never written (its walkthroughs alone were asked for) is
        // not a heading over nothing.
        let prose = &app.proj.overview.prose;
        if !overview.what.trim().is_empty() {
            items.push(heading(tr!("What it does")));
            items.extend(render_prepared(app, &prose.what));
        }
        if !overview.why.trim().is_empty() {
            items.push(heading(tr!("Why it exists")));
            items.extend(render_prepared(app, &prose.why));
            if !overview.why_from.is_empty() {
                items.push(sources_line(&overview.why_from));
            }
        }
        if !overview.how.trim().is_empty() {
            items.push(heading(tr!("How it works")));
            items.extend(render_prepared(app, &prose.how));
            if !overview.flow.is_empty() {
                items.push(flow_line(&overview.flow));
            }
        }
        if !overview.walkthroughs.is_empty() {
            items.push(heading(tr!("Walkthroughs")));
            items.extend(walkthroughs(&overview.walkthroughs));
        }
    } else if app.no_code() {
        // No code: nothing to explain — Explain All here said there was
        // nothing for it to do — and a page as every empty one is, with the
        // way to a folder with some: a small dim line at the page's top
        // was easy to miss.
        items.push(super::sidebar::empty_state(
            Glyph::Folder,
            tr!("No code here"),
            tr!("There is no code here for an overview."),
            Some((
                tr!("Open Folder…"),
                Message::Project(ProjectMsg::OpenFolderPressed),
            )),
        ));
    } else if let Some(line) = overview_status(app) {
        items.push(line);
    }
    items
}

/// Where the written overview is while it is not on the page: being
/// written, or why it could not be, in one plain line where it will be.
/// Nothing while it was never asked for: the header's icon writes it.
fn overview_status(app: &App) -> Option<Element<'_, Message>> {
    let overview = &app.proj.overview;
    let (says, color) = if overview.generating {
        (tr!("Generating overview…").to_string(), theme::dim())
    } else if let Some(reason) = &overview.failed {
        (
            tr!("Could not generate the overview: {error}", error = reason),
            theme::danger(),
        )
    } else {
        return None;
    };
    Some(
        container(
            text(says)
                .size(ts::BODY)
                .color(color)
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
        )
        .padding(Padding {
            top: 18.0,
            ..Padding::ZERO
        })
        .into(),
    )
}

/// Where the why was read: its documents, each opening where it is.
fn sources_line(paths: &[String]) -> Element<'_, Message> {
    let mut line = row![text(tr!("Based on")).size(ts::SMALL).color(theme::dim())]
        .spacing(4)
        .align_y(iced::Center);
    for (k, path) in paths.iter().enumerate() {
        if k > 0 {
            line = line.push(text(",").size(ts::SMALL).color(theme::dim()));
        }
        line = line.push(
            button(text(path.as_str()).size(ts::SMALL).color(theme::accent()))
                // A link: its words, no button's well.
                .style(|_, _| iced::widget::button::Style::default())
                .padding(0)
                .on_press(super::heard::said(
                    path,
                    Message::Editor(EditorMsg::OpenRel {
                        rel: path.clone(),
                        line: None,
                    }),
                )),
        );
    }
    line.into()
}

/// The main flow, the names it passes through in order, on one quiet
/// line of code.
fn flow_line(flow: &[String]) -> Element<'_, Message> {
    container(
        text(flow.join("  →  "))
            .size(ts::SMALL)
            .font(crate::fonts::CODE)
            .color(theme::fg_muted())
            .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
    )
    .padding([8, 12])
    .width(Fill)
    .style(|_| iced::widget::container::Style {
        background: Some(theme::with_alpha(theme::fg(), 0.04).into()),
        border: iced::Border {
            radius: 6.0.into(),
            ..Default::default()
        },
        ..Default::default()
    })
    .into()
}

/// The walkthroughs, one to a row across the page, each a graph of its
/// stops: two side by side squeezed their stops' words and set the eye
/// zigzagging between them.
fn walkthroughs(walks: &[crate::walkthrough::Walkthrough]) -> Vec<Element<'_, Message>> {
    let mut items: Vec<Element<'_, Message>> = Vec::new();
    for (k, wt) in walks.iter().enumerate() {
        items.push(
            container(walkthrough_block(wt))
                .padding(Padding {
                    top: if k == 0 { 0.0 } else { 14.0 },
                    ..Padding::ZERO
                })
                .into(),
        );
    }
    // Room under the last graph, the page's end.
    items.push(space().height(24).into());
    items
}

/// One walkthrough: its title with the button that walks it, what it is
/// for under them, and the graph of its stops. Plain, as a document's
/// headings are: no line of what kind it is or how many stops (the main one
/// is first, the graph shows its stops), no badge.
fn walkthrough_block(wt: &crate::walkthrough::Walkthrough) -> Element<'_, Message> {
    let label = tr!("Walk through");
    let walk = button(text(label).size(ts::SMALL))
        .style(theme::secondary_button)
        .padding([5, 12])
        .on_press(super::heard::said(
            label,
            Message::Overview(OverviewMsg::StartWalk(wt.scope.clone())),
        ));
    let title = text(wt.title.as_str())
        .size(theme::PROSE_SIZE * theme::PROSE_HEADING_SCALE[2])
        .font(crate::fonts::UI_SEMIBOLD)
        .color(theme::fg())
        .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
        .width(Fill);
    let mut block = column![row![title, walk].spacing(16).align_y(iced::Center),]
        .spacing(4)
        .width(Fill);
    if let Some(about) = &wt.about {
        block = block.push(
            text(about.as_str())
                .size(ts::BODY)
                .color(theme::fg_muted())
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
        );
    }
    block
        .push(
            container(super::walkgraph::walk_graph(
                wt,
                super::walkgraph::Rows::Full,
                None,
            ))
            .padding(Padding {
                top: 10.0,
                ..Padding::ZERO
            }),
        )
        .into()
}

/// Group a large integer with thousands separators, e.g. `12345` → `12,345`
/// (as the reader writes it).
pub(crate) fn fmt_thousands(n: usize) -> String {
    crate::i18n::number(n as u64)
}

/// A stable, readable color for the language at rank `i` in the bar/table:
/// one of its own while the series lasts, the grey of "the rest" after —
/// the series came round again, and two languages read as one.
pub(crate) fn lang_color(i: usize) -> iced::Color {
    theme::series_distinct()
        .get(i)
        .copied()
        .unwrap_or_else(theme::dim)
}

/// A language's share of the code, as the table says it: to a tenth of a
/// percent, a sliver as under that rather than as a column of 0.00%.
pub(crate) fn share_label(share: f64) -> String {
    if share > 0.0 && share < 0.05 {
        tr!("<{percent}%", percent = crate::i18n::decimal(0.1, 1))
    } else {
        tr!("{percent}%", percent = crate::i18n::decimal(share, 1))
    }
}

/// The width of the table's language column.
const LANG_COL_W: f32 = 150.0;

/// A small filled square used as a color key next to a language row.
pub(crate) fn color_swatch(color: iced::Color) -> Element<'static, Message> {
    container(space())
        .width(10)
        .height(10)
        .style(move |_t| container::Style {
            background: Some(color.into()),
            border: iced::Border {
                radius: 2.0.into(),
                ..Default::default()
            },
            ..container::Style::default()
        })
        .into()
}

/// FillPortion factor per language for the proportion bar. Scaled by the *total*
/// code (not the max) into a small fixed budget, so the factors — which a `Row`
/// sums into a u16 — can never overflow: with several large languages, a
/// max-based scale summed past `u16::MAX`, panicking the flex layout in debug and
/// wrapping (wrong bar) in release. Ratios are preserved; every non-empty set of
/// languages yields at least a 1-wide sliver.
pub(crate) fn bar_portions(langs: &[crate::stats::LangStat]) -> Vec<u16> {
    const BUDGET: f64 = 10_000.0; // sum stays ~BUDGET + langs.len(), well under u16
    let total: u64 = langs.iter().map(|l| l.code as u64).sum();
    if total == 0 {
        return Vec::new();
    }
    langs
        .iter()
        .map(|l| ((l.code as f64 / total as f64) * BUDGET).round().max(1.0) as u16)
        .collect()
}

/// A GitHub-style proportion bar: one colored segment per language, its width
/// proportional to that language's code lines.
pub(crate) fn language_bar(report: &crate::stats::StatsReport) -> Element<'_, Message> {
    let portions = bar_portions(&report.langs);
    if portions.is_empty() {
        return space().height(12).into();
    }
    // The languages past the colours' series, one grey stretch together.
    let colored = theme::series_distinct().len();
    let rest: u16 = portions.iter().skip(colored).sum();
    let mut stretches: Vec<(u16, iced::Color)> = portions
        .into_iter()
        .take(colored)
        .enumerate()
        .map(|(i, portion)| (portion, lang_color(i)))
        .collect();
    if rest > 0 {
        stretches.push((rest, lang_color(colored)));
    }
    let mut bar = Row::new();
    for (portion, color) in stretches {
        bar = bar.push(
            container(space())
                .width(Length::FillPortion(portion))
                .height(Fill)
                .style(move |_t| container::Style {
                    background: Some(color.into()),
                    ..container::Style::default()
                }),
        );
    }
    container(bar)
        .width(Fill)
        .height(12)
        .style(|_t| container::Style {
            background: Some(theme::bg_panel().into()),
            border: iced::Border {
                radius: 3.0.into(),
                ..Default::default()
            },
            ..container::Style::default()
        })
        .into()
}

/// One headline number in the summary strip (a big value over a muted label).
pub(crate) fn stat_cell(label: &str, value: usize) -> Element<'_, Message> {
    column![
        text(fmt_thousands(value))
            .size(ts::DISPLAY)
            .color(theme::fg_bright()),
        text(label.to_string())
            .size(ts::SMALL)
            .color(theme::fg_muted()),
    ]
    .spacing(2)
    .into()
}

/// The code-statistics "home": totals, a language-proportion bar, a per-language
/// breakdown, and the largest files (each row opens the file).
pub(crate) fn stats_home(app: &App) -> Element<'_, Message> {
    let refresh = super::toolbar::busy_action(
        Glyph::Refresh,
        tr!("Refresh"),
        Some(Message::Overview(OverviewMsg::RefreshStats)),
        app.proj.stats.building,
    );

    // Nothing to show yet: computing, or a project with no counted code.
    let Some(report) = app.proj.stats.report.as_ref().filter(|r| !r.is_empty()) else {
        let msg = if app.proj.stats.building {
            tr!("Computing code statistics…")
        } else {
            tr!("No code files to count in this project.")
        };
        return closable_center(
            column![
                text(tr!("Code Statistics"))
                    .size(ts::HEADING)
                    .color(theme::fg()),
                text(msg).size(ts::BASE).color(theme::dim()),
            ]
            .spacing(12)
            .align_x(iced::Center)
            .max_width(560),
            Message::Overview(OverviewMsg::Close),
        );
    };

    // A recompute running over already-shown (stale) numbers.
    let updating: Element<'_, Message> = if app.proj.stats.building {
        text(tr!("Updating…"))
            .size(ts::BODY)
            .color(theme::dim())
            .into()
    } else {
        slot()
    };
    let header = row![
        text(tr!("Code Statistics"))
            .size(ts::HEADING)
            .color(theme::fg()),
        space().width(Fill),
        updating,
        space().width(10),
        refresh,
        space().width(8),
        super::chrome::close_button(Message::Overview(OverviewMsg::Close)),
    ]
    .align_y(iced::Center);

    let t = &report.totals;
    // "Code files" (tokei-counted source files), not the tree's total file count —
    // labelled explicitly so the two numbers don't read as a contradiction.
    // The project's files beside its code files: the status bar counts the
    // first, and the one number alone read as a contradiction of it.
    let all_files = app.proj.project.as_ref().map_or(0, |p| p.files.len());
    let summary = row![
        stat_cell(tr!("Files"), all_files),
        stat_cell(tr!("Code files"), t.files),
        stat_cell(tr!("Lines"), t.lines()),
        stat_cell(tr!("Code"), t.code),
        stat_cell(tr!("Comments"), t.comments),
        stat_cell(tr!("Blanks"), t.blanks),
    ]
    .spacing(36);

    // Per-language table: a color key, name, and counts, ranked by code lines.
    let total_code = report.totals.code.max(1);
    let cell = |s: String, w: f32, color: iced::Color| {
        text(s).size(ts::BODY).color(color).width(Length::Fixed(w))
    };
    let head = |s: &'static str, w: f32| {
        text(s)
            .size(ts::SMALL)
            .color(theme::fg_muted())
            .width(Length::Fixed(w))
    };
    // Every column set left, its name over its cells, the counts as the
    // names are: one edge down the table for each; and each count's column
    // as wide as the next, evenly apart.
    const COUNT_W: f32 = 96.0;
    let table_header = row![
        // Match the color swatch's width so headers line up with the cells below.
        space().width(10),
        head(tr!("programming language\u{4}Language"), LANG_COL_W),
        head(tr!("Files"), COUNT_W),
        head(tr!("Code"), COUNT_W),
        head(tr!("Comments"), COUNT_W),
        head(tr!("Blanks"), COUNT_W),
        head(tr!("Percentage"), COUNT_W),
    ]
    .spacing(8)
    .align_y(iced::Center);
    let mut table = Column::new().spacing(6).push(table_header);
    for (i, l) in report.langs.iter().enumerate() {
        let share = l.code as f64 / total_code as f64 * 100.0;
        table = table.push(
            row![
                color_swatch(lang_color(i)),
                // A name longer than its column cut, not wrapped onto a
                // second line that broke the table's rows.
                cell(
                    super::steady::elide_end(&l.name, ts::BODY, crate::fonts::UI, LANG_COL_W),
                    LANG_COL_W,
                    theme::fg(),
                )
                .wrapping(Wrapping::None),
                cell(fmt_thousands(l.files), COUNT_W, theme::fg_muted()),
                cell(fmt_thousands(l.code), COUNT_W, theme::fg_muted()),
                cell(fmt_thousands(l.comments), COUNT_W, theme::fg_muted()),
                cell(fmt_thousands(l.blanks), COUNT_W, theme::fg_muted()),
                cell(share_label(share), COUNT_W, theme::fg_muted()),
            ]
            .spacing(8)
            .align_y(iced::Center),
        );
    }

    // Largest files: click a row to open it.
    let root = app.proj.project.as_ref().map(|p| p.root.clone());
    // Its columns named, as the table's above are: a bare number beside
    // each file did not say it was its lines. Lined up with the rows'
    // cells inside their padding.
    let files_header = row![
        space().width(Fill),
        head(tr!("Lines"), 80.0),
        // Apart from the count beside it, as the table's columns are.
        space().width(8),
        head(tr!("programming language\u{4}Language"), 90.0),
    ]
    .spacing(8)
    .padding(Padding {
        top: 0.0,
        right: 8.0,
        bottom: 0.0,
        left: 8.0,
    })
    .align_y(iced::Center);
    let mut files = Column::new().spacing(2).push(files_header);
    // An empty file is no "largest" one: a package's bare `__init__.py`
    // listed at 0 lines.
    for f in report.top_files.iter().filter(|f| f.lines > 0) {
        let inner = row![
            text(f.rel.clone())
                .size(ts::BODY)
                .color(theme::fg())
                .width(Fill)
                .wrapping(Wrapping::None),
            text(fmt_thousands(f.lines))
                .size(ts::BODY)
                .color(theme::fg_muted())
                .width(Length::Fixed(80.0)),
            space().width(8),
            text(f.lang.clone())
                .size(ts::SMALL)
                .color(theme::dim())
                .width(Length::Fixed(90.0)),
        ]
        .spacing(8)
        .align_y(iced::Center);
        let mut b = button(inner)
            .style(theme::list_row(false))
            .width(Fill)
            .padding(Padding {
                top: 2.0,
                right: 8.0,
                bottom: 2.0,
                left: 8.0,
            });
        if let Some(root) = &root {
            b = b.on_press(super::heard::row(
                || f.rel.clone(),
                Message::Editor(EditorMsg::OpenAbs {
                    abs: root.join(&f.rel),
                    line: None,
                    push: true,
                }),
            ));
        }
        files = files.push(b);
    }

    let section = |title: &'static str| text(title).size(ts::BASE).color(theme::fg_muted());
    let body = column![
        summary,
        space().height(4),
        language_bar(report),
        space().height(10),
        section(tr!("By language")),
        table,
        space().height(14),
        section(tr!("Largest files")),
        files,
    ]
    .spacing(8)
    .width(Fill);

    container(
        column![
            header,
            scrollable(body)
                .direction(thin_scroll())
                .style(theme::overlay_scrollbar)
                .height(Fill),
        ]
        .spacing(14),
    )
    .width(Fill)
    .height(Fill)
    .padding([20, 28])
    .into()
}

/// Most rows a glossary section draws; past that it asks for a filter
/// rather than laying out thousands of rows per repaint. Per section, so a
/// project with many types still shows its modules and acronyms.
pub(crate) const GLOSSARY_ROWS_SHOWN: usize = 200;

/// The Glossary page: the project's terms, in sections by kind, each a
/// button to its definition; a filter on top (`app::glossary`).
pub(crate) fn glossary_home(app: &App) -> Element<'_, Message> {
    super::heard::list();
    use crate::app::glossary::TermKind;
    let glossary = app.glossary();
    let header = row![
        text(tr!("Glossary")).size(ts::HEADING).color(theme::fg()),
        space().width(Fill),
        super::chrome::close_button(Message::Glossary(GlossaryMsg::Close)),
    ]
    .align_y(iced::Center);

    if glossary.is_empty() {
        let (title, subtitle, action) = if app.docs_loading() {
            (
                tr!("Building the glossary…"),
                tr!("Reading the project's doc comments."),
                None,
            )
        } else if let Some(why) = docs_unbuildable(app) {
            (tr!("The glossary needs clew-server"), why, None)
        } else if app.proj.docs.generation > 0 {
            (
                tr!("No terms found"),
                tr!(
                    "The glossary is made from doc comments and explanations. This project has none yet."
                ),
                Some((tr!("Scan again"), Message::Docs(DocsMsg::Refresh))),
            )
        } else {
            (
                tr!("No terms yet"),
                "",
                Some((tr!("Scan again"), Message::Docs(DocsMsg::Refresh))),
            )
        };
        return container(
            column![header, empty_state(Glyph::Book, title, subtitle, action)].spacing(14),
        )
        .width(Fill)
        .height(Fill)
        .padding([20, 28])
        .into();
    }

    let filter = text_input(tr!("Filter terms…"), &app.proj.glossary.filter)
        .style(theme::input)
        .on_input(|v| Message::Glossary(GlossaryMsg::FilterChanged(v)))
        .size(ts::BODY)
        .padding(6)
        .width(Fill);
    let filter = super::jump::field_named(filter, tr!("Filter terms…"));
    let query = app.proj.glossary.filter.trim().to_lowercase();
    let matching: Vec<&crate::app::glossary::Term> = glossary.matching(&query).collect();
    // While a filter narrows the list, how many of the terms it kept.
    let count: Element<'_, Message> = if query.is_empty() {
        space().into()
    } else {
        text(trn!(
            "{shown} of 1 term",
            "{shown} of {n} terms",
            glossary.len(),
            shown = matching.len()
        ))
        .size(ts::CAPTION)
        .color(theme::dim())
        .into()
    };

    let mut items: Vec<Element<'_, Message>> = Vec::new();
    if matching.is_empty() {
        items.push(
            text(tr!(
                "No term matches “{filter}”",
                filter = app.proj.glossary.filter.trim()
            ))
            .size(ts::BASE)
            .color(theme::dim())
            .into(),
        );
    }
    for kind in [TermKind::Type, TermKind::Module, TermKind::Acronym] {
        let mut rows: Vec<Element<'_, Message>> = Vec::new();
        let of_kind: Vec<&&crate::app::glossary::Term> =
            matching.iter().filter(|t| t.kind == kind).collect();
        for term in of_kind.iter().take(GLOSSARY_ROWS_SHOWN) {
            // A folder is no file to open: its explanation, which is where
            // its definition comes from, is shown instead.
            let open = match (&app.proj.project, term.is_folder()) {
                (Some(project), true) => Message::Explain(ExplainMsg::Show(
                    crate::explain::Node::Folder(project.root.join(&term.rel)),
                )),
                _ => Message::Editor(EditorMsg::OpenRel {
                    rel: term.rel.clone(),
                    line: Some(term.line),
                }),
            };
            let head = row![
                button(text(term.name.clone()).size(ts::BASE).color(theme::fg()))
                    .style(theme::toolbar_button)
                    .padding([2, 6])
                    .on_press(super::heard::row(|| term.name.clone(), open)),
                text(term.shown_badge().to_string())
                    .size(ts::SMALL)
                    .color(theme::accent())
                    .font(crate::fonts::CODE),
                space().width(Fill),
                text(term.location())
                    .size(ts::CAPTION)
                    .color(theme::dim())
                    .wrapping(Wrapping::None),
            ]
            .spacing(8)
            .align_y(iced::Center);
            rows.push(
                column![
                    head,
                    container(
                        text(term.definition.clone())
                            .size(ts::BODY)
                            .color(theme::fg_muted())
                    )
                    .padding(Padding {
                        top: 0.0,
                        right: 0.0,
                        bottom: 0.0,
                        left: 6.0,
                    }),
                ]
                .spacing(2)
                .into(),
            );
        }
        if rows.is_empty() {
            continue;
        }
        if of_kind.len() > GLOSSARY_ROWS_SHOWN {
            rows.push(
                text(trn!(
                    "1 more. Narrow the filter to see it.",
                    "{n} more. Narrow the filter to see them.",
                    of_kind.len() - GLOSSARY_ROWS_SHOWN
                ))
                .size(ts::CAPTION)
                .color(theme::dim())
                .into(),
            );
        }
        items.push(
            column![
                text(kind.heading())
                    .size(ts::SUBTITLE)
                    .color(theme::fg_muted()),
                Column::with_children(rows).spacing(8),
            ]
            .spacing(6)
            .into(),
        );
    }

    // One column, as wide as the page, header, filter and list alike: held
    // to a column, a wide window's page was bands of nothing round it.
    container(
        column![
            header,
            filter,
            count,
            // The scrollbar's room kept at the right: the locations end
            // there, and it was drawn over their last digits.
            scrollable(
                Column::with_children(items)
                    .spacing(16)
                    .width(Fill)
                    .padding(Padding {
                        right: SCROLLBAR_W + 4.0,
                        ..Padding::ZERO
                    })
            )
            .direction(thin_scroll())
            .style(theme::overlay_scrollbar)
            .height(Fill),
        ]
        .spacing(10)
        .width(Fill),
    )
    .width(Fill)
    .height(Fill)
    .padding([20, 28])
    .into()
}
