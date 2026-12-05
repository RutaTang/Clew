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
    /// The architecture page.
    Architecture,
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
    } else if app.proj.arch.showing {
        PaneCover::Architecture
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
            PaneCover::Scanning => empty_state(Glyph::Search, tr!("Scanning Project…"), "", None),
            PaneCover::Welcome => welcome(app),
            PaneCover::Docs(page) => docs_page(page),
            PaneCover::Overview => overview_home(app),
            PaneCover::Architecture => super::arch_home(app),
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
            empty_state(Glyph::Sparkle, tr!("Building Docs…"), "", None)
        } else if let Some(why) = docs_unbuildable(app) {
            // Without its clew-server the window cannot read the project for
            // doc comments: "No documentation" and a Look again that did
            // nothing read as a documented project with no docs.
            empty_state(Glyph::Note, tr!("API Docs Need clew-server"), why, None)
        } else if app.proj.docs.generation > 0 {
            empty_state(
                Glyph::Note,
                tr!("Nothing Documented"),
                "",
                Some((tr!("Scan again"), Message::Docs(DocsMsg::Refresh))),
            )
        } else {
            // Nothing was built to build again: the project is read for its
            // doc comments once more.
            empty_state(
                Glyph::Note,
                tr!("No Documentation"),
                "",
                Some((tr!("Scan again"), Message::Docs(DocsMsg::Refresh))),
            )
        };
    }

    // Its head laid out as History's is, at the Search view's numbers: the
    // filter, Rebuild beside it on its middle; under it the grouping and the
    // visibility, each a switch across the view. Both side by side with
    // Rebuild after them, "Modules" ran out of its half; at the sidebar's
    // narrowest (160) two halves of one row cannot hold it at all.
    let filter = super::sidebar::filter_box(
        tr!("Filter docs"),
        &app.proj.docs.filter,
        None,
        |v| Message::Docs(DocsMsg::FilterChanged(v)),
        None,
        Message::Docs(DocsMsg::FilterChanged(String::new())),
        None,
    );
    // Each a pair whose chosen half is raised (a chip that said what was
    // on, "Files" or "Public", and flipped when pressed read as two tabs
    // with neither picked).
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
    let toolbar = column![
        row![container(filter).width(Fill), refresh]
            .spacing(DOCS_HEAD_GAP)
            .align_y(iced::Center),
        group,
        visible,
    ]
    .spacing(DOCS_HEAD_GAP)
    .padding(Padding {
        top: 0.0,
        right: super::sidebar::SIDE_PAD,
        bottom: DOCS_HEAD_GAP,
        left: super::sidebar::SIDE_PAD,
    });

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

    // What a row has for its words: the view's width less its sides, the
    // band's padding, the arrow's column (a group's) or its room (an
    // item's), the badge's, and the scrollbar's. A path or name longer
    // than that is cut with an ellipsis: it ran on under the panel's edge
    // and was clipped mid-letter.
    let room = (app.sidebar_width
        - 2.0 * super::sidebar::SIDE_PAD
        - 2.0 * DOCS_ROW_PAD
        - super::sidebar::CHEVRON_W
        - DOCS_GAP
        - SCROLLBAR_W)
        .max(0.0);
    let item_room = (room - DOCS_BADGE_W - DOCS_GAP).max(0.0);
    let cut = |s: &str, room: f32| super::steady::cut(s, room, ts::BASE, crate::fonts::UI);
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
        // The module of files at the root is named in the reader's
        // language; every other label is code's.
        let shown = if label == tr_noop!("(root)") {
            tr!("(root)").to_string()
        } else {
            label.clone()
        };
        rows.push(
            button(docs_band(row![
                // Its arrow where the Imports view has its own: centred
                // in the column a tree row keeps for one.
                container(glyph::icon(arrow, theme::dim(), 10.0))
                    .center_x(super::sidebar::CHEVRON_W),
                text(cut(&shown, room))
                    .size(ts::BASE)
                    .color(theme::fg_muted())
                    .wrapping(Wrapping::None),
            ]))
            .style(theme::list_row(false))
            .width(Fill)
            .height(Length::Fixed(super::sidebar::TREE_ROW_H))
            .padding([0.0, DOCS_ROW_PAD])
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
                    button(docs_band(row![
                        // Its kind under its group's name, past the room
                        // the group's arrow takes.
                        space().width(super::sidebar::CHEVRON_W),
                        // In its kind's colour, as the Notes outline's.
                        text(kind_badge(&item.kind))
                            .size(ts::CAPTION)
                            .color(theme::kind_color(&item.kind))
                            .font(crate::fonts::CODE)
                            .width(DOCS_BADGE_W),
                        text(cut(&item.name, item_room))
                            .size(ts::BASE)
                            .wrapping(Wrapping::None),
                    ]))
                    .style(theme::list_row(is_sel))
                    .width(Fill)
                    .height(Length::Fixed(super::sidebar::TREE_ROW_H))
                    .padding([0.0, DOCS_ROW_PAD])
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
        toolbar,
        // At the sidebar's line for boxes, as the Imports view's rows are:
        // they ran from edge to edge.
        scrollable(
            Column::with_children(rows)
                .spacing(super::sidebar::TREE_ROW_GAP)
                .width(Fill)
                .padding(Padding {
                    top: 0.0,
                    right: super::sidebar::SIDE_PAD,
                    bottom: 8.0,
                    left: super::sidebar::SIDE_PAD,
                })
        )
        .direction(thin_scroll())
        .style(theme::overlay_scrollbar)
        .height(Fill),
    ]
    .into()
}

/// What a row of the API docs list shows, as the Imports view's rows are
/// set: centred in the band, the tree's height, and clipped to it.
fn docs_band<'a>(face: iced::widget::Row<'a, Message>) -> iced::widget::Container<'a, Message> {
    container(face.spacing(DOCS_GAP).align_y(iced::Center))
        .height(Fill)
        .align_y(iced::Center)
        .clip(true)
}

/// The room between the parts of the API docs view's head — its filter
/// and Rebuild, the two switches under them, the list under those — as
/// the Search view's head keeps between its own.
const DOCS_HEAD_GAP: f32 = 6.0;
/// A row of the API docs list: its padding inside its band and the room
/// between its parts, as the Imports view's tree rows have (`tree_band`).
const DOCS_ROW_PAD: f32 = 4.0;
const DOCS_GAP: f32 = 4.0;
/// The column an item's kind ("fn", "struct", "variant") takes before its
/// name.
const DOCS_BADGE_W: f32 = 42.0;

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
        // Its kind in the kind's colour, as the API docs list and the
        // Notes outline draw it: the accent here said a link.
        let title = row![
            text(kind_badge(&e.kind))
                .size(ts::SMALL)
                .color(theme::kind_color(&e.kind))
                .font(crate::fonts::CODE),
            text(e.name.clone()).size(title_size).color(theme::fg()),
        ]
        .spacing(8)
        .align_y(iced::Center);

        // On the page's left edge, as its title and its doc are: inside a
        // box of the editor's colour — the page's own, so no box was seen —
        // it stood 10 in from both, for nothing.
        let signature = container(
            text(e.signature.clone())
                .size(ts::BODY)
                .font(crate::fonts::CODE)
                .color(theme::fg_muted()),
        )
        .padding([6, 0])
        .width(Fill);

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
            // In the doc comment's place, at its size: only fainter.
            Some(
                text(tr!("No documentation."))
                    .size(theme::PROSE_SIZE)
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
                // In line with the header over it, inside the page's own
                // room; the scrollbar's room kept at the right.
                .padding(Padding {
                    right: super::chrome::SCROLLBAR_W + 4.0,
                    bottom: 24.0,
                    ..Padding::ZERO
                }),
        )
        .direction(thin_scroll())
        .style(theme::overlay_scrollbar)
        .height(Fill),
    );

    // In the room every other page has round it: at 10 and 16 the doc
    // page's header and text sat nearer the sheet's edges than any other's.
    container(column![header, body].spacing(14))
        .width(Fill)
        .height(Fill)
        .padding([20, 28])
        .into()
}

/// The Overview "home": the architecture diagram and, under it, the written
/// overview — what the project does, why it exists, how it works. The
/// walkthroughs it writes are kept in the Walkthroughs tab, where they are
/// walked, not repeated here. Regenerating it is one icon beside the close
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

    // The architecture has a page of its own (`super::archpage`): the
    // overview is its prose, across the page's width as its header is —
    // held to a README's width, a wide pane was half empty. Scrolled from
    // anywhere on the page, its bar at the page's edge, its room kept
    // there: in a narrow pane the prose ran under the bar. While it is not
    // written, the page says so under its header as every page does:
    // centred while there is nothing (no code, being written), or why it
    // could not be.
    let body: Element<'_, Message> = match app.proj.overview.content.as_deref() {
        Some(overview) => scrollable(
            container(
                Column::with_children(overview_written(app, overview))
                    .spacing(10)
                    .width(Fill),
            )
            .width(Fill)
            .padding(Padding {
                right: super::chrome::SCROLLBAR_W + 4.0,
                ..Padding::ZERO
            }),
        )
        .direction(thin_scroll())
        .style(theme::overlay_scrollbar)
        .height(Fill)
        .into(),
        // No code: nothing to explain — Explain All here said there was
        // nothing for it to do — and a page as every empty one is, with the
        // way to a folder with some: a small dim line at the page's top
        // was easy to miss.
        None if app.no_code() => super::sidebar::empty_state(
            Glyph::Folder,
            tr!("No Code Here"),
            "",
            Some((
                tr!("Open Folder…"),
                Message::Project(ProjectMsg::OpenFolderPressed),
            )),
        ),
        None => overview_status(app),
    };

    container(column![header, body].spacing(14))
        .width(Fill)
        .height(Fill)
        .padding([20, 28])
        .into()
}

/// How wide the regenerate menu is.
const REGEN_MENU_W: f32 = 248.0;

/// The overview's regenerate icon, beside the close button, and the menu
/// it opens: the language the overview is written in, and the button that
/// writes it again. Turning, and closed, while it writes.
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

/// The regenerate menu: the language the overview is written in, and the
/// button that writes all of it again — marked as spending an AI call.
fn regen_menu(app: &App) -> Element<'_, Message> {
    let chosen = app.regen_language();
    let languages: Vec<WriteLanguage> = crate::overview::LANGUAGES
        .iter()
        .map(|&(own, english)| WriteLanguage { own, english })
        .collect();
    let selected = languages.iter().find(|l| l.english == chosen).copied();
    let language = row![
        text(tr!("Language"))
            .size(ts::BASE)
            .color(theme::fg())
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
    let go = button(super::toolbar::ai_words_one_line(
        label,
        ts::BASE,
        theme::on_accent(),
    ))
    .style(theme::primary_button)
    .padding([6, 14])
    .on_press(super::heard::said(
        label,
        Message::Overview(OverviewMsg::Regenerate),
    ));
    // The button's right edge under the picker's, the room round both
    // the same at the top and the bottom.
    let menu = column![
        container(language).padding(Padding {
            top: 6.0,
            right: 10.0,
            bottom: 4.0,
            left: 10.0,
        }),
        container(row![space().width(Fill), go]).padding(Padding {
            top: 8.0,
            right: 10.0,
            bottom: 6.0,
            left: 10.0,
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

/// The overview's sections under its diagram, each under its heading
/// ([`super::archview::page_section`]), as written.
fn overview_written<'a>(
    app: &'a App,
    overview: &'a crate::overview::Overview,
) -> Vec<Element<'a, Message>> {
    let mut items: Vec<Element<'a, Message>> = Vec::new();
    let heading = super::archview::page_section;
    // A part never written (the walkthroughs alone were asked for, kept
    // in the Walkthroughs tab) is not a heading over nothing.
    let prose = &app.proj.overview.prose;
    if !overview.what.trim().is_empty() {
        items.push(heading(tr!("What It Does")));
        items.extend(render_page(app, &prose.what));
    }
    if !overview.why.trim().is_empty() {
        items.push(heading(tr!("Why It Exists")));
        items.extend(render_page(app, &prose.why));
        if !overview.why_from.is_empty() {
            items.push(sources_line(&overview.why_from));
        }
    }
    if !overview.how.trim().is_empty() {
        items.push(heading(tr!("How It Works")));
        items.extend(render_page(app, &prose.how));
        if !overview.flow.is_empty() {
            items.push(flow_line(app, &overview.flow));
        }
    }
    // Room under the last section, the page's end.
    items.push(space().height(24).into());
    items
}

/// Where the written overview is while it is not on the page: being
/// written, centred as every page's wait is; or why it could not be, in
/// the colour failures are said in, a line under the header as on every
/// page; or not written yet, as every empty page is, with the way to write
/// it — an Explain All first where nothing is explained. A page with
/// nothing under its header read as one that failed to draw.
fn overview_status(app: &App) -> Element<'_, Message> {
    let overview = &app.proj.overview;
    if overview.generating {
        super::sidebar::empty_state(Glyph::Layout, tr!("Generating Overview…"), "", None)
    } else if let Some(reason) = &overview.failed {
        page_failed(tr!(
            "Could not generate the overview: {error}",
            error = reason
        ))
    } else {
        super::sidebar::empty_state(
            Glyph::Layout,
            tr!("No Overview Yet"),
            "",
            Some((
                tr!("Generate overview"),
                Message::Overview(OverviewMsg::Generate),
            )),
        )
    }
}

/// Why a page over the code has nothing to show — its work failed — said
/// under its header, in the colour failures are said in: the same line on
/// every page (the Overview's, Weak Spots').
pub(crate) fn page_failed<'a>(why: String) -> Element<'a, Message> {
    text(why)
        .size(ts::BASE)
        .color(theme::danger())
        .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
        .into()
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

/// The main flow: the names it passes through in order, after a quiet
/// "Main Flow" as the why's documents are after "Based on"; each name the
/// symbol index finds defined in one place opens it there, the rest said
/// muted. A grey box of names with nothing to say what they were, none of
/// them going anywhere, read as a stray line of code.
fn flow_line<'a>(app: &'a App, flow: &'a [String]) -> Element<'a, Message> {
    let found = &app.proj.overview.prose.flow;
    let dim = |words: &'a str| text(words).size(ts::SMALL).color(theme::dim());
    let pieces = flow.iter().enumerate().map(|(k, name)| {
        let at = found
            .get(k)
            .filter(|stop| stop.name == *name)
            .and_then(|stop| stop.at.clone());
        let word = text(name.as_str()).size(ts::SMALL).font(crate::fonts::CODE);
        let name: Element<'a, Message> = match at {
            Some((rel, line)) => button(word.color(theme::accent()))
                // A link: its words, no button's well.
                .style(|_, _| iced::widget::button::Style::default())
                .padding(0)
                .on_press(super::heard::said(
                    name,
                    Message::Editor(EditorMsg::OpenRel {
                        rel,
                        line: Some(line),
                    }),
                ))
                .into(),
            None => word.color(theme::fg_muted()).into(),
        };
        // Each name with what leads to it: the words before the first, an
        // arrow before the rest — a line never ends on either.
        row![dim(if k == 0 { tr!("Main Flow") } else { "→" }), name]
            .spacing(6)
            .align_y(iced::Center)
            .into()
    });
    Row::with_children(pieces)
        .spacing(6)
        .align_y(iced::Center)
        .wrap()
        .vertical_spacing(4)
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

/// The least room a statistics table's first column keeps — a language's
/// name, a file's path — on a page too narrow for its columns; what is
/// longer than its room is cut with an ellipsis.
const NAME_COL_MIN_W: f32 = 80.0;
/// The room after a column's words in a statistics table, before the next
/// column's: a count's column is as wide as its longest entry and this, or
/// its share of the page when that is more. On a page too narrow for the
/// longest name, the room closes to [`COL_GAP_MIN`] before the name is
/// cut; on one too narrow for the name's least room too, to
/// [`COL_GAP_TIGHT`], before a column runs off the page.
const COL_GAP: f32 = 32.0;
const COL_GAP_MIN: f32 = 16.0;
const COL_GAP_TIGHT: f32 = 8.0;

/// How far a row of a page's list reaches out past its words at its left:
/// its band, lit under the pointer, hangs this far into the page's margin,
/// so its words stand on the page's one left edge, under the title and the
/// headings over them. Kept inside the page, each list's words were set in
/// by its own padding — 6 in the Glossary, 8 in Weak Spots, none in a
/// table — at three x's under headings at a fourth.
pub(crate) const PAGE_ROW_INSET: f32 = 8.0;

/// A page over the code that lists rows (Code Statistics, the Glossary,
/// Weak Spots, a plugin's page): `content` in the room every page keeps
/// round it, less at its left the room its rows' bands hang into
/// ([`PAGE_ROW_INSET`]). What is not a row is set on the page's edge by
/// [`on_page_edge`]; its title and × are where every page has them.
pub(crate) fn page_with_rows<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content)
        .width(Fill)
        .height(Fill)
        .padding(Padding {
            top: 20.0,
            right: 28.0,
            bottom: 20.0,
            left: 28.0 - PAGE_ROW_INSET,
        })
        .into()
}

/// `content` on the left edge of a page laid out by [`page_with_rows`],
/// where its rows' words are.
pub(crate) fn on_page_edge<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content)
        .padding(Padding {
            left: PAGE_ROW_INSET,
            ..Padding::ZERO
        })
        .into()
}

/// [`page_with_rows`] for a page whose rows end in words at the page's
/// right edge — a table's last column, under the header's × — so their
/// bands hang into the right margin as far as into the left. What is not
/// a row is set on both edges by [`on_page_edges`].
pub(crate) fn page_with_table_rows<'a>(
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    container(content)
        .width(Fill)
        .height(Fill)
        .padding(Padding {
            top: 20.0,
            right: 28.0 - PAGE_ROW_INSET,
            bottom: 20.0,
            left: 28.0 - PAGE_ROW_INSET,
        })
        .into()
}

/// `content` on both edges of a page laid out by [`page_with_table_rows`]:
/// from where its rows' words start to where they end.
pub(crate) fn on_page_edges<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content)
        .padding(Padding {
            left: PAGE_ROW_INSET,
            right: PAGE_ROW_INSET,
            ..Padding::ZERO
        })
        .into()
}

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
pub(crate) fn stat_cell<'a>(label: impl Into<String>, value: usize) -> Element<'a, Message> {
    column![
        text(fmt_thousands(value))
            .size(ts::DISPLAY)
            .color(theme::fg_bright()),
        text(label.into()).size(ts::SMALL).color(theme::fg_muted()),
    ]
    .spacing(2)
    .into()
}

/// The colour square before a language's name, and its step to the name.
/// A row without one keeps its room, so every name stands on one edge.
const SWATCH: f32 = 10.0;
const SWATCH_GAP: f32 = 8.0;

/// A statistics table's row round its words: its band, lit under the
/// pointer when it does something, reaches [`PAGE_ROW_INSET`] past them.
const STAT_ROW_PAD: Padding = Padding {
    top: 2.0,
    right: PAGE_ROW_INSET,
    bottom: 2.0,
    left: PAGE_ROW_INSET,
};

/// A cell of a statistics table: `words` from the left edge of a column
/// `w` wide, a count as a name, so each column's entries start under its
/// heading; cut to leave `clear` before the next column's (none after a
/// row's last). Counts stood at their columns' right, each heading over
/// the end of its digits and nothing on one edge down the page.
fn stat_text<'a>(
    words: &str,
    w: f32,
    clear: f32,
    size: f32,
    color: iced::Color,
) -> Element<'a, Message> {
    let room = (w - clear).max(0.0);
    container(
        text(super::steady::elide_end(
            words,
            size,
            crate::fonts::UI,
            room,
        ))
        .size(size)
        .color(color)
        .wrapping(Wrapping::None),
    )
    .width(Length::Fixed(w))
    .into()
}

/// A column's name over its cells.
fn stat_head<'a>(words: &str, w: f32, clear: f32) -> Element<'a, Message> {
    stat_text(words, w, clear, ts::SMALL, theme::fg_muted())
}

/// The name column's cell: its colour square, or the square's room, then
/// `name`.
fn after_swatch<'a>(
    swatch: Option<Element<'a, Message>>,
    name: Element<'a, Message>,
) -> Element<'a, Message> {
    row![swatch.unwrap_or_else(|| space().width(SWATCH).into()), name]
        .spacing(SWATCH_GAP)
        .align_y(iced::Center)
        .into()
}

/// A row of the language table or of the data table.
struct LangRow {
    name: String,
    /// Its colour in the bar; none for a data format, which is not in it.
    color: Option<iced::Color>,
    /// Files, code, comments, blanks.
    counts: [usize; 4],
    /// Its share of the code, for a language.
    share: Option<f64>,
    /// The row of the languages past the colours' series, folded into the
    /// bar's grey stretch, and whether they are listed under it.
    fold: Option<bool>,
}

impl LangRow {
    fn of(l: &crate::stats::LangStat, color: Option<iced::Color>, total_code: usize) -> Self {
        Self {
            name: l.name.clone(),
            color,
            counts: [l.files, l.code, l.comments, l.blanks],
            share: color.map(|_| l.code as f64 / total_code as f64 * 100.0),
            fold: None,
        }
    }
}

/// The widths of the language and the data tables' columns, shared, so
/// one table's columns stand under the other's: the name's, then each
/// count's, each with the room (`gap`) after its words but the last.
struct LangCols {
    name: f32,
    counts: [f32; 4],
    share: f32,
    gap: f32,
}

impl LangCols {
    /// The columns of a table that spans a page whose rows' words have
    /// `room`, as the bar over it does: the name two parts of the room and
    /// each count one, its digits from its column's left. No count's
    /// column is narrower than its longest entry (`counts`, `share`) and
    /// the gap after it. On a narrow page the counts' parts give the room
    /// back and then the gaps close (five: the name's and each count's
    /// but the last), so the longest name (`name` wide) is whole while it
    /// can be and the last column stays on the page. Set as wide as their
    /// entries, the tables were small blocks at the left of a wide page.
    fn spanning(room: f32, name: f32, counts: [f32; 4], share: f32) -> Self {
        let room = (room - SWATCH - SWATCH_GAP).max(0.0);
        let entries: f32 = counts.iter().sum::<f32>() + share;
        let gap = ((room - name - entries) / 5.0).clamp(COL_GAP_MIN, COL_GAP);
        // Too narrow for the name's least room: its own gap is in that.
        let gap = gap
            .min((room - NAME_COL_MIN_W - entries) / 4.0)
            .max(COL_GAP_TIGHT);
        let least = [
            counts[0] + gap,
            counts[1] + gap,
            counts[2] + gap,
            counts[3] + gap,
            share,
        ];
        let whole_name = (name + gap).max(NAME_COL_MIN_W);
        let part = floor_within(least, (room / 7.0).floor(), room - whole_name);
        let [files, code, comments, blanks, share] = least.map(|w| w.max(part));
        let counts = [files, code, comments, blanks];
        let name = (room - counts.iter().sum::<f32>() - share).max(NAME_COL_MIN_W);
        Self {
            name,
            counts,
            share,
            gap,
        }
    }
}

/// The widest floor, `part` at most, under which columns each at least as
/// wide as its `least` take no more than `budget` together; none (0) when
/// their least widths alone take more.
fn floor_within(mut least: [f32; 5], part: f32, budget: f32) -> f32 {
    least.sort_by(f32::total_cmp);
    // The `k` narrowest at the floor, the rest at their own widths.
    let mut rest = 0.0;
    for k in (1..=least.len()).rev() {
        let floor = (budget - rest) / k as f32;
        if floor >= least[k - 1] {
            return floor.min(part);
        }
        rest += least[k - 1];
    }
    0.0
}

/// The column names over the counts, as the language and data tables
/// head them.
fn count_heads() -> [&'static str; 4] {
    [tr!("Files"), tr!("Code"), tr!("Comments"), tr!("Blanks")]
}

/// The room the "N more" row's words take past its name: its arrow, and
/// the step to it.
const FOLD_ARROW: f32 = 10.0;
const FOLD_ARROW_GAP: f32 = 6.0;

/// The language table (`shares`) or the data table: its columns' names
/// over its rows.
fn lang_table<'a>(
    first: &'static str,
    rows: Vec<LangRow>,
    cols: &LangCols,
    shares: bool,
) -> Element<'a, Message> {
    let mut header = Row::new()
        .align_y(iced::Center)
        .push(after_swatch(None, stat_head(first, cols.name, cols.gap)));
    for (head, w) in count_heads().into_iter().zip(cols.counts) {
        header = header.push(stat_head(head, w, cols.gap));
    }
    if shares {
        header = header.push(stat_head(tr!("Percentage"), cols.share, 0.0));
    }
    let mut table = Column::new()
        .spacing(2)
        .push(container(header).padding(Padding {
            top: 0.0,
            bottom: 2.0,
            ..STAT_ROW_PAD
        }));
    for r in rows {
        let swatch = r.color.map(color_swatch);
        let name: Element<'a, Message> = match r.fold {
            Some(open) => row![
                text(r.name.clone())
                    .size(ts::BODY)
                    .color(theme::fg())
                    .wrapping(Wrapping::None),
                glyph::icon(
                    if open {
                        Glyph::ChevronDown
                    } else {
                        Glyph::ChevronRight
                    },
                    theme::dim(),
                    FOLD_ARROW,
                ),
            ]
            .spacing(FOLD_ARROW_GAP)
            .align_y(iced::Center)
            .width(Length::Fixed(cols.name))
            .into(),
            None => stat_text(&r.name, cols.name, cols.gap, ts::BODY, theme::fg()),
        };
        let mut face = Row::new()
            .align_y(iced::Center)
            .push(after_swatch(swatch, name));
        for (n, w) in r.counts.into_iter().zip(cols.counts) {
            face = face.push(stat_text(
                &fmt_thousands(n),
                w,
                cols.gap,
                ts::BODY,
                theme::fg_muted(),
            ));
        }
        if shares {
            let share = r.share.map(share_label).unwrap_or_default();
            face = face.push(stat_text(
                &share,
                cols.share,
                0.0,
                ts::BODY,
                theme::fg_muted(),
            ));
        }
        table = table.push(match r.fold {
            Some(_) => {
                let said = r.name;
                Element::from(
                    button(face)
                        .style(theme::list_row(false))
                        .padding(STAT_ROW_PAD)
                        .on_press(super::heard::row(
                            || said,
                            Message::Overview(OverviewMsg::ToggleAllLanguages),
                        )),
                )
            }
            None => container(face).padding(STAT_ROW_PAD).into(),
        });
    }
    table.into()
}

/// The code-statistics "home": totals, a language-proportion bar, a per-language
/// breakdown, the data and configuration beside the code, and the largest
/// files (each row opens the file).
pub(crate) fn stats_home<'a>(app: &'a App) -> Element<'a, Message> {
    // A recompute, first or over already-shown (stale) numbers, said by its
    // icon turning alone, as Weak Spots' and a plugin page's are: words
    // beside it came and went, and moved what stood there.
    let refresh = super::toolbar::busy_action(
        Glyph::Refresh,
        tr!("Refresh"),
        Some(Message::Overview(OverviewMsg::RefreshStats)),
        app.proj.stats.building,
    );
    let header = row![
        text(tr!("Code Statistics"))
            .size(ts::HEADING)
            .color(theme::fg()),
        space().width(Fill),
        refresh,
        space().width(8),
        super::chrome::close_button(Message::Overview(OverviewMsg::Close)),
    ]
    .align_y(iced::Center);
    let page = |body: Element<'a, Message>| -> Element<'a, Message> {
        page_with_table_rows(column![on_page_edges(header), body].spacing(14))
    };

    // Nothing to show yet: computing, or a project with no counted code —
    // under the page's header, as every page's wait and emptiness are.
    let Some(report) = app.proj.stats.report.as_ref().filter(|r| !r.is_empty()) else {
        return page(on_page_edge(if app.proj.stats.building {
            empty_state(Glyph::Stats, tr!("Computing Code Statistics…"), "", None)
        } else {
            empty_state(Glyph::Stats, tr!("No Code Here"), "", None)
        }));
    };
    // Its tables span the page, whatever its width: their columns are set
    // from the room it has.
    page(iced::widget::responsive(move |room| stats_body(app, report, room.width)).into())
}

/// What the statistics page shows under its header, `width` wide.
fn stats_body<'a>(
    app: &'a App,
    report: &'a crate::stats::StatsReport,
    width: f32,
) -> Element<'a, Message> {
    let t = &report.totals;
    // The project's files beside its code files, each a plain count: the
    // status bar counts the first, and the code files' number alone read
    // as contradicting it. Said as one, "Code files of 21" was no phrase.
    let all_files = app.proj.project.as_ref().map_or(0, |p| p.files.len());
    // Then what a reader asks first: how much code, how much is said about
    // it, in how many languages. Total and blank lines answered no question.
    let summary = row![
        stat_cell(crate::trn!("File", "Files", all_files), all_files),
        stat_cell(crate::trn!("Code File", "Code Files", t.files), t.files),
        stat_cell(tr!("Code"), t.code),
        stat_cell(tr!("Comments"), t.comments),
        stat_cell(
            crate::trn!(
                "programming language\u{4}Language",
                "programming language\u{4}Languages",
                report.langs.len()
            ),
            report.langs.len()
        ),
    ]
    .spacing(36)
    // On a narrow page the last numbers go under the first: the row ran
    // off the page with the languages' count.
    .wrap()
    .vertical_spacing(12);
    let mut numbers = Column::new().spacing(10).push(summary);
    // Files left out are said, not silently missing from the counts.
    if report.skipped > 0 {
        numbers = numbers.push(
            text(crate::trn!(
                "1 file was too large or unreadable to count",
                "{n} files were too large or unreadable to count",
                report.skipped
            ))
            .size(ts::SMALL)
            .color(theme::fg_muted()),
        );
    }
    let mut top = Column::new().spacing(20).push(numbers);
    if !report.langs.is_empty() {
        top = top.push(language_bar(report));
    }

    // The languages with a colour of their own each a row; those past the
    // colours' series one row of their sums — the bar's grey stretch —
    // listed under it when it is opened. One by one they were a dozen grey
    // squares under 0.1% that pushed the largest files off the page.
    let total_code = t.code.max(1);
    let colored = theme::series_distinct().len();
    let langs = &report.langs;
    let fold = langs.len() > colored + 1;
    let open = app.proj.stats.all_langs;
    let mut lang_rows: Vec<LangRow> = Vec::new();
    for (i, l) in langs.iter().enumerate() {
        if fold && i == colored {
            let tail = &langs[colored..];
            let sum = |f: fn(&crate::stats::LangStat) -> usize| tail.iter().map(f).sum::<usize>();
            let code = sum(|l| l.code);
            lang_rows.push(LangRow {
                name: tr!("{n} more", n = tail.len()),
                color: Some(lang_color(colored)),
                counts: [
                    sum(|l| l.files),
                    code,
                    sum(|l| l.comments),
                    sum(|l| l.blanks),
                ],
                share: Some(code as f64 / total_code as f64 * 100.0),
                fold: Some(open),
            });
            if !open {
                break;
            }
        }
        lang_rows.push(LangRow::of(l, Some(lang_color(i)), total_code));
    }
    let data_rows: Vec<LangRow> = report
        .data
        .iter()
        .map(|l| LangRow::of(l, None, total_code))
        .collect();

    // The tables span the page, names from its left edge and each count's
    // column from its share of the page on: as wide as that share, or as
    // its longest entry in either table where that is more.
    let room = (width - 2.0 * PAGE_ROW_INSET).max(0.0);
    let body_w = |s: &str| super::steady::width_of(s, ts::BODY, crate::fonts::UI);
    let head_w = |s: &str| super::steady::width_of(s, ts::SMALL, crate::fonts::UI);
    let lang_head = tr!("programming language\u{4}Language");
    let data_head = tr!("data format\u{4}Format");
    let every = || lang_rows.iter().chain(&data_rows);
    let heads = count_heads();
    let counts: [f32; 4] = std::array::from_fn(|c| {
        every()
            .map(|r| body_w(&fmt_thousands(r.counts[c])))
            .fold(head_w(heads[c]), f32::max)
            .ceil()
    });
    let share = lang_rows
        .iter()
        .filter_map(|r| r.share.map(|s| body_w(&share_label(s))))
        .fold(head_w(tr!("Percentage")), f32::max)
        .ceil();
    let longest_name = every()
        .map(|r| match r.fold {
            Some(_) => body_w(&r.name) + FOLD_ARROW_GAP + FOLD_ARROW,
            None => body_w(&r.name),
        })
        .fold(head_w(lang_head).max(head_w(data_head)), f32::max)
        .ceil();
    let cols = LangCols::spanning(room, longest_name, counts, share);

    // The largest files, each its language's square before its path (named
    // when the pointer rests on it); a click opens it. A Language column
    // said "Rust" down every row of a Rust project. Their lines start
    // under the tables' last column.
    let root = app.proj.project.as_ref().map(|p| p.root.clone());
    // An empty file is no "largest" one: a package's bare `__init__.py`
    // listed at 0 lines.
    let largest: Vec<_> = report.top_files.iter().filter(|f| f.lines > 0).collect();
    let lines_w = largest
        .iter()
        .map(|f| body_w(&fmt_thousands(f.lines)))
        .fold(head_w(tr!("Lines")), f32::max)
        .ceil()
        .max(cols.share);
    let path_w = (room - SWATCH - SWATCH_GAP - lines_w).max(NAME_COL_MIN_W);
    let mut files = Column::new().spacing(2).push(
        container(
            row![
                after_swatch(None, stat_head(tr!("File"), path_w, cols.gap)),
                stat_head(tr!("Lines"), lines_w, 0.0),
            ]
            .align_y(iced::Center),
        )
        .padding(Padding {
            top: 0.0,
            bottom: 2.0,
            ..STAT_ROW_PAD
        }),
    );
    for f in largest.iter().copied() {
        let color = langs
            .iter()
            .position(|l| l.name == f.lang)
            .map_or_else(theme::dim, lang_color);
        let swatch = super::toolbar::tip_at(
            color_swatch(color),
            f.lang.clone(),
            None,
            iced::widget::tooltip::Position::Top,
        );
        let face = row![
            after_swatch(
                Some(swatch),
                stat_text(&f.rel, path_w, cols.gap, ts::BODY, theme::fg())
            ),
            stat_text(
                &fmt_thousands(f.lines),
                lines_w,
                0.0,
                ts::BODY,
                theme::fg_muted()
            ),
        ]
        .align_y(iced::Center);
        let mut b = button(face)
            .style(theme::list_row(false))
            .padding(STAT_ROW_PAD);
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

    // Its tables one under another, under headings as the Overview's
    // sections are, each heading nearer what it heads than what is above
    // it; between its parts the page's own 8, a step tighter than the
    // Overview's prose. Its rows' bands hang into the page's margins; the
    // rest is on its edges. Side by side, at the width of their entries,
    // they were three blocks with nothing lined up between them.
    let section = |words: &'a str| on_page_edge(super::archview::page_section(words));
    let mut body = Column::new()
        .spacing(8)
        .width(Fill)
        .push(on_page_edges(top));
    if !lang_rows.is_empty() {
        body = body
            .push(section(tr!("By Language")))
            .push(lang_table(lang_head, lang_rows, &cols, true));
    }
    if !data_rows.is_empty() {
        body = body
            .push(section(tr!("Data and Config")))
            .push(lang_table(data_head, data_rows, &cols, false));
    }
    if !largest.is_empty() {
        body = body.push(section(tr!("Largest Files"))).push(files);
    }

    scrollable(body)
        .direction(thin_scroll())
        .style(theme::overlay_scrollbar)
        .height(Fill)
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
            (tr!("Building The Glossary…"), "", None)
        } else if let Some(why) = docs_unbuildable(app) {
            (tr!("The Glossary Needs clew-server"), why, None)
        } else if app.proj.docs.generation > 0 {
            (
                tr!("No Terms Found"),
                "",
                Some((tr!("Scan again"), Message::Docs(DocsMsg::Refresh))),
            )
        } else {
            (
                tr!("No Terms Yet"),
                "",
                Some((tr!("Scan again"), Message::Docs(DocsMsg::Refresh))),
            )
        };
        return page_with_rows(
            column![
                on_page_edge(header),
                on_page_edge(empty_state(Glyph::Book, title, subtitle, action))
            ]
            .spacing(14),
        );
    }

    // The filter every long list has (the Docs', Settings → Shortcuts'):
    // its mark, the field, and a × — or Escape — that empties it.
    let filter = super::sidebar::filter_box(
        tr!("Filter terms"),
        &app.proj.glossary.filter,
        None,
        |v| Message::Glossary(GlossaryMsg::FilterChanged(v)),
        None,
        Message::Glossary(GlossaryMsg::FilterChanged(String::new())),
        None,
    );
    let query = app.proj.glossary.filter.trim().to_lowercase();
    let matching: Vec<&crate::app::glossary::Term> = glossary.matching(&query).collect();
    // While a filter narrows the list, how many of the terms it kept;
    // nothing, and no room for it, while none does: an empty line in its
    // place set the first heading 12 further down than the Stats page's.
    let count = (!query.is_empty()).then(|| {
        text(trn!(
            "{shown} of 1 term",
            "{shown} of {n} terms",
            glossary.len(),
            shown = matching.len()
        ))
        .size(ts::CAPTION)
        .color(theme::dim())
    });

    let mut items: Vec<Element<'_, Message>> = Vec::new();
    if matching.is_empty() {
        items.push(on_page_edge(
            text(tr!(
                "No term matches “{filter}”",
                filter = app.proj.glossary.filter.trim()
            ))
            .size(ts::BASE)
            .color(theme::dim()),
        ));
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
            // Its name's band hangs into the page's margin, its words on
            // the page's edge as every page's rows' are (`PAGE_ROW_INSET`);
            // its kind in the kind's colour, as the API docs draw it.
            let head = row![
                button(text(term.name.clone()).size(ts::BASE).color(theme::fg()))
                    .style(theme::toolbar_button)
                    .padding([2.0, PAGE_ROW_INSET])
                    .on_press(super::heard::row(|| term.name.clone(), open)),
                text(term.shown_badge().to_string())
                    .size(ts::SMALL)
                    .color(theme::kind_color(&term.badge))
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
                        left: PAGE_ROW_INSET,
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
            rows.push(on_page_edge(
                text(trn!(
                    "1 more. Narrow the filter to see it.",
                    "{n} more. Narrow the filter to see them.",
                    of_kind.len() - GLOSSARY_ROWS_SHOWN
                ))
                .size(ts::CAPTION)
                .color(theme::dim()),
            ));
        }
        items.push(on_page_edge(super::archview::page_section(kind.heading())));
        items.push(Column::with_children(rows).spacing(8).into());
    }

    // One column, as wide as the page, header, filter and list alike: held
    // to a column, a wide window's page was bands of nothing round it. The
    // filter and its count one part of it, so the count coming and going
    // moves nothing after it out of its place in the page.
    page_with_rows(
        column![
            on_page_edge(header),
            on_page_edge(column![filter].push(count).spacing(10)),
            // The scrollbar's room kept at the right: the locations end
            // there, and it was drawn over their last digits.
            // Its kinds under headings as the Overview's sections are, set
            // as its are.
            scrollable(
                Column::with_children(items)
                    .spacing(10)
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
}
